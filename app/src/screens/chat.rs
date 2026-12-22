//! One conversation: the message list, delivery state, the queue and the composer, plus the
//! sheets for the model and other options, send modes, attachments and the agent's questions.
//!
//! Like Kettu's phone app, the composer carries the controls of a running turn: its button
//! stops the turn while nothing is typed, and once something is typed it steers the turn (or
//! queues, for agents that take no input mid-turn) with a separate Stop beside it. Holding the
//! button offers both ways. Waiting messages can be sent into the turn, taken back into the
//! composer for editing, or removed one by one.
//!
//! A long press on a line opens what it offers (see [`chat_actions`]); the title opens the
//! conversation menu. The find bar sits on top, the `@` menu over the composer, and side
//! questions and the file rewind float over the conversation.

use arco_mobile_core::{
    options,
    proto::{ContentBlock, RequestBody, ThreadStatus, ThreadUsage},
    session::{
        Delivery, Draft, OpenThread, Refusal, SendMode, Session, Suggestion, accept_mention,
        mention_at,
    },
    tr, trf,
};
use makepad_widgets::*;

use crate::{
    kit::{
        messages::MessagesWidgetExt,
        prompt_input::{
            self, ComposerTrayWidgetExt, PromptInputRef, PromptInputWidgetExt, Task, TrayFooter,
            TrayLink,
        },
    },
    screens::{
        chat_actions::{self, ChatAction, FindRow, SideRow},
        sheet::{self, SheetHit, SheetRow},
    },
    state::{AppAction, AppState, ImageKey, Picker},
    style,
};

