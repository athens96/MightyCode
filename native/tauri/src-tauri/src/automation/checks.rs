//! MC-445: each job's looks, kept in `state.json` (`checks`, by job key) with what each came to (`mighty_core::automation::checks`):
//! a precheck's nothing to do, a run's answer (`NO_REPLY`, empty, or something), a page that did not answer, a budget, a pause, a
//! fire missed while the app was closed. The bot home shows the last proper look and the windows it could not look in; the next
//! report of a look that went through tells those windows once.

use std::collections::HashSet;
use std::sync::{Arc, LazyLock, Mutex};

use chrono::{DateTime, Duration, Local, Utc};
use mighty_core::automation::checks::{self, CheckEntry, CheckKind, Window};
use mighty_core::automation::records::RunRecord;
use mighty_core::locale::Locale;
use serde_json::{Value, json};

use super::{Job, fire, lock, save_state, with_state};
use crate::host::Host;

/// How far back the bot home names windows it could not look in.
const SHOWN_DAYS: i64 = 7;

/// The records the person asked for (지금 실행, 다시 실행), until their run settles.
static BY_HAND: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Default::default);

/// The run `record_id` was asked for by the person.
pub(crate) fn asked(record_id: &str) {
    lock(&BY_HAND).insert(record_id.to_string());
}

/// Whether the run `record_id` was asked for by the person (지금 실행, or 다시 실행 by its `retry_of`), and forgets it.
pub(crate) fn take_asked(record: &RunRecord) -> bool {
    lock(&BY_HAND).remove(&record.id) || record.retry_of.is_some()
}

/// Notes a look of the job `key`.
pub(crate) fn note(host: &Host, key: &str, entry: CheckEntry) {
    with_state(|state| state.checks.entry(key.to_string()).or_default().push(entry));
    save_state(host);
}

/// Notes a look of `job` now, of the record `record` when there is one; `told` when it made its own report.
pub(crate) fn note_job(host: &Host, job: &Job, kind: CheckKind, record: Option<&str>, told: bool) {
    let mut entry = CheckEntry::new(kind, Utc::now());
    entry.record = record.map(str::to_string);
    entry.told = told;
    note(host, &job.key, entry);
}

/// The key of the job `record` is a run of.
fn key_of(record: &RunRecord) -> Option<String> {
    super::jobs()
        .into_iter()
        .find(|j| j.workspace == record.workspace && j.origin.name() == record.origin && j.name() == record.name)
        .map(|j| j.key)
}

/// A settled run of a bot's job came to `kind`; `told` when it made its own report, `by_hand` when the person asked for it.
pub(crate) fn note_record(host: &Host, record: &RunRecord, kind: CheckKind, told: bool, by_hand: bool) {
    let Some(key) = key_of(record) else { return };
    let mut entry = CheckEntry::new(kind, Utc::now());
    entry.record = Some(record.id.clone());
    entry.by_hand = by_hand;
    entry.told = told;
    note(host, &key, entry);
}

/// A fire due at `at` that passed while the app was closed: its record, and a window it could not look in from the job's last record
/// (nothing is known of the time between, so no count).
pub(crate) fn missed(host: &Host, job: &Job, reason: String, at: DateTime<Utc>) {
    let since = super::last_of(job).map(|r| r.fired_at);
    fire::skip(host, job, reason, Some(at));
    let mut entry = CheckEntry::new(CheckKind::Missed, at);
    entry.since = since;
    note(host, &job.key, entry);
}

/// Whether a catch-up fire of `job` at `at` would repeat its previous run ([`checks::already_covered`]).
pub(crate) fn covered(job: &Job, at: DateTime<Utc>) -> bool {
    checks::already_covered(super::last_of(job).as_ref(), at)
}

/// A catch-up fire not run again: a record says the previous run had it.
pub(crate) fn skip_covered(host: &Host, job: &Job, at: DateTime<Utc>) {
    host.log.line(&format!("automation: '{}' catch-up not run again: its previous run had it", job.name()));
    let id = fire::skip(host, job, host.locale.get("automation.reason.covered"), Some(at));
    super::note_chosen_skip(host, &id);
}

fn local(at: &str) -> String {
    DateTime::parse_from_rfc3339(at).map(|t| t.with_timezone(&Local).format("%m-%d %H:%M").to_string()).unwrap_or_else(|_| at.to_string())
}

/// A window it could not look in, in words: when (a range when the start is known), why, and how many looks only when that is known.
pub fn window_words(l: &Locale, window: &Window, time: impl Fn(&str) -> String) -> String {
    let to = time(&window.to);
    let from = window.from.as_deref().map(&time).filter(|f| *f != to);
    let when = match &from {
        Some(from) => l.get_with("checks.window.range", &[("from", from), ("to", &to)]),
        None => to,
    };
    let key = match window.kind {
        CheckKind::Missed => "checks.window.missed",
        CheckKind::NoAnswer => "checks.window.noAnswer",
        _ => "checks.window.unreachable",
    };
    let mut words = l.get_with(key, &[("when", &when)]);
    if let Some(count) = window.count.filter(|c| *c > 1) {
        words.push(' ');
        words.push_str(&l.get_with("checks.window.count", &[("count", &count.to_string())]));
    }
    words
}

/// The windows the job of `record` could not look in that no report told yet, in words (marked told); None when there are none.
pub(crate) fn tell(host: &Host, record: &RunRecord) -> Option<String> {
    let key = key_of(record)?;
    let windows = with_state(|state| state.checks.get_mut(&key).map(|log| log.take_untold()).unwrap_or_default());
    if windows.is_empty() {
        return None;
    }
    save_state(host);
    Some(windows.iter().map(|w| window_words(&host.locale, w, local)).collect::<Vec<_>>().join(" "))
}

