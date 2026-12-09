//! A shell pane's status from its terminal (C# `ShellActivity.NextStatus`, ShellActivity.cs:29-34; Swift ShellActivity.swift):
//! idle at the prompt, running while a command occupies the terminal, completed once the shell exited, error when it could not
//! start. The reading itself is the platform's ([`mighty_platform::PtyControl::busy`]).

use mighty_core::model::RunSession;

/// The shell pane statuses its terminal sets (`DesktopService.SetShellStatus` takes no other).
pub const SHELL_STATUSES: [&str; 4] = ["idle", "running", "completed", "error"];

/// C# `DesktopService.SetShellStatus`'s change of one pane (DesktopService.cs:165-174): a shell pane takes `status` when it is one
/// of [`SHELL_STATUSES`] and not the one it has. The pane's next record and whether it is saved at once — only an exit or a failure
/// is (a restart reads running as idle, Swift StateStore.swift:201) — or None for no change. It is never a run event.
pub fn shell_status_change(pane: &RunSession, status: &str) -> Option<(RunSession, bool)> {
    if !SHELL_STATUSES.contains(&status) || pane.kind() != "shell" || pane.status() == status {
        return None;
    }
    let mut next = pane.clone();
    next.status = Some(status.to_string());
    Some((next, matches!(status, "completed" | "error")))
}

/// The status a shell pane moves to after a reading, or None to leave it: a pane that has completed or failed keeps that, a reading
/// that could not be taken (`busy` None) changes nothing, and only a different status is reported.
pub fn next_status(current: &str, busy: Option<bool>) -> Option<&'static str> {
    let running = busy?;
    if matches!(current, "completed" | "error") {
        return None;
    }
    let next = if running { "running" } else { "idle" };
    (next != current).then_some(next)
}

/// A reading of the shell's activity as the change of one pane (C# `ApplyShellActivity` through `SetShellStatus`): [`next_status`]
/// from the status `pane` has now, then [`shell_status_change`]. Made inside the state's update, so a pane that completed or failed
/// after the reading was taken keeps that.
pub fn activity_change(pane: &RunSession, busy: bool) -> Option<(RunSession, bool)> {
    next_status(pane.status(), Some(busy)).and_then(|next| shell_status_change(pane, next))
}

/// The longest window title read, in bytes: a longer one is dropped whole.
const TITLE_LIMIT: usize = 1024;

/// MC-296: whether the program holding a shell's terminal says, through its window title (OSC 0 or 2), that it waits for input.
/// Claude Code keeps its title as `✳ <topic>` while it waits and puts a turning glyph (`◐`, `◑` …) there while it works, so a pane
/// running `claude` reads idle between requests instead of running for as long as the program is open. A program that sets no
/// such title changes nothing: its pane runs while it holds the terminal, as before.
#[derive(Debug, Default, Clone)]
pub struct TitleWatch {
    state: TitleState,
    buffer: Vec<u8>,
    overflow: bool,
    waiting: bool,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum TitleState {
    #[default]
    Ground,
    Escape,
    Osc,
    OscEscape,
}

/// The mark Claude Code puts before its title while it waits for input.
const WAITING_MARK: char = '✳';

impl TitleWatch {
    /// Reads the terminal's output as it comes, a title split between two reads included.
    pub fn feed(&mut self, text: &str) {
        for &byte in text.as_bytes() {
            self.state = match (self.state, byte) {
                (TitleState::Ground, 0x1b) => TitleState::Escape,
                (TitleState::Ground, _) => TitleState::Ground,
                (TitleState::Escape, b']') => {
                    self.buffer.clear();
                    self.overflow = false;
                    TitleState::Osc
                }
                (TitleState::Escape, 0x1b) => TitleState::Escape,
                (TitleState::Escape, _) => TitleState::Ground,
                (TitleState::Osc, 0x07) => {
                    self.finish();
                    TitleState::Ground
                }
                (TitleState::Osc, 0x1b) => TitleState::OscEscape,
                (TitleState::Osc, 0x18 | 0x1a) => TitleState::Ground,
                (TitleState::Osc, _) => {
                    if self.buffer.len() < TITLE_LIMIT {
                        self.buffer.push(byte);
                    } else {
                        self.overflow = true;
                    }
                    TitleState::Osc
                }
                (TitleState::OscEscape, b'\\') => {
                    self.finish();
                    TitleState::Ground
                }
                (TitleState::OscEscape, b']') => {
                    self.buffer.clear();
                    self.overflow = false;
                    TitleState::Osc
                }
                (TitleState::OscEscape, 0x1b) => TitleState::Escape,
                (TitleState::OscEscape, _) => TitleState::Ground,
            };
        }
    }

    fn finish(&mut self) {
        let payload = std::mem::take(&mut self.buffer);
        if std::mem::take(&mut self.overflow) {
            return;
        }
        let text = String::from_utf8_lossy(&payload);
        if let Some(("0" | "2", title)) = text.split_once(';') {
            self.waiting = title.trim_start().starts_with(WAITING_MARK);
        }
    }

    /// Whether the last title said the program waits for input.
    pub fn waiting(&self) -> bool {
        self.waiting
    }

    /// The shell is back at its prompt (or a new shell started): what the last program's title said no longer holds.
    pub fn forget(&mut self) {
        self.waiting = false;
    }
}

/// A shell's activity reading with what its foreground program's title says (MC-296): a program that waits for input is no run,
/// and the shell at its prompt forgets the last program's title. None (no reading) stays None.
pub fn busy_with_title(busy: Option<bool>, title: &mut TitleWatch) -> Option<bool> {
    let busy = busy?;
    if !busy {
        title.forget();
    }
    Some(busy && !title.waiting())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claudes_title_says_when_it_waits() {
        let mut watch = TitleWatch::default();
        watch.feed("\x1b]0;Claude Code\x07");
        assert!(!watch.waiting(), "starting up");
        watch.feed("\x1b]0;✳ Claude Code\x07");
        assert!(watch.waiting(), "waits for the first request");
        watch.feed("\x1b]0;◐ Greeting reply\x07");
        assert!(!watch.waiting(), "works on it");
        watch.feed("text \x1b]2;✳ Greeting");
        watch.feed(" reply\x1b\\ more");
        assert!(watch.waiting(), "a title split between reads and ended by ST");
        watch.feed("\x1b]9;4;1;50\x07\x1b]7;file:///tmp\x07");
        assert!(watch.waiting(), "other OSC strings change nothing");
        watch.feed("\x1b]2;vim notes.md\x07");
        assert!(!watch.waiting(), "another program's title");
    }

    #[test]
    fn the_shell_at_its_prompt_forgets_the_title() {
        let mut watch = TitleWatch::default();
        watch.feed("\x1b]0;✳ Claude Code\x07");
        assert_eq!(busy_with_title(Some(true), &mut watch), Some(false), "claude waits: no run");
        assert_eq!(busy_with_title(None, &mut watch), None, "no reading stays none");
        assert!(watch.waiting(), "and forgets nothing");
        assert_eq!(busy_with_title(Some(false), &mut watch), Some(false), "back at the prompt");
        assert_eq!(busy_with_title(Some(true), &mut watch), Some(true), "the next command runs");
    }

    #[test]
    fn an_overlong_title_is_dropped() {
        let mut watch = TitleWatch::default();
        watch.feed(&format!("\x1b]0;✳ {}\x07", "x".repeat(TITLE_LIMIT)));
        assert!(!watch.waiting());
    }
}
