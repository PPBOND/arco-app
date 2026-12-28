//! What the computer reports about plan limits and the model's context, read the same way by the
//! composer's tray, the model sheet and the usage pages.

use arco_mobile_core::{
    proto::{AgentInfo, RateLimit, ThreadUsage},
    tr, trf,
};

use crate::text;

/// The tightest plan limit of the agent: its window's short name and the share used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LimitMeter {
    pub window: String,
    pub percent: u32,
    /// Shows what is left instead of what is used.
    pub left: bool,
}

impl LimitMeter {
    /// "46%", or "剩 54%".
    pub fn text(&self) -> String {
        if self.left {
            trf!("剩 {}%", "{}% left", 100 - self.percent.min(100))
        } else {
            format!("{}%", self.percent)
        }
    }

    /// How much of the ring is drawn.
    pub fn share(&self) -> f64 {
        let used = f64::from(self.percent.min(100)) / 100.0;
        if self.left { 1.0 - used } else { used }
    }
}

/// The tightest of an agent's plan limits, like Kettu's ring: the window with the largest share
/// used. A window whose reset time has passed counts as unused, as the host has not reported
/// it since.
pub fn limit_meter(limits: &[RateLimit], now_ms: i64) -> Option<LimitMeter> {
    limits
        .iter()
        .filter(|limit| limit.used_percent.is_finite())
        .map(|limit| {
            let reset = limit.resets_at.is_some_and(|at| at <= now_ms);
            let used = if reset { 0.0 } else { limit.used_percent };
            (limit, used)
        })
        .max_by(|(_, a), (_, b)| a.total_cmp(b))
        .map(|(limit, used)| LimitMeter {
            window: limit_window(&limit.label),
            percent: used.round().clamp(0.0, 100.0) as u32,
            left: false,
        })
}

/// A short name for a plan limit's window: "5h" for Claude's `five_hour` or Codex's
/// "codex (5h)", "7d" for weekly windows, else the label itself, shortened.
pub fn limit_window(label: &str) -> String {
    let lower = label.trim().to_ascii_lowercase();
    // Codex puts the window's length in brackets at the end.
    if let Some(name) = lower
        .rsplit_once('(')
        .and_then(|(_, rest)| rest.strip_suffix(')'))
        .and_then(duration_name)
    {
        return name;
    }
    if let Some(name) = duration_name(&lower) {
        return name;
    }
    let has = |words: &[&str]| words.iter().any(|word| lower.contains(word));
    if has(&["five_hour", "five hour", "5-hour", "5 hour"]) {
        tr!("5小时", "5h").to_owned()
    } else if has(&["seven_day", "seven day", "weekly", "week", "7-day", "7 day"]) {
        tr!("7天", "7d").to_owned()
    } else if has(&["month"]) {
        tr!("30天", "30d").to_owned()
    } else {
        text::one_line(label, 10)
    }
}

/// "5h", "7d" or "300m" as Kettu names a window's length.
fn duration_name(text: &str) -> Option<String> {
    let text = text.trim();
    let unit = text.chars().last()?;
    let count: u32 = text[..text.len() - unit.len_utf8()].trim().parse().ok()?;
    Some(match unit {
        'h' => trf!("{count}小时", "{count}h"),
        'd' => trf!("{count}天", "{count}d"),
        'm' => trf!("{count}分钟", "{count}m"),
        _ => return None,
    })
}

/// The limits shown for a conversation, as the desktop picks them: the conversation's live
/// copy while the agent's own reading is the one in use, else the agent's stored reading or the
/// external feed. `true` for the live copy. The tray and the usage page both show these, so
/// they never disagree.
pub fn conversation_limits<'a>(
    usage: Option<&'a ThreadUsage>,
    agent: Option<&'a AgentInfo>,
) -> (&'a [RateLimit], bool) {
    let external = agent.is_some_and(|agent| agent.rate_limits_external);
    if let Some(usage) = usage
        && !external
        && !usage.rate_limits.is_empty()
    {
        return (&usage.rate_limits, true);
    }
    (agent.map_or(&[][..], |agent| &agent.rate_limits), false)
}

