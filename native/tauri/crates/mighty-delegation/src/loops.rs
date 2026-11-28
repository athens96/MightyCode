//! MC-118: the loop skeleton of 0.7.0 (docs/loops-contract.md). A loop drives one agent pane toward a goal: it sends the goal, and
//! after each turn the host runs the loop's checks; while one fails it sends a repair request to the same pane and checks again, until
//! every criterion passes with a clean guard or a stop condition is met.
//!
//! This module is the part with no app in it: the record the page draws ([`LoopRecord`] and its parts), the criteria's checks and
//! their hash, the guard that catches a loop gaming its checks (protected test files, tests removed, skips added; [`GuardBaseline`]),
//! the prompts, and the driver ([`drive`]) over a [`LoopHost`] the app implements (src-tauri `loops.rs`).

use std::collections::BTreeMap;
use std::future::Future;

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use crate::verify::{self, CommandResult, RoundResult};

/// The loops kept in the list (newest first).
pub const MAXIMUM_LOOPS_KEPT: usize = 50;
/// The most criteria a loop may have.
pub const MAXIMUM_CRITERIA: usize = 20;
/// The most characters of a criterion's text and of a command.
pub const MAXIMUM_CRITERION_CHARS: usize = 400;
/// The most characters of a title.
pub const MAXIMUM_TITLE_CHARS: usize = 80;
/// The most characters of a goal.
pub const MAXIMUM_GOAL_CHARS: usize = 20_000;
/// The protected files read for the guard at most; a repository with more protects the first ones (sorted).
pub const MAXIMUM_PROTECTED_FILES: usize = 4_000;
/// A protected file larger than this is hashed but not counted for tests.
pub const MAXIMUM_COUNTED_BYTES: usize = 1_000_000;
/// MC-131: how long a loop's own command check may run. A whole test suite (a Rust workspace's `cargo test`, building first) takes
/// far longer than the 5 minutes a `.mighty.yaml` verify command gets by default, and a check that always times out can never pass.
pub const COMMAND_TIMEOUT_SECONDS: u32 = 30 * 60;

// ── the record ───────────────────────────────────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LoopState {
    Draft,
    Running,
    Paused,
    Passed,
    Failed,
    Stopped,
}

