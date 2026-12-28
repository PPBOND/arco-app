//! A computer that exists only in this file, to look at the screens without a real one. Debug
//! builds show it when `ARCO_DEMO` is set; no other build contains it. A phone has no environment
//! to set it in, so for a debug package it is set while the app is built. With `ARCO_DEMO=agents`
//! the computer has every agent Arco knows.
//!
//! The session talks to it like to a host: every request the app queues gets its answer here, so
//! navigation, menus and sheets work. `scene.txt` in the data folder holds one command per line,
//! read again whenever the file changes, so a script can walk through the screens (see
//! [`App::demo_command`](crate::app::App)).

use arco_mobile_core::{
    hosts::HostRecord,
    net::NetEvent,
    now_ms,
    pairing::HostOrigin,
    proto::rpc::ErrorCode,
    rpc::{Failure, decode},
    session::Outgoing,
};
use serde_json::{Value, json};

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

fn mode() -> Option<String> {
    std::env::var("ARCO_DEMO")
        .ok()
        .or_else(|| option_env!("ARCO_DEMO").map(str::to_owned))
}

pub fn enabled() -> bool {
    mode().is_some()
}

pub fn hosts() -> Vec<HostRecord> {
    let host = |id: &str, label: &str, origin: &str, seen: Option<i64>| HostRecord {
        id: id.into(),
        origin: HostOrigin::parse(origin).expect("a demo address"),
        relay: None,
        label: label.into(),
        device_name: "Phone".into(),
        device_id: "d".repeat(32),
        paired_at: 1,
        last_connected_at: seen,
    };
    vec![
        host(
            "desk",
            "书房工作站",
            "https://desk.example.test",
            Some(now_ms()),
        ),
        host(
            "mac",
            "MacBook Pro",
            "https://mac.example.test",
            Some(now_ms() - 3 * HOUR),
        ),
        host(
            "lab",
            "实验室 Linux",
            "http://192.168.1.40:47600",
            Some(now_ms() - 2 * DAY),
        ),
    ]
}

pub fn ready() -> NetEvent {
    NetEvent::Ready {
        info: serde_json::from_value(json!({
            "version": "1.1.13", "protocolVersion": 1, "platform": "windows",
            "hostname": "书房工作站", "homeDir": "C:/Users/me", "dataDir": "C:/Users/me/.arco",
            "remoteClient": true
        }))
        .expect("the demo's app info"),
        device_id: None,
    }
}

/// The host's answer to `request`.
pub fn answer(request: &Outgoing) -> NetEvent {
    let result = match reply(&request.method, &request.params) {
        Some(value) => {
            let raw = serde_json::value::to_raw_value(&value).expect("demo answers serialize");
            let decoded = decode(request.kind, Some(&raw));
            if let Err(error) = &decoded {
                eprintln!("demo: {} does not parse: {error}", request.method);
            }
            decoded
        }
        None => {
            eprintln!("demo: no answer to {}", request.method);
            Err(Failure::Rpc {
                code: ErrorCode::NotFound,
                message: "示例电脑没有这个功能。".into(),
            })
        }
    };
    NetEvent::Reply {
        id: request.id,
        result,
    }
}

const PROJECTS: [(&str, &str, u32, i64); 5] = [
    ("C:/work/arco-app", "arco-app", 18, 2 * MINUTE),
    ("C:/work/arco", "arco", 42, 9 * MINUTE),
    ("C:/work/kvstore", "kvstore", 27, 3 * HOUR),
    ("C:/work/design-notes", "设计文档", 6, 26 * HOUR),
    ("C:/work/playground", "playground", 0, 9 * DAY),
];

struct Row {
    id: &'static str,
    title: &'static str,
    preview: &'static str,
    project: usize,
    agent: &'static str,
    status: &'static str,
    ago: i64,
    pinned: bool,
}