live_design! {
    use link::theme::*;
    use link::arco_palette::*;
    use link::shaders::*;
    use link::widgets::*;
    use crate::style::*;
    use crate::kit::messages::*;
    use crate::kit::prompt_input::*;
    use crate::screens::sheet::Sheet;
    use crate::screens::chat_actions::*;

    // Kettu's queue actions: 30-unit icon buttons, "Send now" on a blue tint.
    QueueAction = <Button> {
        width: 30, height: 30
        padding: 0, margin: 0
        text: ""
        align: {x: 0.5, y: 0.5}
        icon_walk: { width: 14, height: 14, margin: 0 }
        draw_icon: {
            color: (ARCO_TEXT2)
            color_hover: (ARCO_TEXT2)
            color_down: (ARCO_TEXT)
            color_focus: (ARCO_TEXT2)
            color_disabled: (ARCO_FAINT)
        }
        draw_bg: {
            instance enabled: 1.0
            uniform base: #00000000
            // Pressed: a tinted face darkens, a bare one takes Kettu's 6% fill.
            fn face(self) -> vec4 {
                let pressed = vec4(self.base.xyz * 0.9, max(self.base.w, 0.06));
                let color = mix(self.base, pressed, self.down);
                return vec4(color.xyz, color.w * mix(0.45, 1.0, self.enabled));
            }
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.box(0.0, 0.0, self.rect_size.x, self.rect_size.y, 4.0);
                sdf.fill(self.face());
                return sdf.result;
            }
        }
    }

    // One waiting message: its place in the queue, its text, and what can be done with it, or
    // what is being done to it.
    QueueRow = <View> {
        width: Fill, height: 42
        flow: Right, spacing: 8
        align: {y: 0.5}
        <RoundedView> {
            width: 20, height: 20
            align: {x: 0.5, y: 0.5}
            draw_bg: { color: (ARCO_SUBTLE), border_radius: 3.0 }
            number = <Label> {
                padding: 0
                draw_text: { color: (ARCO_MUTED), text_style: <THEME_FONT_BOLD> { font_size: (ARCO_SIZE_TAG) } }
            }
        }
        text = <Label> {
            width: Fill
            padding: 0
            flow: Right
            draw_text: { color: (ARCO_TEXT), text_style: <THEME_FONT_REGULAR> { font_size: (ARCO_SIZE_FACTS) } }
        }
        status_box = <View> {
            visible: false
            width: Fit, height: Fit
            status = <Label> {
                padding: 0
                draw_text: { color: (ARCO_MUTED), text_style: <THEME_FONT_REGULAR> { font_size: (ARCO_SIZE_TAG) } }
            }
        }
        actions = <View> {
            width: Fit, height: Fit
            spacing: 4
            align: {y: 0.5}
            steer_box = <View> {
                width: Fit, height: Fit
                steer = <QueueAction> {
                    icon_walk: { width: 11, height: 14 }
                    draw_icon: {
                        svg_file: dep("crate://self/resources/icons/bolt.svg")
                        color: (ARCO_PRIMARY)
                        color_hover: (ARCO_PRIMARY)
                        color_down: (ARCO_PRIMARY_INK)
                        color_focus: (ARCO_PRIMARY)
                    }
                    draw_bg: { base: (ARCO_PRIMARY_SOFT) }
                }
            }
            edit = <QueueAction> {
                draw_icon: { svg_file: dep("crate://self/resources/icons/edit.svg") }
            }
            cancel = <QueueAction> {
                icon_walk: { width: 12, height: 12 }
                draw_icon: { svg_file: dep("crate://self/resources/icons/close.svg"), color: (ARCO_MUTED) }
                draw_bg: {
                    fn pixel(self) -> vec4 {
                        let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                        let c = self.rect_size * 0.5;
                        sdf.circle(c.x, c.y, min(c.x, c.y));
                        sdf.fill(self.face());
                        return sdf.result;
                    }
                }
            }
        }
    }

    // A white card with Kettu's 12dp corners and hairline, above the composer.
    StripCard = <View> {
        width: Fill, height: Fit
        flow: Down
        show_bg: true
        draw_bg: {
            color: (ARCO_SURFACE)
            uniform radius: (ARCO_RADIUS_ROW)
            uniform rim: (ARCO_HAIRLINE)
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.box(0.5, 0.5, self.rect_size.x - 1.0, self.rect_size.y - 1.0, self.radius);
                sdf.fill_keep(self.color);
                sdf.stroke(self.rim, 0.4);
                return sdf.result;
            }
        }
    }

    pub ChatScreen = {{ChatScreen}} {
        width: Fill, height: Fill
        flow: Overlay
        main = <View> {
            width: Fill, height: Fill
            flow: Down
            find = <FindBar> {}
            status = <View> {
                visible: false
                width: Fill, height: Fit
                flow: Right, spacing: 8
                align: {y: 0.5}
                padding: {left: 18, right: 14, top: 2, bottom: 6}
                dot = <Dot> { width: 7, height: 7 }
                text = <MutedText> { width: Fill }
            }
            messages = <Messages> {}
            // Kettu's strip for a message whose delivery is not confirmed: what it was, what
            // the phone does about it, and the one way to send it again.
            delivery = <View> {
                visible: false
                width: Fill, height: Fit
                padding: {left: 12, right: 12, top: 6, bottom: 0}
                <StripCard> {
                    flow: Right, spacing: 8
                    align: {y: 0.5}
                    padding: {left: 10, right: 6, top: 7, bottom: 7}
                    draw_bg: { color: (ARCO_WARNING_BG) }
                    checking_box = <View> {
                        width: Fit, height: Fit
                        <Icon> {
                            icon_walk: { width: 14, height: 14 }
                            draw_icon: { svg_file: dep("crate://self/resources/icons/clock.svg"), color: (ARCO_WARNING) }
                        }
                    }
                    unknown_box = <View> {
                        visible: false
                        width: Fit, height: Fit
                        <Icon> {
                            icon_walk: { width: 14, height: 14 }
                            draw_icon: { svg_file: dep("crate://self/resources/icons/alert.svg"), color: (ARCO_DANGER) }
                        }
                    }
                    <View> {
                        width: Fill, height: Fit
                        flow: Down, spacing: 1
                        message = <Label> {
                            width: Fill
                            padding: 0
                            flow: Right
                            draw_text: { color: (ARCO_TEXT), text_style: <THEME_FONT_REGULAR> { font_size: (ARCO_SIZE_FACTS) } }
                        }
                        text = <Label> {
                            width: Fill
                            padding: 0
                            flow: Right
                            draw_text: { color: (ARCO_MUTED), text_style: <THEME_FONT_REGULAR> { font_size: (ARCO_SIZE_TAG), line_spacing: 1.3 } }
                        }
                    }
                    send_new = <MiniButton> {
                        draw_text: {
                            color: (ARCO_PRIMARY)
                            color_hover: (ARCO_PRIMARY)
                            color_down: (ARCO_PRIMARY_INK)
                            color_focus: (ARCO_PRIMARY)
                            text_style: <THEME_FONT_BOLD> { font_size: (ARCO_SIZE_FACTS) }
                        }
                    }
                }
            }
            // Kettu's queue strip: folded to the first waiting message and the count, and
            // unfolded to every message with its actions.
            queue = <View> {
                visible: false
                width: Fill, height: Fit
                padding: {left: 12, right: 12, top: 6, bottom: 0}
                <StripCard> {
                    summary = <View> {
                        width: Fill, height: Fit
                        padding: {left: 10, right: 10, top: 10, bottom: 10}
                        spacing: 8
                        align: {y: 0.5}
                        cursor: Hand
                        <Icon> {
                            icon_walk: { width: 16, height: 12 }
                            draw_icon: { svg_file: dep("crate://self/resources/icons/queue.svg"), color: (ARCO_PRIMARY) }
                        }
                        first = <Label> {
                            width: Fill
                            padding: 0
                            flow: Right
                            draw_text: { color: (ARCO_TEXT), text_style: <THEME_FONT_REGULAR> { font_size: (ARCO_SIZE_FACTS) } }
                        }
                        count = <Label> {
                            padding: 0
                            draw_text: { color: (ARCO_MUTED), text_style: <THEME_FONT_REGULAR> { font_size: (ARCO_SIZE_TAG) } }
                        }
                        <Icon> {
                            icon_walk: { width: 12, height: 7 }
                            draw_icon: { svg_file: dep("crate://self/resources/icons/chevron_up.svg"), color: (ARCO_MUTED) }
                        }
                    }
                    detail = <View> {
                        visible: false
                        width: Fill, height: Fit
                        flow: Down, spacing: 6
                        padding: {left: 10, right: 10, top: 8, bottom: 4}
                        <View> {
                            width: Fill, height: Fit
                            spacing: 6
                            align: {y: 0.5}
                            head = <View> {
                                width: Fill, height: Fit
                                spacing: 6
                                padding: {top: 2, bottom: 2}
                                align: {y: 0.5}
                                cursor: Hand
                                <Icon> {
                                    icon_walk: { width: 16, height: 12 }
                                    draw_icon: { svg_file: dep("crate://self/resources/icons/queue.svg"), color: (ARCO_PRIMARY) }
                                }
                                title = <Label> {
                                    padding: 0
                                    draw_text: { color: (ARCO_TEXT), text_style: <THEME_FONT_BOLD> { font_size: (ARCO_SIZE_FACTS) } }
                                }
                            }
                            collapse = <View> {
                                width: Fit, height: Fit
                                spacing: 3
                                padding: {left: 6, right: 6, top: 4, bottom: 4}
                                align: {y: 0.5}
                                cursor: Hand
                                collapse_text = <Label> {
                                    padding: 0
                                    draw_text: { color: (ARCO_MUTED), text_style: <THEME_FONT_REGULAR> { font_size: (ARCO_SIZE_TAG) } }
                                }
                                <Icon> {
                                    icon_walk: { width: 12, height: 7 }
                                    draw_icon: { svg_file: dep("crate://self/resources/icons/down.svg"), color: (ARCO_MUTED) }
                                }
                            }
                        }
                        <Hairline> {}
                        list = <PortalList> {
                            width: Fill, height: 42
                            QueueRow = <QueueRow> {}
                        }
                    }
                }
            }
            mentions = <MentionList> {}
            composer = <ComposerTray> {}
        }
        picker = <Sheet> {
            holder = { panel = { buttons = { visible: false } } }
        }
        questions = <Sheet> {}
        side = <SidePanel> {}
        rewind = <RewindPanel> {}
    }
}

/// Queued messages the unfolded queue shows without scrolling.
const QUEUE_ROWS: usize = 4;
const QUEUE_ROW_HEIGHT: f64 = 42.0;

