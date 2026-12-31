//! The app: its events, navigation and what each action does. The modules below it hold the
//! computers, the drafts, the phone's devices and the frame around the screens.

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
    session::{Delivery, Draft, Link, Notice, NoticeKind, Refusal, Session},
    tr, trf,
};
use makepad_widgets::*;

#[cfg(debug_assertions)]
mod demo;
mod devices;
mod drafts;
mod exchange;
mod hosts;
mod phone;
mod shell;
mod widget;

use crate::{
    kit::{messages::MessagesWidgetRefExt, prompt_input::PromptInputWidgetRefExt},
    platform::{self, Bars, CameraAccess, Lifecycle, Picked},
    prefs::{Pref, Prefs},
    scan::Scanner,
    screens::{
        chat_actions::{self, ChatAction},
        sheet,
        viewer::ImageViewerWidgetRefExt,
    },
    services,
    state::{
        Active, AppAction, AppState, Confirm, PairForm, Picker, ProjectSort, QuestionsDraft,
        Screen, SentAction, Tab,
    },
    style::{self, SymbolSet},
    workbench::WorkAction,
};

/// Coalesce network bursts independently of input and scrolling.
const NET_REDRAW_SECONDS: f64 = 0.016;
const TYPING_SAVE_SECONDS: f64 = 0.25;

