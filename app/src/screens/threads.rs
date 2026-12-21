//! A project's page, laid out like Kettu's: its conversations in time groups (pinned, today,
//! yesterday, earlier this week, then by month), each row with the agent's mark, the title and
//! its state or time, and a floating "New session" bar at the bottom. More pages load as the
//! list reaches its end. The row templates here are shared with the home's project tree.

use std::collections::HashMap;

use arco_mobile_core::{
    proto::{ThreadStatus, ThreadSummary},
    tr, trf,
};
use makepad_widgets::*;

use crate::{
    state::{AppAction, AppState},
    style::set_label,
    text,
    workbench::WorkAction,
};

live_design! {
    use link::theme::*;
    use link::arco_palette::*;
    use link::shaders::*;
    use link::widgets::*;
    use crate::style::*;

    // The agent of a conversation: a small colored square with its initial.
    pub AgentMark = <View> {
        width: 18, height: 18
        align: {x: 0.5, y: 0.5}
        show_bg: true
        draw_bg: {
            color: (ARCO_TEXT)
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.box(0.0, 0.0, self.rect_size.x, self.rect_size.y, 2.5);
                sdf.fill(self.color);
                return sdf.result;
            }
        }
        letter = <Label> {
            padding: 0
            draw_text: { color: #FFFFFF, text_style: <THEME_FONT_BOLD> { font_size: 7.5 } }
        }
    }

    // A running conversation: Kettu's dot matrix in orange.
    pub RunningMark = <View> {
        width: 13, height: 13
        show_bg: true
        draw_bg: {
            color: (ARCO_ACCENT)
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                let step = self.rect_size.x / 3.0;
                let r = step * 0.32;
                for i in 0..3 {
                    for j in 0..3 {
                        let x = step * (float(i) + 0.5);
                        let y = step * (float(j) + 0.5);
                        sdf.circle(x, y, r);
                        let near = 1.0 - (abs(float(i) - 1.0) + abs(float(j) - 1.0)) * 0.28;
                        sdf.fill(vec4(self.color.xyz, self.color.w * near));
                    }
                }
                return sdf.result;
            }
        }
    }

    // A small filled circle of a given color.
    pub StateDot = <View> {
        width: 7, height: 7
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

    // Kettu's section bar: "Projects 3", 15sp semibold with a faint count.
    pub KettuSection = <View> {
        width: Fill, height: Fit
        padding: {left: 18, right: 18, top: 14, bottom: 5}
        spacing: 6
        align: {y: 0.5}
        text = <Label> {
            padding: 0
            draw_text: { color: (ARCO_TEXT2), text_style: <ConversationStrong> { font_size: 11.25 } }
        }
        count = <Label> {
            padding: 0
            draw_text: { color: (ARCO_FAINT), text_style: <ConversationBody> { font_size: 9.75 } }
        }
    }

    // One conversation: the agent's mark in a 20 wide slot, the title, and its state or time.
    pub SessionRow = <View> {
        width: Fill, height: Fit
        padding: {left: 18, right: 18, top: 9, bottom: 9}
        spacing: 10
        align: {y: 0.5}
        cursor: Hand
        <RoundedView> {
            width: 28, height: 28
            align: {x: 0.5, y: 0.5}
            draw_bg: {color: (ARCO_SURFACE_MUTED), border_radius: 5.0}
            <Icon> {
                icon_walk: {width: 16, height: Fit}
                draw_icon: {svg_file: dep("crate://self/resources/icons/nav-chats.svg"), color: (ARCO_ICON)}
            }
        }
        <View> {
            width: Fill, height: Fit
            flow: Down, spacing: 2
            title = <Label> {
                width: Fill
                padding: 0
                flow: Right
                draw_text: {color: (ARCO_TEXT), text_style: <ConversationStrong> {font_size: 11.25, line_spacing: 1.22}}
            }
            preview_box = <View> {
                visible: false
                width: Fill, height: Fit
                preview = <Label> {
                    width: Fill
                    padding: 0
                    flow: Right
                    draw_text: {color: (ARCO_MUTED), text_style: <ConversationBody> {font_size: 9.25, line_spacing: 1.22}}
                }
            }
        }
        waiting = <View> {
            visible: false
            width: Fit, height: Fit
            spacing: 5
            align: {y: 0.5}
            <StateDot> {}
            waiting_text = <Label> {
                padding: 0
                draw_text: { color: (ARCO_ATT), text_style: <ConversationStrong> { font_size: 9.4 } }
            }
        }
        running = <View> {
            visible: false
            width: Fit, height: Fit
            <RunningMark> {}
        }
        failed = <View> {
            visible: false
            width: Fit, height: Fit
            failed_text = <Label> {
                padding: 0
                draw_text: { color: (ARCO_DANGER), text_style: <ConversationStrong> { font_size: 9.4 } }
            }
        }
        when_box = <View> {
            width: Fit, height: Fit
            when = <Label> {
                padding: 0
                draw_text: { color: (ARCO_FAINT), text_style: <ConversationBody> { font_size: 9.4 } }
            }
        }
    }

    // "Archived conversations" under a list: a quiet row that opens them.
    pub ArchivedFoot = <View> {
        width: Fill, height: Fit
        padding: {left: 20, right: 20, top: 14, bottom: 10}
        spacing: 10
        align: {y: 0.5}
        cursor: Hand
        <View> {
            width: 20, height: 20
            align: {x: 0.5, y: 0.5}
            <Icon> {
                icon_walk: { width: 16, height: 16 }
                draw_icon: { svg_file: dep("crate://self/resources/icons/archive.svg"), color: (ARCO_FAINT) }
            }
        }
        text = <Label> {
            width: Fill
            padding: 0
            flow: Right, draw_text: { color: (ARCO_MUTED), text_style: <THEME_FONT_REGULAR> { font_size: 10.1 } }
        }
        <Icon> {
            icon_walk: { width: 10, height: 10 }
            draw_icon: { svg_file: dep("crate://self/resources/icons/next.svg"), color: (ARCO_FAINT) }
        }
    }

    pub ThreadsScreen = {{ThreadsScreen}} {
        width: Fill, height: Fill
        flow: Overlay
        <View> {
            width: Fill, height: Fill
            flow: Down
            status = <View> {
                width: Fill, height: Fit
                padding: {left: 20, right: 20, top: 10, bottom: 6}
                text = <MutedText> { width: Fill }
            }
            list = <PortalList> {
                width: Fill, height: Fill
                Header = <KettuSection> { padding: {top: 14, bottom: 4} }
                Row = <SessionRow> {}
                More = <View> {
                    width: Fill, height: Fit
                    padding: 14
                    align: {x: 0.5}
                    text = <MutedText> {}
                }
                Archived = <ArchivedFoot> {}
                // Room under the last row for the floating bar.
                Tail = <View> { width: Fill, height: 84 }
            }
        }
        // Kettu's floating "New session" bar.
        new_bar = <View> {
            width: Fill, height: Fill
            align: {y: 1.0}
            padding: {left: 12, right: 12, bottom: 14}
            bar = <RoundedView> {
                width: Fill, height: 54
                padding: {left: 18, right: 18}
                spacing: 10
                align: {y: 0.5}
                cursor: Hand
                draw_bg: { color: (ARCO_TRAY), border_radius: 13.5, border_size: 1.0, border_color: (ARCO_HAIRLINE_SOFT) }
                <Icon> {
                    icon_walk: { width: 18, height: 18 }
                    draw_icon: { svg_file: dep("crate://self/resources/icons/edit.svg"), color: (ARCO_TEXT2) }
                }
                label = <Label> {
                    width: Fill
                    padding: 0
                    draw_text: { color: (ARCO_MUTED), text_style: <THEME_FONT_REGULAR> { font_size: 11.6 } }
                }
            }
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
        self.view.handle_event(cx, event, scope);
        let uid = self.widget_uid();
        if std::mem::take(&mut self.want_more) {
            cx.widget_action(uid, &scope.path, AppAction::MoreThreads);
        }
        let Event::Actions(actions) = event else {
            return;
        };
        if self
            .view(ids!(new_bar.bar))
            .finger_up(actions)
            .is_some_and(|up| up.was_tap())
        {
            cx.widget_action(uid, &scope.path, AppAction::NewThread);
        }
        let list = self.portal_list(ids!(list));
        let mut intents = Vec::new();
        for (row, _) in super::tapped_rows(&list, actions) {
            if let Some(thread_id) = self.drawn.get(&row) {
                intents.push(AppAction::OpenThread(thread_id.clone()));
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
                intents.push(AppAction::Work(WorkAction::ThreadMenu(thread_id.clone())));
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
                .set_visible(cx, list.project.is_some());
            set_label(
                cx,
                &self.label(ids!(new_bar.label)),
                tr!("新建会话…", "New session…"),
            );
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
            let Some(session) = scope.data.get::<AppState>().and_then(AppState::session) else {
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
            let Some(mut list) = list_ref.borrow_mut() else {
                continue;
            };
            let width = cx.turtle().inner_rect().size.x;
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
                        fill_session_row(cx, &row, thread, width - 80.0);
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

/// The color of an agent's mark: Claude's clay, Codex's black, Gemini's blue, and for other
/// agents one of a few calm colors picked by the name.
pub fn agent_color(agent_id: &str) -> Vec4 {
    let id = agent_id.to_ascii_lowercase();
    let hex: u32 = if id.contains("claude") {
        0xD97757
    } else if id.contains("codex") {
        0x1F1F1F
    } else if id.contains("gemini") {
        0x4285F4
    } else {
        const CALM: [u32; 6] = [0x0060E2, 0x22A06B, 0x7C3AED, 0xF2581B, 0x0891B2, 0xDB2777];
        let sum = id.bytes().fold(0usize, |sum, byte| sum + usize::from(byte));
        CALM[sum % CALM.len()]
    };
    // These are brand backgrounds beneath a fixed white monogram, not text ink.
    crate::style::fixed_color(hex, 1.0)
}

/// Fills an agent mark with the agent's color and initial.
pub fn fill_agent_mark(cx: &mut Cx2d, mark: &ViewRef, agent_id: &str) {
    let color = agent_color(agent_id);
    mark.apply_over(cx, live! { draw_bg: { color: (color) } });
    let letter = agent_id
        .chars()
        .next()
        .unwrap_or('A')
        .to_uppercase()
        .to_string();
    set_label(cx, &mark.label(ids!(letter)), &letter);
}

/// The caller accounts for insets, icon and gaps in the row template. Keep
/// room for the trailing time or state without applying layout on every bind.
pub fn fill_session_row(
    cx: &mut Cx2d,
    row: &WidgetRef,
    thread: &ThreadSummary,
    content_width: f64,
) {
    let trailing = if thread.archived { 0.0 } else { 68.0 };
    let text_width = content_width - trailing;
    let columns = text::columns(text_width, 11.25);
    let title = text::one_line(&thread.title, columns);
    let title = if title.is_empty() {
        tr!("未命名会话", "Untitled").to_owned()
    } else {
        title
    };
    set_label(cx, &row.label(ids!(title)), &title);
    let when = super::short_ago(thread.updated_at);
    let preview = if thread.archived {
        (!when.is_empty()).then_some(when.as_str())
    } else {
        thread
            .preview
            .as_deref()
            .map(crate::render::first_line)
            .map(str::trim)
            .filter(|preview| !preview.is_empty() && *preview != thread.title.trim())
    };
    row.view(ids!(preview_box)).set_visible(cx, preview.is_some());
    if let Some(preview) = preview {
        let preview = text::one_line(preview, text::columns(text_width, 9.25));
        set_label(cx, &row.label(ids!(preview)), &preview);
    }

    let waiting = !thread.archived && thread.status == ThreadStatus::AwaitingInput;
    let running = !thread.archived && thread.status == ThreadStatus::Running;
    // Like the desktop's sidebar: a failure is marked until it was viewed.
    let failed = !thread.archived && super::menu::has_unseen_failure(thread);
    row.view(ids!(waiting)).set_visible(cx, waiting);
    if waiting {
        set_label(cx, &row.label(ids!(waiting_text)), tr!("等待中", "Waiting"));
    }
    row.view(ids!(running)).set_visible(cx, running);
    row.view(ids!(failed)).set_visible(cx, failed);
    if failed {
        set_label(cx, &row.label(ids!(failed_text)), tr!("失败", "Failed"));
    }
    row.view(ids!(when_box)).set_visible(
        cx, !thread.archived && !waiting && !running && !failed && !when.is_empty(),
    );
    set_label(cx, &row.label(ids!(when)), &when);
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
