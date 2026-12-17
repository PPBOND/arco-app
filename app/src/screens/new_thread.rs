//! Starting a conversation: the project, the agent, and the first message in a composer that
//! carries the agent's model, reasoning effort and access mode, as in a running conversation.

use arco_mobile_core::{
    options,
    proto::AuthState,
    session::{Delivery, Draft},
    tr, trf,
};
use makepad_widgets::*;

use crate::{
    kit::prompt_input::{PromptInputWidgetExt, Task},
    screens::{
        chat::{fill_capsules, fill_tray_footer},
        sheet::{self, SheetHit},
    },
    state::{AppAction, AppState, ImageKey, Picker},
    style::{self, set_label},
    workbench::WorkAction,
};

live_design! {
    use link::theme::*;
    use link::shaders::*;
    use link::widgets::*;
    use crate::style::*;
    use crate::kit::prompt_input::*;
    use crate::screens::sheet::Sheet;

    // An agent to choose: outlined, or tinted blue once chosen.
    AgentChip = <Button> {
        width: Fit, height: 36
        padding: {left: 14, right: 14, top: 0, bottom: 0}
        margin: 0
        align: {x: 0.5, y: 0.5}
        draw_text: {
            color: (ARCO_TEXT)
            color_hover: (ARCO_TEXT)
            color_down: (ARCO_TEXT)
            color_focus: (ARCO_TEXT)
            color_disabled: (ARCO_FAINT)
            text_style: <THEME_FONT_REGULAR> { font_size: 10.0 }
        }
        draw_bg: {
            instance chosen: 0.0
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.box(1.0, 1.0, self.rect_size.x - 2.0, self.rect_size.y - 2.0, (self.rect_size.y - 2.0) * 0.25);
                sdf.fill_keep(mix(mix(#FFFFFF, #F0F0F1, self.down), #E8F0FC, self.chosen));
                sdf.stroke(mix(#E2E2E4, #x0060E2, self.chosen), 1.0);
                return sdf.result;
            }
        }
    }

    pub NewThreadScreen = {{NewThreadScreen}} {
        width: Fill, height: Fill
        flow: Overlay
        main = <View> {
            width: Fill, height: Fill
            flow: Down
            <ScrollYView> {
                width: Fill, height: Fill
                flow: Down, spacing: 8
                padding: {left: 18, right: 18, top: 10, bottom: 16}
                // The folder the conversation starts in; a tap chooses another.
                folder = <View> {
                    width: Fill, height: Fit
                    flow: Right, spacing: 12
                    align: {y: 0.5}
                    cursor: Hand
                    <IconBadge> {
                        width: 44, height: 44
                        draw_bg: { color: (ARCO_ACCENT_SOFT) }
                        icon = {
                            icon_walk: { width: 20, height: 20 }
                            draw_icon: { svg_file: dep("crate://self/resources/icons/folder.svg"), color: (ARCO_ACCENT) }
                        }
                    }
                    <View> {
                        width: Fill, height: Fit
                        flow: Down, spacing: 3
                        project = <TitleText> { width: Fill, flow: Right }
                        path = <MutedText> { width: Fill, flow: Right, draw_text: { text_style: { font_size: 9.0 } } }
                    }
                    change = <Label> {
                        padding: 0
                        draw_text: { color: (ARCO_PRIMARY), text_style: <THEME_FONT_REGULAR> { font_size: 9.5 } }
                    }
                }
                agent_title = <ArcoText> {
                    margin: {top: 14}
                    draw_text: { color: (ARCO_MUTED), text_style: <THEME_FONT_REGULAR> { font_size: 9.5 } }
                }
                agents = <View> {
                    width: Fill, height: Fit
                    flow: RightWrap, spacing: 8
                    a0 = <AgentChip> {}
                    a1 = <AgentChip> {}
                    a2 = <AgentChip> {}
                    a3 = <AgentChip> {}
                    a4 = <AgentChip> {}
                    a5 = <AgentChip> {}
                }
                agent_note_box = <View> {
                    width: Fill, height: Fit
                    agent_note = <MutedText> { width: Fill }
                }
                options_note_box = <View> {
                    width: Fill, height: Fit
                    margin: {top: 6}
                    options_note = <MutedText> { width: Fill }
                }
                prepare = <QuietButton> {}
                delivery = <MutedText> { width: Fill, margin: {top: 6} }
                send_new = <QuietButton> { visible: false }
            }
            composer = <ComposerTray> {}
        }
        picker = <Sheet> {
            holder = { panel = { buttons = { visible: false } } }
        }
    }
}

const AGENT_SLOTS: usize = 6;
const AGENT_IDS: [&[LiveId]; AGENT_SLOTS] =
    [ids!(a0), ids!(a1), ids!(a2), ids!(a3), ids!(a4), ids!(a5)];

#[derive(Live, LiveHook, Widget)]
pub struct NewThreadScreen {
    #[deref]
    view: View,
    /// What each sheet row did when it was last drawn.
    #[rust]
    sheet_hits: Vec<SheetHit>,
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
        if prompt.plus_pressed(actions) {
            intents.push(AppAction::OpenPicker(Picker::Attach { new_thread: true }));
        }
        if prompt.model_pressed(actions) {
            intents.push(AppAction::OpenPicker(Picker::Model { new_thread: true }));
        }
        if prompt.mode_pressed(actions)
            && let Some(mode) = options::roles(state.options(true)).mode
        {
            intents.push(AppAction::OpenPicker(Picker::Values {
                new_thread: true,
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
            && let Some(key) = state
                .session()
                .and_then(|session| session.new_thread_draft_key())
        {
            intents.push(AppAction::ViewImage(ImageKey::Draft { key, image_id }));
        }
        let agents = agent_chips(state);
        for (index, id) in AGENT_IDS.iter().enumerate() {
            if self.button(id).clicked(actions) {
                match agents.get(index) {
                    Some(AgentChip::Agent(agent)) => {
                        intents.push(AppAction::ChooseAgent(agent.clone()));
                    }
                    Some(AgentChip::All(_)) => intents.push(AppAction::OpenPicker(Picker::Agents)),
                    None => {}
                }
            }
        }
        if self.button(ids!(prepare)).clicked(actions) {
            intents.push(AppAction::PrepareOptions);
        }
        // Another folder only while nothing is being started from this one.
        if self
            .view(ids!(folder))
            .finger_up(actions)
            .is_some_and(|up| up.was_tap())
            && !form_draft(state).is_some_and(Draft::is_locked)
            && let Some(cwd) = state.session().and_then(|s| s.new_thread.cwd.clone())
        {
            intents.push(AppAction::Work(WorkAction::OpenFolders(cwd)));
        }
        if self.button(ids!(send_new)).clicked(actions) {
            intents.push(AppAction::CheckDelivery);
        }
        if self.view(ids!(picker.scrim)).finger_up(actions).is_some() {
            intents.push(AppAction::ClosePicker);
        }
        if state.picker.as_ref().is_some_and(Picker::on_new_thread) {
            let list = self.portal_list(ids!(picker.list));
            intents.extend(sheet::tapped_hits(&list, actions, &self.sheet_hits));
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
                self.sheet_hits = sheet::draw_rows(cx, &widget, &rows);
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
        let cwd = form.cwd.as_deref().unwrap_or_default();
        set_label(
            cx,
            &self.label(ids!(project)),
            if cwd.is_empty() {
                tr!("请先选择项目", "Choose a project first")
            } else {
                crate::app::project_name(cwd)
            },
        );
        set_label(cx, &self.label(ids!(path)), &super::tail(cwd, 44));
        set_label(cx, &self.label(ids!(change)), tr!("更换", "Change"));
        set_label(
            cx,
            &self.label(ids!(agent_title)),
            tr!("由哪个智能体开始", "Start with"),
        );
        style::set_button(
            cx,
            &self.button(ids!(prepare)),
            tr!("从智能体加载选项", "Load options from the agent"),
        );
        style::set_button(
            cx,
            &self.button(ids!(send_new)),
            tr!("作为新会话开始", "Start as a new conversation"),
        );

        let agents = agent_chips(state);
        for (index, id) in AGENT_IDS.iter().enumerate() {
            let button = self.button(id);
            let (label, chosen) = match agents.get(index) {
                Some(AgentChip::Agent(id)) => session
                    .agents
                    .iter()
                    .find(|agent| &agent.id == id)
                    .map_or((None, false), |agent| {
                        let chosen = form.agent_id.as_deref() == Some(agent.id.as_str());
                        (Some(agent.name.clone()), chosen)
                    }),
                Some(AgentChip::All(count)) => (
                    Some(trf!("全部智能体（{count}）", "All agents ({count})")),
                    false,
                ),
                None => (None, false),
            };
            button.set_visible(cx, label.is_some());
            if let Some(label) = label {
                style::set_button(cx, &button, &label);
                let chosen = if chosen { 1.0 } else { 0.0 };
                button.apply_over(cx, live! { draw_bg: { chosen: (chosen) } });
            }
        }
        let chosen = form
            .agent_id
            .as_ref()
            .and_then(|id| session.agents.iter().find(|agent| &agent.id == id));
        let note = match chosen {
            None if session.agents.is_empty() => {
                tr!("正在加载智能体…", "Loading agents…").to_owned()
            }
            None => tr!("请选择一个智能体。", "Choose an agent.").to_owned(),
            Some(agent) if agent.auth.state == AuthState::Required => trf!(
                "{} 需要先在电脑上登录才能开始。",
                "{} needs a sign-in on the host before it can start.",
                agent.name
            ),
            Some(agent) => agent
                .error
                .clone()
                .unwrap_or_else(|| agent.auth.account.clone().unwrap_or_default()),
        };
        self.view(ids!(agent_note_box))
            .set_visible(cx, !note.is_empty());
        set_label(cx, &self.label(ids!(agent_note)), &note);

        let options = state.options(true);
        let needs_session = form
            .options
            .as_ref()
            .is_some_and(|options| options.needs_session);
        let options_note = if form.loading {
            tr!("正在加载模型和选项…", "Loading the model and options…")
        } else if needs_session {
            tr!(
                "这个智能体要在会话中才报告模型和选项。可以直接用默认设置开始，或先加载。",
                "The agent reports its model and options from a session. Start with its defaults or load them."
            )
        } else if options.is_empty() && form.agent_id.is_some() {
            tr!("使用智能体的默认设置。", "The agent's defaults apply.")
        } else {
            ""
        };
        self.view(ids!(options_note_box))
            .set_visible(cx, !options_note.is_empty());
        set_label(cx, &self.label(ids!(options_note)), options_note);
        self.button(ids!(prepare))
            .set_visible(cx, needs_session && !form.loading);

        let empty = Draft::default();
        let draft = form_draft(state).unwrap_or(&empty);
        let delivery = draft.attempt.as_ref().map(|attempt| attempt.delivery);
        let text = match delivery {
            Some(Delivery::Sending) => tr!("正在开始…", "Starting…"),
            Some(Delivery::Unconfirmed | Delivery::Checking) => tr!(
                "正在确认电脑是否已开始这个会话，不会重复开始。",
                "Checking whether the host started this conversation. It will not be started again."
            ),
            Some(Delivery::Unknown) => tr!(
                "电脑无法确认这个会话是否已开始。请先查看项目的会话列表。",
                "The host cannot confirm whether this conversation started. Check the project's list first."
            ),
            None => "",
        };
        self.label(ids!(delivery)).set_text(cx, text);
        self.button(ids!(send_new))
            .set_visible(cx, delivery == Some(Delivery::Unknown));

        let prompt = self.prompt_input(ids!(prompt));
        let typed =
            !draft.text.trim().is_empty() || !draft.files.is_empty() || !draft.images.is_empty();
        let usable = chosen.is_some_and(|agent| agent.auth.state != AuthState::Required);
        let enabled = state.is_ready()
            && typed
            && usable
            && !draft.is_locked()
            && (!form.loading || form.selected.is_empty());
        prompt.configure(cx, Task::Send, enabled, draft.is_locked());
        prompt.set_stop(cx, false, false);
        prompt.set_placeholder(cx, tr!("描述你要智能体做的事", "Tell the agent what to do"));
        if prompt.text() != draft.text {
            prompt.set_text(cx, &draft.text);
        }
        prompt.set_attachments(cx, &draft.files, &draft.images);
        prompt.set_plus_visible(cx, form.cwd.is_some() && !draft.is_locked());
        let fallback = chosen.map(|agent| agent.name.as_str());
        fill_capsules(
            cx,
            &prompt,
            options,
            fallback.filter(|_| !form.loading),
            None,
        );
        let host = state
            .active
            .as_ref()
            .map_or("", |active| active.record.label.as_str());
        let project = form.cwd.as_deref().map(crate::app::project_name);
        fill_tray_footer(cx, &self.view, host, project, None);
        style::set_enabled(cx, &self.button(ids!(prepare)), state.is_ready());

        let picker = state
            .picker
            .as_ref()
            .filter(|picker| picker.on_new_thread());
        let sheet_view = self.view(ids!(picker));
        sheet_view.set_visible(cx, picker.is_some());
        if picker.is_some() {
            let (title, rows) = sheet::picker_rows(state);
            set_label(cx, &self.label(ids!(picker.title)), &title);
            sheet::fit_list(cx, &sheet_view, &rows);
        }
    }
}