#[derive(Live, LiveHook, Widget)]
pub struct ChatScreen {
    #[deref]
    view: View,
    #[rust]
    filled: Option<(u64, u64)>,
    /// The sheet's rows, rebuilt only when the app or the session changed: a line's menu reads
    /// the history to decide what it offers, too much for every frame of a scroll.
    #[rust]
    sheet_rows: Vec<SheetRow>,
    /// The app and session revisions the rows were built at.
    #[rust]
    sheet_built: Option<(u64, u64)>,
    /// What each sheet row does, built with the rows.
    #[rust]
    sheet_hits: Vec<SheetHit>,
    /// The rows were built again since the list last drew them.
    #[rust]
    sheet_dirty: bool,
    /// The screen height the sheet's list was last fitted to.
    #[rust]
    sheet_height: f64,
    /// The screen's size in this frame, from its parent's layout: a view's own area is only
    /// valid once it is drawn again.
    #[rust]
    size: Vec2d,
    /// The queued message behind each queue row as last drawn.
    #[rust]
    queue_ids: Vec<String>,
    /// The queue strip is unfolded, for the conversation it was unfolded in. Like Kettu's, it
    /// starts folded and folds again once the queue is empty.
    #[rust]
    queue_open: Option<String>,
    /// Columns of a queued message's text in the strip, as last filled.
    #[rust]
    queue_columns: usize,
    /// The find matches, the side question rows and the `@` entries as last filled.
    #[rust]
    find_rows: Vec<FindRow>,
    #[rust]
    side_rows: Vec<SideRow>,
    #[rust]
    suggestions: Vec<Suggestion>,
    /// Where the `@` word of the suggestions sits in the composer text: its `@` and the caret.
    #[rust]
    mention_span: Option<(usize, usize)>,
    /// What the composer last showed of the conversation's draft; `None` until it shows the
    /// draft again after an edit it reported could not be made.
    #[rust]
    composer: Option<super::Shown>,
    /// The find bar was open when last filled, so opening it focuses the field once.
    #[rust]
    find_open: bool,
    /// The find field takes the keyboard once it has been drawn.
    #[rust]
    focus_find: bool,
    /// The matches are folded away, after one was chosen or by a tap on their count.
    #[rust]
    find_folded: bool,
}

/// One row of the questions sheet.
enum QuestionRow<'a> {
    Header(String),
    Choice {
        question: &'a str,
        label: &'a str,
        description: Option<&'a str>,
        chosen: bool,
    },
    Free(&'a str),
}

fn question_rows(state: &AppState) -> Vec<QuestionRow<'_>> {
    let Some(draft) = state.questions.as_ref() else {
        return Vec::new();
    };
    let Some(request) = state
        .session()
        .and_then(|session| session.thread.as_ref())
        .and_then(|thread| thread.timeline.as_ref())
        .and_then(|timeline| {
            timeline
                .pending_requests()
                .find(|request| request.request_id == draft.request_id)
        })
    else {
        return Vec::new();
    };
    let RequestBody::Questions { questions } = &request.body else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    for question in questions {
        rows.extend(crate::text::plain_parts(&question.text).into_iter().map(QuestionRow::Header));
        let chosen = draft.chosen.get(&question.id);
        for choice in &question.choices {
            let mut description = choice.description.as_deref();
            let parts = crate::text::plain_parts(&choice.label);
            if parts.len() > 1 {
                rows.extend(parts.into_iter().map(QuestionRow::Header));
            }
            if let Some(detail) = description {
                let parts = crate::text::plain_parts(detail);
                if parts.len() > 1 {
                    rows.extend(parts.into_iter().map(QuestionRow::Header));
                    description = None;
                }
            }
            rows.push(QuestionRow::Choice {
                question: &question.id,
                label: &choice.label,
                description,
                chosen: chosen.is_some_and(|labels| labels.contains(&choice.label)),
            });
        }
        if question.allow_free_text {
            rows.push(QuestionRow::Free(&question.id));
        }
    }
    rows
}

/// What the send button does. A running turn turns it into Stop until something is typed;
/// typed text then steers the turn, or waits for it with agents that take no input mid-turn.
/// Stop never disappears because something is typed: it moves beside the button.
pub fn composer_task(active: bool, typed: bool, can_steer: bool) -> Task {
    match (active, typed) {
        (true, false) => Task::Stop,
        (true, true) if can_steer => Task::Steer,
        (true, true) => Task::Queue,
        (false, _) => Task::Send,
    }
}

/// The intent of a tap on the send button.
pub fn submit_intent(task: Task) -> AppAction {
    match task {
        Task::Send => AppAction::Send(SendMode::Default),
        Task::Steer => AppAction::Send(SendMode::Steer),
        Task::Queue => AppAction::Send(SendMode::Queue),
        Task::Stop => AppAction::Stop,
    }
}

/// What the composer's capsules show for these options: the model with its effort, and the
/// access mode. Without a model option the conversation's reported model, or the agent, names
/// the capsule, so the other settings stay one tap away.
pub fn fill_capsules(
    cx: &mut Cx,
    prompt: &PromptInputRef,
    options: &[arco_mobile_core::proto::ConfigOption],
    fallback: Option<&str>,
    changing: Option<&str>,
) {
    let roles = options::roles(options);
    let busy = |option: Option<&arco_mobile_core::proto::ConfigOption>| {
        option.is_some_and(|option| changing == Some(option.id.as_str()))
    };
    let name = match roles.model {
        Some(model) => Some(options::split_model_name(options::current_name(model)).0),
        None if !options.is_empty() => Some(fallback.unwrap_or(tr!("设置", "Settings"))),
        None => fallback,
    };
    let mut effort = roles.effort.and_then(options::effort_label);
    if busy(roles.model) || busy(roles.effort) {
        effort = Some("…".to_owned());
    }
    prompt.set_model(cx, name.map(|name| (name, effort.as_deref())));
    prompt.set_mode(
        cx,
        roles
            .mode
            .map(|mode| (options::current_name(mode), options::is_danger(mode))),
    );
}

/// What the composer tray's footer shows, like Kettu's: the computer and its connection (with
/// the round trip through a relay), the project, the agent's tightest plan limit, and how full
/// the conversation's context is. Limits and context are read as the usage page reads them.
pub fn tray_footer(
    state: &AppState,
    project: Option<&str>,
    agent_id: Option<&str>,
    usage: Option<&ThreadUsage>,
) -> TrayFooter {
    let Some(active) = state.active.as_ref() else {
        return TrayFooter::default();
    };
    let session = &active.session;
    let agent = agent_id.and_then(|id| session.agents.iter().find(|agent| agent.id == id));
    let (limits, _) = prompt_input::conversation_limits(usage, agent);
    TrayFooter {
        host: active.record.label.clone(),
        latency_ms: active
            .record
            .relay
            .as_ref()
            .and(session.latency_ms()),
        project: project.map(str::to_owned),
        link: TrayLink::of(session.link()),
        limit: prompt_input::limit_meter(limits, arco_mobile_core::now_ms()),
        context: usage.and_then(prompt_input::context_percent),
    }
}

