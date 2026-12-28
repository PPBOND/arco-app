//! Keeping the drafts of the active computer on this phone.

use super::*;

impl App {
    /// Writes the active host's drafts if they changed since the last write. `durable` makes
    /// the data reach storage before the call returns. Saved drafts that could not be read when
    /// the host connected are read again first; until they can be read, nothing is written over
    /// them, and the session takes no input.
    pub(super) fn save_drafts(&mut self, durable: bool) -> Result<(), String> {
        self.reload_held_drafts();
        let (Some(runtime), Some(active)) = (self.runtime.as_mut(), self.state.active.as_ref())
        else {
            return Ok(());
        };
        let Some(store) = runtime.drafts.as_mut() else {
            return Ok(());
        };
        let revision = active.session.drafts_revision();
        if runtime.saved_revision == Some(revision) {
            return Ok(());
        }
        store
            .save(&active.session.export_drafts(), durable)
            .map_err(|error| error.to_string())?;
        runtime.saved_revision = Some(revision);
        runtime.save_reported = false;
        Ok(())
    }

    /// Reads the saved drafts again when they could not be read before, and gives a held
    /// session its drafts.
    pub(super) fn reload_held_drafts(&mut self) {
        let (Some(runtime), Some(active)) = (self.runtime.as_mut(), self.state.active.as_mut())
        else {
            return;
        };
        let Some((drafts, problem)) = runtime.drafts.as_mut().and_then(DraftStore::reload) else {
            return;
        };
        // A held session had nothing in its drafts: they are the saved ones now. Drafts a
        // disconnect left in memory are newer than the file, which only needed reading.
        if active.session.drafts_held() {
            active.session.import_drafts(drafts);
        }
        runtime.saved_revision = None;
        if let Some(problem) = problem {
            self.state.toast(problem, true);
        }
    }

    /// Keeps the active host's drafts in memory when the write before a disconnect failed, so
    /// the next connection to that host restores them and writes them again.
    pub(super) fn keep_unsaved_drafts(&mut self, error: String) {
        let (Some(runtime), Some(active)) = (self.runtime.as_mut(), self.state.active.as_ref())
        else {
            return;
        };
        // Held drafts never took anything in: the saved ones are all there is.
        if active.session.drafts_held() {
            return;
        }
        runtime
            .unsaved
            .insert(active.record.id.clone(), active.session.export_drafts());
        self.state.toast(
            trf!(
                "草稿没能写入这台手机：{error}。它们留在内存里，重新连接这台电脑时会再保存；在此之前别关闭应用。",
                "Drafts could not be written on this phone: {error}. They stay in memory and are saved again when you reconnect to this host; keep the app open until then."
            ),
            true,
        );
    }

    /// Saves typing as it happens. A failure is shown once until a write succeeds again.
    pub(super) fn save_typed_drafts(&mut self) {
        if let Err(error) = self.save_drafts(false) {
            self.report_save_error(error);
        }
    }

    pub(super) fn report_save_error(&mut self, error: String) {
        if let Some(runtime) = self.runtime.as_mut()
            && !runtime.save_reported
        {
            runtime.save_reported = true;
            self.state.toast(
                trf!(
                    "无法在这台手机上保存草稿：{error}",
                    "Could not save drafts on this phone: {error}"
                ),
                true,
            );
        }
    }
}