/// The tokens in the model's context and its size, as the desktop reads them: the last turn's
/// context, or its input, against the last turn's or the total's window.
pub fn context_tokens(usage: &ThreadUsage) -> Option<(u64, u64)> {
    let last = usage.last_turn.as_ref();
    let used = last.and_then(|turn| turn.context_used.or(turn.input))?;
    let window = last
        .and_then(|turn| turn.context_window)
        .or_else(|| usage.total.as_ref().and_then(|total| total.context_window))?;
    (used > 0 && window > 0).then_some((used, window))
}

/// How full the model's context is, in percent, when the agent reports it: the share of
/// [`context_tokens`], rounded as the usage page shows it.
pub fn context_percent(usage: &ThreadUsage) -> Option<u32> {
    let (used, window) = context_tokens(usage)?;
    Some(((used as f64 / window as f64).min(1.0) * 100.0).round() as u32)
}

#[cfg(test)]
mod tests {
    use arco_mobile_core::proto::TokenUsage;

    use super::*;

    fn limit(label: &str, used: f64, resets_at: Option<i64>) -> RateLimit {
        RateLimit {
            label: label.into(),
            used_percent: used,
            resets_at,
            detail: None,
        }
    }

    #[test]
    fn the_tightest_limit_window_names_its_length() {
        let limits = [
            limit("five_hour", 23.4, None),
            limit("weekly", 61.0, Some(2_000)),
            limit("codex (7d)", 99.0, Some(500)),
        ];
        // At 1000 ms the Codex window has reset: the weekly one is the tightest.
        let meter = limit_meter(&limits, 1_000).unwrap();
        assert_eq!(meter.percent, 61);
        assert_eq!(meter.window, limit_window("weekly"));
        // Before that the Codex window wins.
        assert_eq!(limit_meter(&limits, 100).unwrap().percent, 99);
        assert_eq!(limit_meter(&[], 0), None);
        // A reading that is not a number is left out.
        assert_eq!(limit_meter(&[limit("x", f64::NAN, None)], 0), None);
        assert_eq!(
            limit_meter(&[limit("x", 140.0, None)], 0).unwrap().percent,
            100
        );
    }

    #[test]
    fn window_names_are_short() {
        // Tests speak the default language, Chinese.
        assert_eq!(limit_window("five_hour"), "5小时");
        assert_eq!(limit_window("codex (5h)"), "5小时");
        assert_eq!(limit_window("GPT-5 (7d)"), "7天");
        assert_eq!(limit_window("seven_day_opus"), "7天");
        assert_eq!(limit_window("Weekly"), "7天");
        assert_eq!(limit_window("codex (300m)"), "300分钟");
        assert_eq!(limit_window("credits"), "credits");
        let long = limit_window("a very long custom window");
        assert!(long.ends_with('…') && long.chars().count() <= 10, "{long}");
    }

    #[test]
    fn the_context_share_comes_from_the_last_turn() {
        let usage = |used: Option<u64>, window: Option<u64>| ThreadUsage {
            last_turn: Some(TokenUsage {
                context_used: used,
                context_window: window,
                ..Default::default()
            }),
            ..Default::default()
        };
        assert_eq!(
            context_percent(&usage(Some(42_000), Some(200_000))),
            Some(21)
        );
        assert_eq!(context_percent(&usage(Some(300), Some(200))), Some(100));
        assert_eq!(context_percent(&usage(Some(1), Some(0))), None);
        assert_eq!(context_percent(&usage(None, Some(200))), None);
        assert_eq!(context_percent(&ThreadUsage::default()), None);
        // Like the usage page: the input stands in for the context, the total's window for the
        // last turn's.
        let input_only = ThreadUsage {
            last_turn: Some(TokenUsage {
                input: Some(50),
                ..Default::default()
            }),
            total: Some(TokenUsage {
                context_window: Some(100),
                ..Default::default()
            }),
            ..Default::default()
        };
        assert_eq!(context_percent(&input_only), Some(50));
    }
}
