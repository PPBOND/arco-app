//! What the usage page says about tokens: how many a period took and when, which models, projects
//! and agents took them, and the last year by day. The numbers are the computer's own count of the
//! agents' session files, see `arco_mobile_core::usage`.

use arco_mobile_core::{
    proto::rpc::UsageTokens,
    session::Session,
    tr, trf,
    usage::{self, Bar, Clock, Period, Share, Summary, Year, total},
};
use super::{
    usage::{Row, Tile},
    usage_text::{DAY, MINUTE, clock, compact, day_name, month_name, weekday_name},
};
use crate::{
    app::project_name,
    kit::{
        agent_mark,
        charts::{Bars, Days, round_scale},
    },
};

/// What the shares of a period are split by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum By {
    #[default]
    Model,
    Project,
    Agent,
}

impl By {
    pub const ALL: [By; 3] = [By::Model, By::Project, By::Agent];
}

/// What the page shows of the tokens, and what the user points at.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(super) struct View {
    pub period: Period,
    pub by: By,
    pub bar: Option<usize>,
    pub day: Option<usize>,
    /// The bars of another period, which grow from the ground.
    pub anew: bool,
}

/// Shares listed one by one; the rest is one more line.
const LISTED: usize = 6;

/// The mark in front of a share.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Mark {
    /// The logo of an agent, or of the maker of a model.
    Logo(String),
    Folder,
    Rest,
}

/// One line of the shares.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Part {
    pub mark: Mark,
    pub name: String,
    pub value: String,
    pub percent: String,
    /// Against the largest one.
    pub share: f64,
    pub divider: bool,
}

pub(super) fn period_name(period: Period) -> &'static str {
    match period {
        Period::Today => tr!("今天", "Today"),
        Period::Week => tr!("7 天", "7 days"),
        Period::Month => tr!("30 天", "30 days"),
        Period::Year => tr!("一年", "Year"),
    }
}

pub(super) fn by_name(by: By) -> &'static str {
    match by {
        By::Model => tr!("模型", "Models"),
        By::Project => tr!("项目", "Projects"),
        By::Agent => tr!("智能体", "Agents"),
    }
}

/// The rows about tokens, under the limits.
pub(super) fn token_rows(
    rows: &mut Vec<Row>,
    session: &Session,
    view: View,
    now: i64,
    clock: Clock,
) {
    let counted = &session.usage;
    if !counted.asked() {
        return;
    }
    rows.push(Row::Section {
        title: tr!("Token 用量", "Tokens").to_owned(),
        count: String::new(),
        note: String::new(),
    });
    if counted.unsupported {
        rows.push(Row::Missing);
        return;
    }
    let summary = counted.summary(view.period, now);
    if summary.is_none() {
        let text = match &counted.error {
            Some(error) => trf!(
                "没能读取 token 统计：{error}",
                "Could not read the token counts: {error}"
            ),
            None if counted.loading() => {
                tr!("正在读取 token 统计…", "Reading the token counts…").to_owned()
            }
            None => tr!("连上电脑后会显示。", "Shows once connected.").to_owned(),
        };
        rows.push(Row::Note(text));
        return;
    }
    rows.push(Row::Periods(view.period));
    if let Some(summary) = &summary {
        activity(rows, session, summary, view, now, clock);
        shares(rows, session, summary, view.by);
    }
    if let Some(year) = counted.year().filter(|year| year.active > 0) {
        calendar(rows, &year, view.day, now, clock);
    }
    rows.push(Row::Note(scope(session)));
}

/// Which records the numbers come from.
fn scope(session: &Session) -> String {
    let names: Vec<&str> = session
        .usage
        .agents
        .iter()
        .map(|id| agent_name(session, id))
        .collect();
    trf!(
        "统计这台电脑上 {} 的本地记录，含子会话和已归档会话。输入包含从缓存读取的部分。",
        "Counted from the records of {} on this computer, with sub-conversations and archived ones. Input includes what came from the cache.",
        names.join(tr!("、", ", "))
    )
}

