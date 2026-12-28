//! Searching the computer's conversations: the field takes the keyboard,
//! the host searches titles and messages a moment after the typing stops, and each hit shows
//! its title, the matching words in context and its project. A search opened on a project's
//! page keeps to that project until widened. A tap opens the conversation, a long press its
//! menu.

use std::collections::HashMap;

use arco_mobile_core::{
    proto::rpc::SearchHit,
    tr, trf,
    workbench::{Run, snippet_runs},
};
use makepad_widgets::*;

use crate::{
    kit::agent_mark::AgentMarkWidgetRefExt,
    screens::menu,
    state::{AppAction, AppState, Screen},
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
    use crate::screens::threads::*;

    // A hit: its title and time, the matching words in context, and where it is.
    HitRow = <TapGroupRow> {
        padding: {left: 14, right: 14, top: 11, bottom: 12}
        align: {y: 0.0}
        draw_bg: { inset: 64.0 }
        mark = <AgentMark> { margin: {top: 1} }
        <View> {
            width: Fill, height: Fit
            flow: Down, spacing: 2
            <View> {
                width: Fill, height: Fit
                spacing: 8
                align: {y: 0.5}
                title = <LineText> { draw_text: { text_style: <ArcoStrong> { font_size: (ARCO_SIZE_BODY) } } }
                archived = <View> {
                    width: Fit, height: Fit
                    <Tag> {}
                }
                when = <Label> {
                    padding: 0
                    draw_text: { color: (ARCO_MUTED), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_FACTS) } }
                }
            }
            snippet = <View> {
                width: Fill, height: Fit
                before_box = <View> {
                    width: Fit, height: Fit
                    before = <Label> {
                        padding: 0
                        flow: Right, draw_text: { color: (ARCO_TEXT2), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_SUB) } }
                    }
                }
                marked = <Label> {
                    padding: 0
                    flow: Right, draw_text: { color: (ARCO_PRIMARY), text_style: <ArcoStrong> { font_size: (ARCO_SIZE_SUB) } }
                }
                after = <LineText> { draw_text: { color: (ARCO_TEXT2), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_SUB) } } }
            }
            place = <View> {
                width: Fill, height: Fit
                text = <LineText> { draw_text: { color: (ARCO_MUTED), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_FACTS) } } }
            }
        }
    }

    pub SearchScreen = {{SearchScreen}} {
        width: Fill, height: Fill
        flow: Down
        show_bg: true, draw_bg: { color: (ARCO_DESK) }
        <View> {
            width: Fill, height: Fit
            flow: Down, spacing: 10
            padding: {left: 16, right: 16, top: 4, bottom: 8}
            // The field with its magnifier.
            <SmoothView> {
                width: Fill, height: Fit
                align: {y: 0.5}
                padding: {left: 12}
                draw_bg: { color: (ARCO_FILL), corner: (ARCO_CORNER_FIELD) }
                <Symbol> {
                    icon_walk: { width: 20, height: 20 }
                    draw_icon: { svg_file: dep("crate://self/resources/icons/search.svg") }
                }
                field = <Field> {
                    padding: {left: 8, right: 12, top: 10, bottom: 10}
                    draw_bg: { fill_color: #00000000 }
                }
            }
            scope = <View> {
                visible: false
                width: Fill, height: Fit
                padding: {left: 4}
                spacing: 8
                align: {y: 0.5}
                scope_label = <LineText> { draw_text: { color: (ARCO_TEXT2), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_SUB) } } }
                widen = <ChipButton> {}
            }
            status = <View> {
                width: Fill, height: Fit
                padding: {left: 16, right: 16, top: 2}
                text = <MutedText> { width: Fill }
            }
        }
        list = <PortalList> {
            width: Fill, height: Fill
            reuse_items: true
            scroll_bar: { bar_size: 0.0 }
            Hit = <HitRow> {}
            Tail = <View> { width: Fill, height: 32 }
        }
    }
}

