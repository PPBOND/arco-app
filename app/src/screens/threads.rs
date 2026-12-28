//! A project's page: its conversations in time groups (pinned, today, yesterday, earlier this
//! week, then by month), each group a card, and a floating button that starts another one. More
//! pages load as the list reaches its end. The other lists of conversations use the same rows.

use std::collections::HashMap;

use arco_mobile_core::{
    proto::{ThreadStatus, ThreadSummary},
    tr, trf,
};
use makepad_widgets::*;

use crate::{
    kit::{
        agent_mark::AgentMarkWidgetRefExt,
        swipe_row::{self, SwipeRowAction, SwipeRowWidgetRefExt},
    },
    state::{AppAction, AppState},
    style::{self, set_label},
    text,
    workbench::WorkAction,
};

live_design! {
    use link::theme::*;
    use link::arco_palette::*;
    use link::shaders::*;
    use link::widgets::*;
    use crate::style::*;
    use crate::kit::agent_mark::*;
    use crate::kit::swipe_row::*;

    // A small filled circle of a given color.
    pub StateDot = <View> {
        width: 8, height: 8
        show_bg: true
        draw_bg: {
            color: (ARCO_ATT_DOT)
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.circle(self.rect_size.x * 0.5, self.rect_size.y * 0.5, self.rect_size.x * 0.5);
                sdf.fill(self.color);
                return sdf.result;
            }
        }
    }

    // What goes on in a conversation: a dot and a word, hidden while nothing does.
    pub StateBox = <View> {
        visible: false
        width: Fit, height: Fit
        spacing: 5
        align: {y: 0.5}
        state_dot = <StateDot> {}
        state = <Label> {
            padding: 0
            draw_text: { color: (ARCO_ATT), text_style: <ArcoStrong> { font_size: (ARCO_SIZE_META) } }
        }
    }

    // In front of the title of a pinned conversation, closer to it than the row's spacing.
    PinBox = <View> {
        visible: false
        width: Fit, height: Fit
        margin: {right: -4}
        <Symbol> {
            icon_walk: { width: 13, height: 13 }
            draw_icon: { svg_file: dep("crate://self/resources/icons/pinned.svg"), color: (ARCO_ORANGE) }
        }
    }

    // The heading over a group of rows, with how many it holds.
    pub GroupHeading = <View> {
        width: Fill, height: Fit
        padding: {left: 32, right: 32, top: 18, bottom: 7}
        spacing: 6
        align: {y: 0.5}
        text = <Label> {
            padding: 0
            draw_text: { color: (ARCO_MUTED), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_SECTION) } }
        }
        count = <Label> {
            padding: 0
            draw_text: { color: (ARCO_FAINT), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_SECTION) } }
        }
    }

    // One conversation, like a mail in its list: the title with its time, and under it what was
    // said last with its state.
    pub ChatRow = <TapGroupRow> {
        padding: {left: 14, right: 14, top: 11, bottom: 12}
        spacing: 12
        align: {y: 0.0}
        draw_bg: { inset: 64.0 }
        <View> {
            width: 38, height: 39
            flow: Overlay
            align: {x: 0.5, y: 1.0}
            mark_box = <View> {
                width: Fit, height: Fit
                mark = <AgentMark> {}
            }
            // While the user chooses several conversations.
            pick = <View> {
                visible: false
                width: Fill, height: Fill
                align: {x: 0.5, y: 0.5}
                pick_icon = <Symbol> { icon_walk: { width: 27, height: 27 } }
            }
        }
        <View> {
            width: Fill, height: Fit
            flow: Down, spacing: 2
            <View> {
                width: Fill, height: Fit
                spacing: 8
                align: {y: 0.5}
                pin_box = <PinBox> {}
                title = <LineText> { draw_text: { text_style: <ArcoStrong> { font_size: (ARCO_SIZE_BODY) } } }
                when = <Label> {
                    padding: 0
                    draw_text: { color: (ARCO_MUTED), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_FACTS) } }
                }
            }
            <View> {
                width: Fill, height: Fit
                spacing: 8
                align: {y: 0.5}
                preview = <LineText> { draw_text: { color: (ARCO_MUTED), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_SUB) } } }
                state_box = <StateBox> {}
            }
        }
    }

    // A conversation inside its project's card: one plain line with a small logo, in the columns of
    // the project's folder and name, so that the two are told apart at a glance.
    pub ChatLine = <TapGroupRow> {
        height: 44
        padding: {left: 14, right: 14, top: 0, bottom: 0}
        draw_bg: { inset: 64.0 }
        <View> {
            width: 38, height: Fit
            align: {x: 0.5}
            mark = <AgentLogo> { width: 22, height: 22 }
        }
        pin_box = <PinBox> {}
        title = <LineText> { draw_text: { color: (ARCO_TEXT2), text_style: { font_size: (ARCO_SIZE_PILL) } } }
        state_box = <StateBox> {}
        when_box = <View> {
            width: Fit, height: Fit
            when = <Label> {
                padding: 0
                draw_text: { color: (ARCO_MUTED), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_META) } }
            }
        }
    }

    // The same two with buttons a finger uncovers.
    pub SwipeChatRow = <SwipeRow> { row = <ChatRow> {} }
    pub SwipeChatLine = <SwipeRow> { row = <ChatLine> {} }

    // A quiet row that opens another list, such as the archived conversations.
    pub LinkRow = <TapGroupRow> {
        padding: {left: 14, right: 12, top: 12, bottom: 12}
        draw_bg: { inset: 64.0 }
        icon_box = <View> {
            width: 38, height: Fit
            align: {x: 0.5, y: 0.5}
            link_icon = <Symbol> {
                draw_icon: { svg_file: dep("crate://self/resources/icons/archive.svg"), color: (ARCO_PRIMARY) }
            }
        }
        text = <LineText> {}
        value = <Label> {
            padding: 0
            draw_text: { color: (ARCO_MUTED), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_PILL) } }
        }
        <ChevronMark> {}
    }

    // The page fades out under what floats over its end.
    pub BottomFade = <View> {
        width: Fill, height: 116
        show_bg: true
        draw_bg: {
            color: (ARCO_DESK)
            fn pixel(self) -> vec4 {
                let a = smoothstep(0.0, 0.85, self.pos.y) * 0.94;
                return vec4(self.color.xyz * a, a);
            }
        }
    }

    // Starts a conversation, floating at the end of a list.
    pub ComposeButton = <Button> {
        width: 68, height: 68
        padding: 0, margin: 0, spacing: 0
        text: ""
        align: {x: 0.5, y: 0.5}
        icon_walk: { width: 27, height: 27, margin: {left: 1, bottom: 2} }
        draw_icon: {
            svg_file: dep("crate://self/resources/icons/write.svg")
            color: #FFFFFF
            color_hover: #FFFFFF
            color_down: #FFFFFF
            color_focus: #FFFFFF
        }
        draw_bg: {
            uniform base: (ARCO_ACCENT)
            uniform pressed: (ARCO_ACCENT_DOWN)
            uniform shadow: (ARCO_SHADOW)
            fn pixel(self) -> vec4 {
                let p = self.pos * self.rect_size;
                let c = self.rect_size * 0.5;
                let r = c.x - 5.0;
                let fall = clamp(1.0 - (length(p - c - vec2(0.0, 1.5)) - r + 1.5) / 5.0, 0.0, 1.0);
                let sdf = Sdf2d::viewport(p);
                sdf.clear(vec4(0.0, 0.0, 0.0, self.shadow.w * 1.3 * fall * fall));
                sdf.circle(c.x, c.y, r);
                sdf.fill(mix(self.base, self.pressed, self.down));
                return sdf.result;
            }
        }
    }

    pub ThreadsScreen = {{ThreadsScreen}} {
        width: Fill, height: Fill
        flow: Overlay
        show_bg: true, draw_bg: { color: (ARCO_DESK) }
        <View> {
            width: Fill, height: Fill
            flow: Down
            status = <View> {
                width: Fill, height: Fit
                padding: {left: 32, right: 32, top: 14, bottom: 6}
                text = <MutedText> { width: Fill }
            }
            list = <PortalList> {
                width: Fill, height: Fill
                reuse_items: true
                scroll_bar: { bar_size: 0.0 }
                Header = <GroupHeading> {}
                Row = <SwipeChatRow> {}
                More = <View> {
                    width: Fill, height: Fit
                    padding: 14
                    align: {x: 0.5}
                    text = <MutedText> {}
                }
                Archived = <LinkRow> { margin: {top: 18} }
                // Room under the last row for the floating button.
                Tail = <View> { width: Fill, height: 100 }
            }
        }
        new_bar = <View> {
            width: Fill, height: Fill
            align: {x: 1.0, y: 1.0}
            padding: {right: 14, bottom: 12}
            compose = <ComposeButton> {}
        }
    }
}