const ROWS: [Row; 10] = [
    Row {
        id: "claude:layout",
        title: "手机端会话排版和滚动验证",
        preview: "请确认窄屏上的标题与末尾按钮是否整齐。",
        project: 0,
        agent: "claude",
        status: "awaiting_input",
        ago: 2 * MINUTE,
        pinned: false,
    },
    Row {
        id: "codex:workflow",
        title: "工作流进度和子会话",
        preview: "正在核对每一步的结论，并运行相关测试。",
        project: 1,
        agent: "codex",
        status: "running",
        ago: 4 * MINUTE,
        pinned: false,
    },
    Row {
        id: "claude:reconnect",
        title: "检查离线后的重连",
        preview: "连接恢复后会重新同步历史，没有重复发送。",
        project: 0,
        agent: "claude",
        status: "idle",
        ago: 26 * MINUTE,
        pinned: true,
    },
    Row {
        id: "gemini:mixed",
        title: "Compare Rust async runtimes for the relay client",
        preview: "Tokio stays; smol saves 180 kB but needs its own TLS glue.",
        project: 1,
        agent: "gemini",
        status: "idle",
        ago: 3 * HOUR,
        pinned: false,
    },
    Row {
        id: "codex:compaction",
        title: "小文件合并的崩溃恢复",
        preview: "补上了提交记录落盘前断电的用例，全部通过。",
        project: 2,
        agent: "codex",
        status: "error",
        ago: 5 * HOUR,
        pinned: false,
    },
    Row {
        id: "claude:icons",
        title: "统一图标尺寸并清理旧资源",
        preview: "82 个图标改用同一套栅格。",
        project: 0,
        agent: "claude",
        status: "idle",
        ago: 22 * HOUR,
        pinned: false,
    },
    Row {
        id: "codex:index",
        title: "索引重建耗时分析",
        preview: "热点在 fingerprint 计算，换成批量接口后降到 38%。",
        project: 2,
        agent: "codex",
        status: "idle",
        ago: 27 * HOUR,
        pinned: false,
    },
    Row {
        id: "claude:prd",
        title: "整理远程访问的产品说明",
        preview: "已按角色拆成三节，并补上安全边界。",
        project: 3,
        agent: "claude",
        status: "idle",
        ago: 2 * DAY,
        pinned: false,
    },
    Row {
        id: "codex:release",
        title: "准备 1.1.13 发布说明",
        preview: "英文和中文各一份。",
        project: 1,
        agent: "codex",
        status: "idle",
        ago: 4 * DAY,
        pinned: false,
    },
    Row {
        id: "claude:old",
        title: "第一次配对的错误提示",
        preview: "提示语改成先说原因，再说怎么做。",
        project: 0,
        agent: "claude",
        status: "idle",
        ago: 21 * DAY,
        pinned: false,
    },
];

fn summary(row: &Row) -> Value {
    json!({
        "id": row.id, "agentId": row.agent, "nativeId": row.id, "title": row.title,
        "preview": row.preview, "cwd": PROJECTS[row.project].0, "createdAt": now_ms() - row.ago - HOUR,
        "updatedAt": now_ms() - row.ago, "source": "arco", "status": row.status, "live": true,
        "resumable": true, "childCount": 0, "model": model_of(row.agent), "archived": false,
        "pinned": row.pinned, "internal": false,
        "unseenFailureId": (row.status == "error").then_some("failure-1")
    })
}

fn model_of(agent: &str) -> &'static str {
    match agent {
        "claude" => "claude-opus-5-5",
        "gemini" => "gemini-3.5-pro",
        _ => "gpt-6.3-astra",
    }
}

fn threads(filter: impl Fn(&Row) -> bool) -> Value {
    json!({ "threads": ROWS.iter().filter(|row| filter(row)).map(summary).collect::<Vec<_>>(), "nextCursor": null })
}

