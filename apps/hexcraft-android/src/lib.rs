//! Hexcraft on Android: the same app as on the desktop, in one full-screen window. The phone's
//! screen is treated as a desktop screen (the interface is scaled so the desktop layout fits it,
//! `ui-egui`'s `interface_zoom`), touches are mouse clicks and drags, and a Bluetooth or USB
//! keyboard gets the same shortcuts as on Windows (Ctrl, not ⌘).
//!
//! Files: the in-app file chooser browses the device's shared storage (`/storage/emulated/0`).
//! Reading and writing outside Hexcraft's own folders needs the "All files access" permission,
//! which Android grants in Settings › Apps › Hexcraft › Permissions.

mod services;

use photocraft_engine::Session;
use photocraft_ui_egui::PhotocraftApp;

/// Shared storage, where the file chooser starts and where pictures live.
pub const SHARED_STORAGE: &str = "/storage/emulated/0";

/// Builds the app on eframe's creation context: the same steps as the desktop launcher, without
/// the desktop-only services (control server, tablets, updates, OS menus).
pub fn create(cc: &eframe::CreationContext<'_>, config: Option<std::path::PathBuf>) -> Box<dyn eframe::App> {
    let wake = {
        let ctx = cc.egui_ctx.clone();
        craft::host::Wake::new(move || ctx.request_repaint())
    };
    let services = services::android(wake, config.clone());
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
    app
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
    let config = android.internal_data_path().map(|p| p.join("settings"));
    if let Some(dir) = &config {
        let _ = std::fs::create_dir_all(dir);
    }
    services::set_dirs(config.as_deref(), android.internal_data_path().map(|p| p.join("recovery")).as_deref());
    let options = eframe::NativeOptions {
        android_app: Some(android),
        renderer: eframe::Renderer::Wgpu,
        viewport: egui::ViewportBuilder::default().with_title("Hexcraft"),
        ..Default::default()
    };
    if let Err(e) = eframe::run_native("Hexcraft", options, Box::new(move |cc| Ok(create(cc, config)))) {
        log::error!("Hexcraft stopped: {e}");
    }
}
