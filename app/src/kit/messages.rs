// Copyright the Moly Kit authors. Licensed under the Apache License, Version 2.0; see
// apps/arco-mobile/LICENSES/Apache-2.0.txt and apps/arco-mobile/NOTICE.
//
// Adapted from Moly Kit v0.2.4 `widgets/messages.rs`. Changes for Arco: rows come from the open
// Arco timeline (read in place through `Scope`, never copied); the filler and end-of-chat marker
// trick is replaced by PortalList's `auto_tail`; older pages load at the top with the viewport
// kept on the same item; line actions become Arco app actions bound to the item each row showed
// when it was drawn; request buttons take Kettu's emphasis and the relay's answer state. The
// jump-to-bottom button and the code copy handling are kept.

use std::collections::HashMap;

use arco_mobile_core::{
    proto::{InteractionRequest, ItemKind, RequestBody, RequestResolution, ThreadStatus},
    session::{Answerable, OpenThread, Session},
    tr, trf,
};
use makepad_code_editor::code_view::CodeViewWidgetRefExt;
use makepad_widgets::*;

use crate::{
    kit::{chat_line::ChatLineAction, message_loading::MessageLoadingWidgetRefExt},
    render,
    state::{AppAction, AppState, Picker},
};

/// Choice buttons a request line has room for. With more choices the last one opens them all.
const REQUEST_BUTTONS: usize = 4;

/// What one row showed when it was last drawn. A tap acts on that, never on whatever sits at the
/// same position after an older page or a new snapshot moved the rows.
#[derive(Debug, Clone)]
struct DrawnRow {
    item_id: String,
    /// The action of each choice button of a pending request, in button order.
    choices: Vec<AppAction>,
}