/// A message on its way or waiting for the host's answer: the send button shows its dots.
fn in_flight(draft: &Draft) -> bool {
    matches!(
        draft.attempt.as_ref().map(|attempt| attempt.delivery),
        Some(Delivery::Sending | Delivery::Checking)
    )
}

fn delivery_text(draft: &Draft) -> Option<&'static str> {
    Some(match draft.attempt.as_ref()?.delivery {
        Delivery::Sending => tr!("正在发送，等待电脑确认…", "Sending, waiting for the computer…"),
        Delivery::Unconfirmed | Delivery::Checking => tr!(
            "正在确认电脑是否收到这条消息，不会重复发送。",
            "Checking whether the host received this message. It will not be sent again."
        ),
        Delivery::Unknown => tr!(
            "电脑无法确认这条消息。再次发送前请先查看会话。",
            "The host cannot confirm this message. Check the conversation before sending it again."
        ),
    })
}

fn queued_text(content: &[ContentBlock]) -> &str {
    let text = content
        .iter()
        .find_map(|block| match block {
            ContentBlock::Text { text } if !text.trim().is_empty() => Some(text.as_str()),
            _ => None,
        })
        .unwrap_or(tr!("（附件）", "(attachment)"));
    crate::render::first_line(text)
}

/// The placeholder says what sending does now.
fn placeholder(
    session: &Session,
    thread: &OpenThread,
    ready: bool,
    resumable: bool,
) -> &'static str {
    if !ready {
        tr!(
            "未连接电脑，消息暂时无法发送",
            "Not connected to the computer"
        )
    } else if thread.loading {
        tr!("正在同步会话…", "Updating the conversation…")
    } else if !resumable {
        tr!("这段历史只读", "This history is read-only")
    } else if thread.is_active() && session.can_steer() {
        tr!("补充说明，立即送入当前回合…", "Add to the running turn…")
    } else if thread.is_active() {
        tr!("排队一条后续消息…", "Queue a follow-up…")
    } else {
        tr!("给智能体发消息", "Message the agent")
    }
}

