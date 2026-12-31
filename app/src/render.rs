//! Text and layout of timeline lines. Pure functions, so the wording and grouping are tested
//! without a window.

use std::{
    borrow::Cow,
    collections::{HashSet, VecDeque},
    ops::Range,
};

use arco_mobile_core::{
    media,
    proto::{
        ContentBlock, InteractionRequest, Item, ItemKind, PermissionOptionKind, PlanEntry,
        PlanStatus, RequestBody, RequestResolution, StopReason, ToolCall, ToolContent, ToolKind,
        ToolStatus,
    },
    tr, trf,
};

/// Long tool output is cut for display; the full text stays on the host.
pub const DETAIL_LIMIT: usize = 16 * 1024;

/// What a user message shows: its text, then the files it mentioned. Images it carries show as
/// pictures; one the host only names by address is marked in the text.
pub fn user_content(content: &[ContentBlock]) -> (String, String) {
    user_content_parts(content, true)
}

pub fn user_content_for_transcript(content: &[ContentBlock]) -> (String, String) {
    user_content_parts(content, false)
}

#[derive(Debug, PartialEq, Eq)]
pub struct QuestionAnswer {
    pub question: String,
    pub answer: String,
}

/// Recognize complete Codex option replies in replayed content. History and edits keep the source.
pub fn question_answers(content: &[ContentBlock]) -> Option<Vec<QuestionAnswer>> {
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Answer {
        question_item_id: String,
        question: Option<String>,
        answer: String,
    }

    const OPEN: &str = "<send_user_message_question_reply>";
    const CLOSE: &str = "</send_user_message_question_reply>";
    let source = match content {
        [ContentBlock::Text { text }] => Cow::Borrowed(text.as_str()),
        blocks => {
            let mut text = String::new();
            for block in blocks {
                let ContentBlock::Text { text: part } = block else {
                    return None;
                };
                if text.len() + part.len() > 256 * 1024 {
                    return None;
                }
                text.push_str(part);
            }
            Cow::Owned(text)
        }
    };
    if source.len() > 256 * 1024 || !source.contains(OPEN) {
        return None;
    }
    let mut text = source.trim();
    if let Some(inner) = text.strip_prefix("<subagent_notification>")
        .and_then(|value| value.strip_suffix("</subagent_notification>"))
    {
        text = inner.trim();
    }
    // Kettu can put explicitly marked context in front of an answer in the saved transcript.
    while let Some((opening, body)) = text.strip_prefix('<').and_then(|text| text.split_once('>')) {
        let tag = opening.split_ascii_whitespace().next()?;
        if !matches!(tag, "kettu-guide" | "kettu-memory" | "kettu-role" | "kettu-workspace" | "kettu-bot-context") {
            break;
        }
        text = body.split_once(&format!("</{tag}>"))?.1.trim_start();
    }
    let mut visible = Vec::new();
    while !text.is_empty() {
        let body = text.strip_prefix(OPEN)?;
        let mut values = serde_json::Deserializer::from_str(body).into_iter::<Vec<Answer>>();
        let rows = values.next()?.ok()?;
        text = body[values.byte_offset()..].trim_start().strip_prefix(CLOSE)?.trim_start();
        if rows.is_empty() || visible.len() + rows.len() > 64 {
            return None;
        }
        for row in rows {
            let (tool, id, _): (String, String, u32) = serde_json::from_str(&row.question_item_id).ok()?;
            if tool != "request_user_input_async" || id.is_empty() || row.answer.trim().is_empty() {
                return None;
            }
            visible.push(QuestionAnswer {
                question: row.question.unwrap_or_default(),
                answer: row.answer,
            });
        }
    }
    (!visible.is_empty()).then_some(visible)
}

fn question_answer_text(content: &[ContentBlock]) -> Option<String> {
    Some(question_answers(content)?.into_iter().map(|pair| {
        if pair.question.is_empty() { pair.answer } else { format!("{}\n{}", pair.question, pair.answer) }
    }).collect::<Vec<_>>().join("\n\n"))
}

#[cfg(test)]
#[test]
fn codex_question_answers_show_without_the_transport_envelope() {
    let text = r#"<send_user_message_question_reply>
[{"questionItemId":"[\"request_user_input_async\",\"call_demo\",0]","question":"Choose a color","answer":"Blue"},
{"questionItemId":"[\"request_user_input_async\",\"call_demo\",1]","question":"选择形状","answer":"圆形"}]
</send_user_message_question_reply>"#;
    let block = |text: &str| ContentBlock::Text { text: text.into() };
    let content = [block(text)];
    assert_eq!(
        question_answer_text(&content).as_deref(),
        Some("Choose a color\nBlue\n\n选择形状\n圆形")
    );
    assert_eq!(user_content(&content).0, text);
    assert!(question_answer_text(&[block(&format!("Example:\n{text}"))]).is_none());
    assert!(question_answer_text(&[block(&text.replace("request_user_input_async", "other"))]).is_none());
    assert!(question_answer_text(&[block(text), block("Some text")]).is_none());
}

#[cfg(test)]
#[test]
fn replayed_question_answers_accept_split_blocks_and_marked_context() {
    let text = r#"<subagent_notification>
<kettu-role name="review">Background context</kettu-role>
<send_user_message_question_reply>[{"questionItemId":"[\"request_user_input_async\",\"call_old\",2]","answer":"Use option B","source":"history"}]</send_user_message_question_reply>
</subagent_notification>"#;
    let block = |text: &str| ContentBlock::Text { text: text.into() };
    let split = text.find("option B").unwrap();
    let (start, end) = text.split_at(split);
    assert_eq!(
        question_answers(&[block(start), block(end)]).unwrap(),
        [QuestionAnswer { question: String::new(), answer: "Use option B".into() }]
    );
    let json = text.lines().nth(2).unwrap()
        .trim_start_matches("<send_user_message_question_reply>")
        .trim_end_matches("</send_user_message_question_reply>");
    assert!(question_answers(&[block(json)]).is_none());
}

fn user_content_parts(content: &[ContentBlock], mark_inline_images: bool) -> (String, String) {
    let mut text = Vec::new();
    let mut files = Vec::new();
    for block in content {
        match block {
            ContentBlock::Text { text: body } if !body.trim().is_empty() => {
                text.push(body.as_str())
            }
            ContentBlock::Text { .. } => {}
            ContentBlock::Image { data, .. } => {
                if mark_inline_images || data.is_none() {
                    text.push(tr!("［图片］", "[image]"));
                }
            }
            ContentBlock::File { path, name } => {
                files.push(name.clone().unwrap_or_else(|| path.clone()));
            }
        }
    }
    let files = if files.is_empty() {
        String::new()
    } else {
        files.join(", ")
    };
    (text.join("\n\n"), files)
}