fn agent_name<'a>(session: &'a Session, id: &'a str) -> &'a str {
    session
        .agents
        .iter()
        .find(|agent| agent.id == id)
        .map_or(id, |agent| agent.name.as_str())
}

fn activity(
    rows: &mut Vec<Row>,
    session: &Session,
    summary: &Summary,
    view: View,
    now: i64,
    clock: Clock,
) {
    let bar = view.bar.and_then(|bar| summary.bars.get(bar));
    let shown = bar.map_or(&summary.tokens, |bar| &bar.tokens);
    rows.push(Row::Figure {
        caption: bar.map_or_else(
            || {
                match view.period {
                    Period::Today => tr!("今天到现在", "Today so far"),
                    Period::Week => tr!("最近 7 天", "Last 7 days"),
                    Period::Month => tr!("最近 30 天", "Last 30 days"),
                    Period::Year => tr!("最近 12 个月", "Last 12 months"),
                }
                .to_owned()
            },
            |bar| bar_time(bar, view.period, clock),
        ),
        value: compact(total(shown)),
        note: if bar.is_some() {
            String::new()
        } else {
            comparison(summary, view.period)
        },
    });
    if let Some(reading) = session.usage.reading {
        rows.push(Row::Reading {
            text: if reading.total == 0 {
                tr!("正在查找会话记录…", "Looking for session records…").to_owned()
            } else {
                trf!(
                    "正在统计会话记录 {}/{}，数字还会增加",
                    "Counting session records {}/{}, numbers still grow",
                    reading.done,
                    reading.total
                )
            },
            share: f64::from(reading.done) / f64::from(reading.total.max(1)),
        });
    }
    rows.push(Row::Chart {
        bars: bars(summary, view.period, now, clock),
        focus: view.bar.filter(|bar| *bar < summary.bars.len()),
        anew: view.anew,
    });
    let legend: Vec<_> = summary
        .agents
        .iter()
        .enumerate()
        .take(6)
        .map(|(index, share)| {
            let used = bar.map_or_else(|| total(&share.tokens), |bar| bar.parts[index]);
            (
                agent_mark::chart_color(&share.key),
                agent_name(session, &share.key).to_owned(),
                compact(used),
            )
        })
        .collect();
    if !legend.is_empty() {
        rows.push(Row::Legend(legend));
    }
    for pair in tiles(shown).chunks(2) {
        rows.push(Row::Tiles(pair[0].clone(), pair.get(1).cloned()));
    }
    rows.push(Row::End);
}

/// "日均 1.02B，比前 7 天多 12%", and for today how it compares with yesterday until now.
fn comparison(summary: &Summary, period: Period) -> String {
    let average = summary.daily.map(|daily| {
        let daily = compact(daily);
        if period == Period::Year {
            trf!("有用量的日子平均 {daily}", "{daily} on an active day")
        } else {
            trf!("日均 {daily}", "{daily} a day")
        }
    });
    let than = match period {
        Period::Today => tr!("昨天此时", "yesterday by now"),
        Period::Week => tr!("前 7 天", "the 7 days before"),
        _ => tr!("前 30 天", "the 30 days before"),
    };
    let change = summary.change.map(|change| {
        let percent = (change.abs() * 100.0).round() as u32;
        if change >= 1.0 {
            let times = ((change + 1.0) * 10.0).round() / 10.0;
            trf!("是{than}的 {times} 倍", "{times}× {than}")
        } else if percent < 2 {
            trf!("和{than}差不多", "about the same as {than}")
        } else if change > 0.0 {
            trf!("比{than}多 {percent}%", "{percent}% more than {than}")
        } else {
            trf!("比{than}少 {percent}%", "{percent}% less than {than}")
        }
    });
    [average, change]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(tr!("，", ", "))
}

/// How today compares, for the summary at the top of the page.
pub(super) fn today_note(session: &Session, now: i64) -> String {
    let today = session.usage.summary(Period::Today, now);
    today.map_or_else(String::new, |today| comparison(&today, Period::Today))
}