live_design! {
    use link::theme::*;
    use link::arco_palette::*;
    use link::shaders::*;
    use link::widgets::*;
    use crate::style::*;
    use crate::kit::keyboard_space::*;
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
    use crate::screens::select::*;
    use crate::screens::overview::*;
    use crate::screens::workflows::*;

    App = {{App}} {
        symbols: <SymbolSet> {}
        ui: <Root> {
            main_window = <Window> {
                window: { title: "Arco", inner_size: vec2(420, 860) }
                caption_bar = { caption_label = { label = { text: "Arco" } } }
                pass: { clear_color: (ARCO_BG) }
                show_bg: true
                draw_bg: { color: (ARCO_BG) }
                body = <KeyboardSpace> {
                    flow: Overlay
                    shell = <View> {
                        width: Fill, height: Fill
                        flow: Down
                        // The bar of a page: back, the title over its context in the middle, and
                        // the page's tools.
                        header = <View> {
                            width: Fill, height: Fit
                            flow: Overlay
                            // Tinted like the page under it.
                            show_bg: true
                            draw_bg: { color: (ARCO_BG) }
                            <View> {
                                width: Fill, height: 52
                                padding: {left: 10, right: 10}
                                spacing: 4
                                align: {y: 0.5}
                                back = <GlassButton> {
                                    draw_icon: { svg_file: dep("crate://self/resources/icons/back.svg") }
                                }
                                // In a conversation the title opens its menu, marked by a chevron.
                                title_box = <View> {
                                    width: Fill, height: Fit
                                    flow: Down, spacing: 1
                                    padding: {left: 4, right: 4}
                                    align: {x: 0.5}
                                    cursor: Hand
                                    <View> {
                                        width: Fit, height: Fit
                                        spacing: 4
                                        align: {y: 0.5}
                                        title = <Label> {
                                            width: Fit
                                            padding: 0
                                            flow: Right, draw_text: { color: (ARCO_TEXT), text_style: <ArcoStrong> { font_size: (ARCO_SIZE_HEAD) } }
                                        }
                                        title_mark = <View> {
                                            visible: false
                                            width: Fit, height: Fit
                                            <Symbol> {
                                                icon_walk: { width: 13, height: 13 }
                                                draw_icon: { svg_file: dep("crate://self/resources/icons/down.svg"), color: (ARCO_MUTED) }
                                            }
                                        }
                                    }
                                    subtitle = <Label> {
                                        width: Fit
                                        padding: 0
                                        flow: Right, draw_text: { color: (ARCO_MUTED), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_META) } }
                                    }
                                }
                                action = <ChipButton> {}
                                // Search, settings and the project menu, see `crate::workbench`.
                                search = <GlassButton> {
                                    visible: false
                                    draw_icon: { svg_file: dep("crate://self/resources/icons/search.svg") }
                                }
                                settings = <GlassButton> {
                                    visible: false
                                    draw_icon: { svg_file: dep("crate://self/resources/icons/settings.svg") }
                                }
                                more = <GlassButton> {
                                    visible: false
                                    draw_icon: { svg_file: dep("crate://self/resources/icons/more.svg") }
                                }
                                files = <GlassButton> {
                                    visible: false
                                    draw_icon: { svg_file: dep("crate://self/resources/icons/folder.svg") }
                                }
                                balance = <View> { width: 44, height: 44 }
                            }
                            rule = <Hairline> { visible: false, margin: {top: 51} }
                            // Under the scrim of a sheet the page opened; a tap closes it.
                            dim = <View> {
                                visible: false
                                width: Fill, height: 52
                                cursor: Default
                                show_bg: true
                                draw_bg: { color: (ARCO_SCRIM) }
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
                            workflows = <WorkflowsScreen> { visible: false }
                            workflow = <WorkflowScreen> { visible: false }
                            new_workflow = <NewWorkflowScreen> { visible: false }
                        }
                    }
                    // The top bar and the dock of a computer's tabs, over the tab on screen.
                    chrome = <MainChrome> { visible: false }
                    select_bar = <SelectBar> {}
                    // Menus and the rename field over any screen.
                    work_layer = <WorkLayer> {}
                    // A short message that comes from above and goes by itself.
                    toast = <View> {
                        visible: false
                        width: Fill, height: Fill
                        align: {x: 0.5}
                        padding: {left: 12, right: 12, top: 54}
                        card = <SmoothView> {
                            width: Fit, height: Fit
                            padding: {left: 12, right: 18, top: 11, bottom: 11}
                            spacing: 9
                            align: {y: 0.5}
                            cursor: Hand
                            draw_bg: {
                                color: (ARCO_TOAST)
                                corner: 21.0
                                uniform shadow: (ARCO_SHADOW)
                                fn pixel(self) -> vec4 {
                                    let p = self.pos * self.rect_size;
                                    let inner = self.rect_size - vec2(10.0, 10.0);
                                    let edge = self.shape(p - vec2(5.0, 4.0), inner, self.corner);
                                    let a = clamp(0.5 - edge / self.px_size(p), 0.0, 1.0) * self.color.w;
                                    let fall = clamp(1.0 - (edge + 1.0) / 6.0, 0.0, 1.0);
                                    let shade = self.shadow.w * fall * fall * (1.0 - a);
                                    return vec4(self.color.xyz * a, a + shade);
                                }
                            }
                            mark = <Symbol> { icon_walk: { width: 22, height: 22, margin: {left: 6} } }
                            text = <Label> {
                                width: Fit { max: 300 }
                                padding: {top: 5, bottom: 5}
                                draw_text: { color: (ARCO_TEXT), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_SUB), line_spacing: 1.3 } }
                            }
                        }
                    }
                    // A question that has to be answered before anything else.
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
                            padding: 36
                            <Card> {
                                width: Fill
                                padding: {left: 18, right: 18, top: 24, bottom: 18}
                                spacing: 22
                                draw_bg: { color: (ARCO_RAISED_CARD) }
                                <View> {
                                    width: Fill, height: Fit
                                    flow: Down, spacing: 8
                                    padding: {left: 8, right: 8}
                                    question_box = <View> {
                                        width: Fill, height: Fit
                                        question = <TitleText> { width: Fill }
                                    }
                                    text_box = <View> {
                                        width: Fill, height: Fit
                                        text = <ArcoText> {
                                            width: Fill
                                            draw_text: { color: (ARCO_TEXT2), text_style: { font_size: (ARCO_SIZE_PILL), line_spacing: 1.4 } }
                                        }
                                    }
                                }
                                <View> {
                                    width: Fill, height: Fit
                                    spacing: 10
                                    cancel = <QuietButton> { width: Fill, height: 48 }
                                    confirm = <DangerButton> { width: Fill, height: 48 }
                                }
                            }
                        }
                    }
                    viewer = <ImageViewer> {}
                    // In front of everything while the app is locked.
                    lock = <View> {
                        visible: false
                        width: Fill, height: Fill
                        flow: Down, spacing: 8
                        align: {x: 0.5, y: 0.5}
                        padding: {left: 32, right: 32, bottom: 56}
                        show_bg: true
                        draw_bg: { color: (ARCO_DESK) }
                        <RoundImage> {
                            width: 84, height: 84
                            margin: {bottom: 14}
                            source: dep("crate://self/resources/arco.png")
                            draw_bg: { radius: 10.0 }
                        }
                        title = <ArcoText> { draw_text: { text_style: <ArcoStrong> { font_size: (ARCO_SIZE_TITLE) } } }
                        note = <MutedText> { draw_text: { text_style: { font_size: (ARCO_SIZE_SUB) } } }
                        unlock = <ArcoButton> {
                            margin: {top: 22}
                            padding: {left: 30, right: 32}
                            draw_icon: { svg_file: dep("crate://self/resources/icons/lock.svg") }
                        }
                    }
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
    // Before the widgets, which may ask for a symbol while they are made.
    #[live]
    symbols: SymbolSet,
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
    /// What the phone is being asked its screen lock for.
    #[rust]
    unlocking: Option<phone::Unlocking>,
    /// The app was locked while it was away and asks to be unlocked once it is back.
    #[rust]
    asks_unlock: bool,
    /// Notifications are to be turned on once the phone allows them.
    #[rust]
    wants_notices: bool,
    /// Connected in the background.
    #[rust]
    background: Option<phone::Background>,
    /// The computer and the conversation of a notification the user opened.
    #[rust]
    noticed: Option<(String, String)>,
    /// What another app shared, or the page of a shortcut, until a computer is connected.
    #[rust]
    wanted: Option<exchange::Wanted>,
    /// What happens to the file on its way, and how much of it the user was told about.
    #[rust]
    taking: Option<(services::Take, u64)>,
    /// The name of the file Android is saving.
    #[rust]
    saving: Option<String>,
    /// The colors last given to the system's bars.
    #[rust]
    bars: Option<Bars>,
    /// The size of the conversation's text the templates were expanded with.
    #[rust(Prefs::default().text_size)]
    text_size: usize,
    /// The frame of a computer's tabs is on screen.
    #[rust]
    chrome_on: Option<bool>,
    /// The screen shown last.
    #[rust]
    page: Option<Screen>,
    /// A conversation opened with what the user wrote while it started.
    #[rust]
    writing_on: bool,
    /// What the widget on the phone's home screen was given last.
    #[rust]
    widget: Option<String>,
    #[rust]
    has_drawn: bool,
    #[rust]
    first_frame: NextFrame,
    #[cfg(debug_assertions)]
    #[rust]
    demo_timer: Timer,
    #[cfg(debug_assertions)]
    #[rust]
    demo_scene: String,
}

