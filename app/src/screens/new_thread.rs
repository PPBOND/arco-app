//! Starting a conversation: the project, the agent, and the first message in a composer that
//! carries the agent's model, reasoning effort and access mode, as in a running conversation.

use arco_mobile_core::{
    options,
    proto::AuthState,
    session::{Delivery, Draft, Refusal},
    tr, trf,
};
use makepad_widgets::*;

use crate::{
    kit::{
        agent_mark::AgentMarkWidgetRefExt,
        composer_tray::ComposerTrayWidgetExt,
        prompt_input::{PromptInputWidgetExt, Task},
    },
    screens::{
        chat::{fill_capsules, tray_footer},
        sheet::{self, SheetHit, SheetRow},
    },
    state::{AppAction, AppState, ImageKey, Picker},
    style::{self, set_label},
    workbench::WorkAction,
};

live_design! {
    use link::theme::*;
    use link::arco_palette::*;
    use link::shaders::*;
    use link::widgets::*;
    use crate::style::*;
    use crate::kit::agent_mark::*;
    use crate::kit::touch_scroll::*;
    use crate::kit::composer_tray::*;
    use crate::screens::sheet::Sheet;
    use crate::screens::threads::*;

    // A conversation to pick up again, in the row of the newest ones.
    RecentCard = <SmoothView> {
        width: 226, height: Fit
        flow: Down, spacing: 9
        padding: {left: 14, right: 14, top: 13, bottom: 13}
        cursor: Hand
        draw_bg: { corner: 18.0 }
        title = <LineText> { draw_text: { text_style: <ArcoStrong> { font_size: (ARCO_SIZE_PILL) } } }
        <View> {
            width: Fill, height: Fit
            spacing: 7
            align: {y: 0.5}
            mark = <AgentLogo> { width: 18, height: 18 }
            project = <LineText> { draw_text: { color: (ARCO_MUTED), text_style: { font_size: (ARCO_SIZE_FACTS) } } }
            state = <Label> {
                padding: 0
                draw_text: { color: (ARCO_MUTED), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_FACTS) } }
            }
        }
    }

    // An agent to start with, checked once chosen.
    AgentRow = <TapGroupRow> {
        padding: {left: 14, right: 14, top: 9, bottom: 9}
        draw_bg: { inset: 56.0 }
        mark = <AgentLogo> { width: 30, height: 30, share: 0.87 }
        name = <LineText> {}
        plan = <Label> {
            padding: 0
            draw_text: { color: (ARCO_MUTED), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_PILL) } }
        }
        check_box = <View> {
            width: 24, height: 24
            check = <View> {
                width: Fit, height: Fit
                <CheckMark> {}
            }
        }
    }

    // Where the conversation works: a tile, what it is, a line about it, and a chevron.
    PlaceRow = <TapGroupRow> {
        padding: {left: 14, right: 12, top: 9, bottom: 9}
        draw_bg: { inset: 56.0 }
        tile = <SymbolTile> {}
        <View> {
            width: Fill, height: Fit
            flow: Down, spacing: 1
            title = <LineText> {}
            facts = <LineText> { draw_text: { color: (ARCO_MUTED), text_style: { font_size: (ARCO_SIZE_FACTS) } } }
        }
        <ChevronMark> {}
    }

    pub NewThreadScreen = {{NewThreadScreen}} {
        width: Fill, height: Fill
        flow: Overlay
        show_bg: true
        draw_bg: { color: (ARCO_DESK) }
        main = <View> {
            width: Fill, height: Fill
            flow: Down
            <TouchPage> {
                width: Fill, height: Fill
                content = {
                    padding: {top: 6, bottom: 16}
                    // A line of the day. A longer one takes two rows on a narrow phone.
                    <View> {
                        width: Fill, height: Fit
                        padding: {left: 20, right: 20, top: 4, bottom: 2}
                        tagline = <Label> {
                            width: Fill
                            padding: 0
                            draw_text: { color: (ARCO_TEXT), text_style: <ConversationStrong> { font_size: 18.0, line_spacing: 1.24 } }
                        }
                    }
                    // The folder the conversation starts in, and its checkout. A tap opens the folder
                    // picker, which also lists the repository's worktrees.
                    project_title = <GroupHeading> {}
                    folder = <PlaceRow> {
                        tile = { draw_bg: { color: (ARCO_FOLDER) }, icon = { draw_icon: { svg_file: dep("crate://self/resources/icons/folder_fill.svg") } } }
                    }
                    branch = <PlaceRow> {
                        visible: false
                        draw_bg: { first: 0.0 }
                        tile = { draw_bg: { color: (ARCO_ORANGE) }, icon = { draw_icon: { svg_file: dep("crate://self/resources/icons/branch.svg") } } }
                    }
                    agents_title = <GroupHeading> {
                        text = { width: Fill }
                        all_agents = <View> {
                            width: Fit, height: Fit
                            cursor: Hand
                            all_label = <Label> {
                                padding: 0
                                draw_text: { color: (ARCO_PRIMARY), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_SECTION) } }
                            }
                        }
                    }
                    g0 = <AgentRow> {}
                    g1 = <AgentRow> {}
                    g2 = <AgentRow> {}
                    g3 = <AgentRow> {}
                    notes = <View> {
                        width: Fill, height: Fit
                        flow: Down, spacing: 8
                        padding: {left: 32, right: 32, top: 8}
                        agent_note_box = <View> {
                            width: Fill, height: Fit
                            agent_note = <MutedText> { width: Fill }
                        }
                        options_note_box = <View> {
                            width: Fill, height: Fit
                            options_note = <MutedText> { width: Fill }
                        }
                        prepare = <MiniButton> { visible: false }
                        delivery_box = <View> {
                            width: Fill, height: Fit
                            delivery = <MutedText> { width: Fill }
                        }
                        send_new = <MiniButton> { visible: false }
                    }
                    // The newest conversations, to go on with instead of starting anew.
                    recent_box = <View> {
                        width: Fill, height: Fit
                        flow: Down
                        recent_title = <GroupHeading> {}
                        <TouchStrip> {
                            width: Fill, height: Fit
                            content = {
                                spacing: 10
                                padding: {left: 16, right: 16}
                                r0 = <RecentCard> {}
                                r1 = <RecentCard> {}
                                r2 = <RecentCard> {}
                                r3 = <RecentCard> {}
                                r4 = <RecentCard> {}
                                r5 = <RecentCard> {}
                            }
                        }
                    }
                }
            }
            composer = <ComposerTray> {}
        }
        picker = <Sheet> {
            holder = { panel = { buttons = { visible: false } } }
        }
    }
}

