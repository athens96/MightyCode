use chrono::{Duration, Utc};
use mighty_core::automation::engine::{self, JobRef};
use mighty_core::automation::metrics;
use mighty_core::automation::records::History;

#[test]
fn quiet_passes_older_than_the_window_are_not_counted_in_it() {
    let job = JobRef {
        key: "k".into(),
        workspace: "w".into(),
        workspace_name: "W".into(),
        name: "watch".into(),
        origin: "app".into(),
        kind: "schedule".into(),
    };
    let now = Utc::now();
    let mut history = History::default();
    // A precheck that found nothing to do once a day for 30 days (days 29..0 ago).
    for days_ago in (0..30).rev() {
        let at = now - Duration::days(days_ago);
        engine::skip_quietly(&mut history, &job, "nothing to do".into(), Some(at), format!("r{days_ago}"), at);
    }
    let week = metrics::compute(history.records.iter(), now, 7);
    let month = metrics::compute(history.records.iter(), now, 30);
    assert_eq!(week.quiet, 7, "7 quiet passes happened in the last 7 days");
    assert_eq!(month.quiet, 30, "all 30 happened in the last 30 days");
}
