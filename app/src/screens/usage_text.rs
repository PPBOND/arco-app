//! How the usage pages write limits, times and counts.

use arco_mobile_core::{
    proto::{AgentInfo, RateLimit},
    tr, trf, usage,
};

pub(super) use crate::text::compact;

pub(super) const MINUTE: i64 = 60_000;
pub(super) const DAY: i64 = usage::DAY;

/// The window closest to its limit that has not reset since it was read.
pub(super) fn fullest<'a>(
    agents: &[&'a AgentInfo],
    now: i64,
) -> Option<(&'a AgentInfo, &'a RateLimit)> {
    let mut best: Option<(&AgentInfo, &RateLimit)> = None;
    for &agent in agents {
        for limit in &agent.rate_limits {
            if limit.resets_at.is_some_and(|at| at <= now) {
                continue;
            }
            if best.is_none_or(|(_, known)| percent(limit) > percent(known)) {
                best = Some((agent, limit));
            }
        }
    }
    best
}

/// The share used, rounded and kept within 0 to 100 like the desktop's.
pub(super) fn percent(limit: &RateLimit) -> u32 {
    limit.used_percent.clamp(0.0, 100.0).round() as u32
}

/// A window as people say it: "five_hour" reads "5 小时", "seven_day_opus" "7 天 · Opus",
/// "Gemini Models (7d)" "Gemini Models · 7 天", and "codex (5h)" "5 小时" on Codex's own card.
/// Anything else stays as the agent wrote it.
pub(crate) fn window_label(label: &str, id: &str, name: &str) -> String {
    let label = label.trim();
    let (group, inner) = match label
        .strip_suffix(')')
        .and_then(|rest| rest.rsplit_once(" ("))
    {
        Some((group, inner)) => (Some(group.trim()), inner.trim()),
        None => (None, label),
    };
    let Some(span) = span(inner) else {
        return label.to_owned();
    };
    let own = |group: &str| group.eq_ignore_ascii_case(id) || group.eq_ignore_ascii_case(name);
    match group.filter(|group| !group.is_empty() && !own(group)) {
        Some(group) => format!("{group} · {span}"),
        None => span,
    }
}

/// "five_hour", "5h", "7 days", "weekly_opus" and the like in the interface's words, with what
/// follows the length (a model) after it; `None` for anything else.
fn span(text: &str) -> Option<String> {
    let (count, unit, scope) = parse_span(text)?;
    let length = match (count, unit) {
        (1, 'd') => tr!("每日", "Daily").to_owned(),
        (1, 'M') => tr!("每月", "Monthly").to_owned(),
        (_, 'm') => trf!("{count} 分钟", "{count}-minute"),
        (_, 'h') => trf!("{count} 小时", "{count}-hour"),
        (_, 'd') => trf!("{count} 天", "{count}-day"),
        _ => trf!("{count} 周", "{count}-week"),
    };
    let scope: Vec<String> = scope.iter().map(|word| capitalized(word)).collect();
    if scope.is_empty() {
        Some(length)
    } else {
        Some(format!("{length} · {}", scope.join(" ")))
    }
}

/// The count and the unit of a window's length, and the words after them.
fn parse_span(text: &str) -> Option<(u32, char, Vec<String>)> {
    let lower = text.to_ascii_lowercase();
    let mut words = lower.split(['_', ' ', '-']).filter(|word| !word.is_empty());
    let first = words.next()?;
    let (count, unit) = match first {
        "weekly" => (7, 'd'),
        "daily" => (1, 'd'),
        "monthly" => (1, 'M'),
        _ => match number(first) {
            Some(count) => (count, unit(words.next()?)?),
            None => {
                let digits = first.find(|ch: char| !ch.is_ascii_digit())?;
                let (count, unit_text) = first.split_at(digits);
                (count.parse().ok()?, unit(unit_text)?)
            }
        },
    };
    Some((count, unit, words.map(str::to_owned).collect()))
}

/// How long a window lasts, in milliseconds, when its label says so.
pub(super) fn window_length(label: &str) -> Option<i64> {
    let label = label.trim();
    let inner = label
        .strip_suffix(')')
        .and_then(|rest| rest.rsplit_once(" ("))
        .map_or(label, |(_, inner)| inner);
    let (count, unit, _) = parse_span(inner)?;
    let unit = match unit {
        'm' => MINUTE,
        'h' => 60 * MINUTE,
        'd' => DAY,
        'w' => 7 * DAY,
        _ => 30 * DAY,
    };
    Some(i64::from(count) * unit)
}

