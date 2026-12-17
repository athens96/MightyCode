//! What a fire does to the run history (MC-32), with the clock given and no I/O: a fire's record (running, or skipped over the
//! budget), its pane, a card waiting, the run's end with its cost and result link, and which job a retry fires again. The app's
//! fires (src-tauri `automation::fire`) and the end-to-end check drive the same steps.

use std::collections::HashSet;

use chrono::{DateTime, Utc};

use super::records::{History, RecordState, RunRecord, find_result_url};

/// The job a record belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobRef {
    pub key: String,
    pub workspace: String,
    pub workspace_name: String,
    pub name: String,
    /// `app` or `yaml`.
    pub origin: String,
    /// `schedule`, `github`, `linear`, `webhook` or `standing`.
    pub kind: String,
}

fn text(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

/// What starts a fire.
#[derive(Debug, Clone, Default)]
pub struct Begin {
    pub reason: String,
    pub scheduled_for: Option<DateTime<Utc>>,
    /// Why it does not run (over the daily budget), if it does not.
    pub over_budget: Option<String>,
    pub retry_of: Option<String>,
    pub event_url: Option<String>,
}

/// A fire's record, added to `history`: running, or skipped with the budget's words.
pub fn begin(history: &mut History, job: &JobRef, start: Begin, id: String, now: DateTime<Utc>) -> RunRecord {
    let skipped = start.over_budget.is_some();
    let record = RunRecord {
        id,
        workspace: job.workspace.clone(),
        workspace_name: job.workspace_name.clone(),
        name: job.name.clone(),
        origin: job.origin.clone(),
        kind: job.kind.clone(),
        reason: start.reason,
        fired_at: text(now),
        scheduled_for: start.scheduled_for.map(text),
        pane: None,
        state: if skipped { RecordState::Skipped } else { RecordState::Running },
        cost_usd: None,
        url: None,
        error: start.over_budget,
        finished_at: skipped.then(|| text(now)),
        retry_of: start.retry_of,
        event_url: start.event_url,
        steps: vec![],
        times: 0,
        snapshot: None,
    };
    history.push(record.clone());
    record
}

/// A fire that is not run (missed while the app was closed with `catchUp: skip`).
pub fn skip(
    history: &mut History,
    job: &JobRef,
    reason: String,
    scheduled_for: Option<DateTime<Utc>>,
    id: String,
    now: DateTime<Utc>,
) -> RunRecord {
    let mut record = begin(history, job, Begin { reason, scheduled_for, ..Begin::default() }, id, now);
    record.state = RecordState::Skipped;
    record.finished_at = Some(text(now));
    if let Some(saved) = history.get_mut(&record.id) {
        *saved = record.clone();
    }
    record
}

/// MC-144: [`skip`], for one that comes often (a precheck that found nothing to do): when the job's newest record is a same-day skip for the
/// same reason, that one says this time instead and becomes the newest, so a job that skips every few minutes keeps one record and
/// the runs stay in the capped history.
pub fn skip_quietly(
    history: &mut History,
    job: &JobRef,
    reason: String,
    scheduled_for: Option<DateTime<Utc>>,
    id: String,
    now: DateTime<Utc>,
) -> RunRecord {
    let same = |r: &RunRecord| r.workspace == job.workspace && r.origin == job.origin && r.name == job.name && r.kind == job.kind;
    let newest = history.records.iter().rposition(same);
    let alike = newest.filter(|at| {
        let record = &history.records[*at];
        // One record per day at most: the 7- and 30-day metrics count a record's `times` by its last fire, so a record that
        // gathered weeks of quiet passes would count them all in this week.
        let same_day =
            DateTime::parse_from_rfc3339(&record.fired_at).is_ok_and(|at| at.with_timezone(&Utc).date_naive() == now.date_naive());
        record.state == RecordState::Skipped && record.reason == reason && record.error.is_none() && same_day
    });
    let Some(at) = alike else {
        // A first quiet skip counts itself (`times: 1`): the metrics tell it from 모두 멈춤 and a missed catch-up, which are skips too.
        let mut record = skip(history, job, reason, scheduled_for, id, now);
        record.times = 1;
        if let Some(saved) = history.get_mut(&record.id) {
            saved.times = 1;
        }
        return record;
    };
    let mut record = history.records.remove(at);
    record.times = record.times.max(1).saturating_add(1);
    record.fired_at = text(now);
    record.finished_at = Some(text(now));
    record.scheduled_for = scheduled_for.map(text);
    history.push(record.clone());
    record
}

/// MC-144: the record `id` that never started, stopped; None when it is settled already.
pub fn stop(history: &mut History, id: &str, now: DateTime<Utc>) -> Option<RunRecord> {
    let record = history.get_mut(id).filter(|r| !r.state.finished())?;
    record.state = RecordState::Stopped;
    record.finished_at = Some(text(now));
    Some(record.clone())
}

/// The pane a fire runs in.
pub fn attach(history: &mut History, id: &str, pane: &str) {
    if let Some(record) = history.get_mut(id) {
        record.pane = Some(pane.to_string());
    }
}

/// MC-187: what each step of the record `id`'s recipe came to.
pub fn set_steps(history: &mut History, id: &str, steps: Vec<super::steps::StepRun>) {
    if let Some(record) = history.get_mut(id) {
        record.steps = steps;
    }
}

/// A fire that could not start (no pane, the send refused).
/// MC-442: the record `id` whose request its window refused (or never took): it did not start there, so it keeps no window and reads
/// as a run that could not start, never as one that failed while it ran.
pub fn not_started(history: &mut History, id: &str, error: &str, now: DateTime<Utc>) -> Option<RunRecord> {
    if let Some(record) = history.get_mut(id) {
        record.pane = None;
    }
    fail(history, id, error, now)
}

pub fn fail(history: &mut History, id: &str, error: &str, now: DateTime<Utc>) -> Option<RunRecord> {
    let record = history.get_mut(id)?;
    record.state = RecordState::Failed;
    record.error = Some(error.chars().take(500).collect());
    record.finished_at = Some(text(now));
    Some(record.clone())
}

/// The record running in `pane` waits for the person (an approval or a question).
pub fn blocked(history: &mut History, pane: &str) -> Option<RunRecord> {
    let record = history.open_for_pane(pane)?;
    record.state = RecordState::Blocked;
    Some(record.clone())
}

/// MC-154: the record whose run goes on in `pane`: the oldest unsettled one of this app's that is not `waiting` (queued and not started,
/// or ended and not settled yet), else the newest of those an earlier app `left` (a run the daemon kept; the older ones are stale).
pub fn active<'a>(records: &'a [RunRecord], pane: &str, waiting: &HashSet<String>, left: &HashSet<String>) -> Option<&'a RunRecord> {
    let mut open = records.iter().filter(|r| !r.state.finished() && r.pane.as_deref() == Some(pane) && !waiting.contains(&r.id));
    open.clone().find(|r| !left.contains(&r.id)).or_else(|| open.next_back())
}

