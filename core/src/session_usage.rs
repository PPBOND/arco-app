//! The session's questions about the tokens used on the computer. A child of `session`, like
//! `session_work.rs`; the answers land in [`Usage`](crate::usage::Usage).

use arco_proto::rpc::{UsageReading, UsageSummaryParams};

use super::*;
use crate::{
    usage::{Clock, Counts, Span, Usage},
    workbench::{WorkKind, WorkReply},
};

/// What a reply of this module answers.
#[derive(Debug, Clone)]
pub(super) struct UsagePending {
    generation: u64,
    span: Span,
    bounds: Vec<i64>,
}

impl Session {
    /// The usage page is open: asks what the agents used, by the phone's own calendar.
    pub fn show_usage(&mut self, clock: Clock) {
        self.usage.clock = Some(clock);
        self.usage.unsupported = false;
        self.ask_usage(&Span::ALL);
    }

    /// Asks again for what goes on changing, or for all of it while the computer still reads.
    pub fn poll_usage(&mut self) {
        if self.usage.unsupported {
            return;
        }
        // The day may have changed, and with it the first days of the others.
        let all = self.usage.reading.is_some() || self.usage.outdated(crate::now_ms());
        self.ask_usage(if all { &Span::ALL } else { &Span::LIVE });
    }

    /// After a reconnect: what the page shows may be behind.
    pub(super) fn retry_usage(&mut self) {
        // The answers on their way went with the old connection.
        self.usage.waiting = 0;
        self.usage.unsupported = false;
        if self.usage.clock.is_some() {
            self.ask_usage(&Span::ALL);
        }
    }

    fn ask_usage(&mut self, spans: &[Span]) {
        let Some(clock) = self.usage.clock else {
            return;
        };
        if self.usage.waiting > 0 || self.ready().is_err() {
            return;
        }
        self.usage.generation += 1;
        self.usage.waiting = spans.len();
        self.usage.said = None;
        let (generation, now) = (self.usage.generation, crate::now_ms());
        for &span in spans {
            let bounds = span.bounds(now, clock);
            let params = UsageSummaryParams {
                bounds: bounds.clone(),
                detail: Some(span.detail()),
            };
            self.request(
                "usage.summary",
                &params,
                ReplyKind::Work(WorkKind::Usage),
                Pending::Usage(UsagePending {
                    generation,
                    span,
                    bounds,
                }),
            );
        }
        self.touch();
    }

    pub(super) fn on_usage_reply(&mut self, pending: UsagePending, result: Result<Reply, Failure>) {
        let usage = &mut self.usage;
        if usage.generation != pending.generation || usage.waiting == 0 {
            return;
        }
        usage.waiting -= 1;
        let reply = match result {
            Ok(Reply::Work(reply)) => Ok(*reply),
            Ok(_) => Err(Failure::Malformed("usage".into())),
            Err(failure) => Err(failure),
        };
        match reply {
            Ok(WorkReply::Usage(summary)) => {
                usage.error = None;
                usage.agents = summary.agents;
                usage.said = further(usage.said, summary.reading);
                usage.counts[Usage::slot(pending.span)] = Some(Counts {
                    bounds: pending.bounds,
                    rows: summary.rows,
                });
            }
            Ok(_) => {}
            // An Arco without this method, not one without the answer.
            Err(failure) if failure.code() == Some(ErrorCode::NotFound) => {
                usage.unsupported = true;
                usage.error = None;
            }
            Err(failure) => usage.error = Some(failure.to_string()),
        }
        if usage.waiting == 0 {
            usage.reading = usage.said.take();
        }
    }
}

/// Of two answers to questions asked together, what the later one says about reading.
fn further(a: Option<UsageReading>, b: Option<UsageReading>) -> Option<UsageReading> {
    match (a, b) {
        (Some(a), Some(b)) => Some(if b.done >= a.done { b } else { a }),
        (a, b) => a.or(b),
    }
}

