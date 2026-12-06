//! MC-183: what a bot's runs came to over the last 7 and 30 days, read from the run history (`history.json`, whose records carry
//! the cost the usage ledger gave each run): how many runs, how many ended well, how many fires cost nothing because a precheck
//! (or `NO_REPLY`) found nothing to do, how often the person stepped in, and what a run cost on average.
//!
//! The person stepping in is a run they stopped or ran again (`retry_of`): those are what the history knows.

use chrono::{DateTime, Duration, Utc};
use serde::Serialize;

use super::records::{RecordState, RunRecord};

/// One window's figures.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Metrics {
    pub days: u32,
    /// Runs that started (done, failed, stopped, still going).
    pub runs: u32,
    pub done: u32,
    pub failed: u32,
    /// Done of the runs that ended well or badly, in percent; None when none ended yet.
    pub success_percent: Option<u32>,
    /// Fires that cost nothing: a quiet skip, as often as it came.
    pub quiet: u32,
    /// Runs the person stopped or ran again.
    pub interventions: u32,
    /// The mean cost of a run that has one, in dollars.
    pub average_cost: Option<f64>,
    pub spent: f64,
}

/// The figures of `records` (one bot's) fired in the last `days` days up to `now`.
pub fn compute<'a>(records: impl IntoIterator<Item = &'a RunRecord>, now: DateTime<Utc>, days: u32) -> Metrics {
    let since = now - Duration::days(i64::from(days));
    let mut m = Metrics { days, ..Metrics::default() };
    let (mut costed, mut cost) = (0u32, 0.0f64);
    for record in records {
        let Some(at) = DateTime::parse_from_rfc3339(&record.fired_at).ok().map(|t| t.with_timezone(&Utc)) else { continue };
        if at < since || at > now + Duration::minutes(5) {
            continue;
        }
        // Only a precheck's "nothing to do" is a quiet pass (`skip_quietly` counts it in `times`); 모두 멈춤, a missed catch-up, a
        // budget or a sleeping bot are skips that did not happen for another reason.
        if record.state == RecordState::Skipped {
            if record.error.is_none() {
                m.quiet = m.quiet.saturating_add(record.times);
            }
            continue;
        }
        m.runs += 1;
        match record.state {
            RecordState::Done => m.done += 1,
            RecordState::Failed => m.failed += 1,
            RecordState::Stopped => m.interventions += 1,
            _ => {}
        }
        if record.retry_of.is_some() {
            m.interventions += 1;
        }
        if let Some(c) = record.cost_usd.filter(|c| c.is_finite() && *c >= 0.0) {
            costed += 1;
            cost += c;
        }
    }
    let ended = m.done + m.failed;
    m.success_percent = (ended > 0).then(|| (f64::from(m.done) * 100.0 / f64::from(ended)).round() as u32);
    m.spent = cost;
    m.average_cost = (costed > 0).then(|| cost / f64::from(costed));
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::automation::records::tests::record;

    fn at(mut r: RunRecord, days_ago: i64, now: DateTime<Utc>) -> RunRecord {
        r.fired_at = (now - Duration::days(days_ago)).to_rfc3339();
        r
    }

    #[test]
    fn a_window_counts_runs_quiet_passes_interventions_and_cost() {
        let now = Utc::now();
        let mut done = at(record("a", RecordState::Done), 1, now);
        done.cost_usd = Some(0.30);
        let mut done2 = at(record("b", RecordState::Done), 3, now);
        done2.cost_usd = Some(0.10);
        let failed = at(record("c", RecordState::Failed), 2, now);
        let mut retry = at(record("d", RecordState::Done), 2, now);
        retry.retry_of = Some("c".into());
        let stopped = at(record("e", RecordState::Stopped), 4, now);
        let mut quiet = at(record("f", RecordState::Skipped), 1, now);
        quiet.times = 40;
        let mut over = at(record("g", RecordState::Skipped), 1, now);
        over.error = Some("budget".into());
        let old = at(record("h", RecordState::Done), 20, now);
        // 모두 멈춤 and a missed catch-up are skips with no error and no `times`: not quiet passes.
        let paused = at(record("i", RecordState::Skipped), 1, now);
        let all = [done, done2, failed, retry, stopped, quiet, over, old, paused];
        let week = compute(&all, now, 7);
        assert_eq!((week.runs, week.done, week.failed, week.quiet, week.interventions), (5, 3, 1, 40, 2));
        assert_eq!(week.success_percent, Some(75));
        assert_eq!(week.spent, 0.40);
        assert!((week.average_cost.unwrap() - 0.20).abs() < 1e-9);
        let month = compute(&all, now, 30);
        assert_eq!((month.runs, month.done), (6, 4));
        assert_eq!(compute(&[], now, 7), Metrics { days: 7, ..Metrics::default() });
    }
}