#[derive(Live, LiveHook, Widget)]
pub struct ThreadsScreen {
    #[deref]
    view: View,
    #[rust]
    want_more: bool,
    /// The conversation each row showed when it was drawn, by row. A tap opens that one, even
    /// when an update has reordered the list since.
    #[rust]
    drawn: HashMap<usize, String>,
    /// The computer and project the list showed, to start another project's list at its top.
    #[rust]
    shown_for: Option<(String, Option<String>)>,
    /// The row of the archived conversations' entry, when drawn.
    #[rust]
    archived_row: Option<usize>,
}

/// A time group of the project page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Group {
    Pinned,
    Today,
    Yesterday,
    ThisWeek,
    /// A calendar month, as (year, month).
    Month(i64, u32),
    /// Records without a real time.
    Earlier,
}

const DAY: i64 = 86_400_000;

impl Group {
    /// Where a conversation falls by the local calendar day it last changed on: today,
    /// yesterday, earlier in this week (weeks start on Monday) or its month. `offset_ms` is the
    /// phone's offset from UTC.
    pub(crate) fn of(thread: &ThreadSummary, now_ms: i64, offset_ms: i64) -> Self {
        if thread.pinned {
            return Self::Pinned;
        }
        // Records without a real time carry 0 or a few seconds after 1970.
        if thread.updated_at < 946_684_800_000 {
            return Self::Earlier;
        }
        let today = (now_ms + offset_ms).div_euclid(DAY);
        let day = (thread.updated_at + offset_ms).div_euclid(DAY).min(today);
        // 1970-01-01 was a Thursday.
        let monday = today - (today + 3).rem_euclid(7);
        if day == today {
            Self::Today
        } else if day == today - 1 {
            Self::Yesterday
        } else if day >= monday {
            Self::ThisWeek
        } else {
            let (year, month) = civil_month(day);
            Self::Month(year, month)
        }
    }

