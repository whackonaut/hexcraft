//! Hexcraft's file autosave: every [`INTERVAL`], each open document that already has a file and
//! has unsaved changes is written back to that file on a worker thread, with no dialog, no prompt
//! and no job that would lock the document. Only files that can hold the document as it is are
//! written: a layered file (PSD, PSB, .pcraft, an OpenRaster that drops nothing), or a flat file
//! while the document is still the single plain raster it holds. A layered document that lives in
//! a flat file is left for the user's own Save, so autosave never flattens anyone's layers.
//!
//! This is separate from the crash-recovery copies (`prefs_ui::save::autosave`), which keep
//! running as before.

use std::collections::HashSet;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use photocraft_doc::DocId;

use crate::PhotocraftApp;

/// How often documents are written back to their files.
pub const INTERVAL: Duration = Duration::from_secs(3 * 60);

/// One finished background write: the document, the revision written, the file and the outcome.
type Finished = (DocId, u64, String, Result<Vec<String>, String>);

/// The timer and the writes in flight.
pub struct FileAutosave {
    /// When the next round is due; set on the first tick.
    next: Option<Instant>,
    /// Files being written now, so a slow write is never overlapped by the next round's.
    in_flight: HashSet<String>,
    tx: Sender<Finished>,
    rx: Receiver<Finished>,
}

impl Default for FileAutosave {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self { next: None, in_flight: HashSet::new(), tx, rx }
    }
}

impl FileAutosave {
    /// When the next round is due, for the frame scheduler.
    pub fn deadline(&self) -> Option<Instant> {
        self.next
    }
}

/// Whether the document `st` can be written back to its own file `path` without losing anything.
fn writes_back(st: &photocraft_engine::DocState, path: &str) -> bool {
    photocraft_engine::file_cmds::holds_at(&st.doc, path) || crate::saves_flat_in_place(&st.doc, path)
}

/// Runs every frame: collects finished writes and, when a round is due, starts the next ones.
pub fn tick(app: &mut PhotocraftApp, now: Instant) {
    collect(app);
    let Some(save) = app.services.save_file.clone() else { return };
    let next = *app.file_autosave.next.get_or_insert(now + INTERVAL);
    if now < next {
        return;
    }
    app.file_autosave.next = Some(now + INTERVAL);
    let due: Vec<(DocId, String)> = app
        .session
        .documents()
        .iter()
        .filter(|st| st.is_dirty() && app.session.job_on(st.doc.id).is_none())
        .filter_map(|st| st.path.clone().filter(|p| writes_back(st, p)).map(|p| (st.doc.id, p)))
        .filter(|(_, p)| !app.file_autosave.in_flight.contains(p) && !app.jobs.saves.iter().any(|s| &s.path == p))
        .collect();
    for (id, path) in due {
        let Ok((snapshot, revision, settings)) = app.with_document(id, |app| {
            let st = app.session.active().ok_or("no document")?;
            Ok((std::sync::Arc::clone(&st.doc), st.revision, app.save_settings()))
        }) else {
            continue;
        };
        app.file_autosave.in_flight.insert(path.clone());
        let (save, tx) = (save.clone(), app.file_autosave.tx.clone());
        let spawned = std::thread::Builder::new().name("hexcraft-autosave".into()).spawn(move || {
            let ctl = crate::jobs_ui::SaveCtl { job: photocraft_engine::jobs::JobCtx::new() };
            let result = save(&snapshot, &path, &settings, &ctl);
            let _ = tx.send((id, revision, path, result));
        });
        if spawned.is_err() {
            log::warn!("autosave: could not start a writer thread");
        }
    }
}

/// Applies the writes that finished: a document whose file now holds the revision written is
/// saved at that revision, unless it was saved again since. A failure only goes to the status
/// line; the next round tries again.
fn collect(app: &mut PhotocraftApp) {
    while let Ok((id, revision, path, result)) = app.file_autosave.rx.try_recv() {
        app.file_autosave.in_flight.remove(&path);
        match result {
            Ok(_) => {
                let _ = app.with_document(id, |app| {
                    let still_its_file = app.session.active().is_some_and(|st| st.path.as_deref() == Some(path.as_str()));
                    if still_its_file {
                        if let Some(st) = app.session.active_mut()
                            && (st.saved_revision < revision || st.saved_revision == u64::MAX)
                        {
                            st.saved_revision = revision;
                        }
                        app.remember_stamp(id, &path);
                    }
                    Ok(())
                });
                let name = crate::file_open::display_name(&path);
                app.ui.status = crate::i18n::fmt(tl!("Autosaved {name}"), &[("name", &name)]);
            }
            Err(e) => {
                let name = crate::file_open::display_name(&path);
                app.ui.status = crate::i18n::fmt(tl!("Autosave of {name} failed: {error}"), &[("name", &name), ("error", &e)]);
                app.ui.status_error = true;
            }
        }
    }
}
