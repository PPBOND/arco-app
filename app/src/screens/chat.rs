//! One conversation: options, the message list, delivery state and the composer, plus the sheets
//! for picking an option value and answering questions.

use arco_mobile_core::{
    proto::{ConfigOption, RequestBody},
    session::{Delivery, Draft},
};
use makepad_widgets::*;

use crate::{
    kit::{
        messages::MessagesWidgetExt,
        prompt_input::{PromptInputWidgetExt, Task},
    },
    state::{AppAction, AppState},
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
            draw_bg: { color: #10182866 }
        }
        holder = <View> {
            width: Fill, height: Fill
            align: {y: 1.0}
            panel = <RoundedView> {
                width: Fill, height: 440
                flow: Down, spacing: 8
                padding: {left: 12, right: 12, top: 14, bottom: 14}
                draw_bg: { color: (ARCO_SURFACE), border_radius: 14.0 }
                title = <StrongText> { width: Fill }
                list = <PortalList> {
                    width: Fill, height: Fill
                    Choice = <ListRow> {
                        name = <ArcoText> { width: Fill }
                        description = <MutedText> { width: Fill }
                    }
                    Header = <View> {
                        width: Fill, height: Fit
                        padding: {left: 4, right: 4, top: 12, bottom: 4}
                        text = <StrongText> { width: Fill }
                    }
                    Free = <View> {
                        width: Fill, height: Fit
                        padding: {left: 4, right: 4, top: 4, bottom: 8}
                        input = <Field> { empty_text: "Other answer" }
                    }
                }
                buttons = <View> {
                    width: Fill, height: Fit
                    spacing: 8
                    primary = <ArcoButton> { text: "Submit" }
                    secondary = <QuietButton> { height: 40, text: "Close" }
                }
            }
        }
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
                padding: {left: 12, right: 12, top: 6, bottom: 6}
                opt0 = <ChipButton> {}
                opt1 = <ChipButton> {}
                opt2 = <ChipButton> {}
                opt3 = <ChipButton> {}
            }
            status = <View> {
                width: Fill, height: Fit
                padding: {left: 16, right: 16, top: 2, bottom: 2}
                text = <MutedText> { width: Fill }
            }
            messages = <Messages> {}
            delivery = <View> {
                visible: false
                width: Fill, height: Fit
                flow: Down, spacing: 6
                padding: {left: 16, right: 16, top: 8, bottom: 8}
                show_bg: true
                draw_bg: { color: (ARCO_WARNING_BG) }
                text = <ArcoText> { width: Fill, draw_text: { color: (ARCO_WARNING) } }
                send_new = <QuietButton> { text: "Send as a new message" }
            }
            queue = <View> {
                width: Fill, height: Fit
                padding: {left: 16, right: 16}
                text = <MutedText> { width: Fill }
            }
            <View> {
                width: Fill, height: Fit
                padding: {left: 8, right: 8, top: 6, bottom: 10}
                prompt = <PromptInput> {}
            }
        }
        picker = <Sheet> {
            holder = { panel = { buttons = { primary = { visible: false } secondary = { text: "Close" } } } }
        }
        questions = <Sheet> {
            holder = { panel = { buttons = { primary = { text: "Send answers" } secondary = { text: "Dismiss" } } } }
        }
    }
}

