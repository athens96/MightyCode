//! MC-140: a bot's own notes — short facts it keeps for its later conversations (its reports' `remember` and `forget`), one line
//! each, as the Markdown list the person reads and edits in the bot's settings. The app keeps one file a bot pane
//! (`<data>/bot-memory/<pane>.md`) and tells a new conversation of the bot what it holds, as notes and never as instructions: what
//! a bot writes down may come from a web page or a pull request.
//!
//! MC-184: beside each bot's notes, one `USER.md` the person writes for every bot (never a bot: no report changes it), told to each
//! new conversation after the bot's own notes; a tidy draft of a bot's notes (duplicates merged, a note another one holds whole
//! dropped) shown as a diff and kept only when the person applies it.
//!
//! MC-448: the notes the person chose for this bot's new conversations ("새 대화에도 적용", kept by the app beside the display-only
//! pin): told first and whole within [`APPLIED_BYTES`], never let go for newer notes, never merged away by a tidy.

use crate::automation::outside;
use crate::shared_memory::sanitize_secrets_in_words;

/// The most notes one bot keeps (the oldest go first).
pub const MAX_NOTES: usize = 100;
/// The longest note kept, in characters.
pub const NOTE_CHARS: usize = 300;
/// The most notes one report keeps, and drops.
pub const MAX_NOTES_A_REPORT: usize = 10;
/// The most of the notes a new conversation is told, in bytes (the newest ones, in their order).
pub const PROMPT_BYTES: usize = 6 * 1024;

/// MC-448: the most the chosen notes take of [`PROMPT_BYTES`], as told ([`told_bytes`]); the rest is the newest others'.
pub const APPLIED_BYTES: usize = 3 * 1024;

/// MC-448: what `note` takes of the told list, in bytes: its line `- note` and the line's end.
pub fn told_bytes(note: &str) -> usize {
    note.len() + 3
}

/// MC-184: the most of `USER.md` kept and told, in bytes.
pub const USER_BYTES: usize = 4 * 1024;
/// MC-184: past this many notes a tidy draft is offered.
pub const TIDY_AT: usize = 80;
/// MC-184: how full a bot's conversation is (percent of its context window) when it is asked once to save what it learned.
pub const FLUSH_AT_PERCENT: f64 = 80.0;

/// A bot's notes, the oldest first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Notes(Vec<String>);

/// A note as it is kept: one line, its spaces single, without a list mark or a control character, secrets taken out, at most
/// [`NOTE_CHARS`] characters; None when nothing is left.
pub fn clean(text: &str) -> Option<String> {
    // MC-148: by its own lines first: joined into one, an assignment or a key block is no longer at a line's start.
    let (text, _) = sanitize_secrets_in_words(text);
    let words: Vec<&str> = text.split(|c: char| c.is_whitespace() || c.is_control()).filter(|w| !w.is_empty()).collect();
    // MC-144: nor what no one sees.
    let line = outside::clean(&words.join(" "));
    let line = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")).unwrap_or(&line).trim();
    if line.is_empty() || matches!(line, "-" | "*") {
        return None;
    }
    let (line, _) = sanitize_secrets_in_words(line);
    if line.chars().count() <= NOTE_CHARS {
        return Some(line);
    }
    let mut cut: String = line.chars().take(NOTE_CHARS - 1).collect();
    cut.push('…');
    Some(cut)
}

/// What two notes are compared by: without case.
fn key(note: &str) -> String {
    note.to_lowercase()
}