fn reply(method: &str, params: &Value) -> Option<Value> {
    let text = |key: &str| params[key].as_str().unwrap_or_default().to_owned();
    Some(match method {
        "app.presence"
        | "threads.close"
        | "threads.interrupt"
        | "threads.cancelQueued"
        | "threads.steerQueued"
        | "threads.respond"
        | "threads.setDeleted"
        | "threads.closeSideChat" => json!({}),
        "agents.list" | "agents.refresh" => json!({ "agents": agents() }),
        "usage.summary" => usage(params),
        "projects.list" => json!({ "projects": projects() }),
        "threads.active" => threads(|row| matches!(row.status, "running" | "awaiting_input")),
        "threads.list" => match params["projectPath"].as_str() {
            _ if params["includeArchived"] == true => archived(),
            Some(path) => threads(|row| PROJECTS[row.project].0 == path),
            None => threads(|_| true),
        },
        "threads.open" => open_thread(&text("threadId")),
        "threads.items" => json!({ "items": [], "hasMore": false }),
        "threads.update" => {
            let row = ROWS.iter().find(|row| row.id == text("threadId"))?;
            let mut thread = summary(row);
            for key in ["title", "pinned", "archived"] {
                if !params[key].is_null() {
                    thread[key] = params[key].clone();
                }
            }
            json!({ "thread": thread })
        }
        "threads.setOption" => json!({ "options": options(&text("optionId"), &text("value")) }),
        "threads.send" => json!({}),
        "threads.sideChat" => json!({ "answer": if params["requireExisting"] == true {
            "会。横屏时一行能放下约 60 个汉字，标题不用再截断，末尾的按钮保持原来的位置。"
        } else {
            "标题按**可用宽度**截断：先量出按钮的宽度，剩下的都给标题。\n\n- 窄屏最少保留 12 个字\n- 超出的部分显示为省略号"
        } }),
        "agents.options" => {
            json!({ "options": options("", ""), "commands": commands(), "needsSession": false })
        }
        "agents.mentions" => json!({ "targets": [
            { "kind": "skill", "name": "code-review", "description": "审查本地变更", "insert": "$code-review" }
        ] }),
        "fs.find" => {
            json!({ "paths": ["app/src/app.rs", "app/src/style.rs", "core/src/session.rs"] })
        }
        "workspace.gitStatus" => git_status(&text("cwd")),
        "workspace.listFiles" => json!([
            { "name": "app", "path": "app", "isDir": true }, { "name": "core", "path": "core", "isDir": true },
            { "name": "android", "path": "android", "isDir": true }, { "name": "docs", "path": "docs", "isDir": true },
            { "name": "Cargo.toml", "path": "Cargo.toml", "isDir": false },
            { "name": "README.md", "path": "README.md", "isDir": false },
            { "name": "NOTICE", "path": "NOTICE", "isDir": false }
        ]),
        "workspace.readFile" => json!({
            "path": text("path"), "resolvedPath": text("path"), "sizeBytes": 1840,
            "content": { "kind": "text", "language": "rust", "truncated": false, "text": CODE }
        }),
        "workspace.gitDiff" => {
            json!({ "path": text("path"), "binary": false, "truncated": false, "diff": DIFF })
        }
        "workspace.gitLog" => git_log(),
        "workspace.gitBranches" => {
            json!({ "isRepo": true, "current": "main", "branches": ["main", "ui-refresh", "relay-v3"] })
        }
        "workspace.gitCommit" => json!({
            "id": "be3b80712cd0", "parents": ["0494be5"], "author": signature(), "committer": signature(),
            "message": "Release locked composers\n\nKeep the controls on one measured line, in both languages.",
            "files": [
                { "path": "app/src/kit/prompt_input.rs", "status": "modified", "additions": 84, "deletions": 31 },
                { "path": "app/src/style.rs", "status": "modified", "additions": 12, "deletions": 4 },
                { "path": "app/src/kit/keyboard_space.rs", "status": "added", "additions": 125, "deletions": 0 }
            ],
            "refs": [], "filesTruncated": false
        }),
        "workspace.gitCommitDiff" => {
            json!({ "path": text("path"), "binary": false, "truncated": false, "rows": [
            { "kind": "hunk", "text": "@@ -12,4 +12,5 @@ fn shape", "oldLine": null, "newLine": null },
            { "kind": "context", "text": "    let r = corner;", "oldLine": 12, "newLine": 12 },
            { "kind": "removed", "text": "    return length(q) - r;", "oldLine": 13, "newLine": null },
            { "kind": "added", "text": "    let smooth = pow(q.x, 2.5) + pow(q.y, 2.5);", "oldLine": null, "newLine": 13 },
            { "kind": "added", "text": "    return pow(smooth, 0.4) - r;", "oldLine": null, "newLine": 14 },
            { "kind": "context", "text": "}", "oldLine": 14, "newLine": 15 }
        ] })
        }
        "workspace.worktrees" => json!({ "isRepo": true, "mainRoot": text("cwd"), "worktrees": [
            { "path": text("cwd"), "branch": "main", "head": "be3b807", "isMain": true, "isCurrent": true, "detached": false }
        ] }),
        "workspace.downloadFile" => json!({
            "snapshot": "s", "offset": 0, "sizeBytes": 5, "base64": "aGVsbG8="
        }),
        "projects.add" => {
            let name = match params["create"].as_str() {
                Some(name) => name.to_owned(),
                None => crate::app::project_name(&text("path")).to_owned(),
            };
            json!({
                "path": format!("C:/work/{name}"), "name": name, "exists": true, "pinned": false,
                "hidden": false, "threadCount": 0, "lastActivityAt": now_ms()
            })
        }
        "fs.list" if params["folders"] == true => {
            let path = text("path");
            let folder = |name: &str| json!({
                "name": name, "path": format!("{path}/{name}"), "isDir": true
            });
            let names = ["arco", "arco-app", "design-notes", "kvstore", "magpie", "playground", "site"];
            json!({
                "path": path, "parent": "C:/", "entries": names.map(folder)
            })
        }
        "fs.list" => json!({ "path": text("path"), "parent": null, "entries": [
            { "name": "app", "path": format!("{}/app", text("path")), "isDir": true },
            { "name": "core", "path": format!("{}/core", text("path")), "isDir": true },
            { "name": "docs", "path": format!("{}/docs", text("path")), "isDir": true }
        ] }),
        "search.threads" => json!({ "hits": ROWS.iter().take(5).map(|row| json!({
            "thread": summary(row), "snippet": format!("{} 其中包含<mark>会话</mark>一词", row.preview)
        })).collect::<Vec<_>>() }),
        "remote.status" => json!({
            "enabled": true, "port": 47600,
            "tailscale": { "installed": false, "running": false, "dnsName": null, "httpsReady": false, "serveUrl": null },
            "devices": [
                { "id": "d", "name": "我的手机", "createdAt": now_ms() - 12 * DAY, "lastSeenAt": now_ms(), "current": true }
            ]
        }),
        "workflows.list" => json!({ "runs": runs(), "nextBefore": null }),
        "workflows.get" | "workflows.decide" | "workflows.resume" | "workflows.stopStep"
        | "workflows.stop" | "workflows.archive" | "workflows.setLimit" => {
            json!({ "run": runs().into_iter().find(|run| run["id"] == params["runId"])? })
        }
        "workflows.templates" => json!({ "templates": [
            runs()[0]["template"].clone(), runs()[1]["template"].clone()
        ] }),
        "workflows.start" => json!({ "run": runs()[1] }),
        _ => return None,
    })
}

