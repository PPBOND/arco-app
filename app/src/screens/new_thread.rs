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
    kit::prompt_input::{ComposerTrayWidgetExt, PromptInputWidgetExt, Task},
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
    use crate::kit::prompt_input::*;
    use crate::screens::sheet::Sheet;
    use crate::screens::threads::AgentMark;

    // A conversation to pick up again, in the row of the newest ones.
    RecentCard = <RoundedView> {
        width: 236, height: Fit
        flow: Down, spacing: 7
        padding: {left: 14, right: 14, top: 12, bottom: 12}
        cursor: Hand
        draw_bg: {
            color: (ARCO_SURFACE)
            border_radius: 7.0
            border_size: 1.0
            border_color: (ARCO_BORDER)
        }
        <View> {
            width: Fill, height: Fit
            spacing: 8
            align: {y: 0.5}
            mark = <AgentMark> {}
            title = <Label> {
                width: Fill
                padding: 0
                flow: Right
                draw_text: { color: (ARCO_TEXT), text_style: <ConversationStrong> { font_size: 10.5 } }
            }
        }
        meta = <Label> {
            width: Fill
            padding: 0
            flow: Right
            draw_text: { color: (ARCO_MUTED), text_style: <ConversationBody> { font_size: 9.0 } }
        }
    }

    // An agent to start with: outlined, and outlined in blue with a check once chosen. As tall
    // as Kettu's cards with or without a plan under the name.
    AgentTile = <View> {
        width: 160, height: 56
        spacing: 10
        padding: {left: 12, right: 10, top: 10, bottom: 10}
        align: {y: 0.5}
        cursor: Hand
        show_bg: true
        draw_bg: {
            instance chosen: 0.0
            uniform theme_primary: (ARCO_PRIMARY)
            uniform theme_border: (ARCO_BORDER)
            uniform theme_primary_soft: (ARCO_PRIMARY_SOFT)
            uniform theme_surface: (ARCO_SURFACE)
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.box(1.0, 1.0, self.rect_size.x - 2.0, self.rect_size.y - 2.0, 7.0);
                sdf.fill_keep(mix(self.theme_surface, self.theme_primary_soft, self.chosen));
                sdf.stroke(mix(self.theme_border, self.theme_primary, self.chosen), mix(1.0, 1.6, self.chosen));
                return sdf.result;
            }
        }
        mark = <AgentMark> {
            width: 22, height: 22
            letter = { draw_text: { text_style: { font_size: 9.0 } } }
        }
        <View> {
            width: Fill, height: Fit
            flow: Down, spacing: 3
            name = <Label> {
                width: Fill
                padding: 0
                flow: Right
                draw_text: { color: (ARCO_TEXT), text_style: <ConversationStrong> { font_size: 10.5 } }
            }
            // A hidden label keeps its room: the name centers by the mark without a plan.
            plan_box = <View> {
                width: Fill, height: Fit
                plan = <Label> {
                    width: Fill
                    padding: 0
                    flow: Right
                    draw_text: { color: (ARCO_MUTED), text_style: <ConversationBody> { font_size: 9.0 } }
                }
            }
        }
        check_box = <View> {
            visible: false
            width: Fit, height: Fit
            <Icon> {
                icon_walk: { width: 14, height: 14 }
                draw_icon: { svg_file: dep("crate://self/resources/icons/check.svg"), color: (ARCO_PRIMARY) }
            }
        }
    }

    // One row of the project card: an icon, a title over a line of facts, and a chevron.
    ProjectRow = <View> {
        width: Fill, height: Fit
        spacing: 12
        padding: {left: 14, right: 12, top: 11, bottom: 11}
        align: {y: 0.5}
        cursor: Hand
        icon_box = <View> {
            width: 24, height: Fit
            align: {x: 0.5}
            icon = <Icon> {
                icon_walk: { width: 19, height: 19 }
                draw_icon: { color: (ARCO_ICON) }
            }
        }
        <View> {
            width: Fill, height: Fit
            flow: Down, spacing: 2
            title = <Label> {
                width: Fill
                padding: 0
                flow: Right
                draw_text: { color: (ARCO_TEXT), text_style: <ConversationBody> { font_size: 11.0 } }
            }
            facts = <Label> {
                width: Fill
                padding: 0
                flow: Right
                draw_text: { color: (ARCO_MUTED), text_style: <ConversationBody> { font_size: 9.0 } }
            }
        }
        <Icon> {
            icon_walk: { width: 9, height: 9 }
            draw_icon: { svg_file: dep("crate://self/resources/icons/next.svg"), color: (ARCO_FAINT) }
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
                flow: Down
                padding: {top: 4, bottom: 16}
                // Kettu's greeting: the app's mark and a line of the day.
                hero = <View> {
                    width: Fill, height: Fit
                    spacing: 12
                    padding: {left: 20, right: 20, top: 10, bottom: 6}
                    align: {y: 0.5}
                    <RoundImage> {
                        width: 40, height: 40
                        source: dep("crate://self/resources/arco.png")
                        draw_bg: { radius: 9.0 }
                    }
                    // Wraps: a longer line in English takes two lines on a narrow phone.
                    tagline = <Label> {
                        width: Fill
                        padding: 0
                        draw_text: { color: (ARCO_TEXT), text_style: <ConversationStrong> { font_size: 16.0, line_spacing: 1.25 } }
                    }
                }
                // The newest conversations, to go on with instead of starting anew.
                recent_box = <View> {
                    width: Fill, height: Fit
                    flow: Down
                    recent_title = <SectionTitle> {}
                    <ScrollXView> {
                        width: Fill, height: Fit
                        spacing: 10
                        padding: {left: 18, right: 18, bottom: 2}
                        r0 = <RecentCard> {}
                        r1 = <RecentCard> {}
                        r2 = <RecentCard> {}
                        r3 = <RecentCard> {}
                        r4 = <RecentCard> {}
                        r5 = <RecentCard> {}
                    }
                }
                project_title = <SectionTitle> {}
                <View> {
                    width: Fill, height: Fit
                    padding: {left: 18, right: 18}
                    <GroupCard> {
                        // The folder the conversation starts in; a tap chooses another.
                        folder = <ProjectRow> {
                            icon_box = { icon = { draw_icon: { svg_file: dep("crate://self/resources/icons/folder.svg") } } }
                        }
                        // Its checkout: the branch and how many files changed. A tap opens the
                        // folder picker, which also lists the repository's worktrees.
                        branch_box = <View> {
                            visible: false
                            width: Fill, height: Fit
                            flow: Down
                            <RowDivider> {}
                            branch = <ProjectRow> {
                                icon_box = { icon = { draw_icon: { svg_file: dep("crate://self/resources/icons/branch.svg") } } }
                            }
                        }
                    }
                }
                agents_head = <View> {
                    width: Fill, height: Fit
                    align: {y: 0.5}
                    agents_title = <SectionTitle> { width: Fill }
                    all_agents = <View> {
                        width: Fit, height: Fit
                        padding: {left: 10, right: 22, top: 14, bottom: 6}
                        cursor: Hand
                        all_label = <Label> {
                            padding: 0
                            draw_text: { color: (ARCO_PRIMARY), text_style: <ConversationBody> { font_size: 9.5 } }
                        }
                    }
                }
                agents = <View> {
                    width: Fill, height: Fit
                    flow: Down, spacing: 10
                    padding: {left: 18, right: 18}
                    row0 = <View> {
                        width: Fill, height: Fit
                        spacing: 10
                        g0 = <AgentTile> {}
                        g1 = <AgentTile> {}
                    }
                    row1 = <View> {
                        width: Fill, height: Fit
                        spacing: 10
                        g2 = <AgentTile> {}
                        g3 = <AgentTile> {}
                    }
                }
                notes = <View> {
                    width: Fill, height: Fit
                    flow: Down, spacing: 8
                    padding: {left: 20, right: 20, top: 8}
                    agent_note_box = <View> {
                        width: Fill, height: Fit
                        agent_note = <MutedText> { width: Fill }
                    }
                    options_note_box = <View> {
                        width: Fill, height: Fit
                        options_note = <MutedText> { width: Fill }
                    }
                    prepare = <QuietButton> {}
                    delivery = <MutedText> { width: Fill }
                    send_new = <QuietButton> { visible: false }
                }
            }
            composer = <ComposerTray> {}
        }
        picker = <Sheet> {
            holder = { panel = { buttons = { visible: false } } }
        }
    }
}

