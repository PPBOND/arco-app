//! What the screens draw from. The app owns one [`AppState`] and lends it to the widget tree
//! through `Scope`, so lists read the open timeline in place instead of copying it.

use std::{collections::HashSet, rc::Rc};

use arco_mobile_core::{
    hosts::HostRecord,
    pairing::{self, HostOrigin},
    proto::{ConfigOption, RequestResolution},
    relay,
    session::{Link, PictureKey, SendMode, Session},
};
use makepad_widgets::*;

use crate::services::Take;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Screen {
    #[default]
    Hosts,
    Pair,
    Projects,
    Threads,
    Chat,
    NewThread,
    Files,
    Preview,
    /// The camera scanning the pairing QR code.
    Scan,
    // Search, management, Git history and settings, see `crate::workbench`.
    Search,
    Archived,
    Settings,
    GitLog,
    Commit,
    CommitDiff,
    /// The folder a new conversation starts in.
    Folders,
    /// Every agent's sign-in and rate limits, see `crate::screens::usage`.
    Usage,
    /// The tokens, context, output speed and limits of the open conversation.
    ThreadUsage,
    /// Each project's branch and uncommitted changes, see `crate::screens::changes`.
    Changes,
    /// The computer's workflow runs, one of them, and the form that starts one, see
    /// `crate::screens::workflows`.
    Workflows,
    Workflow,
    NewWorkflow,
    /// Active and recent conversations across projects, see
    /// `crate::screens::overview`.
    Overview,
}

/// Primary phone destinations. The launcher is the parent route.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Sessions,
    Projects,
    Workflows,
    Usage,
}

impl Tab {
    pub const ALL: [Tab; 4] = [Tab::Sessions, Tab::Projects, Tab::Workflows, Tab::Usage];

    pub fn screen(self) -> Screen {
        match self {
            Tab::Sessions => Screen::Overview,
            Tab::Projects => Screen::Projects,
            Tab::Workflows => Screen::Workflows,
            Tab::Usage => Screen::Usage,
        }
    }
}

/// How the home orders its projects, as Kettu's chip beside the projects' title says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ProjectSort {
    /// Pinned ones first, then by their latest activity.
    #[default]
    Recent,
    /// Pinned ones first, then by name.
    Name,
}

/// The host the phone is connected to.
pub struct Active {
    pub record: HostRecord,
    pub session: Session,
}

#[derive(Default)]
pub struct PairForm {
    pub link: String,
    pub code: String,
    /// The code came from the link, so another link replaces or clears it.
    pub code_from_link: bool,
    pub device_name: String,
    /// The private-network address whose plain HTTP the user accepted. Another address needs
    /// its own confirmation.
    pub trusted: Option<HostOrigin>,
    pub busy: bool,
    pub error: Option<String>,
    /// The session proposal is reused while origin, code and name stay the same, so retrying
    /// after a lost answer recovers the device instead of spending another code.
    pub proposal: Option<(String, String)>,
    /// A relay pairing runs. Its invitation already left the form.
    pub relaying: bool,
    /// While a relay pairing waits for the computer: the code groups both screens show.
    pub code_groups: Option<String>,
}

impl PairForm {
    /// The text is a relay invitation rather than a direct pairing link.
    pub fn is_relay(&self) -> bool {
        relay::invitation_text(&self.link).is_some()
    }

    /// A pasted or typed link. Its code fills the code field; a link without one clears a code
    /// that came from an earlier link, never one the user typed.
    pub fn set_link(&mut self, text: String) {
        self.link = text;
        self.code_groups = None;
        if self.is_relay() {
            if self.code_from_link {
                self.code.clear();
                self.code_from_link = false;
            }
            self.error = None;
            return;
        }
        match pairing::parse_link(&self.link)
            .ok()
            .and_then(|link| link.code)
        {
            Some(code) => {
                self.code = code;
                self.code_from_link = true;
            }
            None if self.code_from_link => {
                self.code.clear();
                self.code_from_link = false;
            }
            None => {}
        }
        self.error = None;
    }

    pub fn set_code(&mut self, text: String) {
        self.code = text;
        self.code_from_link = false;
        self.error = None;
    }

    /// The origin the link names, if it parses.
    pub fn origin(&self) -> Option<HostOrigin> {
        pairing::parse_link(&self.link).ok().map(|link| link.origin)
    }

    /// Accepts plain HTTP for the address now in the link, or withdraws that.
    pub fn set_trusted(&mut self, trusted: bool) {
        self.trusted = if trusted { self.origin() } else { None };
    }

    /// The user accepted plain HTTP for exactly this address.
    pub fn trusts(&self, origin: &HostOrigin) -> bool {
        self.trusted.as_ref() == Some(origin)
    }
}

