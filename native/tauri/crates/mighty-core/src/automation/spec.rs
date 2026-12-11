//! What a schedule or a trigger is (MC-32): its name, when or on what it fires, and what a fire does — a prompt sent by an agent
//! (and model) in a fresh pane, in its own worktree or not, or into an existing pane named for it (a heartbeat). The same shapes
//! come from `.mighty.yaml` (`schedules:`, `triggers:`) and from the app's settings, which keep them as JSON.
//!
//! MC-99: an action's kind (`do`): `ask` (the prompt, as before and by default), `develop` (a bot works in its own worktree, tests,
//! commits and opens a pull request), `run` (a bot runs exactly one named command or skill, `with.command`) or `emit` (another app
//! event, `with.event` and `with.data`); and a trigger's `policy` (`super::policy`). JSON and YAML without them read as before.

use serde::{Deserialize, Serialize};

use std::collections::BTreeMap;

use super::condition::{self, Condition, Op};
use super::folder_watch;
use super::mapping::{WebhookMap, WebhookPreset, valid_field_name};
use super::mcp_watch::{self, McpItem};
use super::policy::Policy;
use super::recurrence::Recurrence;
use super::steps::{self, Step, StepKind};
use super::web_watch::{self, WebMode};

/// The most schedules, and triggers, a workspace keeps (each source).
pub const MAX_SCHEDULES: usize = 32;
pub const MAX_TRIGGERS: usize = 32;
/// The longest prompt, name and shell check.
pub const MAX_PROMPT_CHARS: usize = 8_000;
pub const MAX_NAME_CHARS: usize = 80;
pub const MAX_COMMAND_CHARS: usize = 2_000;
/// A standing order's check runs at most this often, and at least once a day.
pub const MIN_EVERY_MINUTES: u32 = 5;
pub const MAX_EVERY_MINUTES: u32 = 1_440;
pub const DEFAULT_EVERY_MINUTES: u32 = 15;
/// How many times a day a standing order may wake its agent.
pub const DEFAULT_DAILY_CAP: u32 = 5;
pub const MAX_DAILY_CAP: u32 = 50;

fn yes() -> bool {
    true
}

fn is_false(value: &bool) -> bool {
    !*value
}

fn is_true(value: &bool) -> bool {
    *value
}

/// A fresh pane, or the next request of a named one.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FireMode {
    #[default]
    New,
    Heartbeat,
}

impl FireMode {
    pub fn name(self) -> &'static str {
        match self {
            FireMode::New => "new",
            FireMode::Heartbeat => "heartbeat",
        }
    }

    pub fn parse(text: &str) -> Option<FireMode> {
        match text.trim() {
            "new" => Some(FireMode::New),
            "heartbeat" => Some(FireMode::Heartbeat),
            _ => None,
        }
    }
}

/// What happens to the fires a closed app missed: none run, or the most recent one runs once.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CatchUp {
    Skip,
    #[default]
    Once,
}

impl CatchUp {
    pub fn name(self) -> &'static str {
        match self {
            CatchUp::Skip => "skip",
            CatchUp::Once => "once",
        }
    }

    pub fn parse(text: &str) -> Option<CatchUp> {
        match text.trim() {
            "skip" => Some(CatchUp::Skip),
            "once" => Some(CatchUp::Once),
            _ => None,
        }
    }
}

/// MC-99: the kind of thing a fire does (`do`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ActionKind {
    /// The prompt to a fresh pane or a bot (MC-32's own).
    #[default]
    Ask,
    /// A bot develops in a worktree of its own: tests, commits and, with `with.pr` (the default), a pull request.
    Develop,
    /// A bot runs exactly `with.command` (a slash command, a skill or a shell line) and reports how it went.
    Run,
    /// Another app event: `with.event` with `with.data`, as `mighty event emit` sends one.
    Emit,
}

impl ActionKind {
    pub const ALL: [ActionKind; 4] = [ActionKind::Ask, ActionKind::Develop, ActionKind::Run, ActionKind::Emit];

    pub fn name(self) -> &'static str {
        match self {
            ActionKind::Ask => "ask",
            ActionKind::Develop => "develop",
            ActionKind::Run => "run",
            ActionKind::Emit => "emit",
        }
    }

    pub fn parse(text: &str) -> Option<ActionKind> {
        ActionKind::ALL.into_iter().find(|k| k.name() == text.trim())
    }

    pub fn is_ask(&self) -> bool {
        *self == ActionKind::Ask
    }
}

/// The most `with.data` entries, and the longest value.
pub const MAX_WITH_DATA: usize = 32;

/// MC-99: what an action kind takes (`with`): `pr` and `merge` for `develop`, `command` for `run`, `event` and `data` for `emit`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct With {
    /// `develop`: open a pull request at the end (true when unset).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pr: Option<bool>,
    /// `develop`: merge that pull request once its checks pass (never when unset).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge: Option<bool>,
    /// `run`: the one command or skill (`/release {{task.version}}`, `python3 scripts/foo.py`), its `{{…}}` from the event.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// `emit`: the event's name (`release.asked`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event: Option<String>,
    /// `emit`: its data, each value's `{{…}}` from the event.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub data: BTreeMap<String, String>,
}

impl With {
    pub fn is_empty(&self) -> bool {
        *self == With::default()
    }

    /// `develop` opens a pull request unless `pr: false`.
    pub fn pr(&self) -> bool {
        self.pr.unwrap_or(true)
    }

    pub fn merge(&self) -> bool {
        self.merge == Some(true)
    }

