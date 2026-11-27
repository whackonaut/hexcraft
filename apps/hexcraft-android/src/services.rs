//! The services Hexcraft has on Android: codecs, files through the in-app chooser, the settings
//! store and crash recovery. No OS clipboard image transfer, no URL opener and no print.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

use photocraft_doc::Document;
use photocraft_format::RecoveryStore;
use photocraft_ui_egui::{Recoverable, Services};

static DIRS: OnceLock<(Option<PathBuf>, Option<PathBuf>)> = OnceLock::new();

/// Where the settings and the crash-recovery copies live: the app's private storage.
pub fn set_dirs(config: Option<&Path>, recovery: Option<&Path>) {
    let _ = DIRS.set((config.map(Path::to_path_buf), recovery.map(Path::to_path_buf)));
}

fn recovery_dir() -> Option<PathBuf> {
    DIRS.get().and_then(|d| d.1.clone())
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    photocraft_format::atomic_write(path, bytes).map_err(|e| e.to_string())
}

fn write_encoded_atomic(path: &Path, encoded: &photocraft_io::Encoded, progress: &dyn Fn(f32)) -> Result<(), String> {
    match encoded {
        photocraft_io::Encoded::Bytes(bytes) => photocraft_format::atomic_write_progress(path, bytes, progress),
        photocraft_io::Encoded::Psd(_) => {
            let len = encoded.encoded_len().unwrap_or(0);
            photocraft_format::atomic_write_stream_progress(path, len, progress, &mut |w| encoded.write_to(w))
        }
    }
    .map_err(|e| e.to_string())
}

/// The share of a save's progress bar that encoding fills; writing the file fills the rest.
const ENCODE_SHARE: f32 = 0.85;

fn save_file(doc: &Document, path: &str, settings: &photocraft_ui_egui::ExportSettings, ctl: &photocraft_ui_egui::jobs_ui::SaveCtl) -> Result<Vec<String>, String> {
    ctl.progress(0.0, "Encoding");
    let opts = settings.io_options();
    let cancelled = || ctl.check().is_err();
    let progress = |f: f32| ctl.progress(f * ENCODE_SHARE, "");
    let interrupt = photocraft_raster::Interrupt::new(&cancelled, &progress);
    let r = photocraft_io::encode_with(doc, path, &opts, &interrupt).map_err(|e| e.to_string())?;
    ctl.commit()?;
    ctl.progress(ENCODE_SHARE, "Writing");
    write_encoded_atomic(Path::new(path), &r.encoded, &|f| ctl.progress(ENCODE_SHARE + (0.99 - ENCODE_SHARE) * f, ""))?;
    ctl.progress(1.0, "");
    Ok(r.warnings)
}

type SharedRecovery = Rc<RefCell<Option<RecoveryStore>>>;

fn with_store<R>(store: &SharedRecovery, f: impl FnOnce(&mut RecoveryStore) -> R) -> Result<R, String> {
    let mut slot = store.try_borrow_mut().map_err(|_| "crash recovery is busy".to_string())?;
    Ok(f(slot.as_mut().ok_or("no recovery folder")?))
}

fn recovery_services(dir: Option<PathBuf>) -> Services {
    let recover_dir = dir.clone();
    let store: SharedRecovery = Rc::new(RefCell::new(dir.map(RecoveryStore::new)));
    let (s1, s2, s4, s5) = (store.clone(), store.clone(), store.clone(), store.clone());
    Services {
        autosave: Some(Box::new(move |doc: &Arc<Document>, revision: u64, path: Option<&str>| {
            with_store(&s1, |s| s.autosave_checked(doc, revision, path.map(str::to_string)))?
        })),
        autosave_results: Some(Box::new(move || with_store(&s4, |s| s.take_completed()).unwrap_or_default())),
        flush_autosaves: Some(Box::new(move || with_store(&s5, RecoveryStore::flush).unwrap_or_default())),
        discard_autosave: Some(Box::new(move |id: u64| {
            let _ = with_store(&s2, |s| s.discard(id));
        })),
        recover: Some(Box::new(move || {
            let Some(dir) = recover_dir.as_ref() else { return Vec::new() };
            photocraft_format::list_recovery(dir)
                .into_iter()
                .map(|e| Recoverable {
                    key: e.info.key.clone(),
                    name: e.info.document_name.clone(),
                    path: e.info.original_path.clone(),
                    load: Box::new(move || photocraft_format::recover(&e).map_err(|e| e.to_string())),
                })
                .collect()
        })),
        adopt_autosave: Some(Box::new(move |id: u64, key: &str| {
            let _ = with_store(&store, |s| s.adopt(id, key));
        })),
        ..Default::default()
    }
}

/// Opens that Android's document picker answers: the shell (`crate::Shell`) shows the picker for
/// the one asked for and puts the answer here.
#[derive(Default)]
pub struct Picks {
    next: u64,
    /// The open pick waiting for the document picker.
    pub wanted: Option<(craft::host::PickId, craft::host::PickRequest)>,
    answers: Vec<(craft::host::PickId, craft::host::Picked)>,
}

