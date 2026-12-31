//! What comes from other apps and goes to them: text and pictures shared with Arco, the shortcuts of
//! the launcher, and files of the computer that are saved on the phone or shared.

use std::{fs, path::Path, time::Duration};

use super::*;
use crate::{
    screens::viewer,
    services::{self, Shared, Take},
    state::ImageKey,
};

/// A page of a shortcut is not opened any more after this long without the computer: by then it
/// would surprise. What another app shared stays until there is a place for it.
const PAGE_PATIENCE: Duration = Duration::from_secs(20);

/// What another app or the launcher asked for, until a computer is connected.
#[derive(Debug, Clone)]
pub(super) enum Wanted {
    Page(String, Instant),
    Shared(Shared),
}

/// Why some of the pictures are not there: a message takes only so many, or the other app did not
/// let Arco read them.
fn missed_text(shared: &Shared) -> String {
    let (missed, most) = (shared.missed, arco_mobile_core::session::MAX_IMAGES);
    if shared.pictures.len() + missed > most {
        trf!(
            "有 {missed} 张图片没有带过来，一条消息最多 {most} 张。",
            "{missed} picture(s) did not come along. A message takes {most} at most."
        )
    } else {
        trf!(
            "有 {missed} 张图片读不出来，请先存到相册，再从相册分享。",
            "{missed} picture(s) could not be read. Save them to your gallery and share them from there."
        )
    }
}

impl App {
    /// A notification or a shortcut opened the app.
    pub(super) fn on_opened(&mut self, computer: String, thread: String) {
        match thread.strip_prefix("page:") {
            Some(page @ ("new" | "search" | "usage")) => {
                self.wanted = Some(Wanted::Page(page.to_owned(), Instant::now()));
            }
            // The quiet notification about the connection only opens the app.
            Some(_) => {}
            None => self.noticed = Some((computer, thread)),
        }
    }

    pub(super) fn on_shared(&mut self, shared: Shared) {
        if shared.missed > 0 {
            self.state.toast(missed_text(&shared), true);
        }
        if !shared.text.is_empty() || !shared.pictures.is_empty() {
            self.wanted = Some(Wanted::Shared(shared));
        }
    }

    /// Opens what was asked for, once a computer is connected. Without one it connects to the one
    /// used last.
    pub(super) fn open_wanted(&mut self, cx: &mut Cx) {
        if let Some(Wanted::Page(_, since)) = &self.wanted
            && since.elapsed() > PAGE_PATIENCE
        {
            self.wanted = None;
        }
        if self.wanted.is_none() || self.state.locked {
            return;
        }
        if self.state.active.is_none() {
            let last = self
                .state
                .hosts
                .iter()
                .max_by_key(|host| host.last_connected_at)
                .map(|host| host.id.clone());
            match last {
                Some(host) => {
                    // Connecting leaves what was on screen, and with it what was wanted there.
                    let wanted = self.wanted.take();
                    self.connect(&host);
                    self.wanted = wanted;
                }
                None => {
                    self.wanted = None;
                    self.state
                        .toast(tr!("请先添加一台电脑。", "Add a computer first."), true);
                }
            }
            return;
        }
        // The projects are where a new conversation can go.
        let known = self
            .state
            .session()
            .is_some_and(|session| !session.loading_projects());
        if !self.state.is_ready() || !known {
            return;
        }
        let Some(wanted) = self.wanted.take() else {
            return;
        };
        self.close_viewer(cx);
        self.dispatch(cx, AppAction::Cancelled);
        self.dispatch(cx, AppAction::Work(WorkAction::CloseOverlay));
        self.state.reset_to(Screen::Hosts);
        self.state.show(Tab::Sessions.screen());
        match wanted {
            Wanted::Page(page, _) => match page.as_str() {
                "usage" => self.open_tab(Tab::Usage),
                "search" => self.dispatch(cx, AppAction::Work(WorkAction::OpenSearch(None))),
                _ => self.new_session(),
            },
            Wanted::Shared(shared) => {
                self.new_session();
                self.put_in_draft(shared);
            }
        }
        self.refresh(cx);
    }

    /// Puts what was shared into the draft of the form on screen, after what is there already.
    fn put_in_draft(&mut self, shared: Shared) {
        let Some(key) = self.draft_key() else {
            // No project is shared with this phone yet; the form said so.
            return;
        };
        let Some(session) = self.state.session_mut() else {
            return;
        };
        if !shared.text.is_empty() {
            let before = session.draft(&key).map_or("", |draft| draft.text.as_str());
            let text = joined(before, &shared.text);
            session.set_draft_text(&key, &text);
        }
        for picture in &shared.pictures {
            let attached = session.attach_image(&key, "image/jpeg", picture);
            if let Err(refusal) = attached {
                self.state.toast(refusal.to_string(), true);
                break;
            }
        }
    }

    // --- files of the computer ------------------------------------------------------------------

    /// Fetches a file of a project, to save or to share it.
    pub(super) fn take_file(&mut self, cwd: &str, path: &str, how: Take) {
        self.state.work.menu = None;
        let Some(folder) = self.exchange_folder() else {
            return;
        };
        let asked = self
            .state
            .session_mut()
            .map(|session| session.download_file(cwd, path, &folder));
        if matches!(asked, Some(Ok(()))) {
            self.taking = Some((how, 0));
            if how == Take::Play {
                self.state
                    .progress(tr!("正在从电脑取回视频…", "Fetching video…").to_owned());
            }
        }
        self.report(asked);
    }

