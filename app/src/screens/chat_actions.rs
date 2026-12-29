//! The conversation's operations besides sending, for the chat screen: the menu a long press on a
//! line opens (copy, fork from here, edit from here, rewind files), the conversation menu behind
//! the title (find, side questions, fork, the parent and sub-conversations), the find bar, the
//! side question panel, the file rewind dialog and the composer's `@` menu.
//!
//! Their state lives in the session's [`ThreadOps`](arco_mobile_core::session::ThreadOps). This
//! module lays it out, like Kettu's conversation sheets, and turns taps into [`ChatAction`]s.

use arco_mobile_core::{
    proto::{ContentBlock, Item, ItemKind, MessageSource, rpc::RewindFilesResult},
    session::{EditFrom, Refusal, Rewind, RewindPhase, Session, Suggestion, is_own},
    tr, trf,
};
use makepad_widgets::*;

use crate::{
    screens::sheet::SheetRow,
    state::{AppAction, AppState, Confirm, Picker, Screen},
    style,
    workbench::WorkAction,
};

live_design! {
    use link::theme::*;
    use link::arco_palette::*;
    use link::shaders::*;
    use link::widgets::*;
    use crate::style::*;
    use crate::kit::message_markdown::*;

    // A one-line input on the ground of what holds it.
    BareInput = <Field> {
        padding: {left: 4, right: 2, top: 11, bottom: 11}
        draw_bg: { fill_color: #00000000 }
    }

    // A tappable row of two lines: what it is, and muted, where or how much.
    TwoLineRow = <TapGroupRow> {
        height: 52
        margin: 0
        flow: Down, spacing: 1
        padding: {left: 14, right: 14, top: 8, bottom: 8}
        align: {x: 0.0, y: 0.5}
        draw_bg: { color: #00000000, corner: 10.0 }
        text = <LineText> { draw_text: { text_style: <ArcoRegular> { font_size: (ARCO_SIZE_PILL) } } }
        meta = <LineText> { draw_text: { color: (ARCO_MUTED), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_META) } } }
    }

    // A panel over the page, with its shadow inside its own rectangle.
    pub FloatingCard = <SmoothView> {
        width: Fill, height: Fit
        flow: Down
        padding: 6
        draw_bg: {
            color: (ARCO_RAISED_CARD)
            corner: 18.0
            uniform rim: (ARCO_GLASS_RIM)
            uniform shadow: (ARCO_SHADOW)
            fn pixel(self) -> vec4 {
                let p = self.pos * self.rect_size;
                let inner = self.rect_size - vec2(12.0, 12.0);
                let edge = self.shape(p - vec2(6.0, 5.0), inner, self.corner);
                let px = self.px_size(p);
                let a = clamp(0.5 - edge / px, 0.0, 1.0) * self.color.w;
                let line = clamp(1.0 - abs(edge) / px, 0.0, 1.0) * self.rim.w;
                let fall = clamp(1.0 - (edge + 1.0) / 7.0, 0.0, 1.0);
                let shade = self.shadow.w * fall * fall * (1.0 - a);
                let ink = mix(self.color.xyz, self.rim.xyz, line);
                return vec4(ink * a, a + shade);
            }
        }
    }

    // The find bar: the field with its count and Done, the matches under it.
    pub FindBar = <View> {
        visible: false
        width: Fill, height: Fit
        padding: {left: 8, right: 8, top: 2, bottom: 2}
        <FloatingCard> {
            <View> {
                width: Fill, height: Fit
                flow: Right, spacing: 6
                padding: {left: 10, right: 4}
                align: {y: 0.5}
                <Symbol> {
                    icon_walk: { width: 20, height: 20 }
                    draw_icon: { svg_file: dep("crate://self/resources/icons/search.svg") }
                }
                query = <BareInput> {}
                // How many matches; a tap folds or unfolds their list.
                count = <MiniButton> {
                    draw_bg: { base: #00000000 }
                    draw_text: { color: (ARCO_MUTED), color_hover: (ARCO_MUTED), color_down: (ARCO_MUTED), color_focus: (ARCO_MUTED) }
                }
                close = <MiniButton> {}
            }
            note_box = <View> {
                visible: false
                width: Fill, height: Fit
                padding: {left: 14, right: 14, bottom: 10}
                note = <MutedText> { width: Fill }
            }
            results = <PortalList> {
                width: Fill, height: 0
                scroll_bar: { bar_size: 0.0 }
                FindRow = <TwoLineRow> {}
            }
        }
    }

    // The composer's `@` menu: the agent's entries, then project files.
    pub MentionList = <View> {
        visible: false
        width: Fill, height: Fit
        padding: {left: 8, right: 8, top: 2, bottom: 0}
        <FloatingCard> {
            list = <PortalList> {
                width: Fill, height: 0
                scroll_bar: { bar_size: 0.0 }
                MentionRow = <TwoLineRow> {}
            }
        }
    }

    // Side questions: a sheet over the conversation, answers above the field.
    pub SidePanel = <View> {
        visible: false
        width: Fill, height: Fill
        flow: Overlay
        scrim = <View> {
            width: Fill, height: Fill
            cursor: Default
            show_bg: true
            draw_bg: { color: (ARCO_SCRIM) }
        }
        <View> {
            width: Fill, height: Fill
            align: {y: 1.0}
            padding: 8
            <SmoothView> {
                width: Fill, height: Fit
                flow: Down, spacing: 8
                padding: {left: 20, right: 14, top: 16, bottom: 14}
                draw_bg: { color: (ARCO_SHEET), corner: (ARCO_CORNER_SHEET) }
                <View> {
                    width: Fill, height: Fit
                    flow: Right, spacing: 8
                    align: {y: 0.5}
                    title = <TitleText> { width: Fill }
                    clear = <MiniButton> {}
                    close = <MiniButton> {}
                }
                hint = <MutedText> { width: Fill, padding: {right: 6} }
                list = <PortalList> {
                    width: Fill, height: 0
                    auto_tail: true
                    scroll_bar: { bar_size: 0.0 }
                    Ask = <View> {
                        width: Fill, height: Fit
                        padding: {top: 10, bottom: 4, right: 6}
                        text = <Label> {
                            width: Fill
                            padding: 0
                            draw_text: { color: (ARCO_TEXT), text_style: <ArcoStrong> { font_size: 11.25, line_spacing: 1.4 } }
                        }
                    }
                    Answer = <View> {
                        width: Fill, height: Fit
                        padding: {top: 2, bottom: 4, right: 6}
                        markdown = <MessageMarkdown> { font_size: 11.25 }
                    }
                    Status = <View> {
                        width: Fill, height: Fit
                        padding: {top: 2, bottom: 6, right: 6}
                        text = <MutedText> { width: Fill }
                    }
                }
                <View> {
                    width: Fill, height: Fit
                    flow: Right, spacing: 8
                    padding: {right: 2, top: 4}
                    align: {y: 0.5}
                    input = <Field> { width: Fill, draw_bg: { fill_color: (ARCO_SURFACE) } }
                    ask = <ArcoButton> { height: 44, padding: {left: 18, right: 18} }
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
            draw_bg: { color: (ARCO_SCRIM) }
        }
        <View> {
            width: Fill, height: Fill
            align: {x: 0.5, y: 0.5}
            padding: 24
            <Card> {
                padding: 20, spacing: 12
                draw_bg: { color: (ARCO_RAISED_CARD) }
                title = <TitleText> { width: Fill }
                body = <ArcoText> { width: Fill, draw_text: { text_style: { font_size: (ARCO_SIZE_PILL) } } }
                files_box = <SmoothView> {
                    visible: false
                    width: Fill, height: Fit
                    flow: Down, spacing: 5
                    padding: 12
                    draw_bg: { color: (ARCO_CODE_BG), corner: 12.0 }
                    summary = <MutedText> { width: Fill }
                    files = <Label> {
                        width: Fill
                        padding: 0
                        draw_text: { color: (ARCO_TEXT2), text_style: <ARCO_FONT_CODE> { font_size: 8.5 } }
                    }
                }
                <View> {
                    width: Fill, height: Fit
                    margin: {top: 6}
                    spacing: 10
                    cancel = <QuietButton> { width: Fill, height: 48 }
                    confirm_box = <View> {
                        width: Fill, height: Fit
                        confirm = <ArcoButton> { width: Fill, height: 48 }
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
const ROW_HEIGHT: f64 = 52.0;
/// Files the rewind dialog names before it counts the rest.
const REWIND_FILES: usize = 8;

/// What the user asked of the open conversation.
#[derive(Debug, Clone)]
pub enum ChatAction {
    /// Copy the text of an item, by its ID: the text is taken when the copy runs.
    Copy(String),
    /// Offer the same text to other apps.
    Share(String),
    /// Show it where a part of it can be chosen.
    Select(String),
    /// List the user's own messages, to go back to one.
    Prompts,
    /// Bring one of them into view.
    ToPrompt {
        item_id: String,
        ordinal: u64,
    },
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
    /// The side question field changed.
    SideText(String),
    AskSide(String),
    ClearSide,
    /// List the conversations the open one started.
    Children,
    /// List their next page.
    MoreChildren,
    /// The `@` word at the composer's caret changed.
    Mention(Option<String>),
    /// The chat screen drew a failed turn in the foreground.
    /// The failure the chat screen drew, by its ID.
    SeenFailure(String),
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
    /// The user's own messages, the latest first.
    Prompts,
}

/// Questions asked before a conversation operation runs.
#[derive(Debug, Clone, PartialEq)]
pub enum ChatConfirm {
    /// Take this user message and everything after it out of the conversation, as long as the
    /// newest message is still the one seen when asking.
    Edit(EditFrom),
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

fn command(icon: LiveId, title: &str, detail: &str, action: AppAction) -> SheetRow {
    SheetRow::Command {
        icon,
        title: title.to_owned(),
        detail: detail.to_owned(),
        danger: false,
        action,
    }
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
        ChatSheet::Prompts => prompt_rows(session),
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
    let title = match &item.kind {
        ItemKind::UserMessage { from, .. } => match from {
            None => tr!("你的消息", "Your message"),
            Some(MessageSource::Arco { .. }) => tr!("Arco 的通知", "News from Arco"),
            Some(MessageSource::Parent { .. }) => {
                tr!("父会话的消息", "Message from the parent session")
            }
        },
        ItemKind::AgentMessage { .. } => tr!("智能体的回复", "The agent's reply"),
        _ => tr!("这一步", "This step"),
    };
    let actions = session.item_actions(item_id);
    let mut rows = Vec::new();
    if crate::render::has_copy_text(item) {
        rows.push(command(
            live_id!(copy),
            tr!("复制", "Copy"),
            "",
            chat(ChatAction::Copy(item_id.to_owned())),
        ));
        if crate::services::offered().exchange {
            rows.push(command(
                live_id!(select_text),
                tr!("选择文字…", "Select text…"),
                "",
                chat(ChatAction::Select(item_id.to_owned())),
            ));
            rows.push(command(
                live_id!(share),
                tr!("分享…", "Share…"),
                "",
                chat(ChatAction::Share(item_id.to_owned())),
            ));
        }
    }
    if let Some(turn_id) = actions.fork_turn {
        rows.push(command(
            live_id!(fork),
            tr!("从这里分叉", "Fork from here"),
            tr!(
                "新会话保留到这一轮结束为止的对话。",
                "A new conversation keeps everything up to the end of this turn."
            ),
            chat(ChatAction::Fork(Some(turn_id))),
        ));
    }
    if actions.edit {
        rows.push(command(
            live_id!(edit),
            tr!("从这里编辑", "Edit from here"),
            tr!(
                "这条消息放回输入框，它和之后的轮次移出会话。",
                "The message goes back to the composer; it and every later turn leave the conversation."
            ),
            chat(ChatAction::AskEdit(item_id.to_owned())),
        ));
    }
    if actions.rewind {
        rows.push(command(
            live_id!(undo),
            tr!("恢复文件至此", "Rewind files to here"),
            tr!(
                "文件回到这条消息之前的样子，会话保留。",
                "Files go back to how they were before this message; the conversation stays."
            ),
            chat(ChatAction::Rewind(item_id.to_owned())),
        ));
    }
    if is_message(item) && thread.is_active() {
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
    let mut rows = vec![command(
        live_id!(search),
        tr!("在会话中查找", "Find in the conversation"),
        tr!(
            "也会查找还没加载的更早消息。",
            "Earlier messages that are not loaded yet are searched too."
        ),
        chat(ChatAction::OpenFind),
    )];
    rows.push(command(
        live_id!(prompts),
        tr!("我的消息", "Your messages"),
        tr!(
            "列出你发过的消息，点一条就跳过去。",
            "Lists what you sent; tap one to go there."
        ),
        chat(ChatAction::Prompts),
    ));
    if session.can_ask_side() {
        rows.push(command(
            live_id!(side),
            tr!("旁问", "Side question"),
            tr!(
                "用这个会话的上下文提问，不写进会话，也不打断当前回合。",
                "Ask with this conversation's context; it stays out of it and the turn goes on."
            ),
            chat(ChatAction::OpenSide),
        ));
    }
    // Like Kettu's "Context & session info", after find and side questions.
    rows.push(command(
        live_id!(usage),
        tr!("用量", "Usage"),
        tr!(
            "Token、上下文占用、输出速度和额度。",
            "Tokens, context, output speed and rate limits."
        ),
        AppAction::Work(WorkAction::OpenThreadUsage),
    ));
    if session.can_fork_whole() {
        rows.push(command(
            live_id!(fork),
            tr!("分叉会话", "Fork the conversation"),
            tr!(
                "在新会话里接着这里的全部内容继续。",
                "Continue from all of it in a new conversation."
            ),
            chat(ChatAction::Fork(None)),
        ));
    }
    if let Some(parent) = &summary.parent {
        rows.push(command(
            live_id!(send_back),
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
    rows.push(SheetRow::Divider);
    // Pin, rename, archive and delete, as the conversation's long press in the lists offers them.
    rows.extend(super::menu::thread_rows(session, summary, false));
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
    if !children.loading && children.next_cursor.is_some() {
        rows.push(choice(
            tr!("加载更多", "Load more"),
            "",
            chat(ChatAction::MoreChildren),
        ));
    }
    (title, rows)
}

/// The user's own messages of what is loaded, the latest first.
fn prompt_rows(session: &Session) -> (String, Vec<SheetRow>) {
    let title = tr!("我的消息", "Your messages").to_owned();
    let Some(thread) = session.thread.as_ref() else {
        return (title, Vec::new());
    };
    let Some(timeline) = thread.timeline.as_ref() else {
        let note = tr!("正在加载…", "Loading…").to_owned();
        return (title, vec![SheetRow::Note(note)]);
    };
    let mut rows: Vec<SheetRow> = timeline
        .items()
        .iter()
        .rev()
        .filter(|item| is_own(item))
        .map(|item| {
            let text = crate::render::copy_text(item).unwrap_or_default();
            let text = crate::text::flat(&text);
            let name = if text.is_empty() {
                tr!("（图片）", "(picture)").to_owned()
            } else {
                crate::text::one_line(&text, 34)
            };
            let when = item.ts.map_or_else(String::new, super::ago);
            let action = ChatAction::ToPrompt {
                item_id: item.id.clone(),
                ordinal: item.ordinal,
            };
            choice(&name, &when, chat(action))
        })
        .collect();
    if rows.is_empty() {
        let note = tr!("这里还没有你的消息。", "You sent nothing here yet.");
        rows.push(SheetRow::Note(note.to_owned()));
    }
    if thread.loading_older {
        let note = tr!("正在加载更早的消息…", "Loading earlier messages…");
        rows.push(SheetRow::Note(note.to_owned()));
    } else if timeline.has_more() {
        rows.push(choice(
            tr!("加载更早的消息", "Load earlier messages"),
            "",
            AppAction::LoadOlder,
        ));
    }
    (title, rows)
}

/// The text of an item of the open conversation for copying, taken when the copy runs.
pub fn copy_text(session: &Session, item_id: &str) -> Option<String> {
    let item = session.thread.as_ref()?.timeline.as_ref()?.item(item_id)?;
    crate::render::copy_text(item)
}

/// What the user or the agent wrote, not the output of a tool.
fn is_message(item: &Item) -> bool {
    matches!(
        item.kind,
        ItemKind::UserMessage { .. } | ItemKind::AgentMessage { .. }
    )
}

/// The text of an item as it reads on screen, to choose a part of it. True for one in the font of
/// code.
fn readable(session: &Session, item_id: &str) -> Option<(String, bool)> {
    let item = session.thread.as_ref()?.timeline.as_ref()?.item(item_id)?;
    let text = crate::render::copy_text(item)?;
    Some(match item.kind {
        ItemKind::AgentMessage { .. } => {
            let text = crate::render::agent_markdown(&text);
            (crate::kit::message_markdown::plain(&text), false)
        }
        _ => (text, !is_message(item)),
    })
}

/// Carries out a [`ChatAction`] on the open conversation, telling the user why it was refused.
/// A copy returns the action that puts the text on the clipboard.
pub fn dispatch(state: &mut AppState, action: ChatAction) -> Option<AppAction> {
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
        ChatAction::Select(ref item_id) => {
            if let Some((text, code)) = state
                .session()
                .and_then(|session| readable(session, item_id))
            {
                return Some(AppAction::SelectText { text, code });
            }
            Some(Err(Refusal::Gone))
        }
        ChatAction::Copy(ref item_id) | ChatAction::Share(ref item_id) => {
            if let Some(text) = state
                .session()
                .and_then(|session| copy_text(session, item_id))
            {
                return Some(match action {
                    ChatAction::Copy(_) => AppAction::CopyText(text),
                    _ => AppAction::ShareText(text),
                });
            }
            Some(Err(Refusal::Gone))
        }
        ChatAction::AskEdit(item_id) => {
            // The confirmation keeps the newest message seen now, for the host to check.
            let asked = state.session().map(|session| session.ask_edit(&item_id));
            if let Some(Ok(edit)) = &asked {
                state.confirm = Some(Confirm::Chat(ChatConfirm::Edit(edit.clone())));
            }
            asked.map(|asked| asked.map(|_| ()))
        }
        ChatAction::Prompts => {
            state.picker = Some(Picker::Chat(ChatSheet::Prompts));
            None
        }
        ChatAction::ToPrompt { item_id, ordinal } => {
            state.picker = None;
            state.session_mut().map(|session| {
                session.jump_to(&item_id, ordinal);
                Ok(())
            })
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
    None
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
        // Only a match listed for the query in the field now; an older answer's rows are gone.
        ChatAction::Jump { item_id, ordinal } if session.is_shown_match(&item_id) => {
            session.jump_to(&item_id, ordinal);
        }
        ChatAction::Jump { .. } => {}
        ChatAction::OpenSide => session.open_side(),
        ChatAction::CloseSide => session.close_side(),
        ChatAction::SideText(text) => session.set_side_text(&text),
        ChatAction::ClearSide => session.clear_side(),
        ChatAction::MoreChildren => session.more_children(),
        ChatAction::Mention(query) => session.mention_query(query.as_deref()),
        ChatAction::SeenFailure(failure_id) => session.acknowledge_failure_seen(&failure_id),
        ChatAction::Copy(_)
        | ChatAction::Share(_)
        | ChatAction::Select(_)
        | ChatAction::AskEdit(_)
        | ChatAction::Children
        | ChatAction::Prompts
        | ChatAction::ToPrompt { .. } => {}
    }
    Ok(())
}

pub fn confirm_text(confirm: &ChatConfirm) -> (String, &'static str) {
    match confirm {
        ChatConfirm::Edit(edit) => {
            let mut text = tr!(
                "从这条消息开始编辑？这条消息会放回输入框，它和之后的所有轮次会移出会话。电脑上的文件改动不会撤销。",
                "Edit from this message? It goes back to the composer, and it and every later turn leave the conversation. File changes on the computer stay."
            )
            .to_owned();
            // A picture the host only links to has no data to put back.
            if edit.linked_images > 0 {
                text.push_str(&trf!(
                    "其中 {} 张图片只有链接，无法放回输入框。",
                    " {} of its pictures are only links and cannot come back to the composer.",
                    edit.linked_images
                ));
            }
            (text, tr!("编辑", "Edit"))
        }
    }
}

pub fn confirmed(state: &mut AppState, confirm: ChatConfirm) {
    let result = match confirm {
        ChatConfirm::Edit(edit) => state.session_mut().map(|session| session.edit_from(&edit)),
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

/// The open conversation's failed turn is in view and the host has not been told yet: the chat
/// screen shows it with the app in the foreground, and no picture covers it. Another screen, the
/// file browser for one, keeps the conversation open but out of view.
pub fn failure_in_view(state: &AppState) -> bool {
    state.screen == Screen::Chat
        && state.viewer.is_none()
        // A sheet, a question or a dialog over the end of the conversation hides it too, and so
        // do the side question panel and the file rewind dialog.
        && state.picker.is_none()
        && state.questions.is_none()
        && state.confirm.is_none()
        && !crate::workbench::has_overlay(state)
        && state.session().is_some_and(|session| {
            session.unacknowledged_failure().is_some()
                && session
                    .thread
                    .as_ref()
                    .is_none_or(|thread| !thread.ops.side.open && thread.ops.rewind.is_none())
        })
}

/// The failure counted as seen: in view, with the end of the conversation, where it is drawn,
/// on screen in the last draw. Its ID goes with the acknowledgement.
pub fn failure_seen(state: &AppState, tail_in_view: bool) -> Option<String> {
    if !tail_in_view || !failure_in_view(state) {
        return None;
    }
    state
        .session()
        .and_then(|session| session.unacknowledged_failure())
        .map(str::to_owned)
}

/// A panel with a scrim is open over the conversation.
pub fn covers_chat(state: &AppState) -> bool {
    state.screen == Screen::Chat
        && state
            .session()
            .and_then(|session| session.thread.as_ref())
            .is_some_and(|thread| thread.ops.rewind.is_some() || thread.ops.side.open)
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
        ItemKind::UserMessage { content, .. } => content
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

/// The find bar's matches for the query in the field, newest first, each with the line it found
/// when that is loaded. A tap is checked against the same matches.
pub fn find_rows(session: &Session, columns: usize) -> Vec<FindRow> {
    let Some(thread) = session.thread.as_ref() else {
        return Vec::new();
    };
    let Some(find) = thread.ops.find.as_ref() else {
        return Vec::new();
    };
    let timeline = thread.timeline.as_ref();
    find.shown()
        .iter()
        .rev()
        .map(|found| {
            let item = timeline.and_then(|timeline| timeline.item(&found.item_id));
            let count = found.count;
            // A match on a page that is not loaded is named by its place in the conversation.
            let (text, meta) = match item {
                Some(item) => {
                    let who = match &item.kind {
                        ItemKind::UserMessage { from, .. } => match from {
                            None => tr!("你", "You"),
                            Some(MessageSource::Arco { .. }) => "Arco",
                            Some(MessageSource::Parent { .. }) => {
                                tr!("父会话", "Parent session")
                            }
                        },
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
    for (index, entry) in thread.ops.side.entries.iter().enumerate() {
        if entry.starts && index > 0 {
            rows.push(SideRow::Status(
                tr!(
                    "从这里重新开始，智能体不记得上面的问答。",
                    "A new start: the agent does not remember what is above."
                )
                .to_owned(),
            ));
        }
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

/// About how high the rows are in a panel of `columns`. The list needs a height of its own.
fn side_height(rows: &[SideRow], columns: usize) -> f64 {
    let lines = |text: &str| -> usize {
        text.lines()
            .map(|line| {
                crate::text::columns_of(line)
                    .div_ceil(columns.max(1))
                    .max(1)
            })
            .sum()
    };
    rows.iter()
        .map(|row| match row {
            SideRow::Ask(text) => lines(text) as f64 * 21.0 + 14.0,
            SideRow::Answer(text) => lines(text) as f64 * 25.0 + 6.0,
            SideRow::Status(text) => lines(text) as f64 * 19.0 + 8.0,
        })
        .sum()
}

pub fn fill_side(
    cx: &mut Cx,
    panel: &ViewRef,
    session: &Session,
    rows: &[SideRow],
    columns: usize,
) {
    let Some(side) = session
        .thread
        .as_ref()
        .map(|thread| &thread.ops.side)
        .filter(|side| side.open)
    else {
        panel.set_visible(cx, false);
        return;
    };
    panel.set_visible(cx, true);
    // The field shows what was typed for this conversation; the session empties it once a
    // question is on its way.
    let input = panel.text_input(ids!(input));
    if input.text() != side.input {
        input.set_text(cx, &side.input);
    }
    style::set_label(cx, &panel.label(ids!(title)), tr!("旁问", "Side question"));
    style::set_label(
        cx,
        &panel.label(ids!(hint)),
        tr!(
            "可以接着追问。回答会用到这个会话的上下文，但不会写进会话，也不会打断正在进行的回合。",
            "Follow-ups are fine. Answers use this conversation's context, stay out of it and leave a running turn alone."
        ),
    );
    style::set_button(cx, &panel.button(ids!(clear)), tr!("清空", "Clear"));
    panel.button(ids!(clear)).set_visible(cx, !rows.is_empty());
    style::set_button(cx, &panel.button(ids!(close)), tr!("关闭", "Close"));
    let ask = panel.button(ids!(ask));
    style::set_button(cx, &ask, tr!("提问", "Ask"));
    style::set_enabled(cx, &ask, !side.is_answering());
    let hint = if side.entries.is_empty() {
        tr!(
            "提一个问题，不写进会话…",
            "Ask without adding to the conversation…"
        )
    } else {
        tr!("接着问…", "Ask a follow-up…")
    };
    style::set_placeholder(cx, &input, hint);
    // Grows with the answers, up to about half a phone screen.
    let height = side_height(rows, columns).min(360.0);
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

/// What the rewind dialog says in one phase.
struct RewindText<'a> {
    title: &'static str,
    body: String,
    /// The files a check found.
    files: Option<&'a RewindFilesResult>,
    /// The confirm button's label and whether it can be tapped.
    confirm: Option<(&'static str, bool)>,
    /// The button that closes the dialog. Once the rewind runs it can no longer cancel it.
    dismiss: &'static str,
}

fn rewind_text(phase: &RewindPhase) -> RewindText<'_> {
    let ask = tr!("恢复文件？", "Rewind files?");
    let keep = tr!(
        "受跟踪的文件会回到这条消息之前的样子，会话内容保留。",
        "Tracked files go back to how they were before this message. The conversation stays."
    );
    let (cancel, close) = (tr!("取消", "Cancel"), tr!("关闭", "Close"));
    let text = |title, body: String, files, confirm, dismiss| RewindText {
        title,
        body,
        files,
        confirm,
        dismiss,
    };
    match phase {
        RewindPhase::Checking => text(
            ask,
            tr!("正在检查检查点…", "Checking the checkpoint…").to_owned(),
            None,
            Some((tr!("恢复文件", "Rewind files"), false)),
            cancel,
        ),
        RewindPhase::Ready(Some(preview)) if preview.files_changed.is_empty() => text(
            ask,
            tr!("没有文件会改变。", "No files would change.").to_owned(),
            None,
            None,
            close,
        ),
        RewindPhase::Ready(preview) => text(
            ask,
            keep.to_owned(),
            preview.as_ref(),
            Some((tr!("恢复文件", "Rewind files"), true)),
            cancel,
        ),
        RewindPhase::Rewinding => text(
            tr!("正在恢复文件", "Rewinding files"),
            tr!(
                "电脑正在恢复文件。关闭这个窗口不会停止恢复；恢复结束前不能发送消息。",
                "The computer is putting the files back. Closing this does not stop it; sending waits until it ends."
            )
            .to_owned(),
            None,
            Some((tr!("正在恢复…", "Rewinding…"), false)),
            close,
        ),
        RewindPhase::Skipped(count) => text(
            tr!("文件已恢复", "Files rewound"),
            if *count == 1 {
                tr!(
                    "有 1 个文件的路径上有链接，恢复不安全，已保持原样。",
                    "1 file stayed as it is: a link in its path made restoring it unsafe."
                )
                .to_owned()
            } else {
                trf!(
                    "有 {count} 个文件的路径上有链接，恢复不安全，已保持原样。",
                    "{count} files stayed as they are: a link in their path made restoring them unsafe."
                )
            },
            None,
            None,
            close,
        ),
        RewindPhase::Failed(reason) => text(ask, reason.clone(), None, None, close),
    }
}

/// The rewind dialog for its phase: what would change, the confirmation, the rewind running, or
/// how it ended.
pub fn fill_rewind(cx: &mut Cx, panel: &ViewRef, rewind: Option<&Rewind>) {
    panel.set_visible(cx, rewind.is_some());
    let Some(rewind) = rewind else {
        return;
    };
    let RewindText {
        title,
        body,
        files,
        confirm,
        dismiss,
    } = rewind_text(&rewind.phase);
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
    style::set_button(cx, &panel.button(ids!(cancel)), dismiss);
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
    use arco_mobile_core::{
        net::NetEvent,
        proto::{
            AgentAuth, AgentCapabilities, AgentInfo, AgentKind, AuthState, HistoryEditCapabilities,
            StopReason, ThreadEvent, ThreadSource, ThreadStatus, ThreadSummary,
            rpc::{AppInfo, ServerEvent, ThreadFindMatch, ThreadOpenResult},
        },
        rpc::Reply,
        session::Outgoing,
    };
    use crate::workbench::WorkAction;

    const THREAD: &str = "fake:a";

    fn summary(status: ThreadStatus) -> ThreadSummary {
        ThreadSummary {
            id: THREAD.into(),
            agent_id: "fake".into(),
            native_id: "a".into(),
            title: "Title".into(),
            preview: None,
            cwd: Some("/work".into()),
            created_at: None,
            updated_at: 0,
            source: ThreadSource::Arco,
            origin: None,
            status,
            live: true,
            resumable: true,
            parent: None,
            child_count: 0,
            model: None,
            archived: false,
            pinned: false,
            internal: false,
            unseen_failure_id: None,
            can_accept_direct_input: None,
            parent_led: false,
            after_answer: None,
            last_turn: None,
        }
    }

    fn item(id: &str, ordinal: u64, turn: &str, kind: ItemKind) -> Item {
        Item {
            id: id.into(),
            ordinal,
            ts: None,
            turn_id: Some(turn.into()),
            kind,
        }
    }

    fn user(id: &str, ordinal: u64, turn: &str, text: &str) -> Item {
        let content = vec![ContentBlock::Text { text: text.into() }];
        item(id, ordinal, turn, ItemKind::UserMessage { content, from: None })
    }

    fn end(id: &str, ordinal: u64, turn: &str) -> Item {
        let kind = ItemKind::TurnEnd {
            stop_reason: StopReason::EndTurn,
            usage: None,
            duration_ms: None,
        };
        item(id, ordinal, turn, kind)
    }

    fn history() -> Vec<Item> {
        vec![
            user("u1", 1, "t1", "First"),
            end("e1", 2, "t1"),
            user("u2", 3, "t2", "Second"),
            end("e2", 4, "t2"),
        ]
    }

    /// Methods of the requests waiting to leave.
    fn methods(outbox: &[Outgoing]) -> Vec<String> {
        outbox
            .iter()
            .map(|outgoing| outgoing.method.clone())
            .collect()
    }

    /// The app connected to a host, on the chat screen of `THREAD` with `items`, its agent
    /// able to edit history.
    fn chatting(thread: ThreadSummary, items: Vec<Item>) -> AppState {
        let mut session = Session::new("device");
        session.on_net(NetEvent::Ready {
            info: AppInfo {
                relay_actions_v1: false,
                version: "1.1.5".into(),
                protocol_version: 1,
                platform: "windows".into(),
                hostname: "desk".into(),
                home_dir: "C:/Users/me".into(),
                data_dir: "C:/Users/me/.arco".into(),
                remote_client: true,
                content_connections: false,
                full_access: true,
            },
            device_id: None,
        });
        session.agents = vec![AgentInfo {
            id: "fake".into(),
            name: "Fake".into(),
            kind: AgentKind::Acp,
            installed: true,
            path: None,
            folder: None,
            version: None,
            auth: AgentAuth {
                state: AuthState::Ok,
                methods: Vec::new(),
                account: None,
                provider: None,
                endpoint: None,
                can_sign_out: false,
                email: None,
                services: Vec::new(),
            },
            capabilities: AgentCapabilities {
                resume: true,
                history_edit: HistoryEditCapabilities {
                    rollback_conversation: true,
                    rewind_files: true,
                    preview_rewind_files: true,
                    delete_conversation: None,
                },
                ..Default::default()
            },
            error: None,
            rate_limits: Vec::new(),
            rate_limits_updated_at: None,
            rate_limits_source: None,
            rate_limits_external: false,
        }];
        session.open_thread(THREAD);
        let open = session
            .take_outbox()
            .into_iter()
            .find(|outgoing| outgoing.method == "threads.open")
            .unwrap();
        let snapshot = ThreadOpenResult {
            thread,
            items,
            pending_requests: Vec::new(),
            has_more: false,
            seq: 1,
            options: Vec::new(),
            commands: Vec::new(),
            usage: Default::default(),
            queue: Vec::new(),
        };
        session.on_net(NetEvent::Reply {
            id: open.id,
            result: Ok(Reply::ThreadOpen(Box::new(snapshot))),
        });
        session.take_outbox();
        let record = arco_mobile_core::hosts::HostRecord {
            id: "host".into(),
            origin: arco_mobile_core::pairing::HostOrigin::parse("https://desk.example.test")
                .unwrap(),
            relay: None,
            label: "desk".into(),
            device_name: "Phone".into(),
            device_id: "d".repeat(32),
            paired_at: 1,
            last_connected_at: None,
        };
        AppState {
            active: Some(crate::state::Active { record, session }),
            screen: Screen::Chat,
            ..Default::default()
        }
    }

    fn session_in(state: &mut AppState) -> &mut Session {
        state.session_mut().unwrap()
    }

    /// What a tap on a row of a menu does.
    fn tap(row: &SheetRow) -> &AppAction {
        match row {
            SheetRow::Choice { action, .. }
            | SheetRow::Command { action, .. }
            | SheetRow::Link { action, .. } => action,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_line_menu_copies_by_item_id_and_takes_the_text_on_tap() {
        let long = "word ".repeat(20_000);
        let reply = item(
            "a1",
            2,
            "t1",
            ItemKind::AgentMessage {
                text: long.clone(),
                streaming: true,
            },
        );
        let mut state = chatting(
            summary(ThreadStatus::Running),
            vec![user("u1", 1, "t1", "First"), reply],
        );
        let (_, rows) = item_rows(state.session().unwrap(), "a1");
        // The row carries the item's ID, not its text.
        let copies = |row| matches!(tap(row), AppAction::Chat(ChatAction::Copy(id)) if id == "a1");
        assert!(
            rows.iter()
                .filter(|row| !matches!(
                    row,
                    SheetRow::Divider | SheetRow::Note(_) | SheetRow::Footer(_)
                ))
                .any(copies)
        );
        // The text grows after the menu was built; the tap copies what is there then.
        session_in(&mut state).on_net(NetEvent::Event(Box::new(ServerEvent::Thread {
            thread_id: THREAD.into(),
            seq: 2,
            event: ThreadEvent::TextDelta {
                item_id: "a1".into(),
                delta: "end".into(),
            },
        })));
        let copied = dispatch(&mut state, ChatAction::Copy("a1".into()));
        assert!(matches!(copied, Some(AppAction::CopyText(text)) if text == format!("{long}end")));
        // A line that left the conversation copies nothing and says so.
        assert!(dispatch(&mut state, ChatAction::Copy("gone".into())).is_none());
        assert!(state.toast.is_some_and(|toast| toast.error));
        // An empty line offers no copy.
        let blank = item(
            "a2",
            3,
            "t1",
            ItemKind::AgentMessage {
                text: "  ".into(),
                streaming: false,
            },
        );
        assert!(!crate::render::has_copy_text(&blank));
    }

    #[test]
    fn asking_to_edit_keeps_the_newest_message_seen_then() {
        let mut state = chatting(summary(ThreadStatus::Idle), history());
        dispatch(&mut state, ChatAction::AskEdit("u1".into()));
        let Some(Confirm::Chat(ChatConfirm::Edit(edit))) = state.confirm.clone() else {
            panic!("{:?}", state.confirm);
        };
        assert_eq!(
            (edit.item_id.as_str(), edit.last_seen.as_str()),
            ("u1", "u2")
        );
        // A newer message arrives before the user confirms; the edit still names u2.
        for (seq, item) in [(2, user("u3", 5, "t3", "Newer")), (3, end("e3", 6, "t3"))] {
            session_in(&mut state).on_net(NetEvent::Event(Box::new(ServerEvent::Thread {
                thread_id: THREAD.into(),
                seq,
                event: ThreadEvent::ItemAdded { item },
            })));
        }
        session_in(&mut state).take_outbox();
        state.confirm = None;
        confirmed(&mut state, ChatConfirm::Edit(edit));
        let outbox = session_in(&mut state).take_outbox();
        assert_eq!(methods(&outbox), ["threads.rollback"]);
        assert_eq!(outbox[0].params["lastSeenUserMessageId"], "u2");
    }

    #[test]
    fn the_rewind_dialog_offers_close_while_the_rewind_runs() {
        let running = rewind_text(&RewindPhase::Rewinding);
        assert_eq!(running.dismiss, "关闭");
        assert_eq!(running.confirm, Some(("正在恢复…", false)));
        assert!(running.body.contains("不会停止"), "{}", running.body);
        // Before anything changed on the computer, closing cancels.
        assert_eq!(rewind_text(&RewindPhase::Checking).dismiss, "取消");
        assert_eq!(rewind_text(&RewindPhase::Ready(None)).dismiss, "取消");
        assert_eq!(rewind_text(&RewindPhase::Skipped(1)).dismiss, "关闭");

        // Closing the dialog of a running rewind and opening it again shows the same rewind,
        // asks nothing new, and keeps the composer locked.
        let mut state = chatting(summary(ThreadStatus::Idle), history());
        let session = session_in(&mut state);
        session.begin_rewind("u2").unwrap();
        session.take_outbox();
        let thread = session.thread.as_mut().unwrap();
        let rewind = thread.ops.rewind.as_mut().unwrap();
        rewind.phase = RewindPhase::Ready(None);
        session.confirm_rewind().unwrap();
        assert_eq!(methods(&session.take_outbox()), ["threads.rewindFiles"]);
        assert!(close_panel(&mut state));
        dispatch(&mut state, ChatAction::Rewind("u1".into()));
        let session = state.session_mut().unwrap();
        let shown = session.thread.as_ref().unwrap().ops.rewind.clone().unwrap();
        assert_eq!(shown.phase, RewindPhase::Rewinding);
        assert_eq!(rewind_text(&shown.phase).dismiss, "关闭");
        assert!(session.take_outbox().is_empty());
        assert!(session.thread.as_ref().unwrap().ops.restoring());
    }

    #[test]
    fn sub_conversations_offer_the_next_page() {
        let mut state = chatting(summary(ThreadStatus::Idle), history());
        let session = session_in(&mut state);
        session.show_children();
        let ask = session.take_outbox();
        let child = |id: &str| ThreadSummary {
            id: id.into(),
            ..summary(ThreadStatus::Idle)
        };
        session.on_net(NetEvent::Reply {
            id: ask[0].id,
            result: Ok(Reply::ThreadsList(
                arco_mobile_core::proto::rpc::ThreadsListResult {
                    threads: vec![child("fake:c1")],
                    next_cursor: Some("page-2".into()),
                },
            )),
        });
        let more = |state: &AppState| {
            let (_, rows) = children_rows(state.session().unwrap());
            rows.iter().any(|row| {
                matches!(
                    row,
                    SheetRow::Choice {
                        action: AppAction::Chat(ChatAction::MoreChildren),
                        ..
                    }
                )
            })
        };
        assert!(more(&state));
        dispatch(&mut state, ChatAction::MoreChildren);
        assert_eq!(
            methods(&session_in(&mut state).take_outbox()),
            ["threads.list"]
        );
        // While the page loads there is nothing more to ask.
        assert!(!more(&state));
    }

    #[test]
    fn stale_find_matches_are_neither_listed_nor_jumped_to() {
        let mut state = chatting(summary(ThreadStatus::Idle), history());
        let session = session_in(&mut state);
        session.open_find();
        let find = session.thread.as_mut().unwrap().ops.find.as_mut().unwrap();
        // Matches of "First" while the field holds "Second".
        find.query = "Second".into();
        find.matched = "First".into();
        find.matches = vec![ThreadFindMatch {
            item_id: "u1".into(),
            ordinal: 1,
            count: 1,
        }];
        assert!(find_rows(state.session().unwrap(), 40).is_empty());
        dispatch(
            &mut state,
            ChatAction::Jump {
                item_id: "u1".into(),
                ordinal: 1,
            },
        );
        assert_eq!(session_in(&mut state).take_jump(), None);
    }

    #[test]
    fn a_failure_counts_as_seen_only_on_the_chat_screen_and_once() {
        let mut failed = summary(ThreadStatus::Error);
        failed.unseen_failure_id = Some("failure-1".into());
        let mut state = chatting(failed, history());
        // On the file page the conversation is open but out of view.
        state.screen = Screen::Files;
        assert!(!failure_in_view(&state));
        // A picture over the conversation hides it too, and so does a sheet.
        state.screen = Screen::Chat;
        state.viewer = Some(crate::state::ImageKey::Preview);
        assert!(!failure_in_view(&state));
        state.viewer = None;
        state.picker = Some(Picker::Chat(ChatSheet::Menu));
        assert!(!failure_in_view(&state));
        state.picker = None;
        // The side question panel and the rewind dialog cover the end of the conversation.
        session_in(&mut state).open_side();
        assert_eq!(failure_seen(&state, true), None);
        session_in(&mut state).close_side();
        session_in(&mut state).begin_rewind("u2").unwrap();
        assert_eq!(failure_seen(&state, true), None);
        session_in(&mut state).close_rewind();
        session_in(&mut state).take_outbox();
        // Back on the conversation, read higher up, the failure at the end is not seen yet.
        assert!(failure_in_view(&state));
        assert_eq!(failure_seen(&state, false), None);
        // At the end it is seen, once; an acknowledgement for another failure does nothing.
        let seen = failure_seen(&state, true).unwrap();
        assert_eq!(seen, "failure-1");
        dispatch(&mut state, ChatAction::SeenFailure("failure-0".into()));
        assert!(session_in(&mut state).take_outbox().is_empty());
        dispatch(&mut state, ChatAction::SeenFailure(seen.clone()));
        dispatch(&mut state, ChatAction::SeenFailure(seen));
        let outbox = session_in(&mut state).take_outbox();
        assert_eq!(methods(&outbox), ["threads.acknowledgeFailure"]);
        assert!(!failure_in_view(&state));
    }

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
                delegated: false,
            }),
            child_count: 2,
            model: None,
            archived: false,
            pinned: false,
            internal: false,
            unseen_failure_id: None,
            can_accept_direct_input: None,
            parent_led: false,
            after_answer: None,
            last_turn: None,
        };
        let mut session = Session::new("device");
        session.open_thread("fake:a");
        session.thread.as_mut().unwrap().summary = Some(summary);
        let (title, rows) = menu_rows(&session);
        assert_eq!(title, "Title");
        // Find, the user's messages and the usage are always there; the agent is unknown, so no
        // side question or fork.
        let rows: Vec<&SheetRow> = rows
            .iter()
            .filter(|row| !matches!(row, SheetRow::Divider))
            .collect();
        assert!(matches!(
            tap(rows[0]),
            AppAction::Chat(ChatAction::OpenFind)
        ));
        assert!(matches!(tap(rows[1]), AppAction::Chat(ChatAction::Prompts)));
        assert!(matches!(
            tap(rows[2]),
            AppAction::Work(WorkAction::OpenThreadUsage)
        ));
        assert!(
            rows.iter()
                .any(|row| matches!(tap(row), AppAction::OpenThread(id) if id == "fake:parent"))
        );
        assert!(rows.iter().any(|row| matches!(row,
            SheetRow::Link { value, action: AppAction::Chat(ChatAction::Children), .. } if value == "2")));
        // Then the list's management of the conversation; a sub-conversation is not pinned.
        let work: Vec<&WorkAction> = rows[5..]
            .iter()
            .map(|row| match tap(row) {
                AppAction::Work(action) => action,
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
    fn a_message_that_somebody_else_wrote_says_so() {
        let parent = MessageSource::Parent {
            thread_id: "claude:parent".into(),
        };
        let news = MessageSource::Arco {
            children: Vec::new(),
        };
        let mut titles = Vec::new();
        for source in [None, Some(parent), Some(news)] {
            let mut items = history();
            let ItemKind::UserMessage { from, .. } = &mut items[0].kind else {
                panic!("the first item is a message");
            };
            *from = source;
            let state = chatting(summary(ThreadStatus::Idle), items);
            titles.push(item_rows(state.session().unwrap(), "u1").0);
        }
        assert_eq!(titles, ["你的消息", "父会话的消息", "Arco 的通知"]);
    }

    #[test]
    fn the_users_messages_are_listed_from_the_latest_and_lead_back_to_them() {
        let mut items = history();
        let from = Some(MessageSource::Arco {
            children: Vec::new(),
        });
        let content = vec![ContentBlock::Text {
            text: "[Arco] A child session ended".into(),
        }];
        items.push(item("n1", 5, "t3", ItemKind::UserMessage { content, from }));
        let mut state = chatting(summary(ThreadStatus::Idle), items);
        state.picker = Some(Picker::Chat(ChatSheet::Menu));
        assert!(dispatch(&mut state, ChatAction::Prompts).is_none());
        assert_eq!(state.picker, Some(Picker::Chat(ChatSheet::Prompts)));
        let (_, rows) = prompt_rows(state.session().unwrap());
        let titles: Vec<&str> = rows
            .iter()
            .filter_map(|row| match row {
                SheetRow::Choice { title, .. } => Some(title.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(titles, ["Second", "First"]);
        let AppAction::Chat(first) = tap(&rows[1]).clone() else {
            panic!("{:?}", rows[1]);
        };
        dispatch(&mut state, first);
        assert_eq!(state.picker, None);
        assert_eq!(session_in(&mut state).take_jump().as_deref(), Some("u1"));
    }

    #[test]
    fn the_side_panel_grows_with_what_wraps() {
        let answer = |text: &str| vec![SideRow::Answer(text.to_owned())];
        let one = side_height(&answer("short"), 40);
        // Forty Chinese characters take two lines of forty columns, a blank line one more.
        let wide = "\u{5b57}".repeat(40);
        assert_eq!(side_height(&answer(&wide), 40) - one, 25.0);
        assert_eq!(side_height(&answer("a\n\nb"), 40) - one, 50.0);
        assert_eq!(side_height(&[], 40), 0.0);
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