/// One line of the conversation list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Line {
    /// Older history loads above.
    Older,
    /// A user message, agent reply, plan, request, notice or turn end; of a long message, its
    /// first part.
    Item(usize),
    /// A later part of a long user message or agent reply (see [`crate::text`]).
    Part {
        index: usize,
        part: usize,
        last: bool,
    },
    /// Two or more reasoning and tool steps in a row, folded into one line. `items[first..end]`
    /// holds them; empty replies between them stay hidden.
    Work { first: usize, end: usize },
    /// One reasoning or tool step: on its own, or inside an expanded work line. Expanded, it
    /// shows the first part of its output.
    Step { index: usize, grouped: bool },
    /// A later part of an expanded step's output.
    StepPart {
        index: usize,
        part: usize,
        grouped: bool,
    },
    /// The agent works and nothing streams yet.
    Working,
}

fn is_step(item: &Item) -> bool {
    matches!(
        item.kind,
        ItemKind::Reasoning { .. } | ItemKind::ToolCall(_)
    )
}

/// Suppress only routine submit acknowledgements. Never match user text,
/// tool output, warnings, failures or notices with additional information.
fn is_silent(item: &Item) -> bool {
    match &item.kind {
        ItemKind::AgentMessage {
            text,
            streaming: false,
        } => text.trim().is_empty(),
        ItemKind::Notice {
            level: arco_mobile_core::proto::NoticeLevel::Info,
            text,
            detail,
        } => {
            matches!(
                text.as_str(),
                "Codex hook userPromptSubmit: started"
                    | "Codex hook userPromptSubmit: completed"
                    | "Codex hook sessionStart: started"
                    | "Codex hook sessionStart: completed"
            ) && detail.as_ref().is_none_or(|detail| {
                // A completed hook may still carry feedback or a warning.
                // Keep unfamiliar payloads visible and never print raw hook data.
                let Some(run) = detail.get("run").filter(|value| value.is_object()) else {
                    return false;
                };
                match run.get("entries") {
                    None => !text.starts_with("Codex hook sessionStart:"),
                    Some(entries) => entries.as_array().is_some_and(|entries| {
                        entries.iter().all(|entry| {
                            entry["text"].as_str().is_some_and(|text| text.trim().is_empty())
                        })
                    }),
                }
            })
        }
        _ => false,
    }
}

/// Give known Codex events short labels and include explicit hook feedback.
pub fn notice_text<'a>(text: &'a str, detail: Option<&serde_json::Value>) -> Cow<'a, str> {
    let title = match text {
        "Codex compacted the context" => tr!("已压缩会话上下文", "Conversation context compacted"),
        "Codex hook preToolUse: blocked" => tr!("工具调用被 Hook 拦截", "Tool call blocked by a hook"),
        _ => text,
    };
    if !text.starts_with("Codex hook ") {
        return Cow::Borrowed(title);
    }
    let Some(entries) = detail.and_then(|detail| detail["run"]["entries"].as_array()) else {
        return Cow::Borrowed(title);
    };
    let mut body = Cow::Borrowed(title);
    for entry in entries {
        let visible = matches!(entry["kind"].as_str(), Some("feedback" | "warning" | "error" | "stop"));
        if visible
            && let Some(line) = entry["text"].as_str().map(str::trim).filter(|s| !s.is_empty())
        {
            let text = body.to_mut();
            text.push('\n');
            text.push_str(line);
        }
    }
    body
}

/// A silent acknowledgement after a live step must not add a second status.
pub fn needs_working_row(items: &VecDeque<Item>, working: bool) -> bool {
    working
        && !items
            .iter()
            .rev()
            .find(|item| !is_silent(item))
            .is_some_and(is_live)
}

/// The key under which a work line is expanded.
pub fn work_key(first: &Item) -> String {
    format!("work:{}", first.id)
}

/// Groups the timeline like Kettu's conversation: consecutive reasoning and tool calls fold
/// into one work line that lists its steps when expanded, while messages, plans, requests,
/// notices and turn ends keep a line each. `parts` gives how many parts a message's text takes
/// and `step_parts` how many an expanded step's output takes; each further part is a line of its
/// own, so no row lays out more text than the glyph atlas holds.
pub fn lines(
    items: &VecDeque<Item>,
    older: bool,
    working: bool,
    expanded: &HashSet<String>,
    parts: impl Fn(usize) -> usize,
    step_parts: impl Fn(usize) -> usize,
) -> Vec<Line> {
    let mut lines = Vec::with_capacity(items.len() + 2);
    if older {
        lines.push(Line::Older);
    }
    append_lines(
        &mut lines,
        items,
        0..items.len(),
        expanded,
        parts,
        step_parts,
    );
    if needs_working_row(items, working) {
        lines.push(Line::Working);
    }
    lines
}

/// Steps can group across entries that have no visible row.
pub fn joins_work(item: &Item) -> bool {
    is_step(item) || is_silent(item)
}

pub fn affected(items: &VecDeque<Item>, index: usize) -> Range<usize> {
    let mut range = index..index + 1;
    while range.start > 0 && joins_work(&items[range.start - 1]) {
        range.start -= 1;
    }
    while range.end < items.len() && joins_work(&items[range.end]) {
        range.end += 1;
    }
    range
}

/// Rows are ordered by their source index, including the header of an expanded group.
pub fn row_start(lines: &[Line], index: usize) -> usize {
    lines.partition_point(|&line| match line {
        Line::Older => true,
        Line::Working => false,
        _ => shows(line).is_some_and(|(at, _, _)| at < index),
    })
}

pub fn append_lines(
    lines: &mut Vec<Line>,
    items: &VecDeque<Item>,
    range: Range<usize>,
    expanded: &HashSet<String>,
    parts: impl Fn(usize) -> usize,
    step_parts: impl Fn(usize) -> usize,
) {
    let push_step = |lines: &mut Vec<Line>, index: usize, grouped: bool| {
        lines.push(Line::Step { index, grouped });
        if expanded.contains(&items[index].id) {
            for part in 1..step_parts(index) {
                lines.push(Line::StepPart {
                    index,
                    part,
                    grouped,
                });
            }
        }
    };
    let mut index = range.start;
    while index < range.end {
        let item = &items[index];
        if !is_step(item) {
            if !is_silent(item) {
                lines.push(Line::Item(index));
                let count = parts(index);
                for part in 1..count {
                    lines.push(Line::Part {
                        index,
                        part,
                        last: part + 1 == count,
                    });
                }
            }
            index += 1;
            continue;
        }
        let first = index;
        while index < range.end && joins_work(&items[index]) {
            index += 1;
        }
        let end = index;
        let steps: Vec<usize> = (first..end).filter(|&at| is_step(&items[at])).collect();
        if let [only] = steps[..] {
            push_step(lines, only, false);
        } else {
            lines.push(Line::Work { first, end });
            if expanded.contains(&work_key(item)) {
                for step in steps {
                    push_step(lines, step, true);
                }
            }
        }
    }
}

/// The item still streams or runs, so it shows the activity itself.
pub fn is_live(item: &Item) -> bool {
    match &item.kind {
        ItemKind::AgentMessage { streaming, .. } | ItemKind::Reasoning { streaming, .. } => {
            *streaming
        }
        ItemKind::ToolCall(call) => {
            matches!(call.status, ToolStatus::InProgress | ToolStatus::Pending)
        }
        _ => false,
    }
}

