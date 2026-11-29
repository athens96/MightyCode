//! MC-140: a trigger that waits: `policy.maxRuns` (it starts this many times in all, once for "tell me when PR #40 merges") and
//! `policy.until` (it takes no event from then on). Past either it is over: its source is looked at no more and an event that still
//! reaches it is skipped with the reason, until the person saves it again or turns it off and on ([`PolicyState::rearm`]).
//!
//! A deadline is an RFC 3339 time, or a day (`2026-12-05`, to its end) or a minute (`2026-12-05 18:00`) on this computer's clock.

use chrono::{DateTime, Days, Duration, MappedLocalTime, NaiveDate, NaiveDateTime, NaiveTime, Utc};

use super::policy::{Policy, PolicyState};
use super::recurrence::{LocalZone, Zone};

pub const MAX_MAX_RUNS: u32 = 1_000;

/// Why a trigger waits no more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Over {
    /// It started as many times as `maxRuns` says.
    Done(u32),
    /// Its `until` has passed.
    Ended(DateTime<Utc>),
}

/// The instant of the wall time `wall`: the first of two, the first one after a skipped hour.
fn instant(wall: NaiveDateTime, zone: &dyn Zone) -> Option<DateTime<Utc>> {
    (0..=8).find_map(|quarter| match zone.resolve(wall + Duration::minutes(15 * quarter)) {
        MappedLocalTime::Single(at) | MappedLocalTime::Ambiguous(at, _) => Some(at),
        MappedLocalTime::None => None,
    })
}

/// The instant `text` names; None when it is no time.
pub fn deadline(text: &str, zone: &dyn Zone) -> Option<DateTime<Utc>> {
    let text = text.trim();
    if let Ok(at) = DateTime::parse_from_rfc3339(text) {
        return Some(at.with_timezone(&Utc));
    }
    if let Ok(day) = NaiveDate::parse_from_str(text, "%Y-%m-%d") {
        return instant(day.checked_add_days(Days::new(1))?.and_time(NaiveTime::MIN), zone);
    }
    ["%Y-%m-%d %H:%M", "%Y-%m-%dT%H:%M", "%Y-%m-%d %H:%M:%S", "%Y-%m-%dT%H:%M:%S"]
        .iter()
        .find_map(|format| NaiveDateTime::parse_from_str(text, format).ok())
        .and_then(|wall| instant(wall, zone))
}

impl Policy {
    /// When it takes no more events; None without `until` (or one that is no time, which [`Policy::validate`] refuses).
    pub fn deadline(&self) -> Option<DateTime<Utc>> {
        deadline(self.until.as_deref()?, &LocalZone)
    }

    /// Why it waits no more at `now`, after the starts `state` counts; None while it does.
    pub fn over(&self, state: &PolicyState, now: DateTime<Utc>) -> Option<Over> {
        self.done(state).or_else(|| self.deadline().filter(|end| now >= *end).map(Over::Ended))
    }

    /// Whether it started as many times as it may in all.
    pub fn done(&self, state: &PolicyState) -> Option<Over> {
        self.max_runs.filter(|max| state.total() >= *max).map(Over::Done)
    }