    /// Why it does not fit `kind`: a key of another kind, a missing or bad command or event.
    pub fn validate(&self, kind: ActionKind) -> Result<(), String> {
        let wrong = |what: &str, owner: &str| Err(format!("with.{what} is for do: {owner}, not {}", kind.name()));
        if kind != ActionKind::Develop {
            if self.pr.is_some() {
                return wrong("pr", "develop");
            }
            if self.merge.is_some() {
                return wrong("merge", "develop");
            }
        }
        if kind != ActionKind::Run && self.command.is_some() {
            return wrong("command", "run");
        }
        if kind != ActionKind::Emit && (self.event.is_some() || !self.data.is_empty()) {
            return wrong(if self.event.is_some() { "event" } else { "data" }, "emit");
        }
        match kind {
            ActionKind::Develop if self.merge() && !self.pr() => {
                Err("with.merge merges the pull request develop opens: it needs pr".into())
            }
            ActionKind::Run => {
                let command = self.command.as_deref().map(str::trim).unwrap_or("");
                if command.is_empty() {
                    return Err("do: run names its command (with.command: /release {{task.version}})".into());
                }
                if command.chars().count() > MAX_COMMAND_CHARS || command.chars().any(char::is_control) {
                    return Err(format!("with.command is one line of at most {MAX_COMMAND_CHARS} characters"));
                }
                Ok(())
            }
            ActionKind::Emit => {
                let event = self.event.as_deref().map(str::trim).unwrap_or("");
                if !valid_event_name(event, false) {
                    return Err(format!(
                        "do: emit names its event (with.event): '{event}' is not one: lowercase letters, digits, . _ - (starting with a letter)"
                    ));
                }
                if self.data.len() > MAX_WITH_DATA {
                    return Err(format!("with.data has at most {MAX_WITH_DATA} entries"));
                }
                for (key, value) in &self.data {
                    if !valid_field_name(key) {
                        return Err(format!("'{key}' is not a with.data name: letters, digits, . _ -"));
                    }
                    if value.chars().count() > MAX_COMMAND_CHARS {
                        return Err(format!("with.data.{key} is longer than {MAX_COMMAND_CHARS} characters"));
                    }
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }
}

/// What a fire does.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Action {
    /// The request (MC-99: for `run` and `emit` only context, and may be empty).
    #[serde(default)]
    pub prompt: String,
    /// The provider (`claude`, `codex`, …); `claude` when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub worktree: bool,
    #[serde(default)]
    pub mode: FireMode,
    /// The pane a heartbeat wakes, by its title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pane: Option<String>,
    /// MC-99: what it does (`do`; `ask` when unset).
    #[serde(default, rename = "do", skip_serializing_if = "ActionKind::is_ask")]
    pub kind: ActionKind,
    /// MC-99: what that kind takes (`with`).
    #[serde(default, rename = "with", skip_serializing_if = "With::is_empty")]
    pub with: With,
    /// MC-187: a recipe of steps run in place of the one request (`super::steps`); none: the job runs as it always did.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<Step>,
}

/// `kind` as a job with `steps` really acts (see [`Action::effective_kind`]); a bot spec's trigger reads it too.
pub fn kind_of(kind: ActionKind, steps: &[Step]) -> ActionKind {
    if steps.is_empty() {
        return kind;
    }
    let has = |k: StepKind| steps.iter().any(|s| s.kind == k);
    if has(StepKind::Shell) {
        ActionKind::Run
    } else if has(StepKind::Develop) || has(StepKind::Loop) {
        ActionKind::Develop
    } else if steps.iter().all(|s| s.kind == StepKind::Emit) {
        ActionKind::Emit
    } else {
        ActionKind::Ask
    }
}

impl Action {
    /// MC-187: whether one of its steps is of `kind`.
    pub fn has_step(&self, kind: StepKind) -> bool {
        self.steps.iter().any(|s| s.kind == kind)
    }

    /// MC-187: what it really does. Without steps its `do`; with steps the gravest thing they do: a shell step is a `run` (the app
    /// runs the line itself), a develop or loop step a `develop`, an ask step an `ask`, and a recipe of only emits an `emit`.
    /// Approval, concurrency, the outsider rule and the sheet's warnings all read this, never `kind` alone (which is `ask` for a recipe).
    pub fn effective_kind(&self) -> ActionKind {
        kind_of(self.kind, &self.steps)
    }

    /// MC-99: whether it waits for the person unless its policy says otherwise: a `run` (also a recipe with a shell step), and a
    /// `develop` that merges.
    pub fn approval_by_default(&self) -> bool {
        match self.effective_kind() {
            ActionKind::Run => true,
            ActionKind::Develop => self.with.merge(),
            ActionKind::Ask | ActionKind::Emit => false,
        }
    }

    /// MC-99: what it does in a few words (`develop · PR`, `run /release {{task.version}}`, `emit release.asked`); empty for `ask`.
    pub fn words(&self) -> String {
        if !self.steps.is_empty() {
            return self.steps.iter().map(|s| s.kind.name()).collect::<Vec<_>>().join(" → ");
        }
        match self.kind {
            ActionKind::Ask => String::new(),
            ActionKind::Develop => {
                let mut words = vec!["develop"];
                if self.with.pr() {
                    words.push("PR");
                }
                if self.with.merge() {
                    words.push("merge");
                }
                words.join(" · ")
            }
            ActionKind::Run => format!("run {}", self.with.command.as_deref().unwrap_or("").trim()),
            ActionKind::Emit => format!("emit {}", self.with.event.as_deref().unwrap_or("").trim()),
        }
    }

    /// MC-64: the bot this action is sent to (a heartbeat to `@name`): the job is that bot's. Its handle, without the `@`.
    pub fn bot(&self) -> Option<String> {
        if self.mode != FireMode::Heartbeat {
            return None;
        }
        let pane = self.pane.as_deref()?.trim();
        pane.starts_with('@').then(|| crate::model::PaneBot::handle_of(pane)).flatten()
    }

    pub fn agent(&self) -> &str {
        self.agent.as_deref().filter(|a| !a.is_empty()).unwrap_or("claude")
    }

    pub fn validate(&self, providers: &[&str]) -> Result<(), String> {
        // MC-99: a run's command and an emit's event say what to do; their prompt is only context.
        if self.prompt.trim().is_empty() && self.steps.is_empty() && matches!(self.kind, ActionKind::Ask | ActionKind::Develop) {
            return Err("the prompt is empty".into());
        }
        self.with.validate(self.kind)?;
        steps::validate(&self.steps)?;
        // MC-187: a recipe is the job's whole request: another `do` would be dropped without a word, so it is refused.
        if !self.steps.is_empty() && self.kind != ActionKind::Ask {
            return Err(format!("a job with steps does not also `do: {}`: put it in a step", self.kind.name()));
        }
        if self.prompt.chars().count() > MAX_PROMPT_CHARS {
            return Err(format!("the prompt is longer than {MAX_PROMPT_CHARS} characters"));
        }
        if !providers.is_empty() && !providers.contains(&self.agent()) {
            return Err(format!("unknown agent '{}': use {}", self.agent(), providers.join(", ")));
        }
        if let Some(model) = &self.model
            && (model.chars().count() > 120 || model.chars().any(char::is_control))
        {
            return Err("the model name is not valid".into());
        }
        if self.mode == FireMode::Heartbeat && self.pane.as_deref().is_none_or(|p| p.trim().is_empty()) {
            return Err("a heartbeat names the pane it wakes (pane)".into());
        }
        if let Some(bot) = self.pane.as_deref().map(str::trim).filter(|p| p.starts_with('@'))
            && crate::model::PaneBot::handle_of(bot).is_none()
        {
            return Err(format!("'{bot}' is not a bot's name: @ and 1 to 32 letters or digits (-, _ and . between them)"));
        }
        Ok(())
    }
}

/// A schedule: a cron line or an RRULE, and what it does.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleSpec {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cron: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rrule: Option<String>,
    #[serde(default)]
    pub catch_up: CatchUp,
    /// MC-144: a shell command run first in the workspace folder; the schedule runs only when it exits 0 (it costs nothing else).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub precheck: Option<String>,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub enabled: bool,
    #[serde(flatten)]
    pub action: Action,
}

impl ScheduleSpec {
    /// The schedule's recurrence, or why it cannot run.
    pub fn validate(&self, providers: &[&str]) -> Result<Recurrence, String> {
        valid_name(&self.name)?;
        let recurrence = Recurrence::parse(self.cron.as_deref(), self.rrule.as_deref())?;
        self.action.validate(providers)?;
        if let Some(precheck) = &self.precheck
            && (precheck.trim().is_empty()
                || precheck.chars().count() > MAX_COMMAND_CHARS
                || precheck.chars().any(|c| c.is_control() && c != '\n')
                || super::outside::clean(precheck) != *precheck)
        {
            return Err(format!("precheck is a shell command of at most {MAX_COMMAND_CHARS} characters"));
        }
        // MC-99: a schedule has no policy, so nothing that waits for approval: a run and a merging develop are a trigger's.
        // MC-187: a recipe's shell step is no `run` here. Like `precheck`, its line is fixed text the person approved on the sheet
        // (and the content hash covers it), and a schedule has no outside event to feed it; only `do: run` itself is refused.
        let waits = match self.action.kind {
            ActionKind::Run => true,
            ActionKind::Develop => self.action.with.merge(),
            ActionKind::Ask | ActionKind::Emit => false,
        };
        if waits {
            return Err(format!("a schedule cannot {} on its own (it would need approval): use a trigger", self.action.words()));
        }
        Ok(recurrence)
    }