/// Agents shown as tiles; past them "All" opens the full list.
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
    /// The agents of the tiles, in order, as last filled.
    #[rust]
    tiles: Vec<String>,
    /// The conversations of the cards, in order, as last filled.
    #[rust]
    recent: Vec<String>,
    /// The widths the first agent tile and the others were last given.
    #[rust]
    tile_widths: (f64, f64),
    /// The screen's width the one-line texts were last shortened to.
    #[rust]
    width: f64,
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

/// Room for the texts of a recent card, 236 wide and padded 14 on each side: the meta line has
/// all of it, the title shares it with the agent's mark (18) and a gap (8).
const RECENT_META_WIDTH: f64 = 236.0 - 28.0;
const RECENT_TITLE_WIDTH: f64 = RECENT_META_WIDTH - 18.0 - 8.0;

/// The widths of the first agent tile and of the others on a screen `width` wide with `count`
/// tiles: two share a row, 18 from each side and 10 apart, and as in Kettu an agent alone
/// spans the row.
fn tile_widths(width: f64, count: usize) -> (f64, f64) {
    let half = ((width - 36.0 - 10.0) / 2.0).floor();
    let first = if count == 1 { width - 36.0 } else { half };
    (first, half)
}

/// Room for the title and the facts of a project row on a screen `width` wide: the card's
/// margins (36), the row's padding (26), the icon (24), two gaps (24) and the chevron (9).
fn project_text_width(width: f64) -> f64 {
    width - 119.0
}