/// The exact record `id` waits for the person (an approval or a question).
pub fn blocked_record(history: &mut History, id: &str) -> Option<RunRecord> {
    let record = history.get_mut(id).filter(|r| !r.state.finished())?;
    record.state = RecordState::Blocked;
    Some(record.clone())
}

/// The record's card was answered: it runs again.
pub fn resumed(history: &mut History, pane: &str) -> Option<RunRecord> {
    let record = history.open_for_pane(pane)?;
    record.state = RecordState::Running;
    Some(record.clone())
}

/// The exact record `id`'s card was answered: it runs again.
pub fn resumed_record(history: &mut History, id: &str) -> Option<RunRecord> {
    let record = history.get_mut(id).filter(|r| !r.state.finished())?;
    record.state = RecordState::Running;
    Some(record.clone())
}

/// The run in `pane` ended (`completed`, `stopped`, `error`) with what it cost; `words` are the pane's last words, read for a pull
/// request link.
pub fn finish(history: &mut History, pane: &str, status: &str, cost: Option<f64>, words: &str, now: DateTime<Utc>) -> Option<RunRecord> {
    let record = history.open_for_pane(pane)?;
    record.add_cost(cost);
    record.state = RecordState::of_run_status(status);
    record.finished_at = Some(text(now));
    if let Some(url) = find_result_url(words) {
        record.url = Some(url);
    }
    Some(record.clone())
}

/// The exact record `id` ended (`completed`, `stopped`, `error`) with what it cost; `words` are the pane's last words, read for a pull
/// request link.
pub fn finish_record(
    history: &mut History,
    id: &str,
    status: &str,
    cost: Option<f64>,
    words: &str,
    now: DateTime<Utc>,
) -> Option<RunRecord> {
    let record = history.get_mut(id).filter(|r| !r.state.finished())?;
    record.add_cost(cost);
    record.state = RecordState::of_run_status(status);
    record.finished_at = Some(text(now));
    if let Some(url) = find_result_url(words) {
        record.url = Some(url);
    }
    Some(record.clone())
}

/// Why a record cannot be fired again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RetryError {
    /// No such record.
    NoRecord,
    /// Its schedule or trigger is gone, off or not approved.
    NoJob,
}