fn archived() -> Value {
    let mut page = threads(|row| row.ago > DAY);
    for thread in page["threads"].as_array_mut().expect("a list") {
        thread["archived"] = json!(true);
    }
    page
}

fn projects() -> Vec<Value> {
    PROJECTS
        .iter()
        .enumerate()
        .map(|(index, (path, name, count, ago))| {
            json!({
                "path": path, "name": name, "exists": true, "pinned": index == 0, "hidden": false,
                "threadCount": count, "lastActivityAt": now_ms() - ago, "rootThreadCount": count,
                "lastRootActivityAt": now_ms() - ago
            })
        })
        .collect()
}

/// Tokens that rise and fall with the days of the week and the hours of a day, the same for the
/// same time whatever the periods.
fn usage(params: &Value) -> Value {
    // Agent, model, project and how much of a day's tokens they take.
    const PARTS: [(&str, &str, usize, u64); 7] = [
        ("codex", "gpt-6.3-astra", 1, 46),
        ("codex", "gpt-6.3-astra", 2, 17),
        ("codex", "gpt-6.2-sol", 0, 8),
        ("claude", "claude-opus-5-5", 0, 21),
        ("claude", "claude-opus-5-5", 3, 5),
        ("claude", "claude-haiku-5-5", 1, 2),
        ("pi", "claude/claude-opus-5-6", 4, 6),
    ];
    let noise = |seed: i64| (seed.unsigned_abs().wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 40) % 1000;
    let hour_tokens = |hour: i64, part: usize| -> u64 {
        let (day, of_day) = (hour.div_euclid(24), hour.rem_euclid(24));
        let week = [92, 100, 84, 110, 76, 22, 30][(day + 3).rem_euclid(7) as usize];
        let clock = [2, 1, 0, 0, 0, 0, 0, 1, 4, 9, 12, 11, 5, 8, 12, 14, 12, 9, 4, 6, 10, 12, 8, 4];
        // A holiday, and an agent that is new.
        if noise(day / 9 + 5) < 130 || (part == 6 && day < now_ms() / DAY - 24) {
            return 0;
        }
        let share = PARTS[part].3 * (300 + noise(day * 7 + part as i64)) / 1000;
        share * week * clock[of_day as usize] * (400 + noise(hour * 3 + part as i64)) / 2
    };
    let bounds: Vec<i64> = serde_json::from_value(params["bounds"].clone()).unwrap_or_default();
    let detail = params["detail"] == true;
    let mut rows = Vec::new();
    for (period, ends) in bounds.windows(2).enumerate() {
        for (part, (agent, model, project, _)) in PARTS.iter().enumerate() {
            let hours = ends[0] / HOUR..ends[1].min(now_ms()) / HOUR;
            let input: u64 = hours.map(|hour| hour_tokens(hour, part)).sum();
            if input == 0 {
                continue;
            }
            let mut row = json!({
                "period": period, "agentId": agent, "turns": input / 3_000_000 + 1,
                "requests": input / 150_000 + 1, "input": input, "cachedInput": input / 1000 * 957,
                "output": input / 310, "reasoning": input / 1400
            });
            if detail {
                row["model"] = json!(model);
                row["cwd"] = json!(PROJECTS[*project].0);
            }
            rows.push(row);
        }
    }
    json!({ "rows": rows, "agents": ["claude", "codex", "pi"] })
}

