use super::*;

/// 2026-12-23 12:30 UTC, a Wednesday.
const NOW: i64 = 1_798_029_000_000;

fn utc(_: i64) -> i64 {
    0
}

fn shanghai(_: i64) -> i64 {
    8 * HOUR
}

/// Berlin: two hours ahead of UTC from the last Sunday of March to that of October, else one.
fn berlin(at: i64) -> i64 {
    // 2026-03-29 and 2026-10-25, 01:00 UTC.
    let summer = 1_774_746_000_000..1_792_890_000_000;
    if summer.contains(&at) { 2 * HOUR } else { HOUR }
}

fn row(period: usize, agent: &str, model: &str, cwd: &str, tokens: u64) -> UsageRow {
    UsageRow {
        period: period as u32,
        agent_id: agent.into(),
        model: Some(model.into()),
        cwd: Some(cwd.into()),
        tokens: UsageTokens {
            turns: 1,
            requests: 2,
            input: tokens - 1,
            cached_input: tokens / 2,
            output: 1,
            reasoning: 0,
        },
    }
}

fn usage(clock: Clock) -> Usage {
    Usage {
        clock: Some(clock),
        ..Default::default()
    }
}

fn answer(usage: &mut Usage, span: Span, rows: Vec<UsageRow>) {
    let bounds = span.bounds(NOW, usage.clock.unwrap());
    usage.counts[Usage::slot(span)] = Some(Counts { bounds, rows });
}

#[test]
fn dates_and_weekdays_match_the_calendar() {
    let day = |at: i64| at.div_euclid(DAY);
    assert_eq!(date(0), (1970, 1, 1));
    assert_eq!(date(day(NOW)), (2026, 12, 23));
    assert_eq!(weekday(day(NOW)), 2);
    for day in [-800_000, -1, 0, 59, 60, 11_016, 11_017, 20_000, 60_000] {
        let (year, month, of_month) = date(day);
        let first = first_of_month(year, i64::from(month));
        assert_eq!(first + i64::from(of_month) - 1, day);
    }
    // Months outside a year belong to the next or the last one.
    assert_eq!(date(first_of_month(2026, 13)), (2027, 1, 1));
    assert_eq!(date(first_of_month(2026, 0)), (2025, 12, 1));
    assert_eq!(date(first_of_month(2026, -10)), (2025, 2, 1));
}

#[test]
fn spans_start_at_the_phones_midnight() {
    let hours = Span::Hours.bounds(NOW, shanghai);
    assert_eq!(hours.len(), 49);
    // 2026-12-22 00:00 in Shanghai is 16:00 UTC on the day before.
    assert_eq!(hours[0], 1_797_868_800_000);
    assert_eq!(hours[24] - hours[0], DAY);
    assert_eq!(Span::Days.bounds(NOW, shanghai).len(), 61);
    let months = Span::Months.bounds(NOW, utc);
    assert_eq!(months.len(), 13);
    assert_eq!(date(day_of(months[0], utc)), (2026, 1, 1));
    assert_eq!(date(day_of(months[12], utc)), (2027, 1, 1));
    let year = Span::Year.bounds(NOW, utc);
    assert_eq!(weekday(day_of(year[0], utc)), 0);
    // 52 weeks, this week until today, and the end of today.
    assert_eq!(year.len(), 52 * 7 + 3 + 1);
    assert!(year.len() <= 401);
}

#[test]
fn a_day_is_an_hour_longer_when_the_clocks_go_back() {
    // 2026-10-26 12:00 UTC, the day after summer time ended.
    let now = 1_793_016_000_000;
    let hours = Span::Hours.bounds(now, berlin);
    assert_eq!(hours.len(), 50);
    assert_eq!(first_of_last_day(&hours, berlin), 25);
    let days = Span::Days.bounds(now, berlin);
    let lengths: Vec<i64> = days.windows(2).map(|day| (day[1] - day[0]) / HOUR).collect();
    assert_eq!(lengths[58], 25);
    assert_eq!(lengths.iter().filter(|hours| **hours != 24).count(), 1);
}