/// The job a retry of `id` fires, among the jobs that can run now, and the record it repeats.
pub fn retry_target<'a>(history: &History, id: &str, runnable: &'a [JobRef]) -> Result<(&'a JobRef, RunRecord), RetryError> {
    let record = history.get(id).cloned().ok_or(RetryError::NoRecord)?;
    let job = runnable
        .iter()
        // MC-441: of the same kind too, so a trigger named like the schedule that ran is never the one fired again.
        .find(|j| j.workspace == record.workspace && j.origin == record.origin && j.name == record.name && j.kind == record.kind)
        .ok_or(RetryError::NoJob)?;
    Ok((job, record))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::automation::recurrence::tests::utc;

    fn job() -> JobRef {
        JobRef {
            key: "w1:app:s:deps".into(),
            workspace: "w1".into(),
            workspace_name: "app".into(),
            name: "deps".into(),
            origin: "app".into(),
            kind: "schedule".into(),
        }
    }

    #[test]
    fn a_fire_s_record_follows_its_pane_to_the_end() {
        let mut history = History::default();
        let now = utc(2026, 11, 23, 14, 0);
        let record = begin(
            &mut history,
            &job(),
            Begin { reason: "schedule".into(), scheduled_for: Some(now), ..Begin::default() },
            "r1".into(),
            now,
        );
        assert_eq!(record.state, RecordState::Running);
        attach(&mut history, "r1", "p1");
        assert_eq!(blocked(&mut history, "p1").unwrap().state, RecordState::Blocked);
        assert_eq!(resumed(&mut history, "p1").unwrap().state, RecordState::Running);
        let done = finish(&mut history, "p1", "completed", Some(0.4), "Opened https://github.com/acme/app/pull/12", now).unwrap();
        assert_eq!(
            (done.state, done.cost_usd, done.url.as_deref()),
            (RecordState::Done, Some(0.4), Some("https://github.com/acme/app/pull/12"))
        );
        assert!(finish(&mut history, "p1", "completed", Some(1.0), "", now).is_none(), "settled records do not move");
    }

    /// MC-442: a request its window refused never started there: it keeps no window, so it reads as could not start, not as a run that
    /// failed; one that failed after it started keeps its window.
    #[test]
    fn a_request_its_window_refused_is_a_start_that_failed() {
        let mut history = History::default();
        let now = utc(2026, 11, 23, 14, 0);
        begin(&mut history, &job(), Begin { reason: "schedule".into(), ..Begin::default() }, "r1".into(), now);
        attach(&mut history, "r1", "p1");
        let refused = not_started(&mut history, "r1", "the window refused it", now).unwrap();
        assert_eq!((refused.state, refused.pane.as_deref()), (RecordState::Failed, None));
        begin(&mut history, &job(), Begin { reason: "schedule".into(), ..Begin::default() }, "r2".into(), now);
        attach(&mut history, "r2", "p2");
        let ran = fail(&mut history, "r2", "it broke", now).unwrap();
        assert_eq!(ran.pane.as_deref(), Some("p2"));
    }

    #[test]
    fn a_fire_over_the_budget_is_a_skipped_record() {
        let mut history = History::default();
        let now = utc(2026, 11, 23, 14, 0);
        let start = Begin { reason: "schedule".into(), over_budget: Some("over".into()), ..Begin::default() };
        let record = begin(&mut history, &job(), start, "r1".into(), now);
        assert_eq!((record.state, record.error.as_deref()), (RecordState::Skipped, Some("over")));
        assert!(record.finished_at.is_some());
        let missed = skip(&mut history, &job(), "missed".into(), Some(now), "r2".into(), now);
        assert_eq!(history.get("r2").unwrap().state, RecordState::Skipped);
        assert_eq!(missed.state, RecordState::Skipped);
        let failed = begin(&mut history, &job(), Begin::default(), "r3".into(), now);
        assert_eq!(fail(&mut history, &failed.id, "no worktree", now).unwrap().state, RecordState::Failed);
    }

    #[test]
    fn a_retry_finds_its_job_only_while_it_can_run() {
        let mut history = History::default();
        let now = utc(2026, 11, 23, 14, 0);
        begin(&mut history, &job(), Begin::default(), "r1".into(), now);
        let jobs = vec![job()];
        let (found, record) = retry_target(&history, "r1", &jobs).unwrap();
        assert_eq!((found.key.as_str(), record.id.as_str()), ("w1:app:s:deps", "r1"));
        assert_eq!(retry_target(&history, "nope", &jobs).unwrap_err(), RetryError::NoRecord);
        assert_eq!(retry_target(&history, "r1", &[]).unwrap_err(), RetryError::NoJob);
    }

    #[test]
    fn a_retry_never_fires_another_kind_of_job_with_the_same_name() {
        let mut history = History::default();
        let now = utc(2026, 12, 16, 9, 0);
        begin(&mut history, &job(), Begin::default(), "r1".into(), now);
        let trigger = JobRef { key: "w1:app:t:deps".into(), kind: "trigger".into(), ..job() };
        assert_eq!(retry_target(&history, "r1", std::slice::from_ref(&trigger)).unwrap_err(), RetryError::NoJob);
        let both = vec![trigger, job()];
        assert_eq!(retry_target(&history, "r1", &both).unwrap().0.key, "w1:app:s:deps");
    }
}