/// "14:00–15:00", "12月21日 周一" or "2026年10月".
fn bar_time(bar: &Bar, period: Period, offset: Clock) -> String {
    let day = usage::day_of(bar.start, offset);
    match period {
        Period::Today => {
            let end = clock(bar.end - MINUTE, offset(bar.start));
            // The last hour of a day ends at midnight.
            let end = if end == "23:59" {
                "24:00".to_owned()
            } else {
                clock(bar.end, offset(bar.start))
            };
            format!("{}–{end}", clock(bar.start, offset(bar.start)))
        }
        Period::Week | Period::Month => day_name(day),
        Period::Year => {
            let (year, month, _) = usage::date(day);
            let name = month_name(month);
            trf!("{year}年{name}", "{name} {year}")
        }
    }
}

/// The chart of a period: bars, the texts under them and beside them, and the average day.
fn bars(summary: &Summary, period: Period, now: i64, clock: Clock) -> Bars {
    let count = summary.bars.len();
    let last = count.saturating_sub(1);
    let day = |index: usize| usage::day_of(summary.bars[index].start, clock);
    let hours = |index: usize| (summary.bars[index].start - summary.bars[0].start) / usage::HOUR;
    let time = |index: usize| -> Option<String> {
        match period {
            Period::Today => (hours(index) % 6 == 0).then(|| format!("{}:00", hours(index))),
            Period::Week if index == last => Some(tr!("今天", "Today").to_owned()),
            Period::Week => Some(weekday_name(day(index)).to_owned()),
            Period::Month => (last - index).is_multiple_of(7).then(|| {
                let (_, month, day) = usage::date(day(index));
                format!("{month}/{day}")
            }),
            Period::Year => {
                let (_, month, _) = usage::date(day(index));
                (last - index).is_multiple_of(2).then(|| month_name(month).to_owned())
            }
        }
    };
    let highest = summary.bars.iter().map(|bar| total(&bar.tokens)).max();
    let average = summary
        .daily
        .filter(|_| matches!(period, Period::Week | Period::Month));
    let (top, middle) = round_scale(highest.unwrap_or(0));
    let used = total(&summary.tokens) > 0;
    Bars {
        parts: summary.bars.iter().map(|bar| bar.parts.clone()).collect(),
        colors: summary
            .agents
            .iter()
            .map(|share| agent_mark::chart_color(&share.key))
            .collect(),
        ahead: summary.bars.partition_point(|bar| bar.start <= now),
        times: (0..count)
            .filter_map(|index| Some((index, time(index)?)))
            .collect(),
        top,
        // An empty chart has nothing to measure.
        lines: if used {
            vec![
                (0, String::new()),
                (middle, scale_text(middle)),
                (top, scale_text(top)),
            ]
        } else {
            vec![(0, String::new())]
        },
        average,
    }
}

/// A round amount beside the chart: "500", "20k", "1.5B".
fn scale_text(amount: u64) -> String {
    let (unit, name) = match amount {
        0..1_000 => return amount.to_string(),
        1_000..1_000_000 => (1e3, "k"),
        1_000_000..1_000_000_000 => (1e6, "M"),
        _ => (1e9, "B"),
    };
    let value = (amount as f64 / unit * 10.0).round() / 10.0;
    format!("{value}{name}")
}

fn tiles(tokens: &UsageTokens) -> [Tile; 4] {
    let tile = |label: &str, value: String, sub: String| Tile {
        label: label.to_owned(),
        value,
        sub,
    };
    let cached = if tokens.input > 0 {
        let rate = tokens.cached_input as f64 / tokens.input as f64 * 100.0;
        // Close to all of it is not all of it.
        let rate = if rate > 99.0 && rate < 100.0 {
            (rate * 10.0).floor() / 10.0
        } else {
            rate.round()
        };
        format!("{rate}%")
    } else {
        "–".to_owned()
    };
    [
        tile(
            tr!("输入", "Input"),
            compact(tokens.input),
            trf!(
                "未命中缓存 {}",
                "{} not cached",
                compact(tokens.input.saturating_sub(tokens.cached_input))
            ),
        ),
        tile(
            tr!("输出", "Output"),
            compact(tokens.output),
            trf!("含推理 {}", "{} reasoning", compact(tokens.reasoning)),
        ),
        tile(
            tr!("缓存命中率", "Cache hit rate"),
            cached,
            trf!("命中 {}", "{} read", compact(tokens.cached_input)),
        ),
        tile(
            tr!("轮次", "Turns"),
            compact(tokens.turns),
            trf!("{} 次请求", "{} requests", compact(tokens.requests)),
        ),
    ]
}