    pub(crate) fn title(&self, now_ms: i64, offset_ms: i64) -> String {
        match self {
            Self::Pinned => tr!("已置顶", "Pinned").to_owned(),
            Self::Today => tr!("今天", "Today").to_owned(),
            Self::Yesterday => tr!("昨天", "Yesterday").to_owned(),
            Self::ThisWeek => tr!("本周早些时候", "Earlier this week").to_owned(),
            Self::Earlier => tr!("更早", "Earlier").to_owned(),
            Self::Month(year, month) => {
                let (this_year, _) = civil_month((now_ms + offset_ms).div_euclid(DAY));
                const MONTHS: [&str; 12] = [
                    "January",
                    "February",
                    "March",
                    "April",
                    "May",
                    "June",
                    "July",
                    "August",
                    "September",
                    "October",
                    "November",
                    "December",
                ];
                let name = MONTHS[(*month as usize).saturating_sub(1).min(11)];
                if *year == this_year {
                    trf!("{month}月", "{name}")
                } else {
                    trf!("{year}年{month}月", "{name} {year}")
                }
            }
        }
    }
}

/// The year and month of a day counted from 1970-01-01 (UTC).
fn civil_month(days: i64) -> (i64, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month)
}

/// One line of the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Line {
    Header(Group),
    Thread(usize),
    More,
    /// The project's archived conversations, under its list.
    Archived,
    Tail,
}