fn agents() -> Vec<Value> {
    let agent = |id: &str, name: &str, kind: &str, plan: &str, limits: Value| {
        json!({
            "id": id, "name": name, "kind": kind, "installed": true, "version": "3.2.0",
            "auth": { "state": "ok", "methods": [], "account": plan },
            "capabilities": {
                "imageInput": true, "midTurnInput": true, "resume": true, "listSessions": true,
                "fork": { "whole": true, "atTurn": true }, "sideQuestion": true, "mentionTargets": true
            },
            "rateLimits": limits, "rateLimitsUpdatedAt": now_ms() - 3 * MINUTE
        })
    };
    let mut agents = vec![
        agent(
            "claude",
            "Claude Code",
            "claude",
            "Max",
            json!([
                { "label": "five_hour", "usedPercent": 46.0, "resetsAt": now_ms() + 2 * HOUR + 14 * MINUTE },
                { "label": "seven_day", "usedPercent": 31.0, "resetsAt": now_ms() + 4 * DAY }
            ]),
        ),
        agent(
            "codex",
            "Codex",
            "codex",
            "Pro",
            json!([
                { "label": "codex (5h)", "usedPercent": 24.0, "resetsAt": now_ms() + 82 * MINUTE },
                { "label": "codex (7d)", "usedPercent": 82.0, "resetsAt": now_ms() + 7 * HOUR + 10 * MINUTE }
            ]),
        ),
        agent("gemini", "Gemini", "acp", "", json!([])),
    ];
    if mode().as_deref() == Some("agents") {
        for (id, name) in [
            ("antigravity", "Antigravity"),
            ("devin", "Devin"),
            ("kiro", "Kiro"),
            ("opencode", "OpenCode"),
            ("cursor", "Cursor"),
            ("copilot", "GitHub Copilot"),
            ("goose", "Goose"),
            ("cline", "Cline"),
            ("kimi", "Kimi Code"),
            ("qwen-code", "Qwen Code"),
            ("droid", "Factory Droid"),
            ("amp", "Amp"),
            ("auggie", "Auggie"),
            ("vibe", "Mistral Vibe"),
            ("kilo", "Kilo"),
            ("grok", "Grok"),
            ("deepseek", "DeepSeek"),
            ("codebuddy", "CodeBuddy"),
            ("pi", "Pi"),
            ("house-agent", "House agent"),
        ] {
            agents.push(agent(id, name, "acp", "", json!([])));
        }
    }
    agents
}

fn options(changed: &str, value: &str) -> Value {
    let current = |id: &str, normal: &str| {
        if id == changed {
            value.to_owned()
        } else {
            normal.to_owned()
        }
    };
    let choice = |value: &str, name: &str, description: Value, danger: bool| json!({ "value": value, "name": name, "description": description, "group": null, "danger": danger });
    json!([
        {
            "id": "model", "name": "模型", "category": "model", "currentValue": current("model", "opus"),
            "choices": [
                choice("opus", "Opus 5.5", json!("最强的模型，适合复杂任务"), false),
                choice("sonnet", "Sonnet 5.5", json!("速度和能力均衡"), false),
                choice("haiku", "Haiku 5.5", json!("最快，适合简单任务"), false),
                choice("fable", "Fable 5.2", json!("长文档和写作"), false),
                choice("opus-1m", "Opus 5.5 (1M)", json!("一百万上下文"), false)
            ]
        },
        {
            "id": "effort", "name": "推理强度", "category": "thought_level", "currentValue": current("effort", "medium"),
            "choices": [
                choice("low", "low", Value::Null, false), choice("medium", "medium", Value::Null, false),
                choice("high", "high", Value::Null, false), choice("max", "max", Value::Null, false)
            ]
        },
        {
            "id": "mode", "name": "权限", "category": "mode", "currentValue": current("mode", "ask"),
            "choices": [
                choice("plan", "计划", json!("只读，先给出方案"), false),
                choice("ask", "每次询问", json!("改文件和运行命令前先问"), false),
                choice("edits", "自动改文件", json!("运行命令前仍会询问"), false),
                choice("full", "完全访问", json!("不再询问"), true)
            ]
        }
    ])
}