/// Room for an agent tile's name and plan: its padding (22), the mark (22) and a gap (10), and
/// with the check of the chosen one another gap and the check (24).
fn tile_text_width(tile: f64, chosen: bool) -> f64 {
    tile - 54.0 - if chosen { 24.0 } else { 0.0 }
}

/// `head · tail` as one line of at most `columns` (counted as [`crate::text::one_line`] does),
/// shortening `head` so that `tail` stays whole.
fn with_tail(head: &str, tail: &str, columns: usize) -> String {
    if head.is_empty() {
        return crate::text::one_line(tail, columns);
    }
    if tail.is_empty() {
        return crate::text::one_line(head, columns);
    }
    let tail_columns: usize = tail
        .chars()
        .map(|ch| if ch.is_ascii() { 1 } else { 2 })
        .sum();
    // " · " takes four: the dot counts two, as any character past ASCII does.
    let room = columns.saturating_sub(tail_columns + 4).max(6);
    format!("{} · {tail}", crate::text::one_line(head, room))
}

/// The agents of the tiles and how many agents are installed.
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

/// The agents of the tiles out of the `installed` ones. As in Kettu they keep the list's order,
/// so a tap never moves a tile: the first installed agents, and the last tile shows the
/// `chosen` agent when it comes further down the list.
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