impl LiveRegister for App {
    fn live_register(cx: &mut Cx) {
        makepad_widgets::live_design(cx);
        cx.link(live_id!(theme), live_id!(theme_desktop_light));
        crate::palette_light::live_design(cx);
        crate::palette_dark::live_design(cx);
        cx.link(live_id!(arco_palette), live_id!(arco_light));
        crate::text_scale::live_design(cx);
        crate::style::live_design(cx);
        crate::kit::live_design(cx);
        crate::screens::live_design(cx);
    }
}

impl AppMain for App {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event) {
        let touch = crate::kit::touch::by_the_middle(event);
        let event = touch.as_ref().unwrap_or(event);
        let modal = self.state.confirm.is_some() || self.state.locked;
        if self.first_frame.is_event(event).is_some() {
            services::started();
        }
        if matches!(event, Event::Draw(_)) {
            if !std::mem::replace(&mut self.has_drawn, true) {
                // Comes once this one is on the screen.
                self.first_frame = cx.new_next_frame();
            }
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
            Event::Background => self.left_screen(cx),
            Event::Foreground => self.came_back(),
            Event::Resume => self.resumed(cx),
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
            let front = if scope
                .data
                .get::<AppState>()
                .is_some_and(|state| state.locked)
            {
                ids!(lock)
            } else {
                ids!(dialog)
            };
            self.ui.view(front).handle_event(cx, event, &mut scope);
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
        crate::diagnostics::install(&data_dir);
        // A language chosen in Settings, or else the phone's: Chinese unless it prefers another.
        let prefs = Prefs::load(&data_dir);
        crate::prefs::apply_language(prefs.language);
        self.state.work.prefs = prefs;
        self.state.work.saved_prefs = Some(prefs);
        self.apply_look(cx);
        self.check_last_exit(cx, &data_dir);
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
        #[cfg(debug_assertions)]
        if crate::demo::enabled() {
            self.start_demo(cx);
        }
        platform::observe_lifecycle();
        self.start_phone(cx);
        self.apply_safe_area(cx);
        self.refresh(cx);
    }