    /// The cron line or RRULE as written.
    pub fn when(&self) -> &str {
        self.cron.as_deref().filter(|c| !c.trim().is_empty()).or(self.rrule.as_deref()).unwrap_or("")
    }
}

/// A GitHub event a trigger follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GitHubEvent {
    PrOpened,
    ReviewRequested,
    CiFailed,
    /// MC-66: a release published, a pull request merged, an issue opened.
    ReleasePublished,
    PrMerged,
    IssueOpened,
}

impl GitHubEvent {
    pub const ALL: [GitHubEvent; 6] = [
        GitHubEvent::PrOpened,
        GitHubEvent::ReviewRequested,
        GitHubEvent::CiFailed,
        GitHubEvent::ReleasePublished,
        GitHubEvent::PrMerged,
        GitHubEvent::IssueOpened,
    ];

    pub fn name(self) -> &'static str {
        match self {
            GitHubEvent::PrOpened => "pr_opened",
            GitHubEvent::ReviewRequested => "review_requested",
            GitHubEvent::CiFailed => "ci_failed",
            GitHubEvent::ReleasePublished => "release_published",
            GitHubEvent::PrMerged => "pr_merged",
            GitHubEvent::IssueOpened => "issue_opened",
        }
    }

    pub fn parse(text: &str) -> Option<GitHubEvent> {
        GitHubEvent::ALL.into_iter().find(|e| e.name() == text.trim())
    }

    /// MC-97: its event type (`github.pr.opened`).
    pub fn kind(self) -> &'static str {
        match self {
            GitHubEvent::PrOpened => "github.pr.opened",
            GitHubEvent::ReviewRequested => "github.pr.review_requested",
            GitHubEvent::CiFailed => "github.ci.failed",
            GitHubEvent::ReleasePublished => "github.release.published",
            GitHubEvent::PrMerged => "github.pr.merged",
            GitHubEvent::IssueOpened => "github.issue.opened",
        }
    }
}

/// MC-66: which GitHub events a trigger took: by author (`!name` for all but that one), base branch and label. MC-97: only read from
/// settings and specs saved before `where`, and made conditions there ([`GitHubFilter::conditions`]). MC-98: an event without an
/// author or a base passed the old filter, so those two conditions are `ifPresent`; a label always had to be there.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHubFilter {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

impl GitHubFilter {
    /// MC-97: the filter as `where` conditions: `author` (`not_eq` for `!name`), `base` (`eq`) and `labels` (`has`); MC-98: the
    /// author's and the base's `ifPresent`.
    pub fn conditions(&self) -> Vec<Condition> {
        let text = |value: &Option<String>| value.as_deref().map(str::trim).filter(|v| !v.is_empty()).map(str::to_string);
        let mut out = vec![];
        if let Some(author) = text(&self.author) {
            out.push(
                match author.strip_prefix('!') {
                    Some(not) => Condition::new("author", Op::NotEq, not),
                    None => Condition::new("author", Op::Eq, &author),
                }
                .if_present(),
            );
        }
        if let Some(base) = text(&self.base) {
            out.push(Condition::new("base", Op::Eq, &base).if_present());
        }
        if let Some(label) = text(&self.label) {
            out.push(Condition::new("labels", Op::Has, &label));
        }
        out
    }
}

/// MC-66: how a bot's request ended, for a chain trigger.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BotOutcome {
    Done,
    Failed,
}

impl BotOutcome {
    pub fn name(self) -> &'static str {
        match self {
            BotOutcome::Done => "done",
            BotOutcome::Failed => "failed",
        }
    }

    pub fn parse(text: &str) -> Option<BotOutcome> {
        match text.trim() {
            "done" => Some(BotOutcome::Done),
            "failed" => Some(BotOutcome::Failed),
            _ => None,
        }
    }
}

/// MC-66: an event's name as `mighty event emit` sends it: 1 to 64 of lowercase letters, digits, `.`, `_`, `-`, starting with a
/// letter; a trigger may end it with `*` for any name so begun (`release.*`).
pub fn valid_event_name(name: &str, pattern: bool) -> bool {
    let name = if pattern { name.strip_suffix('*').unwrap_or(name) } else { name };
    let ok = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-');
    (pattern && name.is_empty()) || (name.len() <= 64 && name.starts_with(|c: char| c.is_ascii_lowercase()) && name.chars().all(ok))
}

/// MC-66: whether the event `name` is one the trigger's `pattern` takes (`release.done`, or `release.*`).
pub fn event_matches(pattern: &str, name: &str) -> bool {
    match pattern.strip_suffix('*') {
        Some(prefix) => name.starts_with(prefix),
        None => pattern == name,
    }
}