#[cfg(test)]
mod tests {
    use arco_proto::rpc::{UsageRow, UsageSummary, UsageTokens};

    use super::*;
    use crate::{session::tests::ready, usage::Period};

    fn utc(_: i64) -> i64 {
        0
    }

    fn asked(session: &mut Session) -> Vec<(u64, UsageSummaryParams)> {
        let requests = session.take_outbox();
        requests
            .into_iter()
            .filter(|request| request.method == "usage.summary")
            .map(|request| (request.id, serde_json::from_value(request.params).unwrap()))
            .collect()
    }

    fn reply(session: &mut Session, id: u64, result: Result<UsageSummary, Failure>) {
        session.on_net(NetEvent::Reply {
            id,
            result: result.map(|summary| Reply::Work(Box::new(WorkReply::Usage(summary)))),
        });
    }

    fn summary(period: usize, tokens: u64, reading: Option<(u32, u32)>) -> UsageSummary {
        UsageSummary {
            rows: vec![UsageRow {
                period: period as u32,
                agent_id: "codex".into(),
                model: None,
                cwd: None,
                tokens: UsageTokens {
                    input: tokens,
                    ..Default::default()
                },
            }],
            agents: vec!["codex".into()],
            reading: reading.map(|(done, total)| UsageReading { done, total }),
        }
    }

    #[test]
    fn the_page_asks_for_every_span_and_again_while_the_computer_reads() {
        let mut session = ready();
        session.poll_usage();
        assert!(asked(&mut session).is_empty());
        session.show_usage(utc);
        assert!(session.usage.loading());
        let first = asked(&mut session);
        assert_eq!(first.len(), 4);
        assert!(first.iter().all(|(_, params)| params.bounds.len() <= 401));
        // One round at a time.
        session.poll_usage();
        assert!(asked(&mut session).is_empty());
        for (index, (id, params)) in first.iter().enumerate() {
            let last = params.bounds.len() - 2;
            reply(&mut session, *id, Ok(summary(last, 7, Some((index as u32, 9)))));
        }
        assert_eq!(session.usage.today(), Some(7));
        let reading = session.usage.reading.unwrap();
        assert_eq!((reading.done, reading.total), (3, 9));

        session.poll_usage();
        let again = asked(&mut session);
        assert_eq!(again.len(), 4);
        for (id, params) in &again {
            reply(&mut session, *id, Ok(summary(params.bounds.len() - 2, 9, None)));
        }
        assert_eq!(session.usage.reading, None);
        let today = session.usage.summary(Period::Today, crate::now_ms());
        assert_eq!(today.unwrap().tokens.input, 9);
        // Then only what changes while the page is open.
        session.poll_usage();
        assert_eq!(asked(&mut session).len(), 2);
    }

    #[test]
    fn an_older_computer_says_it_cannot_count_and_is_not_asked_again() {
        let mut session = ready();
        session.show_usage(utc);
        for (id, _) in asked(&mut session) {
            let failure = Failure::Rpc {
                code: ErrorCode::NotFound,
                message: "Unknown RPC method: usage.summary".into(),
            };
            reply(&mut session, id, Err(failure));
        }
        assert!(session.usage.unsupported);
        assert!(!session.usage.loading());
        session.poll_usage();
        assert!(asked(&mut session).is_empty());
        // Opening the page again asks once more: the computer may have been updated.
        session.show_usage(utc);
        assert_eq!(asked(&mut session).len(), 4);
    }

    #[test]
    fn a_failed_round_keeps_what_was_there() {
        let mut session = ready();
        session.show_usage(utc);
        for (id, params) in asked(&mut session) {
            reply(&mut session, id, Ok(summary(params.bounds.len() - 2, 5, None)));
        }
        session.poll_usage();
        for (id, _) in asked(&mut session) {
            reply(&mut session, id, Err(Failure::Disconnected));
        }
        assert!(session.usage.error.is_some());
        assert_eq!(session.usage.today(), Some(5));
    }
}