/// The lines of the page: pinned conversations, then the rest in time groups, newest first.
pub(crate) fn lines(
    threads: &[ThreadSummary],
    more: bool,
    now_ms: i64,
    offset_ms: i64,
) -> Vec<Line> {
    let mut order: Vec<usize> = (0..threads.len()).collect();
    order.sort_by_key(|&index| {
        let thread = &threads[index];
        (!thread.pinned, std::cmp::Reverse(thread.updated_at))
    });
    let mut lines = Vec::with_capacity(threads.len() + 8);
    let mut current: Option<Group> = None;
    for index in order {
        let group = Group::of(&threads[index], now_ms, offset_ms);
        if current.as_ref() != Some(&group) {
            lines.push(Line::Header(group.clone()));
            current = Some(group);
        }
        lines.push(Line::Thread(index));
    }
    if more {
        lines.push(Line::More);
    }
    lines.push(Line::Tail);
    lines
}

impl Widget for ThreadsScreen {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        let steady = swipe_row::steady(cx, event);
        self.view
            .handle_event(cx, steady.as_ref().unwrap_or(event), scope);
        let uid = self.widget_uid();
        if std::mem::take(&mut self.want_more) {
            cx.widget_action(uid, &scope.path, AppAction::MoreThreads);
        }
        let Event::Actions(actions) = event else {
            return;
        };
        if self.button(ids!(compose)).clicked(actions) {
            cx.widget_action(uid, &scope.path, AppAction::NewThread);
        }
        let list = self.portal_list(ids!(list));
        let mut intents = Vec::new();
        for (row, _) in super::tapped_rows(&list, actions) {
            if let Some(thread_id) = self.drawn.get(&row) {
                intents.push(tap_action(thread_id, scope.data.get::<AppState>()));
            } else if Some(row) == self.archived_row {
                let project = scope
                    .data
                    .get::<AppState>()
                    .and_then(AppState::session)
                    .and_then(|session| session.list.project.clone());
                intents.push(AppAction::Work(WorkAction::OpenArchived(project)));
            }
        }
        for (row, _) in super::menu::held_rows(&list, actions) {
            if let Some(thread_id) = self.drawn.get(&row) {
                intents.push(hold_action(thread_id, scope.data.get::<AppState>()));
            }
        }
        for (row, action) in swipe_row::chosen(&list, actions) {
            if let Some(thread_id) = self.drawn.get(&row) {
                let state = scope.data.get::<AppState>();
                intents.extend(swipe_action(thread_id, action, state));
            }
        }
        for intent in intents {
            cx.widget_action(uid, &scope.path, intent);
        }
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        let list_uid = self.portal_list(ids!(list)).widget_uid();
        if let Some(state) = scope.data.get::<AppState>()
            && let Some(session) = state.session()
        {
            let list = &session.list;
            let text = if !list.loaded && list.loading {
                tr!("正在加载会话…", "Loading conversations…")
            } else if list.loaded && list.threads.is_empty() {
                tr!(
                    "还没有会话。新建一个，让电脑上的智能体开始工作。",
                    "No conversations yet. Start one to put an agent to work on the computer."
                )
            } else {
                ""
            };
            set_label(cx, &self.label(ids!(status.text)), text);
            self.view(ids!(status)).set_visible(cx, !text.is_empty());
            self.view(ids!(new_bar))
                .set_visible(cx, list.project.is_some() && state.work.selection.is_none());
        }
        while let Some(widget) = self.view.draw_walk(cx, scope, walk).step() {
            if widget.widget_uid() != list_uid {
                continue;
            }
            let host = scope
                .data
                .get::<AppState>()
                .and_then(|state| state.active.as_ref())
                .map_or_else(String::new, |active| active.record.id.clone());
            let Some(state) = scope.data.get::<AppState>() else {
                continue;
            };
            let Some(session) = state.session() else {
                continue;
            };
            let now = arco_mobile_core::now_ms();
            let offset = local_offset_ms(now);
            let threads = &session.list.threads;
            let mut lines = lines(threads, session.list.next_cursor.is_some(), now, offset);
            if session.list.project.is_some() && session.list.loaded {
                lines.insert(lines.len() - 1, Line::Archived);
            }
            let list_ref = widget.as_portal_list();
            let shown_for = Some((host, session.list.project.clone()));
            if self.shown_for != shown_for {
                list_ref.set_first_id_and_scroll(0, 0.0);
                self.shown_for = shown_for;
            }
            super::keep_in_range(&list_ref, lines.len());
            let Some(mut list) = list_ref.borrow_mut() else {
                continue;
            };
            self.drawn.clear();
            self.archived_row = None;
            list.set_item_range(cx, 0, lines.len());
            while let Some(index) = list.next_visible_item(cx) {
                match lines.get(index) {
                    Some(Line::Header(group)) => {
                        let row = list.item(cx, index, live_id!(Header));
                        fill_section(cx, &row, &group.title(now, offset), None);
                        row.draw_all(cx, &mut Scope::empty());
                    }
                    Some(Line::Thread(position)) => {
                        let Some(thread) = threads.get(*position) else {
                            continue;
                        };
                        let row = list.item(cx, index, live_id!(Row));
                        let (first, last) =
                            super::run_ends(&lines, index, |line| matches!(line, Line::Thread(_)));
                        style::place_in_group(cx, &row, first, last);
                        fill_chat_row(cx, &row, thread, false);
                        show_pick(cx, &row, &thread.id, state);
                        bind_swipe(cx, &row, thread, state);
                        self.drawn.insert(index, thread.id.clone());
                        row.draw_all(cx, &mut Scope::empty());
                    }
                    Some(Line::More) => {
                        let row = list.item(cx, index, live_id!(More));
                        set_label(
                            cx,
                            &row.label(ids!(text)),
                            tr!("正在加载更多…", "Loading more…"),
                        );
                        row.draw_all(cx, &mut Scope::empty());
                        self.want_more = !session.list.loading;
                    }
                    Some(Line::Archived) => {
                        let row = list.item(cx, index, live_id!(Archived));
                        set_label(
                            cx,
                            &row.label(ids!(text)),
                            tr!("已归档会话", "Archived conversations"),
                        );
                        self.archived_row = Some(index);
                        row.draw_all(cx, &mut Scope::empty());
                    }
                    Some(Line::Tail) => {
                        let row = list.item(cx, index, live_id!(Tail));
                        row.draw_all(cx, &mut Scope::empty());
                    }
                    None => {}
                }
            }
        }
        DrawStep::done()
    }
}