impl Widget for ChatScreen {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        self.view.handle_event(cx, event, scope);
        // Draft thumbnails arrive independently of session changes.
        if matches!(event, Event::Signal)
            && self.prompt_input(ids!(prompt)).take_thumbnails_changed()
        {
            self.filled = None;
        }
        let Event::Actions(actions) = event else {
            return;
        };
        let uid = self.widget_uid();
        let mut intents = Vec::new();
        let prompt = self.prompt_input(ids!(prompt));
        if let Some(state) = scope.data.get_mut::<AppState>() {
            if let Some(text) = prompt.changed(actions)
                && let Some(session) = state.session_mut()
                && let Some(thread) = session.thread.as_ref()
            {
                let thread_id = thread.id.clone();
                // The `@` word at the caret asks for its menu; other typing asks for nothing.
                let caret = prompt.caret();
                let word = mention_at(&text, caret);
                self.mention_span = word.map(|(at, _)| (at, caret));
                let query = word.map(|(_, query)| query.to_owned());
                if thread.ops.mentions.query != query {
                    intents.push(AppAction::Chat(ChatAction::Mention(query)));
                }
                // An edit is made on what the composer showed; one that cannot be, or comes
                // before the composer showed this draft, is dropped, and the composer shows the
                // draft again before it takes more.
                self.composer =
                    super::composer_edit(self.composer.take(), &thread_id, text, |shown, text| {
                        session.edit_draft_text(&thread_id, shown, text)
                    });
                if self.composer.is_none() {
                    self.filled = None;
                }
                // The send button follows the text.
                self.redraw(cx);
            }
            if let Some(intent) = self.accept_mention(cx, &prompt, state, actions) {
                intents.push(intent);
            }
            for (row, item) in self
                .portal_list(ids!(questions.list))
                .items_with_actions(actions)
            {
                if let Some(text) = item.text_input(ids!(input)).changed(actions)
                    && let Some(QuestionRow::Free(question)) = question_rows(state).get(row)
                {
                    let question = (*question).to_owned();
                    if let Some(draft) = state.questions.as_mut() {
                        draft.free.insert(question, text);
                    }
                }
            }
        }
        let Some(state) = scope.data.get::<AppState>() else {
            return;
        };
        let thread_id = state
            .session()
            .and_then(|session| session.thread.as_ref())
            .map(|thread| thread.id.clone());
        if prompt.submitted(actions) {
            intents.push(submit_intent(prompt.task()));
        }
        if prompt.send_options_requested(actions) {
            intents.push(AppAction::OpenPicker(Picker::SendMode));
        }
        if prompt.stop_pressed(actions) {
            intents.push(AppAction::Stop);
        }
        if prompt.plus_pressed(actions) {
            intents.push(AppAction::OpenPicker(Picker::Attach { new_thread: false }));
        }
        if prompt.model_pressed(actions) {
            intents.push(AppAction::OpenPicker(Picker::Model { new_thread: false }));
        }
        if prompt.mode_pressed(actions)
            && let Some(mode) = options::roles(state.options(false)).mode
        {
            intents.push(AppAction::OpenPicker(Picker::Values {
                new_thread: false,
                option_id: mode.id.clone(),
            }));
        }
        if let Some(path) = prompt.removed_file(actions) {
            intents.push(AppAction::DetachFile(path));
        }
        if let Some(image_id) = prompt.removed_image(actions) {
            intents.push(AppAction::DetachImage(image_id));
        }
        if let Some(image_id) = prompt.opened_image(actions)
            && let Some(key) = thread_id.clone()
        {
            intents.push(AppAction::ViewImage(ImageKey::Draft { key, image_id }));
        }
        if self.button(ids!(delivery.send_new)).clicked(actions) {
            intents.push(AppAction::CheckDelivery);
        }
        for (row, item) in self
            .portal_list(ids!(queue.list))
            .items_with_actions(actions)
        {
            let Some(queue_id) = self.queue_ids.get(row) else {
                continue;
            };
            if item.button(ids!(cancel)).clicked(actions) {
                intents.push(AppAction::CancelQueued(queue_id.clone()));
            }
            if item.button(ids!(steer)).clicked(actions) {
                intents.push(AppAction::SteerQueued(queue_id.clone()));
            }
            if item.button(ids!(edit)).clicked(actions) {
                intents.push(AppAction::Chat(ChatAction::EditQueued(queue_id.clone())));
            }
        }
        self.toggle_queue(cx, actions, thread_id.as_deref());
        intents.extend(self.panel_intents(cx, actions));
        // Option sheets: a tap acts on the row as it was drawn.
        if self.view(ids!(picker.scrim)).finger_up(actions).is_some() {
            intents.push(AppAction::ClosePicker);
        }
        if state
            .picker
            .as_ref()
            .is_some_and(|picker| !picker.on_new_thread())
        {
            let list = self.portal_list(ids!(picker.list));
            intents.extend(sheet::tapped_hits(&list, actions, &self.sheet_hits));
        }
        // Questions.
        if self.button(ids!(questions.primary)).clicked(actions) {
            intents.push(AppAction::SubmitQuestions);
        }
        if self.button(ids!(questions.secondary)).clicked(actions) {
            intents.push(AppAction::DismissQuestions);
        }
        if self
            .view(ids!(questions.scrim))
            .finger_up(actions)
            .is_some()
        {
            intents.push(AppAction::Cancelled);
        }
        let list = self.portal_list(ids!(questions.list));
        let rows = question_rows(state);
        for (row, _) in super::tapped_rows(&list, actions) {
            if let Some(QuestionRow::Choice {
                question, label, ..
            }) = rows.get(row)
            {
                intents.push(AppAction::ToggleChoice {
                    question_id: (*question).to_owned(),
                    label: (*label).to_owned(),
                });
            }
        }
        // A send takes the draft as the composer showed it: a draft that changed in the
        // meantime is shown first, and the user sends again.
        if intents
            .iter()
            .any(|intent| matches!(intent, AppAction::Send(_)))
            && !thread_id.as_deref().is_some_and(|key| {
                self.composer
                    .as_ref()
                    .is_some_and(|shown| shown.shows(key, state.session().and_then(|s| s.draft(key))))
            })
        {
            intents.retain(|intent| !matches!(intent, AppAction::Send(_)));
            self.filled = None;
            self.redraw(cx);
        }
        for intent in intents {
            cx.widget_action(uid, &scope.path, intent);
        }
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        self.size = cx.peek_walk_turtle(walk).size;
        // The message list keeps the line in view in place by itself when older history arrives.
        if let Some(state) = scope.data.get_mut::<AppState>()
            && let Some(session) = state.session_mut()
            && let Some(thread) = session.thread.as_mut()
        {
            thread.prepended = 0;
            // A find match that is loaded now comes into view.
            if let Some(item_id) = session.take_jump() {
                self.messages(ids!(messages)).jump_to_item(cx, &item_id);
            }
        }
        let mut controls_changed = false;
        if let Some(state) = scope.data.get::<AppState>()
            && let Some(session) = state.session()
        {
            self.build_sheet(cx, state, session);
            if self.filled != Some((state.revision, session.controls_revision())) {
                controls_changed = true;
                self.fill(cx, state);
                self.filled = Some((state.revision, session.controls_revision()));
            }
        }
        let picker_uid = self.portal_list(ids!(picker.list)).widget_uid();
        let questions_uid = self.portal_list(ids!(questions.list)).widget_uid();
        let queue_uid = self.portal_list(ids!(queue.list)).widget_uid();
        let find_uid = self.portal_list(ids!(find.results)).widget_uid();
        let side_uid = self.portal_list(ids!(side.list)).widget_uid();
        let mentions_uid = self.portal_list(ids!(mentions.list)).widget_uid();
        while let Some(widget) = self.view.draw_walk(cx, scope, walk).step() {
            let Some(state) = scope.data.get::<AppState>() else {
                continue;
            };
            let uid = widget.widget_uid();
            if uid == picker_uid {
                let changed = std::mem::take(&mut self.sheet_dirty);
                sheet::draw_rows(cx, &widget, &self.sheet_rows, changed);
            } else if uid == questions_uid {
                draw_questions(cx, &widget, state);
            } else if uid == queue_uid {
                draw_queue(cx, &widget, state, controls_changed, self.queue_columns);
            } else if uid == find_uid {
                chat_actions::draw_find(cx, &widget, &self.find_rows);
            } else if uid == side_uid {
                chat_actions::draw_side(cx, &widget, &self.side_rows);
            } else if uid == mentions_uid {
                let columns = self.columns(56.0);
                chat_actions::draw_mentions(cx, &widget, &self.suggestions, columns);
            }
        }
        // Focus needs the field's drawn area.
        if std::mem::take(&mut self.focus_find) {
            self.text_input(ids!(find.query)).set_key_focus(cx);
        }
        // The failed turn is on screen now; the host stops flagging it once told. It ends the
        // conversation, so the end must be in view: a user reading higher up has not seen it.
        let tail = self.messages(ids!(messages)).tail_in_view();
        if let Some(failure_id) = scope
            .data
            .get::<AppState>()
            .and_then(|state| chat_actions::failure_seen(state, tail))
        {
            let action = AppAction::Chat(ChatAction::SeenFailure(failure_id));
            cx.widget_action(self.widget_uid(), &scope.path, action);
        }
        DrawStep::done()
    }
}

impl ChatScreen {
    /// Builds the open sheet's title, rows, taps and height again once the app or the session
    /// changed since they were built. Only a conversation menu reads the history; the other
    /// sheets read the controls, so streamed text does not rebuild them.
    fn build_sheet(&mut self, cx: &mut Cx, state: &AppState, session: &Session) {
        let content = match state.picker {
            Some(Picker::Chat(_)) => session.revision(),
            _ => session.controls_revision(),
        };
        let built = (state.revision, content);
        let rebuilt = self.sheet_built != Some(built);
        if rebuilt {
            self.sheet_built = Some(built);
            let (title, rows) = sheet::picker_rows(state);
            sheet::fill_title(cx, &self.view(ids!(picker)), &title);
            self.sheet_hits = sheet::hits(&rows);
            self.sheet_rows = rows;
            self.sheet_dirty = true;
        }
        // The card fits the screen; a new height refits it.
        let height = self.size.y;
        if !self.sheet_rows.is_empty() && (rebuilt || (height - self.sheet_height).abs() > 0.5) {
            self.sheet_height = height;
            sheet::fit_list(cx, &self.view(ids!(picker)), &self.sheet_rows, height);
        }
    }

    /// Unfolds the queue strip from its summary, and folds it from its header.
    fn toggle_queue(&mut self, cx: &mut Cx, actions: &Actions, thread_id: Option<&str>) {
        let tapped = |view: ViewRef| view.finger_up(actions).is_some_and(|up| up.was_tap());
        let open = if tapped(self.view(ids!(queue.summary))) {
            thread_id.map(str::to_owned)
        } else if tapped(self.view(ids!(queue.head))) || tapped(self.view(ids!(queue.collapse))) {
            None
        } else {
            return;
        };
        if self.queue_open != open {
            self.queue_open = open;
            self.filled = None;
            self.redraw(cx);
        }
    }

