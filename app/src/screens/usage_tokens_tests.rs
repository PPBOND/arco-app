use arco_mobile_core::{
    net::NetEvent,
    proto::rpc::{AppInfo, UsageReading, UsageRow, UsageSummary},
    rpc::Reply,
    usage::HOUR,
    workbench::WorkReply,
};

use super::*;

fn utc(_: i64) -> i64 {
    0
}

/// A session whose usage page is open, answered with `rows` for every span. `rows` gets the number
/// of periods and how many of a day's hours are over.
fn counted(rows: impl Fn(usize) -> Vec<UsageRow>) -> Session {
    let mut session = Session::new("device");
    let info: AppInfo = serde_json::from_value(serde_json::json!({
        "version": "1.1.14", "protocolVersion": 1, "platform": "windows", "hostname": "desk",
        "homeDir": "C:/Users/me", "dataDir": "C:/Users/me/.arco", "remoteClient": true
    }))
    .unwrap();
    session.on_net(NetEvent::Ready {
        info,
        device_id: None,
    });
    session.take_outbox();
    session.show_usage(utc);
    for request in session.take_outbox() {
        let periods = request.params["bounds"].as_array().unwrap().len() - 1;
        let summary = UsageSummary {
            rows: rows(periods),
            agents: vec!["codex".into(), "pi".into()],
            reading: None,
        };
        session.on_net(NetEvent::Reply {
            id: request.id,
            result: Ok(Reply::Work(Box::new(WorkReply::Usage(summary)))),
        });
    }
    session
}

fn row(period: usize, agent: &str, model: &str, cwd: &str, input: u64) -> UsageRow {
    UsageRow {
        period: period as u32,
        agent_id: agent.into(),
        model: Some(model.into()),
        cwd: Some(cwd.into()),
        tokens: UsageTokens {
            turns: 2,
            requests: 30,
            input,
            cached_input: input / 10 * 9,
            output: 1000,
            reasoning: 400,
        },
    }
}

fn shown(session: &Session, view: View) -> Vec<Row> {
    let mut rows = Vec::new();
    let now = arco_mobile_core::now_ms();
    token_rows(&mut rows, session, view, now, utc);
    rows
}

fn figure(rows: &[Row]) -> (&str, &str, &str) {
    rows.iter()
        .find_map(|row| match row {
            Row::Figure {
                caption,
                value,
                note,
            } => Some((caption.as_str(), value.as_str(), note.as_str())),
            _ => None,
        })
        .expect("a figure")
}

fn parts(rows: &[Row]) -> Vec<(&str, &str)> {
    rows.iter()
        .filter_map(|row| match row {
            Row::Part(part) => Some((part.name.as_str(), part.percent.as_str())),
            _ => None,
        })
        .collect()
}

#[test]
fn a_period_shows_its_sum_its_bars_and_its_shares() {
    let session = counted(|periods| {
        vec![
            row(periods - 1, "codex", "gpt-6.3-astra", "C:/work/arco", 6_000_000),
            row(periods - 1, "pi", "claude/claude-opus-5-6", "C:/work/arco", 3_000_000),
            row(periods - 3, "codex", "gpt-6.2-sol", "C:/work/kvstore", 1_000_000),
        ]
    });
    let view = View {
        period: Period::Week,
        ..Default::default()
    };
    let rows = shown(&session, view);
    let (caption, value, note) = figure(&rows);
    assert_eq!((caption, value), ("最近 7 天", "10.0M"));
    assert!(note.starts_with("日均 "), "{note}");
    assert_eq!(
        parts(&rows),
        [("GPT-6.3 Astra", "60%"), ("Opus 5.6", "30%"), ("GPT-6.2 Sol", "10%")]
    );
    let Some(Row::Chart { bars, .. }) = rows.iter().find(|row| matches!(row, Row::Chart { .. }))
    else {
        panic!("no chart");
    };
    assert_eq!((bars.parts.len(), bars.top, bars.ahead), (7, 10_000_000, 7));
    assert_eq!(bars.parts[6], [6_001_000, 3_001_000]);
    assert_eq!(bars.times.last().unwrap(), &(6, "今天".to_owned()));
    assert_eq!(bars.lines[1].1, "5M");

    // A bar the user points at has the numbers instead of the whole.
    let rows = shown(&session, View { bar: Some(4), ..view });
    let (caption, value, note) = figure(&rows);
    assert!(caption.contains("日 周"), "{caption}");
    assert_eq!((value, note), ("1.00M", ""));
    let projects = shown(&session, View { by: By::Project, ..view });
    assert_eq!(parts(&projects), [("arco", "90%"), ("kvstore", "10%")]);
}