/// Ticket numbers for the picks [`Picks`] answers, far from the file service's own.
const PICKER_TICKETS: u64 = 1 << 60;

impl Picks {
    /// Answers the wanted pick with `picked`.
    pub fn answer(&mut self, picked: craft::host::Picked) {
        if let Some((id, _)) = self.wanted.take() {
            self.answers.push((id, picked));
        }
    }
}

pub type SharedPicks = Arc<std::sync::Mutex<Picks>>;

fn lock(picks: &SharedPicks) -> std::sync::MutexGuard<'_, Picks> {
    picks.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The file service on Android: Open picks go to Android's own document picker (through
/// [`Picks`]); Save and folder picks to the in-app chooser, as Android has no native panel a
/// native-code app can show for them.
struct InAppFiles(craft::dialogs::service::FileService, SharedPicks);

impl craft::host::Files for InAppFiles {
    fn pick(&self, request: craft::host::PickRequest) -> craft::host::PickId {
        if matches!(request.kind, craft::host::PickKind::Open | craft::host::PickKind::OpenMany) {
            let mut picks = lock(&self.1);
            picks.next += 1;
            let id = craft::host::PickId(PICKER_TICKETS + picks.next);
            if let Some((old, _)) = picks.wanted.take() {
                picks.answers.push((old, craft::host::Picked::Cancelled));
            }
            picks.wanted = Some((id, request));
            return id;
        }
        self.0.pick(request.fallback(true))
    }
    fn take_answer(&self, id: craft::host::PickId) -> Option<craft::host::Picked> {
        if id.0 > PICKER_TICKETS {
            let mut picks = lock(&self.1);
            let at = picks.answers.iter().position(|(a, _)| *a == id)?;
            return Some(picks.answers.remove(at).1);
        }
        self.0.take_answer(id)
    }
    fn forget(&self, id: craft::host::PickId) {
        if id.0 > PICKER_TICKETS {
            let mut picks = lock(&self.1);
            picks.answers.retain(|(a, _)| *a != id);
            if picks.wanted.as_ref().is_some_and(|(w, _)| *w == id) {
                picks.wanted = None;
            }
            return;
        }
        self.0.forget(id);
    }
    fn pending_pick(&self) -> Option<craft::host::PendingPick> {
        if let Some((_, request)) = &lock(&self.1).wanted {
            return Some(craft::host::PendingPick { request: request.clone(), sheet: false });
        }
        self.0.pending_pick()
    }
    fn read(&self, path: &Path) -> Result<Vec<u8>, craft::host::FileError> {
        self.0.read(path)
    }
    fn write(&self, path: &Path, bytes: &[u8], intent: craft::host::WriteIntent) -> Result<bool, craft::host::FileError> {
        self.0.write(path, bytes, intent)
    }
    fn exists(&self, path: &Path) -> bool {
        self.0.exists(path)
    }
    fn last_folder(&self, purpose: &str) -> Option<PathBuf> {
        self.0.last_folder(purpose)
    }
    fn save(&self, request: craft::host::PickRequest, bytes: Vec<u8>) -> craft::host::PickId {
        self.0.save(request.fallback(true), bytes)
    }
    fn can_pick(&self) -> bool {
        self.0.can_pick()
    }
    fn browser_saves(&self) -> bool {
        self.0.browser_saves()
    }
    fn answer_next(&self, picked: craft::host::Picked) -> Result<(), craft::host::FileError> {
        self.0.answer_next(picked)
    }
}

/// Every service Hexcraft has on Android. `config` is the settings folder.
pub fn android(wake: craft::dialogs::Wake, config: Option<PathBuf>, picks: SharedPicks) -> Services {
    let (files, file_panels) = craft::dialogs::service::FileService::new(wake);
    Services {
        import: Some(Box::new(|name: &str, bytes: &[u8], opts: &photocraft_io::ImportOptions| {
            photocraft_io::import_with_options(name, bytes, opts).map(|r| (r.document, r.warnings)).map_err(|e| e.to_string())
        })),
        export: Some(Box::new(|doc: &Document, path: &str, settings: &photocraft_ui_egui::ExportSettings| {
            let opts = settings.io_options();
            photocraft_io::export(doc, path, &opts).map(|r| (r.bytes, r.warnings)).map_err(|e| e.to_string())
        })),
        save_file: Some(Arc::new(save_file)),
        files: Some(Arc::new(InAppFiles(files, picks))),
        file_panels: Some(file_panels),
        settings: Some(craft::settings::SettingsStore::open_with(photocraft_engine::prefs::store_options(config.as_deref()))),
        write: Some(Box::new(|path: &str, bytes: &[u8]| write_atomic(Path::new(path), bytes))),
        file_stamp: Some(Box::new(|path: &str| {
            let meta = std::fs::metadata(path).ok()?;
            Some(photocraft_ui_egui::FileStamp { len: meta.len(), modified: meta.modified().ok() })
        })),
        ..recovery_services(recovery_dir())
    }
}