live_design! {
    use link::theme::*;
    use link::widgets::*;
    use link::moly_kit_theme::*;
    use link::shaders::*;

    use crate::kit::chat_line::*;

    pub Messages = {{Messages}} {
        width: Fill, height: Fill
        flow: Overlay,

        list = <PortalList> {
            width: Fill, height: Fill
            auto_tail: true
            capture_overload: true
            scroll_bar: {
                bar_size: 0.0,
            }
            OlderLine = <OlderLine> {}
            UserLine = <UserLine> {}
            AgentLine = <AgentLine> {}
            ReasoningLine = <ReasoningLine> {}
            ToolLine = <ToolLine> {}
            PlanLine = <PlanLine> {}
            RequestLine = <RequestLine> {}
            NoticeLine = <NoticeLine> {}
            TurnLine = <TurnLine> {}
            LoadingLine = <LoadingLine> {}
            Empty = <View> { height: 0 }
        }
        <View> {
            width: Fill, height: Fill
            align: {x: 1.0, y: 1.0},
            padding: {right: 12, bottom: 8}
            jump_to_bottom = <Button> {
                width: 36,
                height: 36,
                text: "",
                margin: {left: 2, right: 2, top: 2, bottom: 10},
                icon_walk: {
                    width: 16, height: 16
                    margin: {left: 4.5, top: 6.5},
                }
                draw_icon: {
                    svg_file: dep("crate://self/resources/kit/jump_to_bottom.svg")
                    color: #1C1B1F,
                    color_hover: #x0
                }
                draw_bg: {
                    fn pixel(self) -> vec4 {
                        let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                        let center = self.rect_size * 0.5;
                        let radius = min(self.rect_size.x, self.rect_size.y) * 0.5;

                        sdf.circle(center.x, center.y, radius - 1.0);
                        sdf.fill_keep(#fff);
                        sdf.stroke(#EAECF0, 1.5);

                        return sdf.result
                    }
                }
            }
        }
    }
}

/// The open conversation as a virtual list: only visible lines are laid out.
#[derive(Live, Widget, LiveHook)]
pub struct Messages {
    #[deref]
    deref: View,

    /// Rows above the first item: 1 while older history can load.
    #[rust]
    top_rows: usize,

    /// Items an older page added that the next draw must scroll past.
    #[rust]
    anchor: usize,

    /// The thread and snapshot last drawn, to start a new snapshot at its end.
    #[rust]
    shown: Option<(String, u64)>,

    /// The top was visible while older history exists.
    #[rust]
    want_older: bool,

    #[rust]
    at_end: bool,

    /// Jump to the newest line on the next draw and keep following it.
    #[rust]
    follow: bool,

    /// Rows of the last draw, by list index.
    #[rust]
    drawn: HashMap<usize, DrawnRow>,

    /// The host and thread the last draw showed.
    #[rust]
    drawn_for: Option<(String, String)>,
}

impl Widget for Messages {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        self.deref.handle_event(cx, event, scope);
        let uid = self.widget_uid();
        if std::mem::take(&mut self.want_older) {
            cx.widget_action(uid, &scope.path, AppAction::LoadOlder);
        }
        let Event::Actions(actions) = event else {
            return;
        };
        let list = self.portal_list(ids!(list));
        if self.button(ids!(jump_to_bottom)).clicked(actions) {
            list.set_tail_range(true);
            list.smooth_scroll_to_end(cx, 100.0, None);
            self.redraw(cx);
        }
        // A Markdown message can hold several code blocks; copy the one whose button fired.
        if let Some(action) = actions.widget_action(ids!(copy_code_button))
            && action.widget().as_button().pressed(actions)
        {
            let code = action
                .widget_nth(2)
                .widget(ids!(code_view))
                .as_code_view()
                .text();
            cx.copy_to_clipboard(&code);
            cx.widget_action(uid, &scope.path, AppAction::CopyText(String::new()));
        }
        let mut intents = Vec::new();
        if let Some(state) = scope.data.get::<AppState>() {
            for (index, item) in list.items_with_actions(actions) {
                for action in item.filter_actions(actions) {
                    let line = action.cast::<ChatLineAction>();
                    if let Some(intent) = self.intent(state, index, line) {
                        intents.push(intent);
                    }
                }
            }
        }
        for intent in intents {
            cx.widget_action(uid, &scope.path, intent);
        }
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        let list = self.portal_list(ids!(list));
        let list_uid = list.widget_uid();
        while let Some(widget) = self.deref.draw_walk(cx, scope, walk).step() {
            if widget.widget_uid() == list_uid
                && let Some(state) = scope.data.get::<AppState>()
            {
                self.draw_list(cx, widget.as_portal_list(), state);
                // The button is drawn after the list, so this frame already shows the result.
                self.button(ids!(jump_to_bottom))
                    .set_visible(cx, !self.at_end);
            }
        }
        DrawStep::done()
    }
}

impl Messages {
    /// Keeps the first visible item in place after an older page was added above it.
    pub fn anchor_prepended(&mut self, added: usize) {
        self.anchor += added;
    }

    /// Shows the newest line and follows new output, for example after the user sends.
    pub fn follow_end(&mut self) {
        self.follow = true;
    }

    fn draw_list(&mut self, cx: &mut Cx2d, list_ref: PortalListRef, state: &AppState) {
        self.drawn.clear();
        self.drawn_for = None;
        let Some(active) = state.active.as_ref() else {
            return;
        };
        let Some(thread) = active.session.thread.as_ref() else {
            return;
        };
        let Some(timeline) = thread.timeline.as_ref() else {
            return;
        };
        self.drawn_for = Some((active.record.id.clone(), thread.id.clone()));
        let items = timeline.items();
        let top_rows = usize::from(timeline.has_more());
        let working = thread
            .summary
            .as_ref()
            .is_some_and(|summary| summary.status == ThreadStatus::Running);
        let streaming = items.back().is_some_and(|item| {
            matches!(
                &item.kind,
                ItemKind::AgentMessage {
                    streaming: true,
                    ..
                } | ItemKind::Reasoning {
                    streaming: true,
                    ..
                }
            )
        });
        let bottom_rows = usize::from(working && !streaming);
        let count = top_rows + items.len() + bottom_rows;

        let snapshot = (thread.id.clone(), timeline.snapshot_seq());
        if self.shown.as_ref() != Some(&snapshot) {
            let first_open = self.shown.as_ref().map(|(id, _)| id) != Some(&thread.id);
            self.shown = Some(snapshot);
            if first_open {
                self.anchor = 0;
                list_ref.set_first_id_and_scroll(count.saturating_sub(1), 0.0);
            }
        }
        if std::mem::take(&mut self.follow) {
            list_ref.set_tail_range(true);
            list_ref.set_first_id_and_scroll(count.saturating_sub(1), 0.0);
            self.anchor = 0;
        }
        if self.anchor > 0 {
            // The rows above the old first item grew by the page, and the "older" row may be gone.
            let first =
                (list_ref.first_id() + self.anchor + top_rows).saturating_sub(self.top_rows);
            let scroll = list_ref.scroll_position();
            list_ref.set_first_id_and_scroll(first, scroll);
            self.anchor = 0;
        }
        self.top_rows = top_rows;
        let mut list = list_ref.borrow_mut().unwrap();
        list.set_item_range(cx, 0, count);

        let mut last_drawn = false;
        while let Some(index) = list.next_visible_item(cx) {
            if index >= count {
                continue;
            }
            last_drawn |= index + 1 == count;
            if index < top_rows {
                let row = list.item(cx, index, live_id!(OlderLine));
                let text = if thread.loading_older {
                    tr!("正在加载更早的消息…", "Loading earlier messages…")
                } else {
                    tr!("向上滑动查看更早的消息", "Scroll up for earlier messages")
                };
                row.label(ids!(text)).set_text(cx, text);
                row.draw_all(cx, &mut Scope::empty());
                if !thread.loading_older && !thread.loading {
                    self.want_older = true;
                }
                continue;
            }
            let Some(item) = items.get(index - top_rows) else {
                let row = list.item(cx, index, live_id!(LoadingLine));
                row.message_loading(ids!(loading)).animate(cx);
                row.draw_all(cx, &mut Scope::empty());
                continue;
            };
            let expanded = state.expanded.contains(&item.id);
            let mut choices = Vec::new();
            let row = match &item.kind {
                ItemKind::UserMessage { content } => {
                    let row = list.item(cx, index, live_id!(UserLine));
                    let (text, files) = render::user_content(content);
                    row.label(ids!(markdown)).set_text(cx, &text);
                    row.view(ids!(files_box)).set_visible(cx, !files.is_empty());
                    row.label(ids!(files)).set_text(cx, &files);
                    row
                }
                ItemKind::AgentMessage { text, streaming } => {
                    let row = list.item(cx, index, live_id!(AgentLine));
                    let meta = if *streaming {
                        tr!("正在输入…", "writing…")
                    } else {
                        ""
                    };
                    row.view(ids!(meta_box)).set_visible(cx, *streaming);
                    row.label(ids!(meta)).set_text(cx, meta);
                    row.label(ids!(markdown)).set_text(cx, text);
                    row
                }
                ItemKind::Reasoning { text, streaming } => {
                    let row = list.item(cx, index, live_id!(ReasoningLine));
                    let summary = if *streaming {
                        tr!("思考中…", "Thinking…")
                    } else {
                        tr!("思考过程", "Thought")
                    };
                    row.label(ids!(summary)).set_text(cx, summary);
                    row.label(ids!(chevron)).set_text(cx, toggle_text(expanded));
                    row.view(ids!(body)).set_visible(cx, expanded);
                    if expanded {
                        row.label(ids!(text)).set_text(cx, text);
                    }
                    row
                }
                ItemKind::ToolCall(call) => {
                    let row = list.item(cx, index, live_id!(ToolLine));
                    row.label(ids!(summary))
                        .set_text(cx, &render::tool_summary(call));
                    row.label(ids!(chevron)).set_text(cx, toggle_text(expanded));
                    row.view(ids!(body)).set_visible(cx, expanded);
                    if expanded {
                        row.label(ids!(text))
                            .set_text(cx, &render::tool_details(call));
                    }
                    row
                }
                ItemKind::Plan { entries } => {
                    let row = list.item(cx, index, live_id!(PlanLine));
                    row.label(ids!(text))
                        .set_text(cx, &render::plan_text(entries));
                    row
                }
                ItemKind::Request(request) => {
                    let row = list.item(cx, index, live_id!(RequestLine));
                    choices = self.fill_request(cx, &row, &active.session, thread, request);
                    row
                }
                ItemKind::Notice { level, text, .. } => {
                    let row = list.item(cx, index, live_id!(NoticeLine));
                    let (r, g, b) = render::notice_color(*level);
                    let color = vec4(r, g, b, 1.0);
                    row.label(ids!(text))
                        .apply_over(cx, live! { draw_text: { color: (color) } });
                    row.label(ids!(text)).set_text(cx, text);
                    row
                }
                ItemKind::TurnEnd {
                    stop_reason,
                    usage,
                    duration_ms,
                } => {
                    let row = list.item(cx, index, live_id!(TurnLine));
                    let tokens = usage
                        .as_ref()
                        .and_then(|usage| Some((usage.input?, usage.output?)));
                    row.label(ids!(text))
                        .set_text(cx, &render::turn_end(*stop_reason, *duration_ms, tokens));
                    row
                }
            };
            self.drawn.insert(
                index,
                DrawnRow {
                    item_id: item.id.clone(),
                    choices,
                },
            );
            row.draw_all(cx, &mut Scope::empty());
        }
        // Like Moly Kit's end-of-chat marker: the last row was laid out, so the end is in view.
        self.at_end = last_drawn || count == 0;
    }

    /// Fills a request line and returns what each of its choice buttons does.
    fn fill_request(
        &self,
        cx: &mut Cx2d,
        row: &WidgetRef,
        session: &Session,
        thread: &OpenThread,
        request: &InteractionRequest,
    ) -> Vec<AppAction> {
        row.label(ids!(title)).set_text(cx, &request.title);
        let detail = request.detail.as_deref().unwrap_or_default();
        row.view(ids!(detail)).set_visible(cx, !detail.is_empty());
        row.label(ids!(detail.text)).set_text(
            cx,
            &render::truncate(detail.to_owned(), render::DETAIL_LIMIT),
        );
        let pending = request.resolution.is_none();
        let busy = thread.responding.contains(&request.request_id);
        // While a reload is on its way the request may already be settled elsewhere; through a
        // relay the host must also list this occurrence before it takes an answer.
        let answerable = session.answerable(&request.request_id);
        let frozen = busy || answerable != Answerable::Yes;
        let buttons = if pending {
            request_buttons(request)
        } else {
            Vec::new()
        };
        let mut first_allow = true;
        for (position, id) in [ids!(opt0), ids!(opt1), ids!(opt2), ids!(opt3)]
            .iter()
            .enumerate()
        {
            let button = row.button(*id);
            match buttons.get(position) {
                Some((label, reject, _)) => {
                    button.set_visible(cx, true);
                    button.set_text(cx, label);
                    // Kettu's order of emphasis: the first allowing choice is soft blue, other
                    // allowing choices are outlined, declining choices are outlined in red.
                    let (base, line, text) = match (*reject, first_allow) {
                        (true, _) => (rgb(0xFFFFFF), rgb(0xE3E1DA), rgb(0xD14343)),
                        (false, true) => (rgb(0xE8EEFD), vec4(0.0, 0.0, 0.0, 0.0), rgb(0x3366E6)),
                        (false, false) => (rgb(0xFFFFFF), rgb(0xE3E1DA), rgb(0x1C1C1A)),
                    };
                    if !*reject {
                        first_allow = false;
                    }
                    let enabled = if frozen { 0.0 } else { 1.0 };
                    button.apply_over(
                        cx,
                        live! {
                            draw_bg: { base: (base), line: (line), enabled: (enabled) }
                            draw_text: { color: (text), color_hover: (text), color_down: (text), color_focus: (text) }
                        },
                    );
                    button.set_enabled(cx, !frozen);
                }
                None => button.set_visible(cx, false),
            }
        }
        let questions = matches!(request.body, RequestBody::Questions { .. });
        for (id, text) in [
            (ids!(answer), tr!("回答问题", "Answer")),
            (ids!(dismiss), tr!("忽略", "Dismiss")),
        ] {
            let button = row.button(id);
            button.set_visible(cx, pending && questions);
            button.set_enabled(cx, !frozen);
            if button.text() != text {
                button.set_text(cx, text);
            }
        }
        row.view(ids!(actions)).set_visible(cx, pending);
        let status = match render::resolution_label(request) {
            Some(label) => label,
            None if busy => tr!("正在发送你的回答…", "Sending your answer…").to_owned(),
            None => match answerable {
                Answerable::Yes => String::new(),
                Answerable::Syncing => {
                    tr!("正在同步会话…", "Updating the conversation…").to_owned()
                }
                Answerable::Uncertain => tr!(
                    "上一次的回答可能已生效，正在等电脑确认。",
                    "An earlier answer may already apply. Waiting for the computer."
                )
                .to_owned(),
                Answerable::OnHost => tr!(
                    "这个请求需要在电脑上处理。",
                    "Handle this request on the computer."
                )
                .to_owned(),
            },
        };
        row.view(ids!(status_box)).set_visible(cx, !status.is_empty());
        row.label(ids!(status)).set_text(cx, &status);
        let name = if pending {
            tr!("等待你处理", "Waiting for you")
        } else {
            tr!("请求", "Request")
        };
        row.label(ids!(name)).set_text(cx, name);
        let (badge, label) = if pending {
            (rgb(0xF2661B), rgb(0xF2661B))
        } else {
            (rgb(0xAFADA6), rgb(0x85837C))
        };
        row.view(ids!(badge))
            .apply_over(cx, live! { draw_bg: { color: (badge) } });
        row.label(ids!(name))
            .apply_over(cx, live! { draw_text: { color: (label) } });
        buttons.into_iter().map(|(_, _, action)| action).collect()
    }

    /// Turns a line action into an app action for the item the row showed when it was drawn.
    /// Nothing happens if the screen moved to another host or thread since.
    fn intent(&self, state: &AppState, index: usize, line: ChatLineAction) -> Option<AppAction> {
        let active = state.active.as_ref()?;
        let thread = active.session.thread.as_ref()?;
        let (host_id, thread_id) = self.drawn_for.as_ref()?;
        if *host_id != active.record.id || *thread_id != thread.id {
            return None;
        }
        let drawn = self.drawn.get(&index)?;
        let item = thread.timeline.as_ref()?.item(&drawn.item_id)?;
        match line {
            ChatLineAction::Copy => render::copy_text(item).map(AppAction::CopyText),
            ChatLineAction::Toggle => Some(AppAction::ToggleItem(item.id.clone())),
            ChatLineAction::Option(position) => drawn.choices.get(position).cloned(),
            ChatLineAction::Answer => match &item.kind {
                ItemKind::Request(request) => {
                    Some(AppAction::OpenQuestions(request.request_id.clone()))
                }
                _ => None,
            },
            ChatLineAction::Dismiss => match &item.kind {
                ItemKind::Request(request) => Some(AppAction::Respond {
                    request_id: request.request_id.clone(),
                    resolution: RequestResolution::Cancelled,
                }),
                _ => None,
            },
            ChatLineAction::None => None,
        }
    }
}

/// The choice buttons of a pending permission request: label, whether it declines, and its
/// action, bound to this request and option ID. Past the buttons' room the last one opens every
/// choice in a sheet.
fn request_buttons(request: &InteractionRequest) -> Vec<(String, bool, AppAction)> {
    let RequestBody::Permission { options } = &request.body else {
        return Vec::new();
    };
    let labels = render::permission_options(request);
    let direct = if options.len() > REQUEST_BUTTONS {
        REQUEST_BUTTONS - 1
    } else {
        options.len()
    };
    let mut buttons: Vec<(String, bool, AppAction)> = options[..direct]
        .iter()
        .zip(labels)
        .map(|(option, (label, reject))| {
            let action = AppAction::Respond {
                request_id: request.request_id.clone(),
                resolution: RequestResolution::Selected {
                    option_id: option.id.clone(),
                },
            };
            (label, reject, action)
        })
        .collect();
    if direct < options.len() {
        buttons.push((
            trf!("全部选项（{}）", "All choices ({})", options.len()),
            false,
            AppAction::OpenPicker(Picker::Request {
                request_id: request.request_id.clone(),
            }),
        ));
    }
    buttons
}

/// What tapping a collapsed or expanded row header does.
fn toggle_text(expanded: bool) -> &'static str {
    if expanded {
        tr!("收起", "Hide")
    } else {
        tr!("展开", "Show")
    }
}