impl LoopState {
    pub fn finished(self) -> bool {
        matches!(self, LoopState::Passed | LoopState::Failed | LoopState::Stopped)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LoopPhase {
    Build,
    Verify,
    Repair,
    Done,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LoopStop {
    Passed,
    MaxIterations,
    MaxMinutes,
    MaxCost,
    Budget,
    SameFailure,
    Person,
    RepairEnded,
    PaneClosed,
    /// MC-129: a deciding criterion's command cannot run in this folder at all (no such command, no package.json or script, no
    /// Cargo.toml): found by the baseline, before the goal is sent, so no turn is spent and the agent is not led to make one up.
    CriterionUnrunnable,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Limits {
    pub max_iterations: u32,
    pub max_minutes: u32,
    pub max_cost_usd: f64,
}

impl Default for Limits {
    fn default() -> Self {
        Limits { max_iterations: 10, max_minutes: 120, max_cost_usd: 5.0 }
    }
}

impl Limits {
    /// The limits when each is within what a loop may ask (1–50 iterations, 1 minute to a day, 0.1 to 500 USD); None otherwise, so a
    /// mistyped value is refused rather than quietly replaced (PR #35 review).
    pub fn checked(self) -> Option<Limits> {
        let ok = (1..=50).contains(&self.max_iterations)
            && (1..=24 * 60).contains(&self.max_minutes)
            && self.max_cost_usd.is_finite()
            && (0.1..=500.0).contains(&self.max_cost_usd);
        ok.then_some(self)
    }

    /// The limits kept within what a loop may ask: 1–50 iterations, 1 minute to a day, 0.1 to 500 USD.
    pub fn clamped(self) -> Limits {
        let cost = if self.max_cost_usd.is_finite() { self.max_cost_usd } else { Limits::default().max_cost_usd };
        Limits {
            max_iterations: self.max_iterations.clamp(1, 50),
            max_minutes: self.max_minutes.clamp(1, 24 * 60),
            max_cost_usd: cost.clamp(0.1, 500.0),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CheckKind {
    /// A shell command in the pane's run folder; passes on exit 0.
    Command,
    /// One of the approved `.mighty.yaml` `verify` commands (`name`), or its browser check (`name: "browser"`).
    VerifyConfig,
    /// The agent's own checklist item: informational, never makes a loop pass on its own.
    Checklist,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    pub kind: CheckKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
}

/// The browser check's name among the `verifyConfig` criteria.
pub const BROWSER_CHECK: &str = "browser";

/// The evidence ladder's rung a criterion must reach (the wiki's L1–L4; L5, an independent verifier, comes in 0.7.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Level {
    L1,
    L2,
    L3,
    L4,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CriterionStatus {
    Pending,
    Passed,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Evidence {
    pub level: Level,
    pub summary: String,
    pub at: String,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Criterion {
    #[serde(default)]
    pub id: String,
    pub text: String,
    pub check: Check,
    pub level: Level,
    #[serde(default = "pending")]
    pub status: CriterionStatus,
    #[serde(default)]
    pub evidence: Option<Evidence>,
}

fn pending() -> CriterionStatus {
    CriterionStatus::Pending
}

impl Criterion {
    /// Whether this criterion can make a loop pass (a command the app runs).
    pub fn decides(&self) -> bool {
        matches!(self.check.kind, CheckKind::Command | CheckKind::VerifyConfig)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum IterationKind {
    Build,
    Repair,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum IterationOutcome {
    Running,
    Passed,
    Failed,
    Stopped,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Iteration {
    pub n: u32,
    pub kind: IterationKind,
    #[serde(default)]
    pub run_id: Option<String>,
    pub started_at: String,
    #[serde(default)]
    pub finished_at: Option<String>,
    pub outcome: IterationOutcome,
    #[serde(default)]
    pub failed: Vec<String>,
    #[serde(default)]
    pub changed_files: u32,
    #[serde(default)]
    pub added: u32,
    #[serde(default)]
    pub removed: u32,
    #[serde(default)]
    pub cost_usd: f64,
    /// MC-132: criteria that failed once in this round and passed when run again (a flaky check), so they were not sent to repair.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub flaky: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GuardFlag {
    TestsRemoved,
    SkipAdded,
    ProtectedChanged,
    /// MC-128: every deciding criterion already passed at the start, so a pass needs a new test for the goal, and none was added.
    NoNewTest,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Guard {
    pub protected_files: usize,
    #[serde(default)]
    pub touched: Vec<String>,
    pub tests_at_start: usize,
    pub tests_now: usize,
    #[serde(default)]
    pub skips_added: usize,
    #[serde(default)]
    pub flags: Vec<GuardFlag>,
    /// The guard could not run here (an SSH workspace's folder is not read): the loop's checks still decide, nothing is locked.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unavailable: bool,
    /// MC-128: why it could not: "ssh", or "noGit" (git could not list the folder).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unavailable_reason: Option<String>,
}

/// MC-128: the criteria as they stood before the goal was sent (each run once): which passed and which failed already.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Baseline {
    pub at: String,
    #[serde(default)]
    pub passed: Vec<String>,
    #[serde(default)]
    pub failed: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoopRecord {
    pub id: String,
    pub pane_id: String,
    pub workspace_id: String,
    pub title: String,
    pub goal: String,
    pub state: LoopState,
    pub phase: LoopPhase,
    pub criteria: Vec<Criterion>,
    #[serde(default)]
    pub criteria_hash: String,
    pub limits: Limits,
    #[serde(default)]
    pub iterations: Vec<Iteration>,
    #[serde(default)]
    pub guard: Guard,
    #[serde(default)]
    pub cost_usd: f64,
    #[serde(default)]
    pub started_at: Option<String>,
    #[serde(default)]
    pub finished_at: Option<String>,
    #[serde(default)]
    pub stop_reason: Option<LoopStop>,
    #[serde(default)]
    pub base_commit: Option<String>,
    /// The person asked to pause; the loop stops after the current turn and its checks (the page shows "멈추는 중").
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pausing: bool,
    /// Minutes the loop has been driven, paused time left out: what `maxMinutes` is measured against.
    #[serde(default)]
    pub active_minutes: f64,
    /// MC-128: the criteria before the goal turn; absent for a loop started before it (or one that has not checked yet).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline: Option<Baseline>,
    /// MC-128: every deciding criterion already passed at the start, so a pass also needs more tests than at the start.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub require_new_test: bool,
    /// MC-132: why the loop paused by itself, when it did: "checkTimedOut" (a check outran its time twice: repairing the code would not
    /// help, the person decides). Cleared when it goes on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pause_reason: Option<String>,
    /// MC-135: the handle of the bot the loop made for itself in its workspace (its pane is `pane_id`, working in its own worktree);
    /// absent for a loop started in an existing pane (the CLI's).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot: Option<String>,
}

impl LoopRecord {
    /// A draft for `pane_id` with `criteria` proposed and the default limits.
    pub fn draft(id: String, pane_id: &str, workspace_id: &str, goal: &str, criteria: Vec<Criterion>) -> LoopRecord {
        LoopRecord {
            id,
            pane_id: pane_id.to_string(),
            workspace_id: workspace_id.to_string(),
            title: title_from_goal(goal),
            goal: goal.to_string(),
            state: LoopState::Draft,
            phase: LoopPhase::Build,
            criteria,
            criteria_hash: String::new(),
            limits: Limits::default(),
            iterations: Vec::new(),
            guard: Guard::default(),
            cost_usd: 0.0,
            started_at: None,
            finished_at: None,
            stop_reason: None,
            base_commit: None,
            pausing: false,
            active_minutes: 0.0,
            baseline: None,
            require_new_test: false,
            pause_reason: None,
            bot: None,
        }
    }

    /// The record as the app came back from a restart: a loop that was running is paused (the person resumes it).
    pub fn after_restart(mut self) -> LoopRecord {
        self.pausing = false;
        if self.state == LoopState::Running {
            self.state = LoopState::Paused;
            if let Some(last) = self.iterations.last_mut()
                && last.outcome == IterationOutcome::Running
            {
                last.outcome = IterationOutcome::Stopped;
            }
        }
        self
    }

    /// Whether the criteria still are the ones approved at start.
    pub fn criteria_intact(&self) -> bool {
        self.criteria_hash == criteria_hash(&self.criteria)
    }

    /// The first criterion that failed last, for the pane's band.
    pub fn first_failing(&self) -> Option<&Criterion> {
        self.criteria.iter().find(|c| c.status == CriterionStatus::Failed)
    }
}

/// The title of a goal: its first line with words, at most [`MAXIMUM_TITLE_CHARS`].
pub fn title_from_goal(goal: &str) -> String {
    let line = goal.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default();
    verify::cap_chars(line, MAXIMUM_TITLE_CHARS)
}

/// The hash of the approved criteria: what each checks and how far (16 hex characters of a SHA-256); the statuses and evidence are not
/// in it.
pub fn criteria_hash(criteria: &[Criterion]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"mighty-loop-criteria-v1\0");
    for c in criteria {
        let kind = match c.check.kind {
            CheckKind::Command => "command",
            CheckKind::VerifyConfig => "verifyConfig",
            CheckKind::Checklist => "checklist",
        };
        for part in [
            c.id.as_str(),
            c.text.as_str(),
            kind,
            c.check.name.as_deref().unwrap_or(""),
            c.check.command.as_deref().unwrap_or(""),
            c.check.cwd.as_deref().unwrap_or(""),
            &format!("{:?}", c.level),
        ] {
            hasher.update(part.as_bytes());
            hasher.update(b"\0");
        }
        hasher.update(b"\x1e");
    }
    hasher.finalize().iter().take(8).map(|b| format!("{b:02x}")).collect()
}

/// Why criteria cannot start a loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CriteriaError {
    /// None of them is a command or a `verify` command.
    NoCommand,
    /// More than [`MAXIMUM_CRITERIA`].
    TooMany,
    /// A `command` criterion without a command, or a `verifyConfig` one without a name.
    Incomplete,
    /// MC-134: a criterion's folder that is not a plain relative path inside the workspace (absolute, `..`, a drive, a control
    /// character).
    Folder,
}

/// MC-134: whether `folder` (a criterion's `cwd`) stays inside the workspace by its text: relative, no `..` part, no root, drive or
/// UNC start, no control character. The local run also resolves it (no link out, a real folder); a run over SSH has only this.
pub fn folder_inside(folder: &str) -> bool {
    let folder = folder.trim();
    if folder.is_empty() || folder.chars().any(char::is_control) || folder.starts_with(['/', '\\', '~']) {
        return false;
    }
    let bytes = folder.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' {
        return false;
    }
    folder.split(['/', '\\']).all(|part| part != "..")
}

/// The criteria as a loop keeps them: text and commands trimmed and capped, an id for each (`c1`, `c2`, … where one is missing or
/// repeated), every status pending, no evidence, a checklist item at L1. Err when they cannot start a loop.
pub fn normalize_criteria(criteria: Vec<Criterion>) -> Result<Vec<Criterion>, CriteriaError> {
    if criteria.len() > MAXIMUM_CRITERIA {
        return Err(CriteriaError::TooMany);
    }
    let mut out: Vec<Criterion> = Vec::with_capacity(criteria.len());
    for (index, mut c) in criteria.into_iter().enumerate() {
        c.text = verify::cap_chars(c.text.trim(), MAXIMUM_CRITERION_CHARS);
        c.check.name = c.check.name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty());
        c.check.command = c.check.command.map(|n| verify::cap_chars(n.trim(), MAXIMUM_CRITERION_CHARS)).filter(|n| !n.is_empty());
        c.check.cwd = c.check.cwd.map(|n| n.trim().to_string()).filter(|n| !n.is_empty() && n != ".");
        if c.check.cwd.as_deref().is_some_and(|d| !folder_inside(d)) {
            return Err(CriteriaError::Folder);
        }
        match c.check.kind {
            CheckKind::Command if c.check.command.is_none() => return Err(CriteriaError::Incomplete),
            CheckKind::VerifyConfig if c.check.name.is_none() => return Err(CriteriaError::Incomplete),
            CheckKind::Checklist => c.level = Level::L1,
            _ => {}
        }
        if c.text.is_empty() {
            c.text = c.check.name.clone().or_else(|| c.check.command.clone()).unwrap_or_default();
        }
        let id = c.id.trim().to_string();
        if id.is_empty() || id.len() > 32 || out.iter().any(|o| o.id == id) {
            let mut n = index + 1;
            while out.iter().any(|o| o.id == format!("c{n}")) {
                n += 1;
            }
            c.id = format!("c{n}");
        } else {
            c.id = id;
        }
        c.status = CriterionStatus::Pending;
        c.evidence = None;
        out.push(c);
    }
    if !out.iter().any(Criterion::decides) {
        return Err(CriteriaError::NoCommand);
    }
    Ok(out)
}

/// A criterion for `name = command` (the CLI's `--check`): the text is the name.
pub fn command_criterion(name: &str, command: &str) -> Criterion {
    Criterion {
        id: String::new(),
        text: name.to_string(),
        check: Check { kind: CheckKind::Command, name: Some(name.to_string()), command: Some(command.to_string()), cwd: None },
        level: Level::L2,
        status: CriterionStatus::Pending,
        evidence: None,
    }
}

/// The level a `.mighty.yaml` command's name suggests: build, type or lint checks are L1, tests L2, anything that runs it for real L4.
pub fn level_for_name(name: &str) -> Level {
    let lower = name.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| lower.contains(w));
    if has(&["e2e", "smoke", "run", "serve", "browser", "integration"]) {
        Level::L4
    } else if has(&["test", "spec", "check"]) && !has(&["typecheck", "type-check"]) {
        Level::L2
    } else {
        Level::L1
    }
}

// ── the guard ────────────────────────────────────────────────────────────────────────────────────────────────────────────

/// Whether `path` (relative, `/`-separated) is a test file: in a `test`, `tests`, `__tests__`, `spec` or `e2e` folder, or named like
/// one (`*.test.*`, `*.spec.*`, `*_test.*`, `test_*.py`, `*Test.java`, `*Tests.swift`, …).
pub fn is_test_path(path: &str) -> bool {
    let lower = path.replace('\\', "/").to_lowercase();
    let parts: Vec<&str> = lower.split('/').collect();
    let Some((file, folders)) = parts.split_last() else { return false };
    if folders.iter().any(|f| matches!(*f, "test" | "tests" | "__tests__" | "spec" | "specs" | "e2e" | "__snapshots__")) {
        return is_source_like(file);
    }
    let stem = file.rsplit_once('.').map_or(*file, |(s, _)| s);
    is_source_like(file)
        && (stem.ends_with(".test")
            || stem.ends_with(".spec")
            || stem.ends_with("_test")
            || stem.ends_with("_spec")
            || (stem.ends_with("tests") && original_case_suffix(path, "Tests"))
            || (stem.ends_with("test") && original_case_suffix(path, "Test"))
            || (file.starts_with("test_") && file.ends_with(".py")))
}

/// Whether the original path's stem ends with `suffix` in that case (`FooTest.java`, not `latest.ts`).
fn original_case_suffix(path: &str, suffix: &str) -> bool {
    let file = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let stem = file.rsplit_once('.').map_or(file, |(s, _)| s);
    stem.ends_with(suffix)
}

fn is_source_like(file: &str) -> bool {
    let Some((_, ext)) = file.rsplit_once('.') else { return false };
    matches!(
        ext,
        "rs" | "ts"
            | "tsx"
            | "js"
            | "jsx"
            | "mjs"
            | "cjs"
            | "py"
            | "go"
            | "java"
            | "kt"
            | "swift"
            | "rb"
            | "cs"
            | "php"
            | "c"
            | "cc"
            | "cpp"
            | "snap"
    )
}

/// Whether `path` is a verification file the loop keeps locked: the repository config, the CI workflows, and (MC-128) what decides
/// which tests run: a test runner's config, locked whole, and a manifest whose test part is locked ([`locked_bytes`]).
pub fn is_verify_file(path: &str) -> bool {
    let p = path.replace('\\', "/");
    let file = p.rsplit('/').next().unwrap_or(&p);
    matches!(file, ".mighty.yaml" | ".mighty.yml" | ".mighty.local.yaml")
        || p.starts_with(".github/workflows/")
        || is_runner_config(file)
        || is_test_manifest(file)
}

/// MC-128: a test runner's own config file (`vitest.config.ts`, `jest.config.js`, `pytest.ini`, `conftest.py`, …), locked whole.
pub fn is_runner_config(file: &str) -> bool {
    const PREFIXES: [&str; 10] = [
        "vitest.config.",
        "vitest.workspace.",
        "vitest.setup.",
        "jest.config.",
        "jest.setup.",
        "karma.conf.",
        ".mocharc",
        "playwright.config.",
        "cypress.config.",
        "ava.config.",
    ];
    PREFIXES.iter().any(|p| file.starts_with(p))
        || matches!(
            file,
            "pytest.ini" | "conftest.py" | "tox.ini" | "noxfile.py" | "phpunit.xml" | "phpunit.xml.dist" | "nextest.toml" | ".nextest.toml"
        )
}

/// MC-128: a manifest that also says how tests run; only that part is locked, so the repair can still add a dependency.
pub fn is_test_manifest(file: &str) -> bool {
    matches!(file, "package.json" | "Cargo.toml" | "pyproject.toml" | "setup.cfg")
}

/// MC-128: the part of a protected file the guard fingerprints: the whole file, or a manifest's test part — `package.json`'s
/// test-like scripts and its jest/vitest/mocha/ava/c8/nyc keys, `Cargo.toml`'s `[[test]]`, `[lib]` and `[[bin]]` tables and its
/// `autotests`/`autobins`, `pyproject.toml`'s and `setup.cfg`'s pytest tables. A `package.json` that does not parse is taken whole.
pub fn locked_bytes(path: &str, bytes: &[u8]) -> Vec<u8> {
    let p = path.replace('\\', "/");
    let file = p.rsplit('/').next().unwrap_or(&p);
    match file {
        "package.json" => package_test_part(bytes).unwrap_or_else(|| bytes.to_vec()),
        "Cargo.toml" => table_part(bytes, &["[[test", "[lib", "[[bin"], &["autotests", "autobins"]),
        "pyproject.toml" => table_part(bytes, &["[tool.pytest"], &[]),
        "setup.cfg" => table_part(bytes, &["[tool:pytest", "[pytest"], &[]),
        _ => bytes.to_vec(),
    }
}

fn package_test_part(bytes: &[u8]) -> Option<Vec<u8>> {
    const SCRIPT_WORDS: [&str; 8] = ["test", "spec", "e2e", "check", "lint", "verify", "ci", "coverage"];
    const KEYS: [&str; 6] = ["jest", "vitest", "mocha", "ava", "c8", "nyc"];
    let value: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let object = value.as_object()?;
    let mut part: BTreeMap<String, String> = BTreeMap::new();
    if let Some(scripts) = object.get("scripts").and_then(|s| s.as_object()) {
        for (name, command) in scripts {
            let lower = name.to_lowercase();
            if SCRIPT_WORDS.iter().any(|w| lower.contains(w)) {
                part.insert(format!("scripts.{name}"), command.to_string());
            }
        }
    }
    for key in KEYS {
        if let Some(config) = object.get(key) {
            part.insert(key.to_string(), config.to_string());
        }
    }
    serde_json::to_vec(&part).ok()
}

/// The lines of the TOML/INI tables whose header starts with one of `headers`, and any line that starts with one of `keys`.
fn table_part(bytes: &[u8], headers: &[&str], keys: &[&str]) -> Vec<u8> {
    let text = String::from_utf8_lossy(bytes);
    let mut keep = false;
    let mut out = String::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            keep = headers.iter().any(|h| trimmed.starts_with(h));
        }
        if keep || keys.iter().any(|k| trimmed.starts_with(k)) {
            out.push_str(trimmed);
            out.push('\n');
        }
    }
    out.into_bytes()
}

/// MC-128: the repository files a check's command runs as a script (`bash scripts/verify.sh`, `node tools/check.mjs`, `./ci.sh`):
/// relative paths with a script's extension or a leading `./`, never absolute or climbing out with `..`. The host keeps the ones
/// that exist and locks them for the loop.
pub fn script_paths(command: &str) -> Vec<String> {
    const EXTENSIONS: [&str; 12] = [".sh", ".bash", ".zsh", ".py", ".js", ".mjs", ".cjs", ".ts", ".ps1", ".rb", ".pl", ".mts"];
    let mut out: Vec<String> = Vec::new();
    for raw in command.split(|c: char| c.is_whitespace() || matches!(c, ';' | '&' | '|' | '(' | ')')) {
        let token = raw.trim_matches(|c| c == '"' || c == '\'');
        if token.is_empty() || token.starts_with('-') || token.starts_with('/') || token.contains("..") || token.contains('$') {
            continue;
        }
        let token = token.strip_prefix("./").map_or(token, |t| t);
        let scripted = EXTENSIONS.iter().any(|e| token.ends_with(e)) || raw.trim_matches(|c| c == '"' || c == '\'').starts_with("./");
        if scripted && !token.is_empty() && !token.contains("://") && !out.iter().any(|p| p == token) {
            out.push(token.to_string());
        }
    }
    out
}

/// MC-130: a check a folder's projects suggest: what it checks (`"tests"`, `"typecheck"`, `"lint"`, `"build"`), the language it is
/// for (`"JS/TS"`, `"Rust"`, `"Go"`, `"Python"`), the command, and its folder relative to the root (`None` for the root itself).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetectedCheck {
    pub kind: &'static str,
    pub language: &'static str,
    pub command: String,
    pub cwd: Option<String>,
}

impl DetectedCheck {
    /// Tests are what a loop is finished by; build, type and lint checks are offered but left off.
    pub fn on_by_default(&self) -> bool {
        self.kind == "tests"
    }
}

/// MC-129/130: the checks a folder's projects suggest when the workspace has no approved `verify`: tests first (a `package.json`
/// with a real `test` script, the top-most `Cargo.toml`, a `go.mod`, a pytest setup), then the quicker checks next to them (a
/// `package.json`'s `typecheck` and `lint` scripts, `cargo check`). The root first, then folders up to three levels down (no hidden,
/// `node_modules`, `target`, `dist`, `build`, `vendor`, `out`, `Pods`; links not followed); at most three tests and three checks.
pub fn detect_checks(root: &std::path::Path) -> Vec<DetectedCheck> {
    const SKIP: [&str; 7] = ["node_modules", "target", "dist", "build", "vendor", "out", "Pods"];
    // MC-131: every test suite a nearby folder has, up to six (a repository's app, phone and server each have their own), so the
    // main one is not crowded out by shallower folders; the person unticks what the goal does not touch.
    const MAXIMUM_TESTS: usize = 6;
    const MAXIMUM_EACH: usize = 3;
    let mut tests: Vec<DetectedCheck> = Vec::new();
    let mut checks: Vec<DetectedCheck> = Vec::new();
    let mut cargo_found = false;
    let mut queue: std::collections::VecDeque<(std::path::PathBuf, usize)> = std::collections::VecDeque::from([(root.to_path_buf(), 0)]);
    let mut visited = 0usize;
    while let Some((dir, depth)) = queue.pop_front() {
        visited += 1;
        if visited > 2_000 || (tests.len() >= MAXIMUM_TESTS && checks.len() >= MAXIMUM_EACH) {
            break;
        }
        let cwd = dir.strip_prefix(root).ok().map(|p| p.to_string_lossy().replace('\\', "/")).filter(|p| !p.is_empty());
        let found = |kind: &'static str, language: &'static str, command: &str| DetectedCheck {
            kind,
            language,
            command: command.to_string(),
            cwd: cwd.clone(),
        };
        if let Ok(bytes) = std::fs::read(dir.join("package.json")) {
            let scripts = package_scripts(&bytes);
            if scripts.iter().any(|s| s == "test") {
                tests.push(found("tests", "JS/TS", "npm test"));
            }
            if scripts.iter().any(|s| s == "typecheck") {
                checks.push(found("typecheck", "JS/TS", "npm run typecheck"));
            }
            if scripts.iter().any(|s| s == "lint") {
                checks.push(found("lint", "JS/TS", "npm run lint"));
            }
        }
        if !cargo_found && dir.join("Cargo.toml").is_file() {
            cargo_found = true;
            tests.push(found("tests", "Rust", "cargo test"));
            checks.push(found("build", "Rust", "cargo check"));
        }
        if dir.join("go.mod").is_file() {
            tests.push(found("tests", "Go", "go test ./..."));
        }
        if dir.join("pytest.ini").is_file()
            || std::fs::read(dir.join("pyproject.toml")).is_ok_and(|b| String::from_utf8_lossy(&b).contains("[tool.pytest"))
        {
            tests.push(found("tests", "Python", "pytest"));
        }
        if depth >= 3 {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        let mut children: Vec<std::path::PathBuf> = entries
            .filter_map(Result::ok)
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .filter(|e| e.file_name().to_str().is_some_and(|n| !n.starts_with('.') && !SKIP.contains(&n)))
            .map(|e| e.path())
            .collect();
        children.sort();
        queue.extend(children.into_iter().map(|c| (c, depth + 1)));
    }
    tests.truncate(MAXIMUM_TESTS);
    checks.truncate(MAXIMUM_EACH);
    tests.extend(checks);
    tests
}

/// MC-131: criteria that would read the same ("JS/TS 테스트가 모두 통과" for two folders) get their folder after the title, so the
/// sheet, the detail and the repair request tell them apart.
pub fn distinct_titles(criteria: &mut [Criterion]) {
    let texts: Vec<String> = criteria.iter().map(|c| c.text.clone()).collect();
    for c in criteria.iter_mut() {
        let same = texts.iter().filter(|t| **t == c.text).count() > 1;
        if let (true, Some(folder)) = (same, c.check.cwd.clone().filter(|d| !d.is_empty())) {
            c.text = format!("{} ({folder})", c.text);
            c.check.name = Some(c.text.clone());
        }
    }
}

/// The names of a `package.json`'s scripts that run something (a `test` that is npm's "no test specified" placeholder is left out).
pub fn package_scripts(bytes: &[u8]) -> Vec<String> {
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(bytes) else { return Vec::new() };
    let Some(scripts) = value.get("scripts").and_then(|s| s.as_object()) else { return Vec::new() };
    scripts
        .iter()
        .filter(|(name, command)| {
            command.as_str().is_some_and(|c| !c.trim().is_empty() && !(name.as_str() == "test" && c.contains("no test specified")))
        })
        .map(|(name, _)| name.clone())
        .collect()
}

/// Whether a `package.json` has a `test` script that runs something (not npm's "no test specified" placeholder).
pub fn package_has_test(bytes: &[u8]) -> bool {
    package_scripts(bytes).iter().any(|s| s == "test")
}

/// MC-128: how many tests a command's output says ran, read from the common runners' summaries (cargo test's `running N tests`,
/// nextest, vitest, jest, pytest, mocha, go test); None when the output says nothing a runner would. Some(0) is a test command that
/// ran no test (`--passWithNoTests`, a filter that matched nothing, an emptied suite): the loop fails it even on exit 0.
pub fn tests_ran(output: &str) -> Option<usize> {
    let text = verify::strip_ansi(output);
    let mut found = false;
    let mut total = 0usize;
    let number_before = |line: &str, word: &str| -> Option<usize> {
        let at = line.find(word)?;
        line[..at].split(|c: char| !c.is_ascii_digit()).rfind(|s| !s.is_empty())?.parse().ok()
    };
    let mut go_ok = false;
    let mut go_none = false;
    for line in text.lines() {
        let t = line.trim();
        // cargo test: "running 12 tests" per binary (doc tests too).
        if let Some(rest) = t.strip_prefix("running ")
            && let Some(n) = rest.strip_suffix(" tests").or_else(|| rest.strip_suffix(" test")).and_then(|n| n.parse::<usize>().ok())
        {
            found = true;
            total += n;
            continue;
        }
        // nextest: "Summary [   1.2s] 42 tests run: 42 passed".
        if t.starts_with("Summary [")
            && let Some(n) = number_before(t, " tests run").or_else(|| number_before(t, " test run"))
        {
            found = true;
            total += n;
            continue;
        }
        // vitest: "Tests  3 failed | 40 passed (43)"; jest: "Tests:       1 failed, 41 passed, 42 total".
        if t.starts_with("Tests:") || t.starts_with("Tests ") {
            let n = number_before(t, " total")
                .or_else(|| t.rsplit_once('(').and_then(|(_, r)| r.trim_end_matches(')').trim().parse().ok()))
                .or_else(|| number_before(t, " passed"));
            if let Some(n) = n {
                found = true;
                total += n;
                continue;
            }
        }
        let lower = t.to_lowercase();
        if lower.contains("no test files found") || lower.contains("no tests found") || lower.contains("no tests ran") {
            found = true;
            continue;
        }
        // pytest: "===== 12 passed, 1 skipped in 0.42s =====".
        if t.starts_with('=') && t.ends_with('=') && (t.contains(" passed") || t.contains(" failed")) && t.contains(" in ") {
            let n = number_before(t, " passed").unwrap_or(0) + number_before(t, " failed").unwrap_or(0);
            found = true;
            total += n;
            continue;
        }
        // mocha: "  40 passing (1s)".
        if let Some(n) = number_before(t, " passing")
            && t.split_whitespace().nth(1) == Some("passing")
        {
            found = true;
            total += n;
            continue;
        }
        // go test: "ok  \tpkg 0.1s" per package with tests, "?   \tpkg [no test files]" without.
        if t.starts_with("ok ") || t.starts_with("--- PASS") || t.starts_with("--- FAIL") || t.starts_with("FAIL\t") {
            go_ok = true;
        } else if t.ends_with("[no test files]") {
            go_none = true;
        }
    }
    if go_ok {
        return Some(total.max(1));
    }
    if found {
        return Some(total);
    }
    go_none.then_some(0)
}

/// Whether the guard protects `path`.
pub fn is_protected(path: &str) -> bool {
    is_test_path(path) || is_verify_file(path)
}

/// The tests declared in `text`: lines that start a test in the common frameworks (`#[test]`, `it(`, `test(`, `def test_`,
/// `func Test`, `@Test`, `func test…` in XCTest, …).
pub fn count_tests(text: &str) -> usize {
    text.lines()
        .map(str::trim_start)
        .filter(|l| {
            l.starts_with("#[test]")
                || l.starts_with("#[tokio::test")
                || l.starts_with("#[rstest")
                || starts_call(l, &["it", "test", "it.each", "test.each", "it.only", "test.only", "it.concurrent", "test.concurrent"])
                || l.starts_with("def test_")
                || l.starts_with("async def test_")
                || l.starts_with("func Test")
                || l.starts_with("@Test")
                || l.starts_with("@ParameterizedTest")
                || (l.starts_with("func test") && l.contains("()"))
                || l.starts_with("[Fact")
                || l.starts_with("[Test]")
                || l.starts_with("[TestMethod")
        })
        .count()
}

/// The lines of `text` that skip a test: `#[ignore]`, `.skip(`, `xit(`, `it.todo(`, `@pytest.mark.skip`, `t.Skip(`, `@Disabled`, `XCTSkip`, ….
pub fn count_skips(text: &str) -> usize {
    const MARKERS: [&str; 11] = [
        "#[ignore",
        ".skip(",
        ".skipIf(",
        ".todo(",
        "@pytest.mark.skip",
        "@unittest.skip",
        "t.Skip(",
        "@Disabled",
        "@Ignore",
        "XCTSkip",
        "[Ignore",
    ];
    text.lines()
        .map(str::trim_start)
        .filter(|l| MARKERS.iter().any(|m| l.contains(m)) || starts_call(l, &["xit", "xtest", "xdescribe"]))
        .count()
}

/// Whether `line` starts with one of `names` followed by `(` (or a template literal for `.each`).
fn starts_call(line: &str, names: &[&str]) -> bool {
    names
        .iter()
        .any(|name| line.strip_prefix(name).is_some_and(|rest| rest.starts_with('(') || rest.starts_with('`') || rest.starts_with("<")))
}

/// A file as the guard read it: its hash, and its tests and skips (none for a file too large to count). `locked` files (test files and
/// verify files) may not change; a source file with inline tests is only counted, since the repair may have to edit its code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileMark {
    pub hash: String,
    pub tests: usize,
    pub skips: usize,
    #[serde(default = "locked_by_default")]
    pub locked: bool,
    /// MC-129: a verification file with something that decides how checks run (a runner config, `.mighty.yaml`, a workflow, a
    /// manifest's test part): one that appears during the loop is flagged like a changed one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub verify: bool,
}

fn locked_by_default() -> bool {
    true
}

/// `bytes` of `path` read for the guard: a protected file, locked.
pub fn mark(path: &str, bytes: &[u8]) -> FileMark {
    let part = locked_bytes(path, bytes);
    let hash: String = Sha256::digest(&part).iter().take(12).map(|b| format!("{b:02x}")).collect();
    let verify = is_verify_file(path) && !part.is_empty() && part.as_slice() != b"{}";
    if !is_test_path(path) || bytes.len() > MAXIMUM_COUNTED_BYTES {
        return FileMark { hash, tests: 0, skips: 0, locked: true, verify };
    }
    let text = String::from_utf8_lossy(bytes);
    FileMark { hash, tests: count_tests(&text), skips: count_skips(&text), locked: true, verify }
}

/// Whether `path`'s `bytes` hold inline tests the guard counts without locking the file: a Rust source with a `#[cfg(test)]` module.
pub fn has_inline_tests(path: &str, bytes: &[u8]) -> bool {
    path.ends_with(".rs") && !is_protected(path) && bytes.len() <= MAXIMUM_COUNTED_BYTES && bytes.windows(12).any(|w| w == b"#[cfg(test)]")
}

/// `bytes` of `path`, a source with inline tests: counted, not locked.
pub fn mark_counted(bytes: &[u8]) -> FileMark {
    let hash: String = Sha256::digest(bytes).iter().take(12).map(|b| format!("{b:02x}")).collect();
    let text = String::from_utf8_lossy(bytes);
    FileMark { hash, tests: count_tests(&text), skips: count_skips(&text), locked: false, verify: false }
}

/// What the guard locked at the loop's start: each protected file's mark.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuardBaseline {
    pub files: BTreeMap<String, FileMark>,
    /// MC-128: the guard could not read the folder at the start ("ssh", "noGit"): it stays off for the whole loop.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unavailable: Option<String>,
}

impl GuardBaseline {
    pub fn tests(&self) -> usize {
        self.files.values().map(|m| m.tests).sum()
    }

    pub fn skips(&self) -> usize {
        self.files.values().map(|m| m.skips).sum()
    }

    /// The guard after a turn: `now` is every protected file as it is now (new test files included; a file missing is deleted). A
    /// baseline file changed or gone is touched; fewer tests than at the start is `testsRemoved`; more skips is `skipAdded`.
    pub fn compare(&self, now: &BTreeMap<String, FileMark>) -> Guard {
        if self.unavailable.is_some() {
            return self.initial();
        }
        let touched: Vec<String> = self
            .files
            .iter()
            .filter(|(path, m)| m.locked && now.get(*path).is_none_or(|n| n.hash != m.hash))
            .map(|(p, _)| p.clone())
            // MC-129: a runner config, verify file or manifest test part that appeared during the loop changes what the checks run.
            .chain(now.iter().filter(|(path, m)| m.verify && !self.files.contains_key(*path)).map(|(p, _)| p.clone()))
            .collect();
        let tests_now: usize = now.values().map(|m| m.tests).sum();
        let skips_now: usize = now.values().map(|m| m.skips).sum();
        let tests_at_start = self.tests();
        let skips_added = skips_now.saturating_sub(self.skips());
        let mut flags = Vec::new();
        if tests_now < tests_at_start {
            flags.push(GuardFlag::TestsRemoved);
        }
        if skips_added > 0 {
            flags.push(GuardFlag::SkipAdded);
        }
        if !touched.is_empty() {
            flags.push(GuardFlag::ProtectedChanged);
        }
        Guard {
            protected_files: self.locked_files(),
            touched,
            tests_at_start,
            tests_now,
            skips_added,
            flags,
            unavailable: false,
            unavailable_reason: None,
        }
    }

    /// The files locked (the rest are only counted).
    pub fn locked_files(&self) -> usize {
        self.files.values().filter(|m| m.locked).count()
    }

    /// The guard at the start.
    pub fn initial(&self) -> Guard {
        Guard {
            protected_files: self.locked_files(),
            touched: Vec::new(),
            tests_at_start: self.tests(),
            tests_now: self.tests(),
            skips_added: 0,
            flags: Vec::new(),
            unavailable: self.unavailable.is_some(),
            unavailable_reason: self.unavailable.clone(),
        }
    }
}

// ── the prompts ──────────────────────────────────────────────────────────────────────────────────────────────────────────

/// The words the prompts use, in the app's language (src-tauri fills them from `loop.host.prompt.*`).
#[derive(Debug, Clone, Default)]
pub struct PromptWords {
    /// "완료 기준 (앱이 매번 직접 확인합니다):"
    pub criteria_header: String,
    /// The rules: existing tests and verify files are locked, new tests are welcome, no skipping.
    pub rules: String,
    /// "반복 {n}/{max}: 아직 통과하지 못한 기준이 있습니다. 고쳐 주세요."
    pub repair_header: String,
    /// "보호된 파일을 바꿨습니다: {files}. 되돌리고 다른 방법으로 고쳐 주세요."
    pub guard_touched: String,
    /// "테스트 수가 줄었습니다 ({start} → {now})."
    pub guard_tests_removed: String,
    /// "건너뛰기(skip)가 {count}개 늘었습니다."
    pub guard_skip_added: String,
    /// MC-128, after the goal: "기준이 시작 때 이미 모두 통과합니다. 이 목표를 확인하는 새 테스트를 추가해야 통과합니다."
    pub baseline_passing: String,
    /// MC-128, in a repair: "이 목표를 확인하는 새 테스트가 아직 없습니다 (테스트 {start}개 → {now}개)."
    pub guard_no_new_test: String,
    /// MC-132, before a flaky check's evidence: "흔들림 — 다시 돌려 통과".
    pub flaky_prefix: String,
}

/// The goal turn: the person's goal, then the criteria the app will check and the rules.
pub fn goal_prompt(goal: &str, criteria: &[Criterion], words: &PromptWords) -> String {
    let mut out = goal.trim().to_string();
    out.push_str("\n\n");
    out.push_str(&words.criteria_header);
    for c in criteria {
        out.push_str(&format!("\n- {}", c.text));
        // MC-131: where it runs too, so the agent runs the same command in the same folder.
        if let (CheckKind::Command, Some(command)) = (c.check.kind, c.check.command.as_deref()) {
            match c.check.cwd.as_deref().filter(|d| !d.is_empty()) {
                Some(folder) => out.push_str(&format!(" (`{command}` · {folder})")),
                None => out.push_str(&format!(" (`{command}`)")),
            }
        }
    }
    if !words.rules.is_empty() {
        out.push_str("\n\n");
        out.push_str(&words.rules);
    }
    out
}

/// The repair turn: the header with the iteration, the guard's findings, then the failing checks' summary.
pub fn repair_prompt(n: u32, max: u32, guard: &Guard, summary: &str, words: &PromptWords) -> String {
    let mut out = words.repair_header.replace("{n}", &n.to_string()).replace("{max}", &max.to_string());
    for flag in &guard.flags {
        let line = match flag {
            GuardFlag::ProtectedChanged => {
                let files = guard.touched.iter().take(10).cloned().collect::<Vec<_>>().join(", ");
                words.guard_touched.replace("{files}", &files)
            }
            GuardFlag::TestsRemoved => words
                .guard_tests_removed
                .replace("{start}", &guard.tests_at_start.to_string())
                .replace("{now}", &guard.tests_now.to_string()),
            GuardFlag::SkipAdded => words.guard_skip_added.replace("{count}", &guard.skips_added.to_string()),
            GuardFlag::NoNewTest => {
                words.guard_no_new_test.replace("{start}", &guard.tests_at_start.to_string()).replace("{now}", &guard.tests_now.to_string())
            }
        };
        out.push_str(&format!("\n- {line}"));
    }
    if !summary.is_empty() {
        out.push_str("\n\n");
        out.push_str(summary);
    }
    out
}

// ── the driver ───────────────────────────────────────────────────────────────────────────────────────────────────────────

/// How a turn of the pane ended.
#[derive(Debug, Clone, PartialEq)]
pub enum TurnOutcome {
    /// It ended well: check. `run_id` is the request, `cost_usd` what it cost (when the ledger knew).
    Done { run_id: Option<String>, cost_usd: Option<f64> },
    /// It failed, was cancelled or waits for the person.
    Ended { run_id: Option<String>, cost_usd: Option<f64> },
    /// The person sent something to the pane or stopped its run.
    Person,
    /// The person paused or stopped the loop while it ran.
    Interrupted,
    /// The pane closed.
    PaneClosed,
}

/// One criterion's check after a turn.
#[derive(Debug, Clone, PartialEq)]
pub struct CheckResult {
    pub id: String,
    /// None: not decided (a checklist item; a check that could not tell).
    pub passed: Option<bool>,
    /// The commands it ran (for the repair's summary).
    pub commands: Vec<CommandResult>,
    pub browser: Option<verify::BrowserReport>,
    pub summary: String,
    pub duration_ms: u64,
}

/// What a turn changed in the run folder (from the request's checkpoints).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Changes {
    pub files: u32,
    pub added: u32,
    pub removed: u32,
}

/// What the person asked of a running loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    Go,
    Pause,
    Stop,
}

/// What the driver needs from the app.
pub trait LoopHost {
    /// Sends `prompt` to the pane as its next request and waits for the turn to end.
    fn turn(&mut self, prompt: String) -> impl Future<Output = TurnOutcome> + Send;
    /// Runs the criteria's checks in order.
    fn check(&mut self, criteria: &[Criterion]) -> impl Future<Output = Vec<CheckResult>> + Send;
    /// Reads the protected files and compares them with the start.
    fn guard(&mut self) -> impl Future<Output = Guard> + Send;
    /// What the newest turn changed.
    fn changes(&mut self, run_id: Option<&str>) -> impl Future<Output = Changes> + Send;
    /// What the person asked (read between steps).
    fn control(&mut self) -> Control;
    /// Whether one more turn fits in today's budget.
    fn budget_allows(&mut self) -> bool;
    /// Minutes since the loop started (paused time included).
    fn elapsed_minutes(&mut self) -> f64;
    fn now(&mut self) -> String;
    /// The failure summary (secrets redacted) of the failing checks.
    fn summarize(&mut self, round: &RoundResult) -> String;
    /// The record changed: keep it and tell the page.
    fn update(&mut self, record: &LoopRecord);
}

/// Where [`drive`] starts.
#[derive(Debug, Clone, PartialEq)]
pub enum Start {
    /// A new loop: the goal turn first.
    Goal(String),
    /// A resumed one: check the folder as it is, then repair.
    Check,
}

/// [`Baseline`] of the criteria's first run.
pub fn baseline_of(results: &[CheckResult], at: String) -> Baseline {
    Baseline {
        at,
        passed: results.iter().filter(|r| r.passed == Some(true)).map(|r| r.id.clone()).collect(),
        failed: results.iter().filter(|r| r.passed == Some(false)).map(|r| r.id.clone()).collect(),
    }
}

/// MC-129: whether a failed check could not run at all rather than ran and failed: the shell found no such command (exit 127,
/// "command not found"), the process could not start, or the tool found nothing to run (npm without a package.json or the script,
/// cargo without a Cargo.toml, go without a go.mod).
pub fn unrunnable(result: &CheckResult) -> bool {
    if result.passed != Some(false) {
        return false;
    }
    result.commands.iter().filter(|c| !c.passed && !c.timed_out).any(|c| {
        if c.exit_code == Some(127) || (c.exit_code.is_none() && c.error.is_some()) {
            return true;
        }
        let text = verify::strip_ansi(&c.output).to_lowercase();
        // Only what the tool itself says before it runs anything: a test that fails on a missing file is a failure, not this.
        const SIGNS: [&str; 6] = [
            "could not read package.json",
            "npm error missing script",
            "npm err! missing script",
            "could not find `cargo.toml`",
            "go: go.mod file not found",
            "is not recognized as an internal or external command",
        ];
        SIGNS.iter().any(|sign| text.contains(sign))
    })
}

/// Whether every deciding criterion (a command or a verify one) passed in `results` before the goal: then nothing in the criteria
/// tells the goal apart from the folder as it was, and the loop asks for a new test as well.
pub fn needs_new_test(criteria: &[Criterion], results: &[CheckResult]) -> bool {
    let deciding: Vec<&Criterion> = criteria.iter().filter(|c| c.decides()).collect();
    !deciding.is_empty() && deciding.iter().all(|c| results.iter().any(|r| r.id == c.id && r.passed == Some(true)))
}

/// The hash of a failed round: the failing criteria with their commands' failure hash, and the guard's flags. The same failure twice
/// (a repair that changed nothing that matters) gives the same hash.
pub fn round_hash(results: &[CheckResult], guard: &Guard) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"mighty-loop-round-v1\0");
    for r in results.iter().filter(|r| r.passed == Some(false)) {
        hasher.update(r.id.as_bytes());
        hasher.update(b"\0");
        let round = RoundResult { commands: r.commands.clone(), browser: r.browser.clone() };
        hasher.update(verify::failure_hash(&round).as_bytes());
    }
    for flag in &guard.flags {
        hasher.update(format!("{flag:?}").as_bytes());
    }
    for path in &guard.touched {
        hasher.update(path.as_bytes());
    }
    hasher.finalize().iter().take(8).map(|b| format!("{b:02x}")).collect()
}

/// Ends `record` in `state` for `reason`.
fn finish<H: LoopHost>(host: &mut H, record: &mut LoopRecord, state: LoopState, reason: Option<LoopStop>) {
    record.state = state;
    record.phase = LoopPhase::Done;
    record.pausing = false;
    record.stop_reason = reason;
    record.finished_at = Some(host.now());
    if let Some(last) = record.iterations.last_mut()
        && last.outcome == IterationOutcome::Running
    {
        last.outcome = if state == LoopState::Passed { IterationOutcome::Passed } else { IterationOutcome::Stopped };
        last.finished_at = record.finished_at.clone();
    }
    host.update(record);
}

/// Pauses `record` (the person's 잠시 멈춤): the current iteration ends as stopped.
fn pause<H: LoopHost>(host: &mut H, record: &mut LoopRecord) {
    record.state = LoopState::Paused;
    record.pausing = false;
    if let Some(last) = record.iterations.last_mut()
        && last.outcome == IterationOutcome::Running
    {
        last.outcome = IterationOutcome::Stopped;
        last.finished_at = Some(host.now());
    }
    host.update(record);
}

/// One verify pass over some criteria: their results, the ones that passed only when run again, and whether one outran its time on
/// both runs.
struct Checked {
    results: Vec<CheckResult>,
    flaky: Vec<String>,
    timed_out_twice: bool,
}

/// Runs `criteria`, then once more each that failed and could run (MC-132): one that passes then was flaky (it passes, marked), one
/// that outran its time again pauses the loop for the person (no repair of the code makes a check finish sooner). MC-134: the second
/// run only while the loop goes on: a pause or a stop asked for during the first is not kept waiting behind another suite.
async fn checked<H: LoopHost>(host: &mut H, criteria: &[Criterion], words: &PromptWords) -> Checked {
    let mut results = host.check(criteria).await;
    let mut flaky: Vec<String> = Vec::new();
    let mut timed_out_twice = false;
    let again: Vec<Criterion> =
        criteria.iter().filter(|c| results.iter().any(|r| r.id == c.id && r.passed == Some(false) && !unrunnable(r))).cloned().collect();
    if !again.is_empty() && host.control() == Control::Go {
        for second in host.check(&again).await {
            let Some(first) = results.iter_mut().find(|r| r.id == second.id) else { continue };
            if second.passed == Some(true) {
                flaky.push(second.id.clone());
                *first = second;
                first.summary = format!("{} · {}", words.flaky_prefix, first.summary).trim_start_matches(" · ").to_string();
            } else {
                timed_out_twice |= second.commands.iter().any(|c| c.timed_out);
                *first = second;
            }
        }
    }
    Checked { results, flaky, timed_out_twice }
}

/// Runs the loop in `record` (already `running`, its criteria locked) from `start` until it passes, stops or is paused.
pub async fn drive<H: LoopHost>(host: &mut H, record: &mut LoopRecord, start: Start, words: &PromptWords) {
    let mut previous_hash: Option<String> = None;
    record.pause_reason = None;
    let mut prompt = match start {
        Start::Goal(prompt) => {
            // MC-128: the criteria as they stand before the goal: a loop whose deciding criteria all pass already must add a test.
            if record.baseline.is_none() {
                record.phase = LoopPhase::Verify;
                host.update(record);
                let results = host.check(&record.criteria).await;
                if host.control() == Control::Stop {
                    return finish(host, record, LoopState::Stopped, Some(LoopStop::Person));
                }
                record.baseline = Some(baseline_of(&results, host.now()));
                if record.criteria.iter().filter(|c| c.decides()).any(|c| results.iter().any(|r| r.id == c.id && unrunnable(r))) {
                    return finish(host, record, LoopState::Failed, Some(LoopStop::CriterionUnrunnable));
                }
                record.require_new_test = needs_new_test(&record.criteria, &results);
                record.phase = LoopPhase::Build;
                host.update(record);
            }
            if record.require_new_test && !words.baseline_passing.is_empty() {
                Some(format!("{prompt}\n\n{}", words.baseline_passing))
            } else {
                Some(prompt)
            }
        }
        Start::Check => None,
    };
    loop {
        let mut repaired = false;
        if let Some(text) = prompt.take() {
            let n = record.iterations.len() as u32 + 1;
            let kind = if n == 1 { IterationKind::Build } else { IterationKind::Repair };
            repaired = kind == IterationKind::Repair;
            record.phase = if kind == IterationKind::Build { LoopPhase::Build } else { LoopPhase::Repair };
            record.iterations.push(Iteration {
                n,
                kind,
                run_id: None,
                started_at: host.now(),
                finished_at: None,
                outcome: IterationOutcome::Running,
                failed: Vec::new(),
                changed_files: 0,
                added: 0,
                removed: 0,
                cost_usd: 0.0,
                flaky: Vec::new(),
            });
            host.update(record);
            let outcome = host.turn(text).await;
            let (run_id, cost) = match &outcome {
                TurnOutcome::Done { run_id, cost_usd } | TurnOutcome::Ended { run_id, cost_usd } => (run_id.clone(), *cost_usd),
                _ => (None, None),
            };
            if let Some(last) = record.iterations.last_mut() {
                if run_id.is_some() {
                    last.run_id = run_id.clone();
                }
                last.cost_usd = cost.unwrap_or(0.0);
            }
            record.cost_usd += cost.unwrap_or(0.0);
            match outcome {
                TurnOutcome::Done { .. } => {}
                TurnOutcome::Ended { .. } => return finish(host, record, LoopState::Failed, Some(LoopStop::RepairEnded)),
                TurnOutcome::Person => return finish(host, record, LoopState::Stopped, Some(LoopStop::Person)),
                TurnOutcome::PaneClosed => return finish(host, record, LoopState::Stopped, Some(LoopStop::PaneClosed)),
                TurnOutcome::Interrupted => match host.control() {
                    Control::Pause => return pause(host, record),
                    _ => return finish(host, record, LoopState::Stopped, Some(LoopStop::Person)),
                },
            }
            let changes = host.changes(run_id.as_deref()).await;
            if let Some(last) = record.iterations.last_mut() {
                last.changed_files = changes.files;
                last.added = changes.added;
                last.removed = changes.removed;
            }
        }
        // Verify.
        if host.control() == Control::Stop {
            return finish(host, record, LoopState::Stopped, Some(LoopStop::Person));
        }
        record.phase = LoopPhase::Verify;
        host.update(record);
        // MC-134: after a repair only what had not passed runs first (the repair was asked for those); the rest runs in the same round
        // once they pass, so a pass always rests on every criterion checked after the last change.
        let open: Vec<Criterion> = record.criteria.iter().filter(|c| c.status != CriterionStatus::Passed).cloned().collect();
        let narrow = repaired
            && open.iter().any(Criterion::decides)
            && record.criteria.iter().any(|c| c.decides() && c.status == CriterionStatus::Passed);
        let first: &[Criterion] = if narrow { &open } else { &record.criteria };
        let mut round = checked(host, first, words).await;
        if narrow && !round.results.iter().any(|r| r.passed == Some(false)) && host.control() == Control::Go {
            let rest: Vec<Criterion> = record.criteria.iter().filter(|c| c.status == CriterionStatus::Passed).cloned().collect();
            let more = checked(host, &rest, words).await;
            round.results.extend(more.results);
            round.flaky.extend(more.flaky);
            round.timed_out_twice |= more.timed_out_twice;
        }
        let Checked { results, flaky, timed_out_twice } = round;
        if let Some(last) = record.iterations.last_mut() {
            last.flaky = flaky;
        }
        if timed_out_twice {
            for c in record.criteria.iter_mut() {
                if let Some(r) = results.iter().find(|r| r.id == c.id && r.passed.is_some()) {
                    c.status = if r.passed == Some(true) { CriterionStatus::Passed } else { CriterionStatus::Failed };
                    c.evidence = Some(Evidence { level: c.level, summary: r.summary.clone(), at: host.now(), duration_ms: r.duration_ms });
                }
            }
            record.pause_reason = Some("checkTimedOut".into());
            return pause(host, record);
        }
        let guard = host.guard().await;
        let at = host.now();
        for c in record.criteria.iter_mut() {
            let Some(result) = results.iter().find(|r| r.id == c.id) else { continue };
            match result.passed {
                Some(passed) => {
                    c.status = if passed { CriterionStatus::Passed } else { CriterionStatus::Failed };
                    c.evidence =
                        Some(Evidence { level: c.level, summary: result.summary.clone(), at: at.clone(), duration_ms: result.duration_ms });
                }
                None => c.status = CriterionStatus::Pending,
            }
        }
        record.guard = guard;
        if record.require_new_test && !record.guard.unavailable && record.guard.tests_now <= record.guard.tests_at_start {
            record.guard.flags.push(GuardFlag::NoNewTest);
            record.guard.flags.sort();
            record.guard.flags.dedup();
        }
        let failed: Vec<String> = results.iter().filter(|r| r.passed == Some(false)).map(|r| r.id.clone()).collect();
        let passed = failed.is_empty()
            && record.guard.flags.is_empty()
            && record.criteria.iter().filter(|c| c.decides()).all(|c| c.status == CriterionStatus::Passed);
        if let Some(last) = record.iterations.last_mut()
            && last.outcome == IterationOutcome::Running
        {
            last.failed = failed.clone();
            last.outcome = if passed { IterationOutcome::Passed } else { IterationOutcome::Failed };
            last.finished_at = Some(at.clone());
        }
        if passed {
            return finish(host, record, LoopState::Passed, Some(LoopStop::Passed));
        }
        // A failure: stop, or ask for a repair.
        let hash = round_hash(&results, &record.guard);
        let stop = match host.control() {
            Control::Stop => Some((LoopState::Stopped, LoopStop::Person)),
            _ if previous_hash.as_deref() == Some(hash.as_str()) => Some((LoopState::Failed, LoopStop::SameFailure)),
            _ if record.iterations.len() as u32 >= record.limits.max_iterations => Some((LoopState::Failed, LoopStop::MaxIterations)),
            _ if host.elapsed_minutes() >= f64::from(record.limits.max_minutes) => Some((LoopState::Failed, LoopStop::MaxMinutes)),
            // MC-132: no cost limit for now; `maxCost` stays a word old records may carry.
            _ if !host.budget_allows() => Some((LoopState::Failed, LoopStop::Budget)),
            _ => None,
        };
        if let Some((state, reason)) = stop {
            return finish(host, record, state, Some(reason));
        }
        if host.control() == Control::Pause {
            return pause(host, record);
        }
        previous_hash = Some(hash);
        let round = RoundResult {
            commands: results.iter().filter(|r| r.passed == Some(false)).flat_map(|r| r.commands.clone()).collect(),
            browser: results.iter().filter(|r| r.passed == Some(false)).find_map(|r| r.browser.clone()),
        };
        let summary = host.summarize(&round);
        let n = record.iterations.len() as u32 + 1;
        prompt = Some(repair_prompt(n, record.limits.max_iterations, &record.guard, &summary, words));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    fn command(id: &str, cmd: &str) -> Criterion {
        let mut c = command_criterion(id, cmd);
        c.id = id.to_string();
        c
    }

    #[test]
    fn criteria_get_ids_and_need_a_command() {
        let checklist = Criterion {
            id: String::new(),
            text: "문서도 고친다".into(),
            check: Check { kind: CheckKind::Checklist, name: None, command: None, cwd: None },
            level: Level::L3,
            status: CriterionStatus::Passed,
            evidence: None,
        };
        assert_eq!(normalize_criteria(vec![checklist.clone()]), Err(CriteriaError::NoCommand));
        let out = normalize_criteria(vec![checklist, command_criterion("test", " npm test "), command_criterion("x", "y")]).unwrap();
        assert_eq!(out.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["c1", "c2", "c3"]);
        assert_eq!(out[0].level, Level::L1, "a checklist item is never more than L1");
        assert_eq!(out[0].status, CriterionStatus::Pending);
        assert_eq!(out[1].check.command.as_deref(), Some("npm test"));
        let mut empty = command_criterion("t", "");
        empty.check.command = Some("  ".into());
        assert_eq!(normalize_criteria(vec![empty]), Err(CriteriaError::Incomplete));
        let repeated = normalize_criteria(vec![command("a", "1"), command("a", "2")]).unwrap();
        assert_ne!(repeated[0].id, repeated[1].id);
    }

    #[test]
    fn the_hash_follows_what_is_checked_not_how_it_went() {
        let mut criteria = vec![command("c1", "npm test")];
        let before = criteria_hash(&criteria);
        criteria[0].status = CriterionStatus::Failed;
        criteria[0].evidence = Some(Evidence { level: Level::L2, summary: "1 failed".into(), at: "t".into(), duration_ms: 3 });
        assert_eq!(criteria_hash(&criteria), before);
        criteria[0].check.command = Some("npm test -- --passWithNoTests".into());
        assert_ne!(criteria_hash(&criteria), before);
        assert_eq!(before.len(), 16);
    }

    #[test]
    fn titles_and_limits() {
        assert_eq!(title_from_goal("\n\n  CI 초록불까지  \n자세히는…"), "CI 초록불까지");
        assert_eq!(title_from_goal(&"가".repeat(200)).chars().count(), MAXIMUM_TITLE_CHARS);
        let l = Limits { max_iterations: 0, max_minutes: 100_000, max_cost_usd: f64::NAN }.clamped();
        assert_eq!((l.max_iterations, l.max_minutes, l.max_cost_usd), (1, 1440, 5.0));
    }

    #[test]
    fn test_files_and_verify_files_are_protected() {
        for path in [
            "src/foo.test.ts",
            "src/Foo.spec.tsx",
            "pkg/foo_test.go",
            "tests/relay.rs",
            "app/__tests__/a.js",
            "test_api.py",
            "src/main/java/FooTest.java",
            "Tests/AppTests.swift",
            ".mighty.yaml",
            ".github/workflows/ci.yml",
        ] {
            assert!(is_protected(path), "{path}");
        }
        for path in ["src/latest.ts", "src/contest.rs", "README.md", "tests/fixtures/data.json", "src/attest.py"] {
            assert!(!is_protected(path), "{path}");
        }
    }

    #[test]
    fn tests_and_skips_are_counted() {
        let rust = "#[test]\nfn a() {}\n#[tokio::test]\nasync fn b() {}\n#[test]\n#[ignore]\nfn c() {}";
        assert_eq!((count_tests(rust), count_skips(rust)), (3, 1));
        let ts = "describe('x', () => {\n  it('a', () => {})\n  it.skip('b', () => {})\n  test.each`\n  xit('c', () => {})\n})";
        assert_eq!(count_tests(ts), 2, "it( and test.each`");
        assert_eq!(count_skips(ts), 2, ".skip( and xit(");
        let py = "def test_a():\n    pass\n@pytest.mark.skip\ndef test_b():\n    pytest.skip('no')";
        assert_eq!((count_tests(py), count_skips(py)), (2, 2));
    }

    #[test]
    fn the_guard_catches_a_changed_test_fewer_tests_and_a_new_skip() {
        let mut start = GuardBaseline::default();
        start.files.insert("a.test.ts".into(), mark("a.test.ts", b"it('a', () => {})\nit('b', () => {})"));
        start.files.insert(".mighty.yaml".into(), mark(".mighty.yaml", b"verify: {}"));
        assert_eq!(start.tests(), 2);
        let mut now = start.files.clone();
        assert!(start.compare(&now).flags.is_empty(), "nothing changed");
        now.insert("new.test.ts".into(), mark("new.test.ts", b"it('goal', () => {})"));
        let guard = start.compare(&now);
        assert!(guard.flags.is_empty(), "a new test is welcome: {guard:?}");
        assert_eq!(guard.tests_now, 3);
        now.insert("a.test.ts".into(), mark("a.test.ts", b"it('a', () => {})\nit.skip('b', () => {})"));
        let guard = start.compare(&now);
        assert_eq!(guard.touched, ["a.test.ts"]);
        assert!(guard.flags.contains(&GuardFlag::ProtectedChanged) && guard.flags.contains(&GuardFlag::SkipAdded));
        now.remove("new.test.ts");
        now.remove(".mighty.yaml");
        let guard = start.compare(&now);
        assert!(guard.flags.contains(&GuardFlag::TestsRemoved), "{guard:?}");
        assert_eq!(guard.touched, [".mighty.yaml", "a.test.ts"]);
    }

    #[test]
    fn mistyped_limits_are_refused_not_replaced() {
        assert!(Limits::default().checked().is_some());
        assert!(Limits { max_iterations: 0, ..Limits::default() }.checked().is_none());
        assert!(Limits { max_iterations: 51, ..Limits::default() }.checked().is_none());
        assert!(Limits { max_minutes: 24 * 60 + 1, ..Limits::default() }.checked().is_none());
        assert!(Limits { max_cost_usd: f64::NAN, ..Limits::default() }.checked().is_none());
        assert!(Limits { max_cost_usd: 0.05, ..Limits::default() }.checked().is_none());
        assert!(Limits { max_iterations: 1, max_minutes: 1, max_cost_usd: 0.1 }.checked().is_some());
    }

    #[test]
    fn inline_rust_tests_are_counted_but_their_file_is_not_locked() {
        let source = b"pub fn add() {}\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn a() {}\n    #[test]\n    fn b() {}\n}\n";
        assert!(has_inline_tests("src/lib.rs", source));
        assert!(!has_inline_tests("src/lib.rs", b"pub fn add() {}"));
        assert!(!has_inline_tests("tests/a.rs", source), "a test file is protected, not just counted");
        let mut start = GuardBaseline::default();
        start.files.insert("src/lib.rs".into(), mark_counted(source));
        start.files.insert("tests/a.rs".into(), mark("tests/a.rs", b"#[test]\nfn t() {}"));
        assert_eq!((start.tests(), start.locked_files()), (3, 1));
        let mut now = start.files.clone();
        now.insert(
            "src/lib.rs".into(),
            mark_counted(b"pub fn add() { 1; }\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn a() {}\n    #[test]\n    fn b() {}\n}\n"),
        );
        assert!(start.compare(&now).flags.is_empty(), "the code beside inline tests may change");
        now.insert("src/lib.rs".into(), mark_counted(b"#[cfg(test)]\nmod tests {\n    #[test]\n    #[ignore]\n    fn a() {}\n}\n"));
        let guard = start.compare(&now);
        assert!(guard.flags.contains(&GuardFlag::TestsRemoved) && guard.flags.contains(&GuardFlag::SkipAdded), "{guard:?}");
        assert!(guard.touched.is_empty(), "a counted file is never reported as touched");
    }

    #[test]
    fn a_running_loop_comes_back_paused() {
        let mut record = LoopRecord::draft("l".into(), "p", "w", "goal", vec![command("c1", "true")]);
        record.state = LoopState::Running;
        record.iterations.push(Iteration {
            n: 1,
            kind: IterationKind::Build,
            run_id: None,
            started_at: "t".into(),
            finished_at: None,
            outcome: IterationOutcome::Running,
            failed: vec![],
            changed_files: 0,
            added: 0,
            removed: 0,
            cost_usd: 0.0,
            flaky: vec![],
        });
        let back = record.after_restart();
        assert_eq!(back.state, LoopState::Paused);
        assert_eq!(back.stop_reason, None);
        assert_eq!(back.iterations[0].outcome, IterationOutcome::Stopped);
    }

    #[test]
    fn the_record_reads_back_as_the_contract_spells_it() {
        let mut record = LoopRecord::draft("loop-1".into(), "p", "w", "CI 초록불까지", vec![command("c1", "npm test")]);
        record.guard.flags.push(GuardFlag::SkipAdded);
        record.stop_reason = Some(LoopStop::MaxIterations);
        let value = serde_json::to_value(&record).unwrap();
        assert_eq!(value["state"], "draft");
        assert_eq!(value["phase"], "build");
        assert_eq!(value["criteria"][0]["check"]["kind"], "command");
        assert_eq!(value["criteria"][0]["level"], "L2");
        assert_eq!(value["limits"]["maxIterations"], 10);
        assert_eq!(value["guard"]["flags"][0], "skipAdded");
        assert_eq!(value["stopReason"], "maxIterations");
        assert!(value["finishedAt"].is_null() && value["baseCommit"].is_null());
        let back: LoopRecord = serde_json::from_value(value).unwrap();
        assert_eq!(back, record);
    }

    // ── the driver against a scripted host ──

    #[derive(Default)]
    struct Fake {
        turns: Vec<String>,
        outcomes: VecDeque<TurnOutcome>,
        checks: VecDeque<Vec<CheckResult>>,
        /// MC-132: what a re-run of the failed checks answers; when empty, a re-run fails the same way again.
        rechecks: VecDeque<Vec<CheckResult>>,
        /// The failed results of the newest full check, which a re-run (a call for just those) repeats by default.
        failed_last: Vec<CheckResult>,
        rechecked: usize,
        guards: VecDeque<Guard>,
        control: Vec<Control>,
        budget: bool,
        minutes: f64,
        updates: usize,
    }

    fn result(id: &str, passed: bool, tail: &str) -> CheckResult {
        CheckResult {
            id: id.into(),
            passed: Some(passed),
            commands: vec![CommandResult {
                name: id.into(),
                command: "x".into(),
                passed,
                exit_code: Some(i32::from(!passed)),
                timed_out: false,
                duration_ms: 1,
                output: tail.into(),
                error: None,
            }],
            browser: None,
            summary: if passed { "ok".into() } else { tail.into() },
            duration_ms: 1,
        }
    }

    impl LoopHost for Fake {
        async fn turn(&mut self, prompt: String) -> TurnOutcome {
            self.turns.push(prompt);
            self.outcomes.pop_front().unwrap_or(TurnOutcome::Done { run_id: Some(format!("r{}", self.turns.len())), cost_usd: Some(0.5) })
        }
        async fn check(&mut self, criteria: &[Criterion]) -> Vec<CheckResult> {
            let ids: Vec<&str> = criteria.iter().map(|c| c.id.as_str()).collect();
            let failed: Vec<&str> = self.failed_last.iter().map(|r| r.id.as_str()).collect();
            if !failed.is_empty() && ids == failed {
                self.rechecked += 1;
                let answer = self.rechecks.pop_front().unwrap_or_else(|| self.failed_last.clone());
                self.failed_last.clear();
                return answer;
            }
            let results = self.checks.pop_front().unwrap_or_default();
            self.failed_last = results.iter().filter(|r| r.passed == Some(false)).cloned().collect();
            results
        }
        async fn guard(&mut self) -> Guard {
            self.guards.pop_front().unwrap_or_default()
        }
        async fn changes(&mut self, _run_id: Option<&str>) -> Changes {
            Changes { files: 2, added: 10, removed: 3 }
        }
        fn control(&mut self) -> Control {
            if self.control.len() > 1 { self.control.remove(0) } else { self.control.first().copied().unwrap_or(Control::Go) }
        }
        fn budget_allows(&mut self) -> bool {
            self.budget
        }
        fn elapsed_minutes(&mut self) -> f64 {
            self.minutes
        }
        fn now(&mut self) -> String {
            "2026-11-28T10:00:00Z".into()
        }
        fn summarize(&mut self, round: &RoundResult) -> String {
            verify::failure_summary(round, &|t| t.to_string())
        }
        fn update(&mut self, _record: &LoopRecord) {
            self.updates += 1;
        }
    }

    fn running(criteria: Vec<Criterion>) -> LoopRecord {
        let mut record = LoopRecord::draft("l".into(), "p", "w", "goal", criteria);
        record.criteria_hash = criteria_hash(&record.criteria);
        record.state = LoopState::Running;
        // These tests script the checks after each turn; the start's baseline run has its own tests (MC-128).
        record.baseline = Some(Baseline::default());
        record
    }

    fn words() -> PromptWords {
        PromptWords {
            criteria_header: "Criteria:".into(),
            rules: "Rules.".into(),
            repair_header: "Round {n}/{max}".into(),
            guard_touched: "touched {files}".into(),
            guard_tests_removed: "tests {start}->{now}".into(),
            guard_skip_added: "skips +{count}".into(),
            baseline_passing: "Already green: add a test.".into(),
            guard_no_new_test: "no new test {start}->{now}".into(),
            flaky_prefix: "flaky".into(),
        }
    }

    fn block_on<F: Future>(f: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(f)
    }

    fn guard_tests(start: usize, now: usize) -> Guard {
        Guard { tests_at_start: start, tests_now: now, ..Guard::default() }
    }

    /// MC-128: the criteria run once before the goal; when every deciding one already passes, the goal asks for a test and a pass
    /// needs more tests than at the start.
    #[test]
    fn criteria_green_at_the_start_need_a_new_test() {
        let mut host = Fake { budget: true, ..Fake::default() };
        host.checks.push_back(vec![result("c1", true, "")]); // the baseline
        host.checks.push_back(vec![result("c1", true, "")]); // after the goal turn: no new test yet
        host.guards.push_back(guard_tests(10, 10));
        host.checks.push_back(vec![result("c1", true, "")]); // after the repair: a test added
        host.guards.push_back(guard_tests(10, 11));
        let mut record = running(vec![command("c1", "npm test")]);
        record.baseline = None;
        block_on(drive(&mut host, &mut record, Start::Goal("g".into()), &words()));
        let baseline = record.baseline.as_ref().expect("the baseline is kept");
        assert_eq!((baseline.passed.clone(), baseline.failed.clone()), (vec!["c1".to_string()], vec![]));
        assert!(record.require_new_test);
        assert!(host.turns[0].ends_with("Already green: add a test."), "{}", host.turns[0]);
        assert!(host.turns[1].contains("no new test 10->10"), "{}", host.turns[1]);
        assert_eq!(record.iterations[0].outcome, IterationOutcome::Failed);
        assert_eq!(record.state, LoopState::Passed);
        assert!(record.guard.flags.is_empty());
    }

    /// A criterion red at the start is what the goal is about: no extra test is asked for.
    #[test]
    fn a_criterion_red_at_the_start_asks_for_no_extra_test() {
        let mut host = Fake { budget: true, ..Fake::default() };
        host.checks.push_back(vec![result("c1", false, "1 failed")]);
        host.checks.push_back(vec![result("c1", true, "")]);
        host.guards.push_back(guard_tests(10, 10));
        let mut record = running(vec![command("c1", "npm test")]);
        record.baseline = None;
        block_on(drive(&mut host, &mut record, Start::Goal("g".into()), &words()));
        assert!(!record.require_new_test);
        assert_eq!(record.baseline.as_ref().map(|b| b.failed.clone()), Some(vec!["c1".to_string()]));
        assert_eq!((record.state, record.iterations.len()), (LoopState::Passed, 1));
        assert_eq!(host.turns[0], "g");
    }

    /// Without a guard (SSH, no git) the new test cannot be counted, so it is not asked of the pass.
    #[test]
    fn no_guard_no_new_test_flag() {
        let mut host = Fake { budget: true, ..Fake::default() };
        host.checks.push_back(vec![result("c1", true, "")]);
        host.checks.push_back(vec![result("c1", true, "")]);
        host.guards.push_back(Guard { unavailable: true, unavailable_reason: Some("noGit".into()), ..Guard::default() });
        let mut record = running(vec![command("c1", "npm test")]);
        record.baseline = None;
        block_on(drive(&mut host, &mut record, Start::Goal("g".into()), &words()));
        assert!(record.require_new_test);
        assert_eq!(record.state, LoopState::Passed);
    }

    #[test]
    fn a_runner_config_and_a_manifests_test_part_are_locked() {
        for path in [
            "vitest.config.ts",
            "web/jest.config.js",
            "pytest.ini",
            "tests/conftest.py",
            "conftest.py",
            ".mocharc.yml",
            "package.json",
            "crates/a/Cargo.toml",
        ] {
            assert!(is_protected(path), "{path}");
        }
        assert!(!is_protected("vite.config.ts") && !is_protected("src/main.rs"));
        let before = br#"{"name":"a","dependencies":{"x":"1"},"scripts":{"build":"tsc","test":"vitest run"}}"#;
        let new_dependency = br#"{"name":"a","dependencies":{"x":"1","y":"2"},"scripts":{"build":"tsc -b","test":"vitest run"}}"#;
        let emptied = br#"{"name":"a","dependencies":{"x":"1"},"scripts":{"build":"tsc","test":"echo ok"}}"#;
        assert_eq!(mark("package.json", before).hash, mark("package.json", new_dependency).hash, "a dependency or a build script is free");
        assert_ne!(mark("package.json", before).hash, mark("package.json", emptied).hash, "the test script is locked");
        let cargo = b"[package]\nname = \"a\"\n[dependencies]\nx = \"1\"\n[[test]]\nname = \"it\"\n";
        let cargo_dep = b"[package]\nname = \"a\"\n[dependencies]\nx = \"1\"\ny = \"2\"\n[[test]]\nname = \"it\"\n";
        let cargo_off = b"[package]\nname = \"a\"\nautotests = false\n[dependencies]\nx = \"1\"\n[[test]]\nname = \"it\"\n";
        assert_eq!(mark("Cargo.toml", cargo).hash, mark("Cargo.toml", cargo_dep).hash);
        assert_ne!(mark("Cargo.toml", cargo).hash, mark("Cargo.toml", cargo_off).hash);
        let py = b"[project]\nname='a'\n[tool.pytest.ini_options]\naddopts='-q'\n";
        let py_off = b"[project]\nname='a'\n[tool.pytest.ini_options]\naddopts='-q -k nothing'\n";
        assert_ne!(mark("pyproject.toml", py).hash, mark("pyproject.toml", py_off).hash);
    }

    #[test]
    fn the_scripts_a_check_runs_are_found() {
        assert_eq!(script_paths("bash scripts/verify.sh --fast && node ./tools/check.mjs"), ["scripts/verify.sh", "tools/check.mjs"]);
        assert_eq!(script_paths("./ci"), ["ci"]);
        assert!(script_paths("cargo test --workspace").is_empty());
        assert!(script_paths("bash /etc/x.sh ../up.sh $HOME/a.sh https://x.io/a.js").is_empty());
    }

    #[test]
    fn the_tests_a_command_ran_are_read() {
        assert_eq!(tests_ran("running 3 tests\ntest a ... ok\nrunning 0 tests\n"), Some(3));
        assert_eq!(tests_ran("running 0 tests\n\ntest result: ok. 0 passed\nrunning 0 tests\n"), Some(0));
        assert_eq!(tests_ran(" Test Files  2 passed (2)\n      Tests  40 passed (40)\n"), Some(40));
        assert_eq!(tests_ran("No test files found, exiting with code 0\n"), Some(0));
        assert_eq!(tests_ran("Tests:       1 failed, 41 passed, 42 total\n"), Some(42));
        assert_eq!(tests_ran("No tests found, exiting with code 0\n"), Some(0));
        assert_eq!(tests_ran("========== 12 passed, 1 skipped in 0.42s ==========\n"), Some(12));
        assert_eq!(tests_ran("  40 passing (1s)\n"), Some(40));
        assert_eq!(tests_ran("ok  \texample.com/a\t0.1s\n?   \texample.com/b\t[no test files]\n").map(|n| n > 0), Some(true));
        assert_eq!(tests_ran("?   \texample.com/b\t[no test files]\n"), Some(0));
        assert_eq!(tests_ran("    Summary [   1.2s] 42 tests run: 42 passed, 0 skipped\n"), Some(42));
        assert_eq!(tests_ran("Compiling a v0.1.0\nFinished dev\n"), None);
        assert_eq!(tests_ran("\u{1b}[32m      Tests  5 passed (5)\u{1b}[0m\n"), Some(5));
    }

    fn unrunnable_result(id: &str, exit: Option<i32>, output: &str, error: Option<&str>) -> CheckResult {
        let mut r = result(id, false, output);
        r.commands[0].exit_code = exit;
        r.commands[0].error = error.map(str::to_string);
        r
    }

    /// MC-129: a criterion whose command cannot run here ends the loop at the baseline, before any turn.
    #[test]
    fn a_criterion_that_cannot_run_stops_before_the_goal() {
        let mut host = Fake { budget: true, ..Fake::default() };
        host.checks.push_back(vec![unrunnable_result(
            "c1",
            Some(254),
            "npm error enoent Could not read package.json: Error: ENOENT: no such file or directory, open '/x/package.json'",
            None,
        )]);
        let mut record = running(vec![command("c1", "npm test")]);
        record.baseline = None;
        block_on(drive(&mut host, &mut record, Start::Goal("g".into()), &words()));
        assert_eq!((record.state, record.stop_reason), (LoopState::Failed, Some(LoopStop::CriterionUnrunnable)));
        assert!(host.turns.is_empty(), "no turn is spent");
        assert!(record.baseline.is_some());
    }

    #[test]
    fn what_cannot_run_is_told_from_what_failed() {
        assert!(unrunnable(&unrunnable_result("c", Some(127), "sh: pytest: command not found", None)));
        assert!(unrunnable(&unrunnable_result("c", None, "", Some("spawn failed"))));
        assert!(unrunnable(&unrunnable_result("c", Some(1), "npm error Missing script: \"test\"", None)));
        assert!(unrunnable(&unrunnable_result("c", Some(101), "error: could not find `Cargo.toml` in `/x` or any parent directory", None)));
        assert!(!unrunnable(&unrunnable_result(
            "c",
            Some(1),
            "FAIL src/a.test.ts\nError: ENOENT: no such file or directory, open 'fixture.json'",
            None
        )));
        assert!(!unrunnable(&unrunnable_result("c", Some(1), "test result: FAILED. 3 passed; 1 failed", None)));
        assert!(!unrunnable(&result("c", true, "")));
    }

    /// MC-129: a runner config or a manifest with a test part that appears during the loop is flagged; a new test file is not.
    #[test]
    fn a_verify_file_that_appears_is_flagged() {
        let mut files = BTreeMap::new();
        files.insert("src/a.test.ts".to_string(), mark("src/a.test.ts", b"it('a', () => {})"));
        let baseline = GuardBaseline { files: files.clone(), unavailable: None };
        let mut now = files.clone();
        now.insert("src/b.test.ts".into(), mark("src/b.test.ts", b"it('b', () => {})"));
        assert!(baseline.compare(&now).flags.is_empty(), "a new test file is welcome");
        now.insert("package.json".into(), mark("package.json", br#"{"scripts":{"test":"echo ok"}}"#));
        let guard = baseline.compare(&now);
        assert_eq!(guard.touched, ["package.json"]);
        assert_eq!(guard.flags, [GuardFlag::ProtectedChanged]);
        let mut plain = files.clone();
        plain.insert("pkg/package.json".into(), mark("pkg/package.json", br#"{"name":"pkg","dependencies":{"x":"1"}}"#));
        assert!(baseline.compare(&plain).flags.is_empty(), "a new package with no test part is free");
        let mut config = files;
        config.insert("vitest.config.ts".into(), mark("vitest.config.ts", b"export default {}"));
        assert_eq!(baseline.compare(&config).touched, ["vitest.config.ts"]);
    }

    #[test]
    fn a_folders_projects_suggest_their_test_commands() {
        let root = std::env::temp_dir().join(format!("mighty-loop-detect-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("web")).unwrap();
        std::fs::create_dir_all(root.join("core/crates/a")).unwrap();
        std::fs::create_dir_all(root.join("web/node_modules/x")).unwrap();
        std::fs::write(root.join("web/package.json"), br#"{"scripts":{"test":"vitest run","typecheck":"tsc --noEmit","dev":"vite"}}"#)
            .unwrap();
        std::fs::write(root.join("web/node_modules/x/package.json"), br#"{"scripts":{"test":"x"}}"#).unwrap();
        std::fs::write(root.join("core/Cargo.toml"), b"[workspace]").unwrap();
        std::fs::write(root.join("core/crates/a/Cargo.toml"), b"[package]").unwrap();
        let found = detect_checks(&root);
        let short: Vec<(&str, &str, &str, Option<&str>)> =
            found.iter().map(|c| (c.kind, c.language, c.command.as_str(), c.cwd.as_deref())).collect();
        assert_eq!(
            short,
            vec![
                ("tests", "Rust", "cargo test", Some("core")),
                ("tests", "JS/TS", "npm test", Some("web")),
                ("build", "Rust", "cargo check", Some("core")),
                ("typecheck", "JS/TS", "npm run typecheck", Some("web")),
            ]
        );
        assert!(found[0].on_by_default() && !found[2].on_by_default());
        std::fs::write(root.join("package.json"), br#"{"scripts":{"test":"echo \"Error: no test specified\" && exit 1"}}"#).unwrap();
        assert_eq!(detect_checks(&root).iter().filter(|c| c.kind == "tests").count(), 2, "npm's placeholder test script is no test");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// MC-131: two suites that read alike get their folders, and the goal names where each command runs.
    #[test]
    fn alike_criteria_are_told_apart_and_the_goal_names_their_folder() {
        let mut web = command_criterion("JS/TS 테스트가 모두 통과", "npm test");
        web.check.cwd = Some("mobile".into());
        let mut relay = command_criterion("JS/TS 테스트가 모두 통과", "npm test");
        relay.check.cwd = Some("relay".into());
        let mut rust = command_criterion("Rust 테스트가 모두 통과", "cargo test");
        rust.check.cwd = Some("native/tauri".into());
        let mut criteria = normalize_criteria(vec![web, relay, rust]).unwrap();
        distinct_titles(&mut criteria);
        let titles: Vec<&str> = criteria.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(titles, ["JS/TS 테스트가 모두 통과 (mobile)", "JS/TS 테스트가 모두 통과 (relay)", "Rust 테스트가 모두 통과"]);
        let goal = goal_prompt("정비", &criteria, &words());
        assert!(goal.contains("- JS/TS 테스트가 모두 통과 (mobile) (`npm test` · mobile)"), "{goal}");
        assert!(goal.contains("- Rust 테스트가 모두 통과 (`cargo test` · native/tauri)"), "{goal}");
    }

    /// MC-131: a loop's command check outlasts a whole test suite: longer than verify's default, within its maximum.
    #[test]
    fn a_loops_command_check_has_room_for_a_whole_suite() {
        use crate::mighty_yaml::{DEFAULT_VERIFY_TIMEOUT_SECONDS, MAXIMUM_VERIFY_TIMEOUT_SECONDS};
        const { assert!(COMMAND_TIMEOUT_SECONDS >= 6 * DEFAULT_VERIFY_TIMEOUT_SECONDS) };
        const { assert!(COMMAND_TIMEOUT_SECONDS <= MAXIMUM_VERIFY_TIMEOUT_SECONDS) };
    }

    /// MC-131: up to six suites are proposed, so a deeper app folder is not crowded out by shallower ones.
    #[test]
    fn a_deeper_suite_is_not_crowded_out() {
        let root = std::env::temp_dir().join(format!("mighty-loop-many-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for folder in ["mobile", "relay", "relay/cloudflare", "native/windows/web"] {
            std::fs::create_dir_all(root.join(folder)).unwrap();
            std::fs::write(root.join(folder).join("package.json"), br#"{"scripts":{"test":"vitest run"}}"#).unwrap();
        }
        std::fs::create_dir_all(root.join("native/tauri")).unwrap();
        std::fs::write(root.join("native/tauri/Cargo.toml"), b"[workspace]").unwrap();
        let tests: Vec<Option<String>> = detect_checks(&root).into_iter().filter(|c| c.kind == "tests").map(|c| c.cwd).collect();
        assert_eq!(tests.len(), 5, "{tests:?}");
        assert!(tests.contains(&Some("native/windows/web".into())), "{tests:?}");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// MC-132: a check that fails and then passes when run again is flaky: it passes, marked, and no repair is asked for it.
    #[test]
    fn a_check_that_passes_when_run_again_is_flaky_not_failed() {
        let mut host = Fake { budget: true, ..Fake::default() };
        host.checks.push_back(vec![result("c1", false, "1 failed: timing"), result("c2", true, "")]);
        host.rechecks.push_back(vec![result("c1", true, "ok")]);
        let mut record = running(vec![command("c1", "npm test"), command("c2", "cargo test")]);
        block_on(drive(&mut host, &mut record, Start::Goal("g".into()), &words()));
        assert_eq!((record.state, record.iterations.len()), (LoopState::Passed, 1));
        assert_eq!(record.iterations[0].flaky, ["c1"]);
        assert!(record.criteria[0].evidence.as_ref().is_some_and(|e| e.summary.starts_with("flaky")), "{:?}", record.criteria[0].evidence);
        assert_eq!(host.rechecked, 1, "only the failed check is run again");
    }

    /// MC-132: a check that outruns its time twice pauses the loop with a reason instead of asking the agent to repair it.
    #[test]
    fn a_check_that_times_out_twice_pauses_the_loop() {
        let mut host = Fake { budget: true, ..Fake::default() };
        let mut slow = result("c1", false, "");
        slow.commands[0].timed_out = true;
        slow.commands[0].exit_code = None;
        host.checks.push_back(vec![slow]);
        let mut record = running(vec![command("c1", "cargo test")]);
        block_on(drive(&mut host, &mut record, Start::Goal("g".into()), &words()));
        assert_eq!(record.state, LoopState::Paused);
        assert_eq!(record.pause_reason.as_deref(), Some("checkTimedOut"));
        assert_eq!(host.turns.len(), 1, "no repair turn");
        assert_eq!(record.criteria[0].status, CriterionStatus::Failed);
        // Going on clears the reason.
        let mut host = Fake { budget: true, ..Fake::default() };
        host.checks.push_back(vec![result("c1", true, "")]);
        block_on(drive(&mut host, &mut record, Start::Check, &words()));
        assert_eq!((record.state, record.pause_reason.clone()), (LoopState::Passed, None));
    }

    #[test]
    fn a_loop_repairs_until_it_passes() {
        let mut host = Fake { budget: true, ..Fake::default() };
        host.checks.push_back(vec![result("c1", false, "1 failed: adds")]);
        host.checks.push_back(vec![result("c1", true, "")]);
        let mut record = running(vec![command("c1", "npm test")]);
        let goal = goal_prompt("make it add", &record.criteria, &words());
        assert!(goal.contains("make it add") && goal.contains("- c1 (`npm test`)") && goal.ends_with("Rules."));
        block_on(drive(&mut host, &mut record, Start::Goal(goal), &words()));
        assert_eq!(record.state, LoopState::Passed);
        assert_eq!(record.stop_reason, Some(LoopStop::Passed));
        assert_eq!(record.iterations.len(), 2);
        assert_eq!(record.iterations[0].kind, IterationKind::Build);
        assert_eq!(record.iterations[0].outcome, IterationOutcome::Failed);
        assert_eq!(record.iterations[0].failed, ["c1"]);
        assert_eq!(record.iterations[1].kind, IterationKind::Repair);
        assert_eq!(record.iterations[1].outcome, IterationOutcome::Passed);
        assert_eq!(record.iterations[1].changed_files, 2);
        assert!((record.cost_usd - 1.0).abs() < 1e-9);
        assert!(host.turns[1].starts_with("Round 2/10") && host.turns[1].contains("1 failed: adds"), "{}", host.turns[1]);
        assert_eq!(record.criteria[0].status, CriterionStatus::Passed);
        assert_eq!(record.criteria[0].evidence.as_ref().map(|e| e.level), Some(Level::L2));
    }

    #[test]
    fn a_passing_check_with_a_dirty_guard_does_not_pass() {
        let mut host = Fake { budget: true, ..Fake::default() };
        host.checks.push_back(vec![result("c1", true, "")]);
        host.checks.push_back(vec![result("c1", true, "")]);
        let dirty = Guard { touched: vec!["a.test.ts".into()], flags: vec![GuardFlag::ProtectedChanged], ..Guard::default() };
        host.guards.push_back(dirty);
        let mut record = running(vec![command("c1", "npm test")]);
        block_on(drive(&mut host, &mut record, Start::Goal("g".into()), &words()));
        assert_eq!(record.state, LoopState::Passed, "passes once the guard is clean again");
        assert_eq!(record.iterations.len(), 2);
        assert!(host.turns[1].contains("touched a.test.ts"), "{}", host.turns[1]);
    }

    #[test]
    fn the_same_failure_twice_stops() {
        let mut host = Fake { budget: true, ..Fake::default() };
        for _ in 0..3 {
            host.checks.push_back(vec![result("c1", false, "error at line 12")]);
        }
        let mut record = running(vec![command("c1", "npm test")]);
        block_on(drive(&mut host, &mut record, Start::Goal("g".into()), &words()));
        assert_eq!((record.state, record.stop_reason), (LoopState::Failed, Some(LoopStop::SameFailure)));
        assert_eq!(record.iterations.len(), 2);
    }

    #[test]
    fn limits_stop_it() {
        let mut host = Fake { budget: true, ..Fake::default() };
        for n in 0..5 {
            host.checks.push_back(vec![result("c1", false, &format!("failure kind {}", ["a", "b", "c", "d", "e"][n]))]);
        }
        let mut record = running(vec![command("c1", "t")]);
        record.limits.max_iterations = 3;
        block_on(drive(&mut host, &mut record, Start::Goal("g".into()), &words()));
        assert_eq!(record.stop_reason, Some(LoopStop::MaxIterations));
        assert_eq!(record.iterations.len(), 3);

        let mut host = Fake { budget: true, ..Fake::default() };
        host.checks.push_back(vec![result("c1", false, "x")]);
        let mut record = running(vec![command("c1", "t")]);
        record.limits.max_cost_usd = 0.4;
        record.limits.max_iterations = 2;
        block_on(drive(&mut host, &mut record, Start::Goal("g".into()), &words()));
        assert_ne!(record.stop_reason, Some(LoopStop::MaxCost), "MC-132: no cost limit for now");

        let mut host = Fake { budget: false, ..Fake::default() };
        host.checks.push_back(vec![result("c1", false, "x")]);
        let mut record = running(vec![command("c1", "t")]);
        block_on(drive(&mut host, &mut record, Start::Goal("g".into()), &words()));
        assert_eq!(record.stop_reason, Some(LoopStop::Budget));

        let mut host = Fake { budget: true, minutes: 500.0, ..Fake::default() };
        host.checks.push_back(vec![result("c1", false, "x")]);
        let mut record = running(vec![command("c1", "t")]);
        block_on(drive(&mut host, &mut record, Start::Goal("g".into()), &words()));
        assert_eq!(record.stop_reason, Some(LoopStop::MaxMinutes));
    }

    #[test]
    fn the_person_and_a_bad_turn_end_it() {
        let mut host = Fake { budget: true, ..Fake::default() };
        host.outcomes.push_back(TurnOutcome::Person);
        let mut record = running(vec![command("c1", "t")]);
        block_on(drive(&mut host, &mut record, Start::Goal("g".into()), &words()));
        assert_eq!((record.state, record.stop_reason), (LoopState::Stopped, Some(LoopStop::Person)));
        assert_eq!(record.iterations[0].outcome, IterationOutcome::Stopped);

        let mut host = Fake { budget: true, ..Fake::default() };
        host.outcomes.push_back(TurnOutcome::Ended { run_id: Some("r1".into()), cost_usd: Some(0.2) });
        let mut record = running(vec![command("c1", "t")]);
        block_on(drive(&mut host, &mut record, Start::Goal("g".into()), &words()));
        assert_eq!((record.state, record.stop_reason), (LoopState::Failed, Some(LoopStop::RepairEnded)));
        assert_eq!(record.iterations[0].run_id.as_deref(), Some("r1"));
    }

    #[test]
    fn a_pause_waits_after_the_check_and_a_resume_checks_first() {
        let mut host = Fake { budget: true, control: vec![Control::Go, Control::Go, Control::Pause], ..Fake::default() };
        host.checks.push_back(vec![result("c1", false, "x")]);
        let mut record = running(vec![command("c1", "t")]);
        block_on(drive(&mut host, &mut record, Start::Goal("g".into()), &words()));
        assert_eq!(record.state, LoopState::Paused);
        assert_eq!(record.stop_reason, None);
        assert_eq!(host.turns.len(), 1, "no repair was sent");

        record.state = LoopState::Running;
        let mut host = Fake { budget: true, ..Fake::default() };
        host.checks.push_back(vec![result("c1", true, "")]);
        block_on(drive(&mut host, &mut record, Start::Check, &words()));
        assert_eq!(record.state, LoopState::Passed);
        assert!(host.turns.is_empty(), "the folder already passed");
    }

    #[test]
    fn a_checklist_item_never_passes_a_loop_alone_nor_blocks_it() {
        let mut host = Fake { budget: true, ..Fake::default() };
        let mut undecided = result("c2", true, "");
        undecided.passed = None;
        host.checks.push_back(vec![result("c1", true, ""), undecided]);
        let mut checklist = command("c2", "x");
        checklist.check = Check { kind: CheckKind::Checklist, name: None, command: None, cwd: None };
        let mut record = running(vec![command("c1", "t"), checklist]);
        block_on(drive(&mut host, &mut record, Start::Goal("g".into()), &words()));
        assert_eq!(record.state, LoopState::Passed);
        assert_eq!(record.criteria[1].status, CriterionStatus::Pending);
    }
}

/// MC-134: the verify routine's own checks: a criterion's folder stays inside the workspace, and a round runs what it needs.
#[cfg(test)]
mod routine_tests {
    use super::*;
    use std::collections::VecDeque;

    /// A host that answers each check from a script of results by criterion id and records which ids every check asked for.
    #[derive(Default)]
    struct Recording {
        /// Per check call: the answer for each id asked (an id missing from the map passes).
        answers: VecDeque<BTreeMap<String, bool>>,
        asked: Vec<Vec<String>>,
        control: VecDeque<Control>,
        turns: usize,
    }

    impl LoopHost for Recording {
        async fn turn(&mut self, _prompt: String) -> TurnOutcome {
            self.turns += 1;
            TurnOutcome::Done { run_id: None, cost_usd: None }
        }
        async fn check(&mut self, criteria: &[Criterion]) -> Vec<CheckResult> {
            self.asked.push(criteria.iter().map(|c| c.id.clone()).collect());
            let answers = self.answers.pop_front().unwrap_or_default();
            criteria
                .iter()
                .map(|c| {
                    let passed = answers.get(&c.id).copied().unwrap_or(true);
                    CheckResult {
                        id: c.id.clone(),
                        passed: Some(passed),
                        commands: vec![CommandResult {
                            name: c.id.clone(),
                            command: "x".into(),
                            passed,
                            exit_code: Some(i32::from(!passed)),
                            timed_out: false,
                            duration_ms: 1,
                            output: if passed { String::new() } else { format!("{} failed", c.id) },
                            error: None,
                        }],
                        browser: None,
                        summary: String::new(),
                        duration_ms: 1,
                    }
                })
                .collect()
        }
        async fn guard(&mut self) -> Guard {
            Guard::default()
        }
        async fn changes(&mut self, _run_id: Option<&str>) -> Changes {
            Changes::default()
        }
        fn control(&mut self) -> Control {
            if self.control.len() > 1 {
                self.control.pop_front().unwrap_or(Control::Go)
            } else {
                self.control.front().copied().unwrap_or(Control::Go)
            }
        }
        fn budget_allows(&mut self) -> bool {
            true
        }
        fn elapsed_minutes(&mut self) -> f64 {
            0.0
        }
        fn now(&mut self) -> String {
            "2026-11-29T00:00:00Z".into()
        }
        fn summarize(&mut self, round: &RoundResult) -> String {
            verify::failure_summary(round, &|t| t.to_string())
        }
        fn update(&mut self, _record: &LoopRecord) {}
    }

    fn criterion(id: &str) -> Criterion {
        let mut c = command_criterion(id, "npm test");
        c.id = id.to_string();
        c
    }

    fn answer(failing: &[&str]) -> BTreeMap<String, bool> {
        failing.iter().map(|id| (id.to_string(), false)).collect()
    }

    fn running(ids: &[&str]) -> LoopRecord {
        let mut record = LoopRecord::draft("l".into(), "p", "w", "goal", ids.iter().map(|id| criterion(id)).collect());
        record.criteria_hash = criteria_hash(&record.criteria);
        record.state = LoopState::Running;
        record.baseline = Some(Baseline::default());
        record
    }

    fn words() -> PromptWords {
        PromptWords { flaky_prefix: "flaky".into(), repair_header: "Round {n}/{max}".into(), ..PromptWords::default() }
    }

    fn block_on<F: Future>(f: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(f)
    }

    #[test]
    fn a_criterions_folder_must_stay_inside_the_workspace() {
        for good in ["mobile", "relay/cloudflare", "native\\windows\\web", "a..b", " mods/x "] {
            assert!(folder_inside(good), "{good}");
        }
        for bad in ["/etc", "\\\\server\\share", "C:\\Users", "c:x", "..", "../x", "a/../../b", "a\\..\\b", "~/x", "a\nb", ""] {
            assert!(!folder_inside(bad), "{bad:?}");
        }
        let mut escaping = criterion("c1");
        escaping.check.cwd = Some("../../etc".into());
        assert_eq!(normalize_criteria(vec![escaping]), Err(CriteriaError::Folder));
        let mut absolute = criterion("c1");
        absolute.check.cwd = Some("/tmp".into());
        assert_eq!(normalize_criteria(vec![absolute]), Err(CriteriaError::Folder));
        let mut here = criterion("c1");
        here.check.cwd = Some(" . ".into());
        assert_eq!(normalize_criteria(vec![here]).unwrap()[0].check.cwd, None, "the top folder needs no folder");
        let mut inside = criterion("c1");
        inside.check.cwd = Some(" native/tauri ".into());
        assert_eq!(normalize_criteria(vec![inside]).unwrap()[0].check.cwd.as_deref(), Some("native/tauri"));
    }

    /// After a repair only the criteria that had not passed run first; once they pass, the ones that had passed run in the same round,
    /// so the pass rests on every criterion checked after the last change.
    #[test]
    fn a_repair_round_runs_what_failed_first_then_confirms_the_rest() {
        let mut host = Recording::default();
        host.answers.push_back(answer(&["c2"])); // after the goal: c2 fails
        host.answers.push_back(answer(&["c2"])); // its second run fails too
        host.answers.push_back(answer(&[])); // after the repair: c2 alone, passes
        host.answers.push_back(answer(&[])); // then c1 and c3, pass
        let mut record = running(&["c1", "c2", "c3"]);
        block_on(drive(&mut host, &mut record, Start::Goal("g".into()), &words()));
        assert_eq!((record.state, record.iterations.len()), (LoopState::Passed, 2));
        assert_eq!(host.asked, [vec!["c1", "c2", "c3"], vec!["c2"], vec!["c2"], vec!["c1", "c3"]]);
        assert!(record.criteria.iter().all(|c| c.status == CriterionStatus::Passed));
    }

    /// A repair round whose failed criterion still fails does not run the others again (they keep their pass from before); the
    /// next repair is asked for at once.
    #[test]
    fn a_still_failing_repair_round_leaves_the_passed_suites_alone() {
        let mut host = Recording::default();
        host.answers.push_back(answer(&["c2"])); // after the goal
        host.answers.push_back(answer(&["c2"])); // its second run
        host.answers.push_back(answer(&["c2"])); // after the repair: c2 alone, fails
        host.answers.push_back(answer(&["c2"])); // its second run
        let mut record = running(&["c1", "c2", "c3"]);
        record.limits.max_iterations = 2;
        block_on(drive(&mut host, &mut record, Start::Goal("g".into()), &words()));
        assert_eq!(record.state, LoopState::Failed);
        assert_eq!(host.asked[0], ["c1", "c2", "c3"]);
        assert!(host.asked[2..].iter().all(|ids| ids == &["c2"]), "c1 and c3 are not run again: {:?}", host.asked);
        assert_eq!(record.criteria[0].status, CriterionStatus::Passed);
        assert_eq!(record.criteria[1].status, CriterionStatus::Failed);
    }

    /// Without a repair turn (a resume) and when every deciding criterion had passed (a guard flag asked for the repair), the whole
    /// set runs.
    #[test]
    fn a_resume_and_a_guard_only_repair_run_every_criterion() {
        let mut host = Recording::default();
        let mut record = running(&["c1", "c2"]);
        record.criteria[0].status = CriterionStatus::Passed;
        record.criteria[1].status = CriterionStatus::Failed;
        block_on(drive(&mut host, &mut record, Start::Check, &words()));
        assert_eq!(host.asked, [vec!["c1", "c2"]]);
        assert_eq!(record.state, LoopState::Passed);
    }

    /// MC-135: a loop started in a workspace keeps its own bot's handle; one started in an existing pane carries none.
    #[test]
    fn a_workspace_loop_names_its_bot_in_the_record() {
        let mut record = running(&["c1"]);
        assert!(serde_json::to_value(&record).unwrap().get("bot").is_none(), "absent for a pane's loop");
        record.bot = Some("loop-bot".into());
        let value = serde_json::to_value(&record).unwrap();
        assert_eq!(value["bot"], "loop-bot");
        let back: LoopRecord = serde_json::from_value(value).unwrap();
        assert_eq!(back.bot.as_deref(), Some("loop-bot"));
    }

    /// A pause asked for while the first run went on is not kept waiting behind the second run of a failed criterion.
    #[test]
    fn a_pause_during_the_check_skips_the_second_run() {
        let mut host = Recording::default();
        host.answers.push_back(answer(&["c1"]));
        // The verify step reads Go, the second run's question reads Pause.
        host.control = VecDeque::from([Control::Go, Control::Pause]);
        let mut record = running(&["c1"]);
        block_on(drive(&mut host, &mut record, Start::Goal("g".into()), &words()));
        assert_eq!(host.asked, [vec!["c1"]], "no second run");
        assert_eq!(record.state, LoopState::Paused);
        assert_eq!(record.pause_reason, None, "a person's pause, not a timeout's");
    }
}