    /// Whether the person waits to hear that what it waited for did not come: its starts are counted and its deadline passed first.
    pub fn missed(&self, state: &PolicyState, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        match (self.max_runs, self.over(state, now)) {
            (Some(_), Some(Over::Ended(end))) if state.total() == 0 && !state.told() => Some(end),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::automation::policy::{Skip, Verdict, decide};
    use crate::automation::spec::Action;

    fn utc(text: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(text).unwrap().with_timezone(&Utc)
    }

    /// Nine hours ahead of UTC, all year.
    struct Seoul;
    impl Zone for Seoul {
        fn resolve(&self, wall: NaiveDateTime) -> MappedLocalTime<DateTime<Utc>> {
            MappedLocalTime::Single((wall - Duration::hours(9)).and_utc())
        }
        fn wall(&self, at: DateTime<Utc>) -> NaiveDateTime {
            at.naive_utc() + Duration::hours(9)
        }
    }

    fn at(policy: &Policy, state: &PolicyState, now: &str, approved: bool) -> Verdict {
        decide(policy, &Action::default(), state, "PR#40", utc(now), "2026-12-01", 0, 0, approved)
    }

    #[test]
    fn a_deadline_is_an_instant_a_minute_or_a_whole_day() {
        assert_eq!(deadline("2026-12-05T18:00:00+09:00", &Seoul), Some(utc("2026-12-05T09:00:00Z")));
        assert_eq!(deadline(" 2026-12-05 18:00 ", &Seoul), Some(utc("2026-12-05T09:00:00Z")));
        assert_eq!(deadline("2026-12-05T18:00", &Seoul), Some(utc("2026-12-05T09:00:00Z")));
        assert_eq!(deadline("2026-12-05", &Seoul), Some(utc("2026-12-05T15:00:00Z")), "to the end of the day");
        for bad in ["", "tomorrow", "2026-13-01", "18:00"] {
            assert_eq!(deadline(bad, &Seoul), None, "{bad}");
        }
    }

    #[test]
    fn a_trigger_that_waits_once_takes_one_event_and_no_more() {
        let once = Policy { max_runs: Some(1), ..Policy::default() };
        let mut state = PolicyState::default();
        assert_eq!(at(&once, &state, "2026-12-01T10:00:00Z", false), Verdict::Go);
        state.started(utc("2026-12-01T10:00:00Z"), "2026-12-01");
        assert_eq!(at(&once, &state, "2026-12-02T10:00:00Z", false), Verdict::Skip(Skip::Done(1)), "on another day too");
        assert_eq!(at(&once, &state, "2026-12-02T10:00:00Z", true), Verdict::Skip(Skip::Done(1)), "approved late too");
        // A start that came to nothing is not counted.
        state.unstarted();
        assert_eq!(at(&once, &state, "2026-12-02T10:00:00Z", false), Verdict::Go);
        state.started(utc("2026-12-02T10:00:00Z"), "2026-12-02");
        state.remember("PR#40");
        state.rearm();
        assert_eq!(at(&once, &state, "2026-12-03T10:00:00Z", false), Verdict::Go, "saved again, it waits again");
        assert!(state.handled("PR#40"), "what oncePer knows stays");
        assert_eq!(at(&Policy::default(), &state, "2026-12-03T10:00:00Z", false), Verdict::Go, "no limit unless set");
    }

    #[test]
    fn past_its_deadline_it_takes_nothing_and_an_unmet_wait_is_told_once() {
        let policy = Policy { max_runs: Some(1), until: Some("2026-12-05T00:00:00Z".into()), ..Policy::default() };
        let mut state = PolicyState::default();
        let (before, after) = (utc("2026-12-04T23:59:00Z"), utc("2026-12-05T00:00:00Z"));
        assert_eq!(policy.over(&state, before), None);
        assert_eq!(policy.missed(&state, before), None);
        assert_eq!(policy.missed(&state, after), Some(after));
        assert_eq!(at(&policy, &state, "2026-12-05T00:00:00Z", false), Verdict::Skip(Skip::Ended(after)));
        assert_eq!(at(&policy, &state, "2026-12-05T00:00:00Z", true), Verdict::Go, "an approval asked in time still runs");
        state.set_told();
        assert_eq!(policy.missed(&state, after), None, "told once");
        state.rearm();
        state.started(before, "2026-12-04");
        assert_eq!(policy.over(&state, after), Some(Over::Done(1)));
        assert_eq!(policy.missed(&state, after), None, "what it waited for came");
        let window = Policy { until: policy.until.clone(), ..Policy::default() };
        assert_eq!(window.missed(&PolicyState::default(), after), None, "a window that closes is no miss");
    }

    #[test]
    fn a_wait_checks_its_values_and_keeps_its_json_shape() {
        let policy: Policy = serde_json::from_str(r#"{"maxRuns":1,"until":"2026-12-05"}"#).unwrap();
        assert!(policy.validate().is_ok());
        assert_eq!(serde_json::to_string(&policy).unwrap(), r#"{"maxRuns":1,"until":"2026-12-05"}"#);
        assert_eq!(policy.words(&Action::default()), vec!["maxRuns 1", "until 2026-12-05"]);
        assert!(Policy { max_runs: Some(0), ..Policy::default() }.validate().unwrap_err().contains("maxRuns"));
        assert!(Policy { until: Some("soon".into()), ..Policy::default() }.validate().unwrap_err().contains("until"));
        // A state saved before MC-140 reads, and one that counts nothing is written as before.
        let old: PolicyState = serde_json::from_str(r#"{"day":"2026-12-01","today":2}"#).unwrap();
        assert_eq!((old.total(), old.told()), (0, false));
        assert!(!serde_json::to_string(&old).unwrap().contains("total"));
    }
}
