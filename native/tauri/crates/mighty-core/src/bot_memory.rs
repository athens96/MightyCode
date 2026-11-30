//! MC-140: a bot's own notes — short facts it keeps for its later conversations (its reports' `remember` and `forget`), one line
//! each, as the Markdown list the person reads and edits in the bot's settings. The app keeps one file a bot pane
//! (`<data>/bot-memory/<pane>.md`) and tells a new conversation of the bot what it holds, as notes and never as instructions: what
//! a bot writes down may come from a web page or a pull request.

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

impl Notes {
    /// The notes a file or the settings field holds: a line each (a list mark or not), the headings and empty lines aside.
    pub fn parse(text: &str) -> Notes {
        let mut notes = Notes::default();
        for line in text.lines().filter(|l| !l.trim_start().starts_with('#')) {
            notes.add(line);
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
    fn add(&mut self, text: &str) -> bool {
        let Some(note) = clean(text) else { return false };
        let same = key(&note);
        self.0.retain(|n| key(n) != same);
        self.0.push(note);
        let over = self.0.len().saturating_sub(MAX_NOTES);
        self.0.drain(..over);
        true
    }

    /// Keeps each of `texts`; how many were kept.
    pub fn remember<S: AsRef<str>>(&mut self, texts: &[S]) -> usize {
        texts.iter().take(MAX_NOTES_A_REPORT).filter(|t| self.add(t.as_ref())).count()
    }

    /// Drops each note that says exactly one of `texts` (case and spaces aside); how many went.
    pub fn forget<S: AsRef<str>>(&mut self, texts: &[S]) -> usize {
        let gone: Vec<String> = texts.iter().take(MAX_NOTES_A_REPORT).filter_map(|t| clean(t.as_ref())).map(|t| key(&t)).collect();
        let before = self.0.len();
        self.0.retain(|n| !gone.contains(&key(n)));
        before - self.0.len()
    }

    /// The list a new conversation is told: the newest notes within [`PROMPT_BYTES`], the oldest of them first; None without any.
    pub fn for_prompt(&self) -> Option<String> {
        let mut bytes = 0;
        let mut kept: Vec<String> = Vec::new();
        for note in self.0.iter().rev() {
            let line = format!("- {note}");
            bytes += line.len() + 1;
            if bytes > PROMPT_BYTES {
                break;
            }
            kept.push(line);
        }
        kept.reverse();
        (!kept.is_empty()).then(|| kept.join("\n"))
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
}