/// What a trigger listens to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum TriggerSource {
    /// The workspace's GitHub repository (MC-64: or `repo`, `owner/name`, for a bot of no repository), watched through `gh api`.
    #[serde(rename_all = "camelCase")]
    Github {
        events: Vec<GitHubEvent>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        repo: Option<String>,
    },
    /// Linear issues (the workspace's MC-31 tracker) entering one of these states.
    #[serde(rename_all = "camelCase")]
    Linear { states: Vec<String> },
    /// A signed POST to the local listener. MC-98: its JSON body read into the event by a preset (`generic`, `github`,
    /// `mightywork`) and a `map` of its own over it.
    #[serde(rename_all = "camelCase")]
    Webhook {
        #[serde(default, skip_serializing_if = "WebhookPreset::is_generic")]
        preset: WebhookPreset,
        #[serde(default, skip_serializing_if = "WebhookMap::is_empty")]
        map: Box<WebhookMap>,
    },
    /// A shell check run every few minutes; its agent wakes when the output changes, at most `daily_cap` times a day.
    #[serde(rename_all = "camelCase")]
    Standing { command: String, every_minutes: u32, daily_cap: u32 },
    /// MC-66: an event `mighty event emit` sends on this computer (`release.done`; `release.*` for any so begun).
    Event { name: String },
    /// MC-66: another bot's request ending (`@name`, or `@*` for any bot but the one it wakes).
    Bot { bot: String, on: Vec<BotOutcome> },
    /// MC-98: a tool of one of the person's MCP servers called every `everyMinutes` (2 to 1440, 5 by default) with `args`; the items
    /// of its result compared with the last look's (`mcp_watch`). `preset` names the preset the form filled it from.
    #[serde(rename_all = "camelCase")]
    Mcp {
        server: String,
        tool: String,
        #[serde(default, skip_serializing_if = "serde_json::Value::is_null")]
        args: serde_json::Value,
        #[serde(default = "default_mcp_minutes")]
        every_minutes: u32,
        #[serde(default)]
        item: Box<McpItem>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        preset: Option<String>,
        /// MC-99: a tool that does not look read-only may be called on every look only when this says so.
        #[serde(default, skip_serializing_if = "is_false")]
        allow_write: bool,
    },
    /// MC-178: a local folder watched for added or changed files (drop-zone automation).
    #[serde(rename_all = "camelCase")]
    Folder {
        /// Target folder path (optional/empty: the bot folder's or workspace's `inbox/`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        path: Option<String>,
        /// Extension or glob filters (e.g. `["*.pdf", "*.png", "*.md"]`); empty watches all non-ignored files.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        patterns: Vec<String>,
        /// Debounce window in seconds waiting for file writes/copies to finish (1..=60, default 4).
        #[serde(default = "default_folder_debounce_secs")]
        debounce_secs: u32,
        /// Whether to watch subdirectories recursively (default false).
        #[serde(default, skip_serializing_if = "is_false")]
        recursive: bool,
    },
    /// MC-178: a web page or RSS/Atom feed checked periodically without shell commands.
    #[serde(rename_all = "camelCase")]
    Web {
        /// `http://` or `https://` URL (private/loopback/internal addresses blocked).
        url: String,
        /// `auto` (detect RSS/Atom vs HTML page), `page`, or `feed`.
        #[serde(default, skip_serializing_if = "WebMode::is_auto")]
        mode: WebMode,
        /// Check interval in minutes (15..=1440, default 60).
        #[serde(default = "default_web_minutes")]
        every_minutes: u32,
        /// Optional CSS selector to narrow an HTML page (e.g. `main`, `#notices`, `.post-list`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        selector: Option<String>,
        /// Optional case-insensitive keywords (when non-empty, fires only when at least one matches).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        keywords: Vec<String>,
    },
}

fn default_mcp_minutes() -> u32 {
    mcp_watch::DEFAULT_MCP_MINUTES
}

fn default_folder_debounce_secs() -> u32 {
    folder_watch::DEFAULT_DEBOUNCE_SECS
}

fn default_web_minutes() -> u32 {
    web_watch::DEFAULT_WEB_MINUTES
}

impl TriggerSource {
    pub fn kind(&self) -> &'static str {
        match self {
            TriggerSource::Github { .. } => "github",
            TriggerSource::Linear { .. } => "linear",
            TriggerSource::Webhook { .. } => "webhook",
            TriggerSource::Standing { .. } => "standing",
            TriggerSource::Event { .. } => "event",
            TriggerSource::Bot { .. } => "bot",
            TriggerSource::Mcp { .. } => "mcp",
            TriggerSource::Folder { .. } => "folder",
            TriggerSource::Web { .. } => "web",
        }
    }

    /// A webhook with the generic preset and no map (MC-32's own).
    pub fn webhook() -> TriggerSource {
        TriggerSource::Webhook { preset: WebhookPreset::Generic, map: Box::default() }
    }

    pub fn is_webhook(&self) -> bool {
        matches!(self, TriggerSource::Webhook { .. })
    }

    /// Whether the app has to look for it now and then (GitHub, Linear, a standing order, MC-98's MCP tool); a webhook, an event and
    /// a bot chain only listen.
    pub fn polled(&self) -> bool {
        !matches!(self, TriggerSource::Webhook { .. } | TriggerSource::Event { .. } | TriggerSource::Bot { .. })
    }
}

/// A trigger: what it listens to, which of its events it takes, and what it does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "TriggerSpecRead")]
pub struct TriggerSpec {
    pub name: String,
    pub on: TriggerSource,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub enabled: bool,
    /// MC-97: the conditions every event must pass to fire it (none: every event).
    #[serde(default, rename = "where", skip_serializing_if = "Vec::is_empty")]
    pub conditions: Vec<Condition>,
    #[serde(flatten)]
    pub action: Action,
    /// MC-99: approval, once per subject, concurrency, cooldown and a daily cap.
    #[serde(default, skip_serializing_if = "Policy::is_empty")]
    pub policy: Policy,
}

/// MC-97: a trigger's `on` as read: the source, and the `filter` a GitHub source carried before `where`.
#[derive(Debug, Clone, Deserialize)]
pub struct SourceRead {
    #[serde(default)]
    filter: GitHubFilter,
    #[serde(flatten)]
    source: TriggerSource,
}

impl SourceRead {
    /// The source and `conditions` with the old filter's conditions first (a GitHub source's only).
    pub fn with(self, conditions: Vec<Condition>) -> (TriggerSource, Vec<Condition>) {
        let mut all = match &self.source {
            TriggerSource::Github { .. } => self.filter.conditions(),
            _ => vec![],
        };
        all.extend(conditions);
        (self.source, all)
    }
}

/// MC-97: a trigger as read from settings: an old `on.filter` becomes its `where` conditions.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TriggerSpecRead {
    name: String,
    on: SourceRead,
    #[serde(default = "yes")]
    enabled: bool,
    #[serde(default, rename = "where")]
    conditions: Vec<Condition>,
    #[serde(flatten)]
    action: Action,
    #[serde(default)]
    policy: Policy,
}

impl From<TriggerSpecRead> for TriggerSpec {
    fn from(read: TriggerSpecRead) -> TriggerSpec {
        let (on, conditions) = read.on.with(read.conditions);
        TriggerSpec { name: read.name, on, enabled: read.enabled, conditions, action: read.action, policy: read.policy }
    }
}