fn commands() -> Value {
    json!([
        { "name": "review", "description": "审查当前改动", "inputHint": null },
        { "name": "compact", "description": "压缩对话，腾出上下文", "inputHint": null },
        { "name": "init", "description": "为项目写一份 AGENTS.md", "inputHint": null }
    ])
}

fn git_status(cwd: &str) -> Value {
    if cwd.ends_with("design-notes") || cwd.ends_with("playground") {
        return json!({ "isRepo": false, "root": null, "branch": null, "dirty": false, "files": [] });
    }
    let dirty = cwd.ends_with("arco-app");
    let files = if dirty {
        json!([
            { "path": "app/src/style.rs", "status": "modified", "additions": 214, "deletions": 96 },
            { "path": "app/src/screens/overview.rs", "status": "modified", "additions": 58, "deletions": 41 },
            { "path": "app/src/screens/workflows.rs", "status": "added", "additions": 320, "deletions": 0 },
            { "path": "app/resources/icons/overview.svg", "status": "deleted", "additions": 0, "deletions": 1 },
            { "path": "docs/ui.md", "status": "untracked", "additions": null, "deletions": null }
        ])
    } else {
        json!([])
    };
    let branch = if cwd.ends_with("arco") {
        "relay-v3"
    } else {
        "main"
    };
    json!({ "isRepo": true, "root": cwd, "branch": branch, "dirty": dirty, "files": files })
}

fn signature() -> Value {
    json!({ "name": "coderzyw", "email": "dev@example.test", "time": now_ms() / 1000 - 5400, "offsetMinutes": 480 })
}

fn git_log() -> Value {
    let commit = |id: &str, subject: &str, ago: i64, refs: Value| {
        json!({
            "id": id, "subject": subject, "authorName": "coderzyw", "authorEmail": "dev@example.test",
            "authorTime": (now_ms() - ago) / 1000, "refs": refs, "parents": []
        })
    };
    json!({
        "snapshot": "s", "start": 0, "loaded": 4, "complete": true, "truncated": false, "graph": [],
        "commits": [
            commit("be3b80712cd0", "Release locked composers and keep controls on one line", 90 * MINUTE, json!([])),
            commit("0494be51aa02", "Isolate Android editor lifetimes", 5 * HOUR, json!([])),
            commit("8e34f85b7710", "Keep composer focus and fit controls to labels", 28 * HOUR, json!([])),
            commit("7a1c0b99e4d1", "Page the archived conversations", 3 * DAY, json!([]))
        ]
    })
}