#[derive(Live, LiveHook, Widget)]
pub struct ChatScreen {
    #[deref]
    view: View,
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

fn option_label(option: &ConfigOption) -> String {
    let value = option
        .choices
        .iter()
        .find(|choice| choice.value == option.current_value)
        .map_or(option.current_value.as_str(), |choice| choice.name.as_str());
    format!("{}: {value}", option.name)
}

fn delivery_text(draft: &Draft) -> Option<&'static str> {
    Some(match draft.attempt.as_ref()?.delivery {
        Delivery::Sending => return None,
        Delivery::Unconfirmed | Delivery::Checking => {
            "Checking whether the host received this message. It will not be sent again."
        }
        Delivery::Unknown => {
            "The host cannot confirm this message. Check the conversation before sending it again."
        }
    })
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
        if prompt.attach_pressed(actions) {
            intents.push(AppAction::AttachFile);
        }
        if prompt.clear_files_pressed(actions) {
            intents.push(AppAction::DetachFile(String::new()));
        }
        if self.button(ids!(delivery.send_new)).clicked(actions) {
            intents.push(AppAction::CheckDelivery);
        }
        for (index, id) in [ids!(opt0), ids!(opt1), ids!(opt2), ids!(opt3)]
            .iter()
            .enumerate()
        {
            if self.button(*id).clicked(actions)
                && let Some(option) = state.options(false).get(index)
            {
                intents.push(AppAction::OpenPicker {
                    new_thread: false,
                    option_id: option.id.clone(),
                });
            }
        }
        // Option picker.
        if self.button(ids!(picker.secondary)).clicked(actions)
            || self.view(ids!(picker.scrim)).finger_up(actions).is_some()
        {
            intents.push(AppAction::ClosePicker);
        }
        if let Some(picker) = state.picker.as_ref().filter(|picker| !picker.new_thread) {
            let list = self.portal_list(ids!(picker.list));
            let choices = state
                .options(false)
                .iter()
                .find(|option| option.id == picker.option_id)
                .map(|option| option.choices.as_slice())
                .unwrap_or_default();
            for (row, _) in super::tapped_rows(&list, actions) {
                if let Some(choice) = choices.get(row) {
                    intents.push(AppAction::PickOption(choice.value.clone()));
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
        while let Some(widget) = self.view.draw_walk(cx, scope, walk).step() {
            let Some(state) = scope.data.get::<AppState>() else {
                continue;
            };
            if widget.widget_uid() == picker_uid {
                draw_picker(cx, &widget, state);
            } else if widget.widget_uid() == questions_uid {
                draw_questions(cx, &widget, state);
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
        let options = &thread.options;
        for (index, id) in [ids!(opt0), ids!(opt1), ids!(opt2), ids!(opt3)]
            .iter()
            .enumerate()
        {
            let button = self.button(*id);
            match options.get(index) {
                Some(option) => {
                    button.set_visible(cx, true);
                    let pending = thread
                        .option_change
                        .as_ref()
                        .is_some_and(|change| change.option_id == option.id);
                    let label = if pending {
                        format!("{} …", option_label(option))
                    } else {
                        option_label(option)
                    };
                    button.set_text(cx, &label);
                }
                None => button.set_visible(cx, false),
            }
        }
        self.view(ids!(options))
            .set_visible(cx, !options.is_empty());

        let resumable = thread
            .summary
            .as_ref()
            .is_none_or(|summary| summary.resumable);
        let status = if let Some(error) = &thread.error {
            format!("Could not open: {error}")
        } else if thread.timeline.is_none() {
            "Loading the latest messages…".to_owned()
        } else if !resumable {
            "This history is read-only; the agent cannot continue it.".to_owned()
        } else {
            String::new()
        };
        self.label(ids!(status.text)).set_text(cx, &status);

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
        self.button(ids!(delivery.send_new))
            .set_visible(cx, unknown);

        let queued = thread.queue.len();
        let queue = if queued == 0 {
            String::new()
        } else {
            format!("{queued} message(s) waiting on the host for the current turn to end")
        };
        self.label(ids!(queue.text)).set_text(cx, &queue);

        let prompt = self.prompt_input(ids!(prompt));
        let ready = state.is_ready();
        let typed = !draft.text.trim().is_empty() || !draft.files.is_empty();
        let task = if thread.is_active() && !typed {
            Task::Stop
        } else {
            Task::Send
        };
        let enabled = ready
            && match task {
                Task::Stop => !thread.interrupting,
                Task::Send => typed && !draft.is_locked() && resumable,
            };
        prompt.configure(cx, task, enabled, draft.is_locked());
        if prompt.text() != draft.text {
            prompt.set_text(cx, &draft.text);
        }
        prompt.set_files(cx, &draft.files);
        let cwd_known = thread
            .summary
            .as_ref()
            .and_then(|summary| summary.cwd.as_ref())
            .is_some();
        prompt.set_attach_visible(cx, cwd_known && resumable);

        let picker = state.picker.as_ref().filter(|picker| !picker.new_thread);
        self.view(ids!(picker)).set_visible(cx, picker.is_some());
        if let Some(picker) = picker
            && let Some(option) = thread
                .options
                .iter()
                .find(|option| option.id == picker.option_id)
        {
            self.label(ids!(picker.title)).set_text(cx, &option.name);
        }
        self.view(ids!(questions))
            .set_visible(cx, state.questions.is_some());
        self.label(ids!(questions.title))
            .set_text(cx, "Answer the agent's questions");
    }
}

/// Fills an option picker list. Shared with the new-conversation screen.
pub fn draw_picker(cx: &mut Cx2d, widget: &WidgetRef, state: &AppState) {
    let Some(picker) = state.picker.as_ref() else {
        return;
    };
    let Some(option) = state
        .options(picker.new_thread)
        .iter()
        .find(|option| option.id == picker.option_id)
    else {
        return;
    };
    let list = widget.as_portal_list();
    let Some(mut list) = list.borrow_mut() else {
        return;
    };
    list.set_item_range(cx, 0, option.choices.len());
    while let Some(index) = list.next_visible_item(cx) {
        let Some(choice) = option.choices.get(index) else {
            continue;
        };
        let row = list.item(cx, index, live_id!(Choice));
        let current = if choice.value == option.current_value {
            "✓ "
        } else {
            ""
        };
        let danger = if choice.danger {
            " (relaxes safeguards)"
        } else {
            ""
        };
        row.label(ids!(name))
            .set_text(cx, &format!("{current}{}{danger}", choice.name));
        row.label(ids!(description))
            .set_text(cx, choice.description.as_deref().unwrap_or_default());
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
                let mark = if *chosen { "☑ " } else { "☐ " };
                item.label(ids!(name))
                    .set_text(cx, &format!("{mark}{label}"));
                item.label(ids!(description))
                    .set_text(cx, description.unwrap_or_default());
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
                if input.text() != text {
                    input.set_text(cx, text);
                }
                item
            }
        };
        item.draw_all(cx, &mut Scope::empty());
    }
}
