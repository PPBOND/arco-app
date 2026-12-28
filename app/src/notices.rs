//! What is worth telling the user while the app is in the background: a conversation or a workflow
//! that finished, failed or waits for them now. A [`Watch`] starts from where each stood when the
//! app left the screen and names what changed since.

use std::collections::HashMap;

use arco_mobile_core::{
    proto::{
        ThreadStatus, ThreadSummary,
        rpc::{WorkflowRun, WorkflowRunStatus},
    },
    session::Session,
    tr,
};

use crate::text;

/// What one notification has room for once it is unfolded.
const TEXT_COLUMNS: usize = 240;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stand {
    Quiet,
    Working,
    Waiting,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    /// The conversation or the workflow: a later notice about it takes this one's place.
    pub key: String,
    pub title: String,
    pub text: String,
    /// What a tap opens: a conversation, or `workflow:` and a run.
    pub thread: Option<String>,
    /// Nothing goes on until the user acts.
    pub urgent: bool,
}

#[derive(Debug, Default)]
pub struct Watch {
    stands: HashMap<String, Stand>,
}

fn thread_stand(thread: &ThreadSummary) -> Stand {
    match thread.status {
        ThreadStatus::Idle => Stand::Quiet,
        ThreadStatus::Running => Stand::Working,
        ThreadStatus::AwaitingInput => Stand::Waiting,
        ThreadStatus::Error => Stand::Failed,
    }
}

fn run_stand(run: &WorkflowRun) -> Stand {
    match run.status {
        WorkflowRunStatus::Running => Stand::Working,
        WorkflowRunStatus::NeedsAttention => Stand::Waiting,
        WorkflowRunStatus::Done | WorkflowRunStatus::Stopped => Stand::Quiet,
    }
}

/// What a subject that stood at `before` has to say now; nothing for what the user knew or caused.
fn news(before: Option<Stand>, now: Stand) -> Option<&'static str> {
    match (before, now) {
        (Some(before), now) if before == now => None,
        (_, Stand::Waiting) => Some(tr!("等你处理", "Waits for you")),
        // One this phone did not know, such as an older conversation that came with a new list.
        (None, _) => None,
        (Some(Stand::Working | Stand::Waiting), Stand::Quiet) => Some(tr!("已完成", "Finished")),
        (Some(_), Stand::Failed) => Some(tr!("出错了", "Failed")),
        (Some(_), Stand::Quiet | Stand::Working) => None,
    }
}

fn notice(
    key: String,
    title: &str,
    said: &str,
    news: &str,
    thread: Option<String>,
    now: Stand,
) -> Notice {
    let title = text::flat(title);
    let said = text::cut(said.trim(), TEXT_COLUMNS);
    Notice {
        key,
        title: if title.is_empty() {
            tr!("未命名会话", "Untitled").to_owned()
        } else {
            title
        },
        text: if said.is_empty() {
            news.to_owned()
        } else {
            format!("{news} · {said}")
        },
        thread,
        urgent: now == Stand::Waiting,
    }
}

impl Watch {
    /// Starts from where everything stands now.
    pub fn new(session: &Session) -> Self {
        let mut watch = Self::default();
        watch.update(session);
        watch
    }

    /// What changed since the last look.
    pub fn update(&mut self, session: &Session) -> Vec<Notice> {
        let mut notices = Vec::new();
        for thread in &session.recent {
            let now = thread_stand(thread);
            let before = self.stands.insert(thread.id.clone(), now);
            if let Some(news) = news(before, now) {
                let said = thread.preview.as_deref().unwrap_or_default();
                notices.push(notice(
                    thread.id.clone(),
                    &thread.title,
                    said,
                    news,
                    Some(thread.id.clone()),
                    now,
                ));
            }
        }
        for run in &session.workflows.runs {
            let key = format!("workflow:{}", run.id);
            let now = run_stand(run);
            let before = self.stands.insert(key.clone(), now);
            if run.status == WorkflowRunStatus::Stopped {
                continue;
            }
            if let Some(news) = news(before, now) {
                let said = run.task.as_deref().unwrap_or_default();
                notices.push(notice(
                    key.clone(),
                    &run.template.name,
                    said,
                    news,
                    Some(key),
                    now,
                ));
            }
        }
        notices
    }
}