/// A section bar's title and count.
pub fn fill_section(cx: &mut Cx2d, row: &WidgetRef, title: &str, count: Option<usize>) {
    set_label(cx, &row.label(ids!(text)), title);
    set_label(
        cx,
        &row.label(ids!(count)),
        &count.map_or_else(String::new, |count| count.to_string()),
    );
}

/// The title of a conversation on one line.
fn title_of(thread: &ThreadSummary) -> String {
    let title = text::flat(&thread.title);
    if title.is_empty() {
        tr!("未命名会话", "Untitled").to_owned()
    } else {
        title
    }
}

/// Its agent, title and pin, the same in every list.
fn fill_chat(cx: &mut Cx2d, row: &WidgetRef, thread: &ThreadSummary, title: &str) {
    row.agent_mark(ids!(mark)).set(cx, &thread.agent_id);
    row.view(ids!(pin_box))
        .set_visible(cx, thread.pinned && !thread.archived);
    set_label(cx, &row.label(ids!(title)), title);
}

/// Shows `state` in a `StateBox`: of one conversation, or of `count` in a folded project.
pub fn fill_state(cx: &mut Cx2d, row: &WidgetRef, state: Option<ChatState>, count: Option<usize>) {
    row.view(ids!(state_box)).set_visible(cx, state.is_some());
    let Some((name, dot, ink)) = state.map(ChatState::look) else {
        return;
    };
    let name = count.map_or_else(|| name.to_owned(), |count| format!("{name} {count}"));
    set_label(cx, &row.label(ids!(state)), &name);
    let (dot, ink) = (style::rgb(dot), style::rgb(ink));
    row.view(ids!(state_dot))
        .apply_over(cx, live! { draw_bg: { color: (dot) } });
    row.label(ids!(state))
        .apply_over(cx, live! { draw_text: { color: (ink) } });
}