/// "Opus 5.6" for "claude/claude-opus-5-6", "GPT-6.3 Astra" for "gpt-6.3-astra". Anything else
/// stays as the agent wrote it.
pub(super) fn model_name(model: &str) -> String {
    let short = model.rsplit('/').next().unwrap_or(model);
    let short = short.split('[').next().unwrap_or(short);
    let mut words = short.split('-').filter(|word| !word.is_empty());
    let (mut name, first) = match words.next() {
        Some("claude") => (String::new(), true),
        Some("gpt") => match words.next() {
            Some(version) => (format!("GPT-{version}"), false),
            None => return short.to_owned(),
        },
        _ => return short.to_owned(),
    };
    let mut numbers = false;
    for word in words {
        // The day a snapshot was made.
        if word.len() == 8 && word.bytes().all(|byte| byte.is_ascii_digit()) {
            continue;
        }
        let number = word.bytes().all(|byte| byte.is_ascii_digit());
        if number && numbers {
            name.push('.');
        } else if !name.is_empty() {
            name.push(' ');
        }
        numbers = number && first;
        let mut letters = word.chars();
        if let Some(letter) = letters.next() {
            name.extend(letter.to_uppercase());
            name.extend(letters);
        }
    }
    if name.is_empty() {
        short.to_owned()
    } else {
        name
    }
}

/// The agent whose logo stands for the maker of a model.
fn maker(model: &str) -> String {
    let lower = model.to_ascii_lowercase();
    const MAKERS: [(&str, &str); 12] = [
        ("claude", "claude"),
        ("opus", "claude"),
        ("sonnet", "claude"),
        ("haiku", "claude"),
        ("gpt", "codex"),
        ("codex", "codex"),
        ("gemini", "gemini"),
        ("deepseek", "deepseek"),
        ("kimi", "kimi"),
        ("qwen", "qwen-code"),
        ("grok", "grok"),
        ("mistral", "vibe"),
    ];
    MAKERS
        .iter()
        .find(|(part, _)| lower.contains(part))
        .map_or(lower.clone(), |(_, logo)| (*logo).to_owned())
}

/// The project a folder belongs to. A worktree counts for the project with its folder's name.
fn project_of(session: &Session, cwd: &str) -> String {
    let projects = &session.projects;
    let named = |path: &str| {
        projects
            .iter()
            .find(|project| project.path == path)
            .map(|project| project.name.clone())
            .filter(|name| !name.trim().is_empty())
    };
    let folder = project_name(cwd);
    if cwd.split(['/', '\\']).any(|part| part == "worktrees") {
        let main = projects.iter().find(|project| {
            project_name(&project.path) == folder
                && !project.path.split(['/', '\\']).any(|part| part == "worktrees")
        });
        if let Some(name) = main.and_then(|project| named(&project.path)) {
            return name;
        }
    }
    named(cwd).unwrap_or_else(|| folder.to_owned())
}