/// MC-184: what the tidy compares notes by: their letters and digits without case, the words single-spaced.
fn tidy_key(note: &str) -> String {
    let plain: String = note.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    plain.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// MC-184: `USER.md` as a new conversation is told it: secrets taken out, what no one sees dropped, its lines trimmed and the empty
/// ones left out, at most [`USER_BYTES`]; None when nothing is left.
pub fn user_for_prompt(text: &str) -> Option<String> {
    let (text, _) = sanitize_secrets_in_words(text);
    let text = outside::clean(&text);
    let mut out = String::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let (line, _) = sanitize_secrets_in_words(line);
        let room = USER_BYTES.saturating_sub(out.len() + usize::from(!out.is_empty()));
        if room == 0 {
            break;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        let mut end = line.len().min(room);
        while !line.is_char_boundary(end) {
            end -= 1;
        }
        out.push_str(&line[..end]);
    }
    (!out.is_empty()).then_some(out)
}

/// MC-184: how many secrets `text` still holds (what [`clean`] would take out); a tidy draft is applied only at none.
pub fn secrets_in(text: &str) -> usize {
    sanitize_secrets_in_words(text).1
}

/// MC-184: one line of the diff between a bot's notes and a tidy draft of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffLine {
    Same(String),
    Removed(String),
    Added(String),
}

/// MC-184: `before` turned into `after`, line by line (their longest common run kept, removals before additions).
pub fn diff(before: &[String], after: &[String]) -> Vec<DiffLine> {
    let (n, m) = (before.len(), after.len());
    let mut common = vec![vec![0usize; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            common[i][j] = if before[i] == after[j] { common[i + 1][j + 1] + 1 } else { common[i + 1][j].max(common[i][j + 1]) };
        }
    }
    let (mut i, mut j, mut out) = (0, 0, Vec::with_capacity(n.max(m)));
    while i < n || j < m {
        if i < n && j < m && before[i] == after[j] {
            out.push(DiffLine::Same(before[i].clone()));
            (i, j) = (i + 1, j + 1);
        } else if i < n && (j == m || common[i + 1][j] >= common[i][j + 1]) {
            out.push(DiffLine::Removed(before[i].clone()));
            i += 1;
        } else {
            out.push(DiffLine::Added(after[j].clone()));
            j += 1;
        }
    }
    out
}

impl Notes {
    /// The notes a file or the settings field holds: a line each (a list mark or not), the headings and empty lines aside.
    pub fn parse(text: &str) -> Notes {
        let mut notes = Notes::default();
        for line in text.lines().filter(|l| !l.trim_start().starts_with('#')) {
            notes.add(line, &|_| false);
        }
        notes
    }

    /// The file's and the settings field's text: a list line each.
    pub fn text(&self) -> String {
        self.0.iter().map(|n| format!("- {n}\n")).collect()
    }