    /// Kettu's strip for a message the host has not confirmed: a clock while the phone checks,
    /// an alert once the host cannot tell, with the explicit way to send it again.
    fn fill_delivery(&mut self, cx: &mut Cx, draft: &Draft) {
        let text = delivery_text(draft);
        self.view(ids!(delivery)).set_visible(cx, text.is_some());
        let Some(text) = text else {
            return;
        };
        let unknown = draft
            .attempt
            .as_ref()
            .is_some_and(|attempt| attempt.delivery == Delivery::Unknown);
        self.view(ids!(delivery.checking_box))
            .set_visible(cx, !unknown);
        self.view(ids!(delivery.unknown_box))
            .set_visible(cx, unknown);
        let first = draft
            .attempt
            .as_ref()
            .map_or("", |attempt| queued_text(&attempt.content));
        let columns = self.columns(150.0);
        style::set_label(
            cx,
            &self.label(ids!(delivery.message)),
            &crate::text::one_line(first, columns),
        );
        let label = self.label(ids!(delivery.text));
        let ink = style::rgb(if unknown {
            style::ARCO_DANGER
        } else {
            style::ARCO_MUTED
        });
        label.apply_over(cx, live! { draw_text: { color: (ink) } });
        style::set_label(cx, &label, text);
        let send_new = self.button(ids!(delivery.send_new));
        send_new.set_visible(cx, unknown);
        style::set_button(cx, &send_new, tr!("作为新消息发送", "Send as new"));
    }

    /// Kettu's queue strip: folded to the first waiting message and the count, or unfolded to
    /// every message, which the list draws.
    fn fill_queue(&mut self, cx: &mut Cx, thread: &OpenThread) {
        let queued = thread.queue.len();
        self.queue_ids = thread
            .queue
            .iter()
            .map(|message| message.id.clone())
            .collect();
        if queued == 0 {
            self.queue_open = None;
        }
        self.view(ids!(queue)).set_visible(cx, queued > 0);
        let Some(first) = thread.queue.first() else {
            return;
        };
        let open = self.queue_open.as_deref() == Some(thread.id.as_str());
        self.view(ids!(queue.summary)).set_visible(cx, !open);
        self.view(ids!(queue.detail)).set_visible(cx, open);
        self.queue_columns = self.columns(150.0);
        if open {
            style::set_label(
                cx,
                &self.label(ids!(queue.title)),
                &trf!("{queued} 条排队中", "{queued} queued"),
            );
            style::set_label(
                cx,
                &self.label(ids!(queue.collapse_text)),
                tr!("收起", "Collapse"),
            );
            let height = QUEUE_ROW_HEIGHT * queued.min(QUEUE_ROWS) as f64;
            self.portal_list(ids!(queue.list))
                .apply_over(cx, live! { height: (height) });
        } else {
            let columns = self.columns(140.0);
            style::set_label(
                cx,
                &self.label(ids!(queue.first)),
                &crate::text::one_line(queued_text(&first.content), columns),
            );
            style::set_label(
                cx,
                &self.label(ids!(queue.count)),
                &trf!("{queued} 条排队", "{queued} queued"),
            );
        }
    }

    /// How many characters of 10-point text fit across the screen, less `margin`.
    fn columns(&self, margin: f64) -> usize {
        let width = if self.size.x > 0.0 {
            self.size.x
        } else {
            360.0
        };
        crate::text::columns(width - margin, 10.0)
    }

    /// Replaces the `@` word with the tapped entry of the `@` menu. A project file goes along
    /// as a `file` block too, like one attached from the file browser.
    fn accept_mention(
        &mut self,
        cx: &mut Cx,
        prompt: &PromptInputRef,
        state: &mut AppState,
        actions: &Actions,
    ) -> Option<AppAction> {
        let list = self.portal_list(ids!(mentions.list));
        let (row, _) = super::tapped_rows(&list, actions).into_iter().next()?;
        let suggestion = self.suggestions.get(row)?.clone();
        let (at, caret) = self.mention_span.take()?;
        let text = prompt.text();
        // The text moved on since the menu was drawn: leave it alone.
        text.get(at..caret).filter(|word| word.starts_with('@'))?;
        let session = state.session_mut()?;
        let thread_id = session.thread.as_ref()?.id.clone();
        // Like typing, the entry goes in where the composer showed the `@` word.
        let shown = self
            .composer
            .take()
            .filter(|shown| shown.key == thread_id && shown.text == text);
        let (chosen, caret) = accept_mention(&text, at, caret, &suggestion.insert);
        if !shown.is_some_and(|shown| session.edit_draft_text(&thread_id, &shown.text, &chosen)) {
            self.filled = None;
            self.redraw(cx);
            return None;
        }
        if let Some(path) = &suggestion.path {
            session.attach_file(&thread_id, path);
        }
        prompt.set_text_at(cx, &chosen, caret);
        self.composer = Some(super::Shown::of(&thread_id, session.draft(&thread_id)).typed(chosen));
        self.redraw(cx);
        Some(AppAction::Chat(ChatAction::Mention(None)))
    }

    /// Taps in the find bar, the side question panel and the rewind dialog.
    fn panel_intents(&mut self, cx: &mut Cx, actions: &Actions) -> Vec<AppAction> {
        let mut intents = Vec::new();
        let mut push = |action: ChatAction| intents.push(AppAction::Chat(action));
        let folded = self.find_folded;
        if let Some(text) = self.text_input(ids!(find.query)).changed(actions) {
            self.find_folded = false;
            push(ChatAction::FindText(text));
        }
        if self.button(ids!(find.count)).clicked(actions) {
            self.find_folded = !self.find_folded;
        }
        if self.button(ids!(find.close)).clicked(actions) {
            self.find_folded = false;
            push(ChatAction::CloseFind);
        }
        let results = self.portal_list(ids!(find.results));
        for (row, _) in super::tapped_rows(&results, actions) {
            if let Some(found) = self.find_rows.get(row) {
                // The list gives way to the conversation, where the match comes into view.
                self.find_folded = true;
                push(ChatAction::Jump {
                    item_id: found.item_id.clone(),
                    ordinal: found.ordinal,
                });
            }
        }
        if folded != self.find_folded {
            self.filled = None;
            self.redraw(cx);
        }
        if self.view(ids!(side.scrim)).finger_up(actions).is_some()
            || self.button(ids!(side.close)).clicked(actions)
        {
            push(ChatAction::CloseSide);
        }
        if self.button(ids!(side.clear)).clicked(actions) {
            push(ChatAction::ClearSide);
        }
        // The session keeps the field's text for this conversation and empties it once the
        // question is on its way; a refused question stays.
        let input = self.text_input(ids!(side.input));
        if let Some(text) = input.changed(actions) {
            push(ChatAction::SideText(text));
        }
        if self.button(ids!(side.ask)).clicked(actions) || input.returned(actions).is_some() {
            push(ChatAction::AskSide(input.text()));
        }
        if self.view(ids!(rewind.scrim)).finger_up(actions).is_some()
            || self.button(ids!(rewind.cancel)).clicked(actions)
        {
            push(ChatAction::CloseRewind);
        }
        if self.button(ids!(rewind.confirm)).clicked(actions) {
            push(ChatAction::ConfirmRewind);
        }
        intents
    }