/// Kettu's line of the day over the start page.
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
        // One-line texts are shortened to the screen's width, so another width fills the form
        // again.
        let width = cx.peek_walk_turtle(walk).size.x;
        if width > 0.0 && (width - self.width).abs() > 0.5 {
            self.width = width;
            self.filled = None;
        }
        if let Some(state) = scope.data.get::<AppState>()
            && let Some(session) = state.session()
        {
            let revisions = (state.revision, session.controls_revision());
            if self.filled != Some(revisions) {
                self.filled = Some(revisions);
                self.fill(cx, state);
            }
        }
        let widths = tile_widths(self.width, self.tiles.len());
        if widths.1 > 0.0 && widths != self.tile_widths {
            self.tile_widths = widths;
            for (index, id) in TILE_IDS.iter().enumerate() {
                let tile = if index == 0 { widths.0 } else { widths.1 };
                self.view(id).apply_over(cx, live! { width: (tile) });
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
        let columns = crate::text::columns;
        // Measured in `draw_walk` before the first fill; a phone's width until then.
        let width = if self.width > 0.0 { self.width } else { 360.0 };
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
            super::threads::fill_agent_mark(cx, &card.view(ids!(mark)), &thread.agent_id);
            set_label(
                cx,
                &card.label(ids!(title)),
                &crate::text::one_line(&thread.title, columns(RECENT_TITLE_WIDTH, 10.5)),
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
                _ => super::ago(thread.updated_at),
            };
            let meta = with_tail(project, &state_text, columns(RECENT_META_WIDTH, 9.0));
            set_label(cx, &card.label(ids!(meta)), &meta);
        }

        // The project and its checkout.
        set_label(
            cx,
            &self.view(ids!(project_title)).label(ids!(text)),
            tr!("项目", "Project"),
        );
        let cwd = form.cwd.as_deref().unwrap_or_default();
        let room = project_text_width(width);
        let folder = self.view(ids!(folder));
        set_label(
            cx,
            &folder.label(ids!(title)),
            &if cwd.is_empty() {
                tr!("请先选择项目", "Choose a project first").to_owned()
            } else {
                crate::text::one_line(crate::app::project_name(cwd), columns(room, 11.0))
            },
        );
        set_label(
            cx,
            &folder.label(ids!(facts)),
            &super::tail(cwd, columns(room, 9.0).max(12)),
        );
        let git = form.git.as_ref().filter(|git| git.is_repo);
        self.view(ids!(branch_box)).set_visible(cx, git.is_some());
        if let Some(git) = git {
            let branch = self.view(ids!(branch));
            set_label(cx, &branch.label(ids!(title)), tr!("本地", "Local"));
            let head = git
                .branch
                .clone()
                .unwrap_or_else(|| tr!("分离的 HEAD", "detached HEAD").to_owned());
            let changes = if git.files.is_empty() {
                tr!("没有未提交的改动", "nothing uncommitted").to_owned()
            } else {
                trf!("{} 处变更", "{} changes", git.files.len())
            };
            set_label(
                cx,
                &branch.label(ids!(facts)),
                &with_tail(&head, &changes, columns(room, 9.0)),
            );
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
        self.view(ids!(row1)).set_visible(cx, tiles.len() > 2);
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
            let (first, other) = tile_widths(width, tiles.len());
            let room = tile_text_width(if index == 0 { first } else { other }, chosen);
            super::threads::fill_agent_mark(cx, &tile.view(ids!(mark)), &agent.id);
            set_label(
                cx,
                &tile.label(ids!(name)),
                &crate::text::one_line(&agent.name, columns(room, 10.5).max(4)),
            );
            let plan = if agent.auth.state == AuthState::Required {
                tr!("需要在电脑上登录", "Sign in on the host").to_owned()
            } else {
                agent.auth.account.clone().unwrap_or_default()
            };
            tile.view(ids!(plan_box)).set_visible(cx, !plan.is_empty());
            set_label(
                cx,
                &tile.label(ids!(plan)),
                &crate::text::one_line(&plan, columns(room, 9.0).max(4)),
            );
            let shade = if chosen { 1.0 } else { 0.0 };
            tile.apply_over(cx, live! { draw_bg: { chosen: (shade) } });
            tile.view(ids!(check_box)).set_visible(cx, chosen);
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
            None,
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
    use super::{tile_order, tile_text_width, tile_widths, with_tail};

    #[test]
    fn the_tiles_keep_the_list_order_and_make_room_for_a_chosen_agent_further_down() {
        let installed = ["a", "b", "c", "d", "e"];
        assert_eq!(tile_order(&installed, Some("c")), ["a", "b", "c", "d"]);
        assert_eq!(tile_order(&installed, Some("e")), ["a", "b", "c", "e"]);
        assert_eq!(tile_order(&installed, None), ["a", "b", "c", "d"]);
        assert_eq!(tile_order(&installed, Some("gone")), ["a", "b", "c", "d"]);
        assert_eq!(tile_order(&["a"], Some("a")), ["a"]);
    }

    #[test]
    fn a_long_head_gives_way_so_the_tail_stays_whole() {
        assert_eq!(with_tail("main", "9 changes", 30), "main · 9 changes");
        let line = with_tail("feature/a-very-long-branch-name", "9 changes", 24);
        assert_eq!(line, "feature/a-… · 9 changes");
        assert_eq!(with_tail("", "Needs you", 30), "Needs you");
        assert_eq!(with_tail("workspace", "", 30), "workspace");
    }

    #[test]
    fn a_narrow_phone_leaves_the_chosen_tile_room_for_a_short_name() {
        // 360 wide: two tiles of 157 a row; the chosen one gives up the check's room.
        assert_eq!(tile_widths(360.0, 3), (157.0, 157.0));
        let room = tile_text_width(157.0, true);
        assert_eq!(room, 79.0);
        assert!(crate::text::columns(room, 10.5) >= 10);
        // An agent alone spans the row.
        assert_eq!(tile_widths(360.0, 1), (324.0, 157.0));
    }
}