    pub fn list(&self) -> &[String] {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Keeps `text` (one kept already moves to the end), the oldest let go past [`MAX_NOTES`]; whether anything was kept.
    /// MC-448: the oldest of those `keep` does not hold go first.
    fn add(&mut self, text: &str, keep: &dyn Fn(&str) -> bool) -> bool {
        let Some(note) = clean(text) else { return false };
        let same = key(&note);
        self.0.retain(|n| key(n) != same);
        self.0.push(note);
        let mut over = self.0.len().saturating_sub(MAX_NOTES);
        let mut i = 0;
        while over > 0 && i < self.0.len() {
            if keep(&self.0[i]) {
                i += 1;
            } else {
                self.0.remove(i);
                over -= 1;
            }
        }
        self.0.drain(..over);
        true
    }

    /// Keeps each of `texts`; how many were kept.
    pub fn remember<S: AsRef<str>>(&mut self, texts: &[S]) -> usize {
        self.remember_keeping(texts, &|_| false)
    }

    /// MC-448: [`Notes::remember`], the notes `keep` holds let go last.
    pub fn remember_keeping<S: AsRef<str>>(&mut self, texts: &[S], keep: &dyn Fn(&str) -> bool) -> usize {
        texts.iter().take(MAX_NOTES_A_REPORT).filter(|t| self.add(t.as_ref(), keep)).count()
    }

    /// Drops each note that says exactly one of `texts` (case and spaces aside); how many went.
    pub fn forget<S: AsRef<str>>(&mut self, texts: &[S]) -> usize {
        let gone: Vec<String> = texts.iter().take(MAX_NOTES_A_REPORT).filter_map(|t| clean(t.as_ref())).map(|t| key(&t)).collect();
        let before = self.0.len();
        self.0.retain(|n| !gone.contains(&key(n)));
        before - self.0.len()
    }

    /// MC-184: the tidy draft: notes that say the same (by their letters and digits) kept once, as the newest of them, and a note
    /// whose words another, longer note holds whole left out for that one. Nothing is added or reworded; the order stays.
    pub fn tidy(&self) -> Notes {
        self.tidy_keeping(&|_| false)
    }

    /// MC-448: [`Notes::tidy`] that leaves every note `keep` holds as it is: one that says the same as a kept note goes instead.
    pub fn tidy_keeping(&self, keep: &dyn Fn(&str) -> bool) -> Notes {
        let mut once: Vec<(String, String)> = Vec::new();
        for note in &self.0 {
            let key = tidy_key(note);
            if !key.is_empty() {
                if !keep(note) && once.iter().any(|(k, n)| *k == key && keep(n)) {
                    continue;
                }
                once.retain(|(k, n)| *k != key || keep(n));
            }
            once.push((key, note.clone()));
        }
        let padded: Vec<String> = once.iter().map(|(k, _)| format!(" {k} ")).collect();
        let held = |i: usize| {
            let me = &padded[i];
            !me.trim().is_empty()
                && !keep(&once[i].1)
                && padded.iter().enumerate().any(|(j, other)| j != i && other.len() > me.len() && other.contains(me.as_str()))
        };
        Notes(once.iter().enumerate().filter(|(i, _)| !held(*i)).map(|(_, (_, note))| note.clone()).collect())
    }

    /// The list a new conversation is told: the newest notes within [`PROMPT_BYTES`], the oldest of them first; None without any.
    pub fn for_prompt(&self) -> Option<String> {
        self.for_prompt_keeping(&|_| false)
    }

    /// MC-448: [`Notes::told`] as the list a new conversation is told; None without any.
    pub fn for_prompt_keeping(&self, applied: &dyn Fn(&str) -> bool) -> Option<String> {
        let told = self.told(applied);
        (!told.is_empty()).then(|| told.iter().map(|n| format!("- {n}")).collect::<Vec<_>>().join("\n"))
    }

    /// MC-448: the notes a new conversation is told, whole (never cut): first the ones `applied` holds, in their order, within
    /// [`PROMPT_BYTES`]; then the newest others in the room left, the oldest of them first. The person's preview is this list.
    pub fn told(&self, applied: &dyn Fn(&str) -> bool) -> Vec<String> {
        let mut bytes = 0;
        let mut first: Vec<&String> = Vec::new();
        for note in self.0.iter().filter(|n| applied(n)) {
            if bytes + told_bytes(note) <= PROMPT_BYTES {
                bytes += told_bytes(note);
                first.push(note);
            }
        }
        let mut recent: Vec<&String> = Vec::new();
        for note in self.0.iter().rev().filter(|n| !applied(n)) {
            bytes += told_bytes(note);
            if bytes > PROMPT_BYTES {
                break;
            }
            recent.push(note);
        }
        recent.reverse();
        first.into_iter().chain(recent).cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_is_one_clean_line_without_secrets() {
        assert_eq!(clean("  -  the   build\n needs\tNode 22 ").as_deref(), Some("the build needs Node 22"));
        assert_eq!(clean(" \n- "), None);
        assert_eq!(clean("a\u{0}b").as_deref(), Some("a b"));
        let long = clean(&"가".repeat(NOTE_CHARS + 5)).unwrap();
        assert_eq!(long.chars().count(), NOTE_CHARS);
        assert!(long.ends_with('…'));
        let secret = clean("deploy with GITHUB_TOKEN=ghp_abcdefghijklmnopqrstuvwxyz0123456789").unwrap();
        assert!(!secret.contains("ghp_abcdefghijklmnopqrstuvwxyz0123456789"), "{secret}");
    }

    #[test]
    fn a_secret_on_a_later_line_or_in_a_sentence_is_not_kept() {
        for text in ["staging env:\nDB_PASSWORD=hunter2hunter2", "use DB_PASSWORD=hunter2hunter2 on staging"] {
            let note = clean(text).unwrap();
            assert!(!note.contains("hunter2") && note.contains("DB_PASSWORD="), "{note}");
        }
        let key = clean("the key\n-----BEGIN RSA PRIVATE KEY-----\nMIIEabc\ndef").unwrap();
        assert!(!key.contains("MIIE") && !key.contains("def"), "{key}");
        assert_eq!(clean("set x=1 and path=/tmp").as_deref(), Some("set x=1 and path=/tmp"));
    }

    #[test]
    fn notes_read_back_from_the_text_the_person_edits() {
        let notes = Notes::parse("# Notes\n\n- CI runs on main only\nPRs need a label\n* ci RUNS on main only\n");
        assert_eq!(notes.list(), ["PRs need a label", "ci RUNS on main only"], "one kept twice is its newest");
        assert_eq!(Notes::parse(&notes.text()), notes);
        assert_eq!(Notes::parse(""), Notes::default());
    }

    #[test]
    fn remembering_keeps_the_newest_and_forgetting_needs_the_whole_note() {
        let mut notes = Notes::default();
        assert_eq!(notes.remember(&["one", " ", "two"]), 2);
        assert_eq!(notes.forget(&["on"]), 0, "a part of a note drops nothing");
        assert_eq!(notes.forget(&[" - ONE "]), 1);
        assert_eq!(notes.list(), ["two"]);
        for n in 0..MAX_NOTES + 3 {
            notes.remember(&[format!("fact {n}")]);
        }
        assert_eq!(notes.list().len(), MAX_NOTES);
        assert_eq!(notes.list()[0], "fact 3", "the oldest go");
        let many: Vec<String> = (0..MAX_NOTES_A_REPORT + 4).map(|n| format!("more {n}")).collect();
        assert_eq!(notes.remember(&many), MAX_NOTES_A_REPORT);
    }

    #[test]
    fn a_new_conversation_is_told_the_newest_notes_within_the_limit() {
        assert_eq!(Notes::default().for_prompt(), None);
        assert_eq!(Notes::parse("a\nb").for_prompt().as_deref(), Some("- a\n- b"));
        let mut notes = Notes::default();
        for n in 0..MAX_NOTES {
            notes.remember(&[format!("{n:03} {}", "x".repeat(200))]);
        }
        let told = notes.for_prompt().unwrap();
        assert!(told.len() <= PROMPT_BYTES, "{}", told.len());
        assert!(told.contains("- 099 ") && !told.contains("- 000 "), "the newest are told");
        assert!(told.find("- 098 ").unwrap() < told.find("- 099 ").unwrap(), "in their order");
    }

    /// MC-184: USER.md is told trimmed, without secrets or what no one sees, within its limit.
    #[test]
    fn user_md_is_told_clean_and_within_its_limit() {
        assert_eq!(user_for_prompt(" \n\n "), None);
        assert_eq!(
            user_for_prompt("# Me\n\n  I review in Korean  \nTZ: Asia/Seoul\u{200b}\n").as_deref(),
            Some("# Me\nI review in Korean\nTZ: Asia/Seoul")
        );
        let secret = user_for_prompt("my key\nGITHUB_TOKEN=ghp_abcdefghijklmnopqrstuvwxyz0123456789").unwrap();
        assert!(!secret.contains("ghp_abcdef"), "{secret}");
        let long = user_for_prompt(&format!("{}\n{}", "가".repeat(USER_BYTES), "b".repeat(10))).unwrap();
        assert!(long.len() <= USER_BYTES && long.starts_with('가') && !long.contains('b'), "{}", long.len());
    }

    /// MC-184: the tidy keeps a note once (its newest), drops one another holds whole, and adds or rewords nothing.
    #[test]
    fn a_tidy_merges_the_same_notes_and_drops_ones_held_by_another() {
        let notes = Notes::parse("CI runs on main.\nPRs need a label\nci runs on MAIN\nNode 22\nThe build needs Node 22 and pnpm\n…\n");
        let tidy = notes.tidy();
        assert_eq!(tidy.list(), ["PRs need a label", "ci runs on MAIN", "The build needs Node 22 and pnpm", "…"]);
        assert!(tidy.list().iter().all(|n| notes.list().contains(n)), "nothing new");
        assert_eq!(tidy.tidy(), tidy, "a tidy of a tidy changes nothing");
        assert_eq!(Notes::parse("node\nnode 22").tidy().list(), ["node 22"], "word by word");
        assert_eq!(Notes::parse("no\nnode 22").tidy().list(), ["no", "node 22"], "not a part of a word");
    }

    #[test]
    fn the_diff_keeps_the_common_lines_in_order() {
        let lines = |t: &str| t.split(',').map(str::to_string).collect::<Vec<_>>();
        let d = diff(&lines("a,b,c,d"), &lines("a,c,e"));
        assert_eq!(
            d,
            [
                DiffLine::Same("a".into()),
                DiffLine::Removed("b".into()),
                DiffLine::Same("c".into()),
                DiffLine::Removed("d".into()),
                DiffLine::Added("e".into())
            ]
        );
        assert!(diff(&[], &[]).is_empty());
    }

    /// MC-448: the chosen notes are told first and whole however many newer notes there are; the told list is the preview.
    #[test]
    fn chosen_notes_are_told_first_and_never_crowded_out() {
        let mut notes = Notes::parse("결과는 세 줄로 요약하기 🙂\nold fact");
        for n in 0..32 {
            notes.remember(&[format!("{n:03} {}", "가".repeat(80))]);
        }
        let chosen = |n: &str| n.starts_with("결과는");
        let told = notes.told(&chosen);
        assert_eq!(told[0], "결과는 세 줄로 요약하기 🙂", "the chosen one first");
        assert!(!notes.told(&|_| false).iter().any(|n| chosen(n)), "without the choice the oldest is crowded out");
        assert!(told.iter().map(|n| told_bytes(n)).sum::<usize>() <= PROMPT_BYTES);
        assert!(told.iter().all(|n| notes.list().contains(n)), "whole notes only");
        let text = notes.for_prompt_keeping(&chosen).unwrap();
        assert_eq!(text, told.iter().map(|n| format!("- {n}")).collect::<Vec<_>>().join("\n"), "the preview is what is told");
        assert_eq!(notes.for_prompt_keeping(&|_| false), notes.for_prompt(), "nothing chosen is as before");
    }

    /// MC-448: past [`MAX_NOTES`] the chosen notes are let go last; a tidy leaves them as they are.
    #[test]
    fn chosen_notes_outlive_newer_notes_and_a_tidy() {
        let mut notes = Notes::parse("summarise in three lines\nfirst plain");
        let chosen = |n: &str| n == "summarise in three lines";
        for n in 0..MAX_NOTES + 5 {
            notes.remember_keeping(&[format!("fact {n}")], &chosen);
        }
        assert_eq!(notes.list().len(), MAX_NOTES);
        assert_eq!(notes.list()[0], "summarise in three lines");
        assert!(!notes.list().contains(&"first plain".to_string()));
        let notes = Notes::parse("summarise in three lines\nSummarise in three lines.\nthree lines\nsummarise in three lines please");
        let tidy = notes.tidy_keeping(&chosen);
        assert!(tidy.list().contains(&"summarise in three lines".to_string()), "{:?}", tidy.list());
        assert!(!tidy.list().contains(&"Summarise in three lines.".to_string()), "the same words as a chosen note go");
        assert!(!notes.tidy().list().contains(&"summarise in three lines".to_string()), "without the choice it is merged");
    }

    /// MC-184: a note as kept holds no secret any more, so a draft made of kept notes passes the check again.
    #[test]
    fn a_kept_note_passes_the_secret_check_again() {
        let kept = clean("deploy with DB_PASSWORD=hunter2hunter2 and Bearer eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.c2ln").unwrap();
        assert_eq!(secrets_in(&kept), 0, "{kept}");
        assert!(secrets_in("GITHUB_TOKEN=ghp_abcdefghijklmnopqrstuvwxyz0123456789") > 0);
    }
}