    /// The find bar, the `@` menu, the side question panel and the rewind dialog of `thread`.
    fn fill_panels(
        &mut self,
        cx: &mut Cx2d,
        state: &AppState,
        session: &Session,
        thread: &OpenThread,
    ) {
        let ops = &thread.ops;
        let find_open = ops.find.is_some();
        if find_open && !self.find_open {
            self.find_folded = false;
        }
        self.find_rows = if find_open {
            chat_actions::find_rows(session, self.columns(70.0))
        } else {
            Vec::new()
        };
        chat_actions::fill_find(
            cx,
            &self.view(ids!(find)),
            session,
            self.find_rows.len(),
            self.find_folded,
        );
        self.focus_find |= find_open && !self.find_open;
        self.find_open = find_open;
        // The `@` word must still be in the draft: sending or editing elsewhere replaces the
        // text without a change from the field.
        let text = session
            .draft(&thread.id)
            .map_or("", |draft| draft.text.as_str());
        let live = self.mention_span.is_some_and(|(at, caret)| {
            mention_at(text, caret).is_some_and(|(start, query)| {
                start == at && ops.mentions.query.as_deref() == Some(query)
            })
        });
        self.suggestions = if live && state.is_ready() && thread.writable() {
            session.mention_suggestions()
        } else {
            Vec::new()
        };
        chat_actions::fill_mentions(cx, &self.view(ids!(mentions)), &self.suggestions);
        self.side_rows = if ops.side.open {
            chat_actions::side_rows(session)
        } else {
            Vec::new()
        };
        chat_actions::fill_side(cx, &self.view(ids!(side)), session, self.side_rows.len());
        chat_actions::fill_rewind(cx, &self.view(ids!(rewind)), ops.rewind.as_ref());
    }

    fn fill(&mut self, cx: &mut Cx2d, state: &AppState) {
        let Some(session) = state.session() else {
            return;
        };
        let Some(thread) = session.thread.as_ref() else {
            return;
        };
        let summary = thread.summary.as_ref();
        let resumable = summary.is_none_or(|summary| summary.resumable);
        let waiting = summary.is_some_and(|summary| summary.status == ThreadStatus::AwaitingInput);
        let (status, color) = if let Some(error) = &thread.error {
            (
                trf!("无法打开：{error}", "Could not open: {error}"),
                0xDC3F3A,
            )
        } else if thread.timeline.is_none() {
            (
                tr!("正在加载最新消息…", "Loading the latest messages…").to_owned(),
                0x0060E2,
            )
        } else if thread.is_syncing() {
            (
                tr!("正在同步会话…", "Updating the conversation…").to_owned(),
                0x0060E2,
            )
        } else if !resumable {
            (
                tr!(
                    "这段历史只读，智能体无法继续。",
                    "This history is read-only; the agent cannot continue it."
                )
                .to_owned(),
                0x9A9A9A,
            )
        } else if waiting {
            (
                tr!(
                    "智能体在等你处理下方的请求",
                    "The agent waits for you below"
                )
                .to_owned(),
                0xF2581B,
            )
        } else {
            (String::new(), 0x9A9A9A)
        };
        self.view(ids!(status)).set_visible(cx, !status.is_empty());
        style::set_label(cx, &self.label(ids!(status.text)), &status);
        let color = crate::screens::hosts::rgb(color);
        self.view(ids!(status.dot))
            .apply_over(cx, live! { draw_bg: { color: (color) } });

        let empty = Draft::default();
        let draft = session.draft(&thread.id).unwrap_or(&empty);
        self.fill_delivery(cx, draft);
        self.fill_queue(cx, thread);

        let ready = state.is_ready() && thread.writable();
        let typed =
            !draft.text.trim().is_empty() || !draft.files.is_empty() || !draft.images.is_empty();
        let active = thread.is_active();
        let task = composer_task(active, typed, session.can_steer());
        let enabled = ready
            && match task {
                Task::Stop => !thread.interrupting(),
                // Content on its way back into the draft must arrive before it can be sent.
                Task::Send | Task::Steer | Task::Queue => {
                    typed
                        && !draft.is_locked()
                        && resumable
                        && thread.option_change.is_none()
                        && !thread.ops.restoring()
                }
            };
        // Saved drafts that cannot be read yet take no input; stopping a turn still works.
        let held = session.drafts_held();
        let enabled = enabled && (task == Task::Stop || !held);
        let prompt = self.prompt_input(ids!(prompt));
        prompt.configure(
            cx,
            task,
            enabled,
            draft.is_locked() || held,
            in_flight(draft),
        );
        prompt.set_stop(
            cx,
            active && task != Task::Stop,
            ready && !thread.interrupting(),
        );
        let hint = if held {
            Refusal::DraftsUnread.to_string()
        } else {
            placeholder(session, thread, state.is_ready(), resumable).to_string()
        };
        prompt.set_placeholder(cx, &hint);
        if self.composer.as_ref().is_some_and(|shown| shown.key != thread.id) {
            prompt.release_editor_focus(cx);
        }
        if super::bind_composer(&mut self.composer, &thread.id, Some(draft)) {
            prompt.set_text(cx, &draft.text);
        }
        prompt.set_attachments(cx, &draft.files, &draft.images);
        let cwd_known = summary.and_then(|summary| summary.cwd.as_ref()).is_some();
        let images = state.phone && summary.is_some_and(|s| session.accepts_images(&s.agent_id));
        // "+" also lists the agent's slash commands.
        let commands = !thread.commands.is_empty();
        prompt.set_plus_visible(
            cx,
            (cwd_known || images || commands) && resumable && !draft.is_locked(),
        );
        let fallback =
            summary.and_then(|summary| summary.model.as_deref().or(Some(&summary.agent_id)));
        let changing = thread
            .option_change
            .as_ref()
            .map(|change| change.option_id.as_str());
        fill_capsules(cx, &prompt, &thread.options, fallback, changing);
        let project = summary
            .and_then(|summary| summary.cwd.as_deref())
            .map(crate::app::project_name);
        let agent = summary.map(|summary| summary.agent_id.as_str());
        let footer = tray_footer(state, project, agent, Some(&thread.usage));
        self.composer_tray(ids!(composer)).set_footer(cx, footer);
        self.fill_panels(cx, state, session, thread);

        // Its title and rows are built in `build_sheet`.
        let picker = state
            .picker
            .as_ref()
            .filter(|picker| !picker.on_new_thread());
        self.view(ids!(picker)).set_visible(cx, picker.is_some());
        self.view(ids!(questions))
            .set_visible(cx, state.questions.is_some());
        if state.questions.is_some() {
            style::set_label(
                cx,
                &self.label(ids!(questions.title)),
                tr!("回答智能体的问题", "Answer the agent's questions"),
            );
            style::set_button(
                cx,
                &self.button(ids!(questions.primary)),
                tr!("发送回答", "Send answers"),
            );
            style::set_button(
                cx,
                &self.button(ids!(questions.secondary)),
                tr!("忽略", "Dismiss"),
            );
        }
    }
}