fn runs() -> Vec<Value> {
    let step = |id: &str, title: &str, kind: &str, agent: Value, prompt: &str, next: Value| {
        json!({
            "id": id, "title": title, "kind": kind, "prompt": prompt, "agentId": agent,
            "options": {}, "next": next, "sendBack": if kind == "human" { json!(["build"]) } else { json!([]) },
            "sendBackLimit": 3, "carryFeedback": true, "x": 0.0, "y": 0.0
        })
    };
    let state = |id: &str, status: &str, thread: Value, rounds: u32, result: Value| {
        json!({
            "stepId": id, "status": status, "threadId": thread, "cwd": null, "rounds": rounds, "sentBack": 0,
            "sendBackUsed": 0, "feedback": [], "result": result
        })
    };
    let steps = json!([
        step(
            "plan",
            "拆解任务",
            "agent",
            json!("claude"),
            "把需求拆成可以独立验证的步骤。",
            json!(["build"])
        ),
        step(
            "build",
            "实现改动",
            "agent",
            json!("codex"),
            "按计划实现，并补上测试。",
            json!(["review"])
        ),
        step(
            "review",
            "交叉评审",
            "agent",
            json!("claude"),
            "检查边界条件和命名。",
            json!(["accept"])
        ),
        step(
            "accept",
            "人工确认",
            "human",
            Value::Null,
            "改动可以合并了吗？",
            json!([])
        )
    ]);
    let run = |id: &str,
               name: &str,
               cwd: &str,
               task: &str,
               status: &str,
               steps: Value,
               states: Value,
               attention: Value,
               ago: i64| {
        json!({
            "id": id, "template": { "id": format!("t-{id}"), "name": name, "start": ["plan"], "steps": steps, "updatedAt": 1 },
            "cwd": cwd, "task": task, "status": status, "steps": states, "sendBacks": {}, "attention": attention,
            "archived": false, "createdAt": now_ms() - ago, "updatedAt": now_ms() - ago / 3
        })
    };
    vec![
        run(
            "wf1",
            "实现并评审",
            PROJECTS[0].0,
            "把会话列表改成分组卡片，并补上深色模式的截图。",
            "needs_attention",
            steps.clone(),
            json!([
                state(
                    "plan",
                    "done",
                    json!("claude:layout"),
                    1,
                    json!("分成四步：颜色与字体、列表、会话页、验证。")
                ),
                state(
                    "build",
                    "done",
                    json!("codex:workflow"),
                    2,
                    json!("改了 14 个文件，新增 9 个测试，全部通过。")
                ),
                state(
                    "review",
                    "done",
                    json!("claude:icons"),
                    1,
                    json!("没有阻塞问题；建议把行高提到常量里。")
                ),
                state("accept", "awaiting_decision", Value::Null, 0, Value::Null)
            ]),
            json!([{ "stepId": "accept", "reason": "等待你的决定", "remedy": "decide" }]),
            52 * MINUTE,
        ),
        run(
            "wf2",
            "夜间回归",
            PROJECTS[1].0,
            "跑完全部集成测试并整理失败原因。",
            "running",
            steps.clone(),
            json!([
                state(
                    "plan",
                    "done",
                    json!("claude:layout"),
                    1,
                    json!("共 214 个用例，分三组并行。")
                ),
                state("build", "running", json!("codex:workflow"), 1, Value::Null),
                state("review", "pending", Value::Null, 0, Value::Null),
                state("accept", "pending", Value::Null, 0, Value::Null)
            ]),
            json!([]),
            18 * MINUTE,
        ),
        run(
            "wf3",
            "发布检查",
            PROJECTS[1].0,
            "核对 1.1.13 的安装包和更新说明。",
            "done",
            steps,
            json!([
                state(
                    "plan",
                    "done",
                    json!("claude:layout"),
                    1,
                    json!("清单共 11 项。")
                ),
                state(
                    "build",
                    "done",
                    json!("codex:workflow"),
                    1,
                    json!("安装包校验通过。")
                ),
                state(
                    "review",
                    "done",
                    json!("claude:icons"),
                    1,
                    json!("说明与改动一致。")
                ),
                state("accept", "done", Value::Null, 0, json!("通过"))
            ]),
            json!([]),
            2 * DAY,
        ),
    ]
}