/// A question the user must answer before an action runs.
#[derive(Debug, Clone, PartialEq)]
pub enum Confirm {
    RemoveHost {
        host_id: String,
        label: String,
    },
    /// A choice that relaxes the agent's safeguards.
    DangerOption {
        new_thread: bool,
        option_id: String,
        value: String,
        label: String,
    },
    /// Resubmit a message whose delivery the host could not confirm.
    SendAsNew {
        key: String,
    },
    /// Drop a message that the host did not confirm or did not take.
    ForgetSent {
        key: String,
    },
    /// Stop while messages wait in the queue. Whether the host keeps them depends on the
    /// conversation, so the user is told before stopping.
    Stop {
        queued: usize,
    },
    /// Deleting a conversation, hiding a project or archiving its conversations.
    Work(crate::workbench::WorkConfirm),
    /// A conversation operation of the chat screen, see [`crate::screens::chat_actions`].
    Chat(crate::screens::chat_actions::ChatConfirm),
}

/// What the user does with a message the phone cannot settle alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SentAction {
    Again,
    /// Back into the composer.
    TakeBack,
    Forget,
}

/// Answers being assembled for a questions request.
#[derive(Debug, Clone, Default)]
pub struct QuestionsDraft {
    pub request_id: String,
    /// Selected choice labels per question ID.
    pub chosen: std::collections::BTreeMap<String, Vec<String>>,
    pub free: std::collections::BTreeMap<String, String>,
}

/// What the bottom sheet lists. Each kind lists every entry, so nothing is cut off at the
/// number of buttons a screen has room for.
#[derive(Debug, Clone, PartialEq)]
pub enum Picker {
    /// The values of one option.
    Values { new_thread: bool, option_id: String },
    /// The model sheet of the composer: the first models, the reasoning effort, and every other
    /// option of the open thread or of the new conversation.
    Model { new_thread: bool },
    /// Every choice of one permission request.
    Request { request_id: String },
    /// Every installed agent, for the new conversation.
    Agents,
    /// How the typed message meets the running turn: into it now, or after it.
    SendMode,
    /// A project file or a phone image for the draft.
    Attach { new_thread: bool },
    /// The agent's slash commands, one of which goes in front of the draft.
    Commands { new_thread: bool },
    /// A menu of the open conversation, see [`crate::screens::chat_actions`].
    Chat(crate::screens::chat_actions::ChatSheet),
}

impl Picker {
    /// The new-conversation screen shows this sheet; the chat screen shows the others.
    pub fn on_new_thread(&self) -> bool {
        match self {
            Self::Values { new_thread, .. }
            | Self::Model { new_thread }
            | Self::Attach { new_thread }
            | Self::Commands { new_thread } => *new_thread,
            Self::Request { .. } | Self::SendMode | Self::Chat(_) => false,
            Self::Agents => true,
        }
    }
}

/// An image the viewer shows, named by where its data lives.
#[derive(Debug, Clone, PartialEq)]
pub enum ImageKey {
    Project(String),
    /// The `index`-th inline image of an item of the open thread.
    Item { item_id: String, index: usize },
    /// A phone image attached to a draft.
    Draft { key: String, image_id: String },
    /// The image file in the preview screen.
    Preview,
}

impl ImageKey {
    /// The picture of the conversation it names, which the host may have to send first.
    pub fn picture(&self) -> Option<PictureKey> {
        match self {
            Self::Project(path) => Some(PictureKey::Project(path.clone())),
            Self::Item { item_id, index } => Some(PictureKey::Item {
                item_id: item_id.clone(),
                index: *index,
            }),
            Self::Draft { .. } | Self::Preview => None,
        }
    }
}

#[derive(Default)]
pub struct AppState {
    pub hosts: Vec<HostRecord>,
    pub active: Option<Active>,
    pub pair: PairForm,
    pub screen: Screen,
    pub back: Vec<Screen>,
    /// Timeline items the user expanded (tool calls, reasoning).
    pub expanded: Rc<HashSet<String>>,
    /// Projects of the home tree the user folded, by path.
    pub collapsed: HashSet<String>,
    pub project_sort: ProjectSort,
    /// The file browser was opened to attach a file to this draft key.
    pub attach_to: Option<String>,
    pub toast: Option<Toast>,
    pub confirm: Option<Confirm>,
    pub questions: Option<QuestionsDraft>,
    pub picker: Option<Picker>,
    /// Bumped when the pairing screen is left or reset, so a late pairing answer does not act
    /// on whatever the user is doing now.
    pub pair_generation: u64,
    /// A phone build, with the camera and the system image picker.
    pub phone: bool,
    /// What the scan screen says: aiming help, or why the camera does not run.
    pub scan_status: String,
    /// The draft the image picker was opened for.
    pub image_for: Option<String>,
    /// The image shown full screen.
    pub viewer: Option<ImageKey>,
    /// Bumped whenever something visible changed outside the session.
    pub revision: u64,
    /// Menus, the rename field, the language and the Git tab, see `crate::workbench`.
    pub work: crate::workbench::WorkUi,
    /// The app lock covers everything until the phone's owner opens it.
    pub locked: bool,
    /// Why the app last ended by itself, for the settings page.
    pub exit_report: Option<crate::diagnostics::Report>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Toast {
    pub text: String,
    pub error: bool,
    /// Something goes on, rather than being done.
    pub under_way: bool,
    /// Distinguishes a new toast with the same text from the one on screen.
    pub serial: u64,
}

impl AppState {
    pub fn session(&self) -> Option<&Session> {
        self.active.as_ref().map(|active| &active.session)
    }