/// How many conversations and workflows go on: a watch ends with the last of them.
pub fn going_on(session: &Session) -> usize {
    let runs = session.workflows.runs.iter();
    session.active.len() + runs.filter(|run| run_stand(run) != Stand::Quiet).count()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn thread(id: &str, status: &str) -> ThreadSummary {
        serde_json::from_value(json!({
            "id": id, "agentId": "claude", "nativeId": id, "title": "整理  发布说明\n", "preview": "清单共 11 项",
            "cwd": "/work", "createdAt": 1, "updatedAt": 2, "source": "arco", "origin": null, "status": status,
            "live": true, "resumable": true, "parent": null, "childCount": 0, "model": null, "archived": false,
        }))
        .unwrap()
    }

    fn told(
        watch: &mut Watch,
        session: &mut Session,
        threads: &[(&str, &str)],
    ) -> Vec<(String, String, bool)> {
        session.recent = threads
            .iter()
            .map(|(id, status)| thread(id, status))
            .collect();
        watch
            .update(session)
            .into_iter()
            .map(|notice| (notice.key, notice.text, notice.urgent))
            .collect()
    }

    #[test]
    fn a_watch_tells_what_changed_since_the_app_left() {
        let mut session = Session::new("device");
        session.recent = vec![
            thread("a", "running"),
            thread("b", "awaiting_input"),
            thread("c", "error"),
            thread("d", "idle"),
        ];
        let mut watch = Watch::new(&session);
        let mut told = |threads: &[(&str, &str)]| told(&mut watch, &mut session, threads);
        // What the user left behind is no news, nor is an old conversation that came with a list.
        assert!(
            told(&[
                ("a", "running"),
                ("b", "awaiting_input"),
                ("c", "error"),
                ("d", "idle"),
                ("old", "error")
            ])
            .is_empty()
        );
        assert_eq!(
            told(&[
                ("a", "awaiting_input"),
                ("b", "idle"),
                ("d", "running"),
                ("new", "awaiting_input")
            ]),
            [
                ("a".to_owned(), "等你处理 · 清单共 11 项".to_owned(), true),
                ("b".to_owned(), "已完成 · 清单共 11 项".to_owned(), false),
                ("new".to_owned(), "等你处理 · 清单共 11 项".to_owned(), true),
            ]
        );
        // Answered on the computer, it goes on without a word until it fails.
        assert!(told(&[("a", "running"), ("d", "running")]).is_empty());
        assert_eq!(
            told(&[("a", "error"), ("d", "idle")]),
            [
                ("a".to_owned(), "出错了 · 清单共 11 项".to_owned(), false),
                ("d".to_owned(), "已完成 · 清单共 11 项".to_owned(), false),
            ]
        );
        assert!(told(&[("a", "error"), ("d", "idle")]).is_empty());
    }

    #[test]
    fn a_notice_names_its_conversation_on_one_line() {
        let mut session = Session::new("device");
        let mut watch = Watch::new(&session);
        session.recent = vec![thread("a", "awaiting_input")];
        let notices = watch.update(&session);
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0].title, "整理 发布说明");
        assert_eq!(notices[0].thread.as_deref(), Some("a"));
    }

    #[test]
    fn a_waiting_workflow_names_its_run() {
        let mut session = Session::new("device");
        let mut watch = Watch::new(&session);
        session.workflows.runs = vec![serde_json::from_value(json!({
            "id": "r", "cwd": "/work", "task": "发布", "status": "needs_attention", "archived": false,
            "createdAt": 1, "updatedAt": 1, "sendBacks": {}, "steps": [], "attention": [],
            "template": { "id": "t", "name": "Review", "updatedAt": 1, "steps": [] },
        }))
        .unwrap()];
        let notices = watch.update(&session);
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0].thread.as_deref(), Some("workflow:r"));
    }
}