/// Agents with a row on the page; past them "All" opens the full list.
const TILE_SLOTS: usize = 4;
const TILE_IDS: [&[LiveId]; TILE_SLOTS] = [ids!(g0), ids!(g1), ids!(g2), ids!(g3)];
/// Conversations in the row to go on with.
const RECENT_SLOTS: usize = 6;
const RECENT_IDS: [&[LiveId]; RECENT_SLOTS] =
    [ids!(r0), ids!(r1), ids!(r2), ids!(r3), ids!(r4), ids!(r5)];

#[derive(Live, LiveHook, Widget)]
pub struct NewThreadScreen {
    #[deref]
    view: View,
    /// The app and session revisions the form was last filled at: nothing is set again while
    /// neither changed.
    #[rust]
    filled: Option<(u64, u64)>,
    /// The agents of the rows, in order, as last filled.
    #[rust]
    tiles: Vec<String>,
    /// The conversations of the cards, in order, as last filled.
    #[rust]
    recent: Vec<String>,
    /// What the composer last showed of the form's draft; `None` until it shows the draft
    /// again after an edit it reported could not be made.
    #[rust]
    composer: Option<super::Shown>,
    /// The sheet's rows and what each does, built with the form.
    #[rust]
    sheet_rows: Vec<SheetRow>,
    #[rust]
    sheet_hits: Vec<SheetHit>,
    /// The rows were built again since the list last drew them.
    #[rust]
    sheet_dirty: bool,
    /// The screen height the sheet's list was last fitted to; negative after new rows.
    #[rust]
    sheet_height: f64,
}

