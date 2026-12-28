//! What the agents used on the computer, as the usage page shows it: the bars, the sum and the
//! shares of a period, and the last year by day. The computer counts between times that the phone
//! names, so days, months and changed clocks follow the phone's calendar.

use std::collections::HashMap;

use arco_proto::rpc::{UsageReading, UsageRow, UsageTokens};

pub const HOUR: i64 = 3_600_000;
pub const DAY: i64 = 24 * HOUR;
/// Weeks before the current one in the overview of the year.
const WEEKS: i64 = 52;
/// Twice the longest period that is shown by day, for the comparison with the time before.
const DAYS: i64 = 60;

/// How far the phone's clock is ahead of UTC at a time, both in milliseconds.
pub type Clock = fn(i64) -> i64;

/// The day of a time, counted from 1970-01-01 in the phone's calendar.
pub fn day_of(at: i64, clock: Clock) -> i64 {
    (at + clock(at)).div_euclid(DAY)
}

/// When a day starts. The clocks may change on it, so its own offset decides.
pub fn midnight(day: i64, clock: Clock) -> i64 {
    let near = day * DAY - clock(day * DAY);
    day * DAY - clock(near)
}

/// The year, month and day of a day counted from 1970-01-01.
pub fn date(day: i64) -> (i64, u32, u32) {
    let z = day + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (
        yoe + era * 400 + i64::from(month <= 2),
        month as u32,
        (doy - (153 * mp + 2) / 5 + 1) as u32,
    )
}

/// The first day of a month, which may lie outside 1 to 12.
fn first_of_month(year: i64, month: i64) -> i64 {
    let (year, month) = (
        year + (month - 1).div_euclid(12),
        (month - 1).rem_euclid(12) + 1,
    );
    let year = year - i64::from(month <= 2);
    let shifted = (month + 9) % 12;
    let yoe = year.rem_euclid(400);
    let doy = (153 * shifted + 2) / 5;
    year.div_euclid(400) * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

/// 0 for a Monday.
pub fn weekday(day: i64) -> i64 {
    (day + 3).rem_euclid(7)
}

/// One of the questions the page asks the computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Span {
    /// Yesterday and today by hour.
    Hours,
    /// The last sixty days.
    Days,
    /// The last twelve months.
    Months,
    /// The last 53 weeks by day, from a Monday, without models and projects.
    Year,
}

impl Span {
    pub const ALL: [Span; 4] = [Span::Hours, Span::Days, Span::Months, Span::Year];
    /// Those that change while the page is open.
    pub const LIVE: [Span; 2] = [Span::Hours, Span::Days];

    pub(crate) fn detail(self) -> bool {
        self != Span::Year
    }

    /// Where each of its parts starts, then where the last one ends.
    pub fn bounds(self, now: i64, clock: Clock) -> Vec<i64> {
        let today = day_of(now, clock);
        let days = |from: i64| {
            (from..=today + 1)
                .map(|day| midnight(day, clock))
                .collect::<Vec<_>>()
        };
        match self {
            Span::Hours => {
                let end = midnight(today + 1, clock);
                let start = midnight(today - 1, clock);
                let hours = (0..).map(|hour| start + hour * HOUR);
                let mut bounds: Vec<i64> = hours.take_while(|at| *at < end).collect();
                bounds.push(end);
                bounds
            }
            Span::Days => days(today - DAYS + 1),
            Span::Months => {
                let (year, month, _) = date(today);
                (-11..=1)
                    .map(|back| {
                        midnight(first_of_month(year, i64::from(month) + back), clock)
                    })
                    .collect()
            }
            Span::Year => days(today - weekday(today) - WEEKS * 7),
        }
    }
}

/// The computer's answer for a [`Span`].
#[derive(Debug, Clone)]
pub(crate) struct Counts {
    pub bounds: Vec<i64>,
    pub rows: Vec<UsageRow>,
}

/// What this phone knows about the use of tokens on the computer.
#[derive(Debug, Clone, Default)]
pub struct Usage {
    pub(crate) counts: [Option<Counts>; 4],
    /// The agents whose records the computer can count.
    pub agents: Vec<String>,
    /// The computer still reads records, so there may be more than is shown.
    pub reading: Option<UsageReading>,
    /// The computer's Arco does not count tokens.
    pub unsupported: bool,
    pub error: Option<String>,
    /// The page was opened, and its calendar.
    pub(crate) clock: Option<Clock>,
    pub(crate) generation: u64,
    /// Answers of this generation still on their way, and what they said about reading so far.
    pub(crate) waiting: usize,
    pub(crate) said: Option<UsageReading>,
}

/// What the page shows at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Period {
    #[default]
    Today,
    Week,
    Month,
    Year,
}