/// What a line shows, to find the same line again after the lines change: the item, which part
/// of its text, and whether it is the folded work line that starts with that item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Anchor {
    pub item_id: String,
    pub part: usize,
    pub work: bool,
}

/// The item, part and work flag a line shows.
fn shows(line: Line) -> Option<(usize, usize, bool)> {
    match line {
        Line::Item(index) | Line::Step { index, .. } => Some((index, 0, false)),
        Line::Part { index, part, .. } | Line::StepPart { index, part, .. } => {
            Some((index, part, false))
        }
        Line::Work { first, .. } => Some((first, 0, true)),
        Line::Older | Line::Working => None,
    }
}

fn anchor_at(lines: &[Line], items: &VecDeque<Item>, at: usize) -> Option<Anchor> {
    let (index, part, work) = shows(*lines.get(at)?)?;
    Some(Anchor {
        item_id: items.get(index)?.id.clone(),
        part,
        work,
    })
}

/// The anchor of the line at `at`. The "earlier messages" line at the top and the working line
/// at the end show no item, so they take the content line next to them.
pub fn anchor(lines: &[Line], items: &VecDeque<Item>, at: usize) -> Option<Anchor> {
    match lines.get(at)? {
        Line::Older => anchor_at(lines, items, at + 1),
        Line::Working => anchor_at(lines, items, at.checked_sub(1)?),
        _ => anchor_at(lines, items, at),
    }
}

/// Where the anchored line is now. A part that no longer exists falls back to the last part of
/// the same item.
pub fn find(lines: &[Line], items: &VecDeque<Item>, anchor: &Anchor) -> Option<usize> {
    let mut best: Option<(usize, usize)> = None;
    for (at, line) in lines.iter().enumerate() {
        let Some((index, part, work)) = shows(*line) else {
            continue;
        };
        if work != anchor.work
            || items
                .get(index)
                .is_none_or(|item| item.id != anchor.item_id)
        {
            continue;
        }
        if part == anchor.part {
            return Some(at);
        }
        if part < anchor.part && best.is_none_or(|(_, best)| part > best) {
            best = Some((at, part));
        }
    }
    best.map(|(at, _)| at)
}

/// The icon of a work step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepIcon {
    Thought,
    Command,
    File,
    Edit,
    Tool,
}

/// How a step's state reads, and its color.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Muted,
    Active,
    Danger,
}

pub fn step_icon(item: &Item) -> StepIcon {
    match &item.kind {
        ItemKind::Reasoning { .. } => StepIcon::Thought,
        ItemKind::ToolCall(call) => match call.kind {
            ToolKind::Execute => StepIcon::Command,
            ToolKind::Read | ToolKind::Search => StepIcon::File,
            ToolKind::Edit | ToolKind::Delete | ToolKind::Move => StepIcon::Edit,
            ToolKind::Think => StepIcon::Thought,
            ToolKind::Fetch | ToolKind::Agent | ToolKind::Mcp | ToolKind::Other => StepIcon::Tool,
        },
        _ => StepIcon::Tool,
    }
}

/// A step's one-line title and its state, if it is not simply done.
pub fn step_line(item: &Item) -> (String, Option<(&'static str, Tone)>) {
    match &item.kind {
        ItemKind::Reasoning { text, streaming } => {
            let title = thought_heading(text)
                .map(str::to_owned)
                .unwrap_or_else(|| tr!("思考过程", "Thinking").to_owned());
            let state = streaming.then_some((tr!("思考中", "Thinking"), Tone::Active));
            (title, state)
        }
        ItemKind::ToolCall(call) => {
            let state = match call.status {
                ToolStatus::Completed => None,
                ToolStatus::InProgress => Some((tr!("运行中", "Running"), Tone::Active)),
                ToolStatus::Pending => Some((tr!("等待中", "Waiting"), Tone::Muted)),
                ToolStatus::Failed => Some((tr!("失败", "Failed"), Tone::Danger)),
                ToolStatus::Cancelled => Some((tr!("已取消", "Cancelled"), Tone::Muted)),
            };
            (tool_title(call).to_owned(), state)
        }
        _ => (String::new(), None),
    }
}

/// The first bold line or heading of a reasoning text, which agents use as its title.
fn thought_heading(text: &str) -> Option<&str> {
    let line = text.lines().map(str::trim).find(|line| !line.is_empty())?;
    let heading = line.trim_start_matches('#').trim();
    let heading = heading
        .strip_prefix("**")
        .and_then(|rest| rest.strip_suffix("**"))
        .unwrap_or(heading);
    (!heading.is_empty() && heading.chars().count() <= 80).then_some(heading)
}

fn tool_title(call: &ToolCall) -> &str {
    let title = if call.title.trim().is_empty() {
        call.name.as_deref().unwrap_or(tr!("工具", "Tool"))
    } else {
        call.title.as_str()
    };
    first_line(title.trim())
}

/// What a folded work line says: the running step, or what the steps did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkSummary {
    pub text: String,
    pub icon: StepIcon,
    pub live: bool,
    pub failed: bool,
}

pub fn work_summary<'a>(steps: impl Iterator<Item = &'a Item>) -> WorkSummary {
    let mut thought = false;
    let mut counts = [0usize; 6];
    let mut failed = 0;
    let mut live: Option<&Item> = None;
    let mut icon = None;
    let mut tool_icon = None;
    for item in steps.filter(|item| is_step(item)) {
        if is_live(item) {
            live = Some(item);
        }
        icon.get_or_insert(step_icon(item));
        match &item.kind {
            ItemKind::Reasoning { .. } => thought = true,
            ItemKind::ToolCall(call) => {
                if call.status == ToolStatus::Failed {
                    failed += 1;
                }
                let slot = match call.kind {
                    ToolKind::Read => 0,
                    ToolKind::Search => 1,
                    ToolKind::Edit | ToolKind::Delete | ToolKind::Move => 2,
                    ToolKind::Execute => 3,
                    ToolKind::Think => {
                        thought = true;
                        continue;
                    }
                    ToolKind::Agent => 4,
                    ToolKind::Fetch | ToolKind::Mcp | ToolKind::Other => 5,
                };
                counts[slot] += 1;
                tool_icon.get_or_insert(step_icon(item));
            }
            _ => {}
        }
    }
    let icon = live
        .map(step_icon)
        .or(tool_icon)
        .or(icon)
        .unwrap_or(StepIcon::Tool);
    if let Some(item) = live {
        let (title, _) = step_line(item);
        let text = match &item.kind {
            ItemKind::Reasoning { .. } => tr!("正在思考…", "Thinking…").to_owned(),
            _ => trf!("正在运行：{title}", "Running: {title}"),
        };
        return WorkSummary {
            text,
            icon,
            live: true,
            failed: failed > 0,
        };
    }
    let mut parts: Vec<String> = Vec::new();
    if thought && counts.iter().all(|&count| count == 0) {
        parts.push(tr!("思考", "Thought").to_owned());
    }
    let phrases = [
        |n: usize| trf!("读取 {n} 个文件", "read {n} file(s)"),
        |n: usize| trf!("搜索 {n} 次", "{n} search(es)"),
        |n: usize| trf!("修改 {n} 处", "{n} edit(s)"),
        |n: usize| trf!("运行 {n} 条命令", "ran {n} command(s)"),
        |n: usize| trf!("{n} 个子任务", "{n} sub-task(s)"),
        |n: usize| trf!("调用 {n} 个工具", "{n} tool call(s)"),
    ];
    for (count, phrase) in counts.into_iter().zip(phrases) {
        if count > 0 {
            parts.push(phrase(count));
        }
    }
    if failed > 0 {
        parts.push(trf!("{failed} 个失败", "{failed} failed"));
    }
    WorkSummary {
        text: parts.join(" · "),
        icon,
        live: false,
        failed: failed > 0,
    }
}