impl TriggerSpec {
    pub fn validate(&self, providers: &[&str]) -> Result<(), String> {
        valid_name(&self.name)?;
        match &self.on {
            TriggerSource::Github { events, .. } if events.is_empty() => return Err("name at least one GitHub event".into()),
            TriggerSource::Github { repo: Some(repo), .. } if !valid_repo(repo) => {
                return Err(format!("'{repo}' is not a GitHub repository: owner/name"));
            }
            TriggerSource::Event { name } if !valid_event_name(name.trim(), true) => {
                return Err(format!("'{name}' is not an event name: lowercase letters, digits, . _ - (a * at the end for any so begun)"));
            }
            TriggerSource::Bot { on, .. } if on.is_empty() => return Err("name done, failed or both".into()),
            TriggerSource::Bot { bot, .. }
                if bot.trim() != "@*" && crate::model::PaneBot::handle_of(bot.trim().trim_start_matches('@')).is_none() =>
            {
                return Err(format!("'{bot}' is not a bot's name (@name, or @* for any)"));
            }
            TriggerSource::Linear { states } if states.iter().all(|s| s.trim().is_empty()) => {
                return Err("name at least one Linear state".into());
            }
            TriggerSource::Standing { command, every_minutes, daily_cap } => {
                if command.trim().is_empty() || command.chars().count() > MAX_COMMAND_CHARS {
                    return Err("the check command is empty or too long".into());
                }
                if !(MIN_EVERY_MINUTES..=MAX_EVERY_MINUTES).contains(every_minutes) {
                    return Err(format!("everyMinutes runs from {MIN_EVERY_MINUTES} to {MAX_EVERY_MINUTES}"));
                }
                if !(1..=MAX_DAILY_CAP).contains(daily_cap) {
                    return Err(format!("dailyCap runs from 1 to {MAX_DAILY_CAP}"));
                }
            }
            TriggerSource::Webhook { map, .. } => map.validate()?,
            TriggerSource::Mcp { server, tool, args, every_minutes, item, preset, allow_write } => {
                mcp_watch::validate_call(server, tool, args)?;
                // MC-99: polling reads; a tool that may write is called only when allowWrite says so.
                mcp_watch::read_only(tool, *allow_write, None)?;
                if !(mcp_watch::MIN_MCP_MINUTES..=mcp_watch::MAX_MCP_MINUTES).contains(every_minutes) {
                    return Err(format!(
                        "everyMinutes of an MCP source runs from {} to {}",
                        mcp_watch::MIN_MCP_MINUTES,
                        mcp_watch::MAX_MCP_MINUTES
                    ));
                }
                item.validate()?;
                if preset.as_deref().is_some_and(|p| p.chars().count() > 40 || p.chars().any(char::is_control)) {
                    return Err("the preset's name is not valid".into());
                }
            }
            TriggerSource::Folder { path, patterns, debounce_secs, .. } => {
                folder_watch::validate(path.as_deref(), patterns, *debounce_secs)?;
            }
            TriggerSource::Web { url, every_minutes, selector, keywords, .. } => {
                web_watch::validate(url, *every_minutes, selector.as_deref(), keywords)?;
            }
            _ => {}
        }
        condition::validate_all(&self.conditions)?;
        self.policy.validate()?;
        self.action.validate(providers)
    }
}

/// MC-64: a GitHub repository as `owner/name`: letters, digits, `-`, `_` and `.` on each side, nothing else.
pub fn valid_repo(repo: &str) -> bool {
    let part = |p: &str| {
        !p.is_empty()
            && p.len() <= 100
            && p.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
            && p != "."
            && p != ".."
    };
    matches!(repo.split('/').collect::<Vec<_>>().as_slice(), [owner, name] if part(owner) && part(name))
}

