//! What the screens draw from. The app owns one [`AppState`] and lends it to the widget tree
//! through `Scope`, so lists read the open timeline in place instead of copying it.

use std::collections::HashSet;

use arco_mobile_core::{
    hosts::HostRecord,
    proto::{ConfigOption, RequestResolution},
    session::{Link, Session},
};
use makepad_widgets::*;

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
    pub device_name: String,
    /// The user confirmed plain HTTP for this private-network address.
    pub allow_insecure: bool,
    pub busy: bool,
    pub error: Option<String>,
    /// The session proposal is reused while origin, code and name stay the same, so retrying
    /// after a lost answer recovers the device instead of spending another code.
    pub proposal: Option<(String, String)>,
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
    /// Resubmit text whose delivery the host could not confirm.
    SendAsNew {
        key: String,
    },
}

/// Answers being assembled for a questions request.
#[derive(Debug, Clone, Default)]
pub struct QuestionsDraft {
    pub request_id: String,
    /// Selected choice labels per question ID.
    pub chosen: std::collections::BTreeMap<String, Vec<String>>,
    pub free: std::collections::BTreeMap<String, String>,
}

/// Which option list the picker shows.
#[derive(Debug, Clone, PartialEq)]
pub struct Picker {
    pub new_thread: bool,
    pub option_id: String,
}

#[derive(Default)]
pub struct AppState {
    pub hosts: Vec<HostRecord>,
    pub active: Option<Active>,
    pub pair: PairForm,
    pub screen: Screen,
    pub back: Vec<Screen>,
    /// Timeline items the user expanded (tool calls, reasoning).
    pub expanded: HashSet<String>,
    /// The file browser was opened to attach a file to this draft key.
    pub attach_to: Option<String>,
    pub toast: Option<Toast>,
    pub confirm: Option<Confirm>,
    pub questions: Option<QuestionsDraft>,
    pub picker: Option<Picker>,
    /// Bumped whenever something visible changed outside the session.
    pub revision: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Toast {
    pub text: String,
    pub error: bool,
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

    pub fn toast(&mut self, text: impl Into<String>, error: bool) {
        self.revision += 1;
        self.toast = Some(Toast {
            text: text.into(),
            error,
            serial: self.revision,
        });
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
    SubmitPairing,
    Disconnect,
    // Navigation
    OpenProject(Option<String>),
    OpenThread(String),
    NewThread,
    MoreThreads,
    OpenFiles,
    // Conversation
    Send,
    Stop,
    LoadOlder,
    ToggleItem(String),
    CopyText(String),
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
    OpenPicker {
        new_thread: bool,
        option_id: String,
    },
    PickOption(String),
    ClosePicker,
    ChooseAgent(String),
    PrepareOptions,
    StartThread,
    AttachFile,
    DetachFile(String),
    CheckDelivery,
    // Files
    Browse(String),
    PreviewFile(String),
    PreviewDiff(String),
    PickFile(String),
    // Dialogs
    Confirmed,
    Cancelled,
    DismissToast,
}