    fn handle_signal(&mut self, cx: &mut Cx) {
        if platform::take_system_change() {
            crate::prefs::apply_language(self.state.work.prefs.language);
            self.apply_look(cx);
            self.state.revision += 1;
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
            self.keep_watch();
            self.open_noticed(cx);
            self.open_wanted(cx);
        }
        self.redraw_soon(cx);
    }

    fn handle_actions(&mut self, cx: &mut Cx, actions: &Actions) {
        if self.state.locked {
            if self.ui.button(ids!(lock.unlock)).clicked(actions) {
                self.ask_unlock();
            }
            return;
        }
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
        if self.ui.view(ids!(header.dim)).visible()
            && self.ui.view(ids!(header.dim)).finger_up(actions).is_some()
        {
            self.dispatch(cx, AppAction::Cancelled);
            chat_actions::close_panel(&mut self.state);
            self.refresh(cx);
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
        if self.ui.button(ids!(header.more)).clicked(actions) {
            if self.state.screen == Screen::Preview {
                intents.extend(crate::workbench::previewed(&self.state).map(AppAction::Work));
            } else if let Some(project) = project {
                intents.push(AppAction::Work(WorkAction::ProjectMenu(project)));
            }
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
        #[cfg(debug_assertions)]
        if self.demo_timer.is_timer(event).is_some() {
            self.poll_demo(cx);
        }
    }

    fn handle_foreground(&mut self, cx: &mut Cx) {
        self.apply_look(cx);
        // Android may have made another window meanwhile.
        self.bars = None;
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
        let handled = if self.state.locked {
            false
        } else if self.state.viewer.is_some() {
            self.dispatch(cx, AppAction::CloseViewer);
            true
        } else if self.state.confirm.is_none() && self.state.work.selection.is_some() {
            self.dispatch(cx, AppAction::Work(WorkAction::EndSelection));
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
    fn dispatch(&mut self, cx: &mut Cx, intent: AppAction) {
        self.feel(&intent);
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
                in_view,
            } => {
                if self.state.screen == Screen::Chat
                    && let Some(active) = self.state.active.as_mut().filter(|a| a.record.id == host)
                {
                    active
                        .session
                        .load_pictures(&thread, cwd.as_deref(), &in_view);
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
            AppAction::ShareText(text) => {
                if matches!(self.state.picker, Some(Picker::Chat(_))) {
                    self.state.picker = None;
                }
                services::share_text(tr!("分享", "Share"), &text);
            }
            AppAction::SelectText { text, code } => {
                if matches!(self.state.picker, Some(Picker::Chat(_))) {
                    self.state.picker = None;
                }
                self.state.work.menu = None;
                let title = tr!("选择文字", "Select text");
                services::select_text(title, tr!("完成", "Done"), &text, code);
            }
            AppAction::TakeFile { cwd, path, how } => self.take_file(&cwd, &path, how),
            AppAction::Web(url, action) => services::web(&url, action),
            AppAction::TakePicture { key, how } => self.take_picture(&key, how),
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
            AppAction::OpenPicker(picker) => {
                if let Picker::Model { new_thread } = picker
                    && let Some(session) = self.state.session_mut()
                {
                    session.list_models(new_thread);
                }
                self.state.picker = Some(picker);
            }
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
            AppAction::ViewImage(key) => {
                if let (Some(picture), Some(session)) = (key.picture(), self.state.session_mut()) {
                    session.view_picture(picture);
                }
                self.state.viewer = Some(key);
            }
            AppAction::CloseViewer => self.close_viewer(cx),
            AppAction::Sent(action) => self.settle_sent(action),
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
                crate::workbench::dispatch(&mut self.state, action);
            }
            AppAction::Set(change) => {
                if self.consents(change) {
                    self.choose(change);
                }
                self.apply_look(cx);
            }
        }
        self.state.revision += 1;
    }

    fn close_viewer(&mut self, cx: &mut Cx) {
        if self.state.viewer.take().is_none() {
            return;
        }
        self.ui.image_viewer(ids!(viewer)).release(cx);
        if let Some(session) = self.state.session_mut() {
            session.close_picture();
        }
    }

    fn back(&mut self, cx: &mut Cx) {
        self.close_viewer(cx);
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

    /// Does what the user chose for the message that waits over the composer on screen.
    fn settle_sent(&mut self, action: SentAction) {
        let Some(key) = self.draft_key() else {
            return;
        };
        let Some(session) = self.state.session_mut() else {
            return;
        };
        // The host may have it after all: sending it again could double it.
        let unknown = session
            .draft(&key)
            .and_then(|draft| draft.attempt.as_ref())
            .is_some_and(|sent| sent.delivery == Delivery::Unknown);
        let result = match action {
            SentAction::Again if unknown => {
                self.state.confirm = Some(Confirm::SendAsNew { key });
                return;
            }
            SentAction::Again => session.resend(&key),
            SentAction::TakeBack => session.take_back_sent(&key),
            SentAction::Forget => {
                self.state.confirm = Some(Confirm::ForgetSent { key });
                return;
            }
        };
        self.report(Some(result));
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
                    .map(|session| session.resend(&key));
                self.report(result);
            }
            Confirm::ForgetSent { key } => {
                let result = self
                    .state
                    .session_mut()
                    .map(|session| session.forget_sent(&key));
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

    // --- tabs and new conversations ---------------------------------------------------------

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
            Tab::Workflows => session.show_workflows(None),
            Tab::Usage => crate::workbench::show_usage(&mut self.state),
            Tab::Sessions | Tab::Projects => {}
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
        self.update_widget();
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
    /// leaves only once its receipt is on storage: if that write fails it is taken back into the
    /// composer, because after a crash nothing could tell whether it arrived.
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
        #[cfg(debug_assertions)]
        if crate::demo::enabled() {
            return self.answer_demo();
        }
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
        crate::workbench::apply_outcomes(&mut self.state);
        self.follow_download();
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
            self.writing_on = session.draft(&started.thread_id).is_some();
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
}

/// The last folder of a project path.
pub fn project_name(path: &str) -> &str {
    path.rsplit(['/', '\\'])
        .find(|part| !part.is_empty())
        .unwrap_or(path)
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
