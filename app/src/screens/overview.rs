//! The conversations tab: those of every project on one page. What waits for the user comes
//! first, then what runs, then the rest by day. The chips under the title narrow the page to one
//! kind; the rows at its end open the full list and the archive.
use std::collections::{HashMap, HashSet};

use arco_mobile_core::{
    now_ms,
    proto::{ThreadStatus, ThreadSummary},
    session::{Link, Session},
    tr,
};
use makepad_widgets::*;

use crate::{
    kit::swipe_row,
    screens::threads::{
        Group, bind_swipe, fill_chat_row, fill_section, hold_action, local_offset_ms, show_pick,
        swipe_action, tap_action,
    },
    state::{AppAction, AppState},
    style::{self, set_label},
    workbench::{ChatFilter, WorkAction},
};

live_design! {
    use link::theme::*;
    use link::arco_palette::*;
    use link::shaders::*;
    use link::widgets::*;
    use crate::style::*;
    use crate::kit::touch_scroll::*;
    use crate::screens::threads::*;
    use crate::screens::projects::*;

    OverviewHead = <View> {
        width: Fill, height: Fit
        flow: Down
        <PageTitleRow> { heading = <LargeTitle> {} }
        chips = <TouchStrip> {
            width: Fill, height: Fit
            content = {
                spacing: 8
                padding: {left: 16, right: 16, top: 2, bottom: 2}
                all = <ChipButton> {}
                waiting = <ChipButton> {}
                running = <ChipButton> {}
                pinned = <ChipButton> {}
            }
        }
    }

    pub OverviewScreen = {{OverviewScreen}} {
        width: Fill, height: Fill
        flow: Down
        show_bg: true, draw_bg: { color: (ARCO_DESK) }
        list = <PortalList> {
            reuse_items: true
            width: Fill, height: Fill
            scroll_bar: { bar_size: 0.0 }
            Head = <OverviewHead> {}
            Status = <StatusRow> {}
            Section = <GroupHeading> {}
            Row = <SwipeChatRow> {}
            All = <LinkRow> {
                margin: {top: 18}
                icon_box = { link_icon = { draw_icon: { svg_file: dep("crate://self/resources/icons/chat.svg") } } }
            }
            Archived = <LinkRow> {}
            Note = <PageNote> {}
            Tail = <View> { width: Fill, height: 116 }
        }
    }
}

#[derive(Live, LiveHook, Widget)]
pub struct OverviewScreen {
    #[deref]
    view: View,
    /// What each drawn row stands for, by row.
    #[rust]
    rows: HashMap<usize, Target>,
    #[rust]
    host: String,
    /// The session's revision, the language, the filter and the minute the lines were built at.
    #[rust]
    built: Option<(u64, bool, ChatFilter, i64)>,
    #[rust]
    lines: Vec<Line>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Target {
    Thread(String),
    All,
    Archived,
}

/// One line of the page.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Line {
    Head,
    /// Why the computer cannot be reached.
    Status,
    Section(String, Option<usize>),
    /// Index into `Session::active`.
    Active(usize),
    /// Index into `Session::recent`.
    Recent(usize),
    All,
    Archived,
    Note(&'static str, &'static str),
    Tail,
}

impl Line {
    fn is_chat(&self) -> bool {
        matches!(self, Line::Active(_) | Line::Recent(_))
    }

    fn is_link(&self) -> bool {
        matches!(self, Line::All | Line::Archived)
    }
}

