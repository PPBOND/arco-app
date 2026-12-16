//! The app shell: screens, navigation, pairing, the host connection and persistence.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::mpsc,
};

use arco_mobile_core::{
    hosts::{HostBook, HostRecord, SecretStore},
    net::{self, Connection, Endpoint, NetEvent},
    now_ms,
    pairing::{self, HostOrigin, PairFailure, PairRequest},
    proto::{RequestBody, RequestResolution, rpc::AuthSession},
    random,
    session::{Draft, Link, NEW_THREAD, NoticeKind, Refusal},
};
use makepad_widgets::*;

use crate::{
    kit::messages::MessagesWidgetRefExt,
    state::{Active, AppAction, AppState, Confirm, PairForm, Picker, QuestionsDraft, Screen},
};

live_design! {
    use link::theme::*;
    use link::shaders::*;
    use link::widgets::*;
    use crate::style::*;
    use crate::screens::hosts::*;
    use crate::screens::pair::*;
    use crate::screens::projects::*;
    use crate::screens::threads::*;
    use crate::screens::chat::*;
    use crate::screens::new_thread::*;
    use crate::screens::files::*;

    App = {{App}} {
        ui: <Root> {
            main_window = <Window> {
                window: { title: "Arco", inner_size: vec2(420, 860) }
                caption_bar = { caption_label = { label = { text: "Arco" } } }
                pass: { clear_color: (ARCO_BG) }
                show_bg: true
                draw_bg: { color: (ARCO_BG) }
                body = <View> {
                    width: Fill, height: Fill
                    flow: Overlay
                    shell = <View> {
                        width: Fill, height: Fill
                        flow: Down
                        header = <View> {
                            width: Fill, height: Fit
                            padding: {left: 6, right: 12, top: 8, bottom: 8}
                            spacing: 6
                            align: {y: 0.5}
                            show_bg: true
                            draw_bg: { color: (ARCO_SURFACE) }
                            back = <IconButton> {
                                draw_icon: { svg_file: dep("crate://self/resources/icons/back.svg") }
                            }
                            logo = <Image> {
                                width: 30, height: 30
                                margin: {left: 6}
                                source: dep("crate://self/resources/arco.png")
                            }
                            <View> {
                                width: Fill, height: Fit
                                flow: Down, spacing: 2
                                padding: {left: 4}
                                title = <TitleText> { width: Fill, draw_text: { wrap: Ellipsis } }
                                subtitle = <MutedText> { width: Fill, draw_text: { wrap: Ellipsis } }
                            }
                            action = <QuietButton> { text: "Disconnect" }
                        }
                        screens = <View> {
                            width: Fill, height: Fill
                            flow: Overlay
                            hosts = <HostsScreen> {}
                            pair = <PairScreen> { visible: false }
                            projects = <ProjectsScreen> { visible: false }
                            threads = <ThreadsScreen> { visible: false }
                            chat = <ChatScreen> { visible: false }
                            new_thread = <NewThreadScreen> { visible: false }
                            files = <FilesScreen> { visible: false }
                            preview = <PreviewScreen> { visible: false }
                        }
                    }
                    toast = <View> {
                        visible: false
                        width: Fill, height: Fill
                        align: {x: 0.5, y: 1.0}
                        padding: {left: 16, right: 16, bottom: 110}
                        card = <RoundedView> {
                            width: Fill, height: Fit
                            padding: 12
                            cursor: Hand
                            draw_bg: { color: #101828E6, border_radius: 8.0 }
                            text = <Label> {
                                width: Fill
                                padding: 0
                                draw_text: { wrap: Word, color: #FFFFFF, text_style: <THEME_FONT_REGULAR> { font_size: 10.5 } }
                            }
                        }
                    }
                    dialog = <View> {
                        visible: false
                        width: Fill, height: Fill
                        flow: Overlay
                        <View> {
                            width: Fill, height: Fill
                            show_bg: true
                            draw_bg: { color: #10182880 }
                        }
                        <View> {
                            width: Fill, height: Fill
                            align: {x: 0.5, y: 0.5}
                            padding: 24
                            <Card> {
                                text = <ArcoText> { width: Fill }
                                <View> {
                                    width: Fill, height: Fit
                                    spacing: 8
                                    align: {x: 1.0}
                                    cancel = <QuietButton> { height: 40, text: "Cancel" }
                                    confirm = <DangerButton> { text: "Continue" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

app_main!(App);

/// Everything the connection thread and pairing threads report back to the UI thread.
enum Inbound {
    Net {
        host_id: String,
        generation: u64,
        event: Box<NetEvent>,
    },
    Paired {
        origin: HostOrigin,
        device_name: String,
        result: Result<AuthSession, PairFailure>,
    },
}

/// Parts of the app that are not drawn.
struct Runtime {
    data_dir: PathBuf,
    book: HostBook,
    secrets: Box<dyn SecretStore>,
    connection: Option<Connection>,
    generation: u64,
    inbox: mpsc::Receiver<Inbound>,
    sender: mpsc::Sender<Inbound>,
    /// The drafts last written for the active host, to skip identical writes.
    saved_drafts: String,
    /// The host this phone saw ready, to record its name once per connection.
    labeled: bool,
}

#[derive(Live, LiveHook)]
pub struct App {
    #[live]
    ui: WidgetRef,
    #[rust]
    state: AppState,
    #[rust]
    runtime: Option<Runtime>,
    #[rust]
    toast_timer: Timer,
    /// The toast the timer belongs to.
    #[rust]
    toast_serial: u64,
}

impl LiveRegister for App {
    fn live_register(cx: &mut Cx) {
        makepad_widgets::live_design(cx);
        cx.link(live_id!(theme), live_id!(theme_desktop_light));
        crate::style::live_design(cx);
        crate::kit::live_design(cx);
        crate::screens::live_design(cx);
    }
}

impl AppMain for App {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event) {
        self.match_event(cx, event);
        let mut scope = Scope::with_data(&mut self.state);
        self.ui.handle_event(cx, event, &mut scope);
    }
}

impl MatchEvent for App {
    fn handle_startup(&mut self, cx: &mut Cx) {
        let data_dir = data_dir(cx);
        let _ = fs::create_dir_all(&data_dir);
        let book = match HostBook::open(&data_dir) {
            Ok(book) => book,
            Err(error) => {
                self.state
                    .toast(format!("Could not read the saved hosts: {error}"), true);
                HostBook::open(&data_dir.join("recovered")).expect("a new host list opens")
            }
        };
        let secrets = crate::secrets::platform_store(&data_dir);
        let (sender, inbox) = mpsc::channel();
        self.state.hosts = book.hosts().to_vec();
        self.state.pair.device_name = default_device_name(cx);
        let last = book
            .hosts()
            .iter()
            .max_by_key(|host| host.last_connected_at.unwrap_or(host.paired_at))
            .map(|host| host.id.clone());
        self.runtime = Some(Runtime {
            data_dir,
            book,
            secrets,
            connection: None,
            generation: 0,
            inbox,
            sender,
            saved_drafts: String::new(),
            labeled: false,
        });
        if let Some(host_id) = last {
            self.connect(&host_id);
        }
        self.refresh(cx);
    }

    fn handle_signal(&mut self, cx: &mut Cx) {
        let Some(runtime) = self.runtime.as_mut() else {
            return;
        };
        let mut inbound = Vec::new();
        while let Ok(message) = runtime.inbox.try_recv() {
            inbound.push(message);
        }
        for message in inbound {
            match message {
                Inbound::Net {
                    host_id,
                    generation,
                    event,
                } => {
                    let current = self
                        .runtime
                        .as_ref()
                        .is_some_and(|runtime| runtime.generation == generation);
                    if let Some(active) = self.state.active.as_mut()
                        && active.record.id == host_id
                        && current
                    {
                        active.session.on_net(*event);
                    }
                }
                Inbound::Paired {
                    origin,
                    device_name,
                    result,
                } => self.on_paired(origin, device_name, result),
            }
        }
        self.refresh(cx);
    }

    fn handle_actions(&mut self, cx: &mut Cx, actions: &Actions) {
        let mut intents = Vec::new();
        for action in actions {
            if let Some(action) = action.as_widget_action() {
                match action.cast::<AppAction>() {
                    AppAction::None => {}
                    intent => intents.push(intent),
                }
            }
        }
        if self.ui.button(ids!(header.back)).clicked(actions) {
            intents.push(AppAction::Back);
        }
        if self.ui.button(ids!(header.action)).clicked(actions) {
            intents.push(AppAction::Disconnect);
        }
        if self.ui.button(ids!(dialog.cancel)).clicked(actions) {
            intents.push(AppAction::Cancelled);
        }
        if self.ui.button(ids!(dialog.confirm)).clicked(actions) {
            intents.push(AppAction::Confirmed);
        }
        if self.ui.view(ids!(toast.card)).finger_up(actions).is_some() {
            intents.push(AppAction::DismissToast);
        }
        if intents.is_empty() {
            return;
        }
        for intent in intents {
            self.dispatch(cx, intent);
        }
        self.refresh(cx);
    }

    fn handle_timer(&mut self, cx: &mut Cx, event: &TimerEvent) {
        if self.toast_timer.is_timer(event).is_some() {
            self.state.toast = None;
            self.refresh(cx);
        }
    }

    fn handle_foreground(&mut self, cx: &mut Cx) {
        if let Some(session) = self.state.session_mut() {
            session.set_visible(true);
        }
        if let Some(connection) = self
            .runtime
            .as_ref()
            .and_then(|runtime| runtime.connection.as_ref())
        {
            connection.reconnect_now();
        }
        self.refresh(cx);
    }

    fn handle_background(&mut self, cx: &mut Cx) {
        if let Some(session) = self.state.session_mut() {
            session.set_visible(false);
        }
        self.refresh(cx);
    }

    // Android pauses the activity before it may stop the process; save drafts and report the
    // screen hidden then, and treat a resume like a return to the foreground.
    fn handle_pause(&mut self, cx: &mut Cx) {
        self.handle_background(cx);
    }

    fn handle_resume(&mut self, cx: &mut Cx) {
        self.handle_foreground(cx);
    }

    fn handle_back_pressed(&mut self, cx: &mut Cx) -> bool {
        let handled = if self.state.confirm.is_some()
            || self.state.picker.is_some()
            || self.state.questions.is_some()
        {
            self.dispatch(cx, AppAction::Cancelled);
            true
        } else if self.state.back.is_empty() {
            false
        } else {
            self.dispatch(cx, AppAction::Back);
            true
        };
        self.refresh(cx);
        handled
    }
}

impl App {
    fn dispatch(&mut self, cx: &mut Cx, intent: AppAction) {
        match intent {
            AppAction::None => {}
            AppAction::Back => self.back(),
            AppAction::ConnectHost(host_id) => {
                let connected = self
                    .state
                    .active
                    .as_ref()
                    .is_some_and(|active| active.record.id == host_id);
                if connected {
                    self.state.show(Screen::Projects);
                } else {
                    self.connect(&host_id);
                }
            }
            AppAction::AskRemoveHost(host_id) => {
                let label = self
                    .state
                    .hosts
                    .iter()
                    .find(|host| host.id == host_id)
                    .map_or_else(String::new, |host| host.label.clone());
                self.state.confirm = Some(Confirm::RemoveHost { host_id, label });
            }
            AppAction::AddHost => {
                self.state.pair = PairForm {
                    device_name: default_device_name(cx),
                    ..Default::default()
                };
                self.state.show(Screen::Pair);
            }
            AppAction::SubmitPairing => self.submit_pairing(),
            AppAction::Disconnect => {
                self.disconnect();
                self.state.reset_to(Screen::Hosts);
            }
            AppAction::OpenProject(project) => {
                if let Some(session) = self.state.session_mut() {
                    session.show_threads(project);
                }
                self.state.show(Screen::Threads);
            }
            AppAction::OpenThread(thread_id) => {
                if let Some(session) = self.state.session_mut() {
                    session.open_thread(&thread_id);
                }
                self.state.expanded.clear();
                self.state.show(Screen::Chat);
            }
            AppAction::NewThread => {
                let project = self
                    .state
                    .session()
                    .and_then(|session| session.list.project.clone());
                if let (Some(project), Some(session)) = (project, self.state.session_mut()) {
                    session.begin_new_thread(&project);
                    self.state.show(Screen::NewThread);
                }
            }
            AppAction::MoreThreads => {
                if let Some(session) = self.state.session_mut() {
                    session.more_threads();
                }
            }
            AppAction::OpenFiles => {
                let project = self
                    .state
                    .session()
                    .and_then(|session| session.list.project.clone());
                if let (Some(project), Some(session)) = (project, self.state.session_mut()) {
                    session.browse(&project, "");
                    self.state.attach_to = None;
                    self.state.show(Screen::Files);
                }
            }
            AppAction::Send => {
                let result = self.state.session_mut().map(|session| session.send());
                self.report(result);
                self.ui.messages(ids!(messages)).follow_end(cx);
            }
            AppAction::Stop => {
                let result = self.state.session_mut().map(|session| session.interrupt());
                self.report(result);
            }
            AppAction::LoadOlder => {
                if let Some(session) = self.state.session_mut() {
                    session.load_older();
                }
            }
            AppAction::ToggleItem(item_id) => {
                if !self.state.expanded.remove(&item_id) {
                    self.state.expanded.insert(item_id);
                }
            }
            AppAction::CopyText(text) => {
                if !text.is_empty() {
                    cx.copy_to_clipboard(&text);
                }
                self.state.toast("Copied", false);
            }
            AppAction::Respond {
                request_id,
                resolution,
            } => {
                let result = self
                    .state
                    .session_mut()
                    .map(|session| session.respond(&request_id, resolution));
                self.report(result);
                self.ui.messages(ids!(messages)).follow_end(cx);
            }
            AppAction::OpenQuestions(request_id) => {
                self.state.questions = Some(QuestionsDraft {
                    request_id,
                    ..Default::default()
                });
            }
            AppAction::ToggleChoice { question_id, label } => {
                self.toggle_choice(&question_id, label)
            }
            AppAction::SubmitQuestions => self.submit_questions(),
            AppAction::DismissQuestions => {
                if let Some(draft) = self.state.questions.take() {
                    let result = self.state.session_mut().map(|session| {
                        session.respond(&draft.request_id, RequestResolution::Cancelled)
                    });
                    self.report(result);
                }
            }
            AppAction::OpenPicker {
                new_thread,
                option_id,
            } => {
                self.state.picker = Some(Picker {
                    new_thread,
                    option_id,
                });
            }
            AppAction::PickOption(value) => {
                if let Some(picker) = self.state.picker.take() {
                    self.apply_option(picker.new_thread, &picker.option_id, &value, false);
                }
            }
            AppAction::ClosePicker => self.state.picker = None,
            AppAction::ChooseAgent(agent_id) => {
                if let Some(session) = self.state.session_mut() {
                    session.choose_agent(&agent_id);
                }
            }
            AppAction::PrepareOptions => {
                if let Some(session) = self.state.session_mut() {
                    session.prepare_new_options();
                }
            }
            AppAction::StartThread => {
                let result = self
                    .state
                    .session_mut()
                    .map(|session| session.start_thread());
                self.report(result);
            }
            AppAction::AttachFile => self.begin_attach(),
            AppAction::DetachFile(path) => {
                let key = self.draft_key();
                if let (Some(key), Some(session)) = (key, self.state.session_mut()) {
                    let files: Vec<String> = match path.is_empty() {
                        true => session
                            .draft(&key)
                            .map(|draft| draft.files.clone())
                            .unwrap_or_default(),
                        false => vec![path],
                    };
                    for file in files {
                        session.detach_file(&key, &file);
                    }
                }
            }
            AppAction::CheckDelivery => {
                if let Some(key) = self.draft_key() {
                    self.state.confirm = Some(Confirm::SendAsNew { key });
                }
            }
            AppAction::Browse(dir) => {
                let cwd = self
                    .state
                    .session()
                    .and_then(|session| session.files.cwd.clone());
                if let (Some(cwd), Some(session)) = (cwd, self.state.session_mut()) {
                    session.browse(&cwd, &dir);
                }
            }
            AppAction::PreviewFile(path) => {
                if let Some(session) = self.state.session_mut() {
                    session.preview_file(&path);
                }
                self.state.show(Screen::Preview);
            }
            AppAction::PreviewDiff(path) => {
                if let Some(session) = self.state.session_mut() {
                    session.preview_diff(&path);
                }
                self.state.show(Screen::Preview);
            }
            AppAction::PickFile(path) => {
                if let Some(key) = self.state.attach_to.take() {
                    if let Some(session) = self.state.session_mut() {
                        session.attach_file(&key, &path);
                    }
                    self.back();
                }
            }
            AppAction::Confirmed => self.confirmed(),
            AppAction::Cancelled => {
                self.state.confirm = None;
                self.state.picker = None;
                self.state.questions = None;
            }
            AppAction::DismissToast => self.state.toast = None,
        }
        self.state.revision += 1;
    }

    fn back(&mut self) {
        let leaving = self.state.screen;
        if !self.state.go_back() {
            return;
        }
        let Some(session) = self.state.session_mut() else {
            return;
        };
        match leaving {
            Screen::Chat => session.close_thread(),
            Screen::Preview => session.close_preview(),
            Screen::Files => self.state.attach_to = None,
            _ => {}
        }
    }

    /// Shows why an action was refused.
    fn report(&mut self, result: Option<Result<(), Refusal>>) {
        if let Some(Err(refusal)) = result {
            self.state.toast(refusal.to_string(), true);
        }
    }

    /// The draft the current screen edits.
    fn draft_key(&self) -> Option<String> {
        match self.state.screen {
            Screen::NewThread => Some(NEW_THREAD.to_owned()),
            Screen::Chat => self
                .state
                .session()
                .and_then(|session| session.thread.as_ref())
                .map(|thread| thread.id.clone()),
            Screen::Files => self.state.attach_to.clone(),
            _ => None,
        }
    }

    fn begin_attach(&mut self) {
        let Some(key) = self.draft_key() else {
            return;
        };
        let Some(session) = self.state.session() else {
            return;
        };
        let cwd = if key == NEW_THREAD {
            session.new_thread.cwd.clone()
        } else {
            session
                .thread
                .as_ref()
                .and_then(|thread| thread.summary.as_ref())
                .and_then(|summary| summary.cwd.clone())
        };
        let Some(cwd) = cwd else {
            return;
        };
        if let Some(session) = self.state.session_mut() {
            session.browse(&cwd, "");
        }
        self.state.attach_to = Some(key);
        self.state.show(Screen::Files);
    }

    fn apply_option(&mut self, new_thread: bool, option_id: &str, value: &str, confirmed: bool) {
        let Some(session) = self.state.session_mut() else {
            return;
        };
        let result = if new_thread {
            session.set_new_option(option_id, value, confirmed)
        } else {
            session.set_option(option_id, value, confirmed)
        };
        match result {
            Err(Refusal::NeedsConfirmation) => {
                let label = self
                    .state
                    .options(new_thread)
                    .iter()
                    .find(|option| option.id == option_id)
                    .and_then(|option| option.choices.iter().find(|choice| choice.value == value))
                    .map_or_else(|| value.to_owned(), |choice| choice.name.clone());
                self.state.confirm = Some(Confirm::DangerOption {
                    new_thread,
                    option_id: option_id.to_owned(),
                    value: value.to_owned(),
                    label,
                });
            }
            other => self.report(Some(other)),
        }
    }

    fn toggle_choice(&mut self, question_id: &str, label: String) {
        let multi = self
            .state
            .questions
            .as_ref()
            .and_then(|draft| {
                let session = self.state.session()?;
                let timeline = session.thread.as_ref()?.timeline.as_ref()?;
                let request = timeline
                    .pending_requests()
                    .find(|request| request.request_id == draft.request_id)?;
                let RequestBody::Questions { questions } = &request.body else {
                    return None;
                };
                questions
                    .iter()
                    .find(|question| question.id == question_id)
                    .map(|question| question.multi_select)
            })
            .unwrap_or(false);
        let Some(draft) = self.state.questions.as_mut() else {
            return;
        };
        let chosen = draft.chosen.entry(question_id.to_owned()).or_default();
        if let Some(position) = chosen.iter().position(|known| *known == label) {
            chosen.remove(position);
        } else if multi {
            chosen.push(label);
        } else {
            *chosen = vec![label];
        }
    }

    fn submit_questions(&mut self) {
        let Some(draft) = self.state.questions.clone() else {
            return;
        };
        let mut answers: BTreeMap<String, Vec<String>> = draft.chosen.clone();
        for (question, text) in &draft.free {
            let text = text.trim();
            if !text.is_empty() {
                answers
                    .entry(question.clone())
                    .or_default()
                    .push(text.to_owned());
            }
        }
        answers.retain(|_, values| !values.is_empty());
        let result = self.state.session_mut().map(|session| {
            session.respond(&draft.request_id, RequestResolution::Answered { answers })
        });
        match result {
            Some(Err(refusal)) => self.state.toast(refusal.to_string(), true),
            _ => self.state.questions = None,
        }
    }

    fn confirmed(&mut self) {
        let Some(confirm) = self.state.confirm.take() else {
            return;
        };
        match confirm {
            Confirm::RemoveHost { host_id, .. } => self.remove_host(&host_id),
            Confirm::DangerOption {
                new_thread,
                option_id,
                value,
                ..
            } => self.apply_option(new_thread, &option_id, &value, true),
            Confirm::SendAsNew { key } => {
                if let Some(session) = self.state.session_mut() {
                    session.release_unknown(&key);
                    let result = if key == NEW_THREAD {
                        session.start_thread()
                    } else {
                        session.send()
                    };
                    self.report(Some(result));
                }
            }
        }
    }

    // --- hosts ------------------------------------------------------------------------------

    fn connect(&mut self, host_id: &str) {
        self.disconnect();
        let Some(runtime) = self.runtime.as_mut() else {
            return;
        };
        let Some(record) = runtime.book.get(host_id).cloned() else {
            return;
        };
        let credential = match runtime.secrets.load(&record.id) {
            Ok(Some(credential)) => credential,
            Ok(None) => {
                self.state.pair = PairForm {
                    link: record.origin.to_string(),
                    device_name: record.device_name.clone(),
                    ..Default::default()
                };
                self.state.toast(
                    "This phone has no valid pairing for that host. Remove it and pair again.",
                    true,
                );
                return;
            }
            Err(error) => {
                self.state.toast(
                    format!("Could not read the saved credential: {error}"),
                    true,
                );
                return;
            }
        };
        runtime.generation += 1;
        let generation = runtime.generation;
        let sender = runtime.sender.clone();
        let tagged = record.id.clone();
        let connection = Connection::start(
            Endpoint::new(record.origin.clone()),
            credential,
            format!("arco-mobile/{}", env!("CARGO_PKG_VERSION")),
            move |event| {
                let _ = sender.send(Inbound::Net {
                    host_id: tagged.clone(),
                    generation,
                    event: Box::new(event),
                });
                SignalToUI::set_ui_signal();
            },
        );
        let connection = match connection {
            Ok(connection) => connection,
            Err(error) => {
                self.state
                    .toast(format!("Could not start the connection: {error}"), true);
                return;
            }
        };
        let mut session = arco_mobile_core::session::Session::new(&record.device_id);
        let drafts = load_drafts(&runtime.data_dir, &record.id);
        runtime.saved_drafts = serde_json::to_string(&drafts).unwrap_or_default();
        session.import_drafts(drafts);
        runtime.connection = Some(connection);
        runtime.labeled = false;
        self.state.active = Some(Active { record, session });
        self.state.expanded.clear();
        self.state.reset_to(Screen::Hosts);
        self.state.show(Screen::Projects);
    }

    fn disconnect(&mut self) {
        self.save_drafts();
        if let Some(runtime) = self.runtime.as_mut() {
            // Dropping stops the thread without waiting for it.
            runtime.connection = None;
            runtime.generation += 1;
        }
        self.state.active = None;
        self.state.picker = None;
        self.state.questions = None;
        self.state.attach_to = None;
    }

    fn remove_host(&mut self, host_id: &str) {
        let ready_here = self.state.active.as_ref().is_some_and(|active| {
            active.record.id == host_id && active.session.link() == &Link::Ready
        });
        if ready_here {
            // The host forgets the device first; the local copy goes once it confirms.
            let result = self.state.session_mut().map(|session| session.revoke());
            self.report(result);
            return;
        }
        if self
            .state
            .active
            .as_ref()
            .is_some_and(|active| active.record.id == host_id)
        {
            self.disconnect();
        }
        self.forget_host(host_id);
        self.state.toast(
            "Removed from this phone. The host still lists the device until you revoke it there under Remote access.",
            false,
        );
    }

    fn forget_host(&mut self, host_id: &str) {
        let Some(runtime) = self.runtime.as_mut() else {
            return;
        };
        if let Err(error) = runtime.book.remove(host_id, runtime.secrets.as_ref()) {
            self.state
                .toast(format!("Could not remove the host: {error}"), true);
            return;
        }
        let _ = fs::remove_file(drafts_path(&runtime.data_dir, host_id));
        self.state.hosts = runtime.book.hosts().to_vec();
        self.state.reset_to(Screen::Hosts);
    }

    fn submit_pairing(&mut self) {
        let Some(runtime) = self.runtime.as_ref() else {
            return;
        };
        let form = &mut self.state.pair;
        if form.busy {
            return;
        }
        let link = match pairing::parse_link(&form.link) {
            Ok(link) => link,
            Err(error) => {
                form.error = Some(error.to_string());
                return;
            }
        };
        if link.origin.is_insecure() && !form.allow_insecure {
            form.error = Some("Confirm that you trust this network first.".into());
            return;
        }
        let typed = form.code.trim();
        let code = if typed.is_empty() {
            link.code.clone().unwrap_or_default()
        } else {
            typed.to_owned()
        };
        let code = match pairing::normalize_code(&code) {
            Ok(code) => code,
            Err(error) => {
                form.error = Some(error.to_string());
                return;
            }
        };
        let device_name = match pairing::normalize_device_name(&form.device_name) {
            Ok(name) => name,
            Err(error) => {
                form.error = Some(error.to_string());
                return;
            }
        };
        if runtime.book.find_origin(&link.origin).is_some() {
            form.error = Some("This host is already paired. Remove it first to pair again.".into());
            return;
        }
        let attempt = format!("{}|{code}|{device_name}", link.origin);
        let proposal = match &form.proposal {
            Some((key, proposal)) if *key == attempt => proposal.clone(),
            _ => {
                let proposal = random::proposed_session();
                form.proposal = Some((attempt, proposal.clone()));
                proposal
            }
        };
        form.busy = true;
        form.error = None;
        let sender = runtime.sender.clone();
        let origin = link.origin;
        let request = PairRequest {
            code,
            device_name: device_name.clone(),
            proposed_session: proposal,
        };
        std::thread::spawn(move || {
            let result = net::pair(&Endpoint::new(origin.clone()), &request);
            let _ = sender.send(Inbound::Paired {
                origin,
                device_name,
                result,
            });
            SignalToUI::set_ui_signal();
        });
    }

    fn on_paired(
        &mut self,
        origin: HostOrigin,
        device_name: String,
        result: Result<AuthSession, PairFailure>,
    ) {
        self.state.pair.busy = false;
        let session = match result {
            Ok(session) => session,
            Err(failure) => {
                self.state.pair.error = Some(failure.to_string());
                return;
            }
        };
        let Some(runtime) = self.runtime.as_mut() else {
            return;
        };
        let Some(device_id) = pairing::device_id(&session.session).map(str::to_owned) else {
            return;
        };
        let record = HostRecord {
            id: random::hex(8),
            label: origin.host().to_owned(),
            origin,
            device_name,
            device_id,
            paired_at: now_ms(),
            last_connected_at: None,
        };
        if let Err(error) =
            runtime
                .book
                .add(record.clone(), &session.session, runtime.secrets.as_ref())
        {
            self.state.pair.error = Some(format!("Could not save the pairing: {error}"));
            return;
        }
        self.state.hosts = runtime.book.hosts().to_vec();
        self.state.pair = PairForm::default();
        self.connect(&record.id);
    }

    // --- after every change -----------------------------------------------------------------

    /// Forwards queued requests, applies session outcomes and redraws.
    fn refresh(&mut self, cx: &mut Cx) {
        self.flush();
        self.apply_outcomes();
        self.flush();
        self.save_drafts();
        self.update_shell(cx);
        self.ui.redraw(cx);
    }

    fn flush(&mut self) {
        let (Some(runtime), Some(active)) = (self.runtime.as_ref(), self.state.active.as_mut())
        else {
            return;
        };
        let outgoing = active.session.take_outbox();
        let mut unsent = Vec::new();
        for request in outgoing {
            let sent = runtime.connection.as_ref().is_some_and(|connection| {
                connection.request(request.id, request.kind, request.text)
            });
            if !sent {
                unsent.push(request.id);
            }
        }
        for id in unsent {
            active.session.on_net(NetEvent::Reply {
                id,
                result: Err(arco_mobile_core::rpc::Failure::NotSent),
            });
        }
    }

    fn apply_outcomes(&mut self) {
        let Some(active) = self.state.active.as_mut() else {
            return;
        };
        let host_id = active.record.id.clone();
        let notices = active.session.take_notices();
        let started = active.session.take_started();
        let revoked = active.session.is_revoked();
        let rejected = active.session.link() == &Link::Rejected;
        let hostname = active.session.info().map(|info| info.hostname.clone());
        if let Some(notice) = notices
            .iter()
            .rev()
            .find(|notice| notice.kind == NoticeKind::Error)
            .or_else(|| notices.last())
        {
            self.state
                .toast(notice.text.clone(), notice.kind == NoticeKind::Error);
        }
        if started.is_some() && self.state.screen == Screen::NewThread {
            self.state.screen = Screen::Chat;
            self.state.expanded.clear();
        }
        if revoked {
            self.disconnect();
            self.forget_host(&host_id);
            self.state.toast(
                "The host revoked this device and it was removed here.",
                false,
            );
            return;
        }
        let Some(runtime) = self.runtime.as_mut() else {
            return;
        };
        if rejected {
            // The host answered 401: the stored credential is dead, so drop it.
            let _ = runtime.secrets.delete(&host_id);
            runtime.connection = None;
            return;
        }
        if let Some(hostname) = hostname
            && !runtime.labeled
        {
            runtime.labeled = true;
            let _ = runtime.book.update(&host_id, |host| {
                host.label = hostname;
                host.last_connected_at = Some(now_ms());
            });
            self.state.hosts = runtime.book.hosts().to_vec();
            if let Some(active) = self.state.active.as_mut()
                && let Some(record) = runtime.book.get(&host_id)
            {
                active.record = record.clone();
            }
        }
    }

    fn save_drafts(&mut self) {
        let (Some(runtime), Some(active)) = (self.runtime.as_mut(), self.state.active.as_ref())
        else {
            return;
        };
        let drafts = active.session.export_drafts();
        let text = serde_json::to_string(&drafts).unwrap_or_default();
        if text == runtime.saved_drafts {
            return;
        }
        let path = drafts_path(&runtime.data_dir, &active.record.id);
        let written = if drafts.is_empty() {
            match fs::remove_file(&path) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
                _ => Ok(()),
            }
        } else {
            fs::write(&path, &text)
        };
        if written.is_ok() {
            runtime.saved_drafts = text;
        }
    }

    fn update_shell(&mut self, cx: &mut Cx) {
        let screen = self.state.screen;
        let screens = [
            (Screen::Hosts, ids!(screens.hosts)),
            (Screen::Pair, ids!(screens.pair)),
            (Screen::Projects, ids!(screens.projects)),
            (Screen::Threads, ids!(screens.threads)),
            (Screen::Chat, ids!(screens.chat)),
            (Screen::NewThread, ids!(screens.new_thread)),
            (Screen::Files, ids!(screens.files)),
            (Screen::Preview, ids!(screens.preview)),
        ];
        for (candidate, id) in screens {
            self.ui.widget(id).set_visible(cx, candidate == screen);
        }
        let (title, subtitle) = self.titles();
        self.ui.label(ids!(header.title)).set_text(cx, &title);
        self.ui.label(ids!(header.subtitle)).set_text(cx, &subtitle);
        self.ui
            .button(ids!(header.back))
            .set_visible(cx, !self.state.back.is_empty());
        self.ui.button(ids!(header.action)).set_visible(
            cx,
            screen == Screen::Projects && self.state.active.is_some(),
        );

        let toast = self.state.toast.clone();
        self.ui.view(ids!(toast)).set_visible(cx, toast.is_some());
        if let Some(toast) = toast {
            self.ui.label(ids!(toast.text)).set_text(cx, &toast.text);
            if toast.serial != self.toast_serial {
                self.toast_serial = toast.serial;
                cx.stop_timer(self.toast_timer);
                self.toast_timer = cx.start_timeout(if toast.error { 6.0 } else { 3.0 });
            }
        }

        let confirm = self.state.confirm.as_ref().map(confirm_text);
        self.ui
            .view(ids!(dialog))
            .set_visible(cx, confirm.is_some());
        if let Some((text, action)) = confirm {
            self.ui.label(ids!(dialog.text)).set_text(cx, &text);
            self.ui.button(ids!(dialog.confirm)).set_text(cx, action);
        }
    }

    fn titles(&self) -> (String, String) {
        let session = self.state.session();
        let link = session.map(|session| match session.link() {
            Link::Ready => "Connected".to_owned(),
            Link::Connecting { attempt: 0 } => "Connecting…".to_owned(),
            Link::Connecting { .. } => "Reconnecting…".to_owned(),
            Link::Offline { reason } => format!("Offline: {reason}"),
            Link::Rejected => "This device was removed by the host. Pair again.".to_owned(),
        });
        let host = self
            .state
            .active
            .as_ref()
            .map_or_else(String::new, |active| active.record.label.clone());
        match self.state.screen {
            Screen::Hosts => ("Arco".to_owned(), "Paired hosts".to_owned()),
            Screen::Pair => ("Pair a host".to_owned(), String::new()),
            Screen::Projects => (host, link.unwrap_or_default()),
            Screen::Threads => {
                let project = session
                    .and_then(|session| session.list.project.as_deref())
                    .map_or("All conversations", |path| {
                        path.rsplit(['/', '\\'])
                            .find(|part| !part.is_empty())
                            .unwrap_or(path)
                    })
                    .to_owned();
                (project, link.unwrap_or_default())
            }
            Screen::Chat => {
                let summary = session
                    .and_then(|session| session.thread.as_ref())
                    .and_then(|thread| thread.summary.as_ref());
                let title = summary.map_or("Conversation", |summary| summary.title.as_str());
                let agent = summary.map_or_else(String::new, |summary| {
                    format!("{} · {}", summary.agent_id, status_text(summary.status))
                });
                let subtitle = match link {
                    Some(link) if link != "Connected" => link,
                    _ => agent,
                };
                (title.to_owned(), subtitle)
            }
            Screen::NewThread => ("New conversation".to_owned(), link.unwrap_or_default()),
            Screen::Files => {
                let cwd = session
                    .and_then(|session| session.files.cwd.clone())
                    .unwrap_or_default();
                ("Files".to_owned(), cwd)
            }
            Screen::Preview => {
                let path = session
                    .and_then(|session| session.files.preview.as_ref())
                    .map_or_else(String::new, |preview| preview.path.clone());
                (path, "Read-only".to_owned())
            }
        }
    }
}

fn status_text(status: arco_mobile_core::proto::ThreadStatus) -> &'static str {
    use arco_mobile_core::proto::ThreadStatus;
    match status {
        ThreadStatus::Idle => "idle",
        ThreadStatus::Running => "working",
        ThreadStatus::AwaitingInput => "waiting for you",
        ThreadStatus::Error => "error",
    }
}

fn confirm_text(confirm: &Confirm) -> (String, &'static str) {
    match confirm {
        Confirm::RemoveHost { label, .. } => (
            format!("Remove {label}? If the host is connected it also revokes this phone there; otherwise revoke it on the host afterwards."),
            "Remove",
        ),
        Confirm::DangerOption { label, .. } => (
            format!("\"{label}\" relaxes the agent's approval or file safeguards on the host. Use it only for work you trust."),
            "Use it",
        ),
        Confirm::SendAsNew { .. } => (
            "The host could not confirm the earlier attempt. Sending again may duplicate it. Check the conversation first.".to_owned(),
            "Send again",
        ),
    }
}

fn data_dir(cx: &Cx) -> PathBuf {
    if let Some(dir) = cx.get_data_dir() {
        return PathBuf::from(dir).join("arco");
    }
    if let Some(dir) = std::env::var_os("ARCO_MOBILE_HOME") {
        return PathBuf::from(dir);
    }
    let base = std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("XDG_DATA_HOME"))
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))
        .unwrap_or_else(std::env::temp_dir);
    base.join("ArcoMobileDev")
}

fn drafts_path(dir: &Path, host_id: &str) -> PathBuf {
    dir.join(format!("drafts-{host_id}.json"))
}

fn load_drafts(dir: &Path, host_id: &str) -> BTreeMap<String, Draft> {
    fs::read(drafts_path(dir, host_id))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn default_device_name(cx: &Cx) -> String {
    match cx.os_type() {
        OsType::Android(params) => format!("Arco Mobile (Android {})", params.android_version),
        OsType::Ios(params) => format!("Arco Mobile ({})", params.device_model),
        _ => "Arco Mobile".to_owned(),
    }
}