fn open_thread(id: &str) -> Value {
    let row = ROWS.iter().find(|row| row.id == id).unwrap_or(&ROWS[0]);
    let start = now_ms() - row.ago - 20 * MINUTE;
    let mut ordinal = 0;
    let mut item = |turn: &str, mut kind: Value| {
        ordinal += 1;
        kind["id"] = json!(format!("i{ordinal}"));
        kind["ordinal"] = json!(ordinal);
        kind["ts"] = json!(start + ordinal * 40_000);
        kind["turnId"] = json!(turn);
        kind
    };
    let tool = |call: &str, kind: &str, title: &str, status: &str, content: Value| {
        json!({
            "type": "tool_call", "callId": call, "kind": kind, "name": null, "title": title, "status": status,
            "input": null, "output": null, "content": content, "locations": [], "childThreadIds": []
        })
    };
    let mut items = vec![
        item(
            "t1",
            json!({ "type": "user_message", "content": [{ "type": "text", "text": "看一下会话列表在窄屏上的排版，标题不要太早截断。" }] }),
        ),
        item(
            "t1",
            json!({ "type": "reasoning", "text": "先看列表行的布局，再看标题宽度从哪里来。", "streaming": false }),
        ),
        item(
            "t1",
            tool(
                "c1",
                "read",
                "Read app/src/screens/threads.rs",
                "completed",
                json!([{ "type": "text", "text": "…" }]),
            ),
        ),
        item(
            "t1",
            tool(
                "c2",
                "search",
                "rg one_line app/src",
                "completed",
                json!([{ "type": "terminal", "command": "rg one_line app/src", "cwd": null, "output": "app/src/text.rs:354\napp/src/screens/overview.rs:120", "exitCode": 0 }]),
            ),
        ),
        item(
            "t1",
            tool(
                "c3",
                "edit",
                "Edit app/src/style.rs",
                "completed",
                json!([{ "type": "diff", "path": "app/src/style.rs", "oldText": "a", "newText": "b", "unified": null }]),
            ),
        ),
        item(
            "t1",
            json!({ "type": "agent_message", "streaming": false, "text": REPLY }),
        ),
        item(
            "t1",
            json!({ "type": "turn_end", "stopReason": "end_turn", "usage": { "input": 48210, "cachedInput": 39100, "output": 2210, "reasoning": 640, "contextUsed": 51200, "contextWindow": 200000 }, "durationMs": 94_000 }),
        ),
        item(
            "t2",
            json!({ "type": "user_message", "content": [{ "type": "text", "text": "好，运行相关测试，然后给我一个 APK。" }] }),
        ),
        item(
            "t2",
            json!({ "type": "plan", "entries": [
            { "content": "运行受影响的测试", "status": "completed" },
            { "content": "在 Android 16 上截图核对", "status": "in_progress" },
            { "content": "打包并校验签名", "status": "pending" }
        ] }),
        ),
        item(
            "t2",
            tool(
                "c4",
                "execute",
                "cargo test -p arco-mobile --lib",
                "completed",
                json!([{ "type": "terminal", "command": "cargo test -p arco-mobile --lib", "cwd": null, "output": "test result: ok. 156 passed; 0 failed", "exitCode": 0 }]),
            ),
        ),
    ];
    if row.status == "awaiting_input" {
        items.push(item("t2", json!({
            "type": "request", "requestId": "r1", "callId": "c5", "title": "运行 ./build.sh release",
            "detail": "./build.sh release --abi arm64-v8a --sign test",
            "body": { "type": "permission", "options": [
                { "id": "once", "label": "允许一次", "kind": "allow_once" },
                { "id": "always", "label": "本次会话都允许", "kind": "allow_always" },
                { "id": "no", "label": "拒绝", "kind": "reject_once" }
            ] }, "resolution": null
        })));
    } else if row.status == "running" {
        items.push(item(
            "t2",
            tool(
                "c5",
                "execute",
                "./build.sh release",
                "in_progress",
                json!([]),
            ),
        ));
    }
    json!({
        "thread": summary(row), "items": items, "hasMore": false, "seq": 40, "options": options("", ""),
        "commands": commands(),
        "usage": {
            "lastTurn": { "input": 48210, "cachedInput": 39100, "output": 2210, "reasoning": 640, "contextUsed": 51200, "contextWindow": 200000 },
            "total": { "input": 182400, "cachedInput": 150200, "output": 9120, "reasoning": 2210, "contextUsed": 51200, "contextWindow": 200000 },
            "rateLimits": [], "outputSpeed": { "tokens": 2210, "ms": 31000, "approximate": false }
        },
        "queue": if row.status == "running" { json!([
            { "id": "q1", "content": [{ "type": "text", "text": "打包前先更新版本号" }] },
            { "id": "q2", "content": [{ "type": "text", "text": "再检查一下 README 里的截图" }] }
        ]) } else { json!([]) }
    })
}

const REPLY: &str = "标题现在按实际字宽截断，不再按字符数估算。\n\n## 改动\n\n- 列表行的标题占满时间左侧的空间，`one_line` 只用来合并换行。\n- 中英文混排只做一次字形整理，长列表滚动时更省时间。\n- **状态**放在时间的位置，颜色和文字都能区分。\n\n```rust\nfn shape(p: Vec2, size: Vec2, corner: f64) -> f64 {\n    // 连续圆角：曲线从直边平缓开始\n    let q = (p - size * 0.5).abs() - size * 0.5 + corner;\n    q.smooth_length(2.5) - corner\n}\n```\n\n| 屏宽 | 改动前 | 改动后 |\n| --- | --- | --- |\n| 360 | 9 字 | 15 字 |\n| 411 | 11 字 | 18 字 |\n\n还差在真机上确认一次深色模式。";

const CODE: &str = "//! 应用的颜色、字号和共用控件。\n\nuse makepad_widgets::*;\n\n/// 一种颜色的角色。\npub const BLUE: u32 = 0x007AFF;\n\npub fn rgb(role: u32) -> Vec4 {\n    let hex = if is_dark() { dark_rgb(role) } else { role };\n    fixed_color(hex, 1.0)\n}\n";

const DIFF: &str = "diff --git a/app/src/style.rs b/app/src/style.rs\n--- a/app/src/style.rs\n+++ b/app/src/style.rs\n@@ -6,7 +6,8 @@ live_design! {\n     use link::theme::*;\n-    pub ARCO_RADIUS_GROUP = 9.0\n+    // 连续圆角\n+    pub ARCO_CORNER_CARD = 20.0\n     use link::shaders::*;\n";
