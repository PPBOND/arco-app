//! The plan limits on the home screen of the phone. `LimitsWidget.java` is the Android half: it
//! keeps what it is given, so the limits show while the app is not running as well.

use arco_mobile_core::{i18n::is_english, proto::AgentInfo};
use serde_json::{Value, json};

use super::*;
use crate::screens::usage_text::window_label;

/// More than the largest widget shows.
const SHOWN: usize = 8;

impl App {
    /// Hands the widget the limits once they are others than before. It keeps the last ones
    /// while no computer is connected, and none once no computer is paired any more.
    pub(super) fn update_widget(&mut self) {
        let limits = if self.state.hosts.is_empty() {
            Some("{}".to_owned())
        } else {
            self.state
                .session()
                .and_then(|session| limits(&session.agents, self.state.work.prefs.limits_left))
        };
        if limits.is_some() && self.widget != limits {
            services::show_limits(limits.as_deref().unwrap_or_default());
            self.widget = limits;
        }
    }
}

/// What the widget shows, or `None` as long as no agent reported a limit: the tightest window of
/// each agent first, then the others.
fn limits(agents: &[AgentInfo], left: bool) -> Option<String> {
    let mut rows: Vec<(bool, f64, Value)> = Vec::new();
    let mut read_at = 0;
    for agent in agents.iter().filter(|agent| agent.installed) {
        let mut windows: Vec<_> = agent
            .rate_limits
            .iter()
            .filter(|limit| limit.used_percent.is_finite())
            .collect();
        windows.sort_by(|a, b| b.used_percent.total_cmp(&a.used_percent));
        for (index, limit) in windows.into_iter().enumerate() {
            let window = window_label(&limit.label, &agent.id, &agent.name);
            let used = limit.used_percent.round().clamp(0.0, 100.0);
            rows.push((
                index > 0,
                used,
                json!([
                    agent.name,
                    window,
                    used as u32,
                    limit.resets_at.unwrap_or(0)
                ]),
            ));
            read_at = read_at.max(agent.rate_limits_updated_at.unwrap_or(0));
        }
    }
    if rows.is_empty() {
        return None;
    }
    rows.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.total_cmp(&a.1)));
    rows.truncate(SHOWN);
    let title = if left {
        tr!("剩余额度", "Plan limits left")
    } else {
        tr!("已用额度", "Plan limits used")
    };
    let limits: Vec<Value> = rows.into_iter().map(|(_, _, row)| row).collect();
    Some(
        json!({
            "title": title,
            "over": tr!("已重置", "reset"),
            "english": is_english(),
            "left": left,
            "at": read_at,
            "limits": limits,
        })
        .to_string(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent(id: &str, limits: Value) -> AgentInfo {
        serde_json::from_value(json!({
            "id": id, "name": id, "kind": "acp", "installed": true,
            "auth": { "state": "ok", "methods": [] },
            "capabilities": arco_mobile_core::proto::AgentCapabilities::default(),
            "rateLimits": limits, "rateLimitsUpdatedAt": 5000
        }))
        .unwrap()
    }

    #[test]
    fn the_widget_shows_the_tightest_window_of_each_agent_first() {
        let agents = [
            agent(
                "codex",
                json!([
                    { "label": "codex (5h)", "usedPercent": 91.6, "resetsAt": 9000 },
                    { "label": "codex (7d)", "usedPercent": 60.0 }
                ]),
            ),
            agent(
                "claude",
                json!([{ "label": "five_hour", "usedPercent": 12.0 }]),
            ),
            agent("pi", json!([])),
        ];
        let shown: Value = serde_json::from_str(&limits(&agents, true).unwrap()).unwrap();
        let names: Vec<(&str, u64)> = shown["limits"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| (row[0].as_str().unwrap(), row[2].as_u64().unwrap()))
            .collect();
        assert_eq!(names, [("codex", 92), ("claude", 12), ("codex", 60)]);
        assert_eq!(shown["limits"][0][3], 9000);
        assert_eq!(shown["limits"][1][3], 0);
        assert_eq!((&shown["left"], &shown["at"]), (&json!(true), &json!(5000)));
        assert_eq!(limits(&agents[2..], true), None);
    }
}