#[test]
fn today_has_its_hours_and_is_compared_with_yesterday_until_now() {
    let mut usage = usage(utc);
    assert_eq!(usage.summary(Period::Today, NOW), None);
    answer(
        &mut usage,
        Span::Hours,
        vec![
            row(3, "codex", "gpt", "/a", 1000),
            // 12:00 to 13:00 yesterday, of which half was over at this time.
            row(12, "codex", "gpt", "/a", 1000),
            row(20, "codex", "gpt", "/a", 9000),
            row(24 + 9, "codex", "gpt", "/a", 1200),
            row(24 + 9, "pi", "opus", "/b", 500),
            row(24 + 12, "pi", "opus", "/a", 1600),
        ],
    );
    let today = usage.summary(Period::Today, NOW).unwrap();
    assert_eq!(usage.today(), Some(3300));
    assert_eq!(total(&today.tokens), 3300);
    assert_eq!((today.tokens.turns, today.tokens.requests), (3, 6));
    assert_eq!(today.bars.len(), 24);
    let keys: Vec<_> = today.agents.iter().map(|share| share.key.as_str()).collect();
    assert_eq!(keys, ["pi", "codex"]);
    // The bar's parts follow the order of the agents.
    assert_eq!(today.bars[9].parts, [500, 1200]);
    assert_eq!(today.bars[12].parts, [1600, 0]);
    assert_eq!(total(&today.projects[0].tokens), 2800);
    assert_eq!(today.projects[0].key, "/a");
    assert_eq!(today.daily, None);
    assert!((today.change.unwrap() - (3300.0 / 1500.0 - 1.0)).abs() < 1e-9);
}

#[test]
fn a_week_is_compared_by_day_with_the_week_before() {
    let mut usage = usage(utc);
    let mut rows: Vec<_> = (46..53).map(|day| row(day, "codex", "a", "/a", 1000)).collect();
    rows.extend((53..59).map(|day| row(day, "codex", "b", "/a", 2000)));
    // Today is a little over half done.
    rows.push(row(59, "codex", "b", "/a", 1000));
    answer(&mut usage, Span::Days, rows);
    let week = usage.summary(Period::Week, NOW).unwrap();
    assert_eq!(week.bars.len(), 7);
    assert_eq!(total(&week.tokens), 13_000);
    assert_eq!(week.models.len(), 1);
    let days = 6.0 + 12.5 / 24.0;
    assert_eq!(week.daily, Some((13_000.0 / days) as u64));
    let change = week.change.unwrap();
    assert!((change - (13_000.0 / days / 1000.0 - 1.0)).abs() < 1e-9);

    let month = usage.summary(Period::Month, NOW).unwrap();
    assert_eq!((month.bars.len(), total(&month.tokens)), (30, 20_000));
    assert_eq!(month.models.len(), 2);
    // Nothing was used in the thirty days before.
    assert_eq!(month.change, None);
}

#[test]
fn a_year_counts_its_days_streaks_and_levels() {
    let mut usage = usage(utc);
    let last = 52 * 7 + 2;
    let day = |back: usize, tokens: u64| UsageRow {
        model: None,
        cwd: None,
        ..row(last - back, "codex", "", "", tokens)
    };
    answer(
        &mut usage,
        Span::Year,
        vec![
            day(300, 5),
            day(299, 5),
            day(298, 5),
            day(297, 800),
            // Today has none yet.
            day(2, 40),
            day(1, 30),
        ],
    );
    let year = usage.year().unwrap();
    assert_eq!(year.days.len(), last + 1);
    assert_eq!((year.active, year.streak, year.longest), (6, 2, 4));
    assert_eq!(year.total, 885);
    let bounds = Span::Year.bounds(NOW, utc);
    assert_eq!(year.busiest, Some((bounds[last - 297], 800)));
    assert_eq!(year.levels[last], 0);
    assert_eq!(year.levels[last - 300], 1);
    assert_eq!(year.levels[last - 1], 3);
    assert_eq!(year.levels[last - 297], 4);

    answer(&mut usage, Span::Year, vec![day(0, 9), day(1, 9), day(3, 9)]);
    let year = usage.year().unwrap();
    assert_eq!((year.streak, year.longest), (2, 2));
    answer(&mut usage, Span::Year, Vec::new());
    let year = usage.year().unwrap();
    assert_eq!((year.active, year.streak, year.busiest), (0, 0, None));
}
