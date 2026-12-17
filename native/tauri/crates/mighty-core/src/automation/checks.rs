//! MC-445: what each look of a job came to, kept apart from the work a look starts. A day with no notice is either a day it looked
//! and found nothing new, or a day it could not look (the app closed, the page not answering, no answer at all); the log tells the
//! two apart from what really happened (the record's own time and why), never from a guess.
//!
//! - [`CheckKind`]: one look's outcome: nothing new (said so), found, no answer, unreachable, over budget, held by the person,
//!   missed while the app was closed, failed. An empty answer is never "nothing new".
//! - [`CheckLog`]: one job's looks, newest last and capped; alike quiet looks in a row are one entry with how many.
//! - A window it could not look in is told once, in the next report of a look that went through ([`CheckLog::take_untold`]). How many
//!   fires a closed app missed is not known (the planner finds only the latest), so such a window has a time range and no count.
//! - [`already_covered`]: a catch-up fire after a restart is compared with the job's previous run first, so work that may already
//!   have been done is not done again.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::records::RunRecord;

/// The most entries a job's log keeps.
pub const MAX_ENTRIES: usize = 40;
/// The most entries the bot home lists, and the most windows it names.
pub const MAX_SHOWN: usize = 10;
pub const MAX_WINDOWS: usize = 3;

/// What one look came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CheckKind {
    /// It looked and there was nothing new, said so (a precheck's "nothing to do", `NO_REPLY`, a page unchanged).
    NothingNew,
    /// It looked and found something (a new post, a run's report).
    Found,
    /// The run ended with no answer at all: never read as nothing new.
    NoAnswer,
    /// What it looks at could not be reached (a page that did not answer, a precheck that could not run).
    Unreachable,
    /// Over the daily budget (the app's or the bot's own).
    OverBudget,
    /// The person held it: 모두 멈춤, the bot asleep, 이번만 건너뛰기.
    Paused,
    /// Its time passed while the app was closed.
    Missed,
    /// The run failed.
    Failed,
}

impl CheckKind {
    pub fn name(self) -> &'static str {
        match self {
            CheckKind::NothingNew => "nothingNew",
            CheckKind::Found => "found",
            CheckKind::NoAnswer => "noAnswer",
            CheckKind::Unreachable => "unreachable",
            CheckKind::OverBudget => "overBudget",
            CheckKind::Paused => "paused",
            CheckKind::Missed => "missed",
            CheckKind::Failed => "failed",
        }
    }

    /// It looked and an answer came: the job's last proper look.
    pub fn checked(self) -> bool {
        matches!(self, CheckKind::NothingNew | CheckKind::Found)
    }

    /// It was due and could not look, through no choice of the person's (a budget or a pause is one they set).
    pub fn not_checked(self) -> bool {
        matches!(self, CheckKind::Missed | CheckKind::Unreachable | CheckKind::NoAnswer)
    }
}

/// What a run's last answer says: `NO_REPLY` (on its last line) is nothing new, an empty answer is no answer, anything else found
/// something.
pub fn of_answer(answer: &str) -> CheckKind {
    let text = answer.trim();
    if text.is_empty() {
        return CheckKind::NoAnswer;
    }
    let said_nothing = text.lines().last().is_some_and(|l| l.trim().trim_matches(|c: char| c == '*' || c == '`') == "NO_REPLY");
    if said_nothing { CheckKind::NothingNew } else { CheckKind::Found }
}

/// What a report the bot filed itself says: ✅ `ok` is nothing new, ❌ `failed` failed, anything else found something.
pub fn of_report_status(status: &str) -> CheckKind {
    match status {
        "ok" => CheckKind::NothingNew,
        "failed" => CheckKind::Failed,
        _ => CheckKind::Found,
    }
}