/// A conversation in a list. `project` also says which project it works in, for lists across
/// projects.
pub fn fill_chat_row(cx: &mut Cx2d, row: &WidgetRef, thread: &ThreadSummary, project: bool) {
    let title = title_of(thread);
    fill_chat(cx, row, thread, &title);
    set_label(
        cx,
        &row.label(ids!(when)),
        &super::short_ago(thread.updated_at),
    );
    let said = thread
        .preview
        .as_deref()
        .map(crate::render::first_line)
        .map(text::flat)
        .filter(|said| !said.is_empty() && *said != title);
    let project = thread
        .cwd
        .as_deref()
        .filter(|_| project)
        .map(crate::app::project_name);
    let preview = match (project, said) {
        (Some(project), Some(said)) => format!("{project} · {said}"),
        (Some(project), None) => project.to_owned(),
        (None, Some(said)) => said,
        (None, None) => thread
            .model
            .clone()
            .unwrap_or_else(|| thread.agent_id.clone()),
    };
    set_label(cx, &row.label(ids!(preview)), &preview);
    fill_state(cx, row, ChatState::of(thread), None);
}

/// Shows on a [`ChatRow`](fill_chat_row) whether it is chosen, while the user chooses several.
pub fn show_pick(cx: &mut Cx2d, row: &WidgetRef, thread_id: &str, state: &AppState) {
    let selection = state.work.selection.as_ref();
    row.view(ids!(mark_box))
        .set_visible(cx, selection.is_none());
    row.view(ids!(pick)).set_visible(cx, selection.is_some());
    let Some(selection) = selection else {
        return;
    };
    let (symbol, color) = if selection.contains(thread_id) {
        (live_id!(done), style::BLUE)
    } else {
        (live_id!(pending), style::DISABLED)
    };
    let icon = row.widget(ids!(pick_icon));
    style::set_symbol(cx, &icon, symbol, style::rgb(color));
}

/// What a tap on a conversation does: opens it, or chooses it while the user chooses several.
pub fn tap_action(thread_id: &str, state: Option<&AppState>) -> AppAction {
    if state.is_some_and(|state| state.work.selection.is_some()) {
        AppAction::Work(WorkAction::ToggleSelected(thread_id.to_owned()))
    } else {
        AppAction::OpenThread(thread_id.to_owned())
    }
}

/// What holding it does: its menu, or the same as a tap while the user chooses several.
pub fn hold_action(thread_id: &str, state: Option<&AppState>) -> AppAction {
    if state.is_some_and(|state| state.work.selection.is_some()) {
        tap_action(thread_id, state)
    } else {
        AppAction::Work(WorkAction::ThreadMenu(thread_id.to_owned()))
    }
}

/// What a button a finger uncovered beside a conversation does.
pub fn swipe_action(
    thread_id: &str,
    action: SwipeRowAction,
    state: Option<&AppState>,
) -> Option<AppAction> {
    let thread = state?.session()?.find_summary(thread_id)?;
    let thread_id = thread_id.to_owned();
    Some(AppAction::Work(match action {
        SwipeRowAction::None => return None,
        SwipeRowAction::Pin => WorkAction::Pin {
            thread_id,
            pinned: !thread.pinned,
        },
        SwipeRowAction::Archive => WorkAction::Archive {
            thread_id,
            archived: true,
        },
        SwipeRowAction::Delete => WorkAction::AskDelete(thread_id),
    }))
}

/// Readies the buttons beside the conversation a row shows. There are none while the user chooses
/// several, or has none to change.
pub fn bind_swipe(cx: &mut Cx2d, row: &WidgetRef, thread: &ThreadSummary, state: &AppState) {
    let locked = state.work.selection.is_some() || !state.is_ready();
    row.as_swipe_row()
        .bind(cx, &thread.id, thread.pinned, locked);
}

/// A conversation under its project, a `ChatLine`: what goes on in it takes the place of its time.
pub fn fill_chat_line(cx: &mut Cx2d, row: &WidgetRef, thread: &ThreadSummary) {
    fill_chat(cx, row, thread, &title_of(thread));
    let state = ChatState::of(thread);
    fill_state(cx, row, state, None);
    row.view(ids!(when_box)).set_visible(cx, state.is_none());
    set_label(
        cx,
        &row.label(ids!(when)),
        &super::short_ago(thread.updated_at),
    );
}

