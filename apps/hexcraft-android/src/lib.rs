//! Hexcraft on Android: the same app as on the desktop, in one full-screen window. The phone's
//! screen is treated as a desktop screen (the interface is scaled so the desktop layout fits it,
//! `ui-egui`'s `interface_zoom`), touches are mouse clicks and drags, and a Bluetooth or USB
//! keyboard gets the same shortcuts as on Windows (Ctrl, not ⌘).
//!
//! Files: File › Open shows Android's own document picker (Photos, Downloads, Drive…); images
//! other apps send with Open with, Edit or Share open as documents. Save and Save As use the
//! in-app chooser, which can write anywhere once "All files access" is granted (Hexcraft asks on
//! its first launch).

#[cfg(target_os = "android")]
mod bridge;
mod services;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use photocraft_engine::Session;
use photocraft_ui_egui::PhotocraftApp;

/// Shared storage, where the file chooser starts and where pictures live.
pub const SHARED_STORAGE: &str = "/storage/emulated/0";

/// How often the shell asks the activity for images other apps sent.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
const INCOMING_POLL: Duration = Duration::from_millis(500);

/// The app with what Android adds around it: the document picker and incoming images.
pub struct Shell {
    app: Box<PhotocraftApp>,
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    picks: services::SharedPicks,
    #[cfg(target_os = "android")]
    activity: Option<bridge::Activity>,
    /// The pick the document picker is showing for.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    asked: Option<craft::host::PickId>,
    /// Where picked files go for a command that needs a path (Place, presets, scripts).
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    cache: Option<PathBuf>,
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    last_poll: Option<Instant>,
}

impl Shell {
    /// Opens `(name, bytes)` as a document; a failure goes to the log, as the app's own open
    /// reports it in its status line.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    fn open(&mut self, name: &str, bytes: &[u8]) {
        if let Err(e) = self.app.open_bytes(name, bytes) {
            log::warn!("could not open {name}: {e}");
        }
    }

    #[cfg(target_os = "android")]
    fn poll(&mut self, ctx: &egui::Context) {
        let Some(activity) = self.activity.take() else { return };
        let wanted = self.picks.lock().unwrap_or_else(std::sync::PoisonError::into_inner).wanted.clone();
        if let Some((id, request)) = wanted {
            if self.asked != Some(id) {
                activity.pick_documents(request.kind == craft::host::PickKind::OpenMany);
                self.asked = Some(id);
            }
            if let Some(uris) = activity.take_picked() {
                self.asked = None;
                let files: Vec<(String, Vec<u8>)> = uris.iter().filter_map(|u| activity.read(u)).collect();
                let picked = if request.purpose == "document" {
                    // Documents open from their bytes: a picked photo has no path Hexcraft may
                    // write back to, so its Save asks where to put it.
                    for (name, bytes) in &files {
                        self.open(name, bytes);
                    }
                    craft::host::Picked::Cancelled
                } else {
                    self.to_paths(files)
                };
                self.picks.lock().unwrap_or_else(std::sync::PoisonError::into_inner).answer(picked);
            }
            ctx.request_repaint_after(Duration::from_millis(200));
        }
        let now = Instant::now();
        if self.last_poll.is_none_or(|t| now.duration_since(t) >= INCOMING_POLL) {
            self.last_poll = Some(now);
            for uri in activity.take_incoming() {
                if let Some((name, bytes)) = activity.read(&uri) {
                    self.open(&name, &bytes);
                }
            }
        }
        ctx.request_repaint_after(INCOMING_POLL);
        self.activity = Some(activity);
    }

    #[cfg(not(target_os = "android"))]
    fn poll(&mut self, _ctx: &egui::Context) {}

    /// Copies picked files into the cache folder, for a command that reads a path.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    fn to_paths(&self, files: Vec<(String, Vec<u8>)>) -> craft::host::Picked {
        let Some(dir) = &self.cache else { return craft::host::Picked::Cancelled };
        let _ = std::fs::create_dir_all(dir);
        let paths: Vec<PathBuf> = files
            .into_iter()
            .filter_map(|(name, bytes)| {
                let file = std::path::Path::new(&name).file_name().map_or_else(|| "picked".into(), |n| n.to_os_string());
                let path = dir.join(file);
                std::fs::write(&path, bytes).ok().map(|()| path)
            })
            .collect();
        if paths.is_empty() { craft::host::Picked::Cancelled } else { craft::host::Picked::Paths(paths) }
    }
}

