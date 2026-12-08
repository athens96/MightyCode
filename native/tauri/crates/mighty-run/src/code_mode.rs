//! MC-195: whether a launch of Claude Code uses Code Mode (experimental, Claude Code 2.1.323 and later), decided in one place.
//!
//! In Code Mode Claude writes JavaScript that makes several tool calls in one step, through one tool named `REPL`. One environment
//! variable ([`ENV`]) turns it on (`1`) or keeps it off (`0`, which wins over a `1` set anywhere else), a session has to start anew
//! for a change to take, and a session that ran in Code Mode is continued only with it on. So the app never edits the person's
//! `~/.claude/settings.json` (that would change every session outside the app too): each launch carries its own value.
//!
//! - A **headless** launch (an agent pane's run, a loop's, a bot's, a delegated child's, the one-shot reads) does not use it. These
//!   launches carry `0`, whatever the person's shell or settings say. (`claude --print` does have Code Mode, but only when the
//!   variable comes in `--settings`' `env`: 2.1.334 run with the variable in the process's environment lists the ordinary tools.)
//! - A **pane** launch (MC-204) is a headless one that starts a new session the person asked for in an agent pane on this computer
//!   (not a loop's, a bot's, a delegated child's, a scheduled one or an SSH workspace's: [`starts_pane_session`]). It uses Code Mode
//!   when the person chose it (실험실's switch, off until they turn it on) and the CLI the app found is not known to be too old, in
//!   `--settings` and in its environment as a continued launch does; otherwise it carries `0` as every headless launch does. The
//!   session it starts is then continued only in Code Mode (the continued launch below), so the switch decides a session's whole life.
//! - A **continued** launch (MC-196) is a headless one that continues a session that ran in Code Mode: Claude Code refuses to
//!   continue such a session with Code Mode off, so this run has it on, in `--settings` ([`crate::providers::arguments`]) and in
//!   its environment. Its stream names the calls Claude's code makes as an ordinary run names them (`Bash`, `Edit`, `Write`; `REPL`
//!   is not in the stream), and each still asks for approval by its own name, so the tool cards, the approval cards, the file
//!   changes and the sandbox reviewer read it as they read any run. [`recorded`] reads whether a session ran in Code Mode.
//!   MC-205: an SSH machine's records are over there, so its run's own script looks ([`crate::ssh::SshLaunch::continuing_script`]).
//! - A **terminal** launch (the person's own interactive `claude` in a terminal pane) uses it when the person chose it (MC-197:
//!   에이전트 창's switch, off until they turn it on), unless the CLI the app found is known to be too old. Otherwise the app leaves
//!   the variable alone: the person's own setting stands in their own shell. [`TerminalShell`] is a terminal pane's environment.
//!
//! docs/code-mode.md has the table, what was measured and what is still unknown.

use std::collections::BTreeMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use mighty_core::model::{RunSession, Workspace};
use mighty_platform::{BoxFuture, CliEnvironment, ShellEnvironment};

use crate::model::StartRunRequest;

/// The variable Claude Code reads.
pub const ENV: &str = "CLAUDE_CODE_EXPERIMENTAL_CODE_MODE";
/// The tool Claude's code runs through in a Code Mode session.
pub const TOOL: &str = "REPL";
/// The first Claude Code with Code Mode.
pub const MINIMUM_VERSION: (u64, u64, u64) = (2, 1, 323);

/// How Claude Code is started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Surface {
    /// `claude --print`: every Claude run the app itself starts.
    Headless,
    /// MC-196: a headless run that continues a session that ran in Code Mode.
    Continued,
    /// The person's interactive `claude` in a terminal pane.
    Terminal,
    /// MC-204: a headless run that starts a new session the person asked for in an agent pane on this computer.
    Pane,
}

/// Why a launch does not use Code Mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// The app's own runs do not use it: nobody chose it for them, and a session one of them made in Code Mode could be continued
    /// only in Code Mode ever after.
    Headless,
    /// The person did not choose it: an experimental feature is never on by itself.
    NotChosen,
    /// The CLI the app found is older than [`MINIMUM_VERSION`].
    VersionTooOld,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Use,
    Skip(Reason),
}

/// One launch of Claude Code, as far as Code Mode goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Launch<'a> {
    pub surface: Surface,
    /// The person's own choice for this launch.
    pub chosen: bool,
    /// The version text of the CLI the app found (`2.1.334 (Claude Code)`); None when it found none or has not looked yet. The
    /// terminal's own `PATH` may still have one, and a CLI without Code Mode ignores the variable, so an unknown version is no
    /// reason to skip.
    pub version: Option<&'a str>,
}