/// What a list marks about a conversation besides its time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatState {
    Waiting,
    Running,
    /// Its last turn failed and nobody has looked at it since.
    Failed,
}

impl ChatState {
    pub fn of(thread: &ThreadSummary) -> Option<Self> {
        match thread.status {
            _ if thread.archived => None,
            ThreadStatus::AwaitingInput => Some(Self::Waiting),
            ThreadStatus::Running => Some(Self::Running),
            _ if super::menu::has_unseen_failure(thread) => Some(Self::Failed),
            ThreadStatus::Idle | ThreadStatus::Error => None,
        }
    }

    /// Its name, and the colors of its dot and its text.
    pub fn look(self) -> (&'static str, u32, u32) {
        match self {
            Self::Waiting => (
                tr!("等你处理", "Needs you"),
                style::ORANGE,
                style::ORANGE_INK,
            ),
            Self::Running => (tr!("运行中", "Running"), style::GREEN, style::GREEN_INK),
            Self::Failed => (tr!("失败", "Failed"), style::RED, style::RED_INK),
        }
    }
}

#[cfg(unix)]
pub(crate) fn local_offset_ms(now: i64) -> i64 {
    let seconds = (now / 1000) as libc::time_t;
    let mut local = std::mem::MaybeUninit::<libc::tm>::uninit();
    // SAFETY: localtime_r writes the caller-owned tm on success.
    unsafe {
        if libc::localtime_r(&seconds, local.as_mut_ptr()).is_null() {
            return 0;
        }
        let offset = local.assume_init().tm_gmtoff;
        #[cfg(target_pointer_width = "32")]
        let offset = i64::from(offset);
        offset * 1000
    }
}
#[cfg(not(unix))]
pub(crate) fn local_offset_ms(_: i64) -> i64 {
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 86_400_000;

    fn thread(id: &str, updated_at: i64, pinned: bool) -> ThreadSummary {
        serde_json::from_value(serde_json::json!({
            "id": id, "agentId": "codex", "nativeId": id, "title": id, "updatedAt": updated_at,
            "source": "arco", "status": "idle", "live": true, "resumable": true,
            "childCount": 0, "archived": false, "pinned": pinned, "internal": false
        }))
        .unwrap()
    }

    #[test]
    fn conversations_group_by_time_with_pinned_first() {
        // 2026-12-16 12:00 UTC.
        let now = 1_797_422_400_000;
        let threads = [
            thread("old", now - 40 * DAY, false),
            thread("today", now - 2 * 3_600_000, false),
            thread("pinned", now - 90 * DAY, true),
            thread("yesterday", now - 30 * 3_600_000, false),
            thread("week", now - 2 * DAY, false),
        ];
        let got = lines(&threads, true, now, 0);
        assert_eq!(
            got,
            [
                Line::Header(Group::Pinned),
                Line::Thread(2),
                Line::Header(Group::Today),
                Line::Thread(1),
                Line::Header(Group::Yesterday),
                Line::Thread(3),
                Line::Header(Group::ThisWeek),
                Line::Thread(4),
                Line::Header(Group::Month(2026, 11)),
                Line::Thread(0),
                Line::More,
                Line::Tail,
            ]
        );
        assert_eq!(Group::Month(2026, 11).title(now, 0), "11月");
        assert_eq!(Group::Month(2025, 3).title(now, 0), "2025年3月");
    }

    #[test]
    fn local_midnight_and_monday() {
        let monday = 1797206400000;
        let offset = 8 * 3600000;
        let now = monday - offset;
        assert_eq!(
            Group::of(&thread("sun", now - 1, false), now, offset),
            Group::Yesterday
        );
        assert_eq!(
            Group::of(&thread("sat", now - 2 * DAY, false), now, offset),
            Group::Month(2026, 12)
        );
    }

    #[test]
    fn civil_months_follow_the_calendar() {
        assert_eq!(civil_month(0), (1970, 1));
        assert_eq!(civil_month(59), (1970, 3));
        // 2024-02-29 is day 19782.
        assert_eq!(civil_month(19_782), (2024, 2));
        assert_eq!(civil_month(19_783), (2024, 3));
    }
}
