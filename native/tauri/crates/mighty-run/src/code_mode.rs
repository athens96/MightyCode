//! MC-195: whether a launch of Claude Code uses Code Mode (experimental, Claude Code 2.1.323 and later), decided in one place.
//!
//! In Code Mode Claude writes JavaScript that makes several tool calls in one step, through one tool named `REPL`. One environment
//! variable ([`ENV`]) turns it on (`1`) or keeps it off (`0`, which wins over a `1` set anywhere else), a session has to start anew
//! for a change to take, and a session that ran in Code Mode is continued only with it on. So the app never edits the person's
//! `~/.claude/settings.json` (that would change every session outside the app too): each launch carries its own value.
//!
//! - A **headless** launch (an agent pane's run, a loop's, a bot's, a delegated child's, the one-shot reads) never uses it: Claude
//!   Code opens Code Mode only in an interactive terminal session (2.1.334 run with `--print` and the variable set lists no `REPL`
//!   tool), and the tool cards, the approval cards, the file changes and the sandbox reviewer all read `Bash`, `Edit` and `Write`
//!   by name. These launches carry `0`, whatever the person's shell or settings say.
//! - A **terminal** launch (the person's own interactive `claude` in a terminal pane) uses it when the person chose it (MC-197:
//!   에이전트 창's switch, off until they turn it on), unless the CLI the app found is known to be too old. Otherwise the app leaves
//!   the variable alone: the person's own setting stands in their own shell. [`TerminalShell`] is a terminal pane's environment.
//!
//! docs/code-mode.md has the table and what is still unknown.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use mighty_platform::{BoxFuture, CliEnvironment, ShellEnvironment};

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
    /// The person's interactive `claude` in a terminal pane.
    Terminal,
}

/// Why a launch does not use Code Mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// The app's own runs are headless, where Code Mode does not open and the app could not read its `REPL` calls.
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

    /// Whether this launch uses Code Mode, and why not.
    pub fn decide(&self) -> Decision {
        if self.surface == Surface::Headless {
            return Decision::Skip(Reason::Headless);
        }
        if !self.chosen {
            return Decision::Skip(Reason::NotChosen);
        }
        match crate::providers::version_triple(self.version) {
            Some(version) if version < MINIMUM_VERSION => Decision::Skip(Reason::VersionTooOld),
            _ => Decision::Use,
        }
    }

    /// Writes this launch's decision into its environment.
    pub fn apply(&self, environment: &mut BTreeMap<String, String>) -> Decision {
        let decision = self.decide();
        if let Some(value) = decision.value() {
            environment.insert(ENV.into(), value.into());
        }
        decision
    }
}

impl Decision {
    /// What the launch's environment carries: `1` to use Code Mode, `0` to keep it off whatever is set elsewhere, None to leave
    /// what the person set themselves (a terminal is their own shell).
    pub fn value(self) -> Option<&'static str> {
        match self {
            Decision::Use => Some("1"),
            Decision::Skip(Reason::Headless) => Some("0"),
            Decision::Skip(_) => None,
        }
    }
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
