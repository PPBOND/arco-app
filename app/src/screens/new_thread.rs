//! Starting a conversation: project, agent, options the agent reports, and the first message.

use arco_mobile_core::{
    proto::AuthState,
    session::{Delivery, Draft, NEW_THREAD},
};
use makepad_widgets::*;

use crate::{
    kit::prompt_input::{PromptInputWidgetExt, Task},
    screens::chat::draw_picker,
    state::{AppAction, AppState},
    style,
};

live_design! {
    use link::theme::*;
    use link::shaders::*;
    use link::widgets::*;
    use crate::style::*;
    use crate::kit::prompt_input::*;
    use crate::screens::chat::Sheet;

    pub NewThreadScreen = {{NewThreadScreen}} {
        width: Fill, height: Fill
        flow: Overlay
        main = <View> {
            width: Fill, height: Fill
            flow: Down
            <ScrollYView> {
                width: Fill, height: Fill
                flow: Down, spacing: 12
                padding: 16
                <Card> {
                    <StrongText> { text: "Project" }
                    project = <MutedText> { width: Fill }
                }
                <Card> {
                    <StrongText> { text: "Agent" }
                    agents = <View> {
                        width: Fill, height: Fit
                        flow: RightWrap, spacing: 6
                        a0 = <ChipButton> {}
                        a1 = <ChipButton> {}
                        a2 = <ChipButton> {}
                        a3 = <ChipButton> {}
                        a4 = <ChipButton> {}
                        a5 = <ChipButton> {}
                    }
                    agent_note = <MutedText> { width: Fill }
                }
                <Card> {
                    <StrongText> { text: "Options" }
                    options = <View> {
                        width: Fill, height: Fit
                        flow: RightWrap, spacing: 6
                        o0 = <ChipButton> {}
                        o1 = <ChipButton> {}
                        o2 = <ChipButton> {}
                        o3 = <ChipButton> {}
                    }
                    options_note = <MutedText> { width: Fill }
                    prepare = <QuietButton> { text: "Load options from the agent" }
                }
                delivery = <MutedText> { width: Fill }
                send_new = <QuietButton> { visible: false, text: "Start as a new conversation" }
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
    }
}

const AGENT_SLOTS: usize = 6;
const OPTION_SLOTS: usize = 4;

#[derive(Live, LiveHook, Widget)]
pub struct NewThreadScreen {
    #[deref]
    view: View,
}

fn agent_ids(state: &AppState) -> Vec<String> {
    state.session().map_or_else(Vec::new, |session| {
        session
            .agents
            .iter()
            .filter(|agent| agent.installed)
            .take(AGENT_SLOTS)
            .map(|agent| agent.id.clone())
            .collect()
    })
}

impl Widget for NewThreadScreen {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        self.view.handle_event(cx, event, scope);
        let Event::Actions(actions) = event else {
            return;
        };
        let uid = self.widget_uid();
        let prompt = self.prompt_input(ids!(prompt));
        if let Some(text) = prompt.changed(actions)
            && let Some(session) = scope
                .data
                .get_mut::<AppState>()
                .and_then(AppState::session_mut)
        {
            session.set_draft_text(NEW_THREAD, &text);
            self.redraw(cx);
        }
        let Some(state) = scope.data.get::<AppState>() else {
            return;
        };
        let mut intents = Vec::new();
        if prompt.submitted(actions) {
            intents.push(AppAction::StartThread);
        }
        if prompt.attach_pressed(actions) {
            intents.push(AppAction::AttachFile);
        }
        if prompt.clear_files_pressed(actions) {
            intents.push(AppAction::DetachFile(String::new()));
        }
        let agents = agent_ids(state);
        let slots = [ids!(a0), ids!(a1), ids!(a2), ids!(a3), ids!(a4), ids!(a5)];
        for (index, id) in slots.iter().enumerate() {
            if self.button(*id).clicked(actions)
                && let Some(agent) = agents.get(index)
            {
                intents.push(AppAction::ChooseAgent(agent.clone()));
            }
        }
        let options = state.options(true);
        for (index, id) in [ids!(o0), ids!(o1), ids!(o2), ids!(o3)].iter().enumerate() {
            if self.button(*id).clicked(actions)
                && let Some(option) = options.get(index)
            {
                intents.push(AppAction::OpenPicker {
                    new_thread: true,
                    option_id: option.id.clone(),
                });
            }
        }
        if self.button(ids!(prepare)).clicked(actions) {
            intents.push(AppAction::PrepareOptions);
        }
        if self.button(ids!(send_new)).clicked(actions) {
            intents.push(AppAction::CheckDelivery);
        }
        if self.button(ids!(picker.secondary)).clicked(actions)
            || self.view(ids!(picker.scrim)).finger_up(actions).is_some()
        {
            intents.push(AppAction::ClosePicker);
        }
        if let Some(picker) = state.picker.as_ref().filter(|picker| picker.new_thread) {
            let choices = options
                .iter()
                .find(|option| option.id == picker.option_id)
                .map(|option| option.choices.as_slice())
                .unwrap_or_default();
            let list = self.portal_list(ids!(picker.list));
            for (row, _) in super::tapped_rows(&list, actions) {
                if let Some(choice) = choices.get(row) {
                    intents.push(AppAction::PickOption(choice.value.clone()));
                }
            }
        }
        for intent in intents {
            cx.widget_action(uid, &scope.path, intent);
        }
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        if let Some(state) = scope.data.get::<AppState>() {
            self.fill(cx, state);
        }
        let picker_uid = self.portal_list(ids!(picker.list)).widget_uid();
        while let Some(widget) = self.view.draw_walk(cx, scope, walk).step() {
            if widget.widget_uid() == picker_uid
                && let Some(state) = scope.data.get::<AppState>()
            {
                draw_picker(cx, &widget, state);
            }
        }
        DrawStep::done()
    }
}

impl NewThreadScreen {
    fn fill(&mut self, cx: &mut Cx2d, state: &AppState) {
        let Some(session) = state.session() else {
            return;
        };
        let form = &session.new_thread;
        self.label(ids!(project))
            .set_text(cx, form.cwd.as_deref().unwrap_or("Choose a project first"));

        let agents = agent_ids(state);
        let slots = [ids!(a0), ids!(a1), ids!(a2), ids!(a3), ids!(a4), ids!(a5)];
        for (index, id) in slots.iter().enumerate() {
            let button = self.button(*id);
            match agents
                .get(index)
                .and_then(|id| session.agents.iter().find(|agent| &agent.id == id))
            {
                Some(agent) => {
                    button.set_visible(cx, true);
                    let chosen = form.agent_id.as_deref() == Some(agent.id.as_str());
                    let mark = if chosen { "✓ " } else { "" };
                    button.set_text(cx, &format!("{mark}{}", agent.name));
                }
                None => button.set_visible(cx, false),
            }
        }
        let chosen = form
            .agent_id
            .as_ref()
            .and_then(|id| session.agents.iter().find(|agent| &agent.id == id));
        let note = match chosen {
            None if session.agents.is_empty() => "Loading agents…".to_owned(),
            None => "Choose an agent.".to_owned(),
            Some(agent) if agent.auth.state == AuthState::Required => {
                format!(
                    "{} needs a sign-in on the host before it can start.",
                    agent.name
                )
            }
            Some(agent) => agent
                .error
                .clone()
                .unwrap_or_else(|| agent.auth.account.clone().unwrap_or_default()),
        };
        self.label(ids!(agent_note)).set_text(cx, &note);

        let options = state.options(true);
        for (index, id) in [ids!(o0), ids!(o1), ids!(o2), ids!(o3)]
            .iter()
            .enumerate()
            .take(OPTION_SLOTS)
        {
            let button = self.button(*id);
            match options.get(index) {
                Some(option) => {
                    button.set_visible(cx, true);
                    let value = option
                        .choices
                        .iter()
                        .find(|choice| choice.value == option.current_value)
                        .map_or(option.current_value.as_str(), |choice| choice.name.as_str());
                    button.set_text(cx, &format!("{}: {value}", option.name));
                }
                None => button.set_visible(cx, false),
            }
        }
        let needs_session = form
            .options
            .as_ref()
            .is_some_and(|options| options.needs_session);
        let options_note = if form.loading {
            "Loading options…"
        } else if needs_session {
            "The agent reports its options from a session. Start with its defaults or load them."
        } else if options.is_empty() && form.agent_id.is_some() {
            "The agent's defaults apply."
        } else {
            ""
        };
        self.label(ids!(options_note)).set_text(cx, options_note);
        self.button(ids!(prepare))
            .set_visible(cx, needs_session && !form.loading);

        let empty = Draft::default();
        let draft = session.draft(NEW_THREAD).unwrap_or(&empty);
        let delivery = draft.attempt.as_ref().map(|attempt| attempt.delivery);
        let text = match delivery {
            Some(Delivery::Sending) => "Starting…",
            Some(Delivery::Unconfirmed | Delivery::Checking) => {
                "Checking whether the host started this conversation. It will not be started again."
            }
            Some(Delivery::Unknown) => {
                "The host cannot confirm whether this conversation started. Check the project's list first."
            }
            None => "",
        };
        self.label(ids!(delivery)).set_text(cx, text);
        self.button(ids!(send_new))
            .set_visible(cx, delivery == Some(Delivery::Unknown));

        let prompt = self.prompt_input(ids!(prompt));
        let typed = !draft.text.trim().is_empty();
        let usable = chosen.is_some_and(|agent| agent.auth.state != AuthState::Required);
        let enabled = state.is_ready() && typed && usable && !draft.is_locked();
        prompt.configure(cx, Task::Send, enabled, draft.is_locked());
        if prompt.text() != draft.text {
            prompt.set_text(cx, &draft.text);
        }
        prompt.set_files(cx, &draft.files);
        prompt.set_attach_visible(cx, form.cwd.is_some());
        style::set_enabled(cx, &self.button(ids!(prepare)), state.is_ready());

        let picker = state.picker.as_ref().filter(|picker| picker.new_thread);
        self.view(ids!(picker)).set_visible(cx, picker.is_some());
        if let Some(picker) = picker
            && let Some(option) = options.iter().find(|option| option.id == picker.option_id)
        {
            self.label(ids!(picker.title)).set_text(cx, &option.name);
        }
    }
}