/// These markers can rewrite previously shown text, so a reply containing one
/// uses the full Markdown conversion. Look behind the delta for a split marker.
pub fn can_append_reply(source: &str, from: usize) -> bool {
    const CITATION_END: &str = "</oai-mem-citation>";
    let start = source.floor_char_boundary(from.saturating_sub(CITATION_END.len() - 1));
    let tail = &source[start..];
    !tail.contains(['|', '\r'])
        && [CITATION_END, "![", "](", "] ", "###", "```", "~~~"]
            .iter()
            .all(|marker| !tail.contains(marker))
}

/// Agent Markdown reshaped for the phone's Markdown view, which draws no tables and writes
/// images out as raw links: a table becomes a list with one item per row, an image becomes a
/// short marker (pictures the message carries show under its text, numbered like their markers),
/// headings below `##` read as `##` so none is smaller than the text, and task boxes become ○
/// and ✓ (the phone fonts have no ☐, and ☑ comes out as a color emoji). Code passes through.
pub fn agent_markdown(text: &str) -> Cow<'_, str> {
    let marked = images_as_markers(text);
    let plain = !marked.contains('|') && !marked.contains("###") && !marked.contains("] ");
    if plain {
        return marked;
    }
    let lines: Vec<&str> = marked.lines().collect();
    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    let mut fence: Option<&str> = None;
    let mut index = 0;
    while index < lines.len() {
        let line = lines[index];
        let trimmed = line.trim_start();
        if let Some(marker) = fence {
            if trimmed.starts_with(marker) {
                fence = None;
            }
            out.push(line.to_owned());
            index += 1;
            continue;
        }
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fence = Some(&trimmed[..3]);
            out.push(line.to_owned());
            index += 1;
            continue;
        }
        if let Some(consumed) = table(&lines[index..], &mut out) {
            index += consumed;
            continue;
        }
        out.push(inline_fixes(line));
        index += 1;
    }
    Cow::Owned(out.join("\n"))
}

/// Headings and task boxes of one line outside code.
fn inline_fixes(line: &str) -> String {
    let trimmed = line.trim_start();
    let indent = &line[..line.len() - trimmed.len()];
    let hashes = trimmed.bytes().take_while(|&byte| byte == b'#').count();
    let line = if (3..=6).contains(&hashes) && trimmed[hashes..].starts_with(' ') {
        format!("{indent}##{}", &trimmed[hashes..])
    } else {
        line.to_owned()
    };
    task_box(&line)
}

fn task_box(line: &str) -> String {
    let trimmed = line.trim_start();
    let indent = &line[..line.len() - trimmed.len()];
    for bullet in ["- ", "* ", "+ "] {
        if let Some(rest) = trimmed.strip_prefix(bullet) {
            if let Some(rest) = rest.strip_prefix("[ ] ") {
                return format!("{indent}{bullet}○ {rest}");
            }
            if let Some(rest) = rest
                .strip_prefix("[x] ")
                .or_else(|| rest.strip_prefix("[X] "))
            {
                return format!("{indent}{bullet}✓ {rest}");
            }
        }
    }
    line.to_owned()
}

/// Every `![alt](target)` outside code as a marker that stays in the text: `［图片 1］` for a
/// picture the message carries (shown under the text in the same order, or left as the marker
/// when it cannot be shown), `［图片：alt］` for one it only names. The same scan finds the
/// pictures the row shows, so marker and picture always agree.
fn images_as_markers(text: &str) -> Cow<'_, str> {
    let spans = media::markdown_image_spans(text);
    if spans.is_empty() {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    let mut pictures = 0;
    for span in spans {
        out.push_str(&text[last..span.start]);
        if media::data_uri(span.target).is_some() {
            pictures += 1;
            out.push_str(&trf!("［图片 {pictures}］", "[image {pictures}]"));
        } else {
            let target = span.target;
            let name = if span.alt.is_empty() {
                target
                    .rsplit(['/', '\\'])
                    .next()
                    .unwrap_or(target)
                    .split(['?', '#'])
                    .next()
                    .unwrap_or_default()
            } else {
                span.alt
            };
            out.push_str(&trf!("［图片：{name}］", "[image: {name}]"));
        }
        last = span.end;
    }
    out.push_str(&text[last..]);
    Cow::Owned(out)
}

/// A table at the start of `lines`, written into `out` as a list. Returns the lines it took.
fn table(lines: &[&str], out: &mut Vec<String>) -> Option<usize> {
    let header = cells(lines.first()?)?;
    let rule = cells(lines.get(1)?)?;
    let is_rule = |cell: &String| {
        let cell = cell.trim();
        !cell.is_empty() && cell.trim_matches(':').chars().all(|ch| ch == '-')
    };
    if rule.len() != header.len() || !rule.iter().all(is_rule) {
        return None;
    }
    let mut taken = 2;
    let mut rows = Vec::new();
    while let Some(line) = lines.get(taken)
        && let Some(row) = cells(line)
    {
        rows.push(row);
        taken += 1;
    }
    if out.last().is_some_and(|line| !line.trim().is_empty()) {
        out.push(String::new());
    }
    // Two-column checklists have one shared heading and a leading status.
    // Other tables keep all cell labels, values and formatting.
    if header.len() == 2 && !rows.is_empty() && rows.iter().all(|row| {
        row.len() == 2 && !row[0].trim().is_empty() && matches!(row[1].trim(), "✅" | "❌")
    }) {
        out.push(format!("**{} · {}**", header[0].trim(), header[1].trim()));
        out.push(String::new());
        for row in rows {
            let mark=if row[1].trim()=="✅" {"✓"} else {"×"};
            out.push(format!("- {mark} {}",row[0].trim()));
        }
        out.push(String::new());
        return Some(taken);
    }
    let colon = tr!("：", ": ");
    if rows.is_empty() {
        let names: Vec<&str> = header.iter().map(|name| name.trim()).collect();
        out.push(format!("**{}**", names.join(" · ")));
    }
    for row in rows {
        let mut item = String::from("- ");
        let mut first = true;
        for (position, cell) in row.iter().enumerate() {
            let cell = cell.trim();
            if cell.is_empty() {
                continue;
            }
            let name = header.get(position).map_or("", |name| name.trim());
            if first {
                item.push_str(&format!("**{cell}**"));
                first = false;
            } else if name.is_empty() {
                item.push_str(&format!(" · {cell}"));
            } else {
                item.push_str(&format!(" · {name}{colon}{cell}"));
            }
        }
        out.push(item);
    }
    out.push(String::new());
    Some(taken)
}