impl Launch<'_> {
    /// A run the app starts itself.
    pub fn headless() -> Launch<'static> {
        Launch { surface: Surface::Headless, chosen: false, version: None }
    }

    /// A run the app starts itself to continue a session that ran in Code Mode.
    pub fn continued() -> Launch<'static> {
        Launch { surface: Surface::Continued, chosen: false, version: None }
    }

    /// MC-204: a new session the person starts in an agent pane, with their choice and the version of the CLI the app found.
    pub fn pane(chosen: bool, version: Option<&str>) -> Launch<'_> {
        Launch { surface: Surface::Pane, chosen, version }
    }

    /// Whether this launch uses Code Mode, and why not.
    pub fn decide(&self) -> Decision {
        match self.surface {
            Surface::Headless => return Decision::Skip(Reason::Headless),
            // The session's own past decides: it is continued in Code Mode or not at all.
            Surface::Continued => return Decision::Use,
            Surface::Terminal | Surface::Pane => {}
        }
        if !self.chosen {
            return Decision::Skip(Reason::NotChosen);
        }
        match crate::providers::version_triple(self.version) {
            Some(version) if version < MINIMUM_VERSION => Decision::Skip(Reason::VersionTooOld),
            _ => Decision::Use,
        }
    }

    /// What the launch's environment carries: `1` to use Code Mode, `0` to keep it off whatever is set elsewhere, None to leave
    /// what the person set themselves. Only a terminal is the person's own shell: every launch the app makes itself (a pane's too,
    /// when it does not use Code Mode) carries `0`.
    pub fn value(&self) -> Option<&'static str> {
        match (self.decide(), self.surface) {
            (Decision::Use, _) => Some("1"),
            (Decision::Skip(_), Surface::Terminal) => None,
            (Decision::Skip(_), _) => Some("0"),
        }
    }

    /// Writes this launch's decision into its environment.
    pub fn apply(&self, environment: &mut BTreeMap<String, String>) -> Decision {
        if let Some(value) = self.value() {
            environment.insert(ENV.into(), value.into());
        }
        self.decide()
    }
}

/// MC-204: whether `request` starts a new Claude session the person asked for in agent pane `pane` of `workspace` on this computer:
/// the one launch 실험실's "에이전트 창의 새 세션을 코드 모드로 시작" is for. Never a run that continues or forks a session (its
/// record decides, MC-196), a shell pane's, another CLI's, a remote or SSH workspace's, a loop's or a bot's (`bot`, which a loop's pane
/// has too), a scheduled or triggered one (`unattended`), a delegated child's or a compare run's (`parent_session_id`,
/// `compare_member`), one taken back from the daemon (`adopted`), or the first run the app sends itself after a usage limit
/// (`app_handoff`: a continuation pane's handoff or the inline handoff).
pub fn starts_pane_session(request: &StartRunRequest, pane: &RunSession, workspace: &Workspace, app_handoff: bool) -> bool {
    request.provider == "claude"
        && request.kind == "claude"
        && pane.kind() == "claude"
        && request.resume_id.is_none()
        && !request.fork_session
        && !request.unattended
        && !request.adopted
        && workspace.remote.is_none()
        && workspace.ssh.is_none()
        && pane.bot.is_none()
        && pane.parent_session_id.is_none()
        && pane.compare_member.is_none()
        && !app_handoff
}

/// What Claude Code says (on its error stream, before it ends with 1) when it is asked to continue a Code Mode session with Code Mode
/// off: `Failed to resume session: This session was started in Code Mode (experimental), which is off in this run, so it can't be
/// resumed. To resume it, set CLAUDE_CODE_EXPERIMENTAL_CODE_MODE to 1 in the env block of --settings (the Agent SDK's settings
/// option).` (2.1.334), with `Also remove its off value from the environment or your settings.` after it when a `0` is set.
pub const REFUSAL: &str = "This session was started in Code Mode";

/// MC-200: whether `line` is Claude Code's refusal to continue a Code Mode session. A continued launch has Code Mode on, so this is
/// left for a `0` in the person's own Claude settings (an SSH machine's own, for its runs), which wins over the run's `1`, and for a
/// record the launch could not read.
pub fn refused(line: &str) -> bool {
    line.contains(REFUSAL)
}

/// Whether `line` is the refusal for Code Mode being off (a `0` set somewhere, or a run without the `1`): the one the app's words
/// (`run.error.codeModeResume`) explain. A refusal for another cause (Claude Code could not read the organization's settings, for one)
/// is left in Claude Code's own words.
pub fn refused_for_off_value(line: &str) -> bool {
    refused(line) && (line.contains("off value") || line.contains("is off in this run"))
}

/// The text a line of a session's record has when the session ran in Code Mode, as Claude Code writes it
/// (`{"type":"repl-mode","replMode":true,"sessionId":"…"}`). MC-205: what an SSH machine's own `grep` looks for, since its records
/// are not here for [`ran_in_code_mode`] to read. Inside a message's text the quotes would be escaped, so only the line itself has it.
pub const RECORD_LINE: &str = "\"type\":\"repl-mode\",\"replMode\":true";

/// How much of a session's record is read from each end for its Code Mode lines.
const RECORD_END_BYTES: u64 = 1024 * 1024;