impl Period {
    pub const ALL: [Period; 4] = [Period::Today, Period::Week, Period::Month, Period::Year];
}

/// A part of the period: an hour, a day or a month.
#[derive(Debug, Clone, PartialEq)]
pub struct Bar {
    pub start: i64,
    pub end: i64,
    pub tokens: UsageTokens,
    /// What each of [`Summary::agents`] used.
    pub parts: Vec<u64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Share {
    pub key: String,
    pub tokens: UsageTokens,
}

/// A period, the largest shares first.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Summary {
    pub bars: Vec<Bar>,
    pub tokens: UsageTokens,
    pub agents: Vec<Share>,
    pub models: Vec<Share>,
    pub projects: Vec<Share>,
    /// Tokens in a day so far, for periods longer than one.
    pub daily: Option<u64>,
    /// The use against the time before, 0.12 for 12 % more. Today is compared with yesterday until
    /// the same time, and longer periods by day. `None` when there was none before.
    pub change: Option<f64>,
}

/// The last year by day.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Year {
    /// Tokens of each day from a Monday until today.
    pub days: Vec<u64>,
    /// How much a day has compared with the others: 0 for none, then 1 to 4.
    pub levels: Vec<u8>,
    /// Days with any use.
    pub active: usize,
    /// Days in a row until today, or until yesterday while today has none yet.
    pub streak: usize,
    pub longest: usize,
    /// The start of the day with the most tokens, and how many.
    pub busiest: Option<(i64, u64)>,
    pub total: u64,
}

/// Every token a model read or wrote. The input includes what came from the cache.
pub fn total(tokens: &UsageTokens) -> u64 {
    tokens.input + tokens.output
}

fn add(sum: &mut UsageTokens, more: &UsageTokens) {
    sum.turns += more.turns;
    sum.requests += more.requests;
    sum.input += more.input;
    sum.cached_input += more.cached_input;
    sum.output += more.output;
    sum.reasoning += more.reasoning;
}

fn shares<'a>(rows: impl Iterator<Item = (&'a str, &'a UsageTokens)>) -> Vec<Share> {
    let mut sums: HashMap<&str, UsageTokens> = HashMap::new();
    for (key, tokens) in rows {
        add(sums.entry(key).or_default(), tokens);
    }
    let mut shares: Vec<Share> = sums
        .into_iter()
        .filter(|(_, tokens)| total(tokens) > 0)
        .map(|(key, tokens)| Share {
            key: key.to_owned(),
            tokens,
        })
        .collect();
    shares.sort_by(|a, b| {
        total(&b.tokens)
            .cmp(&total(&a.tokens))
            .then_with(|| a.key.cmp(&b.key))
    });
    shares
}

/// How much of the time from `start` to `end` is over at `now`.
fn over(start: i64, end: i64, now: i64) -> f64 {
    ((now - start) as f64 / (end - start).max(1) as f64).clamp(0.0, 1.0)
}

impl Usage {
    pub(crate) fn slot(span: Span) -> usize {
        match span {
            Span::Hours => 0,
            Span::Days => 1,
            Span::Months => 2,
            Span::Year => 3,
        }
    }

    fn counts(&self, span: Span) -> Option<&Counts> {
        self.counts[Self::slot(span)].as_ref()
    }

    /// A day began since the computer was asked, or it never answered for one of the spans.
    pub(crate) fn outdated(&self, now: i64) -> bool {
        self.counts.iter().any(|counts| {
            let end = counts.as_ref().and_then(|counts| counts.bounds.last());
            end.is_none_or(|end| *end <= now)
        })
    }

    /// The page was opened.
    pub fn asked(&self) -> bool {
        self.clock.is_some()
    }

    /// The first answers are on their way.
    pub fn loading(&self) -> bool {
        self.waiting > 0 && self.counts.iter().all(Option::is_none)
    }

    /// Tokens used since midnight.
    pub fn today(&self) -> Option<u64> {
        let hours = self.counts(Span::Hours)?;
        let first = first_of_last_day(&hours.bounds, self.clock?);
        let rows = hours.rows.iter();
        Some(
            rows.filter(|row| row.period as usize >= first)
                .map(|row| total(&row.tokens))
                .sum(),
        )
    }