/// The cells of a table row, or `None` for a line that is not one. Pipes inside code spans and
/// escaped pipes stay in their cell; `<br>` becomes a separator.
fn cells(line: &str) -> Option<Vec<String>> {
    let line = line.trim();
    if !line.contains('|') || line.starts_with("```") {
        return None;
    }
    let line = line.strip_prefix('|').unwrap_or(line);
    let line = line.strip_suffix('|').unwrap_or(line);
    let mut cells = vec![String::new()];
    let mut code = false;
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '`' => {
                code = !code;
                cells.last_mut()?.push(ch);
            }
            '\\' if chars.peek() == Some(&'|') => {
                cells.last_mut()?.push('|');
                chars.next();
            }
            '|' if !code => cells.push(String::new()),
            _ => cells.last_mut()?.push(ch),
        }
    }
    Some(
        cells
            .into_iter()
            .map(|cell| cell.replace("<br>", " / ").replace("<br/>", " / "))
            .collect(),
    )
}

/// The expanded body of a tool call: terminal output, diffs, text and locations. It is built
/// only up to [`DETAIL_LIMIT`], so a long output costs the same on every draw however much the
/// tool printed.
pub fn tool_details(call: &ToolCall) -> String {
    tool_details_with_images(call, true)
}

pub fn tool_details_for_transcript(call: &ToolCall) -> String {
    tool_details_with_images(call, false)
}

fn tool_details_with_images(call: &ToolCall, mark_images: bool) -> String {
    let mut out = Capped::default();
    let mut has_image = false;
    for content in &call.content {
        if !mark_images && matches!(content, ToolContent::Image { .. }) {
            has_image = true;
            continue;
        }
        if out.full() {
            out.cut = true;
            break;
        }
        if !out.text.is_empty() {
            out.push("\n\n");
        }
        match content {
            ToolContent::Text { text } => out.push(text),
            ToolContent::Diff {
                path,
                old_text,
                new_text,
                unified,
            } => match unified {
                Some(unified) => out.push(unified),
                None => {
                    out.push(&format!("--- {path}\n+++ {path}\n"));
                    let old = old_text.as_deref().unwrap_or_default().lines();
                    let new = new_text.as_deref().unwrap_or_default().lines();
                    let lines = old
                        .map(|line| ('-', line))
                        .chain(new.map(|line| ('+', line)));
                    for (sign, line) in lines {
                        if out.full() {
                            out.cut = true;
                            break;
                        }
                        out.push(&format!("{sign}{line}\n"));
                    }
                }
            },
            ToolContent::Terminal {
                command,
                output,
                output_deferred,
                exit_code,
                ..
            } => {
                if let Some(command) = command {
                    out.push(&format!("$ {command}\n"));
                }
                if output_deferred == &Some(true) {
                    out.push(tr!(
                        "（输出在电脑上，没有加载。）",
                        "(Output is on the host and was not loaded.)"
                    ));
                } else {
                    out.push(output);
                }
                if let Some(code) = exit_code {
                    out.push(&trf!("\n［退出码 {code}］", "\n[exit {code}]"));
                }
            }
            ToolContent::Image { .. } => out.push(tr!("［图片］", "[image]")),
        }
    }
    for location in &call.locations {
        if out.full() {
            out.cut = true;
            break;
        }
        if !out.text.is_empty() {
            out.push("\n");
        }
        match location.line {
            Some(line) => out.push(&format!("{}:{line}", location.path)),
            None => out.push(&location.path),
        }
    }
    if out.text.is_empty() && !has_image {
        out.push(tr!("没有输出。", "No output."));
    }
    out.finish()
}

/// Text built up to [`DETAIL_LIMIT`], remembering whether anything was left out.
#[derive(Default)]
struct Capped {
    text: String,
    cut: bool,
}

impl Capped {
    fn full(&self) -> bool {
        self.text.len() >= DETAIL_LIMIT
    }

    fn push(&mut self, more: &str) {
        let room = DETAIL_LIMIT.saturating_sub(self.text.len());
        if more.len() <= room {
            self.text.push_str(more);
            return;
        }
        let mut end = room;
        while !more.is_char_boundary(end) {
            end -= 1;
        }
        self.text.push_str(&more[..end]);
        self.cut = true;
    }

    fn finish(mut self) -> String {
        if self.cut {
            self.text.push_str(truncated_mark());
        }
        self.text
    }
}

/// The mark under text that was cut.
fn truncated_mark() -> &'static str {
    tr!("\n…（已截断）", "\n… (truncated)")
}

const PLAN_MARKS: [(PlanStatus, &str); 3] = [
    (PlanStatus::Completed, "✓ "),
    (PlanStatus::InProgress, "→ "),
    (PlanStatus::Pending, "○ "),
];

fn plan_step(entry: &PlanEntry) -> String {
    let mark = PLAN_MARKS
        .iter()
        .find(|(status, _)| *status == entry.status);
    format!("{}{}", mark.map_or("", |(_, mark)| mark), entry.content)
}

/// A plan as text, a line for each step after the mark of its state.
pub fn plan_text(entries: &[PlanEntry]) -> String {
    entries.iter().map(plan_step).collect::<Vec<_>>().join("\n")
}

/// The rows of a plan: one for each step, and more for a step too long for one.
pub fn plan_parts(entries: &[PlanEntry]) -> Vec<String> {
    entries
        .iter()
        .flat_map(|entry| crate::text::plain_parts(&plan_step(entry)))
        .collect()
}

/// The state and the text of a row from [`plan_parts`]; no state where a step goes on.
pub fn plan_part(part: &str) -> (Option<PlanStatus>, &str) {
    PLAN_MARKS
        .iter()
        .find_map(|(status, mark)| part.strip_prefix(mark).map(|text| (Some(*status), text)))
        .unwrap_or((None, part))
}

/// "3 / 5" of a plan: done steps and all steps.
pub fn plan_progress(entries: &[PlanEntry]) -> String {
    let done = entries
        .iter()
        .filter(|entry| entry.status == PlanStatus::Completed)
        .count();
    format!("{done} / {}", entries.len())
}

/// The buttons a pending permission request offers, in the agent's order.
pub fn permission_options(request: &InteractionRequest) -> Vec<(String, bool)> {
    match &request.body {
        RequestBody::Permission { options } => options
            .iter()
            .map(|option| {
                let reject = matches!(
                    option.kind,
                    PermissionOptionKind::RejectOnce | PermissionOptionKind::RejectAlways
                );
                (option.label.clone(), reject)
            })
            .collect(),
        RequestBody::Questions { .. } => Vec::new(),
    }
}