/// How long the rest of a window lasts at the pace so far, when that is not until its reset.
/// `read_at` is when the share was true. Early in a window, or while little of it is used, a pace
/// says nothing yet.
pub(super) fn used_up_in(limit: &RateLimit, read_at: i64, now: i64) -> Option<i64> {
    let (resets_at, length) = (limit.resets_at?, window_length(&limit.label)?);
    let used = limit.used_percent;
    let elapsed = read_at.min(now) - (resets_at - length);
    if !(10.0..100.0).contains(&used) || elapsed < length / 20 || resets_at <= now {
        return None;
    }
    let end = read_at.min(now) as f64 + elapsed as f64 * (100.0 - used) / used;
    // A little before the reset is as good as in time.
    (end < (resets_at - length / 50) as f64).then(|| (end as i64 - now).max(MINUTE))
}

/// "five" or "5" as a count of window lengths.
fn number(word: &str) -> Option<u32> {
    const WORDS: [&str; 12] = [
        "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven",
        "twelve",
    ];
    if let Some(index) = WORDS.iter().position(|known| *known == word) {
        return Some(index as u32 + 1);
    }
    word.parse().ok()
}

fn unit(word: &str) -> Option<char> {
    match word {
        "m" | "min" | "mins" | "minute" | "minutes" => Some('m'),
        "h" | "hr" | "hrs" | "hour" | "hours" => Some('h'),
        "d" | "day" | "days" => Some('d'),
        "w" | "wk" | "week" | "weeks" => Some('w'),
        _ => None,
    }
}

fn capitalized(word: &str) -> String {
    let mut chars = word.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// Time left, to the minute and rounded up so it never reads zero: "1 天 3 小时", "2 小时
/// 14 分", "5 分钟".
pub(super) fn countdown(ms: i64) -> String {
    let minutes = ms.max(1).unsigned_abs().div_ceil(MINUTE as u64);
    let (days, hours, rest) = (minutes / 1440, minutes % 1440 / 60, minutes % 60);
    if days > 0 {
        trf!("{days} 天 {hours} 小时", "{days}d {hours}h")
    } else if hours > 0 {
        trf!("{hours} 小时 {rest} 分", "{hours}h {rest}m")
    } else {
        trf!("{rest} 分钟", "{rest}m")
    }
}

/// "12月16日 周二", "Tue, Dec 16".
pub(super) fn day_name(day: i64) -> String {
    let (_, month, of_month) = usage::date(day);
    let (month, weekday) = (month_name(month), weekday_name(day));
    trf!(
        "{month}{of_month}日 {weekday}",
        "{weekday}, {month} {of_month}"
    )
}

/// The weekday of a day counted from 1970-01-01.
pub(super) fn weekday_name(day: i64) -> &'static str {
    match usage::weekday(day) {
        0 => tr!("周一", "Mon"),
        1 => tr!("周二", "Tue"),
        2 => tr!("周三", "Wed"),
        3 => tr!("周四", "Thu"),
        4 => tr!("周五", "Fri"),
        5 => tr!("周六", "Sat"),
        _ => tr!("周日", "Sun"),
    }
}

pub(super) fn month_name(month: u32) -> &'static str {
    match month {
        1 => tr!("1月", "Jan"),
        2 => tr!("2月", "Feb"),
        3 => tr!("3月", "Mar"),
        4 => tr!("4月", "Apr"),
        5 => tr!("5月", "May"),
        6 => tr!("6月", "Jun"),
        7 => tr!("7月", "Jul"),
        8 => tr!("8月", "Aug"),
        9 => tr!("9月", "Sep"),
        10 => tr!("10月", "Oct"),
        11 => tr!("11月", "Nov"),
        _ => tr!("12月", "Dec"),
    }
}

/// The local time of day, "18:05".
pub(super) fn clock(ms: i64, offset: i64) -> String {
    let minutes = (ms + offset).rem_euclid(DAY) / MINUTE;
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

/// At most one decimal, like the desktop's rates: 42, 42.3.
pub(super) fn one_decimal(value: f64) -> String {
    let tenths = (value.max(0.0) * 10.0).round() as u64;
    if tenths.is_multiple_of(10) {
        (tenths / 10).to_string()
    } else {
        format!("{}.{}", tenths / 10, tenths % 10)
    }
}
