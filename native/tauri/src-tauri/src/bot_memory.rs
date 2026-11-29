//! MC-140: where a bot's own notes ([`mighty_core::bot_memory`]) are kept: `<data>/bot-memory/<pane id>.md`, one file a bot pane, so
//! a bot keeps its notes when it is renamed and a later bot that takes its name starts without them. The bot changes them with its
//! report's `remember` and `forget` (bot_report.rs), the person in the bot's settings (bot.rs); a new conversation of the bot is told
//! them (mighty-run's bot.rs), and a `develop` it starts too (automation/fire.rs).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

use mighty_core::bot_memory::Notes;

use crate::host::Host;

/// The notes read or changed since the app started, by pane id.
static NOTES: LazyLock<Mutex<HashMap<String, Notes>>> = LazyLock::new(Default::default);

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The file of the bot on `pane`; None for an id that is no plain name.
fn path(data_dir: &Path, pane: &str) -> Option<PathBuf> {
    let plain = !pane.is_empty() && pane.len() <= 128 && pane.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'));
    plain.then(|| data_dir.join("bot-memory").join(format!("{pane}.md")))
}

fn load(data_dir: &Path, pane: &str) -> Notes {
    path(data_dir, pane).and_then(|p| std::fs::read_to_string(p).ok()).map(|text| Notes::parse(&text)).unwrap_or_default()
}

/// Writes the notes whole; an empty list takes the file away.
fn save(data_dir: &Path, pane: &str, notes: &Notes) -> std::io::Result<()> {
    let Some(path) = path(data_dir, pane) else { return Ok(()) };
    if notes.is_empty() {
        return match std::fs::remove_file(&path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        };
    }
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    mighty_core::automation::write_atomic(&path, notes.text().as_bytes())
}

/// Reads the pane's notes (from disk the first time). It takes no other lock: a run's start reads them under the run state's.
fn read<T>(host: &Host, pane: &str, look: impl FnOnce(&Notes) -> T) -> T {
    let mut all = lock(&NOTES);
    look(all.entry(pane.to_string()).or_insert_with(|| load(&host.data_dir, pane)))
}

/// Runs `edit` over the pane's notes and saves them when it changed them.
fn with_notes<T>(host: &Host, pane: &str, edit: impl FnOnce(&mut Notes) -> T) -> T {
    let writes = host.writes();
    let mut all = lock(&NOTES);
    let notes = all.entry(pane.to_string()).or_insert_with(|| load(&host.data_dir, pane));
    let before = notes.clone();
    let out = edit(notes);
    if *notes != before
        && writes
        && let Err(error) = save(&host.data_dir, pane, notes)
    {
        host.log.line(&format!("bot memory: not saved ({error})"));
    }
    out
}

/// The notes of the bot on `pane`.
pub fn notes(host: &Host, pane: &str) -> Notes {
    read(host, pane, Notes::clone)
}

/// What a new conversation of the bot on `pane` is told of its notes; None without any.
pub fn for_prompt(host: &Host, pane: &str) -> Option<String> {
    read(host, pane, Notes::for_prompt)
}

/// A report's `remember` and `forget`: the ones dropped first. How many were kept and dropped.
pub fn change(host: &Host, pane: &str, remember: &[String], forget: &[String]) -> (usize, usize) {
    with_notes(host, pane, |n| {
        let gone = n.forget(forget);
        (n.remember(remember), gone)
    })
}

/// The person's edit in the bot's settings: the notes are what the field says.
pub fn replace(host: &Host, pane: &str, text: &str) {
    with_notes(host, pane, |n| *n = Notes::parse(text));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bots_notes_are_one_file_a_pane_and_none_leaves_no_file() {
        let dir = std::env::temp_dir().join(format!("mighty-bot-memory-{}", uuid::Uuid::new_v4().simple()));
        let notes = Notes::parse("CI runs on main\nPRs need a label");
        save(&dir, "pane-1", &notes).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("bot-memory/pane-1.md")).unwrap(), "- CI runs on main\n- PRs need a label\n");
        assert_eq!(load(&dir, "pane-1"), notes);
        assert!(load(&dir, "pane-2").is_empty(), "another pane has its own");
        save(&dir, "pane-1", &Notes::default()).unwrap();
        assert!(!dir.join("bot-memory/pane-1.md").exists());
        save(&dir, "pane-1", &Notes::default()).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_id_that_is_no_plain_name_has_no_file() {
        let dir = Path::new("/data");
        for bad in ["", "../x", "a/b", "a\\b", "a.md", "C:x"] {
            assert_eq!(path(dir, bad), None, "{bad}");
        }
        assert_eq!(path(dir, "0f3a-b_c"), Some(dir.join("bot-memory").join("0f3a-b_c.md")));
    }
}