/// How an answered request reads afterwards.
pub fn resolution_label(request: &InteractionRequest) -> Option<String> {
    let resolution = request.resolution.as_ref()?;
    Some(match resolution {
        RequestResolution::Cancelled => tr!("已忽略", "Dismissed").to_owned(),
        RequestResolution::Answered { answers } => {
            let answers: Vec<&str> = answers.values().flatten().map(String::as_str).collect();
            if answers.is_empty() {
                tr!("已回答", "Answered").to_owned()
            } else {
                trf!("已回答：{}", "Answered: {}", answers.join("，"))
            }
        }
        RequestResolution::Selected { option_id } => {
            let label = match &request.body {
                RequestBody::Permission { options } => options
                    .iter()
                    .find(|option| &option.id == option_id)
                    .map_or(option_id.as_str(), |option| option.label.as_str()),
                RequestBody::Questions { .. } => option_id.as_str(),
            };
            trf!("已选择：{label}", "Chose: {label}")
        }
    })
}

/// The small line under a finished turn.
pub fn turn_end(
    stop_reason: StopReason,
    duration_ms: Option<u64>,
    tokens: Option<(u64, u64)>,
) -> String {
    let mut parts = vec![
        match stop_reason {
            StopReason::EndTurn => tr!("已完成", "Finished"),
            StopReason::Cancelled => tr!("已停止", "Stopped"),
            StopReason::MaxTokens => tr!("达到输出上限后停止", "Stopped at the output limit"),
            StopReason::Refusal => tr!("模型拒绝了请求", "The model declined"),
            StopReason::Error => tr!("出错结束", "Ended with an error"),
        }
        .to_owned(),
    ];
    if let Some(ms) = duration_ms {
        parts.push(if ms < 60_000 {
            trf!("{:.1} 秒", "{:.1} s", ms as f64 / 1000.0)
        } else {
            trf!(
                "{} 分 {} 秒",
                "{} min {} s",
                ms / 60_000,
                (ms % 60_000) / 1000
            )
        });
    }
    if let Some((input, output)) = tokens {
        parts.push(trf!(
            "输入 {} / 输出 {}",
            "{} in / {} out",
            crate::text::compact(input),
            crate::text::compact(output)
        ));
    }
    parts.join(" · ")
}

/// The item has text to copy, checked without building it: a long message's menu asks on every
/// change, the copy itself only once tapped.
pub fn has_copy_text(item: &Item) -> bool {
    let filled = |text: &str| !text.trim().is_empty();
    match &item.kind {
        ItemKind::UserMessage { content, .. } => content.iter().any(|block| match block {
            ContentBlock::Text { text } => filled(text),
            ContentBlock::Image { .. } => true,
            ContentBlock::File { .. } => false,
        }),
        ItemKind::AgentMessage { text, .. }
        | ItemKind::Reasoning { text, .. }
        | ItemKind::Notice { text, .. } => filled(text),
        ItemKind::ToolCall(call) => filled(&tool_details(call)),
        ItemKind::Plan { entries } => !entries.is_empty(),
        ItemKind::Request(request) => filled(&request.title),
        ItemKind::TurnEnd { .. } => false,
    }
}

/// Plain text of an item for copying.
pub fn copy_text(item: &Item) -> Option<String> {
    match &item.kind {
        ItemKind::UserMessage { content, .. } => {
            Some(question_answer_text(content).unwrap_or_else(|| user_content(content).0))
        }
        ItemKind::AgentMessage { text, .. } | ItemKind::Reasoning { text, .. } => {
            Some(text.clone())
        }
        ItemKind::ToolCall(call) => Some(tool_details(call)),
        ItemKind::Plan { entries } => Some(plan_text(entries)),
        ItemKind::Request(request) => Some(request.title.clone()),
        ItemKind::Notice { text, .. } => Some(text.clone()),
        ItemKind::TurnEnd { .. } => None,
    }
}

pub fn first_line(text: &str) -> &str {
    text.lines().next().unwrap_or_default()
}