/// The conversations `filter` keeps, each once: a running or waiting one from `active`, which
/// the host keeps current, the others from `recent`.
fn lines(session: &Session, filter: ChatFilter, now: i64, offset: i64) -> Vec<Line> {
    let mut lines = vec![Line::Head];
    if session.link() != &Link::Ready {
        lines.push(Line::Status);
    }
    let start = lines.len();
    for (kind, status, title) in [
        (
            ChatFilter::Waiting,
            ThreadStatus::AwaitingInput,
            tr!("等你处理", "Needs you"),
        ),
        (
            ChatFilter::Running,
            ThreadStatus::Running,
            tr!("运行中", "Running"),
        ),
    ] {
        if filter != ChatFilter::All && filter != kind {
            continue;
        }
        let found: Vec<Line> = indexes(&session.active, |thread| thread.status == status)
            .map(Line::Active)
            .collect();
        if !found.is_empty() {
            lines.push(Line::Section(title.to_owned(), Some(found.len())));
            lines.extend(found);
        }
    }
    if matches!(filter, ChatFilter::All | ChatFilter::Pinned) {
        let active: HashSet<&str> = session
            .active
            .iter()
            .map(|thread| thread.id.as_str())
            .collect();
        let mut order: Vec<usize> = indexes(&session.recent, |thread| {
            if filter == ChatFilter::Pinned {
                thread.pinned
            } else {
                !active.contains(thread.id.as_str())
            }
        })
        .collect();
        // The pinned ones come first, both kinds stay newest first.
        order.sort_by_key(|&index| !session.recent[index].pinned);
        let mut group = None;
        for index in order {
            let next = Group::of(&session.recent[index], now, offset);
            if group.as_ref() != Some(&next) {
                lines.push(Line::Section(next.title(now, offset), None));
                group = Some(next);
            }
            lines.push(Line::Recent(index));
        }
    }
    if lines.len() == start {
        let (title, text) = match filter {
            ChatFilter::All => (
                tr!("还没有会话", "No conversations yet"),
                tr!(
                    "点右下角的按钮，让电脑上的智能体开始工作。",
                    "Tap the button below to put an agent to work on the computer."
                ),
            ),
            ChatFilter::Waiting => (
                tr!("没有等你处理的会话", "Nothing needs you"),
                tr!(
                    "智能体需要确认或回答时，会出现在这里。",
                    "Requests and questions from agents show up here."
                ),
            ),
            ChatFilter::Running => (
                tr!("没有运行中的会话", "Nothing is running"),
                tr!(
                    "开始一个会话后，可以在这里看进度。",
                    "Start a conversation to follow it here."
                ),
            ),
            ChatFilter::Pinned => (
                tr!("没有置顶的会话", "Nothing is pinned"),
                tr!(
                    "长按一个会话可以把它置顶。",
                    "Hold a conversation to pin it."
                ),
            ),
        };
        lines.push(Line::Note(title, text));
    }
    if filter == ChatFilter::All {
        lines.extend([Line::All, Line::Archived]);
    }
    lines.push(Line::Tail);
    lines
}

fn indexes(
    threads: &[ThreadSummary],
    keep: impl Fn(&ThreadSummary) -> bool,
) -> impl Iterator<Item = usize> {
    threads
        .iter()
        .enumerate()
        .filter(move |(_, thread)| keep(thread))
        .map(|(index, _)| index)
}

const CHIPS: [(&[LiveId], ChatFilter); 4] = [
    (ids!(all), ChatFilter::All),
    (ids!(waiting), ChatFilter::Waiting),
    (ids!(running), ChatFilter::Running),
    (ids!(pinned), ChatFilter::Pinned),
];