/// A schedule's or trigger's name: 1 to 80 characters, no control or invisible formatting character, no slash.
pub fn valid_name(name: &str) -> Result<(), String> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed != name || name.chars().count() > MAX_NAME_CHARS {
        return Err(format!("'{name}' is not a valid name"));
    }
    if name.chars().any(|c| {
        c.is_control()
            || c == '/'
            || c == '\\'
            || matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}')
    }) {
        return Err(format!("'{name}' is not a valid name"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROVIDERS: [&str; 2] = ["claude", "codex"];

    fn schedule() -> ScheduleSpec {
        ScheduleSpec {
            name: "deps".into(),
            cron: Some("0 9 * * *".into()),
            enabled: true,
            action: Action { prompt: "check deps".into(), worktree: true, ..Action::default() },
            ..ScheduleSpec::default()
        }
    }

    #[test]
    fn a_schedule_may_run_a_shell_step_but_not_a_run() {
        // A shell step is fixed text the person approved on the sheet (as a precheck is), with no outside event to feed it.
        let mut recipe = schedule();
        recipe.action.steps = vec![Step { id: "c".into(), kind: StepKind::Shell, run: Some("npm test".into()), ..Step::default() }];
        assert_eq!(recipe.action.effective_kind(), ActionKind::Run);
        assert!(recipe.validate(&PROVIDERS).is_ok());
        let mut run = schedule();
        run.action.kind = ActionKind::Run;
        run.action.with.command = Some("/release".into());
        assert!(run.validate(&PROVIDERS).unwrap_err().contains("on its own"));
    }

    #[test]
    fn steps_and_another_do_are_refused_together() {
        let mut both = schedule();
        both.action.steps = vec![Step { id: "c".into(), kind: StepKind::Shell, run: Some("npm test".into()), ..Step::default() }];
        both.action.kind = ActionKind::Develop;
        assert!(both.validate(&PROVIDERS).unwrap_err().contains("does not also"));
    }

    #[test]
    fn schedules_check_their_fields() {
        assert!(schedule().validate(&PROVIDERS).is_ok());
        let mut bad = schedule();
        bad.action.prompt = "  ".into();
        assert!(bad.validate(&PROVIDERS).is_err());
        let mut bad = schedule();
        bad.action.agent = Some("nope".into());
        assert!(bad.validate(&PROVIDERS).unwrap_err().contains("unknown agent"));
        let mut bad = schedule();
        bad.action.mode = FireMode::Heartbeat;
        assert!(bad.validate(&PROVIDERS).unwrap_err().contains("heartbeat"));
        bad.action.pane = Some("야간 점검".into());
        assert!(bad.validate(&PROVIDERS).is_ok());
        let mut bad = schedule();
        bad.name = "a/b".into();
        assert!(bad.validate(&PROVIDERS).is_err());
        let mut bad = schedule();
        bad.rrule = Some("FREQ=DAILY".into());
        assert!(bad.validate(&PROVIDERS).is_err(), "cron and rrule both");
    }

    #[test]
    fn specs_keep_their_json_shape() {
        let value = serde_json::to_value(schedule()).unwrap();
        assert_eq!(
            value,
            serde_json::json!({"name": "deps", "cron": "0 9 * * *", "catchUp": "once", "prompt": "check deps", "worktree": true, "mode": "new"})
        );
        let back: ScheduleSpec = serde_json::from_value(value).unwrap();
        assert_eq!(back, schedule());
        let trigger = TriggerSpec {
            name: "ci".into(),
            on: TriggerSource::Standing { command: "make check".into(), every_minutes: 15, daily_cap: 3 },
            enabled: false,
            conditions: vec![],
            action: Action { prompt: "fix it".into(), ..Action::default() },
            policy: Policy::default(),
        };
        let value = serde_json::to_value(&trigger).unwrap();
        assert_eq!(value["on"], serde_json::json!({"type": "standing", "command": "make check", "everyMinutes": 15, "dailyCap": 3}));
        assert_eq!(value["enabled"], false);
        assert_eq!(serde_json::from_value::<TriggerSpec>(value).unwrap(), trigger);
        let github: TriggerSpec =
            serde_json::from_str(r#"{"name":"g","on":{"type":"github","events":["ci_failed"]},"prompt":"p"}"#).unwrap();
        assert_eq!(github.on, TriggerSource::Github { events: vec![GitHubEvent::CiFailed], repo: None });
        assert!(github.enabled && github.validate(&PROVIDERS).is_ok());
    }

    #[test]
    fn triggers_check_their_sources() {
        let mut trigger = TriggerSpec {
            name: "s".into(),
            on: TriggerSource::Standing { command: "true".into(), every_minutes: 1, daily_cap: 3 },
            enabled: true,
            conditions: vec![],
            action: Action { prompt: "p".into(), ..Action::default() },
            policy: Policy::default(),
        };
        assert!(trigger.validate(&PROVIDERS).unwrap_err().contains("everyMinutes"));
        trigger.on = TriggerSource::Standing { command: "true".into(), every_minutes: 5, daily_cap: 0 };
        assert!(trigger.validate(&PROVIDERS).unwrap_err().contains("dailyCap"));
        trigger.on = TriggerSource::Github { events: vec![], repo: None };
        assert!(trigger.validate(&PROVIDERS).is_err());
        trigger.on = TriggerSource::Linear { states: vec!["Ready".into()] };
        assert!(trigger.validate(&PROVIDERS).is_ok());
        assert!(TriggerSource::webhook().kind() == "webhook" && !TriggerSource::webhook().polled());
    }

    /// MC-97: a trigger saved with a GitHub `filter` reads back with the same `where`, and writes `where` only; a `where` is checked.
    #[test]
    fn an_old_filter_is_read_as_where_and_where_is_written() {
        let old: TriggerSpec = serde_json::from_str(
            r#"{"name":"g","on":{"type":"github","events":["pr_opened"],"filter":{"author":"!dependabot[bot]","label":"bot"}},
                "where":[{"field":"base","op":"eq","value":"main"}],"prompt":"p"}"#,
        )
        .unwrap();
        assert_eq!(old.on, TriggerSource::Github { events: vec![GitHubEvent::PrOpened], repo: None });
        assert_eq!(
            old.conditions,
            vec![
                Condition::new("author", Op::NotEq, "dependabot[bot]").if_present(),
                Condition::new("labels", Op::Has, "bot"),
                Condition::new("base", Op::Eq, "main")
            ]
        );
        let value = serde_json::to_value(&old).unwrap();
        assert!(value["on"].get("filter").is_none());
        assert_eq!(
            value["where"][0],
            serde_json::json!({"field": "author", "op": "not_eq", "value": "dependabot[bot]", "ifPresent": true})
        );
        assert_eq!(serde_json::from_value::<TriggerSpec>(value).unwrap(), old, "it reads what it writes");
        let compact: TriggerSpec = serde_json::from_str(
            r#"{"name":"w","on":{"type":"webhook"},"where":[{"data.env":"prod"},{"labels":{"has":"x"}}],"prompt":"p"}"#,
        )
        .unwrap();
        assert_eq!(compact.conditions, vec![Condition::new("data.env", Op::Eq, "prod"), Condition::new("labels", Op::Has, "x")]);
        assert!(compact.validate(&PROVIDERS).is_ok());
        let mut bad = compact.clone();
        bad.conditions = vec![Condition::new("a", Op::Matches, "(")];
        assert!(bad.validate(&PROVIDERS).unwrap_err().contains("regular expression"));
        assert!(
            serde_json::from_str::<TriggerSpec>(
                r#"{"name":"w","on":{"type":"webhook"},"where":[{"field":"a","op":"near","value":"x"}],"prompt":"p"}"#
            )
            .is_err()
        );
        assert_eq!(GitHubEvent::ALL.map(GitHubEvent::kind)[2], "github.ci.failed");
    }

    /// MC-64: a heartbeat to `@name` is that bot's job; a GitHub trigger may name its repository, `owner/name` only.
    #[test]
    fn a_job_sent_to_a_bot_is_its_own_and_a_repository_is_owner_slash_name() {
        let to = |mode: FireMode, pane: &str| Action { prompt: "p".into(), mode, pane: Some(pane.into()), ..Action::default() };
        assert_eq!(to(FireMode::Heartbeat, " @콩이 ").bot().as_deref(), Some("콩이"));
        assert_eq!(to(FireMode::Heartbeat, "야간 점검").bot(), None, "a pane by its title");
        assert_eq!(to(FireMode::New, "@콩이").bot(), None, "a fresh pane");
        for good in ["athens96/MightyCode", "a-b/c.d_e"] {
            assert!(valid_repo(good), "{good}");
        }
        for bad in ["MightyCode", "a/b/c", "/b", "a/", "a b/c", "a/..", "https://github.com/a/b"] {
            assert!(!valid_repo(bad), "{bad}");
        }
        let trigger = TriggerSpec {
            name: "pr".into(),
            on: TriggerSource::Github { events: vec![GitHubEvent::PrOpened], repo: Some("owner/repo".into()) },
            enabled: true,
            conditions: vec![],
            action: Action { prompt: "p".into(), ..Action::default() },
            policy: Policy::default(),
        };
        assert!(trigger.validate(&PROVIDERS).is_ok());
        assert_eq!(
            serde_json::to_value(&trigger).unwrap()["on"],
            serde_json::json!({"type": "github", "events": ["pr_opened"], "repo": "owner/repo"})
        );
        let bad = TriggerSpec { on: TriggerSource::Github { events: vec![GitHubEvent::PrOpened], repo: Some("nope".into()) }, ..trigger };
        assert!(bad.validate(&PROVIDERS).unwrap_err().contains("owner/name"));
    }

    /// MC-66: an event trigger names its event (or a prefix with `*`); a chain names a bot (or `@*`) and how its request ended; a
    /// GitHub filter takes an event by author (`!` for all but), base and label.
    #[test]
    fn events_chains_and_github_filters_check_and_match() {
        assert!(valid_event_name("release.done", false) && valid_event_name("release.*", true) && valid_event_name("*", true));
        for bad in ["", "Release", "1st", "a b", "release.*"] {
            assert!(!valid_event_name(bad, false), "{bad}");
        }
        assert!(event_matches("release.*", "release.done") && event_matches("release.done", "release.done"));
        assert!(!event_matches("release.done", "release.failed") && event_matches("*", "anything"));
        let trigger = |on: TriggerSource| TriggerSpec {
            name: "t".into(),
            on,
            enabled: true,
            conditions: vec![],
            action: Action { prompt: "p".into(), ..Action::default() },
            policy: Policy::default(),
        };
        assert!(trigger(TriggerSource::Event { name: "release.done".into() }).validate(&PROVIDERS).is_ok());
        assert!(trigger(TriggerSource::Event { name: "Release!".into() }).validate(&PROVIDERS).is_err());
        assert!(trigger(TriggerSource::Bot { bot: "@콩이".into(), on: vec![BotOutcome::Done] }).validate(&PROVIDERS).is_ok());
        assert!(trigger(TriggerSource::Bot { bot: "@*".into(), on: vec![BotOutcome::Failed] }).validate(&PROVIDERS).is_ok());
        assert!(trigger(TriggerSource::Bot { bot: "@콩이".into(), on: vec![] }).validate(&PROVIDERS).is_err());
        assert!(!TriggerSource::Event { name: "x".into() }.polled());
        // MC-97: the filter as conditions, with the same meaning.
        let event = |author: &str, base: &str, labels: &str| {
            let fields = [("author", author), ("base", base), ("labels", labels)];
            crate::automation::watch::TriggerEvent {
                fields: fields.iter().filter(|(_, v)| !v.is_empty()).map(|(k, v)| (k.to_string(), v.to_string())).collect(),
                ..Default::default()
            }
        };
        let passes = |filter: &GitHubFilter, e| condition::first_miss(&filter.conditions(), &e).is_none();
        let filter = GitHubFilter { author: Some("!dependabot[bot]".into()), base: Some("main".into()), label: None };
        assert!(passes(&filter, event("kim", "main", "")));
        assert!(!passes(&filter, event("dependabot[bot]", "main", "")), "all but that author");
        assert!(!passes(&filter, event("kim", "dev", "")));
        let labeled = GitHubFilter { label: Some("bot".into()), ..GitHubFilter::default() };
        assert!(passes(&labeled, event("", "", "Bot")) && !passes(&labeled, event("", "", "")));
        // MC-98: as before, an event without an author or a base passes those (a review request, a merged PR's author), not a label.
        assert!(passes(&filter, event("", "", "")), "no author, no base");
        let only_kim = GitHubFilter { author: Some("kim".into()), base: Some("main".into()), label: None };
        assert!(passes(&only_kim, event("", "", "")) && !passes(&only_kim, event("lee", "", "")));
        assert_eq!(
            serde_json::to_value(TriggerSource::Bot { bot: "@a".into(), on: vec![BotOutcome::Done] }).unwrap(),
            serde_json::json!({"type": "bot", "bot": "@a", "on": ["done"]})
        );
    }

    /// MC-98: a webhook keeps `{"type":"webhook"}` for the generic preset and no map, and writes its preset and map otherwise; an MCP
    /// source writes its server, tool, args, pace and items, is polled, and checks each.
    #[test]
    fn a_webhook_s_map_and_an_mcp_source_keep_their_json_shape() {
        let plain: TriggerSource = serde_json::from_value(serde_json::json!({"type": "webhook"})).unwrap();
        assert_eq!(plain, TriggerSource::webhook());
        assert_eq!(serde_json::to_value(&plain).unwrap(), serde_json::json!({"type": "webhook"}));
        let mapped: TriggerSource = serde_json::from_value(serde_json::json!({"type": "webhook", "preset": "mightywork",
            "map": {"type": "deploy.{{env}}", "fields": {"env": "env"}}}))
        .unwrap();
        let TriggerSource::Webhook { preset, map } = &mapped else { panic!("{mapped:?}") };
        assert_eq!((*preset, map.kind.as_deref()), (WebhookPreset::Mightywork, Some("deploy.{{env}}")));
        assert_eq!(serde_json::from_value::<TriggerSource>(serde_json::to_value(&mapped).unwrap()).unwrap(), mapped);
        let trigger = |on: TriggerSource| TriggerSpec {
            name: "t".into(),
            on,
            enabled: true,
            conditions: vec![],
            action: Action { prompt: "p".into(), ..Action::default() },
            policy: Policy::default(),
        };
        assert!(trigger(mapped.clone()).validate(&PROVIDERS).is_ok());
        let bad_map = TriggerSource::Webhook {
            preset: WebhookPreset::Generic,
            map: Box::new(WebhookMap { subject: Some("a || ".into()), ..WebhookMap::default() }),
        };
        assert!(trigger(bad_map).validate(&PROVIDERS).unwrap_err().contains("alternative"));

        let mcp: TriggerSource = serde_json::from_value(serde_json::json!({"type": "mcp", "server": "mightywork", "tool": "list_tasks",
            "args": {"project": "MC", "limit": 100}, "item": {"list": "/tasks", "name": "task", "watch": ["stage", "tags"],
            "prefix": "mightywork.task"}, "preset": "mightywork"}))
        .unwrap();
        let TriggerSource::Mcp { every_minutes, item, .. } = &mcp else { panic!("{mcp:?}") };
        assert_eq!((*every_minutes, item.key.as_str(), item.name()), (mcp_watch::DEFAULT_MCP_MINUTES, "key", "task"));
        assert!(mcp.polled() && mcp.kind() == "mcp");
        let json = serde_json::to_value(&mcp).unwrap();
        assert_eq!((json["everyMinutes"].as_u64(), json["args"]["limit"].as_u64()), (Some(5), Some(100)));
        assert_eq!(serde_json::from_value::<TriggerSource>(json).unwrap(), mcp);
        assert!(trigger(mcp.clone()).validate(&PROVIDERS).is_ok());
        // Through a whole trigger (its `on` read beside an old `filter`) as settings keep it.
        let whole = trigger(mcp.clone());
        assert_eq!(serde_json::from_value::<TriggerSpec>(serde_json::to_value(&whole).unwrap()).unwrap(), whole);
        let hook = trigger(mapped.clone());
        assert_eq!(serde_json::from_value::<TriggerSpec>(serde_json::to_value(&hook).unwrap()).unwrap(), hook);
        let TriggerSource::Mcp { server, tool, args, item, preset, .. } = mcp else { unreachable!() };
        let with = |every: u32, server: &str| TriggerSource::Mcp {
            server: server.into(),
            tool: tool.clone(),
            args: args.clone(),
            every_minutes: every,
            item: item.clone(),
            preset: preset.clone(),
            allow_write: false,
        };
        assert!(trigger(with(1, &server)).validate(&PROVIDERS).unwrap_err().contains("everyMinutes"));
        assert!(trigger(with(2, &server)).validate(&PROVIDERS).is_ok(), "every 2 minutes at most");
        assert!(trigger(with(5, "no such/server")).validate(&PROVIDERS).is_err());
    }

    /// MC-99: `do`, `with` and `policy` read and write; JSON without them reads as before (`ask`, no policy) and writes nothing
    /// new; each kind checks what it takes; an MCP source calls a tool that may write only with `allowWrite`.
    #[test]
    fn actions_and_policies_read_back_and_old_json_is_unchanged() {
        let old = r#"{"name":"g","on":{"type":"github","events":["ci_failed"]},"prompt":"fix","worktree":true,"mode":"new"}"#;
        let read: TriggerSpec = serde_json::from_str(old).unwrap();
        assert_eq!((read.action.kind, read.policy.clone()), (ActionKind::Ask, Policy::default()));
        let written = serde_json::to_value(&read).unwrap();
        assert!(written.get("do").is_none() && written.get("with").is_none() && written.get("policy").is_none(), "{written}");
        assert_eq!(written, serde_json::from_str::<serde_json::Value>(old).unwrap(), "the same JSON back");

        let develop: TriggerSpec = serde_json::from_str(
            r#"{"name":"ci","on":{"type":"github","events":["ci_failed"]},"where":[{"field":"base","op":"eq","value":"main","ifPresent":true}],
                "prompt":"Fix CI","do":"develop","with":{"pr":true},"policy":{"oncePer":"subject"}}"#,
        )
        .unwrap();
        assert_eq!(develop.action.kind, ActionKind::Develop);
        assert!(develop.action.with.pr() && !develop.action.with.merge() && develop.validate(&PROVIDERS).is_ok());
        assert_eq!(serde_json::from_value::<TriggerSpec>(serde_json::to_value(&develop).unwrap()).unwrap(), develop);
        assert_eq!(develop.action.words(), "develop · PR");

        let with = |kind: ActionKind, with: With, prompt: &str| TriggerSpec {
            action: Action { prompt: prompt.into(), kind, with, ..Action::default() },
            ..develop.clone()
        };
        let command = |c: &str| With { command: Some(c.into()), ..With::default() };
        assert!(
            with(ActionKind::Run, command("/release {{task.version}}"), "").validate(&PROVIDERS).is_ok(),
            "a run's prompt may be empty"
        );
        assert!(with(ActionKind::Run, With::default(), "p").validate(&PROVIDERS).unwrap_err().contains("with.command"));
        assert!(with(ActionKind::Run, command("a\nb"), "").validate(&PROVIDERS).unwrap_err().contains("one line"));
        assert!(with(ActionKind::Ask, command("/x"), "p").validate(&PROVIDERS).unwrap_err().contains("with.command is for do: run"));
        assert!(with(ActionKind::Develop, With::default(), " ").validate(&PROVIDERS).unwrap_err().contains("prompt"));
        let merge_alone = With { pr: Some(false), merge: Some(true), ..With::default() };
        assert!(with(ActionKind::Develop, merge_alone, "p").validate(&PROVIDERS).unwrap_err().contains("needs pr"));
        let emit = With {
            event: Some("release.asked".into()),
            data: [("v".to_string(), "{{task.version}}".to_string())].into(),
            ..With::default()
        };
        assert!(with(ActionKind::Emit, emit.clone(), "").validate(&PROVIDERS).is_ok());
        let bad_event = With { event: Some("Release!".into()), ..With::default() };
        assert!(with(ActionKind::Emit, bad_event, "").validate(&PROVIDERS).unwrap_err().contains("with.event"));
        assert!(with(ActionKind::Develop, emit, "p").validate(&PROVIDERS).unwrap_err().contains("is for do: emit"));
        let bad_policy = TriggerSpec { policy: Policy { concurrency: Some(0), ..Policy::default() }, ..develop.clone() };
        assert!(bad_policy.validate(&PROVIDERS).unwrap_err().contains("concurrency"));
        assert!(serde_json::from_str::<TriggerSpec>(r#"{"name":"x","on":{"type":"webhook"},"prompt":"p","do":"deploy"}"#).is_err());
        assert!(serde_json::from_str::<TriggerSpec>(r#"{"name":"x","on":{"type":"webhook"},"prompt":"p","with":{"nope":1}}"#).is_err());

        // A schedule may develop or emit, never run or merge (no policy to approve them).
        let mut nightly = ScheduleSpec { name: "n".into(), cron: Some("0 2 * * *".into()), enabled: true, ..ScheduleSpec::default() };
        nightly.action = Action { prompt: "tidy".into(), kind: ActionKind::Develop, ..Action::default() };
        assert!(nightly.validate(&PROVIDERS).is_ok());
        nightly.action = Action { kind: ActionKind::Run, with: command("/weekly"), ..Action::default() };
        assert!(nightly.validate(&PROVIDERS).unwrap_err().contains("approval"));

        // MC-99: an MCP source reads unless allowWrite.
        let mcp = |tool: &str, allow_write: bool| TriggerSpec {
            on: TriggerSource::Mcp {
                server: "mightywork".into(),
                tool: tool.into(),
                args: serde_json::Value::Null,
                every_minutes: 5,
                item: Box::default(),
                preset: None,
                allow_write,
            },
            ..read.clone()
        };
        assert!(mcp("list_tasks", false).validate(&PROVIDERS).is_ok());
        let refused = mcp("update_task", false).validate(&PROVIDERS).unwrap_err();
        assert!(refused.contains("does not look read-only") && refused.contains("allowWrite"), "{refused}");
        let allowed = mcp("update_task", true);
        assert!(allowed.validate(&PROVIDERS).is_ok());
        assert_eq!(serde_json::to_value(&allowed).unwrap()["on"]["allowWrite"], true);
        assert!(serde_json::to_value(mcp("list_tasks", false)).unwrap()["on"].get("allowWrite").is_none());
    }

    /// MC-178: folder drop-zone and web/RSS sources validate, round-trip JSON, and report their kind/polled flags.
    #[test]
    fn folder_and_web_sources_validate_and_round_trip() {
        let folder: TriggerSpec = serde_json::from_str(
            r#"{"name":"receipts","on":{"type":"folder","path":"inbox","patterns":["*.pdf","*.png"],"debounceSecs":5,"recursive":true},"prompt":"Process {{file.name}}"}"#,
        )
        .unwrap();
        assert_eq!(folder.on.kind(), "folder");
        assert!(folder.on.polled());
        assert!(folder.validate(&PROVIDERS).is_ok());
        assert_eq!(serde_json::from_value::<TriggerSpec>(serde_json::to_value(&folder).unwrap()).unwrap(), folder);

        let bad_folder: TriggerSpec =
            serde_json::from_str(r#"{"name":"bad","on":{"type":"folder","path":"../escape","debounceSecs":4},"prompt":"p"}"#).unwrap();
        assert!(bad_folder.validate(&PROVIDERS).is_err());

        let web: TriggerSpec = serde_json::from_str(
            r#"{"name":"news","on":{"type":"web","url":"https://example.com/feed.xml","mode":"feed","everyMinutes":30,"selector":"main","keywords":["grant"]},"prompt":"Read {{web.title}}"}"#,
        )
        .unwrap();
        assert_eq!(web.on.kind(), "web");
        assert!(web.on.polled());
        assert!(web.validate(&PROVIDERS).is_ok());
        assert_eq!(serde_json::from_value::<TriggerSpec>(serde_json::to_value(&web).unwrap()).unwrap(), web);

        let ssrf_web: TriggerSpec =
            serde_json::from_str(r#"{"name":"ssrf","on":{"type":"web","url":"http://127.0.0.1:8080/"},"prompt":"p"}"#).unwrap();
        assert!(ssrf_web.validate(&PROVIDERS).is_err());

        let fast_web: TriggerSpec =
            serde_json::from_str(r#"{"name":"fast","on":{"type":"web","url":"https://example.com","everyMinutes":5},"prompt":"p"}"#)
                .unwrap();
        assert!(fast_web.validate(&PROVIDERS).is_err(), "web minimum interval is 15 minutes");
    }
}