/// Cuts at a character boundary and says so.
#[cfg(test)]
pub fn truncate(mut text: String, limit: usize) -> String {
    if text.len() <= limit {
        return text;
    }
    let mut end = limit;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text.truncate(end);
    text.push_str(truncated_mark());
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use arco_mobile_core::proto::{PermissionOption, ToolKind, ToolLocation};
    use std::collections::BTreeMap;

    fn call(content: Vec<ToolContent>) -> ToolCall {
        ToolCall {
            call_id: "c".into(),
            kind: ToolKind::Execute,
            name: Some("shell".into()),
            title: "Run tests\nwith details".into(),
            status: ToolStatus::InProgress,
            input: None,
            output: None,
            content,
            locations: Vec::new(),
            child_thread_ids: Vec::new(),
        }
    }

    #[test]
    fn tool_lines_summarize_and_expand() {
        let terminal = call(vec![ToolContent::Terminal {
            command: Some("cargo test".into()),
            cwd: None,
            output: String::new(),
            output_deferred: Some(true),
            exit_code: Some(0),
        }]);
        let line = item("t", ItemKind::ToolCall(terminal.clone()));
        assert_eq!(
            step_line(&line),
            ("Run tests".to_owned(), Some(("运行中", Tone::Active)))
        );
        assert_eq!(step_icon(&line), StepIcon::Command);
        assert_eq!(
            tool_details(&terminal),
            "$ cargo test\n（输出在电脑上，没有加载。）\n［退出码 0］"
        );
        let diff = call(vec![ToolContent::Diff {
            path: "a.rs".into(),
            old_text: Some("old".into()),
            new_text: Some("new".into()),
            unified: None,
        }]);
        assert_eq!(tool_details(&diff), "--- a.rs\n+++ a.rs\n-old\n+new\n");
        assert_eq!(tool_details(&call(Vec::new())), "没有输出。");
    }

    #[test]
    fn expanded_image_tool_uses_the_preview_instead_of_a_marker() {
        let call = call(vec![ToolContent::Image {
            mime_type: "image/png".into(),
            data: "AAAA".into(),
        }]);
        assert_eq!(tool_details_for_transcript(&call), "");
        assert_eq!(tool_details(&call), "［图片］");
    }

    #[test]
    fn image_tool_locations_remain_visible_without_a_preview() {
        for (status, path) in [
            (ToolStatus::Completed, "/tmp/out.png"),
            (ToolStatus::Failed, "/work/out.png"),
            (ToolStatus::Cancelled, "/work/out.png"),
        ] {
            let mut tool = call(Vec::new());
            tool.name = Some("imageGeneration".into());
            tool.status = status;
            tool.locations.push(ToolLocation {
                path: path.into(),
                line: None,
            });
            assert!(media::tool_image_path("/work", &tool).is_none());
            assert_eq!(tool_details(&tool), path);
        }
    }

    #[test]
    fn huge_tool_output_is_cut_while_it_is_built() {
        let output = "界".repeat(4 * DETAIL_LIMIT);
        let terminal = call(vec![ToolContent::Terminal {
            command: Some("yes".into()),
            cwd: None,
            output,
            output_deferred: None,
            exit_code: Some(0),
        }]);
        let details = tool_details(&terminal);
        assert!(details.starts_with("$ yes\n界"));
        assert!(details.ends_with("（已截断）"));
        assert!(details.len() <= DETAIL_LIMIT + "\n…（已截断）".len());
    }

    #[test]
    fn long_output_is_cut_on_a_character_boundary() {
        let text = "界".repeat(10);
        let cut = truncate(text, 7);
        assert!(cut.starts_with("界界"));
        assert!(cut.ends_with("（已截断）"));
    }

    #[test]
    fn requests_read_back_their_resolution() {
        let mut request = InteractionRequest {
            request_id: "r".into(),
            call_id: None,
            title: "Run?".into(),
            detail: None,
            body: RequestBody::Permission {
                options: vec![
                    PermissionOption {
                        id: "allow".into(),
                        label: "Allow once".into(),
                        kind: PermissionOptionKind::AllowOnce,
                    },
                    PermissionOption {
                        id: "no".into(),
                        label: "Reject".into(),
                        kind: PermissionOptionKind::RejectOnce,
                    },
                ],
            },
            resolution: None,
        };
        assert_eq!(
            permission_options(&request),
            vec![
                ("Allow once".to_owned(), false),
                ("Reject".to_owned(), true)
            ]
        );
        assert_eq!(resolution_label(&request), None);
        request.resolution = Some(RequestResolution::Selected {
            option_id: "allow".into(),
        });
        assert_eq!(resolution_label(&request).unwrap(), "已选择：Allow once");
        request.resolution = Some(RequestResolution::Answered {
            answers: BTreeMap::from([("q".to_owned(), vec!["Red".to_owned()])]),
        });
        assert_eq!(resolution_label(&request).unwrap(), "已回答：Red");
    }

    #[test]
    fn user_messages_list_their_files() {
        let (text, files) = user_content(&[
            ContentBlock::Text {
                text: "Look at @src/lib.rs".into(),
            },
            ContentBlock::File {
                path: "src/lib.rs".into(),
                name: Some("lib.rs".into()),
            },
        ]);
        assert_eq!(text, "Look at @src/lib.rs");
        assert_eq!(files, "lib.rs");
        // Keep a marker even if the payload is malformed or cannot be decoded.
        let (text, _) = user_content(&[
            ContentBlock::Image {
                mime_type: "image/png".into(),
                data: Some("iVBO".into()),
                uri: None,
            },
            ContentBlock::Image {
                mime_type: "image/png".into(),
                data: None,
                uri: Some("file:///a.png".into()),
            },
        ]);
        assert_eq!(text, "［图片］\n\n［图片］");
    }

    fn item(id: &str, kind: ItemKind) -> Item {
        Item {
            id: id.into(),
            ordinal: 0,
            ts: None,
            turn_id: None,
            kind,
        }
    }

    fn tool(id: &str, kind: ToolKind, status: ToolStatus) -> Item {
        let mut call = call(Vec::new());
        call.kind = kind;
        call.status = status;
        item(id, ItemKind::ToolCall(call))
    }

    fn reply(id: &str, text: &str) -> Item {
        item(
            id,
            ItemKind::AgentMessage {
                text: text.into(),
                streaming: false,
            },
        )
    }

    #[test]
    fn work_steps_fold_into_one_line_that_expands() {
        let items: VecDeque<Item> = [
            reply("hi", "Hello"),
            item(
                "think",
                ItemKind::Reasoning {
                    text: "**Plan**\nlook".into(),
                    streaming: false,
                },
            ),
            tool("read", ToolKind::Read, ToolStatus::Completed),
            reply("empty", " "),
            tool("run", ToolKind::Execute, ToolStatus::Failed),
            reply("answer", "Done"),
            tool("lone", ToolKind::Edit, ToolStatus::Completed),
        ]
        .into_iter()
        .collect();
        let one = |_: usize| 1;
        let folded = lines(&items, true, false, &HashSet::new(), one, one);
        assert_eq!(
            folded,
            [
                Line::Older,
                Line::Item(0),
                Line::Work { first: 1, end: 5 },
                Line::Item(5),
                Line::Step {
                    index: 6,
                    grouped: false
                },
            ]
        );
        let open = HashSet::from([work_key(&items[1])]);
        let expanded = lines(&items, false, true, &open, one, one);
        assert_eq!(expanded[1], Line::Work { first: 1, end: 5 });
        assert_eq!(
            expanded[2..5],
            [
                Line::Step {
                    index: 1,
                    grouped: true
                },
                Line::Step {
                    index: 2,
                    grouped: true
                },
                Line::Step {
                    index: 4,
                    grouped: true
                },
            ]
        );
        assert_eq!(expanded.last(), Some(&Line::Working));
        // The "earlier messages" line anchors to the first message under it.
        let top = anchor(&folded, &items, 0).unwrap();
        assert_eq!((top.item_id.as_str(), top.work), ("hi", false));
        // The work line and its first step show the same item, and stay apart.
        let work = anchor(&expanded, &items, 1).unwrap();
        let step = anchor(&expanded, &items, 2).unwrap();
        assert_eq!((work.item_id.as_str(), work.work), ("think", true));
        assert_eq!((step.item_id.as_str(), step.work), ("think", false));
        assert_eq!(find(&expanded, &items, &work), Some(1));
        assert_eq!(find(&expanded, &items, &step), Some(2));
        assert_eq!(find(&folded, &items, &step), None);
        // The working line at the end anchors to the line above it.
        let end = anchor(&expanded, &items, expanded.len() - 1).unwrap();
        assert_eq!(end.item_id, "lone");
        let summary = work_summary(items.range(1..5));
        assert_eq!(
            summary.text,
            "读取 1 个文件 · 运行 1 条命令 · 1 个失败"
        );
        assert!(summary.failed && !summary.live);
        assert_eq!(step_line(&items[1]).0, "Plan");
    }

    #[test]
    fn long_messages_and_outputs_take_a_line_per_part() {
        let items: VecDeque<Item> = [
            reply("long", "…"),
            tool("run", ToolKind::Execute, ToolStatus::Completed),
            reply("short", "ok"),
        ]
        .into_iter()
        .collect();
        let parts = |index: usize| if index == 0 { 3 } else { 1 };
        let open = HashSet::from(["run".to_owned()]);
        let lines = lines(&items, false, false, &open, parts, |_| 2);
        assert_eq!(
            lines,
            [
                Line::Item(0),
                Line::Part {
                    index: 0,
                    part: 1,
                    last: false
                },
                Line::Part {
                    index: 0,
                    part: 2,
                    last: true
                },
                Line::Step {
                    index: 1,
                    grouped: false
                },
                Line::StepPart {
                    index: 1,
                    part: 1,
                    grouped: false
                },
                Line::Item(2),
            ]
        );
        // The third part is kept in view; when the reply shrinks to two parts, its last part is.
        let third = anchor(&lines, &items, 2).unwrap();
        assert_eq!(find(&lines, &items, &third), Some(2));
        let shorter = super::lines(
            &items,
            false,
            false,
            &open,
            |index| if index == 0 { 2 } else { 1 },
            |_| 2,
        );
        assert_eq!(find(&shorter, &items, &third), Some(1));
    }

    #[test]
    fn submit_acknowledgements_leave_one_status_until_the_reply_streams() {
        use arco_mobile_core::proto::NoticeLevel;
        let notice = |text: &str| {
            item(
                "info",
                ItemKind::Notice {
                    level: NoticeLevel::Info,
                    text: text.into(),
                    detail: None,
                },
            )
        };
        let started = notice("Codex hook userPromptSubmit: started");
        let completed = notice("Codex hook userPromptSubmit: completed");
        let mut items = VecDeque::from([reply("previous", "Hello"), started, completed]);
        let project = |items: &VecDeque<Item>, running| {
            lines(items, false, running, &HashSet::new(), |_| 1, |_| 1)
        };
        assert_eq!(project(&items, true), [Line::Item(0), Line::Working]);
        assert_eq!(project(&items, false), [Line::Item(0)]);
        items[0] = item(
            "stream",
            ItemKind::AgentMessage {
                text: "Hi".into(),
                streaming: true,
            },
        );
        assert_eq!(project(&items, true), [Line::Item(0)]);
        items[0] = tool("read", ToolKind::Read, ToolStatus::InProgress);
        assert_eq!(
            project(&items, true),
            [Line::Step {
                index: 0,
                grouped: false
            }]
        );
    }

    #[test]
    fn completed_submit_can_still_carry_hook_output() {
        use serde_json::json;
        let silent = |entries| {
            is_silent(&item(
                "ack",
                ItemKind::Notice {
                    level: arco_mobile_core::proto::NoticeLevel::Info,
                    text: "Codex hook userPromptSubmit: completed".into(),
                    detail: Some(json!({"run": {"entries": entries}})),
                },
            ))
        };
        assert!(silent(json!([])));
        assert!(silent(json!([{"text": "  "}])));
        for kind in ["context", "feedback", "warning", "error", "stop"] {
            assert!(!silent(json!([{"kind": kind, "text": "Policy output"}])));
        }
        assert!(!silent(json!([{"kind": "unknown"}])));
        assert!(!silent(json!({"unexpected": true})));
    }

    #[test]
    fn routine_session_start_is_hidden_and_hook_output_is_retained() {
        use arco_mobile_core::proto::NoticeLevel;
        let text = "Codex hook sessionStart: completed";
        let entry = |detail| {
            item("start", ItemKind::Notice {
                level: NoticeLevel::Info,
                text: text.into(),
                detail,
            })
        };
        assert!(is_silent(&entry(Some(serde_json::json!({"run": {"entries": []}})))));
        let output = serde_json::json!({"run": {"entries": [
            {"kind": "warning", "text": "Policy output"},
            {"kind": "context", "text": "Internal context"}
        ]}});
        assert!(!is_silent(&entry(Some(output.clone()))));
        assert_eq!(notice_text(text, Some(&output)), format!("{text}\nPolicy output"));
        assert!(!is_silent(&entry(Some(serde_json::json!({"run": {"warning": "check"}})))));
    }

    #[test]
    fn only_exact_informational_submit_notices_are_silent() {
        use arco_mobile_core::proto::NoticeLevel;
        let ack = "Codex hook userPromptSubmit: completed";
        for (level, text) in [
            (NoticeLevel::Warning, ack),
            (NoticeLevel::Error, ack),
            (NoticeLevel::Info, "Codex hook userPromptSubmit: failed"),
            (
                NoticeLevel::Info,
                "Codex hook userPromptSubmit: completed with warnings",
            ),
            (NoticeLevel::Info, "Codex hook other: completed"),
        ] {
            assert!(!is_silent(&item(
                "note",
                ItemKind::Notice {
                    level,
                    text: text.into(),
                    detail: None,
                }
            )));
        }
        assert!(!is_silent(&reply("reply", ack)));
        assert!(!is_silent(&item(
            "user",
            ItemKind::UserMessage {
                content: vec![ContentBlock::Text { text: ack.into() }],
                from: None,
            }
        )));
    }

    #[test]
    fn a_running_step_names_itself_and_hides_the_working_line() {
        let items: VecDeque<Item> = [
            tool("read", ToolKind::Read, ToolStatus::Completed),
            tool("run", ToolKind::Execute, ToolStatus::InProgress),
        ]
        .into_iter()
        .collect();
        assert_eq!(
            lines(&items, false, true, &HashSet::new(), |_| 1, |_| 1),
            [Line::Work { first: 0, end: 2 }]
        );
        let summary = work_summary(items.iter());
        assert_eq!(summary.text, "正在运行：Run tests");
        assert!(summary.live);
        assert_eq!(summary.icon, StepIcon::Command);
    }

    #[test]
    fn checklist_keeps_the_heading_once_and_both_states_in_order() {
        let source = "| 功能 | 当前支持 |\n|---|---|\n|运行 **3/5**|✅|\n|恢复|❌|";
        assert_eq!(agent_markdown(source), "**功能 · 当前支持**\n\n- ✓ 运行 **3/5**\n- × 恢复\n");
        assert!(agent_markdown(&source.replace("❌", "❌ 等待升级")).contains("❌ 等待升级"));
    }

    #[test]
    fn tables_images_headings_and_task_boxes_read_cleanly() {
        let text = "Summary\n\
                    | File | Change |\n\
                    |:-----|-------:|\n\
                    | `a.rs` | add `x \\| y` |\n\
                    | b.rs | <br>fix |\n\
                    after\n\n\
                    #### Details\n\
                    - [x] done\n\
                    - [ ] next\n\
                    ![chart](out/chart.png) and ![](data:image/png;base64,AAAA)\n\
                    ```\n\
                    | not | a | table |\n\
                    ### kept\n\
                    ```";
        let shaped = agent_markdown(text);
        assert_eq!(
            shaped,
            "Summary\n\n\
             - **`a.rs`** · Change：add `x | y`\n\
             - **b.rs** · Change：/ fix\n\n\
             after\n\n\
             ## Details\n\
             - ✓ done\n\
             - ○ next\n\
             ［图片：chart］ and ［图片 1］\n\
             ```\n\
             | not | a | table |\n\
             ### kept\n\
             ```"
        );
        assert!(matches!(agent_markdown("plain *text*"), Cow::Borrowed(_)));
        let header_only = agent_markdown("| A | B |\n|---|---|");
        assert_eq!(header_only, "**A · B**\n");
    }

    #[test]
    fn turn_ends_report_reason_time_and_tokens() {
        assert_eq!(
            turn_end(StopReason::EndTurn, Some(4_000), Some((12, 7))),
            "已完成 · 4.0 秒 · 输入 12 / 输出 7"
        );
        assert_eq!(
            turn_end(StopReason::Cancelled, Some(125_000), None),
            "已停止 · 2 分 5 秒"
        );
    }
}