/// A look the person asked for that found nothing new: what it looked at and when, said even so.
pub fn checked_nothing(l: &Locale, target: &str, at: DateTime<Utc>) -> String {
    l.get_with("checks.byHand.nothing", &[("target", target), ("at", &at.with_timezone(&Local).format("%H:%M").to_string())])
}

/// The bot home's look of the job `key`: the last proper look, the windows of the last week it could not look in, the newest looks.
pub fn summary(key: &str) -> Value {
    let since = Utc::now() - Duration::days(SHOWN_DAYS);
    let summary = with_state(|state| state.checks.get(key).map(|log| log.summary(since)).unwrap_or_default());
    serde_json::to_value(summary).unwrap_or_else(|_| json!({}))
}

/// The run `record` of a bot's job ended with `answer`: what the look came to, noted.
pub(crate) fn of_run(host: &Arc<Host>, record: &RunRecord, answer: &str, by_hand: bool) -> CheckKind {
    let kind = checks::of_answer(answer);
    // An empty answer makes a report of its own saying so.
    note_record(host, record, kind, kind == CheckKind::NoAnswer, by_hand);
    kind
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(kind: CheckKind, from: Option<&str>, count: Option<u32>) -> Window {
        Window { kind, from: from.map(str::to_string), to: "18:00".into(), count }
    }

    #[test]
    fn a_window_says_its_range_and_a_count_only_when_known() {
        for language in mighty_core::locale::LANGUAGES {
            let l = Locale::new(language);
            let same = |at: &str| at.to_string();
            let missed = window_words(&l, &window(CheckKind::Missed, Some("09:00"), None), same);
            assert!(missed.contains("09:00") && missed.contains("18:00") && !missed.contains("checks."), "{language}: {missed}");
            let one = window_words(&l, &window(CheckKind::Unreachable, None, Some(1)), same);
            assert!(one.contains("18:00") && !one.contains("09:00"), "{language}: {one}");
            assert_eq!(one, window_words(&l, &window(CheckKind::Unreachable, None, None), same), "{language}: one look says no count");
            let three = window_words(&l, &window(CheckKind::Unreachable, Some("09:00"), Some(3)), same);
            assert!(three.contains('3'), "{language}: {three}");
            assert_ne!(
                one,
                window_words(&l, &window(CheckKind::NoAnswer, None, Some(1)), same),
                "{language}: an empty answer is not a lost link"
            );
            assert_ne!(window_words(&l, &window(CheckKind::Missed, None, None), same), one, "{language}");
            let hand = checked_nothing(&l, "Morning news", Utc::now());
            assert!(hand.contains("Morning news") && !hand.contains("checks."), "{language}: {hand}");
        }
    }

    /// An empty answer is never a quiet "nothing to report"; a look by hand that found nothing says what and when; a told window comes
    /// first and makes a quiet report one the person sees.
    #[test]
    fn a_report_says_what_its_look_came_to() {
        use crate::bot_report::{ReportItem, checked_report, from_answer};
        let l = Locale::new("ko");
        let now = Utc::now();
        let empty = checked_report(&l, checks::of_answer(""), false, "아침 뉴스", now, None, from_answer(""));
        assert_eq!(from_answer("").0, "ok", "the answer alone reads quiet");
        assert_eq!((empty.0, empty.1.as_str()), ("report", l.get("checks.noAnswer.report").as_str()));
        let quiet = "새 글 없음\nNO_REPLY";
        let scheduled = checked_report(&l, checks::of_answer(quiet), false, "아침 뉴스", now, None, from_answer(quiet));
        assert_eq!(scheduled.0, "ok", "a scheduled nothing new stays quiet");
        let hand = checked_report(&l, checks::of_answer(quiet), true, "아침 뉴스", now, None, from_answer(quiet));
        assert!(hand.1.contains("아침 뉴스") && hand.1.contains(&now.with_timezone(&Local).format("%H:%M").to_string()), "{}", hand.1);
        let told = checked_report(&l, CheckKind::NothingNew, false, "아침 뉴스", now, Some("어제 18:00".into()), from_answer(quiet));
        assert_eq!(told.0, "report");
        assert_eq!(told.2, [ReportItem { text: "어제 18:00".into(), url: None }]);
    }

    #[test]
    fn the_bot_home_reads_a_job_s_looks() {
        let key = "mc-445-test-job";
        with_state(|state| {
            let log = state.checks.entry(key.to_string()).or_default();
            log.push(CheckEntry::new(CheckKind::NothingNew, Utc::now() - Duration::hours(2)));
            let mut missed = CheckEntry::new(CheckKind::Missed, Utc::now() - Duration::hours(1));
            missed.since = Some((Utc::now() - Duration::hours(2)).to_rfc3339());
            log.push(missed);
        });
        let shown = summary(key);
        assert_eq!(shown["lastChecked"]["kind"], "nothingNew");
        assert_eq!(shown["missed"][0]["kind"], "missed");
        assert!(shown["missed"][0]["count"].is_null(), "{shown}");
        assert_eq!(shown["log"].as_array().map(Vec::len), Some(2));
        assert!(summary("mc-445-none")["lastChecked"].is_null());
        with_state(|state| state.checks.remove(key));
    }

    #[test]
    fn a_run_asked_for_by_the_person_is_known_once() {
        let mut record: RunRecord = serde_json::from_value(json!({
            "id": "r-445", "workspace": "w", "name": "a", "origin": "app", "kind": "schedule", "firedAt": "2026-12-16T09:00:00Z",
            "state": "done"
        }))
        .unwrap();
        asked("r-445");
        assert!(take_asked(&record));
        assert!(!take_asked(&record));
        record.retry_of = Some("r-1".into());
        assert!(take_asked(&record), "다시 실행 is the person's too");
    }
}