/// The agents of the rows and how many agents are installed.
fn agent_tiles(state: &AppState) -> (Vec<String>, usize) {
    let Some(session) = state.session() else {
        return (Vec::new(), 0);
    };
    let installed: Vec<&str> = session
        .agents
        .iter()
        .filter(|agent| agent.installed)
        .map(|agent| agent.id.as_str())
        .collect();
    let tiles = tile_order(&installed, session.new_thread.agent_id.as_deref());
    (tiles, installed.len())
}

/// The agents of the rows out of the `installed` ones. They keep the list's order, so a tap
/// never moves a row: the first installed agents, and the last row shows the `chosen` agent
/// when it comes further down the list.
fn tile_order(installed: &[&str], chosen: Option<&str>) -> Vec<String> {
    let mut tiles: Vec<String> = installed
        .iter()
        .take(TILE_SLOTS)
        .map(|id| (*id).to_owned())
        .collect();
    if let Some(chosen) = chosen
        && installed.contains(&chosen)
        && !tiles.iter().any(|id| id == chosen)
        && let Some(last) = tiles.last_mut()
    {
        *last = chosen.to_owned();
    }
    tiles
}

/// The line of the day over the start page.
fn tagline() -> &'static str {
    let lines = [
        tr!("今天想让智能体做点什么？", "What should the agent take on today?"),
        tr!("从一句话开始", "Start with one sentence"),
        tr!("把难啃的部分交给它", "Hand it the hard part"),
        tr!("说清要什么，剩下的交给它", "Say what you want; it does the rest"),
        tr!("一个想法，一次会话", "One idea, one conversation"),
    ];
    let day = arco_mobile_core::now_ms().max(0) as u64 / 86_400_000;
    lines[(day % lines.len() as u64) as usize]
}

/// The draft of the form on screen: the one of its project.
fn form_draft(state: &AppState) -> Option<&Draft> {
    let session = state.session()?;
    session.draft(&session.new_thread_draft_key()?)
}