fn one() -> u32 {
    1
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// One look (or alike looks in a row).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckEntry {
    pub kind: CheckKind,
    /// When it looked; for a missed one, the time it was due (RFC 3339).
    pub at: String,
    /// The start of the window it stands for: the first of alike looks in a row, or for a missed one the job's last record before
    /// it (nothing is known of the time between). None when there was none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<String>,
    /// The run record it belongs to, when there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub record: Option<String>,
    /// How many alike looks in a row it stands for.
    #[serde(default = "one")]
    pub times: u32,
    /// The person asked for it (지금 실행, 다시 실행).
    #[serde(default, skip_serializing_if = "is_false")]
    pub by_hand: bool,
    /// A window it could not look in that a report has told already (or that made its own report).
    #[serde(default, skip_serializing_if = "is_false")]
    pub told: bool,
}

impl CheckEntry {
    pub fn new(kind: CheckKind, at: DateTime<Utc>) -> CheckEntry {
        CheckEntry { kind, at: text(at), since: None, record: None, times: 1, by_hand: false, told: false }
    }

    /// A window it could not look in, as told.
    pub fn window(&self) -> Window {
        Window {
            kind: self.kind,
            from: self.since.clone(),
            to: self.at.clone(),
            // A closed app's planner finds only the latest fire it missed: how many there were is not known.
            count: (self.kind != CheckKind::Missed).then_some(self.times),
        }
    }
}

/// A time it could not look in: from (when known) to, and how many looks failed when that is known.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Window {
    pub kind: CheckKind,
    pub from: Option<String>,
    pub to: String,
    pub count: Option<u32>,
}

fn text(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

fn parse(at: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(at).ok().map(|t| t.with_timezone(&Utc))
}

/// One job's looks, newest last.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckLog {
    #[serde(default)]
    pub entries: Vec<CheckEntry>,
}

/// What the bot home shows of a job's looks.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckSummary {
    /// The last look that went through.
    pub last_checked: Option<CheckEntry>,
    /// The newest times it could not look in, newest first.
    pub missed: Vec<Window>,
    /// The newest looks, newest first.
    pub log: Vec<CheckEntry>,
}

impl CheckLog {
    /// Adds a look. One alike to the newest (the same kind, neither asked for by the person, not told yet, not a find) becomes it: the
    /// newest time, one more look, the first one's start kept.
    pub fn push(&mut self, entry: CheckEntry) {
        if let Some(last) = self.entries.last_mut()
            && last.kind == entry.kind
            && entry.kind != CheckKind::Found
            && !last.by_hand
            && !entry.by_hand
            && !last.told
            && !entry.told
        {
            let first = if last.kind == CheckKind::Missed { last.since.clone() } else { last.since.clone().or(Some(last.at.clone())) };
            last.since = first;
            last.at = entry.at;
            last.record = entry.record.or(last.record.take());
            last.times = last.times.saturating_add(entry.times.max(1));
            return;
        }
        self.entries.push(entry);
        if self.entries.len() > MAX_ENTRIES {
            let over = self.entries.len() - MAX_ENTRIES;
            self.entries.drain(..over);
        }
    }

    /// The last look that went through.
    pub fn last_checked(&self) -> Option<&CheckEntry> {
        self.entries.iter().rev().find(|e| e.kind.checked())
    }

    /// The windows it could not look in, not told yet, oldest first; each marked told, so the next report says them and no later one.
    pub fn take_untold(&mut self) -> Vec<Window> {
        let mut out = vec![];
        for entry in self.entries.iter_mut().filter(|e| e.kind.not_checked() && !e.told) {
            entry.told = true;
            out.push(entry.window());
        }
        out
    }

    /// What the bot home shows: the last proper look, the newest windows it could not look in since `since`, and the newest looks.
    pub fn summary(&self, since: DateTime<Utc>) -> CheckSummary {
        let recent = |e: &&CheckEntry| parse(&e.at).is_some_and(|at| at >= since);
        CheckSummary {
            last_checked: self.last_checked().cloned(),
            missed: self
                .entries
                .iter()
                .rev()
                .filter(|e| e.kind.not_checked())
                .filter(recent)
                .take(MAX_WINDOWS)
                .map(CheckEntry::window)
                .collect(),
            log: self.entries.iter().rev().take(MAX_SHOWN).cloned().collect(),
        }
    }
}

