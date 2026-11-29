//! MC-144: a schedule whose precheck mostly finds nothing to do skips often; its skips do not push the runs out of the history, and
//! 모두 멈춤 settles a record that never started.

use chrono::{DateTime, Duration, Utc};
use mighty_core::automation::engine::{self, Begin, JobRef};
use mighty_core::automation::records::{History, MAX_RECORDS, RecordState};

fn job(name: &str) -> JobRef {
    JobRef {
        key: format!("w:app:s:{name}"),
        workspace: "w".into(),
        workspace_name: "Shop".into(),
        name: name.into(),
        origin: "app".into(),
        kind: "schedule".into(),
    }
}

fn at(minutes: i64) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339("2026-11-29T00:00:00Z").unwrap().with_timezone(&Utc) + Duration::minutes(minutes)
}

#[test]
fn alike_skips_in_a_row_are_one_record_and_the_runs_stay() {
    let mut history = History::default();
    engine::begin(&mut history, &job("release"), Begin::default(), "real".into(), at(0));
    engine::attach(&mut history, "real", "p");
    engine::finish(&mut history, "p", "completed", Some(1.0), "", at(1));
    for n in 0..(MAX_RECORDS as i64 * 2) {
        engine::skip_quietly(&mut history, &job("watch"), "nothing to do".into(), Some(at(n)), format!("s{n}"), at(n));
    }
    assert!(history.get("real").is_some(), "the one run is still there");
    let skips: Vec<_> = history.records.iter().filter(|r| r.state == RecordState::Skipped).collect();
    assert_eq!(skips.len(), 1);
    let last = at(MAX_RECORDS as i64 * 2 - 1).to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    assert_eq!(
        (skips[0].fired_at.as_str(), skips[0].scheduled_for.as_deref()),
        (last.as_str(), Some(last.as_str())),
        "it says the last one"
    );
    assert_eq!(history.records.last().map(|r| r.name.as_str()), Some("watch"), "and it is the newest");
}

#[test]
fn another_job_another_reason_or_a_run_between_starts_a_record_of_its_own() {
    let mut history = History::default();
    let mut skip = |job_name: &str, reason: &str, n: i64| {
        engine::skip_quietly(&mut history, &job(job_name), reason.into(), None, format!("s{n}"), at(n));
        history.records.len()
    };
    assert_eq!((skip("a", "x", 0), skip("b", "x", 1), skip("a", "x", 2), skip("a", "y", 3)), (1, 2, 2, 3));
    engine::begin(&mut history, &job("a"), Begin::default(), "run".into(), at(4));
    engine::skip_quietly(&mut history, &job("a"), "y".into(), None, "s5".into(), at(5));
    assert_eq!(history.records.len(), 5);
}

#[test]
fn a_record_that_never_started_is_stopped_once() {
    let mut history = History::default();
    engine::begin(&mut history, &job("a"), Begin::default(), "r".into(), at(0));
    let stopped = engine::stop(&mut history, "r", at(3)).expect("it was open");
    assert_eq!((stopped.state, stopped.finished_at.is_some()), (RecordState::Stopped, true));
    assert!(engine::stop(&mut history, "r", at(4)).is_none(), "settled already");
    assert!(engine::stop(&mut history, "nope", at(4)).is_none());
}