impl Widget for NewThreadScreen {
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
        let prompt = self.prompt_input(ids!(prompt));
        if let Some(text) = prompt.changed(actions)
            && let Some(session) = scope
                .data
                .get_mut::<AppState>()
                .and_then(AppState::session_mut)
            && let Some(key) = session.new_thread_draft_key()
        {
            // As in a conversation: an edit is made on what the composer showed, or dropped
            // until the composer shows the draft again.
            self.composer =
                super::composer_edit(self.composer.take(), &key, text, |shown, text| {
                    session.edit_draft_text(&key, shown, text)
                });
            if self.composer.is_none() {
                self.filled = None;
            }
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
        let tapped = |view: ViewRef| view.finger_up(actions).is_some_and(|up| up.was_tap());
        for (index, id) in TILE_IDS.iter().enumerate() {
            if tapped(self.view(id))
                && let Some(agent) = self.tiles.get(index)
            {
                intents.push(AppAction::ChooseAgent(agent.clone()));
            }
        }
        if tapped(self.view(ids!(all_agents))) {
            intents.push(AppAction::OpenPicker(Picker::Agents));
        }
        for (index, id) in RECENT_IDS.iter().enumerate() {
            if tapped(self.view(id))
                && let Some(thread) = self.recent.get(index)
            {
                intents.push(AppAction::OpenThread(thread.clone()));
            }
        }
        if self.button(ids!(prepare)).clicked(actions) {
            intents.push(AppAction::PrepareOptions);
        }
        // Another folder only while nothing is being started from this one.
        if (tapped(self.view(ids!(folder))) || tapped(self.view(ids!(branch))))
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
        // A start takes the draft as the composer showed it, as a send does.
        if intents
            .iter()
            .any(|intent| matches!(intent, AppAction::StartThread))
        {
            let session = state.session();
            let key = session.and_then(|session| session.new_thread_draft_key());
            let as_shown = key.is_some_and(|key| {
                self.composer.as_ref().is_some_and(|shown| {
                    shown.shows(&key, session.and_then(|session| session.draft(&key)))
                })
            });
            if !as_shown {
                intents.retain(|intent| !matches!(intent, AppAction::StartThread));
                self.filled = None;
                self.redraw(cx);
            }
        }
        for intent in intents {
            cx.widget_action(uid, &scope.path, intent);
        }
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        if let Some(state) = scope.data.get::<AppState>()
            && let Some(session) = state.session()
        {
            let revisions = (state.revision, session.controls_revision());
            if self.filled != Some(revisions) {
                self.filled = Some(revisions);
                self.fill(cx, state);
            }
        }
        // The card fits the screen, measured from the parent's layout: the screen's own area is
        // only valid once it is drawn again. New rows or a new height refit it.
        let height = cx.peek_walk_turtle(walk).size.y;
        if !self.sheet_rows.is_empty() && (height - self.sheet_height).abs() > 0.5 {
            self.sheet_height = height;
            sheet::fit_list(cx, &self.view(ids!(picker)), &self.sheet_rows, height);
        }
        let picker_uid = self.portal_list(ids!(picker.list)).widget_uid();
        while let Some(widget) = self.view.draw_walk(cx, scope, walk).step() {
            if widget.widget_uid() == picker_uid {
                let changed = std::mem::take(&mut self.sheet_dirty);
                sheet::draw_rows(cx, &widget, &self.sheet_rows, changed);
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
        set_label(cx, &self.label(ids!(tagline)), tagline());

        // The newest conversations, to go on with.
        set_label(
            cx,
            &self.view(ids!(recent_title)).label(ids!(text)),
            tr!("接着上次继续", "Continue where you left off"),
        );
        let recent: Vec<&arco_mobile_core::proto::ThreadSummary> =
            session.recent.iter().take(RECENT_SLOTS).collect();
        self.view(ids!(recent_box)).set_visible(cx, !recent.is_empty());
        self.recent = recent.iter().map(|thread| thread.id.clone()).collect();
        for (index, id) in RECENT_IDS.iter().enumerate() {
            let card = self.view(id);
            card.set_visible(cx, index < recent.len());
            let Some(thread) = recent.get(index) else {
                continue;
            };
            card.agent_mark(ids!(mark)).set(cx, &thread.agent_id);
            set_label(
                cx,
                &card.label(ids!(title)),
                &crate::text::flat(&thread.title),
            );
            let project = thread
                .cwd
                .as_deref()
                .map(crate::app::project_name)
                .unwrap_or_default();
            let state_text = match thread.status {
                arco_mobile_core::proto::ThreadStatus::Running => {
                    tr!("工作中", "Working").to_owned()
                }
                arco_mobile_core::proto::ThreadStatus::AwaitingInput => {
                    tr!("等你处理", "Needs you").to_owned()
                }
                _ => super::short_ago(thread.updated_at),
            };
            set_label(cx, &card.label(ids!(project)), project);
            set_label(cx, &card.label(ids!(state)), &state_text);
        }

        // The project and its checkout.
        set_label(
            cx,
            &self.view(ids!(project_title)).label(ids!(text)),
            tr!("项目", "Project"),
        );
        let cwd = form.cwd.as_deref().unwrap_or_default();
        let folder = self.view(ids!(folder));
        let name = if cwd.is_empty() {
            tr!("请先选择项目", "Choose a project first")
        } else {
            crate::app::project_name(cwd)
        };
        set_label(cx, &folder.label(ids!(title)), name);
        // The end of a deep path says more than its start.
        set_label(cx, &folder.label(ids!(facts)), &super::tail(cwd, 40));
        let git = form.git.as_ref().filter(|git| git.is_repo);
        style::place_in_group(cx, &self.widget(ids!(folder)), true, git.is_none());
        self.view(ids!(branch)).set_visible(cx, git.is_some());
        if let Some(git) = git {
            let branch = self.view(ids!(branch));
            let head = git
                .branch
                .clone()
                .unwrap_or_else(|| tr!("分离的 HEAD", "detached HEAD").to_owned());
            let changes = if git.files.is_empty() {
                tr!("没有未提交的改动", "nothing uncommitted").to_owned()
            } else if git.files.len() == 1 {
                tr!("1 处变更", "1 change").to_owned()
            } else {
                trf!("{} 处变更", "{} changes", git.files.len())
            };
            set_label(cx, &branch.label(ids!(title)), &head);
            set_label(cx, &branch.label(ids!(facts)), &changes);
        }

        // The agents.
        set_label(
            cx,
            &self.view(ids!(agents_title)).label(ids!(text)),
            tr!("智能体", "Agents"),
        );
        let (tiles, installed) = agent_tiles(state);
        self.view(ids!(all_agents))
            .set_visible(cx, installed > TILE_SLOTS);
        set_label(
            cx,
            &self.label(ids!(all_label)),
            &trf!("全部 {} ›", "All {} ›", installed),
        );
        for (index, id) in TILE_IDS.iter().enumerate() {
            let tile = self.view(id);
            let agent = tiles
                .get(index)
                .and_then(|id| session.agents.iter().find(|agent| &agent.id == id));
            tile.set_visible(cx, agent.is_some());
            let Some(agent) = agent else {
                continue;
            };
            let chosen = form.agent_id.as_deref() == Some(agent.id.as_str());
            tile.agent_mark(ids!(mark)).set(cx, &agent.id);
            set_label(cx, &tile.label(ids!(name)), &agent.name);
            let plan = if agent.auth.state == AuthState::Required {
                tr!("未登录", "Signed out").to_owned()
            } else {
                agent.auth.account.clone().unwrap_or_default()
            };
            set_label(
                cx,
                &tile.label(ids!(plan)),
                &crate::text::one_line(&plan, 24),
            );
            tile.view(ids!(check)).set_visible(cx, chosen);
            style::place_in_group(cx, &self.widget(id), index == 0, index + 1 == tiles.len());
        }
        self.tiles = tiles;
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
            Some(agent) => agent.error.clone().unwrap_or_default(),
        };
        self.view(ids!(agent_note_box))
            .set_visible(cx, !note.is_empty());
        set_label(cx, &self.label(ids!(agent_note)), &note);

        let options = state.options(true);
        let needs_session = form
            .options
            .as_ref()
            .is_some_and(|options| options.needs_session);
        let changing = state.option_change(true);
        let switching = changing.and_then(|(id, value)| {
            let model = options.iter().find(|option| option.id == id)?;
            Some(options::split_model_name(options::value_name(model, value)).0)
        });
        let options_note = if let Some(model) = switching {
            trf!("正在切换到 {model}…", "Switching to {model}…")
        } else if form.loading {
            tr!("正在加载模型和选项…", "Loading the model and options…").to_owned()
        } else if needs_session {
            tr!(
                "这个智能体要在会话中才报告模型和选项。可以直接用默认设置开始，或先加载。",
                "The agent reports its model and options from a session. Start with its defaults or load them."
            )
            .to_owned()
        } else if options.is_empty() && form.agent_id.is_some() {
            tr!("使用智能体的默认设置。", "The agent's defaults apply.").to_owned()
        } else {
            String::new()
        };
        self.view(ids!(options_note_box))
            .set_visible(cx, !options_note.is_empty());
        set_label(cx, &self.label(ids!(options_note)), &options_note);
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
        self.view(ids!(delivery_box))
            .set_visible(cx, !text.is_empty());
        set_label(cx, &self.label(ids!(delivery)), text);
        let unknown = delivery == Some(Delivery::Unknown);
        self.button(ids!(send_new)).set_visible(cx, unknown);
        let quiet = note.is_empty() && options_note.is_empty() && text.is_empty();
        self.view(ids!(notes)).set_visible(cx, !quiet);

        let prompt = self.prompt_input(ids!(prompt));
        let typed =
            !draft.text.trim().is_empty() || !draft.files.is_empty() || !draft.images.is_empty();
        let usable = chosen.is_some_and(|agent| agent.auth.state != AuthState::Required);
        let enabled =
            state.is_ready() && typed && usable && !draft.is_locked() && changing.is_none();
        let busy = matches!(delivery, Some(Delivery::Sending | Delivery::Checking));
        // Saved drafts that cannot be read yet take no input.
        let held = session.drafts_held();
        prompt.configure(
            cx,
            Task::Send,
            enabled && !held,
            draft.is_locked() || held,
            busy,
        );
        prompt.set_stop(cx, false, false);
        let hint = if held {
            Refusal::DraftsUnread.to_string()
        } else {
            tr!("描述你要智能体做的事", "Tell the agent what to do").to_owned()
        };
        prompt.set_placeholder(cx, &hint);
        if let Some(key) = session.new_thread_draft_key() {
            if self.composer.as_ref().is_some_and(|shown| shown.key != key) {
                prompt.release_editor_focus(cx);
            }
            if super::bind_composer(&mut self.composer, &key, form_draft(state)) {
                prompt.set_text(cx, &draft.text);
            }
        } else if self.composer.take().is_some() {
            prompt.release_editor_focus(cx);
            prompt.set_text(cx, "");
        }
        prompt.set_attachments(cx, &draft.files, &draft.images);
        prompt.set_plus_visible(cx, form.cwd.is_some() && !draft.is_locked());
        let fallback = chosen.map(|agent| agent.name.as_str());
        fill_capsules(
            cx,
            &prompt,
            options,
            fallback.filter(|_| !form.loading),
            changing,
        );
        let project = form.cwd.as_deref().map(crate::app::project_name);
        let footer = tray_footer(state, project, form.agent_id.as_deref(), None);
        self.composer_tray(ids!(composer)).set_footer(cx, footer);
        style::set_enabled(cx, &self.button(ids!(prepare)), state.is_ready());

        let picker = state
            .picker
            .as_ref()
            .filter(|picker| picker.on_new_thread());
        let sheet_view = self.view(ids!(picker));
        sheet_view.set_visible(cx, picker.is_some());
        let (title, rows) = if picker.is_some() {
            sheet::picker_rows(state)
        } else {
            (String::new(), Vec::new())
        };
        if picker.is_some() {
            sheet::fill_title(cx, &sheet_view, &title);
        }
        self.sheet_hits = sheet::hits(&rows);
        self.sheet_rows = rows;
        self.sheet_dirty = true;
        // `draw_walk` fits the list to these rows.
        self.sheet_height = -1.0;
    }
}

#[cfg(test)]
mod tests {
    use super::tile_order;

    #[test]
    fn the_rows_keep_the_list_order_and_make_room_for_a_chosen_agent_further_down() {
        let installed = ["a", "b", "c", "d", "e"];
        assert_eq!(tile_order(&installed, Some("c")), ["a", "b", "c", "d"]);
        assert_eq!(tile_order(&installed, Some("e")), ["a", "b", "c", "e"]);
        assert_eq!(tile_order(&installed, None), ["a", "b", "c", "d"]);
        assert_eq!(tile_order(&installed, Some("gone")), ["a", "b", "c", "d"]);
        assert_eq!(tile_order(&["a"], Some("a")), ["a"]);
    }
}