/// Rebind only new rows or changed controls, even when the conversation scrolls. A row shows
/// Kettu's icon actions, "Send now" only while the agent takes input mid-turn; while one of
/// them is under way the row says so instead.
fn draw_queue(cx: &mut Cx2d, widget: &WidgetRef, state: &AppState, changed: bool, columns: usize) {
    let Some(session) = state.session() else {
        return;
    };
    let Some(thread) = session.thread.as_ref() else {
        return;
    };
    let list = widget.as_portal_list();
    let Some(mut list) = list.borrow_mut() else {
        return;
    };
    let can_steer = session.can_steer() && thread.is_active();
    list.set_item_range(cx, 0, thread.queue.len());
    while let Some(index) = list.next_visible_item(cx) {
        let Some(message) = thread.queue.get(index) else {
            continue;
        };
        let (row, existed) = list.item_with_existed(cx, index, live_id!(QueueRow));
        if existed && !changed {
            row.draw_all(cx, &mut Scope::empty());
            continue;
        }
        style::set_label(cx, &row.label(ids!(number)), &(index + 1).to_string());
        style::set_label(
            cx,
            &row.label(ids!(text)),
            &crate::text::one_line(queued_text(&message.content), columns),
        );
        let cancelling = thread.cancelling.contains(&message.id);
        let steering = thread.steering.contains(&message.id);
        // Locked while it returns, and once back until the queue drops it.
        let busy = thread.is_queue_busy(&message.id);
        let status = if cancelling {
            Some(tr!("撤回中…", "Removing…"))
        } else if steering {
            Some(tr!("发送中…", "Sending…"))
        } else if busy {
            Some(tr!("退回中…", "Returning…"))
        } else {
            None
        };
        row.view(ids!(status_box)).set_visible(cx, status.is_some());
        row.view(ids!(actions)).set_visible(cx, status.is_none());
        if let Some(status) = status {
            style::set_label(cx, &row.label(ids!(status)), status);
        }
        let idle = state.is_ready() && thread.writable() && !busy;
        style::set_enabled(
            cx,
            &row.button(ids!(edit)),
            idle && !thread.ops.rolling_back,
        );
        row.view(ids!(steer_box)).set_visible(cx, can_steer);
        style::set_enabled(cx, &row.button(ids!(steer)), idle);
        style::set_enabled(cx, &row.button(ids!(cancel)), idle);
        row.draw_all(cx, &mut Scope::empty());
    }
}

fn draw_questions(cx: &mut Cx2d, widget: &WidgetRef, state: &AppState) {
    let rows = question_rows(state);
    let list = widget.as_portal_list();
    let Some(mut list) = list.borrow_mut() else {
        return;
    };
    list.set_item_range(cx, 0, rows.len());
    while let Some(index) = list.next_visible_item(cx) {
        let Some(row) = rows.get(index) else {
            continue;
        };
        let item = match row {
            QuestionRow::Header(text) => {
                let item = list.item(cx, index, live_id!(Header));
                item.label(ids!(text)).set_text(cx, text);
                item
            }
            QuestionRow::Choice {
                label,
                description,
                chosen,
                ..
            } => {
                let item = list.item(cx, index, live_id!(Choice));
                item.label(ids!(name)).set_text(cx, &crate::text::one_line(label, 384));
                let description = description.unwrap_or_default();
                item.view(ids!(detail_box))
                    .set_visible(cx, !description.is_empty());
                item.label(ids!(description)).set_text(cx, description);
                item.view(ids!(check)).set_visible(cx, *chosen);
                // A chosen answer is tinted blue, like Kettu's selected choice.
                let fill = if *chosen {
                    crate::screens::hosts::rgb(0xEEF4FD)
                } else {
                    vec4(0.0, 0.0, 0.0, 0.0)
                };
                item.apply_over(cx, live! { draw_bg: { color: (fill) } });
                item
            }
            QuestionRow::Free(question) => {
                let item = list.item(cx, index, live_id!(Free));
                let text = state
                    .questions
                    .as_ref()
                    .and_then(|draft| draft.free.get(*question))
                    .map_or("", String::as_str);
                let input = item.text_input(ids!(input));
                style::set_placeholder(cx, &input, tr!("其他回答", "Other answer"));
                if input.text() != text {
                    input.set_text(cx, text);
                }
                item
            }
        };
        item.draw_all(cx, &mut Scope::empty());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_running_turn_turns_send_into_stop_steer_or_queue() {
        assert_eq!(composer_task(true, false, true), Task::Stop);
        assert_eq!(composer_task(true, true, true), Task::Steer);
        assert_eq!(composer_task(true, true, false), Task::Queue);
        assert_eq!(composer_task(false, true, true), Task::Send);
        assert!(matches!(
            submit_intent(Task::Steer),
            AppAction::Send(SendMode::Steer)
        ));
        assert!(matches!(submit_intent(Task::Stop), AppAction::Stop));
    }
}