    /// The bars, sums and shares of a period, once the computer answered for it.
    pub fn summary(&self, period: Period, now: i64) -> Option<Summary> {
        let counts = self.counts(match period {
            Period::Today => Span::Hours,
            Period::Week | Period::Month => Span::Days,
            Period::Year => Span::Months,
        })?;
        let bounds = &counts.bounds;
        let parts = bounds.len().checked_sub(1)?;
        let from = match period {
            Period::Today => first_of_last_day(bounds, self.clock?),
            Period::Week => parts.checked_sub(7)?,
            Period::Month => parts.checked_sub(30)?,
            Period::Year => 0,
        };
        let rows = || {
            let rows = counts.rows.iter();
            rows.filter(|row| (from..parts).contains(&(row.period as usize)))
        };
        let agents = shares(rows().map(|row| (row.agent_id.as_str(), &row.tokens)));
        let mut bars: Vec<Bar> = (from..parts)
            .map(|part| Bar {
                start: bounds[part],
                end: bounds[part + 1],
                tokens: UsageTokens::default(),
                parts: vec![0; agents.len()],
            })
            .collect();
        let mut tokens = UsageTokens::default();
        for row in rows() {
            add(&mut tokens, &row.tokens);
            let bar = &mut bars[row.period as usize - from];
            add(&mut bar.tokens, &row.tokens);
            if let Some(agent) = agents.iter().position(|share| share.key == row.agent_id) {
                bar.parts[agent] += total(&row.tokens);
            }
        }
        let used = total(&tokens);
        // Whole days, and as much of today as is over.
        let last = over(bounds[parts - 1], bounds[parts], now).max(0.02);
        let (daily, before) = match period {
            Period::Today => (None, self.until_same_time_before(counts, from, now)),
            Period::Week | Period::Month => {
                let days = (parts - from) as f64 - 1.0 + last;
                let length = parts - from;
                let earlier = counts.rows.iter().filter(|row| {
                    let part = row.period as usize;
                    part < from && part + length >= from
                });
                let before: u64 = earlier.map(|row| total(&row.tokens)).sum();
                (
                    Some((used as f64 / days) as u64),
                    before as f64 / length as f64 * days,
                )
            }
            Period::Year => {
                let active = self.year().map_or(0, |year| year.active);
                (used.checked_div(active as u64), 0.0)
            }
        };
        Some(Summary {
            bars,
            tokens,
            models: shares(rows().filter_map(|row| Some((row.model.as_deref()?, &row.tokens)))),
            projects: shares(rows().filter_map(|row| Some((row.cwd.as_deref()?, &row.tokens)))),
            agents,
            daily,
            change: (before >= 1.0).then(|| used as f64 / before - 1.0),
        })
    }

    /// What yesterday had used when it was as late as now, with a share of the hour under way.
    fn until_same_time_before(&self, counts: &Counts, today: usize, now: i64) -> f64 {
        let then = counts.bounds[0] + (now - counts.bounds[today]);
        let hours = counts.rows.iter().filter(|row| (row.period as usize) < today);
        hours
            .map(|row| {
                let part = row.period as usize;
                let share = over(counts.bounds[part], counts.bounds[part + 1], then);
                total(&row.tokens) as f64 * share
            })
            .sum()
    }

    /// The last year by day, once the computer answered for it.
    pub fn year(&self) -> Option<Year> {
        let counts = self.counts(Span::Year)?;
        let mut days = vec![0; counts.bounds.len().checked_sub(1)?];
        for row in &counts.rows {
            if let Some(day) = days.get_mut(row.period as usize) {
                *day += total(&row.tokens);
            }
        }
        let mut used: Vec<u64> = days.iter().copied().filter(|day| *day > 0).collect();
        used.sort_unstable();
        // A quarter of the active days for each level, whatever the amounts.
        let levels = days.iter().map(|day| {
            let below = used.partition_point(|other| other < day);
            if *day == 0 {
                0
            } else {
                1 + (below * 4 / used.len().max(1)) as u8
            }
        });
        let levels = levels.collect();
        let (mut longest, mut run) = (0, 0);
        for day in &days {
            run = if *day > 0 { run + 1 } else { 0 };
            longest = longest.max(run);
        }
        let ended = days.last() == Some(&0);
        let until = &days[..days.len() - usize::from(ended)];
        Some(Year {
            streak: until.iter().rev().take_while(|day| **day > 0).count(),
            longest,
            active: used.len(),
            busiest: days
                .iter()
                .enumerate()
                .max_by_key(|(_, day)| **day)
                .filter(|(_, day)| **day > 0)
                .map(|(index, day)| (counts.bounds[index], *day)),
            total: days.iter().sum(),
            levels,
            days,
        })
    }
}

/// Which part of yesterday's and today's hours is the first of today.
fn first_of_last_day(bounds: &[i64], clock: Clock) -> usize {
    let Some(end) = bounds.last() else {
        return 0;
    };
    let start = midnight(day_of(end - 1, clock), clock);
    bounds.partition_point(|bound| *bound < start)
}

#[cfg(test)]
#[path = "usage_tests.rs"]
mod tests;
