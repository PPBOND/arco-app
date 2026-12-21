//! The app shell: screens, navigation, pairing, the host connection and persistence.

use std::{
    collections::{BTreeMap, HashMap},
    fs,
    path::PathBuf,
    sync::mpsc,
    time::Instant,
};

use arco_mobile_core::{
    drafts::DraftStore,
    hosts::{HostBook, HostRecord, RelayHost, SecretStore},
    net::{self, Connection, Endpoint, NetEvent, RelayRoute, Route},
    now_ms,
    pairing::{self, HostOrigin, PairFailure, PairRequest},
    proto::{RequestBody, RequestResolution, rpc::AuthSession},
    random,
    relay::{self, RelayPairFailure, RelaySecret},
    session::{Draft, Link, Notice, NoticeKind, Refusal, Session},
    tr, trf,
};
use makepad_widgets::*;

use crate::{
    kit::{messages::MessagesWidgetRefExt, prompt_input::PromptInputWidgetRefExt},
    platform::{self, CameraAccess, Lifecycle, Picked},
    scan::Scanner,
    screens::{
        chat_actions::{self, ChatAction},
        sheet,
        viewer::ImageViewerWidgetRefExt,
    },
    state::{
        Active, AppAction, AppState, Confirm, PairForm, Picker, ProjectSort, QuestionsDraft,
        Screen, Tab,
    },
    style,
    workbench::WorkAction,
};

fn scan_aim() -> &'static str {
    tr!(
        "把摄像头对准电脑上「远程访问」里显示的二维码。",
        "Point the camera at the QR code in the desktop app's remote access settings."
    )
}

fn scan_ask() -> &'static str {
    tr!(
        "扫码需要摄像头权限。如果没有弹出授权提示，请在系统设置里为 Arco Mobile 打开摄像头，或改为粘贴邀请。",
        "Allow camera access to scan the code. If no prompt appears, turn the camera on for Arco Mobile in the system settings, or paste the invitation instead."
    )
}

fn scan_denied() -> &'static str {
    tr!(
        "Arco Mobile 的摄像头权限已关闭。请在系统设置里打开，或改为粘贴邀请。",
        "Camera access is off for Arco Mobile. Turn it on in the system settings, or paste the invitation instead."
    )
}

/// Coalesce network bursts independently of input and scrolling.
const NET_REDRAW_SECONDS: f64 = 0.016;
const TYPING_SAVE_SECONDS: f64 = 0.25;