/// MC-196: whether the record at `path` (Claude Code's JSONL of one session) is of a session that ran in Code Mode. Claude Code
/// writes `{"type":"repl-mode","replMode":true,…}` among the record's first lines and again as the session goes on; the last one read
/// stands. Read from the record's two ends (a record under twice [`RECORD_END_BYTES`] is read whole), so a long session costs no
/// more than a short one. A record that cannot be read is not a Code Mode session's: the run then starts as every other does, and
/// Claude Code says so itself if it was one.
pub fn ran_in_code_mode(path: &Path) -> bool {
    let Ok(mut file) = std::fs::File::open(path) else { return false };
    let length = file.metadata().map(|m| m.len()).unwrap_or(0);
    let mut ends: Vec<Vec<u8>> = Vec::new();
    let mut take = |file: &mut std::fs::File, from: u64, bytes: u64| {
        let mut end = Vec::new();
        if file.seek(SeekFrom::Start(from)).is_ok() && file.take(bytes).read_to_end(&mut end).is_ok() {
            ends.push(end);
        }
    };
    if length <= RECORD_END_BYTES * 2 {
        take(&mut file, 0, length);
    } else {
        take(&mut file, 0, RECORD_END_BYTES);
        take(&mut file, length - RECORD_END_BYTES, RECORD_END_BYTES);
    }
    let mut ran = false;
    for end in &ends {
        // A line cut by an end's edge is not JSON and is passed over.
        for line in end.split(|b| *b == b'\n') {
            if let Some(says) = record_line(line) {
                ran = says;
            }
        }
    }
    ran
}

/// What one line of a session's record says of Code Mode: `Some(true)` for Claude Code's `{"type":"repl-mode","replMode":true,…}`,
/// `Some(false)` for a `repl-mode` line that says otherwise, None for every other line (a line cut short is not JSON and is one).
/// MC-211: the list of sessions to continue reads a record's last lines with it.
pub fn record_line(line: &[u8]) -> Option<bool> {
    if !line.windows(11).any(|w| w == b"\"repl-mode\"") {
        return None;
    }
    let value = serde_json::from_slice::<serde_json::Value>(line).ok()?;
    (value.get("type").and_then(|t| t.as_str()) == Some("repl-mode")).then(|| value.get("replMode").and_then(|r| r.as_bool()) == Some(true))
}

/// MC-196: the records Claude Code keeps of `session` under `config` (`<config>/projects/<a folder's name>/<session>.jsonl`): the
/// folder is not asked for, so a session made in another folder (a worktree, a forked pane's source) is found too. None for an id
/// that could name another file.
pub fn records(config: &Path, session: &str) -> Vec<PathBuf> {
    if !mighty_core::wire::session_identifier(session) {
        return vec![];
    }
    let Ok(folders) = std::fs::read_dir(config.join("projects")) else { return vec![] };
    folders.flatten().map(|folder| folder.path().join(format!("{session}.jsonl"))).filter(|record| record.is_file()).collect()
}

/// MC-196: whether `session` is one Claude Code recorded on this computer as having run in Code Mode, for a run with `environment`
/// (its `CLAUDE_CONFIG_DIR` and home name Claude's folder).
pub fn recorded(environment: &BTreeMap<String, String>, session: &str) -> bool {
    let Some(home) = crate::claude_tasks::home_of(environment) else { return false };
    records(&crate::claude_tasks::config_folder(environment, &home), session).iter().any(|record| ran_in_code_mode(record))
}

/// What a terminal launch is now: the person's choice and the version of the Claude CLI the app found.
pub type TerminalChoice = Arc<dyn Fn() -> (bool, Option<String>) + Send + Sync>;

/// MC-197: the environment of a terminal pane's shell on this computer: the person's own, with Code Mode turned on when a terminal
/// launch uses it. Read as each shell starts, so the switch takes with the next terminal (a shell already running keeps what it
/// started with, as a Claude Code session does).
pub struct TerminalShell {
    inner: Arc<dyn ShellEnvironment>,
    choice: TerminalChoice,
}

impl TerminalShell {
    pub fn new(inner: Arc<dyn ShellEnvironment>, choice: TerminalChoice) -> TerminalShell {
        TerminalShell { inner, choice }
    }

    fn with(&self, mut environment: CliEnvironment) -> CliEnvironment {
        let (chosen, version) = (self.choice)();
        Launch { surface: Surface::Terminal, chosen, version: version.as_deref() }.apply(&mut environment.values);
        environment
    }
}

impl ShellEnvironment for TerminalShell {
    fn resolve(&self, workspace: Option<&Path>, force: bool) -> BoxFuture<'_, CliEnvironment> {
        let workspace = workspace.map(Path::to_path_buf);
        Box::pin(async move { self.with(self.inner.resolve(workspace.as_deref(), force).await) })
    }

    fn current(&self) -> CliEnvironment {
        self.with(self.inner.current())
    }

    fn invalidate(&self, workspace: Option<&Path>) {
        self.inner.invalidate(workspace);
    }
}