impl Widget for OverviewScreen {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        let steady = swipe_row::steady(cx, event);
        self.view
            .handle_event(cx, steady.as_ref().unwrap_or(event), scope);
        let Event::Actions(actions) = event else {
            return;
        };
        let list = self.portal_list(ids!(list));
        let mut intents = Vec::new();
        for (row, item) in list.items_with_actions(actions) {
            if row == 0 {
                for (id, filter) in CHIPS {
                    if item.button(id).clicked(actions) {
                        intents.push(AppAction::Work(WorkAction::FilterChats(filter)));
                    }
                }
            }
        }
        let state = scope.data.get::<AppState>();
        for (row, _) in super::tapped_rows(&list, actions) {
            intents.extend(match self.rows.get(&row) {
                Some(Target::Thread(id)) => Some(tap_action(id, state)),
                Some(Target::All) => Some(AppAction::OpenProject(None)),
                Some(Target::Archived) => Some(AppAction::Work(WorkAction::OpenArchived(None))),
                None => None,
            });
        }
        for (row, _) in super::menu::held_rows(&list, actions) {
            if let Some(Target::Thread(id)) = self.rows.get(&row) {
                intents.push(hold_action(id, state));
            }
        }
        for (row, action) in swipe_row::chosen(&list, actions) {
            if let Some(Target::Thread(id)) = self.rows.get(&row) {
                intents.extend(swipe_action(id, action, state));
            }
        }
        for intent in intents {
            cx.widget_action(self.widget_uid(), &scope.path, intent);
        }
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        let list_uid = self.portal_list(ids!(list)).widget_uid();
        while let Some(widget) = self.view.draw_walk(cx, scope, walk).step() {
            if widget.widget_uid() != list_uid {
                continue;
            }
            let Some(state) = scope.data.get::<AppState>() else {
                continue;
            };
            let Some(active) = &state.active else {
                continue;
            };
            let session = &active.session;
            let filter = state.work.chat_filter;
            if self.host != active.record.id || self.built.is_none_or(|built| built.2 != filter) {
                self.host.clone_from(&active.record.id);
                self.built = None;
                widget.as_portal_list().set_first_id_and_scroll(0, 0.);
            }
            let now = now_ms();
            let built = (
                session.revision(),
                arco_mobile_core::i18n::is_english(),
                filter,
                now / 60_000,
            );
            if self.built != Some(built) {
                self.lines = lines(session, filter, now, local_offset_ms(now));
                self.built = Some(built);
            }
            let lines = &self.lines;
            let list = widget.as_portal_list();
            super::keep_in_range(&list, lines.len());
            let Some(mut list) = list.borrow_mut() else {
                continue;
            };
            self.rows.clear();
            list.set_item_range(cx, 0, lines.len());
            while let Some(index) = list.next_visible_item(cx) {
                let Some(line) = lines.get(index) else {
                    continue;
                };
                let row = match line {
                    Line::Head => {
                        let row = list.item(cx, index, live_id!(Head));
                        fill_head(cx, &row, session, filter);
                        row
                    }
                    Line::Status => {
                        let row = list.item(cx, index, live_id!(Status));
                        super::projects::fill_status(cx, &row, state, session);
                        row
                    }
                    Line::Section(title, count) => {
                        let row = list.item(cx, index, live_id!(Section));
                        fill_section(cx, &row, title, *count);
                        row
                    }
                    Line::Active(position) | Line::Recent(position) => {
                        let source = match line {
                            Line::Active(_) => &session.active,
                            _ => &session.recent,
                        };
                        let row = list.item(cx, index, live_id!(Row));
                        if let Some(thread) = source.get(*position) {
                            let (first, last) = super::run_ends(lines, index, Line::is_chat);
                            style::place_in_group(cx, &row, first, last);
                            fill_chat_row(cx, &row, thread, true);
                            show_pick(cx, &row, &thread.id, state);
                            bind_swipe(cx, &row, thread, state);
                            self.rows.insert(index, Target::Thread(thread.id.clone()));
                        }
                        row
                    }
                    Line::All | Line::Archived => {
                        let (template, target, title) = if *line == Line::All {
                            (
                                live_id!(All),
                                Target::All,
                                tr!("全部会话", "All conversations"),
                            )
                        } else {
                            (
                                live_id!(Archived),
                                Target::Archived,
                                tr!("已归档会话", "Archived conversations"),
                            )
                        };
                        let row = list.item(cx, index, template);
                        let (first, last) = super::run_ends(lines, index, Line::is_link);
                        style::place_in_group(cx, &row, first, last);
                        set_label(cx, &row.label(ids!(text)), title);
                        self.rows.insert(index, target);
                        row
                    }
                    Line::Note(title, text) => {
                        let row = list.item(cx, index, live_id!(Note));
                        set_label(cx, &row.label(ids!(title)), title);
                        set_label(cx, &row.label(ids!(text)), text);
                        row
                    }
                    Line::Tail => list.item(cx, index, live_id!(Tail)),
                };
                row.draw_all(cx, &mut Scope::empty());
            }
        }
        DrawStep::done()
    }
}