#[test]
fn hours_months_and_the_year_have_their_own_words() {
    let session = counted(|periods| vec![row(periods - 1, "codex", "m", "/a", 500_000)]);
    let view = |period, bar| View {
        period,
        bar,
        ..Default::default()
    };
    let rows = shown(&session, view(Period::Today, Some(23)));
    assert_eq!(figure(&rows).0, "23:00–24:00");
    let rows = shown(&session, view(Period::Today, Some(9)));
    assert_eq!(figure(&rows).0, "9:00–10:00".replacen('9', "09", 1));
    let rows = shown(&session, view(Period::Year, Some(11)));
    assert!(figure(&rows).0.contains('年'));
    let rows = shown(&session, view(Period::Year, None));
    assert_eq!(figure(&rows).2, "有用量的日子平均 501.0k");
    let Some(Row::Facts(facts)) = rows.iter().find(|row| matches!(row, Row::Facts(_))) else {
        panic!("no facts");
    };
    assert_eq!((facts[0].1.as_str(), facts[1].1.as_str()), ("1 天", "1 天"));
    assert!(rows.iter().any(|row| matches!(row, Row::Days { days, .. } if days.months.len() > 10)));
}

#[test]
fn what_cannot_be_shown_says_why() {
    // A page that was never opened has nothing to say.
    let session = Session::new("device");
    assert!(shown(&session, View::default()).is_empty());
    let mut session = counted(|_| Vec::new());
    let rows = shown(&session, View::default());
    assert_eq!(figure(&rows).1, "0");
    assert!(!rows.iter().any(|row| matches!(row, Row::Splits(_) | Row::Days { .. })));
    session.usage.reading = Some(UsageReading {
        done: 40,
        total: 160,
    });
    let rows = shown(&session, View::default());
    assert!(rows.iter().any(|row| matches!(row,
        Row::Reading { text, share } if text.contains("40/160") && *share == 0.25)));
    session.usage.unsupported = true;
    assert_eq!(shown(&session, View::default()).last(), Some(&Row::Missing));
}

#[test]
fn a_change_reads_like_a_sentence() {
    let compare = |change, daily, period| {
        comparison(
            &Summary {
                change,
                daily,
                ..Default::default()
            },
            period,
        )
    };
    assert_eq!(compare(Some(0.124), None, Period::Today), "比昨天此时多 12%");
    assert_eq!(compare(Some(-0.4), None, Period::Today), "比昨天此时少 40%");
    assert_eq!(compare(Some(0.004), None, Period::Today), "和昨天此时差不多");
    assert_eq!(compare(Some(2.34), None, Period::Today), "是昨天此时的 3.3 倍");
    assert_eq!(compare(None, None, Period::Today), "");
    assert_eq!(
        compare(Some(0.5), Some(12_000_000), Period::Month),
        "日均 12.0M，比前 30 天多 50%"
    );
}

#[test]
fn models_read_like_their_makers_write_them() {
    for (model, name, logo) in [
        ("claude/claude-opus-5-6", "Opus 5.6", "claude"),
        ("claude-sonnet-4-5-20250929", "Sonnet 4.5", "claude"),
        ("claude-opus-5-5[1m]", "Opus 5.5", "claude"),
        ("gpt-6.3-astra", "GPT-6.3 Astra", "codex"),
        ("gpt-5.6", "GPT-5.6", "codex"),
        ("gemini-3-pro", "gemini-3-pro", "gemini"),
        ("glm-5.2", "glm-5.2", "glm-5.2"),
    ] {
        assert_eq!(model_name(model), name);
        assert_eq!(maker(model), logo);
    }
}

#[test]
fn small_shares_end_up_in_one_line() {
    let part = |index: u64| (Mark::Folder, format!("p{index}"), 1000 - index * 100);
    let all = |count: u64| part_lines((0..count).map(part).collect(), 10_000);
    // One more than fits is still listed by name.
    assert_eq!(all(7).len(), 7);
    assert_eq!(all(7)[6].mark, Mark::Folder);
    let lines = all(9);
    assert_eq!(lines.len(), 7);
    assert_eq!((lines[6].name.as_str(), &lines[6].mark), ("其他 3 项", &Mark::Rest));
    assert_eq!(lines[6].value, "900");
    let tiny = part_lines(vec![(Mark::Folder, "a".into(), 3)], 1000);
    assert_eq!(tiny[0].percent, "<1%");
}

#[test]
fn an_empty_chart_has_marks_but_no_scale() {
    let now = 20_000 * DAY + 12 * HOUR + 1;
    let bar = |hour: i64| Bar {
        start: 20_000 * DAY + hour * HOUR,
        end: 20_000 * DAY + (hour + 1) * HOUR,
        tokens: UsageTokens::default(),
        parts: Vec::new(),
    };
    let summary = Summary {
        bars: (0..24).map(bar).collect(),
        ..Default::default()
    };
    let bars = bars(&summary, Period::Today, now, utc);
    assert_eq!((bars.ahead, bars.lines.len()), (13, 1));
    let times: Vec<_> = bars.times.iter().map(|(hour, text)| (*hour, text.as_str())).collect();
    assert_eq!(times, [(0, "0:00"), (6, "6:00"), (12, "12:00"), (18, "18:00")]);
}
