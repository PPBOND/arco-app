//! Text for timeline lines. Pure functions, so the wording is tested without a window.

use arco_mobile_core::{
    proto::{
        ContentBlock, InteractionRequest, Item, ItemKind, NoticeLevel, PermissionOptionKind,
        PlanStatus, RequestBody, RequestResolution, StopReason, ToolCall, ToolContent, ToolStatus,
    },
    tr, trf,
};

/// Long tool output is cut for display; the full text stays on the host.
pub const DETAIL_LIMIT: usize = 16 * 1024;

/// What a user message shows: its text, then the files it mentioned.
pub fn user_content(content: &[ContentBlock]) -> (String, String) {
    let mut text = Vec::new();
    let mut files = Vec::new();
    for block in content {
        match block {
            ContentBlock::Text { text: body } => text.push(body.as_str()),
            ContentBlock::Image { .. } => text.push(tr!("［图片］", "[image]")),
            ContentBlock::File { path, name } => {
                files.push(name.clone().unwrap_or_else(|| path.clone()));
            }
        }
    }
    let files = if files.is_empty() {
        String::new()
    } else {
        trf!("文件：{}", "Files: {}", files.join(", "))
    };
    (text.join("\n\n"), files)
}

/// One line describing a tool call: its state and title.
pub fn tool_summary(call: &ToolCall) -> String {
    let state = tool_state(call.status);
    let title = if call.title.trim().is_empty() {
        call.name.as_deref().unwrap_or(tr!("工具", "Tool"))
    } else {
        call.title.as_str()
    };
    format!("{state} · {}", first_line(title))
}

pub fn tool_state(status: ToolStatus) -> &'static str {
    match status {
        ToolStatus::Pending => tr!("等待中", "Waiting"),
        ToolStatus::InProgress => tr!("运行中", "Running"),
        ToolStatus::Completed => tr!("完成", "Done"),
        ToolStatus::Failed => tr!("失败", "Failed"),
        ToolStatus::Cancelled => tr!("已取消", "Cancelled"),
    }
}

/// The expanded body of a tool call: terminal output, diffs, text and locations. It is built
/// only up to [`DETAIL_LIMIT`], so a long output costs the same on every draw however much the
/// tool printed.
pub fn tool_details(call: &ToolCall) -> String {
    let mut out = String::new();
    for content in &call.content {
        if out.len() > DETAIL_LIMIT {
            break;
        }
        if !out.is_empty() {
            out.push_str("\n\n");
        }
        match content {
            ToolContent::Text { text } => push_capped(&mut out, text),
            ToolContent::Diff {
                path,
                old_text,
                new_text,
                unified,
            } => match unified {
                Some(unified) => push_capped(&mut out, unified),
                None => {
                    push_capped(&mut out, &format!("--- {path}\n+++ {path}\n"));
                    let old = old_text.as_deref().unwrap_or_default().lines();
                    let new = new_text.as_deref().unwrap_or_default().lines();
                    let lines = old.map(|line| ('-', line)).chain(new.map(|line| ('+', line)));
                    for (sign, line) in lines {
                        if out.len() > DETAIL_LIMIT {
                            break;
                        }
                        out.push(sign);
                        push_capped(&mut out, line);
                        out.push('\n');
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
                    push_capped(&mut out, &format!("$ {command}\n"));
                }
                if output_deferred == &Some(true) {
                    out.push_str(tr!(
                        "（输出在电脑上，没有加载。）",
                        "(Output is on the host and was not loaded.)"
                    ));
                } else {
                    push_capped(&mut out, output);
                }
                if let Some(code) = exit_code {
                    out.push_str(&format!("\n[exit {code}]"));
                }
            }
            ToolContent::Image { .. } => out.push_str(tr!("［图片］", "[image]")),
        }
    }
    for location in &call.locations {
        if out.len() > DETAIL_LIMIT {
            break;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        match location.line {
            Some(line) => out.push_str(&format!("{}:{line}", location.path)),
            None => out.push_str(&location.path),
        }
    }
    if out.is_empty() {
        out.push_str(tr!("没有输出。", "No output."));
    }
    truncate(out, DETAIL_LIMIT)
}

/// Appends as much of `text` as still fits one byte past the limit, so [`truncate`] sees the
/// overflow and marks it.
fn push_capped(out: &mut String, text: &str) {
    let room = (DETAIL_LIMIT + 1).saturating_sub(out.len());
    let mut end = text.len().min(room);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    out.push_str(&text[..end]);
}

pub fn plan_text(entries: &[arco_mobile_core::proto::PlanEntry]) -> String {
    entries
        .iter()
        .map(|entry| {
            let mark = match entry.status {
                PlanStatus::Completed => "[x]",
                PlanStatus::InProgress => "[~]",
                PlanStatus::Pending => "[ ]",
            };
            format!("- {mark} {}", entry.content)
        })
        .collect::<Vec<_>>()
        .join("\n")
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

pub fn notice_color(level: NoticeLevel) -> (f32, f32, f32) {
    match level {
        NoticeLevel::Info => (0.40, 0.44, 0.52),
        NoticeLevel::Warning => (0.58, 0.22, 0.05),
        NoticeLevel::Error => (0.71, 0.14, 0.09),
    }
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
            "输入 {input} / 输出 {output}",
            "{input} in / {output} out"
        ));
    }
    parts.join(" · ")
}

/// Plain text of an item for copying.
pub fn copy_text(item: &Item) -> Option<String> {
    match &item.kind {
        ItemKind::UserMessage { content } => Some(user_content(content).0),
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
pub fn truncate(mut text: String, limit: usize) -> String {
    if text.len() <= limit {
        return text;
    }
    let mut end = limit;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text.truncate(end);
    text.push_str("\n… (truncated)");
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use arco_mobile_core::proto::{PermissionOption, ToolKind};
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
        assert_eq!(tool_summary(&terminal), "运行中 · Run tests");
        assert_eq!(
            tool_details(&terminal),
            "$ cargo test\n（输出在电脑上，没有加载。）\n[exit 0]"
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
        assert!(details.ends_with("(truncated)"));
        assert!(details.len() <= DETAIL_LIMIT + "\n… (truncated)".len());
    }

    #[test]
    fn long_output_is_cut_on_a_character_boundary() {
        let text = "界".repeat(10);
        let cut = truncate(text, 7);
        assert!(cut.starts_with("界界"));
        assert!(cut.ends_with("(truncated)"));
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
        assert_eq!(files, "文件：lib.rs");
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
