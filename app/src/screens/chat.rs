//! One conversation: the message list, delivery state, the queue and the composer, plus the
//! sheets for the model and other options, send modes, attachments and the agent's questions.
//!
//! Like Kettu's phone app, the composer carries the controls of a running turn: its button
//! stops the turn while nothing is typed, and once something is typed it steers the turn (or
//! queues, for agents that take no input mid-turn) with a separate Stop beside it. Holding the
//! button offers both ways. Waiting messages can be sent into the turn or taken back one by one.

use arco_mobile_core::{
    options,
    proto::{ContentBlock, RequestBody, ThreadStatus},
    session::{Delivery, Draft, OpenThread, SendMode, Session},
    tr, trf,
};
use makepad_widgets::*;

use crate::{
    kit::prompt_input::{PromptInputRef, PromptInputWidgetExt, Task},
    screens::sheet::{self, SheetHit},
    state::{AppAction, AppState, ImageKey, Picker},
    style,
};

live_design! {
    use link::theme::*;
    use link::shaders::*;
    use link::widgets::*;
    use crate::style::*;
    use crate::kit::messages::*;
    use crate::kit::prompt_input::*;
    use crate::screens::sheet::Sheet;

    QueueRow = <View> {
        width: Fill, height: 40
        flow: Right, spacing: 2
        align: {y: 0.5}
        <Icon> {
            icon_walk: { width: 12, height: 12 }
            draw_icon: { svg_file: dep("crate://self/resources/icons/queue.svg"), color: (ARCO_FAINT) }
        }
        text = <ArcoText> {
            width: Fill
            margin: {left: 6}
            flow: Right, draw_text: { text_style: { font_size: 10.0 } }
        }
        steer_box = <View> {
            width: Fit, height: Fit
            steer = <MiniButton> {
                draw_icon: { svg_file: dep("crate://self/resources/icons/bolt.svg") }
            }
        }
        cancel = <MiniButton> {}
    }

    pub ChatScreen = {{ChatScreen}} {
        width: Fill, height: Fill
        flow: Overlay
        main = <View> {
            width: Fill, height: Fill
            flow: Down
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
            delivery = <View> {
                visible: false
                width: Fill, height: Fit
                padding: {left: 12, right: 12, top: 4, bottom: 2}
                <RoundedView> {
                    width: Fill, height: Fit
                    flow: Down, spacing: 8
                    padding: 12
                    draw_bg: { color: (ARCO_WARNING_BG), border_radius: 7.0 }
                    text = <ArcoText> { width: Fill, draw_text: { color: (ARCO_WARNING), text_style: { font_size: 10.0 } } }
                    send_new = <QuietButton> {}
                }
            }
            queue = <View> {
                visible: false
                width: Fill, height: Fit
                padding: {left: 12, right: 12, top: 4, bottom: 0}
                <RoundedView> {
                    width: Fill, height: Fit
                    flow: Down
                    padding: {left: 12, right: 4, top: 9, bottom: 3}
                    draw_bg: { color: (ARCO_SURFACE), border_radius: 7.0, border_size: 1.0, border_color: (ARCO_BORDER) }
                    title = <SmallText> { width: Fill, draw_text: { color: (ARCO_MUTED) } }
                    list = <PortalList> {
                        width: Fill, height: 40
                        QueueRow = <QueueRow> {}
                    }
                }
            }
            composer = <ComposerTray> {}
        }
        picker = <Sheet> {
            holder = { panel = { buttons = { visible: false } } }
        }
        questions = <Sheet> {}
    }
}

/// Queued messages visible without scrolling.
const QUEUE_ROWS: usize = 3;
const QUEUE_ROW_HEIGHT: f64 = 40.0;

#[derive(Live, LiveHook, Widget)]
pub struct ChatScreen {
    #[deref]
    view: View,
    #[rust]
    filled: Option<(u64, u64)>,
    /// What each sheet row did when it was last drawn.
    #[rust]
    sheet_hits: Vec<SheetHit>,
    /// The queued message behind each queue row as last drawn.
    #[rust]
    queue_ids: Vec<String>,
}