/// Whether a catch-up fire due at `at` would repeat the job's previous run (`previous`): that run was for this time or later, or it
/// has not settled (a run an earlier app started within the day before, whose work may already be done; one left from days earlier
/// never did this fire's work). Such a fire is not run again.
pub fn already_covered(previous: Option<&RunRecord>, at: DateTime<Utc>) -> bool {
    let Some(previous) = previous else { return false };
    if !previous.state.finished() {
        let started = previous.scheduled_for.as_deref().and_then(parse).or_else(|| parse(&previous.fired_at));
        return started.is_some_and(|started| at - started < chrono::Duration::days(1));
    }
    previous.scheduled_for.as_deref().and_then(parse).is_some_and(|handled| handled >= at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::automation::records::RecordState;
    use crate::automation::records::tests::record;

    fn at(hour: u32) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(&format!("2026-12-16T{hour:02}:00:00Z")).unwrap().with_timezone(&Utc)
    }

    #[test]
    fn an_empty_answer_is_no_answer_and_only_a_said_nothing_is_nothing_new() {
        assert_eq!(of_answer(""), CheckKind::NoAnswer);
        assert_eq!(of_answer("   \n  "), CheckKind::NoAnswer);
        assert_eq!(of_answer("No new posts today.\n\n**NO_REPLY**"), CheckKind::NothingNew);
        assert_eq!(of_answer("`NO_REPLY`"), CheckKind::NothingNew);
        assert_eq!(of_answer("Two new posts: https://example.com/a"), CheckKind::Found);
        assert_eq!(of_report_status("ok"), CheckKind::NothingNew);
        assert_eq!(of_report_status("failed"), CheckKind::Failed);
        assert_eq!(of_report_status("needs"), CheckKind::Found);
        assert!(!CheckKind::NoAnswer.checked() && CheckKind::NoAnswer.not_checked());
    }

    #[test]
    fn every_reason_a_look_did_not_go_through_is_its_own_kind() {
        let kinds = [
            CheckKind::NothingNew,
            CheckKind::Found,
            CheckKind::NoAnswer,
            CheckKind::Unreachable,
            CheckKind::OverBudget,
            CheckKind::Paused,
            CheckKind::Missed,
            CheckKind::Failed,
        ];
        let names: std::collections::HashSet<&str> = kinds.iter().map(|k| k.name()).collect();
        assert_eq!(names.len(), kinds.len());
        // Only a look that went through is one; a budget or a pause the person set is not a window it missed.
        let checked: Vec<_> = kinds.iter().filter(|k| k.checked()).collect();
        assert_eq!(checked, [&CheckKind::NothingNew, &CheckKind::Found]);
        let missed: Vec<_> = kinds.iter().filter(|k| k.not_checked()).collect();
        assert_eq!(missed, [&CheckKind::NoAnswer, &CheckKind::Unreachable, &CheckKind::Missed]);
        for kind in kinds {
            let back: CheckKind = serde_json::from_value(serde_json::json!(kind.name())).unwrap();
            assert_eq!(back, kind);
        }
    }

    #[test]
    fn quiet_looks_in_a_row_are_one_entry_and_a_look_by_hand_stays_its_own() {
        let mut log = CheckLog::default();
        for hour in 1..=5 {
            log.push(CheckEntry::new(CheckKind::NothingNew, at(hour)));
        }
        assert_eq!(log.entries.len(), 1);
        assert_eq!((log.entries[0].times, log.entries[0].at.as_str()), (5, "2026-12-16T05:00:00Z"));
        let mut hand = CheckEntry::new(CheckKind::NothingNew, at(6));
        hand.by_hand = true;
        log.push(hand);
        log.push(CheckEntry::new(CheckKind::NothingNew, at(7)));
        assert_eq!(log.entries.len(), 3);
        assert!(log.entries[1].by_hand);
        assert_eq!(log.last_checked().unwrap().at, "2026-12-16T07:00:00Z");
        for i in 0..MAX_ENTRIES {
            log.push(CheckEntry::new(if i % 2 == 0 { CheckKind::Found } else { CheckKind::Unreachable }, at(8)));
        }
        assert_eq!(log.entries.len(), MAX_ENTRIES);
    }

    #[test]
    fn a_missed_window_is_told_once_with_its_range_and_no_guessed_count() {
        let mut log = CheckLog::default();
        log.push(CheckEntry::new(CheckKind::NothingNew, at(9)));
        let mut missed = CheckEntry::new(CheckKind::Missed, at(18));
        missed.since = Some(text(at(9)));
        log.push(missed);
        // Quiet prechecks after it are not added to what was missed.
        log.push(CheckEntry::new(CheckKind::NothingNew, at(19)));
        log.push(CheckEntry::new(CheckKind::NothingNew, at(20)));
        let told = log.take_untold();
        assert_eq!(told.len(), 1);
        assert_eq!(told[0].kind, CheckKind::Missed);
        assert_eq!(told[0].from.as_deref(), Some("2026-12-16T09:00:00Z"));
        assert_eq!(told[0].to, "2026-12-16T18:00:00Z");
        assert_eq!(told[0].count, None, "how many fires a closed app missed is not known");
        assert!(log.take_untold().is_empty(), "said once");
        // The bot home still names it (it is in the log), and the last look is the one at 20:00.
        let summary = log.summary(at(0));
        assert_eq!(summary.missed.len(), 1);
        assert_eq!(summary.last_checked.unwrap().at, "2026-12-16T20:00:00Z");
        assert_eq!(summary.log.len(), 3);
        assert_eq!(summary.log[0].kind, CheckKind::NothingNew);
        assert!(log.summary(at(21)).missed.is_empty(), "only recent windows");
    }

    #[test]
    fn unreachable_looks_in_a_row_are_one_window_with_how_many() {
        let mut log = CheckLog::default();
        for hour in [10, 11, 12] {
            log.push(CheckEntry::new(CheckKind::Unreachable, at(hour)));
        }
        let told = log.take_untold();
        assert_eq!(
            told,
            [Window {
                kind: CheckKind::Unreachable,
                from: Some("2026-12-16T10:00:00Z".into()),
                to: "2026-12-16T12:00:00Z".into(),
                count: Some(3),
            }]
        );
        // A told window is not joined by a later failure: that one is told on its own.
        log.push(CheckEntry::new(CheckKind::Unreachable, at(13)));
        assert_eq!(log.entries.len(), 2);
        assert_eq!(log.take_untold()[0].count, Some(1));
    }

    #[test]
    fn a_catch_up_after_a_restart_does_not_repeat_the_previous_run() {
        let due = at(9);
        assert!(!already_covered(None, due));
        let mut done = record("a", RecordState::Done);
        done.scheduled_for = Some(text(at(8)));
        assert!(!already_covered(Some(&done), due), "an earlier fire's run");
        done.scheduled_for = Some(text(due));
        assert!(already_covered(Some(&done), due), "this very fire ran already");
        let mut running = record("b", RecordState::Running);
        running.scheduled_for = Some(text(at(7)));
        assert!(already_covered(Some(&running), due), "a run an earlier app left going may have done the work");
        // MC-446 (review): a run left going days earlier never did this fire's work.
        let days_ago = |d: u32| DateTime::parse_from_rfc3339(&format!("2026-12-{d:02}T09:00:00Z")).unwrap().with_timezone(&Utc);
        running.scheduled_for = Some(text(days_ago(10)));
        running.fired_at = text(days_ago(10));
        assert!(!already_covered(Some(&running), due), "a run left going on 12-10 does not cover 12-16");
        let manual = record("c", RecordState::Done);
        assert!(!already_covered(Some(&manual), due));
    }
}
