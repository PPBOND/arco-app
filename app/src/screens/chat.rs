//! One conversation: options, the message list, delivery state, the queue and the composer, plus
//! the sheets for picking values and answering questions.

use arco_mobile_core::{
    proto::{ConfigOption, ContentBlock, RequestBody},
    session::{Delivery, Draft},
    tr, trf,
};
use makepad_widgets::*;

use crate::{
    kit::{
        messages::MessagesWidgetExt,
        prompt_input::{PromptInputWidgetExt, Task},
    },
    screens::sheet,
    state::{AppAction, AppState, Picker},
    style,
};

live_design! {
    use link::theme::*;
    use link::shaders::*;
    use link::widgets::*;
    use crate::style::*;
    use crate::kit::messages::*;
    use crate::kit::prompt_input::*;

    pub Sheet = <View> {
        visible: false
        width: Fill, height: Fill
        flow: Overlay
        scrim = <View> {
            width: Fill, height: Fill
            cursor: Default
            show_bg: true
            draw_bg: { color: #1C1C1A66 }
        }
        holder = <View> {
            width: Fill, height: Fill
            align: {y: 1.0}
            panel = <RoundedView> {
                width: Fill, height: 480
                flow: Down, spacing: 10
                padding: {left: 14, right: 14, top: 18, bottom: 16}
                draw_bg: { color: (ARCO_BG), border_radius: 11.0 }
                title = <TitleText> { width: Fill, padding: {left: 6} }
                list = <PortalList> {
                    width: Fill, height: Fill
                    Choice = <ListRow> {
                        margin: {left: 0, right: 0, top: 4, bottom: 4}
                        name = <StrongText> { width: Fill }
                        description = <MutedText> { width: Fill }
                    }
                    Header = <View> {
                        width: Fill, height: Fit
                        padding: {left: 6, right: 6, top: 12, bottom: 6}
                        text = <StrongText> { width: Fill }
                    }
                    Free = <View> {
                        width: Fill, height: Fit
                        padding: {left: 0, right: 0, top: 4, bottom: 8}
                        input = <Field> {}
                    }
                }
                buttons = <View> {
                    width: Fill, height: Fit
                    spacing: 10
                    primary = <ArcoButton> { width: Fill }
                    secondary = <QuietButton> { width: Fill, height: 48 }
                }
            }
        }
    }

    QueueRow = <View> {
        width: Fill, height: 38
        flow: Right, spacing: 8
        align: {y: 0.5}
        text = <MutedText> { width: Fill, draw_text: { wrap: Ellipsis } }
        cancel = <ChipButton> {}
    }

    pub ChatScreen = {{ChatScreen}} {
        width: Fill, height: Fill
        flow: Overlay
        main = <View> {
            width: Fill, height: Fill
            flow: Down
            options = <View> {
                width: Fill, height: Fit
                flow: RightWrap, spacing: 6
                padding: {left: 14, right: 14, top: 2, bottom: 6}
                opt0 = <ChipButton> {}
                opt1 = <ChipButton> {}
                opt2 = <ChipButton> {}
                opt3 = <ChipButton> {}
            }
            status = <View> {
                width: Fill, height: Fit
                flow: Right, spacing: 8
                align: {y: 0.5}
                padding: {left: 18, right: 14, top: 2, bottom: 4}
                dot = <Dot> { width: 7, height: 7 }
                text = <MutedText> { width: Fill }
                stop = <ChipButton> {
                    visible: false
                    draw_icon: { svg_file: dep("crate://self/resources/icons/stop.svg"), color: (ARCO_DANGER) }
                }
            }
            messages = <Messages> {}
            delivery = <View> {
                visible: false
                width: Fill, height: Fit
                padding: {left: 14, right: 14, top: 4, bottom: 4}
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
                flow: Down, spacing: 2
                padding: {left: 18, right: 14, top: 4}
                title = <SmallText> { width: Fill, draw_text: { color: (ARCO_MUTED) } }
                list = <PortalList> {
                    width: Fill, height: 38
                    QueueRow = <QueueRow> {}
                }
            }
            <View> {
                width: Fill, height: Fit
                padding: {left: 12, right: 12, top: 6, bottom: 12}
                prompt = <PromptInput> {}
            }
        }
        picker = <Sheet> {
            holder = { panel = { buttons = { primary = { visible: false } } } }
        }
        questions = <Sheet> {}
    }
}

/// Option chips on screen. With more options the last chip opens the full list.
const OPTION_CHIPS: usize = 4;
/// Queued messages visible without scrolling.
const QUEUE_ROWS: usize = 3;
const QUEUE_ROW_HEIGHT: f64 = 38.0;

#[derive(Live, LiveHook, Widget)]
pub struct ChatScreen {
    #[deref]
    view: View,
    /// What each sheet row did when it was last drawn.
    #[rust]
    sheet_actions: Vec<AppAction>,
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

/// What each option chip shows and opens. Every option stays reachable: past the chips' room
/// the last chip opens the list of all options.
pub fn option_chips(options: &[ConfigOption], new_thread: bool) -> Vec<(String, Picker)> {
    let direct = if options.len() > OPTION_CHIPS {
        OPTION_CHIPS - 1
    } else {
        options.len()
    };
    let mut chips: Vec<(String, Picker)> = options[..direct]
        .iter()
        .map(|option| {
            (
                sheet::option_label(option),
                Picker::Values {
                    new_thread,
                    option_id: option.id.clone(),
                },
            )
        })
        .collect();
    if direct < options.len() {
        chips.push((
            trf!("全部选项（{}）", "All options ({})", options.len()),
            Picker::Options { new_thread },
        ));
    }
    chips
}

/// The composer's button and whether a separate Stop shows. Stop never disappears because
/// something is typed: the composer then sends, and the status row keeps Stop.
pub fn composer_task(active: bool, typed: bool) -> (Task, bool) {
    match (active, typed) {
        (true, false) => (Task::Stop, true),
        (true, true) => (Task::Send, true),
        (false, _) => (Task::Send, false),
    }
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
            ContentBlock::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .unwrap_or(tr!("（附件）", "(attachment)"));
    crate::render::first_line(text).to_owned()
}

impl Widget for ChatScreen {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        self.view.handle_event(cx, event, scope);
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
                // Send turns on or off with the text.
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
        if prompt.submitted(actions) {
            intents.push(match prompt.task() {
                Task::Send => AppAction::Send,
                Task::Stop => AppAction::Stop,
            });
        }
        if self.button(ids!(status.stop)).clicked(actions) {
            intents.push(AppAction::Stop);
        }
        if prompt.attach_pressed(actions) {
            intents.push(AppAction::AttachFile);
        }
        if prompt.image_pressed(actions) {
            intents.push(AppAction::AttachImage);
        }
        if prompt.clear_files_pressed(actions) {
            intents.push(AppAction::DetachFile(String::new()));
        }
        if self.button(ids!(delivery.send_new)).clicked(actions) {
            intents.push(AppAction::CheckDelivery);
        }
        let chips = option_chips(state.options(false), false);
        for (index, id) in [ids!(opt0), ids!(opt1), ids!(opt2), ids!(opt3)]
            .iter()
            .enumerate()
        {
            if self.button(*id).clicked(actions)
                && let Some((_, picker)) = chips.get(index)
            {
                intents.push(AppAction::OpenPicker(picker.clone()));
            }
        }
        for (row, item) in self.portal_list(ids!(queue.list)).items_with_actions(actions) {
            if item.button(ids!(cancel)).clicked(actions)
                && let Some(queue_id) = self.queue_ids.get(row)
            {
                intents.push(AppAction::CancelQueued(queue_id.clone()));
            }
        }
        // Picker sheet: a tap acts on the row as it was drawn.
        if self.button(ids!(picker.secondary)).clicked(actions)
            || self.view(ids!(picker.scrim)).finger_up(actions).is_some()
        {
            intents.push(AppAction::ClosePicker);
        }
        if state.picker.as_ref().is_some_and(|picker| !picker.on_new_thread()) {
            let list = self.portal_list(ids!(picker.list));
            for (row, _) in super::tapped_rows(&list, actions) {
                if let Some(action) = self.sheet_actions.get(row) {
                    intents.push(action.clone());
                }
            }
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
        if let Some(state) = scope.data.get_mut::<AppState>()
            && let Some(thread) = state
                .session_mut()
                .and_then(|session| session.thread.as_mut())
        {
            let added = std::mem::take(&mut thread.prepended);
            if added > 0 {
                self.messages(ids!(messages)).anchor_prepended(added);
            }
        }
        if let Some(state) = scope.data.get::<AppState>() {
            self.fill(cx, state);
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
                self.sheet_actions = sheet::draw_rows(cx, &widget, &rows);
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
        let chips = option_chips(&thread.options, false);
        for (index, id) in [ids!(opt0), ids!(opt1), ids!(opt2), ids!(opt3)]
            .iter()
            .enumerate()
        {
            let button = self.button(*id);
            match chips.get(index) {
                Some((label, picker)) => {
                    button.set_visible(cx, true);
                    let pending = matches!(picker, Picker::Values { option_id, .. }
                        if thread.option_change.as_ref().is_some_and(|change| &change.option_id == option_id));
                    let label = if pending {
                        format!("{label} …")
                    } else {
                        label.clone()
                    };
                    button.set_text(cx, &label);
                }
                None => button.set_visible(cx, false),
            }
        }
        self.view(ids!(options))
            .set_visible(cx, !thread.options.is_empty());

        let resumable = thread
            .summary
            .as_ref()
            .is_none_or(|summary| summary.resumable);
        let waiting = thread
            .summary
            .as_ref()
            .is_some_and(|summary| summary.status == arco_mobile_core::proto::ThreadStatus::AwaitingInput);
        let (status, color) = if let Some(error) = &thread.error {
            (trf!("无法打开：{error}", "Could not open: {error}"), 0xD14343)
        } else if thread.timeline.is_none() {
            (tr!("正在加载最新消息…", "Loading the latest messages…").to_owned(), 0x3366E6)
        } else if thread.is_syncing() {
            (tr!("正在同步会话…", "Updating the conversation…").to_owned(), 0x3366E6)
        } else if !resumable {
            (
                tr!(
                    "这段历史只读，智能体无法继续。",
                    "This history is read-only; the agent cannot continue it."
                )
                .to_owned(),
                0xAFADA6,
            )
        } else if waiting {
            (tr!("等待你处理", "Waiting for you").to_owned(), 0xF2661B)
        } else if thread.is_active() {
            (tr!("智能体正在工作", "The agent is working").to_owned(), 0x3366E6)
        } else {
            (String::new(), 0xAFADA6)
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
        style::set_button(cx, &send_new, tr!("作为新消息发送", "Send as a new message"));

        let queued = thread.queue.len();
        self.view(ids!(queue)).set_visible(cx, queued > 0);
        if queued > 0 {
            style::set_label(
                cx,
                &self.label(ids!(queue.title)),
                &trf!(
                    "{queued} 条消息在排队，当前回合结束后发送",
                    "{queued} message(s) waiting for the current turn to end"
                ),
            );
            let height = QUEUE_ROW_HEIGHT * queued.min(QUEUE_ROWS) as f64;
            self.portal_list(ids!(queue.list))
                .apply_over(cx, live! { height: (height) });
        }

        let ready = state.is_ready();
        let typed =
            !draft.text.trim().is_empty() || !draft.files.is_empty() || !draft.images.is_empty();
        let (task, separate_stop) = composer_task(thread.is_active(), typed);
        let stop = self.button(ids!(status.stop));
        stop.set_visible(cx, separate_stop && task == Task::Send);
        style::set_button(cx, &stop, tr!("停止", "Stop"));
        if separate_stop && task == Task::Send {
            self.view(ids!(status)).set_visible(cx, true);
        }
        stop.set_enabled(cx, ready && !thread.interrupting);
        let enabled = ready
            && match task {
                Task::Stop => !thread.interrupting,
                Task::Send => typed && !draft.is_locked() && resumable,
            };
        let prompt = self.prompt_input(ids!(prompt));
        prompt.configure(cx, task, enabled, draft.is_locked());
        if prompt.text() != draft.text {
            prompt.set_text(cx, &draft.text);
        }
        prompt.set_files(cx, &draft.files, draft.images.len());
        let cwd_known = thread
            .summary
            .as_ref()
            .and_then(|summary| summary.cwd.as_ref())
            .is_some();
        prompt.set_attach_visible(cx, cwd_known && resumable);
        let images = thread
            .summary
            .as_ref()
            .is_some_and(|summary| session.accepts_images(&summary.agent_id));
        prompt.set_image_visible(cx, state.phone && images && resumable);

        let picker = state.picker.as_ref().filter(|picker| !picker.on_new_thread());
        self.view(ids!(picker)).set_visible(cx, picker.is_some());
        if picker.is_some() {
            let (title, _) = sheet::picker_rows(state);
            style::set_label(cx, &self.label(ids!(picker.title)), &title);
            style::set_button(cx, &self.button(ids!(picker.secondary)), tr!("关闭", "Close"));
        }
        self.view(ids!(questions))
            .set_visible(cx, state.questions.is_some());
        if state.questions.is_some() {
            style::set_label(
                cx,
                &self.label(ids!(questions.title)),
                tr!("回答智能体的问题", "Answer the agent's questions"),
            );
            style::set_button(cx, &self.button(ids!(questions.primary)), tr!("发送回答", "Send answers"));
            style::set_button(cx, &self.button(ids!(questions.secondary)), tr!("忽略", "Dismiss"));
        }
    }
}

/// Fills the queue list and returns the queued message ID behind each row.
fn draw_queue(cx: &mut Cx2d, widget: &WidgetRef, state: &AppState) -> Vec<String> {
    let Some(thread) = state.session().and_then(|session| session.thread.as_ref()) else {
        return Vec::new();
    };
    let list = widget.as_portal_list();
    let Some(mut list) = list.borrow_mut() else {
        return Vec::new();
    };
    list.set_item_range(cx, 0, thread.queue.len());
    while let Some(index) = list.next_visible_item(cx) {
        let Some(message) = thread.queue.get(index) else {
            continue;
        };
        let row = list.item(cx, index, live_id!(QueueRow));
        row.label(ids!(text)).set_text(cx, &queued_text(&message.content));
        let cancelling = thread.cancelling.contains(&message.id);
        let button = row.button(ids!(cancel));
        style::set_button(
            cx,
            &button,
            if cancelling {
                tr!("正在取消…", "Cancelling…")
            } else {
                tr!("取消", "Cancel")
            },
        );
        button.set_enabled(cx, !cancelling && state.is_ready());
        row.draw_all(cx, &mut Scope::empty());
    }
    thread.queue.iter().map(|message| message.id.clone()).collect()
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
                let mark = if *chosen { "✓ " } else { "" };
                item.label(ids!(name))
                    .set_text(cx, &format!("{mark}{label}"));
                item.label(ids!(description))
                    .set_text(cx, description.unwrap_or_default());
                // A chosen answer is outlined in blue, like Kettu's selected choice.
                let (fill, text) = if *chosen {
                    (crate::screens::hosts::rgb(0xE8EEFD), crate::screens::hosts::rgb(0x2954C4))
                } else {
                    (crate::screens::hosts::rgb(0xFFFFFF), crate::screens::hosts::rgb(0x1C1C1A))
                };
                item.apply_over(cx, live! { draw_bg: { color: (fill) } });
                item.label(ids!(name))
                    .apply_over(cx, live! { draw_text: { color: (text) } });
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
    use arco_mobile_core::proto::{ConfigCategory, ConfigChoice};

    fn option(id: &str) -> ConfigOption {
        ConfigOption {
            id: id.into(),
            name: id.into(),
            description: None,
            category: ConfigCategory::Other,
            current_value: "a".into(),
            choices: vec![ConfigChoice {
                value: "a".into(),
                name: "A".into(),
                description: None,
                group: None,
                danger: false,
            }],
        }
    }

    #[test]
    fn every_option_stays_reachable_past_the_chips() {
        let four: Vec<_> = ["a", "b", "c", "d"].into_iter().map(option).collect();
        assert_eq!(option_chips(&four, false).len(), 4);
        let five: Vec<_> = ["a", "b", "c", "d", "model"].into_iter().map(option).collect();
        let chips = option_chips(&five, true);
        assert_eq!(chips.len(), 4);
        assert_eq!(chips[3].0, "全部选项（5）");
        assert_eq!(chips[3].1, Picker::Options { new_thread: true });
    }

    #[test]
    fn typing_never_hides_stop() {
        assert_eq!(composer_task(true, false), (Task::Stop, true));
        assert_eq!(composer_task(true, true), (Task::Send, true));
        assert_eq!(composer_task(false, true), (Task::Send, false));
    }
}