    pub fn session_mut(&mut self) -> Option<&mut Session> {
        self.active.as_mut().map(|active| &mut active.session)
    }

    pub fn is_ready(&self) -> bool {
        self.session()
            .is_some_and(|session| session.link() == &Link::Ready)
    }

    /// The options a picker targets: the open thread's or the new conversation's.
    pub fn options(&self, new_thread: bool) -> &[ConfigOption] {
        let Some(session) = self.session() else {
            return &[];
        };
        if new_thread {
            session
                .new_thread
                .options
                .as_ref()
                .map_or(&[][..], |options| &options.options)
        } else {
            session
                .thread
                .as_ref()
                .map_or(&[][..], |thread| &thread.options)
        }
    }

    /// The option the agent is still changing and the value the user asked for.
    pub fn option_change(&self, new_thread: bool) -> Option<(&str, &str)> {
        let session = self.session()?;
        if new_thread {
            let (id, value) = session.new_thread.model_change.as_ref()?;
            Some((id, value))
        } else {
            let change = session.thread.as_ref()?.option_change.as_ref()?;
            Some((&change.option_id, &change.value))
        }
    }

    pub fn show(&mut self, screen: Screen) {
        if self.screen != screen {
            self.back.push(self.screen);
            self.screen = screen;
        }
        self.revision += 1;
    }

    /// Goes back one screen. Returns `false` at the root.
    pub fn go_back(&mut self) -> bool {
        match self.back.pop() {
            Some(screen) => {
                self.screen = screen;
                self.revision += 1;
                true
            }
            None => false,
        }
    }

    pub fn reset_to(&mut self, screen: Screen) {
        self.back.clear();
        self.screen = screen;
        self.revision += 1;
    }

    /// Only root destinations get the dock. The same screen opened from
    /// settings or a project retains its own back stack.
    pub fn tab(&self) -> Option<Tab> {
        if self.back.as_slice() != [Screen::Hosts] || self.active.is_none() {
            return None;
        }
        Tab::ALL.into_iter().find(|tab| tab.screen() == self.screen)
    }

    /// Shows `tab` in place of the tab on screen. `false` when no tab is on screen.
    pub fn switch_tab(&mut self, tab: Tab) -> bool {
        if self.tab().is_none() {
            return false;
        }
        self.screen = tab.screen();
        self.revision += 1;
        true
    }

    pub fn toast(&mut self, text: impl Into<String>, error: bool) {
        self.revision += 1;
        self.toast = Some(Toast {
            text: text.into(),
            error,
            under_way: false,
            serial: self.revision,
        });
    }

