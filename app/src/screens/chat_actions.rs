//! The conversation's operations besides sending, for the chat screen: the menu a long press on a
//! line opens (copy, fork from here, edit from here, rewind files), the conversation menu behind
//! the title (find, side questions, fork, the parent and sub-conversations), the find bar, the
//! side question panel, the file rewind dialog and the composer's `@` menu.
//!
//! Their state lives in the session's [`ThreadOps`](arco_mobile_core::session::ThreadOps). This
//! module lays it out, like Kettu's conversation sheets, and turns taps into [`ChatAction`]s.

use arco_mobile_core::{
    proto::{ContentBlock, Item, ItemKind},
    session::{Refusal, Rewind, RewindPhase, Session, Suggestion},
    tr, trf,
};
use makepad_widgets::*;

use crate::{
    screens::sheet::SheetRow,
    state::{AppAction, AppState, Confirm, Picker, Screen},
    style,
};

live_design! {
    use link::theme::*;
    use link::shaders::*;
    use link::widgets::*;
    use crate::style::*;
    use crate::kit::message_markdown::*;

    // A borderless one-line input inside a card.
    BareInput = <TextInput> {
        width: Fill, height: Fit
        padding: {left: 2, right: 2, top: 9, bottom: 9}
        is_multiline: false
        draw_bg: { fn pixel(self) -> vec4 { return vec4(0.); } }
        draw_text: {
            color: (ARCO_TEXT)
            color_hover: (ARCO_TEXT)
            color_focus: (ARCO_TEXT)
            color_empty: (ARCO_FAINT)
            color_empty_focus: (ARCO_FAINT)
            text_style: <THEME_FONT_REGULAR> { font_size: 11.0 }
        }
        draw_selection: { color: #CCE0FA, color_hover: #CCE0FA, color_focus: #CCE0FA }
        draw_cursor: { color: (ARCO_PRIMARY) }
    }

    // A tappable row of two lines: what it is, and muted, where or how much.
    TwoLineRow = <View> {
        width: Fill, height: 46
        flow: Down, spacing: 2
        padding: {left: 8, right: 8, top: 6, bottom: 6}
        cursor: Hand
        show_bg: true
        draw_bg: {
            color: #00000000
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.box(0.0, 0.0, self.rect_size.x, self.rect_size.y, 4.0);
                sdf.fill(self.color);
                return sdf.result;
            }
        }
        text = <Label> {
            width: Fill
            padding: 0
            flow: Right, draw_text: { color: (ARCO_TEXT), text_style: <THEME_FONT_REGULAR> { font_size: 10.0 } }
        }
        meta = <Label> {
            width: Fill
            padding: 0
            flow: Right, draw_text: { color: (ARCO_MUTED), text_style: <THEME_FONT_REGULAR> { font_size: 8.5 } }
        }
    }

    // Kettu's find bar: the field with its count and Done, the matches under it.
    pub FindBar = <View> {
        visible: false
        width: Fill, height: Fit
        padding: {left: 12, right: 12, top: 4, bottom: 4}
        <RoundedView> {
            width: Fill, height: Fit
            flow: Down
            padding: {left: 10, right: 4, top: 0, bottom: 2}
            draw_bg: { color: (ARCO_SURFACE), border_radius: 7.0, border_size: 1.0, border_color: (ARCO_BORDER) }
            <View> {
                width: Fill, height: Fit
                flow: Right, spacing: 6
                align: {y: 0.5}
                <Icon> {
                    icon_walk: { width: 14, height: 14 }
                    draw_icon: { svg_file: dep("crate://self/resources/icons/search.svg"), color: (ARCO_FAINT) }
                }
                query = <BareInput> {}
                // How many matches; a tap folds or unfolds their list.
                count = <MiniButton> {
                    draw_text: { color: (ARCO_MUTED), color_hover: (ARCO_MUTED), color_down: (ARCO_MUTED), color_focus: (ARCO_MUTED) }
                }
                close = <MiniButton> {}
            }
            note_box = <View> {
                visible: false
                width: Fill, height: Fit
                padding: {left: 2, right: 8, bottom: 8}
                note = <MutedText> { width: Fill, draw_text: { text_style: { font_size: 9.0 } } }
            }
            results = <PortalList> {
                width: Fill, height: 0
                FindRow = <TwoLineRow> {}
            }
        }
    }

    // The composer's `@` menu: the agent's entries, then project files.
    pub MentionList = <View> {
        visible: false
        width: Fill, height: Fit
        padding: {left: 12, right: 12, top: 4, bottom: 0}
        <RoundedView> {
            width: Fill, height: Fit
            padding: 4
            draw_bg: { color: (ARCO_SURFACE), border_radius: 7.0, border_size: 1.0, border_color: (ARCO_BORDER) }
            list = <PortalList> {
                width: Fill, height: 0
                MentionRow = <TwoLineRow> {}
            }
        }
    }

    // Side questions: a floating card over the conversation, answers above the field.
    pub SidePanel = <View> {
        visible: false
        width: Fill, height: Fill
        flow: Overlay
        scrim = <View> {
            width: Fill, height: Fill
            cursor: Default
            show_bg: true
            draw_bg: { color: #x1F1F1F40 }
        }
        <View> {
            width: Fill, height: Fill
            align: {y: 1.0}
            padding: {left: 10, right: 10, bottom: 10}
            <RoundedView> {
                width: Fill, height: Fit
                flow: Down, spacing: 6
                padding: {left: 14, right: 8, top: 12, bottom: 10}
                draw_bg: { color: (ARCO_SURFACE), border_radius: 9.0, border_size: 1.0, border_color: (ARCO_BORDER) }
                <View> {
                    width: Fill, height: Fit
                    flow: Right, spacing: 2
                    align: {y: 0.5}
                    title = <TitleText> { width: Fill }
                    clear = <MiniButton> {}
                    close = <MiniButton> {}
                }
                hint = <MutedText> { width: Fill, padding: {right: 6}, draw_text: { text_style: { font_size: 9.0 } } }
                list = <PortalList> {
                    width: Fill, height: 0
                    Ask = <View> {
                        width: Fill, height: Fit
                        padding: {top: 10, bottom: 4, right: 6}
                        text = <Label> {
                            width: Fill
                            padding: 0
                            draw_text: { color: (ARCO_TEXT), text_style: <THEME_FONT_BOLD> { font_size: 10.0, line_spacing: 1.4 } }
                        }
                    }
                    Answer = <View> {
                        width: Fill, height: Fit
                        padding: {top: 2, bottom: 4, right: 6}
                        markdown = <MessageMarkdown> { font_size: 10.5 }
                    }
                    Status = <View> {
                        width: Fill, height: Fit
                        padding: {top: 2, bottom: 6, right: 6}
                        text = <Label> {
                            width: Fill
                            padding: 0
                            draw_text: { color: (ARCO_MUTED), text_style: <THEME_FONT_REGULAR> { font_size: 9.5, line_spacing: 1.4 } }
                        }
                    }
                }
                <View> {
                    width: Fill, height: Fit
                    flow: Right, spacing: 8
                    padding: {right: 6, top: 4}
                    align: {y: 0.5}
                    input = <Field> { width: Fill }
                    ask = <ArcoButton> { height: 42, padding: {left: 16, right: 16} }
                }
            }
        }
    }

    // Rewinding files to a message's checkpoint: what would change, then the confirmation.
    pub RewindPanel = <View> {
        visible: false
        width: Fill, height: Fill
        flow: Overlay
        scrim = <View> {
            width: Fill, height: Fill
            cursor: Default
            show_bg: true
            draw_bg: { color: #x1F1F1F66 }
        }
        <View> {
            width: Fill, height: Fill
            align: {x: 0.5, y: 0.5}
            padding: 22
            <Card> {
                padding: 20, spacing: 12
                draw_bg: { border_radius: 10.0 }
                title = <TitleText> { width: Fill }
                body = <ArcoText> { width: Fill, draw_text: { text_style: { font_size: 10.5 } } }
                files_box = <RoundedView> {
                    visible: false
                    width: Fill, height: Fit
                    flow: Down, spacing: 4
                    padding: 10
                    draw_bg: { color: #F5F5F7, border_radius: 5.0 }
                    summary = <SmallText> { width: Fill, draw_text: { color: (ARCO_MUTED) } }
                    files = <Label> {
                        width: Fill
                        padding: 0
                        draw_text: { color: (ARCO_TEXT2), text_style: <ARCO_FONT_CODE> { font_size: 8.5, line_spacing: 1.35 } }
                    }
                }
                <View> {
                    width: Fill, height: Fit
                    spacing: 10
                    cancel = <QuietButton> { width: Fill, height: 46 }
                    confirm_box = <View> {
                        width: Fill, height: Fit
                        confirm = <ArcoButton> { width: Fill, height: 46 }
                    }
                }
            }
        }
    }
}

/// Matches the find bar lists before it scrolls.
const FIND_ROWS: usize = 3;
/// `@` entries the menu lists before it scrolls.
const MENTION_ROWS: usize = 4;
const ROW_HEIGHT: f64 = 46.0;
/// Files the rewind dialog names before it counts the rest.
const REWIND_FILES: usize = 8;

/// What the user asked of the open conversation.
#[derive(Debug, Clone)]
pub enum ChatAction {
    /// Fork the conversation: up to the end of a turn, or all of it.
    Fork(Option<String>),
    /// Ask before taking a user message and everything after it out of the conversation.
    AskEdit(String),
    /// Open the file rewind to a user message.
    Rewind(String),
    ConfirmRewind,
    CloseRewind,
    /// Take a queued message back into the composer.
    EditQueued(String),
    OpenFind,
    CloseFind,
    FindText(String),
    /// Bring a find match into view.
    Jump {
        item_id: String,
        ordinal: u64,
    },
    OpenSide,
    CloseSide,
    AskSide(String),
    ClearSide,
    /// List the conversations the open one started.
    Children,
    /// The `@` word at the composer's caret changed.
    Mention(Option<String>),
}

/// The sheets of the chat screen this module fills.
#[derive(Debug, Clone, PartialEq)]
pub enum ChatSheet {
    /// What one line offers, by item ID.
    Item(String),
    /// The conversation menu behind the title.
    Menu,
    /// The conversations the open one started.
    Children,
}

/// Questions asked before a conversation operation runs.
#[derive(Debug, Clone, PartialEq)]
pub enum ChatConfirm {
    /// Take this user message and everything after it out of the conversation.
    Edit { item_id: String },
}

/// A long press on a line opens its menu.
pub fn item_menu(item_id: &str) -> AppAction {
    AppAction::OpenPicker(Picker::Chat(ChatSheet::Item(item_id.to_owned())))
}

/// A tap on the conversation's title opens the conversation menu.
pub fn conversation_menu() -> AppAction {
    AppAction::OpenPicker(Picker::Chat(ChatSheet::Menu))
}

fn chat(action: ChatAction) -> AppAction {
    AppAction::Chat(action)
}

fn choice(title: &str, detail: &str, action: AppAction) -> SheetRow {
    SheetRow::Choice {
        title: title.to_owned(),
        detail: detail.to_owned(),
        chosen: false,
        danger: false,
        action,
    }
}

/// The title and rows of one of this module's sheets.
pub fn sheet_rows(state: &AppState, sheet: &ChatSheet) -> (String, Vec<SheetRow>) {
    let Some(session) = state.session() else {
        return (String::new(), Vec::new());
    };
    match sheet {
        ChatSheet::Item(item_id) => item_rows(session, item_id),
        ChatSheet::Menu => menu_rows(session),
        ChatSheet::Children => children_rows(session),
    }
}

fn item_rows(session: &Session, item_id: &str) -> (String, Vec<SheetRow>) {
    let Some(thread) = session.thread.as_ref() else {
        return (String::new(), Vec::new());
    };
    let Some(item) = thread
        .timeline
        .as_ref()
        .and_then(|timeline| timeline.item(item_id))
    else {
        return (
            String::new(),
            vec![SheetRow::Note(Refusal::Gone.to_string())],
        );
    };
    let title = match item.kind {
        ItemKind::UserMessage { .. } => tr!("你的消息", "Your message"),
        ItemKind::AgentMessage { .. } => tr!("智能体的回复", "The agent's reply"),
        _ => tr!("这一步", "This step"),
    };
    let actions = session.item_actions(item_id);
    let mut rows = Vec::new();
    if let Some(text) = crate::render::copy_text(item).filter(|text| !text.trim().is_empty()) {
        rows.push(choice(tr!("复制", "Copy"), "", AppAction::CopyText(text)));
    }
    if let Some(turn_id) = actions.fork_turn {
        rows.push(choice(
            tr!("从这里分叉", "Fork from here"),
            tr!(
                "新会话保留到这一轮结束为止的对话。",
                "A new conversation keeps everything up to the end of this turn."
            ),
            chat(ChatAction::Fork(Some(turn_id))),
        ));
    }
    if actions.edit {
        rows.push(choice(
            tr!("从这里编辑", "Edit from here"),
            tr!(
                "这条消息放回输入框，它和之后的轮次移出会话。",
                "The message goes back to the composer; it and every later turn leave the conversation."
            ),
            chat(ChatAction::AskEdit(item_id.to_owned())),
        ));
    }
    if actions.rewind {
        rows.push(choice(
            tr!("恢复文件至此", "Rewind files to here"),
            tr!(
                "文件回到这条消息之前的样子，会话保留。",
                "Files go back to how they were before this message; the conversation stays."
            ),
            chat(ChatAction::Rewind(item_id.to_owned())),
        ));
    }
    let message = matches!(
        item.kind,
        ItemKind::UserMessage { .. } | ItemKind::AgentMessage { .. }
    );
    if message && thread.is_active() {
        rows.push(SheetRow::Note(
            tr!(
                "分叉和编辑要等当前回合结束。",
                "Forking and editing wait for the current turn to end."
            )
            .to_owned(),
        ));
    }
    (title.to_owned(), rows)
}

fn menu_rows(session: &Session) -> (String, Vec<SheetRow>) {
    let Some(summary) = session
        .thread
        .as_ref()
        .and_then(|thread| thread.summary.as_ref())
    else {
        return (String::new(), Vec::new());
    };
    let mut rows = vec![choice(
        tr!("在会话中查找", "Find in the conversation"),
        tr!(
            "也会查找还没加载的更早消息。",
            "Earlier messages that are not loaded yet are searched too."
        ),
        chat(ChatAction::OpenFind),
    )];
    if session.can_ask_side() {
        rows.push(choice(
            tr!("旁问", "Side question"),
            tr!(
                "用这个会话的上下文提问，不写进会话，也不打断当前回合。",
                "Ask with this conversation's context; it stays out of it and the turn goes on."
            ),
            chat(ChatAction::OpenSide),
        ));
    }
    if session.can_fork_whole() {
        rows.push(choice(
            tr!("分叉会话", "Fork the conversation"),
            tr!(
                "在新会话里接着这里的全部内容继续。",
                "Continue from all of it in a new conversation."
            ),
            chat(ChatAction::Fork(None)),
        ));
    }
    if let Some(parent) = &summary.parent {
        rows.push(choice(
            tr!("上级会话", "Parent conversation"),
            tr!(
                "启动了这个会话的会话。",
                "The conversation that started this one."
            ),
            AppAction::OpenThread(parent.thread_id.clone()),
        ));
    }
    if summary.child_count > 0 {
        rows.push(SheetRow::Link {
            title: tr!("子会话", "Sub-conversations").to_owned(),
            value: summary.child_count.to_string(),
            danger: false,
            action: chat(ChatAction::Children),
        });
    }
    // Pin, rename, archive and delete, as the conversation's long press in the lists offers them.
    rows.extend(super::menu::thread_rows(session, summary));
    let title = crate::text::one_line(summary.title.trim(), 30);
    (title, rows)
}

fn children_rows(session: &Session) -> (String, Vec<SheetRow>) {
    let title = tr!("子会话", "Sub-conversations").to_owned();
    let Some(children) = session
        .thread
        .as_ref()
        .and_then(|thread| thread.ops.children.as_ref())
    else {
        return (title, Vec::new());
    };
    let mut rows: Vec<SheetRow> = children
        .threads
        .iter()
        .map(|child| {
            let name = if child.title.trim().is_empty() {
                tr!("未命名会话", "Untitled conversation").to_owned()
            } else {
                crate::text::one_line(child.title.trim(), 34)
            };
            let detail = [
                crate::app::status_text(child.status).to_owned(),
                super::ago(child.updated_at),
            ]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
            choice(&name, &detail, AppAction::OpenThread(child.id.clone()))
        })
        .collect();
    let note = if children.loading {
        Some(tr!("正在加载…", "Loading…").to_owned())
    } else if let Some(error) = &children.error {
        Some(error.clone())
    } else if children.threads.is_empty() {
        Some(tr!("没有子会话。", "No sub-conversations.").to_owned())
    } else {
        None
    };
    rows.extend(note.map(SheetRow::Note));
    (title, rows)
}

/// Carries out a [`ChatAction`] on the open conversation, telling the user why it was refused.
pub fn dispatch(state: &mut AppState, action: ChatAction) {
    if matches!(
        action,
        ChatAction::Fork(_)
            | ChatAction::AskEdit(_)
            | ChatAction::Rewind(_)
            | ChatAction::OpenFind
            | ChatAction::OpenSide
    ) {
        state.picker = None;
    }
    let result = match action {
        ChatAction::AskEdit(item_id) => {
            state.confirm = Some(Confirm::Chat(ChatConfirm::Edit { item_id }));
            None
        }
        ChatAction::Children => {
            state.picker = Some(Picker::Chat(ChatSheet::Children));
            state.session_mut().map(|session| {
                session.show_children();
                Ok(())
            })
        }
        action => state.session_mut().map(|session| run(session, action)),
    };
    if let Some(Err(refusal)) = result {
        state.toast(refusal.to_string(), true);
    }
}

fn run(session: &mut Session, action: ChatAction) -> Result<(), Refusal> {
    match action {
        ChatAction::Fork(turn_id) => return session.fork(turn_id.as_deref()),
        ChatAction::Rewind(item_id) => return session.begin_rewind(&item_id),
        ChatAction::ConfirmRewind => return session.confirm_rewind(),
        ChatAction::EditQueued(queue_id) => return session.edit_queued(&queue_id),
        ChatAction::AskSide(question) => return session.ask_side(&question),
        ChatAction::CloseRewind => session.close_rewind(),
        ChatAction::OpenFind => session.open_find(),
        ChatAction::CloseFind => session.close_find(),
        ChatAction::FindText(query) => session.find_text(&query),
        ChatAction::Jump { item_id, ordinal } => session.jump_to(&item_id, ordinal),
        ChatAction::OpenSide => session.open_side(),
        ChatAction::CloseSide => session.close_side(),
        ChatAction::ClearSide => session.clear_side(),
        ChatAction::Mention(query) => session.mention_query(query.as_deref()),
        ChatAction::AskEdit(_) | ChatAction::Children => {}
    }
    Ok(())
}

pub fn confirm_text(confirm: &ChatConfirm) -> (String, &'static str) {
    match confirm {
        ChatConfirm::Edit { .. } => (
            tr!(
                "从这条消息开始编辑？这条消息会放回输入框，它和之后的所有轮次会移出会话。电脑上的文件改动不会撤销。",
                "Edit from this message? It goes back to the composer, and it and every later turn leave the conversation. File changes on the computer stay."
            )
            .to_owned(),
            tr!("编辑", "Edit"),
        ),
    }
}

pub fn confirmed(state: &mut AppState, confirm: ChatConfirm) {
    let result = match confirm {
        ChatConfirm::Edit { item_id } => state
            .session_mut()
            .map(|session| session.edit_from(&item_id)),
    };
    if let Some(Err(refusal)) = result {
        state.toast(refusal.to_string(), true);
    }
}

/// Moves the chat screen to a fork it asked for. Elsewhere the fork is only announced.
pub fn apply_outcomes(state: &mut AppState) {
    let on_chat = state.screen == Screen::Chat;
    let Some(session) = state.session_mut() else {
        return;
    };
    let Some(forked) = session.take_forked() else {
        return;
    };
    let text = if on_chat {
        session.open_thread(&forked.id);
        if let Some(thread) = session
            .thread
            .as_mut()
            .filter(|thread| thread.id == forked.id && thread.summary.is_none())
        {
            thread.summary = Some(forked.clone());
        }
        state.expanded = Default::default();
        trf!(
            "已打开分叉出的会话“{}”。",
            "Opened the fork \"{}\".",
            forked.title
        )
    } else {
        session.release_thread(&forked.id);
        trf!(
            "已分叉为“{}”，可在会话列表中打开。",
            "Forked as \"{}\". Open it from the conversation list.",
            forked.title
        )
    };
    state.toast(text, false);
}

/// Back closes the topmost panel of the chat screen first. `false` when none was open.
pub fn close_panel(state: &mut AppState) -> bool {
    if state.screen != Screen::Chat {
        return false;
    }
    let Some(session) = state.session_mut() else {
        return false;
    };
    let Some((rewind, side, find)) = session.thread.as_ref().map(|thread| {
        (
            thread.ops.rewind.is_some(),
            thread.ops.side.open,
            thread.ops.find.is_some(),
        )
    }) else {
        return false;
    };
    if rewind {
        session.close_rewind();
    } else if side {
        session.close_side();
    } else if find {
        session.close_find();
    }
    rewind || side || find
}

// --- find --------------------------------------------------------------------------------------

/// One match of the find bar as drawn.
#[derive(Debug, Clone, PartialEq)]
pub struct FindRow {
    pub text: String,
    pub meta: String,
    pub item_id: String,
    pub ordinal: u64,
}

/// The first line of a message's text, for a match row.
fn message_line(item: &Item) -> Option<String> {
    let text = match &item.kind {
        ItemKind::UserMessage { content } => content
            .iter()
            .find_map(|block| match block {
                ContentBlock::Text { text } => Some(text.as_str()),
                _ => None,
            })?
            .to_owned(),
        ItemKind::AgentMessage { text, .. } => text.clone(),
        _ => return None,
    };
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(str::to_owned)
}

/// The find bar's matches, newest first, each with the line it found when that is loaded.
pub fn find_rows(session: &Session, columns: usize) -> Vec<FindRow> {
    let Some(thread) = session.thread.as_ref() else {
        return Vec::new();
    };
    let Some(find) = thread.ops.find.as_ref() else {
        return Vec::new();
    };
    let timeline = thread.timeline.as_ref();
    find.matches
        .iter()
        .rev()
        .map(|found| {
            let item = timeline.and_then(|timeline| timeline.item(&found.item_id));
            let count = found.count;
            // A match on a page that is not loaded is named by its place in the conversation.
            let (text, meta) = match item {
                Some(item) => {
                    let who = match item.kind {
                        ItemKind::UserMessage { .. } => tr!("你", "You"),
                        _ => tr!("智能体", "Agent"),
                    };
                    (
                        message_line(item).unwrap_or_default(),
                        trf!("{who} · {count} 处", "{who} · {count} found"),
                    )
                }
                None => (
                    trf!("第 {} 条消息", "Message {}", found.ordinal),
                    trf!(
                        "较早，点按加载并跳到这里 · {count} 处",
                        "Earlier: tap to load it and go there · {count} found"
                    ),
                ),
            };
            FindRow {
                text: crate::text::one_line(&text, columns),
                meta: crate::text::one_line(&meta, columns + 6),
                item_id: found.item_id.clone(),
                ordinal: found.ordinal,
            }
        })
        .collect()
}

/// Sets up the find bar: its count, a note when nothing matches, the height of the matches.
/// `folded` hides the matches, for example once one was chosen, so the conversation shows.
pub fn fill_find(cx: &mut Cx, bar: &ViewRef, session: &Session, rows: usize, folded: bool) {
    let find = session
        .thread
        .as_ref()
        .and_then(|thread| thread.ops.find.as_ref());
    bar.set_visible(cx, find.is_some());
    let Some(find) = find else {
        return;
    };
    let input = bar.text_input(ids!(query));
    style::set_placeholder(cx, &input, tr!("在会话中查找", "Find in the conversation"));
    if input.text() != find.query {
        input.set_text(cx, &find.query);
    }
    style::set_button(cx, &bar.button(ids!(close)), tr!("完成", "Done"));
    let typed = !find.query.trim().is_empty();
    let found = !find.searching() && typed && find.matched == find.query.trim();
    let count = if find.searching() {
        "…".to_owned()
    } else if found && folded && rows > 0 {
        trf!("展开 {} 条", "Show {}", find.matches.len())
    } else if found {
        trf!("{} 条", "{}", find.matches.len())
    } else {
        String::new()
    };
    let button = bar.button(ids!(count));
    button.set_visible(cx, !count.is_empty());
    style::set_button(cx, &button, &count);
    let note = match &find.error {
        Some(error) => Some(error.clone()),
        None if typed && !find.searching() && find.matches.is_empty() => {
            Some(tr!("没有找到。", "No results.").to_owned())
        }
        None => None,
    };
    bar.view(ids!(note_box)).set_visible(cx, note.is_some());
    style::set_label(
        cx,
        &bar.label(ids!(note)),
        note.as_deref().unwrap_or_default(),
    );
    let shown = if folded { 0 } else { rows.min(FIND_ROWS) };
    let height = ROW_HEIGHT * shown as f64;
    bar.portal_list(ids!(results))
        .apply_over(cx, live! { height: (height) });
}

pub fn draw_find(cx: &mut Cx2d, widget: &WidgetRef, rows: &[FindRow]) {
    let list = widget.as_portal_list();
    let Some(mut list) = list.borrow_mut() else {
        return;
    };
    list.set_item_range(cx, 0, rows.len());
    while let Some(index) = list.next_visible_item(cx) {
        let Some(row) = rows.get(index) else {
            continue;
        };
        let item = list.item(cx, index, live_id!(FindRow));
        style::set_label(cx, &item.label(ids!(text)), &row.text);
        style::set_label(cx, &item.label(ids!(meta)), &row.meta);
        item.draw_all(cx, &mut Scope::empty());
    }
}

// --- @ menu ------------------------------------------------------------------------------------

pub fn fill_mentions(cx: &mut Cx, view: &ViewRef, suggestions: &[Suggestion]) {
    view.set_visible(cx, !suggestions.is_empty());
    let height = ROW_HEIGHT * suggestions.len().min(MENTION_ROWS) as f64;
    view.portal_list(ids!(list))
        .apply_over(cx, live! { height: (height) });
}

pub fn draw_mentions(
    cx: &mut Cx2d,
    widget: &WidgetRef,
    suggestions: &[Suggestion],
    columns: usize,
) {
    let list = widget.as_portal_list();
    let Some(mut list) = list.borrow_mut() else {
        return;
    };
    list.set_item_range(cx, 0, suggestions.len());
    while let Some(index) = list.next_visible_item(cx) {
        let Some(suggestion) = suggestions.get(index) else {
            continue;
        };
        let item = list.item(cx, index, live_id!(MentionRow));
        style::set_label(
            cx,
            &item.label(ids!(text)),
            &crate::text::one_line(&suggestion.label, columns),
        );
        let detail = if suggestion.path.is_some() {
            super::tail(&suggestion.detail, columns)
        } else {
            crate::text::one_line(&suggestion.detail, columns)
        };
        style::set_label(cx, &item.label(ids!(meta)), &detail);
        item.draw_all(cx, &mut Scope::empty());
    }
}

// --- side questions ----------------------------------------------------------------------------

/// One row of the side question panel.
#[derive(Debug, Clone, PartialEq)]
pub enum SideRow {
    Ask(String),
    /// A part of an answer's Markdown.
    Answer(String),
    /// Waiting for the answer, or why there is none.
    Status(String),
}

/// The side questions and their answers, answers split into parts so no row lays out more text
/// than the glyph atlas holds.
pub fn side_rows(session: &Session) -> Vec<SideRow> {
    let Some(thread) = session.thread.as_ref() else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    for entry in &thread.ops.side.entries {
        rows.extend(
            crate::text::plain_parts(&entry.question)
                .into_iter()
                .map(SideRow::Ask),
        );
        match &entry.answer {
            None => rows.push(SideRow::Status(tr!("正在回答…", "Answering…").to_owned())),
            Some(Ok(answer)) => rows.extend(
                crate::text::markdown_parts(&crate::render::agent_markdown(answer))
                    .into_iter()
                    .map(SideRow::Answer),
            ),
            Some(Err(error)) => rows.push(SideRow::Status(trf!(
                "没有回答：{error}",
                "No answer: {error}"
            ))),
        }
    }
    rows
}

pub fn fill_side(cx: &mut Cx, panel: &ViewRef, session: &Session, rows: usize) {
    let open = session
        .thread
        .as_ref()
        .is_some_and(|thread| thread.ops.side.open);
    panel.set_visible(cx, open);
    if !open {
        return;
    }
    style::set_label(cx, &panel.label(ids!(title)), tr!("旁问", "Side question"));
    style::set_label(
        cx,
        &panel.label(ids!(hint)),
        tr!(
            "回答会用到这个会话的上下文，但不会写进会话，也不会打断正在进行的回合。",
            "Answers use this conversation's context, stay out of it and leave a running turn alone."
        ),
    );
    style::set_button(cx, &panel.button(ids!(clear)), tr!("清空", "Clear"));
    panel.button(ids!(clear)).set_visible(cx, rows > 0);
    style::set_button(cx, &panel.button(ids!(close)), tr!("关闭", "Close"));
    style::set_button(cx, &panel.button(ids!(ask)), tr!("提问", "Ask"));
    style::set_placeholder(
        cx,
        &panel.text_input(ids!(input)),
        tr!(
            "提一个问题，不写进会话…",
            "Ask without adding to the conversation…"
        ),
    );
    // Grows with the answers, up to about half a phone screen.
    let height = (rows as f64 * 56.0).clamp(0.0, 360.0);
    panel
        .portal_list(ids!(list))
        .apply_over(cx, live! { height: (height) });
}

pub fn draw_side(cx: &mut Cx2d, widget: &WidgetRef, rows: &[SideRow]) {
    let list = widget.as_portal_list();
    let Some(mut list) = list.borrow_mut() else {
        return;
    };
    list.set_item_range(cx, 0, rows.len());
    while let Some(index) = list.next_visible_item(cx) {
        let Some(row) = rows.get(index) else {
            continue;
        };
        let item = match row {
            SideRow::Ask(text) => {
                let item = list.item(cx, index, live_id!(Ask));
                style::set_label(cx, &item.label(ids!(text)), text);
                item
            }
            SideRow::Answer(text) => {
                let item = list.item(cx, index, live_id!(Answer));
                item.widget(ids!(markdown)).set_text(cx, text);
                item
            }
            SideRow::Status(text) => {
                let item = list.item(cx, index, live_id!(Status));
                style::set_label(cx, &item.label(ids!(text)), text);
                item
            }
        };
        item.draw_all(cx, &mut Scope::empty());
    }
}

// --- file rewind -------------------------------------------------------------------------------

/// The rewind dialog for its phase: what would change, the confirmation, or how it ended.
pub fn fill_rewind(cx: &mut Cx, panel: &ViewRef, rewind: Option<&Rewind>) {
    panel.set_visible(cx, rewind.is_some());
    let Some(rewind) = rewind else {
        return;
    };
    let ask = tr!("恢复文件？", "Rewind files?");
    let keep = tr!(
        "受跟踪的文件会回到这条消息之前的样子，会话内容保留。",
        "Tracked files go back to how they were before this message. The conversation stays."
    );
    let (title, body, files, confirm) = match &rewind.phase {
        RewindPhase::Checking => (
            ask,
            tr!("正在检查检查点…", "Checking the checkpoint…").to_owned(),
            None,
            Some((tr!("恢复文件", "Rewind files"), false)),
        ),
        RewindPhase::Ready(Some(preview)) if preview.files_changed.is_empty() => (
            ask,
            tr!("没有文件会改变。", "No files would change.").to_owned(),
            None,
            None,
        ),
        RewindPhase::Ready(preview) => (
            ask,
            keep.to_owned(),
            preview.as_ref(),
            Some((tr!("恢复文件", "Rewind files"), true)),
        ),
        RewindPhase::Rewinding => (
            ask,
            keep.to_owned(),
            None,
            Some((tr!("正在恢复…", "Rewinding…"), false)),
        ),
        RewindPhase::Skipped(count) => (
            tr!("文件已恢复", "Files rewound"),
            trf!(
                "有 {count} 个文件的路径上有链接，恢复不安全，已保持原样。",
                "{count} files stayed as they are: a link in their path made restoring them unsafe."
            ),
            None,
            None,
        ),
        RewindPhase::Failed(reason) => (ask, reason.clone(), None, None),
    };
    style::set_label(cx, &panel.label(ids!(title)), title);
    style::set_label(cx, &panel.label(ids!(body)), &body);
    panel.view(ids!(files_box)).set_visible(cx, files.is_some());
    if let Some(preview) = files {
        let changes = match (preview.insertions, preview.deletions) {
            (None, None) => String::new(),
            (insertions, deletions) => format!(
                " · +{} −{}",
                insertions.unwrap_or_default(),
                deletions.unwrap_or_default()
            ),
        };
        style::set_label(
            cx,
            &panel.label(ids!(summary)),
            &trf!(
                "将恢复的文件（{}）{changes}",
                "Files to restore ({}){changes}",
                preview.files_changed.len()
            ),
        );
        let mut lines: Vec<String> = preview
            .files_changed
            .iter()
            .take(REWIND_FILES)
            .map(|path| super::tail(path, 44))
            .collect();
        let more = preview.files_changed.len().saturating_sub(REWIND_FILES);
        if more > 0 {
            lines.push(trf!("还有 {more} 个", "{more} more"));
        }
        style::set_label(cx, &panel.label(ids!(files)), &lines.join("\n"));
    }
    let cancel = if confirm.is_some() {
        tr!("取消", "Cancel")
    } else {
        tr!("关闭", "Close")
    };
    style::set_button(cx, &panel.button(ids!(cancel)), cancel);
    panel
        .view(ids!(confirm_box))
        .set_visible(cx, confirm.is_some());
    if let Some((label, enabled)) = confirm {
        let button = panel.button(ids!(confirm));
        style::set_button(cx, &button, label);
        style::set_enabled(cx, &button, enabled);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arco_mobile_core::proto::{ThreadSource, ThreadStatus, ThreadSummary};
    use crate::workbench::WorkAction;

    #[test]
    fn menu_entries_carry_their_actions() {
        let (_, rows) = item_rows(&Session::new("device"), "u1");
        assert!(rows.is_empty(), "no conversation, no entries");
        assert!(matches!(
            item_menu("u1"),
            AppAction::OpenPicker(Picker::Chat(ChatSheet::Item(id))) if id == "u1"
        ));
        assert!(matches!(
            conversation_menu(),
            AppAction::OpenPicker(Picker::Chat(ChatSheet::Menu))
        ));
        let summary = ThreadSummary {
            id: "fake:a".into(),
            agent_id: "fake".into(),
            native_id: "a".into(),
            title: "Title".into(),
            preview: None,
            cwd: None,
            created_at: None,
            updated_at: 0,
            source: ThreadSource::Arco,
            origin: None,
            status: ThreadStatus::Idle,
            live: false,
            resumable: true,
            parent: Some(arco_mobile_core::proto::ThreadParent {
                thread_id: "fake:parent".into(),
                call_id: None,
                confidence: arco_mobile_core::proto::LinkConfidence::Exact,
            }),
            child_count: 2,
            model: None,
            archived: false,
            pinned: false,
            internal: false,
            unseen_failure_id: None,
        };
        let mut session = Session::new("device");
        session.open_thread("fake:a");
        session.thread.as_mut().unwrap().summary = Some(summary);
        let (title, rows) = menu_rows(&session);
        assert_eq!(title, "Title");
        // Find is always there; the agent is unknown, so no side question or fork.
        assert!(matches!(
            &rows[0],
            SheetRow::Choice {
                action: AppAction::Chat(ChatAction::OpenFind),
                ..
            }
        ));
        assert!(rows.iter().any(|row| matches!(row,
            SheetRow::Choice { action: AppAction::OpenThread(id), .. } if id == "fake:parent")));
        assert!(rows.iter().any(|row| matches!(row,
            SheetRow::Link { value, action: AppAction::Chat(ChatAction::Children), .. } if value == "2")));
        // Then the list's management of the conversation; a sub-conversation is not pinned.
        let work: Vec<&WorkAction> = rows[3..]
            .iter()
            .map(|row| match row {
                SheetRow::Choice {
                    action: AppAction::Work(action),
                    ..
                } => action,
                other => panic!("{other:?}"),
            })
            .collect();
        assert!(
            matches!(
                work.as_slice(),
                [
                    WorkAction::RenameThread(rename),
                    WorkAction::Archive { thread_id: archive, archived: true },
                    WorkAction::AskDelete(delete),
                ] if [rename, archive, delete].iter().all(|id| *id == "fake:a")
            ),
            "{work:?}"
        );
    }

    #[test]
    fn find_rows_name_loaded_and_earlier_matches() {
        let reply = Item {
            id: "a5".into(),
            ordinal: 5,
            ts: None,
            turn_id: None,
            kind: ItemKind::AgentMessage {
                text: "\n  Found it\nmore".into(),
                streaming: false,
            },
        };
        assert_eq!(message_line(&reply).as_deref(), Some("Found it"));
        let mut session = Session::new("device");
        session.open_thread("fake:a");
        session.thread.as_mut().unwrap().timeline = Some(
            arco_mobile_core::timeline::Timeline::from_snapshot(vec![reply], 1, true),
        );
        session.open_find();
        let found = |item_id: &str, ordinal: u64, count: u32| {
            arco_mobile_core::proto::rpc::ThreadFindMatch {
                item_id: item_id.into(),
                ordinal,
                count,
            }
        };
        session
            .thread
            .as_mut()
            .unwrap()
            .ops
            .find
            .as_mut()
            .unwrap()
            .matches = vec![found("u1", 1, 2), found("a5", 5, 1)];
        let rows = find_rows(&session, 40);
        // Newest first; a match not loaded yet is named by its place.
        assert_eq!(
            (rows[0].text.as_str(), rows[0].meta.as_str()),
            ("Found it", "智能体 · 1 处")
        );
        assert_eq!(rows[1].text, "第 1 条消息");
        assert!(rows[1].meta.contains("2 处"), "{}", rows[1].meta);
        assert_eq!((rows[1].item_id.as_str(), rows[1].ordinal), ("u1", 1));
    }
}