live_design! {
    use link::theme::*;
    use link::arco_palette::*;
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
    use crate::screens::scan::*;
    use crate::screens::viewer::*;
    use crate::screens::menu::*;
    use crate::screens::search::*;
    use crate::screens::archived::*;
    use crate::screens::settings::*;
    use crate::screens::git::*;
    use crate::screens::folders::*;
    use crate::screens::usage::*;
    use crate::screens::changes::*;
    use crate::screens::chrome::*;
    use crate::screens::overview::*;

    App = {{App}} {
        ui: <Root> {
            main_window = <Window> {
                window: { title: "Arco", inner_size: vec2(420, 860) }
                caption_bar = { caption_label = { label = { text: "Arco" } } }
                pass: { clear_color: (ARCO_BG) }
                show_bg: true
                draw_bg: { color: (ARCO_BG) }
                // Keep the window's KeyboardView: it lifts the composer above the soft keyboard.
                body = {
                    width: Fill, height: Fill
                    flow: Overlay
                    keyboard_min_shift: 30
                    shell = <View> {
                        width: Fill, height: Fill
                        flow: Down
                        // Like Kettu: a round back button, the title and its context centred, and
                        // at most one action on the right.
                        // Kettu's top bar: a glass back button, the title and its context
                        // centred on two lines, and one glass button or action on the right.
                        header = <View> {
                            width: Fill, height: Fit
                            flow: Down
                            // Settings tints it like its grey page, as Kettu's top bar does.
                            show_bg: true
                            draw_bg: { color: (ARCO_BG) }
                            <View> {
                                width: Fill, height: 52
                                padding: {left: 8, right: 8}
                                spacing: 4
                                align: {y: 0.5}
                                back = <GlassButton> {
                                    draw_icon: { svg_file: dep("crate://self/resources/icons/back.svg") }
                                }
                                // In a conversation the title opens its menu, marked by a chevron.
                                title_box = <View> {
                                    width: Fill, height: Fit
                                    flow: Down, spacing: 1
                                    padding: {left: 6, right: 6}
                                    cursor: Hand
                                    <View> {
                                        width: Fill, height: Fit
                                        spacing: 5
                                        align: {x: 0.5, y: 0.5}
                                        title = <Label> {
                                            width: Fit
                                            padding: 0
                                            flow: Right, draw_text: { color: (ARCO_TEXT), text_style: <ConversationStrong> { font_size: 11.6 } }
                                        }
                                        title_mark = <View> {
                                            visible: false
                                            width: 16, height: 16
                                            align: {x: 0.5, y: 0.5}
                                            show_bg: true
                                            draw_bg: {
                                                fn pixel(self) -> vec4 {
                                                    let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                                                    sdf.circle(self.rect_size.x * 0.5, self.rect_size.y * 0.5, self.rect_size.x * 0.5);
                                                    sdf.fill(#00000000);
                                                    return sdf.result;
                                                }
                                            }
                                            <Icon> {
                                                icon_walk: { width: 9, height: Fit }
                                                draw_icon: { svg_file: dep("crate://self/resources/icons/down.svg"), color: (ARCO_MUTED) }
                                            }
                                        }
                                    }
                                    subtitle = <Label> {
                                        width: Fill
                                        padding: 0
                                        align: {x: 0.5}
                                        flow: Right, draw_text: { color: (ARCO_MUTED), text_style: <THEME_FONT_REGULAR> { font_size: 8.6 } }
                                    }
                                }
                                action = <ChipButton> {}
                                // Search, settings and the project menu, see `crate::workbench`.
                                search = <ToolbarButton> {
                                    visible: false
                                    icon_walk: { width: Fit, height: 15 }
                                    draw_icon: { svg_file: dep("crate://self/resources/icons/search.svg") }
                                }
                                settings = <ToolbarButton> {
                                    visible: false
                                    icon_walk: { width: 16, height: Fit }
                                    draw_icon: { svg_file: dep("crate://self/resources/icons/settings.svg") }
                                }
                                more = <ToolbarButton> {
                                    visible: false
                                    icon_walk: { width: 15, height: Fit }
                                    draw_icon: { svg_file: dep("crate://self/resources/icons/more.svg") }
                                }
                                files = <ToolbarButton> {
                                    visible: false
                                    icon_walk: { width: 16, height: Fit }
                                    draw_icon: { svg_file: dep("crate://self/resources/icons/folder.svg") }
                                }
                                balance = <View> { width: 42, height: 42 }
                            }
                            rule = <View> {
                                visible: false
                                width: Fill, height: 1
                                show_bg: true
                                draw_bg: { color: (ARCO_HAIRLINE_SOFT) }
                            }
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
                            scan = <ScanScreen> { visible: false }
                            search = <SearchScreen> { visible: false }
                            archived = <ArchivedScreen> { visible: false }
                            settings = <SettingsScreen> { visible: false }
                            git_log = <GitLogScreen> { visible: false }
                            commit = <CommitScreen> { visible: false }
                            commit_diff = <CommitDiffScreen> { visible: false }
                            folders = <FoldersScreen> { visible: false }
                            usage = <UsageScreen> { visible: false }
                            thread_usage = <UsageScreen> { visible: false, thread: true }
                            changes = <ChangesScreen> { visible: false }
                            overview = <OverviewScreen> { visible: false }
                        }
                    }
                    // The top bar and the dock of a computer's tabs, over the tab on screen.
                    chrome = <MainChrome> { visible: false }
                    // Menus and the rename field over any screen.
                    work_layer = <WorkLayer> {}
                    toast = <View> {
                        visible: false
                        width: Fill, height: Fill
                        align: {x: 0.5, y: 1.0}
                        padding: {left: 16, right: 16, bottom: 110}
                        card = <RoundedView> {
                            width: Fill, height: Fit
                            padding: {left: 16, right: 16, top: 13, bottom: 13}
                            cursor: Hand
                            draw_bg: { color: #x1F1F1FEE, border_radius: 7.0 }
                            text = <Label> {
                                width: Fill
                                padding: 0
                                draw_text: { color: #FFFFFF, text_style: <THEME_FONT_REGULAR> { font_size: 10.0, line_spacing: 1.35 } }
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
                            draw_bg: { color: (ARCO_SCRIM) }
                        }
                        <View> {
                            width: Fill, height: Fill
                            align: {x: 0.5, y: 0.5}
                            padding: 22
                            <Card> {
                                padding: 20, spacing: 16
                                draw_bg: { border_radius: 10.0 }
                                text = <ArcoText> { width: Fill }
                                <View> {
                                    width: Fill, height: Fit
                                    spacing: 10
                                    cancel = <QuietButton> { width: Fill, height: 46 }
                                    confirm = <DangerButton> { width: Fill, height: 46 }
                                }
                            }
                        }
                    }
                    viewer = <ImageViewer> {}
                }
            }
        }
    }
}

app_main!(App);

/// Results the pairing threads report back to the UI thread.
enum Inbound {
    Paired {
        origin: HostOrigin,
        device_name: String,
        /// The pairing screen generation that asked, see [`AppState::pair_generation`].
        generation: u64,
        result: Result<AuthSession, PairFailure>,
    },
    /// A relay pairing has its encrypted channel: both screens show these code groups now.
    RelayCode {
        host_id: String,
        generation: u64,
        code: String,
    },
    /// The computer answered a relay pairing, or the pairing ended without an answer.
    RelayPaired {
        host_id: String,
        generation: u64,
        result: Result<String, RelayPairFailure>,
    },
}

/// Parts of the app that are not drawn.
struct Runtime {
    device_model: Option<String>,
    data_dir: PathBuf,
    book: HostBook,
    secrets: Box<dyn SecretStore>,
    connection: Option<Connection>,
    generation: u64,
    inbox: mpsc::Receiver<Inbound>,
    sender: mpsc::Sender<Inbound>,
    /// The drafts and receipts file of the active host.
    drafts: Option<DraftStore>,
    /// The session's drafts revision last written, to skip identical writes.
    saved_revision: Option<u64>,
    /// A failed draft write was shown once; the next success resets it.
    save_reported: bool,
    /// The host this phone saw ready, to record its name once per connection.
    labeled: bool,
    /// The host's 401 was acted on for this connection.
    rejection_handled: bool,
    /// Drafts a disconnect could not write, by host: they hold text an edit or a queued message
    /// took back from the host, so they wait here for the next connection to that host.
    unsaved: HashMap<String, BTreeMap<String, Draft>>,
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
    /// A redraw postponed by [`NET_REDRAW_SECONDS`].
    #[rust]
    redraw_timer: Timer,
    #[rust]
    draft_timer: Timer,
    #[rust]
    drawn_controls: Option<(u64, u64)>,
    #[rust]
    scanner: Scanner,
    /// Polls the camera permission while the scan screen waits for it.
    #[rust]
    scan_timer: Timer,
    #[rust]
    scan_texture: Option<Texture>,
    #[rust]
    last_net_redraw: Option<Instant>,
    #[rust]
    drawn_context: Option<arco_mobile_core::session::ActionContext>,
    #[rust]
    pressed_context: Option<arco_mobile_core::session::ActionContext>,
    /// The header is tinted for the grey settings page.
    #[rust]
    header_desk: Option<bool>,
    /// The frame of a computer's tabs is on screen.
    #[rust]
    chrome_on: Option<bool>,
}

impl LiveRegister for App {
    fn live_register(cx: &mut Cx) {
        makepad_widgets::live_design(cx);
        cx.link(live_id!(theme), live_id!(theme_desktop_light));
        crate::palette_light::live_design(cx);
        crate::palette_dark::live_design(cx);
        cx.link(live_id!(arco_palette), live_id!(arco_light));
        crate::style::live_design(cx);
        crate::kit::live_design(cx);
        crate::screens::live_design(cx);
    }
}

impl AppMain for App {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event) {
        let modal = self.state.confirm.is_some();
        if matches!(event, Event::Draw(_)) {
            let controls = self.state.session().map(|s| {
                (self.runtime.as_ref().map_or(0, |r| r.generation), s.controls_revision())
            });
            if controls != self.drawn_controls {
                self.drawn_context = self.state.session().map(|s| s.action_context());
                self.drawn_controls = controls;
            }
        }
        if matches!(event, Event::MouseDown(_) | Event::KeyDown(_))
            || matches!(event,Event::TouchUpdate(update) if update.touches.iter().any(|t| matches!(t.state,makepad_platform::event::TouchState::Start)))
        {
            self.pressed_context = self.drawn_context.clone();
        }
        self.match_event(cx, event);
        match event {
            Event::WindowGeomChange(_) => self.apply_safe_area(cx),
            Event::VideoInputs(inputs) => {
                let waiting = self.state.screen == Screen::Scan
                    && platform::camera_access() == CameraAccess::Granted;
                self.scanner.set_cameras(cx, inputs.descs.clone(), waiting);
            }
            _ => {}
        }
        let mut scope = Scope::with_data(&mut self.state);
        if modal
            && (event.requires_visibility()
                || matches!(
                    event,
                    Event::MouseUp(_)
                        | Event::KeyDown(_)
                        | Event::KeyUp(_)
                        | Event::TextInput(_)
                        | Event::Actions(_)
                ))
        {
            self.ui
                .view(ids!(dialog))
                .handle_event(cx, event, &mut scope);
            return;
        }
        self.ui.handle_event(cx, event, &mut scope);
        // Bound the loss window even if typing never pauses. Submit, background
        // and disconnect still flush synchronously without waiting for this timer.
        if matches!(event, Event::Actions(_)) && self.draft_timer.is_empty()
            && let (Some(runtime), Some(session)) = (&self.runtime, self.state.session())
            && runtime.saved_revision != Some(session.drafts_revision())
        {
            self.draft_timer = cx.start_timeout(TYPING_SAVE_SECONDS);
        }
        if matches!(event, Event::Shutdown) {
            self.save_typed_drafts();
        }
    }
}

impl MatchEvent for App {
    fn handle_startup(&mut self, cx: &mut Cx) {
        let data_dir = data_dir(cx);
        let _ = fs::create_dir_all(&data_dir);
        // A language chosen in Settings, or else the phone's: Chinese unless it prefers another.
        self.state.work.language = crate::workbench::load_language(&data_dir);
        crate::workbench::apply_language(self.state.work.language);
        self.state.work.appearance = crate::workbench::load_appearance(&data_dir);
        self.apply_appearance(cx);
        let book = match HostBook::open(&data_dir) {
            Ok(book) => book,
            Err(error) => {
                self.state.toast(
                    trf!(
                        "无法读取已保存的电脑：{error}",
                        "Could not read the saved hosts: {error}"
                    ),
                    true,
                );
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
            device_model: platform::device_model(cx),
            data_dir,
            book,
            secrets,
            connection: None,
            generation: 0,
            inbox,
            sender,
            drafts: None,
            saved_revision: None,
            save_reported: false,
            labeled: false,
            rejection_handled: false,
            unsaved: HashMap::new(),
        });
        if let Some(host_id) = last {
            self.connect(&host_id);
            // Automatic connection populates the launcher's shortcuts without
            // navigating away. Explicit connection still opens the full list.
            if self.state.active.is_some() {
                self.state.reset_to(Screen::Hosts);
            }
        }
        self.state.phone = platform::is_phone();
        platform::observe_lifecycle();
        self.apply_safe_area(cx);
        self.refresh(cx);
    }

    fn handle_signal(&mut self, cx: &mut Cx) {
        if platform::take_appearance_change() {
            self.apply_appearance(cx);
            self.refresh(cx);
        }
        let Some(runtime) = self.runtime.as_mut() else {
            return;
        };
        let events = runtime
            .connection
            .as_ref()
            .map_or_else(Vec::new, Connection::take_events);
        let mut paired = Vec::new();
        let mut relay_codes = Vec::new();
        let mut relay_paired = Vec::new();
        while let Ok(message) = runtime.inbox.try_recv() {
            match message {
                Inbound::Paired {
                    origin,
                    device_name,
                    generation,
                    result,
                } => paired.push((origin, device_name, generation, result)),
                Inbound::RelayCode {
                    host_id,
                    generation,
                    code,
                } => relay_codes.push((host_id, generation, code)),
                Inbound::RelayPaired {
                    host_id,
                    generation,
                    result,
                } => relay_paired.push((host_id, generation, result)),
            }
        }
        let incoming = !events.is_empty()
            || !paired.is_empty()
            || !relay_codes.is_empty()
            || !relay_paired.is_empty();
        let mut text_only = false;
        if !events.is_empty()
            && let Some(active) = self.state.active.as_mut()
        {
            // One batch: a long backlog reloads the thread instead of replaying every delta.
            let watching = self.state.confirm.is_some() || self.state.questions.is_some()
                || matches!(self.state.picker, Some(Picker::Request { .. }));
            let previous = watching.then(|| active.session.action_context());
            let controls = active.session.controls_revision();
            let streaming = events.iter().all(NetEvent::is_text_delta);
            active.session.on_net_batch(events);
            // A gap or a backlog can enqueue a reopen even in a batch of deltas.
            text_only = streaming && controls == active.session.controls_revision()
                && paired.is_empty() && relay_codes.is_empty() && relay_paired.is_empty();
            if !text_only && previous.is_some_and(|old| old != active.session.action_context()) {
                // An edit from a message was asked about the history then on screen.
                if matches!(
                    self.state.confirm,
                    Some(Confirm::Stop { .. } | Confirm::DangerOption { .. } | Confirm::Chat(_))
                ) {
                    self.state.confirm = None;
                    self.state.toast(
                        tr!(
                            "会话状态已变化，请重新确认。",
                            "The conversation changed. Please confirm again."
                        ),
                        false,
                    );
                }
                self.state.questions = None;
                if matches!(self.state.picker, Some(Picker::Request { .. })) {
                    self.state.picker = None;
                }
            }
        }
        for (origin, device_name, generation, result) in paired {
            self.on_paired(cx, origin, device_name, generation, result);
        }
        for (_, generation, code) in relay_codes {
            if generation == self.state.pair_generation && self.state.screen == Screen::Pair {
                self.state.pair.code_groups = Some(code);
                self.state.revision += 1;
            }
        }
        for (host_id, generation, result) in relay_paired {
            self.on_relay_paired(cx, &host_id, generation, result);
        }
        let platform = self.collect_platform(cx);
        if !platform && !incoming {
            return;
        }
        if platform || !text_only {
            self.settle(cx);
        }
        self.redraw_soon(cx);
    }

    fn handle_actions(&mut self, cx: &mut Cx, actions: &Actions) {
        if self.state.confirm.is_some() {
            if self.ui.button(ids!(dialog.cancel)).clicked(actions) {
                self.dispatch(cx, AppAction::Cancelled);
            } else if self.ui.button(ids!(dialog.confirm)).clicked(actions) {
                self.dispatch(cx, AppAction::Confirmed);
            } else {
                return;
            }
            self.refresh(cx);
            return;
        }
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
            intents.push(match self.state.screen {
                Screen::Usage | Screen::ThreadUsage => AppAction::Work(WorkAction::RefreshUsage),
                _ => AppAction::Disconnect,
            });
        }
        if self.ui.button(ids!(header.files)).clicked(actions) {
            intents.push(AppAction::OpenFiles);
        }
        let project = self
            .state
            .session()
            .and_then(|session| session.list.project.clone())
            .filter(|_| self.state.screen == Screen::Threads);
        if self.ui.button(ids!(header.search)).clicked(actions) {
            intents.push(AppAction::Work(WorkAction::OpenSearch(project.clone())));
        }
        if self.ui.button(ids!(header.settings)).clicked(actions) {
            intents.push(AppAction::Work(WorkAction::OpenSettings));
        }
        if self.ui.button(ids!(header.more)).clicked(actions)
            && let Some(project) = project
        {
            intents.push(AppAction::Work(WorkAction::ProjectMenu(project)));
        }
        if self.state.screen == Screen::Chat
            && self
                .ui
                .view(ids!(header.title_box))
                .finger_up(actions)
                .is_some_and(|up| up.was_tap())
        {
            intents.push(chat_actions::conversation_menu());
        }
        if self.ui.view(ids!(toast.card)).finger_up(actions).is_some() {
            intents.push(AppAction::DismissToast);
        }
        if intents.is_empty() {
            return;
        }
        for intent in intents {
            if self.state.confirm.is_some() {
                break;
            }
            if matches!(
                intent,
                AppAction::Stop
                    | AppAction::Respond { .. }
                    | AppAction::OpenQuestions(_)
                    | AppAction::SubmitQuestions
                    | AppAction::DismissQuestions
                    | AppAction::PickOption { .. }
                    | AppAction::OpenPicker(Picker::Request { .. })
                    | AppAction::CancelQueued(_)
                    | AppAction::SteerQueued(_)
                    | AppAction::Chat(ChatAction::EditQueued(_))
                    | AppAction::Send(_)
                    | AppAction::StartThread
            ) && self.pressed_context != self.state.session().map(|s| s.action_context())
            {
                self.state.toast(
                    tr!(
                        "会话已更新，请重新操作。",
                        "The conversation changed. Try again."
                    ),
                    false,
                );
                break;
            }
            self.dispatch(cx, intent);
        }
        self.refresh(cx);
    }

    fn handle_timer(&mut self, cx: &mut Cx, event: &TimerEvent) {
        if self.draft_timer.is_timer(event).is_some() {
            self.draft_timer = Timer::default();
            if let Err(error) = self.save_drafts(false) {
                self.report_save_error(error);
                self.update_shell(cx);
                self.ui.redraw(cx);
            }
        }
        if self.toast_timer.is_timer(event).is_some() {
            self.state.toast = None;
            self.refresh(cx);
        }
        if self.redraw_timer.is_timer(event).is_some() {
            self.redraw_timer = Timer::default();
            self.last_net_redraw = Some(Instant::now());
            self.ui.redraw(cx);
        }
        if self.scan_timer.is_timer(event).is_some() {
            self.poll_camera(cx);
        }
    }

    fn handle_foreground(&mut self, cx: &mut Cx) {
        self.apply_appearance(cx);
        if let Some(session) = self.state.session_mut() {
            session.set_visible(true);
        }
        if self.state.screen == Screen::Scan {
            self.poll_camera(cx);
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
        // An invitation is a secret until it expires: never leave it on screen in the
        // background, where the app switcher can show it.
        if self.state.pair.is_relay() && !self.state.pair.busy {
            self.state.pair.link.clear();
        }
        // The system takes the camera from a background app; the scan restarts on return.
        self.scanner.stop(cx);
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
        let handled = if self.state.viewer.is_some() {
            self.dispatch(cx, AppAction::CloseViewer);
            true
        } else if self.state.confirm.is_none() && crate::workbench::has_overlay(&self.state) {
            self.dispatch(cx, AppAction::Work(WorkAction::CloseOverlay));
            true
        } else if self.state.confirm.is_some()
            || self.state.picker.is_some()
            || self.state.questions.is_some()
        {
            self.dispatch(cx, AppAction::Cancelled);
            true
        } else if chat_actions::close_panel(&mut self.state) {
            true
        } else if self.state.back.is_empty() {
            false
        } else {
            self.dispatch(cx, AppAction::Back);
            true
        };
        self.refresh(cx);
        if !handled {
            // Nothing left to close: leave like other apps. The patched activity no longer runs
            // Android's default action before asking the app (see android/README.md).
            platform::move_task_to_back();
        }
        handled
    }
}

impl App {
    fn apply_appearance(&mut self, cx: &mut Cx) {
        let dark = self.state.work.appearance.resolve(platform::system_dark());
        platform::set_dark_bars(dark);
        if style::is_dark() == dark {
            return;
        }
        style::set_dark(dark);
        self.state.revision += 1;
        let (palette, theme) = if dark {
            (live_id!(arco_dark), live_id!(theme_desktop_dark))
        } else {
            (live_id!(arco_light), live_id!(theme_desktop_light))
        };
        cx.link(live_id!(arco_palette), palette);
        cx.link(live_id!(theme), theme);
        // Reapply the live templates in place, including recycled PortalList rows.
        cx.live_expand();
        self.update_main(cx);
        self.header_desk = None;
        self.chrome_on = None;
        self.apply_safe_area(cx);
        cx.redraw_all();
    }

    fn dispatch(&mut self, cx: &mut Cx, intent: AppAction) {
        match intent {
            AppAction::None => {}
            AppAction::Back => self.back(cx),
            AppAction::ConnectHost(host_id) => {
                let connected = self
                    .state
                    .active
                    .as_ref()
                    .is_some_and(|active| active.record.id == host_id);
                if connected {
                    self.state.reset_to(Screen::Hosts);
                    self.state.show(Tab::Sessions.screen());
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
                self.state.pair_generation += 1;
                self.state.pair = PairForm {
                    device_name: default_device_name(cx),
                    ..Default::default()
                };
                self.state.show(Screen::Pair);
            }
            AppAction::ScanNewHost => {
                // The pairing form sits under the camera, so a scan lands on it.
                self.dispatch(cx, AppAction::AddHost);
                self.dispatch(cx, AppAction::ScanPairing);
            }
            AppAction::SubmitPairing => self.submit_pairing(),
            AppAction::ScanPairing => {
                self.state.show(Screen::Scan);
                self.begin_scan(cx);
            }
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
                // A conversation menu can open its parent or a sub-conversation.
                self.state.picker = None;
                self.state.expanded = Default::default();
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
            AppAction::NewThreadIn(project) => {
                if let Some(session) = self.state.session_mut() {
                    session.begin_new_thread(&project);
                    self.state.show(Screen::NewThread);
                }
            }
            AppAction::ToggleProject(project) => {
                if !self.state.collapsed.remove(&project) {
                    self.state.collapsed.insert(project);
                }
            }
            AppAction::RefreshProjects => {
                if let Some(s)=self.state.session_mut() && !s.loading_projects() { s.refresh(); }
            }
            AppAction::ToggleProjectSort => {
                self.state.project_sort = match self.state.project_sort {
                    ProjectSort::Recent => ProjectSort::Name,
                    ProjectSort::Name => ProjectSort::Recent,
                };
                self.state.revision += 1;
            }
            AppAction::Tab(tab) => self.open_tab(tab),
            AppAction::NewSession => self.new_session(),
            AppAction::OpenOverview => {
                if self.state.screen == Screen::Hosts && self.state.active.is_some() {
                    self.state.show(Tab::Sessions.screen());
                } else {
                    self.open_tab(Tab::Sessions);
                }
            }
            AppAction::OpenHosts => {
                let leaving = self.state.screen;
                crate::workbench::left(&mut self.state, leaving);
                self.state.reset_to(Screen::Hosts);
            }
            AppAction::MoreThreads => {
                if let Some(session) = self.state.session_mut() {
                    session.more_threads();
                }
            }
            AppAction::OpenFiles => {
                // The files of the conversation on screen, or of the project page.
                let project = self.state.session().and_then(|session| {
                    let thread_cwd = session
                        .thread
                        .as_ref()
                        .and_then(|thread| thread.summary.as_ref())
                        .and_then(|summary| summary.cwd.clone());
                    match self.state.screen {
                        Screen::Chat => thread_cwd,
                        _ => session.list.project.clone(),
                    }
                });
                if let (Some(project), Some(session)) = (project, self.state.session_mut()) {
                    session.browse(&project, "");
                    self.state.attach_to = None;
                    self.state.show(Screen::Files);
                }
            }
            AppAction::Send(mode) => {
                if self.state.picker == Some(Picker::SendMode) {
                    self.state.picker = None;
                }
                let result = self
                    .state
                    .session_mut()
                    .map(|session| session.send_as(mode));
                self.report(result);
                self.ui.messages(ids!(messages)).follow_end(cx);
            }
            AppAction::SteerQueued(queue_id) => {
                let result = self
                    .state
                    .session_mut()
                    .map(|session| session.steer_queued(&queue_id));
                self.report(result);
            }
            AppAction::Stop => {
                if let Some(thread) = self
                    .state
                    .session()
                    .and_then(|session| session.thread.as_ref())
                    .filter(|thread| thread.confirm_stop())
                {
                    let queued = thread.queue.len();
                    self.state.confirm = Some(Confirm::Stop { queued });
                } else {
                    let result = self.state.session_mut().map(|session| session.interrupt());
                    self.report(result);
                }
            }
            AppAction::CancelQueued(queue_id) => {
                let result = self
                    .state
                    .session_mut()
                    .map(|session| session.cancel_queued(&queue_id));
                self.report(result);
            }
            AppAction::LoadPictures {
                host,
                thread,
                cwd,
                paths,
            } => {
                if self.state.screen == Screen::Chat
                    && let Some(active) = self.state.active.as_mut().filter(|a| a.record.id == host)
                {
                    active.session.load_chat_pictures(&thread, &cwd, &paths);
                }
            }
            AppAction::LoadOlder => {
                if let Some(session) = self.state.session_mut() {
                    session.load_older();
                }
            }
            AppAction::ToggleItem(item_id) => {
                let expanded = std::rc::Rc::make_mut(&mut self.state.expanded);
                if !expanded.remove(&item_id) {
                    expanded.insert(item_id);
                }
            }
            AppAction::CopyText(text) => {
                if !text.is_empty() {
                    cx.copy_to_clipboard(&text);
                }
                // Copy is an entry of a line's menu.
                if matches!(self.state.picker, Some(Picker::Chat(_))) {
                    self.state.picker = None;
                }
                self.state.toast(tr!("已复制", "Copied"), false);
            }
            AppAction::Respond {
                request_id,
                resolution,
            } => {
                let result = self
                    .state
                    .session_mut()
                    .map(|session| session.respond(&request_id, resolution));
                if matches!(result, Some(Ok(())))
                    && matches!(&self.state.picker, Some(Picker::Request { request_id: open }) if *open == request_id)
                {
                    self.state.picker = None;
                }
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
            AppAction::OpenPicker(picker) => self.state.picker = Some(picker),
            AppAction::PickOption {
                new_thread,
                option_id,
                value,
            } => {
                // The model sheet stays open while the effort moves, like Kettu's menu; any
                // other choice closes it.
                let effort = arco_mobile_core::options::roles(self.state.options(new_thread))
                    .effort
                    .is_some_and(|effort| effort.id == option_id);
                if !(effort && matches!(self.state.picker, Some(Picker::Model { .. }))) {
                    self.state.picker = None;
                }
                self.apply_option(new_thread, &option_id, &value, false);
            }
            AppAction::ClosePicker => self.state.picker = None,
            AppAction::ChooseAgent(agent_id) => {
                if self.state.picker == Some(Picker::Agents) {
                    self.state.picker = None;
                }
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
            AppAction::AttachFile => {
                self.state.picker = None;
                self.begin_attach();
            }
            AppAction::AttachImage => {
                self.state.picker = None;
                if let Some(key) = self.draft_key() {
                    self.state.image_for = Some(key);
                    platform::pick_image();
                }
            }
            AppAction::DetachFile(path) => {
                let key = self.draft_key();
                if let (Some(key), Some(session)) = (key, self.state.session_mut()) {
                    if path.is_empty() {
                        session.clear_attachments(&key);
                    } else {
                        session.detach_file(&key, &path);
                    }
                }
            }
            AppAction::DetachImage(image_id) => {
                let key = self.draft_key();
                if let (Some(key), Some(session)) = (key, self.state.session_mut()) {
                    session.detach_image(&key, &image_id);
                }
            }
            AppAction::InsertCommand(name) => {
                self.state.picker = None;
                let new_thread = self.state.screen == Screen::NewThread;
                let commands = crate::screens::sheet::commands(&self.state, new_thread);
                let draft = self.draft_key().and_then(|key| {
                    let session = self.state.session()?;
                    let text = session.draft(&key).map_or("", |draft| draft.text.as_str());
                    let text = crate::screens::sheet::with_command(text, &name, commands);
                    Some((key, text))
                });
                if let (Some((key, text)), Some(session)) = (draft, self.state.session_mut()) {
                    session.set_draft_text(&key, &text);
                }
            }
            AppAction::ViewImage(key) => self.state.viewer = Some(key),
            AppAction::CloseViewer => {
                self.state.viewer = None;
                self.ui.image_viewer(ids!(viewer)).release(cx);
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
                    self.back(cx);
                }
            }
            AppAction::Chat(action) => {
                if let Some(next) = chat_actions::dispatch(&mut self.state, action) {
                    self.dispatch(cx, next);
                }
            }
            AppAction::Confirmed => self.confirmed(),
            AppAction::Cancelled => {
                self.state.confirm = None;
                self.state.picker = None;
                self.state.questions = None;
            }
            AppAction::DismissToast => self.state.toast = None,
            AppAction::Work(action) => {
                // The chat screen's conversation menu offers the management rows of the lists.
                if matches!(self.state.picker, Some(Picker::Chat(_))) {
                    self.state.picker = None;
                }
                let data_dir = self.runtime.as_ref().map(|runtime| runtime.data_dir.clone());
                let apply_appearance = matches!(action, WorkAction::SetAppearance(_));
                crate::workbench::dispatch(&mut self.state, action, data_dir.as_deref());
                if apply_appearance {
                    self.apply_appearance(cx);
                }
            }
        }
        self.state.revision += 1;
    }

    fn back(&mut self, cx: &mut Cx) {
        if self.state.viewer.take().is_some() {
            self.ui.image_viewer(ids!(viewer)).release(cx);
        }
        // As in Kettu, Back on another tab goes to the conversations first.
        if self.state.tab().is_some_and(|tab| tab != Tab::Sessions) {
            self.open_tab(Tab::Sessions);
            return;
        }
        let leaving = self.state.screen;
        if !self.state.go_back() {
            return;
        }
        crate::workbench::left(&mut self.state, leaving);
        if leaving == Screen::Pair {
            // An answer still on its way belongs to a form the user left.
            self.state.pair_generation += 1;
            self.state.pair.busy = false;
            self.state.pair.relaying = false;
            self.state.pair.code_groups = None;
            if self.state.pair.is_relay() {
                self.state.pair.link.clear();
            }
        }
        if leaving == Screen::Scan {
            self.end_scan(cx);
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
            Screen::NewThread => self.state.session()?.new_thread_draft_key(),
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
        let cwd = if self.state.screen == Screen::NewThread {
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
                // Same content, same conversation or project, agent and options; a new ID.
                let result = self
                    .state
                    .session_mut()
                    .map(|session| session.resend_unknown(&key));
                self.report(result);
            }
            Confirm::Stop { .. } => {
                let result = self.state.session_mut().map(|session| session.interrupt());
                self.report(result);
            }
            Confirm::Work(confirm) => crate::workbench::confirmed(&mut self.state, confirm),
            Confirm::Chat(confirm) => chat_actions::confirmed(&mut self.state, confirm),
        }
    }

    // --- hosts ------------------------------------------------------------------------------

    /// Shows a tab of the dock, and what it reads when it opens.
    fn open_tab(&mut self, tab: Tab) {
        let leaving = self.state.screen;
        if !self.state.switch_tab(tab) {
            return;
        }
        crate::workbench::left(&mut self.state, leaving);
        let Some(session) = self.state.session_mut() else {
            return;
        };
        match tab {
            Tab::Archived => session.show_archived(None),
            Tab::Sessions | Tab::Projects | Tab::Usage => {}
        }
    }

    /// The dock's "+": a new conversation in the project worked in last, whose folder the
    /// form can change.
    fn new_session(&mut self) {
        let Some(session) = self.state.session_mut() else {
            return;
        };
        let project = session
            .visible_projects()
            .max_by_key(|project| {
                project
                    .last_root_activity_at
                    .or(project.last_activity_at)
                    .unwrap_or(0)
            })
            .map(|project| project.path.clone());
        match project {
            Some(project) => {
                session.begin_new_thread(&project);
                self.state.show(Screen::NewThread);
            }
            None => self.state.toast(
                tr!(
                    "电脑还没有向这台设备共享项目，先在电脑上打开一个项目。",
                    "No projects are shared with this device yet. Open one on the computer first."
                ),
                true,
            ),
        }
    }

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
                if record.relay.is_none() {
                    self.state.pair = PairForm {
                        link: record.origin.to_string(),
                        device_name: record.device_name.clone(),
                        ..Default::default()
                    };
                }
                self.state.toast(
                    tr!(
                        "这台手机没有与这台电脑的有效配对，请移除后重新配对。",
                        "This phone has no valid pairing for that host. Remove it and pair again."
                    ),
                    true,
                );
                return;
            }
            Err(error) => {
                self.state.toast(
                    trf!(
                        "无法读取保存的凭据：{error}",
                        "Could not read the saved credential: {error}"
                    ),
                    true,
                );
                return;
            }
        };
        let route = match route_for(&record, credential) {
            Ok(route) => route,
            Err(error) => {
                self.state.toast(error, true);
                return;
            }
        };
        runtime.generation += 1;
        let connection = Connection::start_buffered(
            route,
            format!("arco-mobile/{}", env!("CARGO_PKG_VERSION")),
            runtime.device_model.clone(),
            SignalToUI::set_ui_signal,
        );
        let connection = match connection {
            Ok(connection) => connection,
            Err(error) => {
                self.state.toast(
                    trf!(
                        "无法建立连接：{error}",
                        "Could not start the connection: {error}"
                    ),
                    true,
                );
                return;
            }
        };
        let mut session = Session::new(&record.device_id);
        let mut store = DraftStore::new(&runtime.data_dir, &record.id);
        let (drafts, problem) = store.load();
        // Drafts a failed write left in memory are all of this host's drafts as they were at
        // that disconnect: the file is older and may still hold drafts cleared since. They are
        // what the next save writes.
        let unsaved = runtime.unsaved.remove(&record.id);
        let leftover = unsaved.is_some();
        // Saved drafts that cannot be read hold the session's drafts until a save reads them;
        // what was read of them is not all of them, so none of it is used.
        let held = unsaved.is_none() && store.is_held();
        let drafts = unsaved.unwrap_or(drafts);
        // Messages saved on their way back go into their drafts now; the next save writes them
        // there.
        let returned = drafts.values().any(|draft| !draft.returning.is_empty());
        if held {
            session.hold_drafts();
        } else {
            session.import_drafts(drafts);
        }
        runtime.saved_revision = (problem.is_none() && !leftover && !returned && !held)
            .then(|| session.drafts_revision());
        runtime.drafts = Some(store);
        runtime.save_reported = false;
        runtime.connection = Some(connection);
        runtime.labeled = false;
        runtime.rejection_handled = false;
        self.state.active = Some(Active { record, session });
        self.state.expanded = Default::default();
        self.state.reset_to(Screen::Hosts);
        self.state.show(Tab::Sessions.screen());
        if let Some(problem) = problem {
            self.state.toast(problem, true);
        }
    }

    fn disconnect(&mut self) {
        // What the host may already have done settles before the session goes: content of
        // edits on their way returns to the drafts saved next, and the user is told to check.
        if let Some(session) = self.state.session_mut() {
            session.settle_unanswered();
            let notices = session.take_notices();
            self.show_notices(&notices);
        }
        if let Err(error) = self.save_drafts(false) {
            self.keep_unsaved_drafts(error);
        }
        if let Some(runtime) = self.runtime.as_mut() {
            // Dropping stops the thread without waiting for it.
            runtime.connection = None;
            runtime.generation += 1;
            runtime.drafts = None;
            runtime.saved_revision = None;
        }
        self.state.active = None;
        self.state.confirm = None;
        self.state.picker = None;
        self.state.questions = None;
        self.state.attach_to = None;
        self.state.image_for = None;
        self.state.work.menu = None;
        self.state.work.prompt = None;
    }

    fn remove_host(&mut self, host_id: &str) {
        // A relay pairing the computer never confirmed has no device to revoke there.
        let ready_here = self.state.active.as_ref().is_some_and(|active| {
            active.record.id == host_id
                && active.session.link() == &Link::Ready
                && !active.session.device_id().is_empty()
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
        match self.forget_host(host_id) {
            Ok(()) => self.state.toast(
                tr!(
                    "已从这台手机移除。在电脑的「远程访问」里撤销之前，电脑仍会列出这台设备。",
                    "Removed from this phone. The host still lists the device until you revoke it there under Remote access."
                ),
                false,
            ),
            Err(error) => self.state.toast(error, true),
        }
    }

    /// Deletes the host's credential, record and drafts on this phone. On failure the host
    /// stays listed, so removing it again retries.
    fn forget_host(&mut self, host_id: &str) -> Result<(), String> {
        let Some(runtime) = self.runtime.as_mut() else {
            return Ok(());
        };
        let removed = runtime.book.remove(host_id, runtime.secrets.as_ref());
        self.state.hosts = runtime.book.hosts().to_vec();
        if let Err(error) = removed {
            return Err(trf!(
                "没能从这台手机移除这台电脑：{error}。请重试。",
                "Could not remove the host from this phone: {error}. Try again."
            ));
        }
        self.state.reset_to(Screen::Hosts);
        runtime.unsaved.remove(host_id);
        DraftStore::new(&runtime.data_dir, host_id)
            .remove()
            .map_err(|error| {
                trf!(
                    "电脑已移除，但它保存的草稿没能删除：{error}",
                    "The host was removed, but its saved drafts could not be deleted: {error}"
                )
            })
    }

    fn submit_pairing(&mut self) {
        if self.state.pair.is_relay() {
            self.submit_relay_pairing();
            return;
        }
        let Some(runtime) = self.runtime.as_ref() else {
            return;
        };
        let generation = self.state.pair_generation;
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
        if link.origin.is_insecure() && !form.trusts(&link.origin) {
            form.error = Some(
                tr!(
                    "请先确认你信任这个网络。",
                    "Confirm that you trust this network first."
                )
                .into(),
            );
            return;
        }
        let code = match pairing::normalize_code(&form.code) {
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
        let probe = HostRecord {
            id: String::new(),
            origin: link.origin.clone(),
            relay: None,
            label: String::new(),
            device_name: String::new(),
            device_id: String::new(),
            paired_at: 0,
            last_connected_at: None,
        };
        if runtime.book.find_same(&probe).is_some() {
            form.error = Some(already_paired().into());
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
                generation,
                result,
            });
            SignalToUI::set_ui_signal();
        });
    }

    /// A pairing answer. The host already lists the device when it succeeded, so the pairing is
    /// always kept; only the form that asked, still on screen, connects to it.
    fn on_paired(
        &mut self,
        cx: &mut Cx,
        origin: HostOrigin,
        device_name: String,
        generation: u64,
        result: Result<AuthSession, PairFailure>,
    ) {
        let current = generation == self.state.pair_generation && self.state.screen == Screen::Pair;
        if current {
            self.state.pair.busy = false;
        }
        let session = match result {
            Ok(session) => session,
            Err(failure) => {
                if current {
                    self.state.pair.error = Some(failure.to_string());
                }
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
            relay: None,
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
            let text = trf!(
                "电脑已与这台手机配对，但保存配对失败：{error}。请在电脑上撤销这台设备。",
                "The host paired this phone, but saving the pairing failed: {error}. Revoke the device on the host."
            );
            if current {
                self.state.pair.error = Some(text);
            } else {
                self.state.toast(text, true);
            }
            return;
        }
        self.state.hosts = runtime.book.hosts().to_vec();
        if current {
            self.state.pair = PairForm {
                device_name: default_device_name(cx),
                ..Default::default()
            };
            self.connect(&record.id);
        } else {
            self.state.toast(
                trf!(
                    "已与 {} 配对，可在电脑列表中找到。",
                    "Paired with {}. It is in the list of hosts.",
                    record.origin
                ),
                false,
            );
        }
    }

    /// Pairs through a relay: saves the new device key first, so a lost answer can be completed
    /// by the next connection, then runs the handshake off the UI thread.
    fn submit_relay_pairing(&mut self) {
        let Some(runtime) = self.runtime.as_mut() else {
            return;
        };
        let generation = self.state.pair_generation;
        let form = &mut self.state.pair;
        if form.busy {
            return;
        }
        let invitation = match relay::parse_invitation(&form.link) {
            Ok(invitation) => invitation,
            Err(error) => {
                form.error = Some(error.to_string());
                return;
            }
        };
        let target = invitation.target();
        let Ok(origin) = HostOrigin::parse(&target.origin) else {
            form.error = Some(relay::InvalidInvitation.to_string());
            return;
        };
        let record = HostRecord {
            id: random::hex(8),
            // Replaced by the computer's host name on the first connection.
            label: tr!("新电脑", "New computer").to_owned(),
            origin,
            relay: Some(RelayHost {
                host_key: target.host_key.clone(),
            }),
            device_name: String::new(),
            device_id: String::new(),
            paired_at: now_ms(),
            last_connected_at: None,
        };
        if runtime.book.find_same(&record).is_some() {
            form.error = Some(already_paired().into());
            return;
        }
        let secret = match RelaySecret::generate(&target.route) {
            Ok(secret) => secret,
            Err(error) => {
                form.error = Some(trf!(
                    "无法生成设备密钥：{error}",
                    "Could not create the device key: {error}"
                ));
                return;
            }
        };
        // Nothing is sent before the key and the record are stored.
        if let Err(error) =
            runtime
                .book
                .add(record.clone(), &secret.encode(), runtime.secrets.as_ref())
        {
            form.error = Some(trf!(
                "无法保存配对：{error}",
                "Could not save the pairing: {error}"
            ));
            return;
        }
        self.state.hosts = runtime.book.hosts().to_vec();
        // The invitation is single-use and secret: it leaves the form now.
        form.link.clear();
        form.busy = true;
        form.relaying = true;
        form.error = None;
        form.code_groups = None;
        let sender = runtime.sender.clone();
        let host_id = record.id;
        std::thread::spawn(move || {
            let code_sender = sender.clone();
            let code_host = host_id.clone();
            let result = relay::pair(invitation, &secret.key, move |code| {
                let _ = code_sender.send(Inbound::RelayCode {
                    host_id: code_host,
                    generation,
                    code,
                });
                SignalToUI::set_ui_signal();
            });
            let _ = sender.send(Inbound::RelayPaired {
                host_id,
                generation,
                result,
            });
            SignalToUI::set_ui_signal();
        });
    }

    /// The computer's answer to a relay pairing. An approval is always recorded; only the form
    /// that asked, still on screen, connects to it.
    fn on_relay_paired(
        &mut self,
        cx: &mut Cx,
        host_id: &str,
        generation: u64,
        result: Result<String, RelayPairFailure>,
    ) {
        let current = generation == self.state.pair_generation && self.state.screen == Screen::Pair;
        if current {
            self.state.pair.busy = false;
            self.state.pair.relaying = false;
            self.state.pair.code_groups = None;
        }
        let Some(runtime) = self.runtime.as_mut() else {
            return;
        };
        let device_id = match result {
            Ok(device_id) => device_id,
            Err(failure) => {
                let mut text = failure.to_string();
                if matches!(failure, RelayPairFailure::Unreachable(_)) {
                    // Nothing reached the computer: no grant can exist, so the new key goes.
                    let removed = runtime.book.remove(host_id, runtime.secrets.as_ref());
                    self.state.hosts = runtime.book.hosts().to_vec();
                    if let Err(error) = removed {
                        text = trf!(
                            "{text}（这条待确认记录没能删除：{error}）",
                            "{text} (The waiting record could not be removed: {error})"
                        );
                    }
                }
                // Otherwise the record stays, marked as waiting: the computer may have approved.
                if current {
                    self.state.pair.error = Some(text);
                } else {
                    self.state.toast(text, true);
                }
                return;
            }
        };
        let saved = runtime
            .book
            .update(host_id, |host| host.device_id = device_id);
        self.state.hosts = runtime.book.hosts().to_vec();
        if let Err(error) = saved {
            self.state.toast(
                trf!(
                    "电脑已允许，但保存结果失败：{error}。点这台电脑即可完成连接。",
                    "The computer allowed this phone, but saving that failed: {error}. Tap the computer to finish."
                ),
                true,
            );
        }
        if current {
            self.state.pair = PairForm {
                device_name: default_device_name(cx),
                ..Default::default()
            };
            self.connect(host_id);
        } else {
            self.state.toast(
                tr!(
                    "电脑已允许这台手机，可在电脑列表中连接。",
                    "The computer allowed this phone. Connect from the list."
                ),
                false,
            );
        }
    }

    // --- camera, image picker and lifecycle ----------------------------------------------------

    /// Opens the camera for the pairing QR code, asking for access first when needed.
    fn begin_scan(&mut self, cx: &mut Cx) {
        self.scanner.prepare(cx);
        self.state.scan_status = scan_aim().into();
        match platform::camera_access() {
            CameraAccess::Granted => {
                self.scanner.start(cx);
            }
            CameraAccess::Unknown => {
                platform::request_camera();
                self.state.scan_status = scan_ask().into();
            }
            CameraAccess::Denied => self.state.scan_status = scan_denied().into(),
        }
        cx.stop_timer(self.scan_timer);
        self.scan_timer = cx.start_interval(0.5);
    }

    fn end_scan(&mut self, cx: &mut Cx) {
        cx.stop_timer(self.scan_timer);
        self.scan_timer = Timer::default();
        self.scanner.stop(cx);
    }

    /// While the scan screen is open, starts the camera once access is granted and Makepad has
    /// reported its cameras.
    fn poll_camera(&mut self, cx: &mut Cx) {
        if self.state.screen != Screen::Scan {
            self.end_scan(cx);
            return;
        }
        if self.scanner.is_running() {
            return;
        }
        let status = match platform::camera_access() {
            CameraAccess::Granted if self.scanner.start(cx) => scan_aim(),
            CameraAccess::Granted => tr!("正在打开摄像头…", "Starting the camera…"),
            CameraAccess::Unknown => scan_ask(),
            CameraAccess::Denied => scan_denied(),
        };
        if self.state.scan_status != status {
            self.state.scan_status = status.into();
            self.ui.redraw(cx);
        }
    }

    /// Results the camera, the image picker and iOS lifecycle notifications left behind.
    fn collect_platform(&mut self, cx: &mut Cx) -> bool {
        let mut changed = false;
        if let Some(preview) = self.scanner.take_preview() {
            changed = true;
            self.show_preview(cx, preview);
        }
        if let Some(link) = self.scanner.take_found() {
            changed = true;
            self.end_scan(cx);
            self.state.pair.set_link(link);
            if self.state.screen == Screen::Scan {
                self.back(cx);
            }
            self.state.toast(
                tr!(
                    "已识别二维码。请核对下方地址，再开始配对。",
                    "Code scanned. Check the address below, then pair."
                ),
                false,
            );
        }
        if let Some(picked) = platform::take_picked() {
            changed = true;
            self.on_picked(picked);
        }
        match platform::take_lifecycle() {
            Some(Lifecycle::Background) => self.handle_background(cx),
            Some(Lifecycle::Foreground) => self.handle_foreground(cx),
            None => return changed,
        }
        true
    }

    fn show_preview(&mut self, cx: &mut Cx, preview: crate::scan::Preview) {
        let size = (preview.width, preview.height);
        let texture = match &self.scan_texture {
            Some(texture) if texture.get_format(cx).vec_width_height() == Some(size) => {
                texture.put_back_vec_u32(cx, preview.pixels, None);
                texture.clone()
            }
            _ => {
                let texture = Texture::new_with_format(
                    cx,
                    TextureFormat::VecBGRAu8_32 {
                        width: preview.width,
                        height: preview.height,
                        data: Some(preview.pixels),
                        updated: TextureUpdated::Full,
                    },
                );
                self.scan_texture = Some(texture.clone());
                texture
            }
        };
        self.ui
            .image(ids!(screens.scan.preview))
            .set_texture(cx, Some(texture));
    }

    /// An image the system picker returned goes into the draft it was opened for.
    fn on_picked(&mut self, picked: Picked) {
        let key = self.state.image_for.take();
        match picked {
            Picked::Image { mime_type, bytes } => {
                let result = match (key, self.state.session_mut()) {
                    (Some(key), Some(session)) => {
                        Some(session.attach_image(&key, mime_type, &bytes))
                    }
                    _ => None,
                };
                self.report(result);
            }
            Picked::Cancelled => {}
            Picked::Failed(error) => self.state.toast(error, true),
        }
    }

    // --- after every change -----------------------------------------------------------------

    /// Applies session outcomes and redraws now. Used after user input.
    fn refresh(&mut self, cx: &mut Cx) {
        self.settle(cx);
        self.ui.redraw(cx);
    }

    /// Saves receipts, forwards queued requests, applies session outcomes and updates the shell,
    /// without drawing.
    fn settle(&mut self, cx: &mut Cx) {
        self.commit();
        self.apply_outcomes();
        self.leave_removed_chat(cx);
        self.commit();
        self.update_shell(cx);
    }

    /// Redraws after network events, at most every [`NET_REDRAW_SECONDS`].
    fn redraw_soon(&mut self, cx: &mut Cx) {
        if !self.redraw_timer.is_empty() {
            return;
        }
        let elapsed = self
            .last_net_redraw
            .map_or(f64::MAX, |last| last.elapsed().as_secs_f64());
        if elapsed >= NET_REDRAW_SECONDS {
            self.last_net_redraw = Some(Instant::now());
            self.ui.redraw(cx);
        } else {
            self.redraw_timer = cx.start_timeout(NET_REDRAW_SECONDS - elapsed);
        }
    }

    /// Writes the drafts file, then hands queued requests to the connection. A first submit
    /// leaves only once its receipt is on storage: if that write fails it is taken back and its
    /// text stays in the composer, because after a crash nothing could tell whether it arrived.
    /// An edit from a message and a queued message taken back leave only once the message is
    /// saved on its way back, or the host could take out a message nothing on the phone holds.
    fn commit(&mut self) {
        let submitting = self.state.session().is_some_and(|session| {
            session.has_new_submits() || session.has_new_takebacks()
        });
        if let Err(error) = self.save_drafts(submitting) {
            if submitting {
                if let Some(session) = self.state.session_mut() {
                    let reason = trf!(
                        "这台手机没能先保存它（{error}）",
                        "this phone could not save it first ({error})"
                    );
                    session.withdraw_new_submits(&reason);
                    session.withdraw_new_takebacks(&reason);
                }
                let _ = self.save_drafts(false);
            } else {
                self.report_save_error(error);
            }
        }
        self.flush();
    }

    fn flush(&mut self) {
        let (Some(runtime), Some(active)) = (self.runtime.as_ref(), self.state.active.as_mut())
        else {
            return;
        };
        let outgoing = active.session.take_outbox();
        let mut unsent = Vec::new();
        for request in outgoing {
            let id = request.id;
            let sent = runtime
                .connection
                .as_ref()
                .is_some_and(|connection| connection.request(request));
            if !sent {
                unsent.push(id);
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
        let on_relay = active.record.relay.is_some();
        // A relay pairing whose answer was lost learns its device ID from the first connection
        // the computer accepts.
        let confirmed = (on_relay
            && active.record.device_id.is_empty()
            && !active.session.device_id().is_empty())
        .then(|| active.session.device_id().to_owned());
        self.show_notices(&notices);
        if let Some(started) = started {
            self.on_started(started);
        }
        chat_actions::apply_outcomes(&mut self.state);
        self.close_settled_sheets();
        if revoked {
            self.disconnect();
            match self.forget_host(&host_id) {
                Ok(()) => self.state.toast(
                    tr!(
                        "电脑已撤销这台设备，这里也已移除。",
                        "The host revoked this device and it was removed here."
                    ),
                    false,
                ),
                Err(error) => self.state.toast(
                    trf!(
                        "电脑已撤销这台设备。{error}",
                        "The host revoked this device. {error}"
                    ),
                    true,
                ),
            }
            return;
        }
        let Some(runtime) = self.runtime.as_mut() else {
            return;
        };
        if rejected {
            if !runtime.rejection_handled {
                runtime.rejection_handled = true;
                runtime.connection = None;
                // A direct session the host answered 401 for is dead, so drop it. A relay key
                // stays: the user decides to retry or to remove the computer.
                if !on_relay && let Err(error) = runtime.secrets.delete(&host_id) {
                    self.state.toast(
                        trf!(
                            "电脑不再接受这台设备，而且保存的凭据没能删除：{error}。请移除这台电脑后重试。",
                            "The host no longer accepts this device, and its stored credential could not be deleted: {error}. Remove the host to try again."
                        ),
                        true,
                    );
                }
            }
            return;
        }
        if let Some(device_id) = confirmed {
            let _ = runtime
                .book
                .update(&host_id, |host| host.device_id = device_id);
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

    /// Shows the session's notices as one toast: each different one once, the errors first,
    /// none left out, so a note to check the conversation is never hidden by other notices that
    /// arrived with it.
    fn show_notices(&mut self, notices: &[Notice]) {
        let error = notices.iter().any(|notice| notice.kind == NoticeKind::Error);
        let mut texts: Vec<&str> = Vec::new();
        let ordered = notices
            .iter()
            .filter(|notice| notice.kind == NoticeKind::Error)
            .chain(
                notices
                    .iter()
                    .filter(|notice| notice.kind != NoticeKind::Error),
            );
        for notice in ordered {
            if !texts.contains(&notice.text.as_str()) {
                texts.push(&notice.text);
            }
        }
        if !texts.is_empty() {
            self.state.toast(texts.join("\n"), error);
        }
    }

    /// A start this phone sent was confirmed. Only the form that sent it, still on screen,
    /// moves to the new conversation; anywhere else the user is told and stays put.
    fn on_started(&mut self, started: arco_mobile_core::session::Started) {
        let on_form = self.state.screen == Screen::NewThread;
        let Some(session) = self.state.session_mut() else {
            return;
        };
        if on_form && session.new_thread_draft_key().as_deref() == Some(started.key.as_str()) {
            session.open_started(&started);
            self.state.screen = Screen::Chat;
            self.state.expanded = Default::default();
        } else {
            session.release_started(&started);
            self.state.toast(
                trf!(
                    "已开始“{}”，可在会话列表中打开。",
                    "Started \"{}\". Open it from the conversation list.",
                    started.summary.title
                ),
                false,
            );
        }
    }

    /// Closes sheets for a request that was answered elsewhere. Waits while a reload is on its
    /// way, when the timeline on screen may be behind.
    fn close_settled_sheets(&mut self) {
        let Some(thread) = self
            .state
            .session()
            .and_then(|session| session.thread.as_ref())
        else {
            return;
        };
        if thread.timeline.is_none() || thread.is_syncing() {
            return;
        }
        if let Some(draft) = &self.state.questions
            && !sheet::request_pending(&self.state, &draft.request_id)
        {
            self.state.questions = None;
            self.state.toast(
                tr!(
                    "这些问题已在别处回答或撤回。",
                    "These questions were answered or withdrawn elsewhere."
                ),
                false,
            );
        }
        if let Some(Picker::Request { request_id }) = &self.state.picker
            && !sheet::request_pending(&self.state, request_id)
        {
            self.state.picker = None;
        }
    }

    /// A conversation deleted on the computer or from this phone leaves its chat screen with
    /// nothing to show, so the screen goes back to where the user came from.
    fn leave_removed_chat(&mut self, cx: &mut Cx) {
        let removed = self.state.screen == Screen::Chat
            && self
                .state
                .session()
                .is_some_and(|session| session.thread.is_none());
        if !removed {
            return;
        }
        // Sheets, questions and confirmations on this screen were all about the conversation.
        self.state.picker = None;
        self.state.questions = None;
        self.state.confirm = None;
        self.back(cx);
    }

    /// Writes the active host's drafts if they changed since the last write. `durable` makes
    /// the data reach storage before the call returns. Saved drafts that could not be read when
    /// the host connected are read again first; until they can be read, nothing is written over
    /// them, and the session takes no input.
    fn save_drafts(&mut self, durable: bool) -> Result<(), String> {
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
    fn reload_held_drafts(&mut self) {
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
    fn keep_unsaved_drafts(&mut self, error: String) {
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
    fn save_typed_drafts(&mut self) {
        if let Err(error) = self.save_drafts(false) {
            self.report_save_error(error);
        }
    }

    fn report_save_error(&mut self, error: String) {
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
            (Screen::Scan, ids!(screens.scan)),
            (Screen::Search, ids!(screens.search)),
            (Screen::Archived, ids!(screens.archived)),
            (Screen::Settings, ids!(screens.settings)),
            (Screen::GitLog, ids!(screens.git_log)),
            (Screen::Commit, ids!(screens.commit)),
            (Screen::CommitDiff, ids!(screens.commit_diff)),
            (Screen::Folders, ids!(screens.folders)),
            (Screen::Usage, ids!(screens.usage)),
            (Screen::ThreadUsage, ids!(screens.thread_usage)),
            (Screen::Changes, ids!(screens.changes)),
            (Screen::Overview, ids!(screens.overview)),
        ];
        for (editor_screen, path) in [
            (Screen::Chat, ids!(screens.chat.prompt)),
            (Screen::NewThread, ids!(screens.new_thread.prompt)),
        ] {
            if editor_screen != screen {
                self.ui.prompt_input(path).release_editor_focus(cx);
            }
        }
        for (candidate, id) in screens {
            self.ui.widget(id).set_visible(cx, candidate == screen);
        }
        let (title, subtitle) = self.titles();
        let width = self.ui.view(ids!(header)).area().rect(cx).size.x;
        let available = if width > 0. { width - 124. } else { 205. };
        // The conversation's title opens its menu; the chevron takes room from the title.
        let menu = screen == Screen::Chat
            && self
                .state
                .session()
                .is_some_and(|session| session.thread.is_some());
        self.ui.view(ids!(header.title_mark)).set_visible(cx, menu);
        let available = if menu { available - 21. } else { available };
        let title = crate::text::one_line(&title, crate::text::columns(available, 12.));
        let subtitle = crate::text::one_line(&subtitle, crate::text::columns(available, 10.));
        // The computers list draws its own top bar, and a computer's tabs have the frame's.
        let tab = self.state.tab();
        self.ui
            .view(ids!(header))
            .set_visible(cx, screen != Screen::Hosts && tab.is_none());
        self.ui.widget(ids!(chrome)).set_visible(cx, tab.is_some());
        if self.chrome_on != Some(tab.is_some()) {
            self.chrome_on = Some(tab.is_some());
            // The tab starts under the frame's top bar.
            let top = if tab.is_some() { 58.0 } else { 0.0 };
            self.ui
                .view(ids!(screens))
                .apply_over(cx, live! { padding: { top: (top) } });
        }
        style::set_label(cx, &self.ui.label(ids!(header.title)), &title);
        style::set_label(cx, &self.ui.label(ids!(header.subtitle)), &subtitle);
        self.ui
            .label(ids!(header.subtitle))
            .set_visible(cx, !subtitle.is_empty());
        let back = !self.state.back.is_empty();
        self.ui.button(ids!(header.back)).set_visible(cx, back);
        // The usage screens refresh from the right, like Kettu's; the home disconnects there.
        let usage = matches!(screen, Screen::Usage | Screen::ThreadUsage);
        let action = (screen == Screen::Projects && self.state.active.is_some())
            || (usage && self.state.is_ready());
        let button = self.ui.button(ids!(header.action));
        button.set_visible(cx, action);
        let refreshing = usage && self.state.session().is_some_and(Session::refreshing_agents);
        let label = match (usage, refreshing) {
            (true, true) => tr!("刷新中…", "Refreshing…"),
            (true, false) => tr!("刷新", "Refresh"),
            _ => tr!("断开", "Disconnect"),
        };
        style::set_button(cx, &button, label);
        // Taps wait while the host detects; the label says so.
        button.set_enabled(cx, !refreshing);
        // Like Kettu's panel button: a conversation or project opens its files from the right.
        let files = match screen {
            Screen::Chat => self
                .state
                .session()
                .and_then(|session| session.thread.as_ref())
                .and_then(|thread| thread.summary.as_ref())
                .is_some_and(|summary| summary.cwd.is_some()),
            Screen::Threads => self
                .state
                .session()
                .is_some_and(|session| session.list.project.is_some()),
            _ => false,
        };
        self.ui.button(ids!(header.files)).set_visible(cx, files);
        let (search, settings, more) = crate::workbench::header_buttons(&self.state);
        self.ui.button(ids!(header.search)).set_visible(cx, search);
        self.ui.button(ids!(header.settings)).set_visible(cx, settings);
        self.ui.button(ids!(header.more)).set_visible(cx, more);
        // Keeps the title centred when the right side has no action.
        self.ui.view(ids!(header.balance)).set_visible(
            cx,
            back && !action && !files && !search && !settings && !more,
        );
        self.ui
            .view(ids!(header.rule))
            .set_visible(cx, screen == Screen::Chat);
        let desk = screen == Screen::Settings;
        if self.header_desk != Some(desk) {
            self.header_desk = Some(desk);
            let color = style::rgb(if desk {
                style::ARCO_DESK
            } else {
                style::ARCO_BG
            });
            self.ui
                .view(ids!(header))
                .apply_over(cx, live! { draw_bg: { color: (color) } });
        }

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

        self.ui
            .widget(ids!(viewer))
            .set_visible(cx, self.state.viewer.is_some());
        let confirm = self.state.confirm.as_ref().map(confirm_text);
        self.ui
            .view(ids!(dialog))
            .set_visible(cx, confirm.is_some());
        if let Some((text, action)) = confirm {
            style::set_label(cx, &self.ui.label(ids!(dialog.text)), &text);
            style::set_button(cx, &self.ui.button(ids!(dialog.confirm)), action);
            style::set_button(
                cx,
                &self.ui.button(ids!(dialog.cancel)),
                tr!("取消", "Cancel"),
            );
        }
    }

    /// iOS only: keeps the header below the status bar and the composer above the Home
    /// indicator. The pinned Makepad backend draws edge to edge and reports no insets.
    fn apply_safe_area(&mut self, cx: &mut Cx) {
        if let Some((top, bottom)) = platform::safe_area_insets() {
            self.ui
                .widget(ids!(main_window.body))
                .apply_over(cx, live! { padding: { top: (top), bottom: (bottom) } });
        }
    }

    fn titles(&self) -> (String, String) {
        let session = self.state.session();
        let relay = self
            .state
            .active
            .as_ref()
            .is_some_and(|active| active.record.relay.is_some());
        let link = session.map(|session| link_text(session.link(), relay));
        let host = self
            .state
            .active
            .as_ref()
            .map_or_else(String::new, |active| active.record.label.clone());
        match self.state.screen {
            Screen::Hosts => ("Arco".to_owned(), String::new()),
            Screen::Pair => (tr!("添加电脑", "Add a computer").to_owned(), String::new()),
            // Like Kettu's home, the page greets with the computer's name itself.
            Screen::Projects => (String::new(), String::new()),
            Screen::Threads => {
                let project = session
                    .and_then(|session| session.list.project.as_deref())
                    .map_or_else(
                        || tr!("全部会话", "All conversations").to_owned(),
                        |path| project_name(path).to_owned(),
                    );
                let subtitle = match link {
                    Some(link) if !self.state.is_ready() => link,
                    _ => host,
                };
                (project, subtitle)
            }
            Screen::Chat => {
                let summary = session
                    .and_then(|session| session.thread.as_ref())
                    .and_then(|thread| thread.summary.as_ref());
                let title = summary
                    .map(|summary| summary.title.trim())
                    .filter(|title| !title.is_empty())
                    .unwrap_or(tr!("会话", "Conversation"))
                    .to_owned();
                // Kettu's subtitle: the project, then the computer.
                let context = summary.map_or_else(String::new, |summary| {
                    let project = summary.cwd.as_deref().map(project_name);
                    [project, Some(host.as_str())]
                        .into_iter()
                        .flatten()
                        .filter(|part| !part.is_empty())
                        .collect::<Vec<_>>()
                        .join(" · ")
                });
                let subtitle = match link {
                    Some(link) if !self.state.is_ready() => link,
                    _ => context,
                };
                (title, subtitle)
            }
            Screen::NewThread => {
                let project = session
                    .and_then(|session| session.new_thread.cwd.as_deref())
                    .map(project_name)
                    .unwrap_or_default();
                let subtitle = match link {
                    Some(link) if !self.state.is_ready() => link,
                    _ => [host.as_str(), project]
                        .into_iter()
                        .filter(|part| !part.is_empty())
                        .collect::<Vec<_>>()
                        .join(" · "),
                };
                (tr!("新会话", "New conversation").to_owned(), subtitle)
            }
            Screen::Files => {
                let cwd = session
                    .and_then(|session| session.files.cwd.clone())
                    .unwrap_or_default();
                let dir = session.map_or_else(String::new, |session| session.files.dir.clone());
                let title = if self.state.attach_to.is_some() {
                    tr!("附加文件", "Attach a file")
                } else {
                    tr!("文件与改动", "Files and changes")
                };
                let place = if dir.is_empty() {
                    project_name(&cwd).to_owned()
                } else {
                    format!("{} / {dir}", project_name(&cwd))
                };
                (title.to_owned(), place)
            }
            Screen::Preview => {
                let path = session
                    .and_then(|session| session.files.preview.as_ref())
                    .map_or_else(String::new, |preview| preview.path.clone());
                let name = path.rsplit('/').next().unwrap_or(&path).to_owned();
                (name, tr!("只读预览", "Read-only").to_owned())
            }
            Screen::Scan => (
                tr!("扫描二维码", "Scan the QR code").to_owned(),
                String::new(),
            ),
            Screen::Search
            | Screen::Archived
            | Screen::Settings
            | Screen::GitLog
            | Screen::Commit
            | Screen::CommitDiff
            | Screen::Folders
            | Screen::Usage
            | Screen::ThreadUsage => crate::workbench::titles(&self.state, self.state.screen),
            Screen::Changes => (tr!("变更", "Changes").to_owned(), host),
            Screen::Overview => (tr!("总览", "Overview").to_owned(), host),
        }
    }
}

/// What the header says about the connection.
fn link_text(link: &Link, relay: bool) -> String {
    match link {
        Link::Ready if relay => tr!("已通过中继连接", "Connected through the relay").to_owned(),
        Link::Ready => tr!("已连接", "Connected").to_owned(),
        Link::Connecting { attempt: 0 } => tr!("正在连接…", "Connecting…").to_owned(),
        Link::Connecting { .. } => tr!("正在重新连接…", "Reconnecting…").to_owned(),
        Link::Offline { reason } => trf!("离线：{reason}", "Offline: {reason}"),
        Link::Rejected if relay => tr!(
            "电脑拒绝了这台设备：可能尚未允许、已被撤销或身份已变化。请移除后重新配对。",
            "The computer refused this device: not yet allowed, revoked or changed. Remove it and pair again."
        )
        .to_owned(),
        Link::Rejected => tr!(
            "电脑已移除这台设备，请重新配对。",
            "This device was removed by the host. Pair again."
        )
        .to_owned(),
    }
}

/// The last folder of a project path.
pub fn project_name(path: &str) -> &str {
    path.rsplit(['/', '\\'])
        .find(|part| !part.is_empty())
        .unwrap_or(path)
}

/// How to reach a saved computer with its stored credential.
fn route_for(record: &HostRecord, credential: String) -> Result<Route, String> {
    let Some(relay) = &record.relay else {
        return Ok(Route::Direct {
            endpoint: Endpoint::new(record.origin.clone()),
            session: credential,
        });
    };
    let damaged = || {
        tr!(
            "这台电脑的配对记录已损坏，请移除后重新配对。",
            "The pairing record of this computer is damaged. Remove it and pair again."
        )
        .to_owned()
    };
    let secret = RelaySecret::decode(&credential).ok_or_else(damaged)?;
    drop(credential);
    let target = secret.target(&record.origin.to_string(), &relay.host_key)?;
    Ok(Route::Relay(RelayRoute {
        target,
        key: secret.key,
        device_id: (!record.device_id.is_empty()).then(|| record.device_id.clone()),
    }))
}

fn already_paired() -> &'static str {
    tr!(
        "这台电脑已经在列表里了。要重新配对，请先移除它。",
        "This computer is already in the list. Remove it first to pair again."
    )
}

pub fn status_text(status: arco_mobile_core::proto::ThreadStatus) -> &'static str {
    use arco_mobile_core::proto::ThreadStatus;
    match status {
        ThreadStatus::Idle => tr!("空闲", "Idle"),
        ThreadStatus::Running => tr!("进行中", "Working"),
        ThreadStatus::AwaitingInput => tr!("等待你处理", "Needs you"),
        ThreadStatus::Error => tr!("出错", "Error"),
    }
}

fn confirm_text(confirm: &Confirm) -> (String, &'static str) {
    match confirm {
        Confirm::RemoveHost { label, .. } => (
            trf!(
                "移除“{label}”？如果正连着这台电脑，也会在电脑上撤销这台手机；否则之后请在电脑上撤销。",
                "Remove {label}? If the host is connected it also revokes this phone there; otherwise revoke it on the host afterwards."
            ),
            tr!("移除", "Remove"),
        ),
        Confirm::DangerOption { label, .. } => (
            trf!(
                "“{label}”会放宽智能体在电脑上的审批或文件限制。只在你信任的工作中使用。",
                "\"{label}\" relaxes the agent's approval or file safeguards on the host. Use it only for work you trust."
            ),
            tr!("仍要使用", "Use it"),
        ),
        Confirm::SendAsNew { .. } => (
            tr!(
                "电脑无法确认上一次是否收到。再次发送可能会重复，请先查看会话。",
                "The host could not confirm the earlier attempt. Sending again may duplicate it. Check the conversation first."
            )
            .to_owned(),
            tr!("再次发送", "Send again"),
        ),
        Confirm::Stop {queued:0} => (
            tr!("刚发送的补充消息可能还在排队，停止会清空未送达的消息。仍要停止吗？","A follow-up may still be queued. Stopping may discard it. Stop anyway?").to_owned(),
            tr!("停止","Stop"),
        ),
        Confirm::Stop { queued } => (
            trf!(
                "停止当前回合？队列中的 {queued} 条消息可能会被电脑清空：普通会话在停止时清空队列，托管会话会保留。若想保留其他消息，可以只取消队列里的单条消息。",
                "Stop the current turn? {queued} queued message(s) may be cleared by the host: ordinary conversations clear the queue on Stop, managed ones keep it. Cancel single messages in the queue instead if you want to keep the others."
            ),
            tr!("停止", "Stop"),
        ),
        Confirm::Work(confirm) => crate::workbench::confirm_text(confirm),
        Confirm::Chat(confirm) => chat_actions::confirm_text(confirm),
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

fn default_device_name(cx: &Cx) -> String {
    match cx.os_type() {
        OsType::Android(params) => format!("Arco Mobile (Android {})", params.android_version),
        OsType::Ios(params) => format!("Arco Mobile ({})", params.device_model),
        _ => "Arco Mobile".to_owned(),
    }
}