impl eframe::App for Shell {
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.poll(ctx);
        eframe::App::logic(&mut self.app, ctx, frame);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        eframe::App::ui(&mut self.app, ui, frame);
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        eframe::App::raw_input_hook(&mut self.app, ctx, raw_input);
    }

    fn on_exit(&mut self) {
        eframe::App::on_exit(&mut self.app);
    }
}

/// Builds the app on eframe's creation context: the same steps as the desktop launcher, without
/// the desktop-only services (control server, tablets, updates, OS menus).
pub fn create(cc: &eframe::CreationContext<'_>, config: Option<PathBuf>, cache: Option<PathBuf>) -> Shell {
    let wake = {
        let ctx = cc.egui_ctx.clone();
        craft::host::Wake::new(move || ctx.request_repaint())
    };
    let picks = services::SharedPicks::default();
    let services = services::android(wake, config.clone(), picks.clone());
    let decision = craft::window::policy::decide_for(
        craft::window::Prefix::new("HEXCRAFT"),
        craft::window::policy::Backend::from_env(),
        craft::window::policy::TitleBarPref::System,
    );
    PhotocraftApp::setup_window(&cc.egui_ctx, Default::default(), decision, config.as_deref());
    let mut app = PhotocraftApp::with_context(cc.egui_ctx.clone(), Session::new(), services);
    app.open_suite(&cc.egui_ctx);
    app.background_jobs = true;
    if let Some(rs) = cc.wgpu_render_state.clone() {
        app.perf.gpu_info.set_adapter(&rs.adapter.get_info());
        app.watch_window_device(&rs.device);
    }
    Shell {
        app,
        picks,
        #[cfg(target_os = "android")]
        activity: None,
        asked: None,
        cache,
        last_poll: None,
    }
}

/// The NativeActivity entry point.
#[cfg(target_os = "android")]
#[allow(unsafe_code)]
// SAFETY: `no_mangle` exports the symbol android-activity's glue calls; nothing else defines
// `android_main` in this library.
#[unsafe(no_mangle)]
fn android_main(android: winit::platform::android::activity::AndroidApp) {
    android_logger::init_once(android_logger::Config::default().with_max_level(log::LevelFilter::Info).with_tag("hexcraft"));
    // The file chooser's places (Home, Pictures, Downloads…) are read from HOME, which Android
    // leaves unset: point it at shared storage.
    if std::env::var_os("HOME").is_none() {
        #[allow(unsafe_code)]
        // SAFETY: this runs first in `android_main`, before Hexcraft starts any thread of its own,
        // and android-activity's glue thread does not read the environment.
        unsafe {
            std::env::set_var("HOME", SHARED_STORAGE);
        }
    }
    let data = android.internal_data_path();
    let config = data.as_ref().map(|p| p.join("settings"));
    if let Some(dir) = &config {
        let _ = std::fs::create_dir_all(dir);
    }
    services::set_dirs(config.as_deref(), data.as_ref().map(|p| p.join("recovery")).as_deref());
    let cache = data.as_ref().map(|p| p.join("picked"));
    let activity = bridge::Activity::of(&android);
    let options = eframe::NativeOptions {
        android_app: Some(android),
        renderer: eframe::Renderer::Wgpu,
        viewport: egui::ViewportBuilder::default().with_title("Hexcraft"),
        ..Default::default()
    };
    let result = eframe::run_native(
        "Hexcraft",
        options,
        Box::new(move |cc| {
            let mut shell = create(cc, config, cache);
            shell.activity = activity;
            Ok(Box::new(shell))
        }),
    );
    if let Err(e) = result {
        log::error!("Hexcraft stopped: {e}");
    }
}