/// How long typing pauses before the host searches.
const SEARCH_DELAY: f64 = 0.25;

#[derive(Live, LiveHook, Widget)]
pub struct SearchScreen {
    #[deref]
    view: View,
    /// The conversation each row showed when it was drawn.
    #[rust]
    drawn: HashMap<usize, String>,
    #[rust]
    timer: Timer,
    /// Typed text waiting for the pause.
    #[rust]
    typed: Option<String>,
    /// The opening of the search whose field already took the keyboard.
    #[rust]
    focused: u64,
    /// The field was cleared for a new opening and takes the keyboard once it is drawn.
    #[rust]
    focus_pending: bool,
}

impl Widget for SearchScreen {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        self.view.handle_event(cx, event, scope);
        let uid = self.widget_uid();
        // Makepad delivers timer events to hidden screens too: typing on a search that left the
        // screen, or on an earlier opening of it, never searches.
        let open = scope
            .data
            .get::<AppState>()
            .is_some_and(|state| is_open(state, self.focused));
        if !open && (self.typed.is_some() || !self.timer.is_empty()) {
            cx.stop_timer(self.timer);
            self.timer = Timer::default();
            self.typed = None;
        }
        if self.timer.is_event(event).is_some() {
            self.timer = Timer::default();
            if let Some(text) = self.typed.take() {
                cx.widget_action(uid, &scope.path, AppAction::Work(WorkAction::Search(text)));
            }
        }
        let Event::Actions(actions) = event else {
            return;
        };
        if let Some(text) = self.text_input(ids!(field)).changed(actions) {
            cx.stop_timer(self.timer);
            if text.trim().is_empty() {
                // Clearing answers at once and stops the search on the host.
                self.timer = Timer::default();
                self.typed = None;
                cx.widget_action(uid, &scope.path, AppAction::Work(WorkAction::Search(text)));
            } else {
                self.typed = Some(text);
                self.timer = cx.start_timeout(SEARCH_DELAY);
            }
        }
        if self.button(ids!(widen)).clicked(actions) {
            cx.widget_action(
                uid,
                &scope.path,
                AppAction::Work(WorkAction::SearchProject(None)),
            );
        }
        let list = self.portal_list(ids!(list));
        let mut intents = Vec::new();
        for (row, _) in super::tapped_rows(&list, actions) {
            if let Some(thread_id) = self.drawn.get(&row) {
                intents.push(AppAction::OpenThread(thread_id.clone()));
            }
        }
        for (row, _) in menu::held_rows(&list, actions) {
            if let Some(thread_id) = self.drawn.get(&row) {
                intents.push(AppAction::Work(WorkAction::ThreadMenu(thread_id.clone())));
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
        let list_uid = self.portal_list(ids!(list)).widget_uid();
        while let Some(widget) = self.view.draw_walk(cx, scope, walk).step() {
            if widget.widget_uid() != list_uid {
                continue;
            }
            let Some(session) = scope.data.get::<AppState>().and_then(AppState::session) else {
                continue;
            };
            let hits: Vec<&SearchHit> = session.workbench.search.shown().collect();
            let list = widget.as_portal_list();
            super::keep_in_range(&list, hits.len() + 1);
            let Some(mut list) = list.borrow_mut() else {
                continue;
            };
            let width = cx.turtle().inner_rect().size.x;
            self.drawn.clear();
            list.set_item_range(cx, 0, hits.len() + 1);
            while let Some(index) = list.next_visible_item(cx) {
                let Some(hit) = hits.get(index) else {
                    let tail = list.item(cx, index, live_id!(Tail));
                    tail.draw_all(cx, &mut Scope::empty());
                    continue;
                };
                let row = list.item(cx, index, live_id!(Hit));
                style::place_in_group(cx, &row, index == 0, index + 1 == hits.len());
                fill_hit(cx, &row, hit, width);
                self.drawn.insert(index, hit.thread.id.clone());
                row.draw_all(cx, &mut Scope::empty());
            }
        }
        // Only a field drawn in this frame can take the keyboard.
        if std::mem::take(&mut self.focus_pending) {
            self.text_input(ids!(field)).set_key_focus(cx);
        }
        DrawStep::done()
    }
}

/// Whether the search screen is on screen and still in its opening number `opening`, the one
/// the typed text belongs to.
pub fn is_open(state: &AppState, opening: u64) -> bool {
    state.screen == Screen::Search && state.work.search_opened == opening
}

impl SearchScreen {
    fn fill(&mut self, cx: &mut Cx2d, state: &AppState) {
        let field = self.text_input(ids!(field));
        style::set_placeholder(
            cx,
            &field,
            tr!("搜索会话标题和消息", "Search titles and messages"),
        );
        if self.focused != state.work.search_opened {
            self.focused = state.work.search_opened;
            self.typed = None;
            field.set_text(cx, "");
            self.portal_list(ids!(list)).set_first_id_and_scroll(0, 0.0);
            self.focus_pending = true;
        }
        let Some(session) = state.session() else {
            return;
        };
        let search = &session.workbench.search;
        let project = search.project.as_deref().map(|path| {
            session
                .projects
                .iter()
                .find(|project| project.path == path)
                .map_or_else(
                    || crate::app::project_name(path).to_owned(),
                    |p| p.name.clone(),
                )
        });
        self.view(ids!(scope)).set_visible(cx, project.is_some());
        if let Some(name) = &project {
            set_label(
                cx,
                &self.label(ids!(scope_label)),
                &trf!("只在“{name}”中搜索", "Only in \"{name}\""),
            );
            style::set_button(cx, &self.button(ids!(widen)), tr!("搜索全部", "Search all"));
        }
        let shown = search.shown().count();
        let text = if search.query.is_empty() {
            tr!(
                "输入关键词，搜索这台电脑上的会话。中文按字查找，英文按词的开头查找。",
                "Type to search this computer's conversations. Words match from their start; Chinese matches anywhere."
            )
            .to_owned()
        } else if let Some(error) = &search.error {
            error.clone()
        } else if search.loading {
            tr!("正在搜索…", "Searching…").to_owned()
        } else if shown == 0 && project.is_some() {
            trf!(
                "这个项目里没有找到“{}”。可以搜索全部项目。",
                "Nothing in this project matches \"{}\". Try every project.",
                search.query
            )
        } else if shown == 0 {
            trf!("没有找到“{}”。", "Nothing matches \"{}\".", search.query)
        } else if shown == 1 {
            tr!("1 个会话", "1 conversation").to_owned()
        } else {
            trf!("{shown} 个会话", "{shown} conversations")
        };
        set_label(cx, &self.label(ids!(status.text)), &text);
    }
}

fn fill_hit(cx: &mut Cx2d, row: &WidgetRef, hit: &SearchHit, width: f64) {
    let thread = &hit.thread;
    let title = text::flat(&thread.title);
    set_label(
        cx,
        &row.label(ids!(title)),
        if title.is_empty() {
            tr!("未命名会话", "Untitled")
        } else {
            &title
        },
    );
    row.agent_mark(ids!(mark)).set(cx, &thread.agent_id);
    row.view(ids!(archived)).set_visible(cx, thread.archived);
    if thread.archived {
        set_label(
            cx,
            &row.label(ids!(archived.text)),
            tr!("已归档", "Archived"),
        );
    }
    set_label(
        cx,
        &row.label(ids!(when)),
        &super::short_ago(thread.updated_at),
    );
    // A hit on the title alone has no message to quote: its snippet is the title again.
    let runs = if hit.item_id.is_some() {
        snippet_runs(&hit.snippet)
    } else {
        Vec::new()
    };
    let (before, marked, after) = snippet_line(&runs, text::columns(width - 110.0, 10.5));
    row.view(ids!(snippet)).set_visible(
        cx,
        !(before.is_empty() && marked.is_empty() && after.is_empty()),
    );
    row.view(ids!(before_box))
        .set_visible(cx, !before.is_empty());
    set_label(cx, &row.label(ids!(before)), &before);
    set_label(cx, &row.label(ids!(marked)), &marked);
    set_label(cx, &row.label(ids!(after)), &after);
    let place = thread
        .cwd
        .as_deref()
        .map(crate::app::project_name)
        .unwrap_or_default();
    row.view(ids!(place)).set_visible(cx, !place.is_empty());
    set_label(cx, &row.label(ids!(place.text)), place);
}

/// A snippet as one line of at most `columns`: a little of the text before the first match,
/// the match, and as much of the rest as fits. White space reads as single spaces.
pub fn snippet_line(runs: &[Run], columns: usize) -> (String, String, String) {
    let flat = |runs: &[Run]| runs.iter().map(|run| run.text.as_str()).collect::<String>();
    let Some(first) = runs.iter().position(|run| run.marked) else {
        return (
            text::one_line(&flat(runs), columns),
            String::new(),
            String::new(),
        );
    };
    let marked = text::one_line(&runs[first].text, columns.max(4) / 2);
    let left = columns.saturating_sub(width(&marked));
    let before = tail(&flat(&runs[..first]), left / 3);
    let after = text::one_line(
        &flat(&runs[first + 1..]),
        left.saturating_sub(width(&before)),
    );
    // A space at either edge of the match would be lost between labels; keep one.
    let before = if runs[..first]
        .last()
        .is_some_and(|run| run.text.ends_with(char::is_whitespace))
        && !before.is_empty()
    {
        format!("{before} ")
    } else {
        before
    };
    let after = if runs
        .get(first + 1)
        .is_some_and(|run| run.text.starts_with(char::is_whitespace))
        && !after.is_empty()
    {
        format!(" {after}")
    } else {
        after
    };
    (before, marked, after)
}

/// Columns of `text`; a Chinese character counts two.
fn width(text: &str) -> usize {
    text.chars()
        .map(|ch| if ch.is_ascii() { 1 } else { 2 })
        .sum()
}

/// The end of `text` in at most `columns`, starting with "…" when cut.
fn tail(text: &str, columns: usize) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if width(&text) <= columns {
        return text;
    }
    let mut kept = Vec::new();
    let mut used = 1;
    for ch in text.chars().rev() {
        let cost = if ch.is_ascii() { 1 } else { 2 };
        if used + cost > columns {
            break;
        }
        used += cost;
        kept.push(ch);
    }
    if kept.is_empty() {
        return String::new();
    }
    let rest: String = kept.into_iter().rev().collect();
    format!("…{}", rest.trim_start())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_snippet_line_keeps_the_match_with_a_little_context() {
        let runs = snippet_runs("first we looked at the <mark>parser</mark> and then fixed it");
        let (before, marked, after) = snippet_line(&runs, 40);
        assert_eq!(marked, "parser");
        assert!(
            before.starts_with('…') && before.ends_with("the "),
            "{before}"
        );
        assert!(width(&before) + width(&marked) + width(&after) <= 42);
        assert!(after.starts_with(" and"), "{after}");

        let (before, marked, after) = snippet_line(&snippet_runs("修复<mark>登录</mark>问题"), 40);
        assert_eq!(
            (before.as_str(), marked.as_str(), after.as_str()),
            ("修复", "登录", "问题")
        );

        let (before, marked, after) = snippet_line(&snippet_runs("no marks\nhere"), 40);
        assert_eq!(
            (before.as_str(), marked.as_str(), after.as_str()),
            ("no marks here", "", "")
        );
    }

    #[test]
    fn tails_end_with_the_text_closest_to_the_match() {
        assert_eq!(tail("abc", 10), "abc");
        assert_eq!(tail("one two three", 7), "…three");
        assert_eq!(tail("一二三四五", 5), "…四五");
        assert_eq!(tail("abc", 0), "");
    }
}