fn fill_head(cx: &mut Cx2d, row: &WidgetRef, session: &Session, filter: ChatFilter) {
    set_label(cx, &row.label(ids!(heading)), tr!("会话", "Chats"));
    let count = |status| {
        session
            .active
            .iter()
            .filter(|thread| thread.status == status)
            .count()
    };
    let with_count = |name: &str, count: usize| match count {
        0 => name.to_owned(),
        count => format!("{name} {count}"),
    };
    for (id, kind) in CHIPS {
        let text = match kind {
            ChatFilter::All => tr!("全部", "All").to_owned(),
            ChatFilter::Waiting => with_count(
                tr!("等你处理", "Needs you"),
                count(ThreadStatus::AwaitingInput),
            ),
            ChatFilter::Running => {
                with_count(tr!("运行中", "Running"), count(ThreadStatus::Running))
            }
            ChatFilter::Pinned => tr!("置顶", "Pinned").to_owned(),
        };
        let chip = row.button(id);
        style::set_button(cx, &chip, &text);
        style::choose_chip(cx, &chip, kind == filter);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn thread(id: &str, status: &str, updated_at: i64, pinned: bool) -> ThreadSummary {
        serde_json::from_value(serde_json::json!({
            "id":id,"title":id,"agentId":"codex","nativeId":id,"updatedAt":updated_at,
            "source":"arco","status":status,"live":true,"resumable":true,
            "childCount":0,"archived":false,"pinned":pinned,"internal":false
        }))
        .unwrap()
    }

    /// 2026-12-16 12:00 UTC.
    const NOW: i64 = 1_797_422_400_000;

    fn session() -> Session {
        let mut session = Session::new("phone");
        session.active = vec![
            thread("running", "running", NOW, false),
            thread("waiting", "awaiting_input", NOW, false),
        ];
        session.recent = vec![
            thread("waiting", "idle", NOW, false),
            thread("today", "idle", NOW - 1, true),
            thread("running", "running", NOW, false),
            thread("yesterday", "idle", NOW - 30 * 3_600_000, false),
        ];
        session
    }

    #[test]
    fn active_conversations_appear_once_above_the_pinned_ones_and_the_others_by_day() {
        let mut session = session();
        session
            .recent
            .push(thread("pinned", "idle", NOW - 90 * 86_400_000, true));
        let lines = lines(&session, ChatFilter::All, NOW, 0);
        let chats: Vec<_> = lines
            .iter()
            .filter(|line| line.is_chat())
            .cloned()
            .collect();
        assert_eq!(
            chats,
            [
                Line::Active(1),
                Line::Active(0),
                Line::Recent(1),
                Line::Recent(4),
                Line::Recent(3)
            ]
        );
        let titles: Vec<_> = lines
            .iter()
            .filter_map(|line| match line {
                Line::Section(title, _) => Some(title.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(titles, ["等你处理", "运行中", "已置顶", "昨天"]);
        assert_eq!(
            lines[lines.len() - 3..],
            [Line::All, Line::Archived, Line::Tail]
        );
    }

    #[test]
    fn a_filter_keeps_only_its_kind_and_says_when_there_is_none() {
        let chats = |session: &Session, filter| -> Vec<Line> {
            lines(session, filter, NOW, 0)
                .into_iter()
                .filter(Line::is_chat)
                .collect()
        };
        assert_eq!(chats(&session(), ChatFilter::Waiting), [Line::Active(1)]);
        assert_eq!(chats(&session(), ChatFilter::Running), [Line::Active(0)]);
        assert_eq!(chats(&session(), ChatFilter::Pinned), [Line::Recent(1)]);
        let empty = lines(&Session::new("phone"), ChatFilter::Waiting, NOW, 0);
        assert!(matches!(empty[2], Line::Note(title, _) if title.contains("等你处理")));
        assert!(!empty.iter().any(Line::is_link));
    }
}