/// `0xRRGGBB` as an opaque color, like Moly Kit's `hex_rgb_color`.
fn rgb(hex: u32) -> Vec4 {
    let channel = |shift: u32| ((hex >> shift) & 0xFF) as f32 / 255.0;
    vec4(channel(16), channel(8), channel(0), 1.0)
}

impl MessagesRef {
    /// See [`Messages::follow_end`].
    pub fn follow_end(&self, cx: &mut Cx) {
        if let Some(mut inner) = self.borrow_mut() {
            inner.follow_end();
            inner.redraw(cx);
        }
    }

    /// See [`Messages::anchor_prepended`].
    pub fn anchor_prepended(&self, added: usize) {
        if let Some(mut inner) = self.borrow_mut() {
            inner.anchor_prepended(added);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arco_mobile_core::proto::{PermissionOption, PermissionOptionKind};

    fn request(choices: usize) -> InteractionRequest {
        InteractionRequest {
            request_id: "req".into(),
            call_id: None,
            title: "Run?".into(),
            detail: None,
            body: RequestBody::Permission {
                options: (0..choices)
                    .map(|index| PermissionOption {
                        id: format!("o{index}"),
                        label: format!("Choice {index}"),
                        kind: if index == choices - 1 {
                            PermissionOptionKind::RejectOnce
                        } else {
                            PermissionOptionKind::AllowOnce
                        },
                    })
                    .collect(),
            },
            resolution: None,
        }
    }

    #[test]
    fn request_buttons_carry_their_request_and_reach_every_choice() {
        let two = request_buttons(&request(2));
        assert_eq!(two.len(), 2);
        assert!(matches!(&two[1].2, AppAction::Respond { request_id, resolution: RequestResolution::Selected { option_id } }
            if request_id == "req" && option_id == "o1"));
        assert!(two[1].1, "the last choice declines");
        // Five choices: three buttons and one that opens all five, so the fifth (here the
        // rejection) is never out of reach.
        let five = request_buttons(&request(5));
        assert_eq!(five.len(), REQUEST_BUTTONS);
        assert_eq!(five[3].0, "全部选项（5）");
        assert!(matches!(&five[3].2, AppAction::OpenPicker(Picker::Request { request_id }) if request_id == "req"));
    }
}
