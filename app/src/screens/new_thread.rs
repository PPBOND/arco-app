//! Starting a conversation: project, agent, options the agent reports, and the first message.

use arco_mobile_core::{
    proto::AuthState,
    session::{Delivery, Draft},
};
use makepad_widgets::*;

use crate::{
    kit::prompt_input::{PromptInputWidgetExt, Task},
    screens::{chat::option_chips, sheet},
    state::{AppAction, AppState, Picker},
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

#[derive(Live, LiveHook, Widget)]
pub struct NewThreadScreen {
    #[deref]
    view: View,
    /// What each sheet row did when it was last drawn.
    #[rust]
    sheet_actions: Vec<AppAction>,
}

/// One agent chip: the agent it chooses, or the sheet with every agent.
#[derive(Debug, Clone, PartialEq)]
enum AgentChip {
    Agent(String),
    All(usize),
}

/// Installed agents as chips. Past the chips' room the last one opens the full list.
fn agent_chips(state: &AppState) -> Vec<AgentChip> {
    let installed: Vec<String> = state.session().map_or_else(Vec::new, |session| {
        session
            .agents
            .iter()
            .filter(|agent| agent.installed)
            .map(|agent| agent.id.clone())
            .collect()
    });
    let direct = if installed.len() > AGENT_SLOTS {
        AGENT_SLOTS - 1
    } else {
        installed.len()
    };
    let mut chips: Vec<AgentChip> = installed[..direct]
        .iter()
        .cloned()
        .map(AgentChip::Agent)
        .collect();
    if direct < installed.len() {
        chips.push(AgentChip::All(installed.len()));
    }
    chips
}

/// The draft of the form on screen: the one of its project.
fn form_draft(state: &AppState) -> Option<&Draft> {
    let session = state.session()?;
    session.draft(&session.new_thread_draft_key()?)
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
            && let Some(key) = session.new_thread_draft_key()
        {
            session.set_draft_text(&key, &text);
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
        if prompt.image_pressed(actions) {
            intents.push(AppAction::AttachImage);
        }
        if prompt.clear_files_pressed(actions) {
            intents.push(AppAction::DetachFile(String::new()));
        }
        let agents = agent_chips(state);
        let slots = [ids!(a0), ids!(a1), ids!(a2), ids!(a3), ids!(a4), ids!(a5)];
        for (index, id) in slots.iter().enumerate() {
            if self.button(*id).clicked(actions) {
                match agents.get(index) {
                    Some(AgentChip::Agent(agent)) => {
                        intents.push(AppAction::ChooseAgent(agent.clone()));
                    }
                    Some(AgentChip::All(_)) => intents.push(AppAction::OpenPicker(Picker::Agents)),
                    None => {}
                }
            }
        }
        let chips = option_chips(state.options(true), true);
        for (index, id) in [ids!(o0), ids!(o1), ids!(o2), ids!(o3)].iter().enumerate() {
            if self.button(*id).clicked(actions)
                && let Some((_, picker)) = chips.get(index)
            {
                intents.push(AppAction::OpenPicker(picker.clone()));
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
        if state.picker.as_ref().is_some_and(Picker::on_new_thread) {
            let list = self.portal_list(ids!(picker.list));
            for (row, _) in super::tapped_rows(&list, actions) {
                if let Some(action) = self.sheet_actions.get(row) {
                    intents.push(action.clone());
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
                let (_, rows) = sheet::picker_rows(state);
                self.sheet_actions = sheet::draw_rows(cx, &widget, &rows);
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

        let agents = agent_chips(state);
        let slots = [ids!(a0), ids!(a1), ids!(a2), ids!(a3), ids!(a4), ids!(a5)];
        for (index, id) in slots.iter().enumerate() {
            let button = self.button(*id);
            let label = match agents.get(index) {
                Some(AgentChip::Agent(id)) => session
                    .agents
                    .iter()
                    .find(|agent| &agent.id == id)
                    .map(|agent| {
                        let chosen = form.agent_id.as_deref() == Some(agent.id.as_str());
                        let mark = if chosen { "✓ " } else { "" };
                        format!("{mark}{}", agent.name)
                    }),
                Some(AgentChip::All(count)) => Some(format!("All agents ({count})")),
                None => None,
            };
            button.set_visible(cx, label.is_some());
            if let Some(label) = label {
                button.set_text(cx, &label);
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
        let chips = option_chips(options, true);
        for (index, id) in [ids!(o0), ids!(o1), ids!(o2), ids!(o3)].iter().enumerate() {
            let button = self.button(*id);
            match chips.get(index) {
                Some((label, _)) => {
                    button.set_visible(cx, true);
                    button.set_text(cx, label);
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
        let draft = form_draft(state).unwrap_or(&empty);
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
        let typed = !draft.text.trim().is_empty()
            || !draft.files.is_empty()
            || !draft.images.is_empty();
        let usable = chosen.is_some_and(|agent| agent.auth.state != AuthState::Required);
        let enabled = state.is_ready() && typed && usable && !draft.is_locked();
        prompt.configure(cx, Task::Send, enabled, draft.is_locked());
        if prompt.text() != draft.text {
            prompt.set_text(cx, &draft.text);
        }
        prompt.set_files(cx, &draft.files, draft.images.len());
        prompt.set_attach_visible(cx, form.cwd.is_some());
        let images = form
            .agent_id
            .as_deref()
            .is_some_and(|agent| session.accepts_images(agent));
        prompt.set_image_visible(cx, state.phone && images && form.cwd.is_some());
        style::set_enabled(cx, &self.button(ids!(prepare)), state.is_ready());

        let picker = state.picker.as_ref().filter(|picker| picker.on_new_thread());
        self.view(ids!(picker)).set_visible(cx, picker.is_some());
        if picker.is_some() {
            let (title, _) = sheet::picker_rows(state);
            self.label(ids!(picker.title)).set_text(cx, &title);
        }
    }
}