    /// Saves or shares a picture: the original of one that is a file of the project, and what the
    /// conversation holds of any other.
    pub(super) fn take_picture(&mut self, key: &ImageKey, how: Take) {
        let Some(session) = self.state.session() else {
            return;
        };
        let file = match key {
            ImageKey::Project(path) => session
                .thread
                .as_ref()
                .and_then(|thread| thread.summary.as_ref())
                .and_then(|summary| summary.cwd.clone())
                .map(|cwd| (cwd, path.clone())),
            ImageKey::Preview => session.files.cwd.clone().zip(
                session
                    .files
                    .preview
                    .as_ref()
                    .map(|preview| preview.path.clone()),
            ),
            ImageKey::Item { .. } | ImageKey::Draft { .. } => None,
        };
        if let Some((cwd, path)) = file {
            self.take_file(&cwd, &path, how);
            return;
        }
        let picture = viewer::whole(session, key).and_then(arco_mobile_core::media::decode);
        let (Some(bytes), Some(folder)) = (picture, self.exchange_folder()) else {
            self.state.toast(
                tr!("图片还没有加载完。", "The picture has not loaded yet."),
                true,
            );
            return;
        };
        let name = format!("arco-{}.{}", now_ms(), picture_type(&bytes));
        let written = arco_mobile_core::session::exchange_folder(&folder)
            .and_then(|()| fs::write(folder.join(&name), bytes));
        match written {
            Ok(()) => self.give(&name, how),
            Err(error) => self.not_saved(&error.to_string()),
        }
    }

    fn exchange_folder(&self) -> Option<PathBuf> {
        let runtime = self.runtime.as_ref()?;
        Some(services::exchange_folder(&runtime.data_dir))
    }

    /// Goes on with a file that arrived, or says how far one is.
    pub(super) fn follow_download(&mut self) {
        let Some((how, told)) = self.taking else {
            return;
        };
        let Some(session) = self.state.session_mut() else {
            self.taking = None;
            return;
        };
        if let Some(result) = session.take_downloaded() {
            self.taking = None;
            match result {
                Ok(file) => self.give(&name_of(&file), how),
                Err(reason) => self.not_saved(&reason),
            }
            return;
        }
        let Some(download) = &session.download else {
            // The computer was changed for another one.
            self.taking = None;
            return;
        };
        // Small files are here before anyone could read about them.
        let Some(size) = download.size.filter(|size| *size > 2 << 20) else {
            return;
        };
        let percent = download.done * 100 / size;
        if percent < told + 5 && told > 0 {
            return;
        }
        let text = trf!(
            "正在取回“{}”，{percent}%",
            "Fetching \"{}\", {percent}%",
            crate::text::one_line(&download.name, 28)
        );
        self.taking = Some((how, percent.max(1)));
        self.state.progress(text);
    }

    fn give(&mut self, name: &str, how: Take) {
        self.saving = (how == Take::Save).then(|| name.to_owned());
        services::hand_over(tr!("分享文件", "Share the file"), name, how);
    }

    /// Android saved a file, or could not hand something over.
    pub(super) fn on_saved(&mut self, result: Result<(), String>) {
        let name = self.saving.take();
        match (result, name) {
            (Ok(()), Some(name)) if services::mime_type(&name).starts_with("image/") => {
                let text = tr!(
                    "已保存到相册的 Arco 目录。",
                    "Saved to Arco in the gallery."
                );
                self.state.toast(text, false);
            }
            (Ok(()), Some(name)) => self.state.toast(
                trf!(
                    "已保存到“下载/Arco”：{name}",
                    "Saved to Download/Arco: {name}"
                ),
                false,
            ),
            (Ok(()), None) => {}
            (Err(reason), _) => self.not_saved(&reason),
        }
    }

    fn not_saved(&mut self, reason: &str) {
        self.state.toast(
            trf!("没能完成：{reason}", "That did not work: {reason}"),
            true,
        );
    }
}

/// Shared text below what the draft holds.
fn joined(draft: &str, shared: &str) -> String {
    if draft.trim().is_empty() {
        shared.to_owned()
    } else {
        format!("{}\n\n{shared}", draft.trim_end())
    }
}

fn name_of(file: &Path) -> String {
    file.file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
}

/// The ending for the name of a picture, by how it starts.
fn picture_type(bytes: &[u8]) -> &'static str {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => "png",
        [b'G', b'I', b'F', ..] => "gif",
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => "webp",
        [b'B', b'M', ..] => "bmp",
        _ => "jpg",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_text_goes_below_an_unsent_draft() {
        assert_eq!(joined("", "https://a.test"), "https://a.test");
        assert_eq!(joined(" \n", "x"), "x");
        assert_eq!(joined("Read this:\n", " x\n"), "Read this:\n\n x\n");
    }

    #[test]
    fn a_picture_is_named_after_what_it_is() {
        assert_eq!(picture_type(b"\x89PNG\r\n"), "png");
        assert_eq!(picture_type(b"RIFF1234WEBPVP8 "), "webp");
        assert_eq!(picture_type(b"\xFF\xD8\xFF"), "jpg");
        assert_eq!(picture_type(b""), "jpg");
    }
}