    /// A toast about something that goes on.
    pub fn progress(&mut self, text: impl Into<String>) {
        self.toast(text, false);
        if let Some(toast) = self.toast.as_mut() {
            toast.under_way = true;
        }
    }
}

/// What a screen asks the app to do.
#[derive(Debug, Clone, DefaultNone)]
pub enum AppAction {
    None,
    Back,
    // Hosts and pairing
    ConnectHost(String),
    AskRemoveHost(String),
    AddHost,
    /// Add a computer by scanning its QR code right away.
    ScanNewHost,
    SubmitPairing,
    ScanPairing,
    Disconnect,
    // Navigation
    OpenProject(Option<String>),
    OpenThread(String),
    NewThread,
    /// Start a conversation in this project, from the home tree.
    NewThreadIn(String),
    /// Fold or unfold a project of the home tree.
    ToggleProject(String),
    /// Order the home's projects by their latest activity or by name.
    ToggleProjectSort,
    RefreshProjects,
    /// Show a tab of the dock.
    Tab(Tab),
    /// The dock's "+": a new conversation, in the project worked in last.
    NewSession,
    /// The conversations waiting for the user and those running.
    OpenOverview,
    /// The computers, to connect to another.
    OpenHosts,
    MoreThreads,
    OpenFiles,
    // Conversation
    Send(SendMode),
    Stop,
    CancelQueued(String),
    /// Deliver a waiting message into the running turn now.
    SteerQueued(String),
    LoadOlder,
    LoadPictures {
        host: String,
        thread: String,
        cwd: Option<String>,
        in_view: Vec<PictureKey>,
    },
    ToggleItem(String),
    CopyText(String),
    Web(String, crate::services::Web),
    /// Offers a text to other apps.
    ShareText(String),
    /// Shows a text where a part of it can be chosen, in the font of code if it is some.
    SelectText {
        text: String,
        code: bool,
    },
    /// Saves a file of a project on the phone, or offers it to other apps.
    TakeFile {
        cwd: String,
        path: String,
        how: Take,
    },
    TakePicture {
        key: ImageKey,
        how: Take,
    },
    Respond {
        request_id: String,
        resolution: RequestResolution,
    },
    OpenQuestions(String),
    ToggleChoice {
        question_id: String,
        label: String,
    },
    SubmitQuestions,
    DismissQuestions,
    OpenPicker(Picker),
    PickOption {
        new_thread: bool,
        option_id: String,
        value: String,
    },
    ClosePicker,
    ChooseAgent(String),
    PrepareOptions,
    StartThread,
    AttachFile,
    AttachImage,
    DetachFile(String),
    /// Take one phone image off the draft, by its ID.
    DetachImage(String),
    /// Puts the agent's slash command, by name, in front of the draft on screen, in place of a
    /// command typed there. Nothing is sent: the user sends the draft.
    InsertCommand(String),
    /// What to do with the message sent last, which the host did not confirm or did not take.
    Sent(SentAction),
    ViewImage(ImageKey),
    CloseViewer,
    /// Fork, edit, rewind, find, side questions and the other operations of the open
    /// conversation, see [`crate::screens::chat_actions`].
    Chat(crate::screens::chat_actions::ChatAction),
    // Files
    Browse(String),
    PreviewFile(String),
    PreviewDiff(String),
    PickFile(String),
    // Dialogs
    Confirmed,
    Cancelled,
    DismissToast,
    /// Search, management, Git history and settings, see `crate::workbench`.
    Work(crate::workbench::WorkAction),
    /// A choice about this phone, see `crate::prefs`.
    Set(crate::prefs::Pref),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_link_replaces_or_clears_only_a_code_it_supplied() {
        let mut form = PairForm::default();
        form.set_link("https://one.example.test/#pair=1111aaaa".into());
        assert_eq!(form.code, "1111aaaa");
        // An address without a code must not keep the first host's code.
        form.set_link("https://two.example.test/".into());
        assert_eq!(form.code, "");
        form.set_code("2222bbbb".into());
        form.set_link("https://three.example.test".into());
        assert_eq!(form.code, "2222bbbb", "a typed code stays");
        form.set_link("https://four.example.test/#pair=4444dddd".into());
        assert_eq!(form.code, "4444dddd");
    }

    #[test]
    fn a_relay_invitation_is_recognized_and_keeps_typed_codes_out() {
        let mut form = PairForm::default();
        form.set_link("https://one.example.test/#pair=1111aaaa".into());
        form.set_link("https://web.example.test/relay.html#ARCO1.abc".into());
        assert!(form.is_relay());
        assert_eq!(form.code, "", "a code from a direct link does not stay");
        form.set_link("ARCO1.def".into());
        assert!(form.is_relay());
        form.set_link("https://one.example.test/".into());
        assert!(!form.is_relay());
    }

    #[test]
    fn plain_http_trust_belongs_to_one_address() {
        let mut form = PairForm::default();
        form.set_link("http://192.168.1.20:47600/#pair=1111aaaa".into());
        form.set_trusted(true);
        let first = form.origin().unwrap();
        assert!(form.trusts(&first));
        form.set_link("http://192.168.1.30:47600/".into());
        let second = form.origin().unwrap();
        assert!(
            !form.trusts(&second),
            "another address needs its own confirmation"
        );
        form.set_link("http://192.168.1.20:47600/".into());
        assert!(form.trusts(&first));
        form.set_trusted(false);
        assert!(!form.trusts(&first));
    }

    #[test]
    fn sheets_belong_to_the_screen_that_opened_them() {
        assert!(Picker::Agents.on_new_thread());
        assert!(
            !Picker::Request {
                request_id: "r".into()
            }
            .on_new_thread()
        );
        assert!(!Picker::SendMode.on_new_thread());
        assert!(Picker::Model { new_thread: true }.on_new_thread());
        assert!(!Picker::Attach { new_thread: false }.on_new_thread());
        assert!(Picker::Commands { new_thread: true }.on_new_thread());
        assert!(
            !Picker::Values {
                new_thread: false,
                option_id: "model".into()
            }
            .on_new_thread()
        );
    }
}