fn shares(rows: &mut Vec<Row>, session: &Session, summary: &Summary, by: By) {
    if total(&summary.tokens) == 0 {
        return;
    }
    let named = |list: &[Share], name: &dyn Fn(&str) -> (Mark, String)| {
        let mut parts: Vec<(Mark, String, u64)> = Vec::new();
        for share in list {
            let (mark, name) = name(&share.key);
            let used = total(&share.tokens);
            match parts.iter_mut().find(|(_, known, _)| *known == name) {
                Some(part) => part.2 += used,
                None => parts.push((mark, name, used)),
            }
        }
        parts.sort_by_key(|(_, _, used)| std::cmp::Reverse(*used));
        parts
    };
    let parts = match by {
        By::Model => named(&summary.models, &|model| {
            (Mark::Logo(maker(model)), model_name(model))
        }),
        By::Project => named(&summary.projects, &|cwd| {
            (Mark::Folder, project_of(session, cwd))
        }),
        By::Agent => named(&summary.agents, &|id| {
            (Mark::Logo(id.to_owned()), agent_name(session, id).to_owned())
        }),
    };
    rows.push(Row::Splits(by));
    rows.extend(part_lines(parts, total(&summary.tokens)).into_iter().map(Row::Part));
    rows.push(Row::End);
}

/// The largest shares by name, then the others as one.
fn part_lines(parts: Vec<(Mark, String, u64)>, all: u64) -> Vec<Part> {
    let largest = parts.first().map_or(1, |(_, _, used)| (*used).max(1));
    let listed = if parts.len() > LISTED + 1 {
        LISTED
    } else {
        parts.len()
    };
    let mut lines: Vec<(Mark, String, u64)> = parts[..listed].to_vec();
    let rest = &parts[listed..];
    if !rest.is_empty() {
        lines.push((
            Mark::Rest,
            trf!("其他 {} 项", "{} others", rest.len()),
            rest.iter().map(|(_, _, used)| used).sum(),
        ));
    }
    lines
        .into_iter()
        .enumerate()
        .map(|(index, (mark, name, used))| {
            let percent = used as f64 / all.max(1) as f64 * 100.0;
            Part {
                mark,
                name,
                value: compact(used),
                percent: if used > 0 && percent < 1.0 {
                    "<1%".to_owned()
                } else {
                    format!("{}%", percent.round())
                },
                share: (used as f64 / largest as f64).min(1.0),
                divider: index > 0,
            }
        })
        .collect()
}

fn calendar(rows: &mut Vec<Row>, year: &Year, focus: Option<usize>, now: i64, clock: Clock) {
    let first = usage::day_of(now, clock) - (year.days.len() as i64 - 1);
    let focus = focus.filter(|day| *day < year.days.len());
    rows.push(Row::Head {
        title: tr!("过去一年", "The last year").to_owned(),
        detail: match focus {
            Some(day) => format!(
                "{} · {}",
                day_name(first + day as i64),
                compact(year.days[day])
            ),
            None => trf!("共 {}", "{} in all", compact(year.total)),
        },
    });
    let mut months: Vec<(usize, String)> = Vec::new();
    for week in 0..year.days.len().div_ceil(7) {
        let (_, month, day) = usage::date(first + week as i64 * 7);
        // The week that holds the first of a month is named after it.
        let (_, end, _) = usage::date(first + week as i64 * 7 + 6);
        if (day == 1 || end != month)
            && months.last().is_none_or(|(before, _)| week - before > 2)
        {
            let month = if day == 1 { month } else { end };
            months.push((week, month_name(month).to_owned()));
        }
    }
    rows.push(Row::Days {
        days: Days {
            levels: year.levels.clone(),
            months,
        },
        focus,
    });
    let days = |count: usize| trf!("{count} 天", "{count} d");
    let fact = |label: &str, value: String| (label.to_owned(), value);
    rows.push(Row::Facts([
        fact(tr!("有用量", "Active"), days(year.active)),
        fact(tr!("当前连续", "Streak"), days(year.streak)),
        fact(tr!("最长连续", "Longest"), days(year.longest)),
        fact(
            tr!("最多的一天", "Busiest"),
            year.busiest.map_or_else(String::new, |(start, _)| {
                let (_, month, day) = usage::date((start + clock(start)).div_euclid(DAY));
                let month = month_name(month);
                trf!("{month}{day}日", "{month} {day}")
            }),
        ),
    ]));
    rows.push(Row::End);
}

#[cfg(test)]
#[path = "usage_tokens_tests.rs"]
mod tests;