/// One row of the questions sheet.
enum QuestionRow<'a> {
    Header(&'a str),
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
        rows.push(QuestionRow::Header(&question.text));
        let chosen = draft.chosen.get(&question.id);
        for choice in &question.choices {
            rows.push(QuestionRow::Choice {
                question: &question.id,
                label: &choice.label,
                description: choice.description.as_deref(),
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
        Some(model) => Some(
            options::split_model_name(options::current_name(model))
                .0
                .to_owned(),
        ),
        None if !options.is_empty() => Some(fallback.unwrap_or(tr!("设置", "Settings")).to_owned()),
        None => fallback.map(str::to_owned),
    };
    let mut effort = roles.effort.and_then(options::effort_label);
    if busy(roles.model) || busy(roles.effort) {
        effort = Some("…".to_owned());
    }
    prompt.set_model(cx, name.as_deref().map(|name| (name, effort.as_deref())));
    prompt.set_mode(
        cx,
        roles
            .mode
            .map(|mode| (options::current_name(mode), options::is_danger(mode))),
    );
}

/// The footer of the composer tray: the computer, the project, and how full the context is.
pub fn fill_tray_footer(
    cx: &mut Cx,
    screen: &View,
    host: &str,
    project: Option<&str>,
    context: Option<&str>,
) {
    style::set_label(
        cx,
        &screen.label(ids!(composer.host)),
        &crate::text::one_line(host, 12),
    );
    screen
        .view(ids!(composer.project_box))
        .set_visible(cx, project.is_some());
    style::set_label(
        cx,
        &screen.label(ids!(composer.project)),
        &crate::text::one_line(project.unwrap_or_default(), 14),
    );
    style::set_label(
        cx,
        &screen.label(ids!(composer.context)),
        context.unwrap_or_default(),
    );
}

/// How full the model's context is, when the agent reports it.
fn context_text(usage: &arco_mobile_core::proto::ThreadUsage) -> Option<String> {
    let usage = usage.last_turn.as_ref().or(usage.total.as_ref())?;
    let (used, window) = (usage.context_used?, usage.context_window?);
    (window > 0).then(|| trf!("上下文 {}%", "Context {}%", used * 100 / window))
}

fn delivery_text(draft: &Draft) -> Option<&'static str> {
    Some(match draft.attempt.as_ref()?.delivery {
        Delivery::Sending => return None,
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

fn queued_text(content: &[ContentBlock]) -> String {
    let text = content
        .iter()
        .find_map(|block| match block {
            ContentBlock::Text { text } if !text.trim().is_empty() => Some(text.as_str()),
            _ => None,
        })
        .unwrap_or(tr!("（附件）", "(attachment)"));
    crate::render::first_line(text).to_owned()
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
        if matches!(event, Event::Signal) {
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
                && let Some(thread_id) = session.thread.as_ref().map(|thread| thread.id.clone())
            {
                session.set_draft_text(&thread_id, &text);
                // The send button follows the text.
                self.redraw(cx);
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
        }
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
        for intent in intents {
            cx.widget_action(uid, &scope.path, intent);
        }
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        // The message list keeps the line in view in place by itself when older history arrives.
        if let Some(state) = scope.data.get_mut::<AppState>()
            && let Some(thread) = state
                .session_mut()
                .and_then(|session| session.thread.as_mut())
        {
            thread.prepended = 0;
        }
        if let Some(state) = scope.data.get::<AppState>()
            && let Some(session) = state.session()
            && self.filled != Some((state.revision, session.revision()))
        {
            self.fill(cx, state);
            self.filled = Some((state.revision, session.revision()));
        }
        let picker_uid = self.portal_list(ids!(picker.list)).widget_uid();
        let questions_uid = self.portal_list(ids!(questions.list)).widget_uid();
        let queue_uid = self.portal_list(ids!(queue.list)).widget_uid();
        while let Some(widget) = self.view.draw_walk(cx, scope, walk).step() {
            let Some(state) = scope.data.get::<AppState>() else {
                continue;
            };
            if widget.widget_uid() == picker_uid {
                let (_, rows) = sheet::picker_rows(state);
                self.sheet_hits = sheet::draw_rows(cx, &widget, &rows);
            } else if widget.widget_uid() == questions_uid {
                draw_questions(cx, &widget, state);
            } else if widget.widget_uid() == queue_uid {
                self.queue_ids = draw_queue(cx, &widget, state);
            }
        }
        DrawStep::done()
    }
}

impl ChatScreen {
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
        let delivery = delivery_text(draft);
        self.view(ids!(delivery))
            .set_visible(cx, delivery.is_some());
        self.label(ids!(delivery.text))
            .set_text(cx, delivery.unwrap_or_default());
        let unknown = draft
            .attempt
            .as_ref()
            .is_some_and(|attempt| attempt.delivery == Delivery::Unknown);
        let send_new = self.button(ids!(delivery.send_new));
        send_new.set_visible(cx, unknown);
        style::set_button(
            cx,
            &send_new,
            tr!("作为新消息发送", "Send as a new message"),
        );

        let queued = thread.queue.len();
        self.view(ids!(queue)).set_visible(cx, queued > 0);
        if queued > 0 {
            style::set_label(
                cx,
                &self.label(ids!(queue.title)),
                &trf!(
                    "{queued} 条消息排队中 · 当前回合结束后依次发送",
                    "{queued} waiting · sent in order after the running turn"
                ),
            );
            let height = QUEUE_ROW_HEIGHT * queued.min(QUEUE_ROWS) as f64;
            self.portal_list(ids!(queue.list))
                .apply_over(cx, live! { height: (height) });
        }

        let ready = state.is_ready() && thread.writable();
        let typed =
            !draft.text.trim().is_empty() || !draft.files.is_empty() || !draft.images.is_empty();
        let active = thread.is_active();
        let task = composer_task(active, typed, session.can_steer());
        let enabled = ready
            && match task {
                Task::Stop => !thread.interrupting,
                Task::Send | Task::Steer | Task::Queue => {
                    typed && !draft.is_locked() && resumable && thread.option_change.is_none()
                }
            };
        let prompt = self.prompt_input(ids!(prompt));
        prompt.configure(cx, task, enabled, draft.is_locked());
        prompt.set_stop(
            cx,
            active && task != Task::Stop,
            ready && !thread.interrupting,
        );
        prompt.set_placeholder(
            cx,
            placeholder(session, thread, state.is_ready(), resumable),
        );
        if prompt.text() != draft.text {
            prompt.set_text(cx, &draft.text);
        }
        prompt.set_attachments(cx, &draft.files, &draft.images);
        let cwd_known = summary.and_then(|summary| summary.cwd.as_ref()).is_some();
        let images = state.phone && summary.is_some_and(|s| session.accepts_images(&s.agent_id));
        prompt.set_plus_visible(cx, (cwd_known || images) && resumable && !draft.is_locked());
        let fallback =
            summary.and_then(|summary| summary.model.as_deref().or(Some(&summary.agent_id)));
        let changing = thread
            .option_change
            .as_ref()
            .map(|change| change.option_id.as_str());
        fill_capsules(cx, &prompt, &thread.options, fallback, changing);
        let host = state
            .active
            .as_ref()
            .map_or("", |active| active.record.label.as_str());
        let project = summary
            .and_then(|summary| summary.cwd.as_deref())
            .map(crate::app::project_name);
        let context = context_text(&thread.usage);
        fill_tray_footer(cx, &self.view, host, project, context.as_deref());

        let picker = state
            .picker
            .as_ref()
            .filter(|picker| !picker.on_new_thread());
        let sheet_view = self.view(ids!(picker));
        sheet_view.set_visible(cx, picker.is_some());
        if picker.is_some() {
            let (title, rows) = sheet::picker_rows(state);
            style::set_label(cx, &self.label(ids!(picker.title)), &title);
            sheet::fit_list(cx, &sheet_view, &rows);
        }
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

/// Fills the queue list and returns the queued message ID behind each row.
fn draw_queue(cx: &mut Cx2d, widget: &WidgetRef, state: &AppState) -> Vec<String> {
    let Some(session) = state.session() else {
        return Vec::new();
    };
    let Some(thread) = session.thread.as_ref() else {
        return Vec::new();
    };
    let list = widget.as_portal_list();
    let Some(mut list) = list.borrow_mut() else {
        return Vec::new();
    };
    let can_steer = session.can_steer() && thread.is_active();
    list.set_item_range(cx, 0, thread.queue.len());
    while let Some(index) = list.next_visible_item(cx) {
        let Some(message) = thread.queue.get(index) else {
            continue;
        };
        let row = list.item(cx, index, live_id!(QueueRow));
        row.label(ids!(text)).set_text(
            cx,
            &crate::text::one_line(&queued_text(&message.content), 20),
        );
        let cancelling = thread.cancelling.contains(&message.id);
        let steering = thread.steering.contains(&message.id);
        let idle = state.is_ready() && thread.writable() && !cancelling && !steering;
        row.view(ids!(steer_box)).set_visible(cx, can_steer);
        let steer = row.button(ids!(steer));
        style::set_button(
            cx,
            &steer,
            if steering {
                tr!("发送中…", "Sending…")
            } else {
                tr!("立即发送", "Send now")
            },
        );
        steer.set_enabled(cx, idle);
        let cancel = row.button(ids!(cancel));
        style::set_button(
            cx,
            &cancel,
            if cancelling {
                tr!("撤回中…", "Removing…")
            } else {
                tr!("撤回", "Remove")
            },
        );
        cancel.set_enabled(cx, idle);
        row.draw_all(cx, &mut Scope::empty());
    }
    thread
        .queue
        .iter()
        .map(|message| message.id.clone())
        .collect()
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
                item.label(ids!(name)).set_text(cx, label);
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
