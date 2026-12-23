//! MC-71: the new-bot wizard. The page draws it (shell/BotWizard.tsx): a gallery of templates first, then where and who, when and how
//! much, and a last look; ⚡ makes the template's bot at once. The host gives the page what it picks from (`botWizard`) and makes the
//! bot it asked for (`botWizardCreate`) from the same spec the CLI and the agents' `create_bot` use.
//!
//! MC-99: three recipes set up a whole rule (its source, `where`, `do`, `with` and `policy`): CI 고치미 (개발) develops a fix of a
//! failed CI on main and opens a pull request, once per run; MightyWork 릴리스 봇 runs `/release {{task.version}}` when a task
//! titled `vX.Y.Z 릴리스` moves to todo, after the person's approval, once per task; MightyWork 개발 봇 develops a task labelled
//! `bot:dev` when it moves to todo and opens a pull request. The 언제 step shows each trigger's rule and lets the person change
//! its conditions, action and policy (`rules`); a MightyWork recipe asks for the project's key (`project`).
//!
//! MC-101: ten templates, each a distinct trigger or schedule; the near-duplicates became examples of the one they shared it with
//! (`examples`: other instructions and another request, nothing else). The 지침과 요청 step right after the gallery shows both,
//! filled in and editable, with the examples as chips; the request it sends (`prompt`) is every job's, unless the 언제 step gives
//! one job its own. `vars` names the event values a request may use.
//!
//! MC-104: the 언제 step shows every job as one card, a trigger's conditions as plain chips; a template job says what it watches
//! (`source`), and an added trigger carries a rule of its own (`extra[].rule`: its conditions, action and policy) like a
//! template's. Another bot's request failing may wake one (`extra[].on`), and a MightyWork project's tasks may be added
//! (`kind: mightywork`, the preset's MCP source).

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use mighty_core::automation::condition::{Condition, Op};
use mighty_core::automation::folder_watch;
use mighty_core::automation::mcp_watch;
use mighty_core::automation::policy::{OncePer, Policy};
use mighty_core::automation::spec::{ActionKind, BotOutcome, GitHubEvent, TriggerSource, With};
use mighty_core::automation::web_watch::{self, WebMode};
use mighty_core::bot_risk::EasyPermission;
use mighty_core::bot_spec::{BotSchedule, BotSpec, BotTrigger};
use mighty_core::locale::Locale;
use serde_json::{Value, json};

use crate::host::{Host, Registry};
use crate::methods::text as arg;

/// MC-179 review #7: host-side registry of folders explicitly approved via the native OS folder picker (or wizard Dry Run),
/// so `botWizardCreate` never trusts arbitrary `pickedFolder` paths sent by the web page.
const APPROVED_PICKED_TTL: Duration = Duration::from_secs(30 * 60);
const APPROVED_PICKED_MAX: usize = 32;
static APPROVED_PICKED_FOLDERS: LazyLock<Mutex<VecDeque<(PathBuf, Instant)>>> = LazyLock::new(Default::default);

fn canonical_existing_dir(path: &Path) -> Option<PathBuf> {
    if !path.is_absolute() {
        return None;
    }
    let meta = std::fs::symlink_metadata(path).ok()?;
    if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
        return None;
    }
    let canon = std::fs::canonicalize(path).ok()?;
    canon.is_dir().then_some(canon)
}

/// Records a folder returned by the native OS folder picker so a subsequent wizard Dry Run or `botWizardCreate` may reuse it.
pub fn remember_picked_folder(path: &Path) {
    let Some(canon) = canonical_existing_dir(path) else { return };
    let now = Instant::now();
    let mut list = APPROVED_PICKED_FOLDERS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    list.retain(|(p, at)| now.duration_since(*at) <= APPROVED_PICKED_TTL && p != &canon);
    list.push_back((canon, now));
    while list.len() > APPROVED_PICKED_MAX {
        list.pop_front();
    }
}

/// Validates a `pickedFolder` string from the page against the host-recorded picker registry (never trusting unapproved paths).
pub fn is_approved_picked_folder(raw: &str) -> Option<PathBuf> {
    let canon = canonical_existing_dir(Path::new(raw))?;
    let now = Instant::now();
    let mut list = APPROVED_PICKED_FOLDERS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    list.retain(|(_, at)| now.duration_since(*at) <= APPROVED_PICKED_TTL);
    list.iter().any(|(p, _)| p == &canon).then_some(canon)
}

/// Consumes a host-approved `pickedFolder` for `botWizardCreate`.
pub fn take_approved_picked_folder(raw: &str) -> Option<PathBuf> {
    let canon = canonical_existing_dir(Path::new(raw))?;
    let now = Instant::now();
    let mut list = APPROVED_PICKED_FOLDERS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    list.retain(|(_, at)| now.duration_since(*at) <= APPROVED_PICKED_TTL);
    let pos = list.iter().position(|(p, _)| p == &canon)?;
    list.remove(pos);
    Some(canon)
}

/// What a template needs from the person beyond a name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Needs {
    Nothing,
    /// A GitHub repository (`owner/name`): a workspace bot may leave it to its workspace's.
    Repo,
    /// A command (its hint's locale key): the check a standing order runs.
    Command(&'static str),
    /// MC-99: a MightyWork project's key (`MC`), the project its MCP source watches.
    Project,
}

/// MC-99: a recipe's whole rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recipe {
    /// CI failed on main: develop the fix and open a pull request, once per run.
    CiDevelop,
    /// A MightyWork task `vX.Y.Z 릴리스` moved to todo: run `/release {{task.version}}` once approved, once per task.
    Release,
    /// A MightyWork task labelled `bot:dev` moved to todo: develop it and open a pull request, once per task.
    TaskDevelop,
    /// MC-236: a loop was merged (`loop.merged`): check the main project's release readiness (changelog draft, version, checklist),
    /// once per loop and at most a few a day, so a release bot can never feed on itself.
    LoopRelease,
}

/// MC-99: the release recipe's title condition.
pub const RELEASE_TITLE: &str = r"^v?\d+\.\d+\.\d+ 릴리[스즈]";
/// MC-236: the automation event a merged loop sends, and the most release checks it may start a day (a loop-driven bot's own merge
/// could otherwise start another check without end).
pub const LOOP_MERGED_EVENT: &str = "loop.merged";
pub const LOOP_RELEASE_DAILY_CAP: u32 = 10;
/// MC-99: the label the develop recipe takes.
pub const DEV_LABEL: &str = "bot:dev";

/// MC-99: a MightyWork project's key as the wizard takes it: 1 to 32 of letters, digits, `-` and `_`.
pub fn valid_project(key: &str) -> bool {
    let key = key.trim();
    !key.is_empty() && key.len() <= 32 && key.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
}

/// MC-99: the MightyWork preset's MCP source for the project `key`.
fn mightywork_source(project: &str) -> TriggerSource {
    let preset = mcp_watch::preset("mightywork").expect("the mightywork preset");
    let mut args = preset.args.clone();
    args["project"] = Value::String(project.trim().to_string());
    TriggerSource::Mcp {
        server: preset.server.to_string(),
        tool: preset.tool.to_string(),
        args,
        every_minutes: mcp_watch::DEFAULT_MCP_MINUTES,
        item: Box::new(preset.item.clone()),
        preset: Some(preset.name.to_string()),
        allow_write: false,
    }
}

impl Recipe {
    /// Its trigger: the source (`repo` a GitHub one's, `project` a MightyWork one's), its conditions, action and policy, asking
    /// `prompt`.
    pub fn trigger(self, repo: Option<String>, project: &str, prompt: String) -> BotTrigger {
        let once = Policy { once_per: Some(OncePer::Subject), ..Policy::default() };
        let stage_to_todo =
            vec![Condition::new("type", Op::Eq, "mightywork.task.stage_changed"), Condition::new("task.to", Op::Eq, "todo")];
        match self {
            Recipe::LoopRelease => BotTrigger {
                // Only a merge into the main line is a release question; an event without the field still passes.
                conditions: vec![Condition::new("data.baseBranch", Op::Eq, "main").if_present()],
                policy: Policy { once_per: Some(OncePer::Subject), daily_cap: Some(LOOP_RELEASE_DAILY_CAP), ..Policy::default() },
                ..BotTrigger::ask(TriggerSource::Event { name: LOOP_MERGED_EVENT.into() }, prompt)
            },
            Recipe::CiDevelop => BotTrigger {
                conditions: vec![Condition::new("base", Op::Eq, "main").if_present()],
                kind: ActionKind::Develop,
                with: With { pr: Some(true), ..With::default() },
                policy: once,
                ..BotTrigger::ask(TriggerSource::Github { events: vec![GitHubEvent::CiFailed], repo }, prompt)
            },
            Recipe::Release => BotTrigger {
                conditions: [stage_to_todo, vec![Condition::new("task.title", Op::Matches, RELEASE_TITLE)]].concat(),
                kind: ActionKind::Run,
                with: With { command: Some("/release {{task.version}}".into()), ..With::default() },
                policy: Policy { approve: Some(true), ..once },
                ..BotTrigger::ask(mightywork_source(project), prompt)
            },
            Recipe::TaskDevelop => BotTrigger {
                conditions: [stage_to_todo, vec![Condition::new("task.tags", Op::Has, DEV_LABEL)]].concat(),
                kind: ActionKind::Develop,
                with: With { pr: Some(true), ..With::default() },
                policy: once,
                ..BotTrigger::ask(mightywork_source(project), prompt)
            },
        }
    }
}

/// MC-99: a trigger's rule as the 언제 step edits it: its conditions, what it does and its policy.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Rule {
    #[serde(default, rename = "where")]
    pub conditions: Vec<Condition>,
    #[serde(default, rename = "do")]
    pub kind: ActionKind,
    #[serde(default)]
    pub with: With,
    #[serde(default)]
    pub policy: Policy,
}

impl Rule {
    pub fn of(trigger: &BotTrigger) -> Rule {
        Rule { conditions: trigger.conditions.clone(), kind: trigger.kind, with: trigger.with.clone(), policy: trigger.policy.clone() }
    }

    /// `trigger` with this rule.
    fn apply(&self, trigger: &mut BotTrigger) {
        trigger.conditions = self.conditions.clone();
        trigger.kind = self.kind;
        trigger.with = self.with.clone();
        trigger.policy = self.policy.clone();
    }
}

/// One schedule or trigger a template starts with, and the words saying when.
#[derive(Debug, Clone, Copy)]
pub enum JobDef {
    Github(GitHubEvent, &'static str),
    Cron(&'static str, &'static str),
    Event(&'static str, &'static str),
    /// A standing order on the command the person gives.
    Standing(&'static str),
    /// MC-99: a recipe's whole rule.
    Recipe(Recipe, &'static str),
}

impl JobDef {
    /// A schedule's cron line (the wizard lets the person change its time); None for a trigger.
    fn cron(self) -> Option<&'static str> {
        match self {
            JobDef::Cron(cron, _) => Some(cron),
            _ => None,
        }
    }

    /// MC-104: what it watches, for the 언제 step's card and its condition chips (null for a schedule).
    fn source(self) -> Value {
        match self {
            JobDef::Github(event, _) => json!({ "kind": "github", "event": event.name() }),
            JobDef::Recipe(Recipe::CiDevelop, _) => json!({ "kind": "github", "event": GitHubEvent::CiFailed.name() }),
            JobDef::Recipe(Recipe::LoopRelease, _) => json!({ "kind": "event", "name": LOOP_MERGED_EVENT }),
            JobDef::Recipe(Recipe::Release | Recipe::TaskDevelop, _) => json!({ "kind": "mcp", "preset": "mightywork" }),
            JobDef::Event(name, _) => json!({ "kind": "event", "name": name }),
            JobDef::Standing(_) => json!({ "kind": "standing" }),
            JobDef::Cron(..) => Value::Null,
        }
    }

    fn when(self) -> &'static str {
        match self {
            JobDef::Github(_, when) | JobDef::Cron(_, when) | JobDef::Event(_, when) | JobDef::Standing(when) | JobDef::Recipe(_, when) => {
                when
            }
        }
    }
}

/// MC-101: an example of a template: other instructions and another request (its locale keys) for the same schedule or trigger,
/// a chip of the 지침과 요청 step that fills both. `prompt` is empty for one that leaves the request as it is.
#[derive(Debug)]
pub struct ExampleDef {
    pub id: &'static str,
    pub label: &'static str,
    pub instructions: &'static str,
    pub prompt: &'static str,
}

/// A template of the wizard's gallery.
#[derive(Debug)]
pub struct TemplateDef {
    pub id: &'static str,
    pub icon: &'static str,
    pub category: &'static str,
    pub label: &'static str,
    pub what: &'static str,
    pub instructions: &'static str,
    pub prompt: &'static str,
    pub needs: Needs,
    pub jobs: &'static [JobDef],
    /// MC-101: its examples, the template's own first (none when it has no other).
    pub examples: &'static [ExampleDef],
    /// MC-101: the event values its request may use (`{{pr.title}}`), shown under the 요청 box; none for a schedule.
    pub vars: &'static [&'static str],
    /// MC-176/177: safe default permission preset applied by quick create and suggested for this template.
    pub default_preset: EasyPermission,
}

/// The gallery's categories, in order (MC-176: everyday categories first, then developer categories).
pub const CATEGORIES: [&str; 6] = [
    "bot.wizard.category.docs",
    "bot.wizard.category.research",
    "bot.wizard.category.review",
    "bot.wizard.category.release",
    "bot.wizard.category.watch",
    "bot.wizard.category.other",
];

/// MC-101: the values a pull request's event carries, and every trigger's envelope subject.
const PR_VARS: &[&str] = &["pr.title", "pr.author", "pr.url", "pr.branch", "pr.number", "event.subject"];
/// MC-236: the values a loop's event (`loop.passed`, `loop.merged`) carries.
const LOOP_VARS: &[&str] = &["data.title", "data.workspace", "data.baseBranch", "data.mergedCommit", "data.branch", "event.subject"];
/// MC-101: the values a MightyWork task's event carries.
const TASK_VARS: &[&str] = &["task.key", "task.title", "task.version", "task.url", "event.subject"];

/// The templates, in the gallery's order (MC-176: everyday templates first, developer templates next, 빈 봇 last).
pub const TEMPLATES: [TemplateDef; 18] = [
    // MC-176: everyday templates for both developers and non-developers.
    TemplateDef {
        id: "meetingNotes",
        icon: "📝",
        category: "bot.wizard.category.docs",
        label: "bot.template.meetingNotes",
        what: "bot.template.meetingNotes.what",
        instructions: "bot.template.meetingNotes.instructions",
        prompt: "",
        needs: Needs::Nothing,
        jobs: &[],
        examples: &[],
        vars: &[],
        default_preset: EasyPermission::ReadOnly,
    },
    TemplateDef {
        id: "folderOrganize",
        icon: "🗂",
        category: "bot.wizard.category.docs",
        label: "bot.template.folderOrganize",
        what: "bot.template.folderOrganize.what",
        instructions: "bot.template.folderOrganize.instructions",
        prompt: "bot.template.folderOrganize.prompt",
        needs: Needs::Nothing,
        jobs: &[JobDef::Cron("0 18 * * 5", "bot.wizard.when.friday18")],
        examples: &[],
        vars: &[],
        default_preset: EasyPermission::FolderOnly,
    },
    TemplateDef {
        id: "expenseTable",
        icon: "🧾",
        category: "bot.wizard.category.docs",
        label: "bot.template.expenseTable",
        what: "bot.template.expenseTable.what",
        instructions: "bot.template.expenseTable.instructions",
        prompt: "",
        needs: Needs::Nothing,
        jobs: &[],
        examples: &[],
        vars: &[],
        default_preset: EasyPermission::FolderOnly,
    },
    TemplateDef {
        id: "writingHelper",
        icon: "✍️",
        category: "bot.wizard.category.docs",
        label: "bot.template.writingHelper",
        what: "bot.template.writingHelper.what",
        instructions: "bot.template.writingHelper.instructions",
        prompt: "",
        needs: Needs::Nothing,
        jobs: &[],
        examples: &[
            ExampleDef {
                id: "writingPolish",
                label: "bot.template.writingHelper",
                instructions: "bot.template.writingHelper.instructions",
                prompt: "",
            },
            ExampleDef {
                id: "writingEmail",
                label: "bot.example.writingEmail",
                instructions: "bot.example.writingEmail.instructions",
                prompt: "",
            },
            ExampleDef {
                id: "writingTranslate",
                label: "bot.example.writingTranslate",
                instructions: "bot.example.writingTranslate.instructions",
                prompt: "",
            },
        ],
        vars: &[],
        default_preset: EasyPermission::ReadOnly,
    },
    TemplateDef {
        id: "studyNotes",
        icon: "📚",
        category: "bot.wizard.category.docs",
        label: "bot.template.studyNotes",
        what: "bot.template.studyNotes.what",
        instructions: "bot.template.studyNotes.instructions",
        prompt: "",
        needs: Needs::Nothing,
        jobs: &[],
        examples: &[],
        vars: &[],
        default_preset: EasyPermission::ReadOnly,
    },
    TemplateDef {
        id: "dailyBriefing",
        icon: "☀️",
        category: "bot.wizard.category.research",
        label: "bot.template.dailyBriefing",
        what: "bot.template.dailyBriefing.what",
        instructions: "bot.example.dailyMorning.instructions",
        prompt: "bot.example.dailyMorning.prompt",
        needs: Needs::Nothing,
        jobs: &[JobDef::Cron("0 8 * * 1-5", "bot.wizard.when.weekdays8")],
        examples: &[
            ExampleDef {
                id: "dailyMorning",
                label: "bot.example.dailyMorning",
                instructions: "bot.example.dailyMorning.instructions",
                prompt: "bot.example.dailyMorning.prompt",
            },
            ExampleDef {
                id: "dailyWrapUp",
                label: "bot.example.dailyWrapUp",
                instructions: "bot.example.dailyWrapUp.instructions",
                prompt: "bot.example.dailyWrapUp.prompt",
            },
            ExampleDef {
                id: "dailyWeekly",
                label: "bot.example.dailyWeekly",
                instructions: "bot.example.dailyWeekly.instructions",
                prompt: "bot.example.dailyWeekly.prompt",
            },
        ],
        vars: &[],
        default_preset: EasyPermission::ReadOnly,
    },
    TemplateDef {
        id: "topicBriefing",
        icon: "📰",
        category: "bot.wizard.category.research",
        label: "bot.template.topicBriefing",
        what: "bot.template.topicBriefing.what",
        instructions: "bot.template.topicBriefing.instructions",
        prompt: "bot.template.topicBriefing.prompt",
        needs: Needs::Nothing,
        jobs: &[JobDef::Cron("0 9 * * 1-5", "bot.wizard.when.weekdays9")],
        examples: &[],
        vars: &[],
        default_preset: EasyPermission::ReadOnly,
    },
    TemplateDef {
        id: "prReviewer",
        icon: "🔍",
        category: "bot.wizard.category.review",
        label: "bot.template.prReviewer",
        what: "bot.template.prReviewer.what",
        instructions: "bot.template.prReviewer.instructions",
        prompt: "bot.template.prReviewer.prompt",
        needs: Needs::Repo,
        jobs: &[
            JobDef::Github(GitHubEvent::PrOpened, "bot.wizard.when.prOpened"),
            JobDef::Github(GitHubEvent::ReviewRequested, "bot.wizard.when.reviewRequested"),
        ],
        examples: &[
            ExampleDef {
                id: "prReviewer",
                label: "bot.template.prReviewer",
                instructions: "bot.template.prReviewer.instructions",
                prompt: "bot.template.prReviewer.prompt",
            },
            ExampleDef {
                id: "tests",
                label: "bot.example.tests",
                instructions: "bot.example.tests.instructions",
                prompt: "bot.example.tests.prompt",
            },
        ],
        vars: PR_VARS,
        default_preset: EasyPermission::ReadOnly,
    },
    // MC-101: PR merged, a security check by default; docs keeper an example.
    TemplateDef {
        id: "afterMerge",
        icon: "🔀",
        category: "bot.wizard.category.review",
        label: "bot.template.afterMerge",
        what: "bot.template.afterMerge.what",
        instructions: "bot.example.security.instructions",
        prompt: "bot.example.security.prompt",
        needs: Needs::Repo,
        jobs: &[JobDef::Github(GitHubEvent::PrMerged, "bot.wizard.when.prMerged")],
        examples: &[
            ExampleDef {
                id: "security",
                label: "bot.example.security",
                instructions: "bot.example.security.instructions",
                prompt: "bot.example.security.prompt",
            },
            ExampleDef {
                id: "docs",
                label: "bot.example.docs",
                instructions: "bot.example.docs.instructions",
                prompt: "bot.example.docs.prompt",
            },
        ],
        vars: PR_VARS,
        default_preset: EasyPermission::ReadOnly,
    },
    TemplateDef {
        id: "issueTriage",
        icon: "🏷",
        category: "bot.wizard.category.review",
        label: "bot.template.issueTriage",
        what: "bot.template.issueTriage.what",
        instructions: "bot.template.issueTriage.instructions",
        prompt: "bot.template.issueTriage.prompt",
        needs: Needs::Repo,
        jobs: &[JobDef::Github(GitHubEvent::IssueOpened, "bot.wizard.when.issueOpened")],
        examples: &[],
        vars: &["issue.title", "issue.author", "issue.url", "issue.number", "event.subject"],
        default_preset: EasyPermission::ReadOnly,
    },
    // MC-99: the recipes.
    TemplateDef {
        id: "ciDevelop",
        icon: "🧰",
        category: "bot.wizard.category.review",
        label: "bot.template.ciDevelop",
        what: "bot.template.ciDevelop.what",
        instructions: "bot.template.ciDevelop.instructions",
        prompt: "bot.template.ciDevelop.prompt",
        needs: Needs::Repo,
        jobs: &[JobDef::Recipe(Recipe::CiDevelop, "bot.wizard.when.ciFailedMain")],
        examples: &[],
        vars: &["ci.name", "ci.branch", "ci.title", "ci.url", "event.subject"],
        default_preset: EasyPermission::FolderOnly,
    },
    TemplateDef {
        id: "afterRelease",
        icon: "✅",
        category: "bot.wizard.category.release",
        label: "bot.template.afterRelease",
        what: "bot.template.afterRelease.what",
        instructions: "bot.template.afterRelease.instructions",
        prompt: "bot.template.afterRelease.prompt",
        needs: Needs::Nothing,
        jobs: &[JobDef::Event("release.done", "bot.wizard.when.releaseDone")],
        examples: &[
            ExampleDef {
                id: "afterRelease",
                label: "bot.template.afterRelease",
                instructions: "bot.template.afterRelease.instructions",
                prompt: "bot.template.afterRelease.prompt",
            },
            ExampleDef {
                id: "releaseNotes",
                label: "bot.example.releaseNotes",
                instructions: "bot.example.releaseNotes.instructions",
                prompt: "bot.example.releaseNotes.prompt",
            },
        ],
        vars: &["data.version", "event.subject"],
        default_preset: EasyPermission::ReadOnly,
    },
    // MC-236: a merged loop asks for the main project's release check.
    TemplateDef {
        id: "loopRelease",
        icon: "📦",
        category: "bot.wizard.category.release",
        label: "bot.template.loopRelease",
        what: "bot.template.loopRelease.what",
        instructions: "bot.template.loopRelease.instructions",
        prompt: "bot.template.loopRelease.prompt",
        needs: Needs::Nothing,
        jobs: &[JobDef::Recipe(Recipe::LoopRelease, "bot.wizard.when.loopMerged")],
        examples: &[],
        vars: LOOP_VARS,
        default_preset: EasyPermission::ReadOnly,
    },
    TemplateDef {
        id: "mwRelease",
        icon: "🚀",
        category: "bot.wizard.category.release",
        label: "bot.template.mwRelease",
        what: "bot.template.mwRelease.what",
        instructions: "bot.template.mwRelease.instructions",
        prompt: "bot.template.mwRelease.prompt",
        needs: Needs::Project,
        jobs: &[JobDef::Recipe(Recipe::Release, "bot.wizard.when.releaseTodo")],
        examples: &[],
        vars: TASK_VARS,
        default_preset: EasyPermission::ReadOnly,
    },
    TemplateDef {
        id: "mwDevelop",
        icon: "🏗",
        category: "bot.wizard.category.release",
        label: "bot.template.mwDevelop",
        what: "bot.template.mwDevelop.what",
        instructions: "bot.template.mwDevelop.instructions",
        prompt: "bot.template.mwDevelop.prompt",
        needs: Needs::Project,
        jobs: &[JobDef::Recipe(Recipe::TaskDevelop, "bot.wizard.when.devTodo")],
        examples: &[],
        vars: TASK_VARS,
        default_preset: EasyPermission::FolderOnly,
    },
    // MC-101: a schedule, weekdays at 9:00 (its time changed in the 언제 step); the morning briefing by default, the other
    // scheduled jobs its examples.
    TemplateDef {
        id: "routine",
        icon: "🗓",
        category: "bot.wizard.category.watch",
        label: "bot.template.routine",
        what: "bot.template.routine.what",
        instructions: "bot.example.briefing.instructions",
        prompt: "bot.example.briefing.prompt",
        needs: Needs::Nothing,
        jobs: &[JobDef::Cron("0 9 * * 1-5", "bot.wizard.when.weekdays9")],
        examples: &[
            ExampleDef {
                id: "briefing",
                label: "bot.example.briefing",
                instructions: "bot.example.briefing.instructions",
                prompt: "bot.example.briefing.prompt",
            },
            ExampleDef {
                id: "wrapUp",
                label: "bot.example.wrapUp",
                instructions: "bot.example.wrapUp.instructions",
                prompt: "bot.example.wrapUp.prompt",
            },
            ExampleDef {
                id: "weekly",
                label: "bot.example.weekly",
                instructions: "bot.example.weekly.instructions",
                prompt: "bot.example.weekly.prompt",
            },
            ExampleDef {
                id: "releaseReady",
                label: "bot.example.releaseReady",
                instructions: "bot.example.releaseReady.instructions",
                prompt: "bot.example.releaseReady.prompt",
            },
            ExampleDef {
                id: "deps",
                label: "bot.example.deps",
                instructions: "bot.example.deps.instructions",
                prompt: "bot.example.deps.prompt",
            },
            ExampleDef {
                id: "todos",
                label: "bot.example.todos",
                instructions: "bot.example.todos.instructions",
                prompt: "bot.example.todos.prompt",
            },
            ExampleDef {
                id: "cleanup",
                label: "bot.example.cleanup",
                instructions: "bot.example.cleanup.instructions",
                prompt: "bot.example.cleanup.prompt",
            },
            ExampleDef {
                id: "perfWatch",
                label: "bot.example.perfWatch",
                instructions: "bot.example.perfWatch.instructions",
                prompt: "bot.example.perfWatch.prompt",
            },
            ExampleDef {
                id: "taskKeeper",
                label: "bot.example.taskKeeper",
                instructions: "bot.example.taskKeeper.instructions",
                prompt: "bot.example.taskKeeper.prompt",
            },
        ],
        vars: &[],
        default_preset: EasyPermission::ReadOnly,
    },
    TemplateDef {
        id: "siteWatch",
        icon: "🩺",
        category: "bot.wizard.category.watch",
        label: "bot.template.siteWatch",
        what: "bot.template.siteWatch.what",
        instructions: "bot.template.siteWatch.instructions",
        prompt: "bot.template.siteWatch.prompt",
        needs: Needs::Command("bot.wizard.command.siteHint"),
        jobs: &[JobDef::Standing("bot.wizard.when.standing")],
        examples: &[],
        vars: &["check.command", "check.output", "check.exit", "event.subject"],
        default_preset: EasyPermission::ReadOnly,
    },
    // MC-101: no schedule or trigger; the codebase guide an example.
    TemplateDef {
        id: "blank",
        icon: "✳️",
        category: "bot.wizard.category.other",
        label: "bot.template.blank",
        what: "bot.template.blank.what",
        instructions: "bot.template.blank",
        prompt: "bot.template.blank",
        needs: Needs::Nothing,
        jobs: &[],
        examples: &[ExampleDef { id: "guide", label: "bot.example.guide", instructions: "bot.example.guide.instructions", prompt: "" }],
        vars: &[],
        default_preset: EasyPermission::ReadOnly,
    },
];

/// The standing order a 상태 지킴이 keeps: every 10 minutes, at most 12 wake-ups a day.
const STANDING_EVERY_MINUTES: u32 = 10;
const STANDING_DAILY_CAP: u32 = 12;

/// MC-79: a schedule or trigger the person added in the wizard's 언제 step, beside the template's own. MC-104: a trigger may carry
/// its own rule (`rule`: conditions, action and policy, as a template job's `rules`), applied over the plain ask it makes.
#[derive(Debug, Clone, PartialEq)]
pub enum Extra {
    /// At a time or every N minutes (`cron`).
    Schedule { cron: String, prompt: String },
    /// A GitHub event of `repo` (the workspace's when None). MC-104: a label is one of its rule's conditions (`labels has`).
    Github { event: GitHubEvent, repo: Option<String>, prompt: String, rule: Option<Rule> },
    /// Another bot's request ending (`@name`, `@*` for any); MC-104: `on` done (the default) or failed.
    Bot { bot: String, on: BotOutcome, prompt: String, rule: Option<Rule> },
    /// An event `mighty event emit` sends.
    Event { name: String, prompt: String, rule: Option<Rule> },
    /// MC-104: a MightyWork project's tasks (`project`, its key), through the MightyWork preset's MCP source.
    Mightywork { project: String, prompt: String, rule: Option<Rule> },
    /// MC-178: a local folder watched for added or changed files (drop-zone automation).
    Folder { path: Option<String>, patterns: Vec<String>, debounce_secs: u32, recursive: bool, prompt: String, rule: Option<Rule> },
    /// MC-178: a web page or RSS/Atom feed watched periodically without shell commands.
    Web {
        url: String,
        mode: WebMode,
        every_minutes: u32,
        selector: Option<String>,
        keywords: Vec<String>,
        prompt: String,
        rule: Option<Rule>,
    },
}

impl Extra {
    /// The page's `{ kind, cron | event, repo | bot, on | name | project, prompt, rule }`, or the locale key of why it cannot be.
    pub fn read(value: &Value) -> Result<Extra, &'static str> {
        let text = |key: &str| value.get(key).and_then(Value::as_str).map(str::trim).unwrap_or("").to_string();
        let prompt = text("prompt");
        // MC-104: its rule, read as a template job's and its conditions checked.
        let rule = match value.get("rule") {
            None | Some(Value::Null) => None,
            Some(rule) => {
                let rule: Rule = serde_json::from_value(rule.clone()).map_err(|_| "bot.wizard.notMade")?;
                if mighty_core::automation::condition::validate_all(&rule.conditions).is_err() {
                    return Err("bot.wizard.rule.incomplete");
                }
                Some(rule)
            }
        };
        match text("kind").as_str() {
            "schedule" => {
                let cron = text("cron");
                if cron.is_empty() {
                    return Err("bot.wizard.time.noDays");
                }
                Ok(Extra::Schedule { cron, prompt })
            }
            "github" => {
                let event = GitHubEvent::parse(&text("event")).ok_or("bot.wizard.github.needsEvent")?;
                let repo = Some(text("repo")).filter(|r| !r.is_empty());
                if repo.as_deref().is_some_and(|r| !mighty_core::automation::spec::valid_repo(r)) {
                    return Err("bot.new.needsRepo");
                }
                Ok(Extra::Github { event, repo, prompt, rule })
            }
            "bot" => {
                let name = text("bot");
                let name = name.trim_start_matches('@').trim();
                if name.is_empty() {
                    return Err("bot.wizard.extra.needsBot");
                }
                let on = if text("on") == BotOutcome::Failed.name() { BotOutcome::Failed } else { BotOutcome::Done };
                Ok(Extra::Bot { bot: format!("@{name}"), on, prompt, rule })
            }
            "event" => {
                let name = text("name");
                if name.is_empty() {
                    return Err("bot.wizard.extra.needsEvent");
                }
                Ok(Extra::Event { name, prompt, rule })
            }
            "mightywork" => {
                let project = text("project");
                if !valid_project(&project) {
                    return Err("bot.wizard.project.needed");
                }
                Ok(Extra::Mightywork { project, prompt, rule })
            }
            "folder" => {
                let path = Some(text("path")).filter(|p| !p.is_empty());
                let patterns: Vec<String> = match value.get("patterns") {
                    Some(Value::Array(items)) => {
                        items.iter().filter_map(Value::as_str).map(str::trim).filter(|p| !p.is_empty()).map(str::to_string).collect()
                    }
                    Some(Value::String(raw)) => raw.split(',').map(str::trim).filter(|p| !p.is_empty()).map(str::to_string).collect(),
                    _ => vec![],
                };
                let debounce_secs = value
                    .get("debounceSecs")
                    .and_then(Value::as_u64)
                    .and_then(|n| u32::try_from(n).ok())
                    .unwrap_or(folder_watch::DEFAULT_DEBOUNCE_SECS);
                let recursive = value.get("recursive").and_then(Value::as_bool).unwrap_or(false);
                if folder_watch::validate(path.as_deref(), &patterns, debounce_secs).is_err() {
                    return Err("bot.wizard.folder.invalid");
                }
                Ok(Extra::Folder { path, patterns, debounce_secs, recursive, prompt, rule })
            }
            "web" => {
                let url = text("url");
                let mode = WebMode::parse(&text("mode")).unwrap_or(WebMode::Auto);
                let every_minutes = value
                    .get("everyMinutes")
                    .and_then(Value::as_u64)
                    .and_then(|n| u32::try_from(n).ok())
                    .unwrap_or(web_watch::DEFAULT_WEB_MINUTES);
                let selector = Some(text("selector")).filter(|s| !s.is_empty());
                let keywords: Vec<String> = match value.get("keywords") {
                    Some(Value::Array(items)) => {
                        items.iter().filter_map(Value::as_str).map(str::trim).filter(|k| !k.is_empty()).map(str::to_string).collect()
                    }
                    Some(Value::String(raw)) => raw.split(',').map(str::trim).filter(|k| !k.is_empty()).map(str::to_string).collect(),
                    _ => vec![],
                };
                if web_watch::validate_url(&url).is_err() {
                    return Err("bot.wizard.web.invalidUrl");
                }
                if web_watch::validate(&url, every_minutes, selector.as_deref(), &keywords).is_err() {
                    return Err("bot.wizard.web.invalid");
                }
                Ok(Extra::Web { url, mode, every_minutes, selector, keywords, prompt, rule })
            }
            _ => Err("bot.wizard.notMade"),
        }
    }

    fn prompt(&self) -> &str {
        match self {
            Extra::Schedule { prompt, .. }
            | Extra::Github { prompt, .. }
            | Extra::Bot { prompt, .. }
            | Extra::Event { prompt, .. }
            | Extra::Mightywork { prompt, .. }
            | Extra::Folder { prompt, .. }
            | Extra::Web { prompt, .. } => prompt,
        }
    }

    /// MC-104: a trigger's own rule (none for a schedule).
    fn rule(&self) -> Option<&Rule> {
        match self {
            Extra::Schedule { .. } => None,
            Extra::Github { rule, .. }
            | Extra::Bot { rule, .. }
            | Extra::Event { rule, .. }
            | Extra::Mightywork { rule, .. }
            | Extra::Folder { rule, .. }
            | Extra::Web { rule, .. } => rule.as_ref(),
        }
    }
}

/// MC-71/79: what the person made of the template's jobs in the 언제 step: which stay on (`on`), the times they set (`crons`), the
/// requests they wrote (`prompts`, the template's where None or empty), each by the template's job, and the jobs they added (`extra`).
#[derive(Debug, Default)]
pub struct JobChoices<'a> {
    /// MC-101: the request of the 지침과 요청 step, every job's unless `prompts` gives one its own (the template's when empty).
    pub prompt: &'a str,
    pub on: Option<&'a [bool]>,
    pub crons: Option<&'a [Option<String>]>,
    pub prompts: Option<&'a [Option<String>]>,
    pub extra: &'a [Extra],
    /// MC-99: a trigger's rule as the person changed it, by the template's job (its own where None).
    pub rules: Option<&'a [Option<Rule>]>,
    /// MC-99: the MightyWork project a recipe watches.
    pub project: &'a str,
}

pub fn template(id: &str) -> Option<&'static TemplateDef> {
    TEMPLATES.iter().find(|t| t.id == id)
}

impl TemplateDef {
    pub fn blank(&self) -> bool {
        self.id == "blank"
    }

    /// The spec it makes with the jobs `on` keeps (all when None): its instructions and jobs, the prompts in the app's language;
    /// `repo` for the GitHub ones (their workspace's when empty), `command` for the standing order; `crons` the times the person
    /// set, by job (a schedule's own cron where None).
    #[cfg(test)]
    pub fn spec(&self, locale: &Locale, repo: &str, command: &str, on: Option<&[bool]>, crons: Option<&[Option<String>]>) -> BotSpec {
        self.spec_with(locale, repo, command, &JobChoices { on, crons, ..JobChoices::default() })
    }

    /// [`TemplateDef::spec`] with all the person chose in the 언제 step (MC-79): the requests they wrote and the jobs they added.
    pub fn spec_with(&self, locale: &Locale, repo: &str, command: &str, choices: &JobChoices) -> BotSpec {
        let (on, crons) = (choices.on, choices.crons);
        let repo = Some(repo.trim().to_string()).filter(|r| !r.is_empty());
        let command = command.trim();
        // MC-101: the 지침과 요청 step's request, else the template's.
        let main = Some(choices.prompt.trim()).filter(|p| !p.is_empty());
        let prompt = || {
            main.map_or_else(
                || if self.blank() || self.prompt.is_empty() { String::new() } else { locale.get(self.prompt) },
                str::to_string,
            )
        };
        let mut spec = BotSpec { instructions: (!self.blank()).then(|| locale.get(self.instructions)), ..BotSpec::default() };
        for (index, job) in self.jobs.iter().enumerate() {
            if on.is_some_and(|on| !on.get(index).copied().unwrap_or(true)) {
                continue;
            }
            let written = choices.prompts.and_then(|p| p.get(index)).and_then(|p| p.as_deref()).map(str::trim).filter(|p| !p.is_empty());
            let prompt = || written.map_or_else(prompt, str::to_string);
            let set = crons.and_then(|c| c.get(index)).and_then(|c| c.as_deref()).map(str::trim).filter(|c| !c.is_empty());
            match *job {
                JobDef::Cron(cron, _) => {
                    spec.schedules.push(BotSchedule { cron: Some(set.unwrap_or(cron).into()), prompt: prompt(), ..BotSchedule::default() })
                }
                trigger_job => {
                    let Some(mut trigger) = self.trigger_of(trigger_job, repo.clone(), command, choices.project, prompt()) else {
                        continue;
                    };
                    // MC-99: the rule as the person changed it in the 언제 step.
                    if let Some(rule) = choices.rules.and_then(|r| r.get(index)).and_then(Option::as_ref) {
                        rule.apply(&mut trigger);
                    }
                    spec.triggers.push(trigger);
                }
            }
        }
        // MC-79: the jobs the person added, each with its request (the template's where they wrote none); MC-104: a trigger with
        // its own rule.
        for extra in choices.extra {
            let prompt = Some(extra.prompt().to_string()).filter(|p| !p.is_empty()).unwrap_or_else(prompt);
            let on = match extra {
                Extra::Schedule { cron, .. } => {
                    spec.schedules.push(BotSchedule { cron: Some(cron.clone()), prompt: prompt.clone(), ..BotSchedule::default() });
                    continue;
                }
                Extra::Github { event, repo: own, .. } => {
                    TriggerSource::Github { events: vec![*event], repo: own.clone().or_else(|| repo.clone()) }
                }
                Extra::Bot { bot, on, .. } => TriggerSource::Bot { bot: bot.clone(), on: vec![*on] },
                Extra::Event { name, .. } => TriggerSource::Event { name: name.clone() },
                Extra::Mightywork { project, .. } => mightywork_source(project),
                Extra::Folder { path, patterns, debounce_secs, recursive, .. } => TriggerSource::Folder {
                    path: path.clone(),
                    patterns: patterns.clone(),
                    debounce_secs: *debounce_secs,
                    recursive: *recursive,
                },
                Extra::Web { url, mode, every_minutes, selector, keywords, .. } => TriggerSource::Web {
                    url: url.clone(),
                    mode: *mode,
                    every_minutes: *every_minutes,
                    selector: selector.clone(),
                    keywords: keywords.clone(),
                },
            };
            let is_folder = matches!(on, TriggerSource::Folder { .. });
            let mut trigger = BotTrigger::ask(on, prompt);
            if let Some(rule) = extra.rule() {
                rule.apply(&mut trigger);
            }
            if is_folder && trigger.policy.once_per.is_none() {
                trigger.policy.once_per = Some(OncePer::Subject);
            }
            spec.triggers.push(trigger);
        }
        spec
    }

    /// The trigger a template's (non-schedule) job makes, asking `prompt`; None for a schedule.
    fn trigger_of(&self, job: JobDef, repo: Option<String>, command: &str, project: &str, prompt: String) -> Option<BotTrigger> {
        Some(match job {
            JobDef::Github(event, _) => BotTrigger::ask(TriggerSource::Github { events: vec![event], repo }, prompt),
            JobDef::Event(name, _) => BotTrigger::ask(TriggerSource::Event { name: name.into() }, prompt),
            JobDef::Standing(_) => BotTrigger::ask(
                TriggerSource::Standing {
                    command: command.to_string(),
                    every_minutes: STANDING_EVERY_MINUTES,
                    daily_cap: STANDING_DAILY_CAP,
                },
                prompt,
            ),
            JobDef::Recipe(recipe, _) => recipe.trigger(repo, project, prompt),
            JobDef::Cron(..) => return None,
        })
    }

    /// MC-99: each job's rule as the 언제 step starts it (None for a schedule).
    fn rules(&self) -> Vec<Option<Rule>> {
        self.jobs.iter().map(|job| self.trigger_of(*job, None, "", "", String::new()).map(|t| Rule::of(&t))).collect()
    }
}

pub fn register(methods: &mut Registry) {
    methods.add("botWizard", |host: Arc<Host>, _args| async move { Ok(model(&host)) });
    methods.add("botWizardCreate", |host: Arc<Host>, args| async move { Ok(create(&host, &args).await) });
}

/// What the wizard picks from: the templates (their words in the app's language), the workspaces of this computer, the agents (and
/// whether each is installed), each agent's permission modes, and a friendly name.
fn model(host: &Arc<Host>) -> Value {
    let locale = host.locale;
    let templates: Vec<Value> = TEMPLATES
        .iter()
        .map(|t| {
            json!({
                "id": t.id,
                "icon": t.icon,
                "category": t.category,
                "label": locale.get(t.label),
                "what": locale.get(t.what),
                "instructions": if t.blank() { String::new() } else { locale.get(t.instructions) },
                "needs": match t.needs {
                    Needs::Nothing => "nothing",
                    Needs::Repo => "repo",
                    Needs::Command(_) => "command",
                    Needs::Project => "project",
                },
                "commandHint": match t.needs { Needs::Command(hint) => locale.get(hint), _ => String::new() },
                // MC-79: the request its jobs send, shown where the person may write another (none for 빈 봇 or on-call templates).
                "prompt": if t.blank() || t.prompt.is_empty() { String::new() } else { locale.get(t.prompt) },
                // MC-176/177: recommended safe permission preset for quick create.
                "defaultPreset": t.default_preset.id(),
                // MC-101: its examples (each its instructions and request in the app's language) and the values a request may use.
                "examples": t.examples.iter().map(|e| json!({
                    "id": e.id,
                    "label": locale.get(e.label),
                    "instructions": locale.get(e.instructions),
                    "prompt": if e.prompt.is_empty() { String::new() } else { locale.get(e.prompt) },
                })).collect::<Vec<_>>(),
                "vars": t.vars,
                // MC-99: a trigger's rule (its conditions, action and policy) the 언제 step shows and lets the person change.
                // MC-104: and what it watches (`source`), the 언제 step's card head and its condition chips.
                "jobs": t.jobs.iter().zip(t.rules()).map(|(j, rule)| json!({ "when": locale.get(j.when()), "cron": j.cron(), "rule": rule, "source": j.source() })).collect::<Vec<_>>(),
            })
        })
        .collect();
    let categories: Vec<Value> = CATEGORIES.iter().map(|c| json!({ "id": c, "label": locale.get(c) })).collect();
    let (workspaces, active) = {
        let view = host.view();
        let workspaces: Vec<Value> = view
            .snapshot
            .workspaces()
            .iter()
            .filter(|w| w.remote.is_none() && !w.is_bot_home())
            .map(|w| json!({ "id": w.id(), "name": w.name() }))
            .collect();
        (workspaces, view.snapshot.active_workspace_id.clone())
    };
    // MC-79: the bots there are, for a trigger on one's request ending.
    let mut bots: Vec<String> = host.view().snapshot.sessions().iter().filter_map(|s| s.bot.as_ref().map(|b| b.handle.clone())).collect();
    bots.sort();
    bots.dedup();
    let runs = host.runs();
    let account_statuses = crate::accounts::statuses(host);
    let usage_limit_handoff = host.view().snapshot.usage_limit_handoff_on();
    let agents: Vec<Value> = mighty_core::wire::PROVIDERS
        .iter()
        .map(|p| {
            let available = runs.as_ref().and_then(|r| r.runtime(p)).map(|r| r.available);
            let signed_in = account_statuses
                .iter()
                .find(|a| a.provider == *p)
                .is_some_and(|a| a.installed && mighty_accounts::terminal::terminal_login::signed_in(a));
            // MC-71: the models it offers, as its model picker lists them (the built-in list until its CLI was read).
            let models: Vec<Value> = runs
                .as_ref()
                .map(|r| r.catalog_of(p).models)
                .unwrap_or_default()
                .into_iter()
                .filter(|m| !m.value.trim().is_empty())
                .map(|m| json!({ "value": m.value, "label": if m.display_name.trim().is_empty() { m.value.clone() } else { m.display_name } }))
                .collect();
            json!({
                "id": p,
                "label": mighty_run::providers::name(p),
                "available": available,
                "signedIn": signed_in,
                "models": models,
                "permissions": mighty_core::normalize::permission_modes(p)
                    .iter()
                    .map(|m| json!({ "value": m, "label": mighty_composer::runtime::permission_label(p, m, &locale) }))
                    .collect::<Vec<_>>(),
                // Only the presets this agent has a mode for (no FreeConfirm where its only wider mode asks nothing).
                "easyPermissions": EasyPermission::ALL
                    .iter()
                    .filter_map(|preset| Some((preset, preset.mode_for(p)?)))
                    .map(|(preset, mode)| json!({
                        "id": preset.id(),
                        "mode": mode,
                        "label": locale.get(preset.label_key()),
                        "hint": locale.get(preset.hint_key()),
                    }))
                    .collect::<Vec<_>>(),
            })
        })
        .collect();
    json!({
        "categories": categories,
        "templates": templates,
        "workspaces": workspaces,
        "activeWorkspace": active,
        "agents": agents,
        "bots": bots,
        "name": crate::bot::friendly_name(host),
        "usageLimitHandoff": usage_limit_handoff,
    })
}

/// The wizard's request, made into a bot: its template's spec with the jobs left on, its name, agent, model, where it works, its
/// permission and daily budget, awake (MC-85: put to sleep later from its row); then its first words asked for (a one-sentence greeting) when
/// wanted. `{ paneId, handle }`, `{ cancelled: true }` when the folder picker was closed, or `{ error }`.
async fn create(host: &Arc<Host>, args: &Value) -> Value {
    let locale = host.locale;
    let Some(template) = arg(args, "template").and_then(template) else { return json!({ "error": "unknown template" }) };
    let text = |key: &str| arg(args, key).map(str::trim).unwrap_or("").to_string();
    let jobs: Option<Vec<bool>> =
        args.get("jobs").and_then(Value::as_array).map(|a| a.iter().map(|v| v.as_bool().unwrap_or(true)).collect());
    let workspace = Some(text("workspace")).filter(|w| !w.is_empty());
    // MC-108: an independent bot working in a workspace's folder (watching that workspace: its GitHub jobs may leave the repository
    // to the workspace's, as a workspace bot's do).
    let folder_of = match Some(text("folderOf")).filter(|w| !w.is_empty()) {
        None => None,
        Some(id) => {
            let view = host.view();
            match view.snapshot.workspaces().iter().find(|w| w.id() == id && w.remote.is_none() && w.ssh.is_none() && !w.is_bot_home()) {
                Some(found) => Some(found.path().to_string()),
                None => return json!({ "error": locale.get_with("bot.error.noWorkspace", &[("name", &id)]) }),
            }
        }
    };
    let watches_workspace = workspace.is_some() || folder_of.is_some();
    let (repo, command) = (text("repo"), text("command"));
    if template.needs == Needs::Repo && !watches_workspace && jobs.as_ref().is_none_or(|on| on.iter().any(|b| *b)) && repo.is_empty() {
        return json!({ "error": locale.get("bot.new.needsRepo") });
    }
    if !repo.is_empty() && !mighty_core::automation::spec::valid_repo(&repo) {
        return json!({ "error": locale.get("bot.new.needsRepo") });
    }
    if matches!(template.needs, Needs::Command(_)) && command.is_empty() {
        return json!({ "error": locale.get("bot.wizard.needsCommand") });
    }
    // MC-99: a MightyWork recipe's project.
    let project = text("project");
    if template.needs == Needs::Project && jobs.as_ref().is_none_or(|on| on.iter().any(|b| *b)) && !valid_project(&project) {
        return json!({ "error": locale.get("bot.wizard.project.needed") });
    }
    // MC-99: each trigger's rule as the person changed it.
    let rules: Option<Vec<Option<Rule>>> = match args.get("rules").and_then(Value::as_array) {
        None => None,
        Some(items) => {
            match items.iter().map(|v| if v.is_null() { Ok(None) } else { serde_json::from_value::<Rule>(v.clone()).map(Some) }).collect() {
                Ok(rules) => Some(rules),
                Err(error) => return json!({ "error": locale.get_with("bot.wizard.rule.bad", &[("reason", &error.to_string())]) }),
            }
        }
    };
    let crons: Option<Vec<Option<String>>> =
        args.get("crons").and_then(Value::as_array).map(|a| a.iter().map(|v| v.as_str().map(str::to_string)).collect());
    let prompts: Option<Vec<Option<String>>> =
        args.get("prompts").and_then(Value::as_array).map(|a| a.iter().map(|v| v.as_str().map(str::to_string)).collect());
    // MC-79: the jobs the person added in the 언제 step.
    let extra = match args.get("extra").and_then(Value::as_array).map(|a| a.iter().map(Extra::read).collect::<Result<Vec<_>, _>>()) {
        Some(Err(key)) => return json!({ "error": locale.get(key) }),
        Some(Ok(extra)) => extra,
        None => Vec::new(),
    };
    if !watches_workspace && repo.is_empty() && extra.iter().any(|e| matches!(e, Extra::Github { repo: None, .. })) {
        return json!({ "error": locale.get("bot.wizard.repo.needed") });
    }
    // MC-101: the 지침과 요청 step's request, every job's (a blank or on-call bot's added jobs need it or their own).
    let prompt = text("prompt");
    if (template.blank() || template.prompt.is_empty()) && prompt.is_empty() && extra.iter().any(|e| e.prompt().is_empty()) {
        return json!({ "error": locale.get("bot.wizard.job.needsPrompt") });
    }
    let choices = JobChoices {
        prompt: &prompt,
        on: jobs.as_deref(),
        crons: crons.as_deref(),
        prompts: prompts.as_deref(),
        extra: &extra,
        rules: rules.as_deref(),
        project: &project,
    };
    let mut spec = template.spec_with(&locale, &repo, &command, &choices);
    spec.name = Some(text("name")).filter(|n| !n.is_empty());
    spec.agent = Some(text("agent")).filter(|a| !a.is_empty());
    spec.model = Some(text("model")).filter(|m| !m.is_empty());
    spec.permission = Some(text("permission")).filter(|p| !p.is_empty());
    spec.budget_per_day = args.get("budget").and_then(Value::as_f64).filter(|b| b.is_finite() && *b > 0.0);
    let instructions = text("instructions");
    if !instructions.is_empty() {
        spec.instructions = Some(instructions);
    }
    // MC-188: a template's schedules and triggers start turned off unless the person turned them on in the last step.
    spec.start_paused = args.get("startPaused").and_then(Value::as_bool) != Some(false);
    spec.workspace = workspace;
    if spec.workspace.is_none() {
        spec.folder = folder_of;
        let fallback = text("usageLimitFallback");
        if !fallback.is_empty() && !fallback.eq_ignore_ascii_case("off") {
            spec.usage_limit_fallback = Some(fallback);
        }
    }
    let picked_folder = Some(text("pickedFolder")).filter(|p| !p.is_empty());
    if spec.workspace.is_none() && spec.folder.is_none() {
        // MC-179 review #7: accept `pickedFolder` ONLY if the host previously recorded it from the native picker / wizard Dry Run.
        if let Some(approved) = picked_folder.as_deref().and_then(take_approved_picked_folder) {
            spec.folder = Some(approved.to_string_lossy().to_string());
        } else if args.get("pickFolder").and_then(Value::as_bool) == Some(true) {
            match crate::frame::pick_folder_path(host).await {
                Some(folder) => {
                    remember_picked_folder(&folder);
                    spec.folder = Some(folder.to_string_lossy().to_string());
                }
                None => return json!({ "cancelled": true }),
            }
        }
    }
    let handle = match crate::bot::create_from_spec(host, &spec).await {
        Ok(handle) => handle,
        Err(error) => return json!({ "error": error }),
    };
    let pane = host.view().snapshot.bot_pane(&handle).map(|p| p.id().to_string());
    let Some(pane) = pane else { return json!({ "error": "the bot was made but its pane is gone" }) };
    // MC-179: "이대로 실제 실행" from the wizard's Dry Run result creates the bot and runs its task once right away.
    if args.get("runNow").and_then(Value::as_bool) == Some(true) {
        let first_job = crate::automation::jobs_of_bot(&handle).into_iter().next();
        if let Some(job) = first_job {
            if let Err(words) = crate::automation::run_now_once_outcome(host, &job.key).await {
                host.log.line(&format!("bot wizard: @{handle}'s first run did not start: {words}"));
            }
        } else {
            let direct = spec
                .schedules
                .first()
                .map(|s| s.prompt.clone())
                .or_else(|| spec.triggers.first().map(|t| t.prompt.clone()))
                .filter(|p| !p.trim().is_empty())
                .unwrap_or_else(|| if prompt.trim().is_empty() { locale.get("bot.wizard.greetPrompt") } else { prompt.clone() });
            if let Err((_, words)) =
                crate::phone::control_send(host, &pane, &direct, mighty_core::model::RequestSourceKind::Bot.into()).await
            {
                host.log.line(&format!("bot wizard: @{handle}'s direct run was not sent: {words}"));
            }
        }
    } else if args.get("greet").and_then(Value::as_bool) == Some(true) {
        let greeting = locale.get("bot.wizard.greetPrompt");
        if let Err((_, words)) = crate::phone::control_send(host, &pane, &greeting, mighty_core::model::RequestSourceKind::Bot.into()).await
        {
            host.log.line(&format!("bot wizard: @{handle}'s greeting was not sent: {words}"));
        }
    }
    host.log.line(&format!("bot wizard: @{handle} made from the {} template", template.id));
    json!({ "paneId": pane, "handle": handle })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every template makes a spec the app takes in every language, its jobs sent to the bot, its words written, its jobs kept or
    /// left as asked.
    #[test]
    fn every_template_makes_a_valid_spec_in_every_language() {
        for language in mighty_core::locale::LANGUAGES {
            let locale = Locale::new(language);
            for t in &TEMPLATES {
                let spec = t.spec(&locale, "owner/repo", "curl -sS https://example.com", None, None);
                spec.validate(&mighty_core::wire::PROVIDERS, mighty_core::normalize::permission_modes)
                    .unwrap_or_else(|e| panic!("{} in {language}: {e}", t.id));
                let (schedules, triggers) = spec.jobs("콩이");
                assert_eq!(schedules.len() + triggers.len(), t.jobs.len(), "{}", t.id);
                assert!(
                    schedules
                        .iter()
                        .map(|s| &s.action)
                        .chain(triggers.iter().map(|t| &t.action))
                        .all(|a| a.bot().as_deref() == Some("콩이"))
                );
                for key in [t.label, t.what, t.category].into_iter().chain(t.jobs.iter().map(|j| j.when())) {
                    assert!(!locale.get(key).starts_with("bot."), "{key} has its words in {language}");
                }
                if !t.blank() {
                    assert!(
                        !locale.get(t.instructions).starts_with("bot.")
                            && (t.prompt.is_empty() || !locale.get(t.prompt).starts_with("bot.")),
                        "{} in {language}",
                        t.id
                    );
                }
                let none_on = vec![false; t.jobs.len()];
                let (s, tr) = t.spec(&locale, "", "x", Some(&none_on), None).jobs("콩이");
                assert!(s.is_empty() && tr.is_empty(), "{}: jobs left off", t.id);
            }
        }
        assert_eq!(TEMPLATES.iter().map(|t| t.id).collect::<std::collections::HashSet<_>>().len(), TEMPLATES.len(), "ids are unique");
        assert!(TEMPLATES.iter().all(|t| CATEGORIES.contains(&t.category)));
        assert!(CATEGORIES.iter().all(|c| TEMPLATES.iter().any(|t| t.category == *c)), "no category is empty");
    }

    /// MC-101 / MC-176: everyday + developer templates, each a trigger, schedule or on-call workflow of its own; every example has
    /// its words in every language, the template's own first, and its request uses only the values its template's events carry.
    #[test]
    fn the_examples_have_their_words_and_use_only_their_events_values() {
        let ids: Vec<_> = TEMPLATES.iter().map(|t| t.id).collect();
        assert_eq!(
            ids,
            [
                "meetingNotes",
                "folderOrganize",
                "expenseTable",
                "writingHelper",
                "studyNotes",
                "dailyBriefing",
                "topicBriefing",
                "prReviewer",
                "afterMerge",
                "issueTriage",
                "ciDevelop",
                "afterRelease",
                "loopRelease",
                "mwRelease",
                "mwDevelop",
                "routine",
                "siteWatch",
                "blank"
            ]
        );
        let names = |text: &str| -> Vec<String> {
            text.split("{{").skip(1).filter_map(|rest| rest.split_once("}}").map(|(name, _)| name.trim().to_string())).collect()
        };
        for language in mighty_core::locale::LANGUAGES {
            let locale = Locale::new(language);
            for t in &TEMPLATES {
                if let Some(first) = t.examples.first().filter(|_| !t.blank()) {
                    assert_eq!((first.instructions, first.prompt), (t.instructions, t.prompt), "{}: its own example first", t.id);
                }
                let prompts = t.examples.iter().map(|e| e.prompt).chain((!t.blank()).then_some(t.prompt)).filter(|p| !p.is_empty());
                for key in prompts {
                    let words = locale.get(key);
                    assert!(!words.starts_with("bot."), "{key} has its words in {language}");
                    for name in names(&words) {
                        assert!(t.vars.contains(&name.as_str()), "{key} in {language} uses {{{{{name}}}}}, which {} does not carry", t.id);
                    }
                }
                for e in t.examples {
                    for key in [e.label, e.instructions] {
                        assert!(!locale.get(key).starts_with("bot."), "{key} has its words in {language}");
                    }
                }
                for preset in EasyPermission::ALL {
                    assert!(!locale.get(preset.label_key()).starts_with("bot."), "{} in {language}", preset.label_key());
                    assert!(!locale.get(preset.hint_key()).starts_with("bot."), "{} in {language}", preset.hint_key());
                }
            }
        }
        assert_eq!(template("routine").unwrap().examples.len(), 9);
        assert_eq!(template("dailyBriefing").unwrap().examples.len(), 3);
        assert_eq!(template("writingHelper").unwrap().examples.len(), 3);
        assert!(["briefing", "taskKeeper", "perfWatch"].iter().all(|id| template(id).is_none()), "folded into routine");
    }

    /// A workspace bot's GitHub trigger may leave the repository to its workspace; a command reaches the prompt or the standing order.
    #[test]
    fn a_repository_left_empty_is_the_workspaces_and_a_command_is_used() {
        let locale = Locale::new("en");
        let spec = template("prReviewer").unwrap().spec(&locale, " ", "", None, None);
        assert!(spec.triggers.iter().all(|t| matches!(&t.on, TriggerSource::Github { repo: None, .. })));
        let site = template("siteWatch").unwrap().spec(&locale, "", "curl -s https://x.dev", None, None);
        assert!(matches!(&site.triggers[0].on, TriggerSource::Standing { command, .. } if command == "curl -s https://x.dev"));
        // MC-101: the request names the command through the check's event, not the template's words.
        assert!(site.triggers[0].prompt.contains("{{check.command}}"));
        // The time the person set replaces the template's; an empty one keeps it.
        let briefing = template("routine").unwrap();
        let set = briefing.spec(&locale, "", "", None, Some(&[Some("30 8 * * 1,3,5".into())]));
        assert_eq!(set.schedules[0].cron.as_deref(), Some("30 8 * * 1,3,5"));
        assert!(set.validate(&mighty_core::wire::PROVIDERS, mighty_core::normalize::permission_modes).is_ok());
        let kept = briefing.spec(&locale, "", "", None, Some(&[Some(" ".into())]));
        assert_eq!(kept.schedules[0].cron.as_deref(), Some("0 9 * * 1-5"));
    }

    /// MC-79: the jobs the person added go to the bot beside the template's, each with its request (the template's where none was
    /// written); a template job's request may be rewritten; what the page sends is read or refused with its reason.
    #[test]
    fn the_jobs_added_in_the_when_step_join_the_templates() {
        let locale = Locale::new("ko");
        let read = |v: Value| Extra::read(&v);
        let extra = vec![
            read(json!({ "kind": "schedule", "cron": "0 7 * * 1-5", "prompt": "" })).unwrap(),
            read(json!({ "kind": "github", "event": "issue_opened", "repo": "", "prompt": "이슈 봐 줘",
                "rule": { "where": [{ "field": "labels", "op": "has", "value": "bot:dev" }], "do": "ask", "with": {}, "policy": {} } }))
            .unwrap(),
            read(json!({ "kind": "bot", "bot": "@콩이", "prompt": "" })).unwrap(),
            read(json!({ "kind": "event", "name": "release.done", "prompt": "" })).unwrap(),
        ];
        let briefing = template("routine").unwrap();
        let prompts = [Some("오늘 할 일만".to_string())];
        let choices = JobChoices { prompts: Some(&prompts), extra: &extra, ..JobChoices::default() };
        let spec = briefing.spec_with(&locale, "owner/repo", "", &choices);
        assert!(spec.validate(&mighty_core::wire::PROVIDERS, mighty_core::normalize::permission_modes).is_ok());
        assert_eq!(spec.schedules.len(), 2);
        assert_eq!(spec.schedules[0].prompt, "오늘 할 일만", "the template job's request as written");
        assert_eq!(spec.schedules[1].cron.as_deref(), Some("0 7 * * 1-5"));
        assert_eq!(spec.schedules[1].prompt, locale.get(briefing.prompt), "an added job with no request sends the template's");
        assert!(
            matches!(&spec.triggers[0].on, TriggerSource::Github { events, repo: Some(r), .. } if events == &[GitHubEvent::IssueOpened] && r == "owner/repo")
        );
        assert_eq!(spec.triggers[0].prompt, "이슈 봐 줘");
        // MC-97/104: its label is a `where` condition of its rule; the template's own triggers take every event.
        assert_eq!(spec.triggers[0].conditions, vec![Condition::new("labels", Op::Has, "bot:dev")]);
        assert!(spec.triggers[1].conditions.is_empty());
        assert!(matches!(&spec.triggers[1].on, TriggerSource::Bot { bot, on } if bot == "@콩이" && on == &[BotOutcome::Done]));
        assert!(matches!(&spec.triggers[2].on, TriggerSource::Event { name } if name == "release.done"));
        let (schedules, triggers) = spec.jobs("하루");
        assert_eq!((schedules.len(), triggers.len()), (2, 3));
        // Turned off, the template's job goes; the added ones stay.
        let off = briefing.spec_with(&locale, "", "", &JobChoices { on: Some(&[false]), extra: &extra[..1], ..JobChoices::default() });
        assert_eq!(off.schedules.len(), 1);
        assert_eq!(read(json!({ "kind": "github", "event": "nope" })), Err("bot.wizard.github.needsEvent"));
        assert_eq!(read(json!({ "kind": "github", "event": "pr_opened", "repo": "not a repo" })), Err("bot.new.needsRepo"));
        let bad_label =
            json!({ "kind": "github", "event": "pr_opened", "rule": { "where": [{ "field": "labels", "op": "has", "value": "a\u{7}" }] } });
        assert_eq!(read(bad_label), Err("bot.wizard.rule.incomplete"));
        assert_eq!(read(json!({ "kind": "github", "event": "pr_opened", "rule": { "do": "fly" } })), Err("bot.wizard.notMade"));
        assert_eq!(read(json!({ "kind": "mightywork", "project": "a b" })), Err("bot.wizard.project.needed"));
        assert_eq!(read(json!({ "kind": "bot", "bot": " @ " })), Err("bot.wizard.extra.needsBot"));
        assert_eq!(read(json!({ "kind": "event", "name": "" })), Err("bot.wizard.extra.needsEvent"));
    }

    /// MC-101: the 지침과 요청 step's request is every job's, the template's and the added ones'; a job's own (the 언제 step's)
    /// wins; an empty one leaves the template's.
    #[test]
    fn the_main_request_is_every_jobs_unless_one_has_its_own() {
        let locale = Locale::new("ko");
        let reviewer = template("prReviewer").unwrap();
        let extra = [Extra::read(&json!({ "kind": "schedule", "cron": "0 7 * * 1-5", "prompt": "" })).unwrap()];
        let own = [None, Some("리뷰 요청만 따로".to_string())];
        let choices =
            JobChoices {
                prompt: " 테스트가 빠졌는지 봐 줘: {{pr.url}} ", prompts: Some(&own), extra: &extra, ..JobChoices::default()
            };
        let spec = reviewer.spec_with(&locale, "owner/repo", "", &choices);
        assert_eq!(spec.triggers[0].prompt, "테스트가 빠졌는지 봐 줘: {{pr.url}}");
        assert_eq!(spec.triggers[1].prompt, "리뷰 요청만 따로");
        assert_eq!(spec.schedules[0].prompt, "테스트가 빠졌는지 봐 줘: {{pr.url}}", "an added job sends it too");
        let empty = reviewer.spec_with(&locale, "owner/repo", "", &JobChoices { prompt: "  ", ..JobChoices::default() });
        assert_eq!(empty.triggers[0].prompt, locale.get(reviewer.prompt));
        // An example is only other words: the routine's schedule stays as it is.
        let routine = template("routine").unwrap();
        let weekly = routine.examples.iter().find(|e| e.id == "weekly").unwrap();
        let spec = routine.spec_with(&locale, "", "", &JobChoices { prompt: &locale.get(weekly.prompt), ..JobChoices::default() });
        assert_eq!((spec.schedules[0].cron.as_deref(), spec.schedules[0].prompt.clone()), (Some("0 9 * * 1-5"), locale.get(weekly.prompt)));
    }

    /// MC-99: the three recipes make their whole rule (source, where, do, with, policy) and validate in every language; a MightyWork
    /// one watches the project given; a rule the person changed in the 언제 step replaces the recipe's.
    #[test]
    fn the_recipes_make_their_rules() {
        use mighty_core::automation::spec::ActionKind;
        for language in mighty_core::locale::LANGUAGES {
            let locale = Locale::new(language);
            for id in ["ciDevelop", "mwRelease", "mwDevelop"] {
                let choices = JobChoices { project: "MC", ..JobChoices::default() };
                let spec = template(id).unwrap().spec_with(&locale, "owner/repo", "", &choices);
                spec.validate(&mighty_core::wire::PROVIDERS, mighty_core::normalize::permission_modes)
                    .unwrap_or_else(|e| panic!("{id} in {language}: {e}"));
                assert_eq!(spec.triggers.len(), 1, "{id}");
            }
        }
        let locale = Locale::new("ko");
        let made = |id: &str, project: &str| {
            let choices = JobChoices { project, ..JobChoices::default() };
            template(id).unwrap().spec_with(&locale, "", "", &choices).triggers.remove(0)
        };
        let ci = made("ciDevelop", "");
        assert!(matches!(&ci.on, TriggerSource::Github { events, repo: None } if events == &[GitHubEvent::CiFailed]));
        assert_eq!(ci.conditions, vec![Condition::new("base", Op::Eq, "main").if_present()]);
        assert_eq!((ci.kind, ci.with.pr, ci.policy.once_per), (ActionKind::Develop, Some(true), Some(OncePer::Subject)));
        assert!(!ci.policy.approves(&mighty_core::automation::spec::Action { kind: ci.kind, with: ci.with.clone(), ..Default::default() }));

        let release = made("mwRelease", "MC");
        let TriggerSource::Mcp { server, tool, args, item, preset, allow_write, .. } = &release.on else { panic!("{:?}", release.on) };
        assert_eq!(
            (server.as_str(), tool.as_str(), preset.as_deref(), *allow_write),
            ("mightywork", "list_tasks", Some("mightywork"), false)
        );
        assert_eq!((args["project"].as_str(), item.prefix()), (Some("MC"), "mightywork.task"));
        assert_eq!(
            release.conditions.iter().map(Condition::words).collect::<Vec<_>>(),
            vec!["type=mightywork.task.stage_changed", "task.to=todo", r"task.title matches ^v?\d+\.\d+\.\d+ 릴리[스즈]"]
        );
        assert_eq!((release.kind, release.with.command.as_deref()), (ActionKind::Run, Some("/release {{task.version}}")));
        assert_eq!((release.policy.approve, release.policy.once_per), (Some(true), Some(OncePer::Subject)));
        let title = mighty_core::automation::watch::TriggerEvent {
            fields: [("task.title".to_string(), "v0.6.4 릴리스".to_string()), ("task.to".into(), "todo".into())].into(),
            ..Default::default()
        }
        .with_envelope("mcp:mightywork", "mightywork.task.stage_changed", "MC-120", None);
        assert!(mighty_core::automation::condition::first_miss(&release.conditions, &title).is_none(), "v0.6.4 릴리스 to todo passes");
        // The title spelled 릴리즈, or without the v, passes too; another task's title does not.
        for (title, passes) in [("0.6.4 릴리즈", true), ("v0.6.4 릴리즈 준비", true), ("릴리스 노트 정리", false)] {
            let event = mighty_core::automation::watch::TriggerEvent {
                fields: [("task.title".to_string(), title.to_string()), ("task.to".into(), "todo".into())].into(),
                ..Default::default()
            }
            .with_envelope("mcp:mightywork", "mightywork.task.stage_changed", "MC-121", None);
            assert_eq!(mighty_core::automation::condition::first_miss(&release.conditions, &event).is_none(), passes, "{title}");
        }

        let develop = made("mwDevelop", "MC");
        assert_eq!(develop.conditions.last(), Some(&Condition::new("task.tags", Op::Has, DEV_LABEL)));
        assert_eq!((develop.kind, develop.with.pr), (ActionKind::Develop, Some(true)));

        // The 언제 step: the rule the person changed replaces the recipe's.
        let rule = Rule {
            conditions: vec![],
            kind: ActionKind::Develop,
            with: With { pr: Some(false), ..With::default() },
            policy: Policy::default(),
        };
        let rules = [Some(rule.clone())];
        let choices = JobChoices { project: "MC", rules: Some(&rules), ..JobChoices::default() };
        let changed = template("mwDevelop").unwrap().spec_with(&locale, "", "", &choices).triggers.remove(0);
        assert_eq!(Rule::of(&changed), rule);
        assert_eq!(template("mwRelease").unwrap().rules()[0].as_ref().map(|r| r.kind), Some(ActionKind::Run));
        assert_eq!(template("routine").unwrap().rules(), vec![None], "a schedule has no rule");
        assert!(valid_project("MC") && valid_project("my-proj_2") && !valid_project("") && !valid_project("a b"));
        let rule: Rule = serde_json::from_value(json!({"where": [{"field": "task.to", "op": "eq", "value": "todo"}], "do": "run",
            "with": {"command": "/x"}, "policy": {"approve": false}}))
        .unwrap();
        assert_eq!((rule.kind, rule.policy.approve), (ActionKind::Run, Some(false)));
    }

    /// MC-104: an added trigger's own rule (conditions, action, policy) replaces the plain ask it makes, as a template job's does;
    /// another bot's request failing may wake one; a MightyWork project's tasks come through the preset's MCP source; an added
    /// trigger without a rule asks as before.
    #[test]
    fn an_added_trigger_takes_its_own_rule() {
        let locale = Locale::new("ko");
        let read = |v: Value| Extra::read(&v).unwrap();
        let develop = json!({ "where": [{ "field": "base", "op": "eq", "value": "main", "ifPresent": true },
            { "field": "author", "op": "not_eq", "value": "dependabot[bot]" }], "do": "develop", "with": { "pr": true },
            "policy": { "oncePer": "subject", "cooldownMinutes": 30 } });
        let stage = json!({ "where": [{ "field": "type", "op": "eq", "value": "mightywork.task.stage_changed" },
            { "field": "task.to", "op": "eq", "value": "review" }], "do": "run", "with": { "command": "/check {{task.key}}" },
            "policy": { "approve": false } });
        let extra = vec![
            read(json!({ "kind": "github", "event": "ci_failed", "repo": "", "prompt": "", "rule": develop })),
            read(json!({ "kind": "bot", "bot": "두부", "on": "failed", "prompt": "" })),
            read(json!({ "kind": "mightywork", "project": " MC ", "prompt": "", "rule": stage })),
            read(json!({ "kind": "event", "name": "release.done", "prompt": "" })),
        ];
        let spec = template("blank").unwrap().spec_with(
            &locale,
            "owner/repo",
            "",
            &JobChoices { prompt: "봐 줘", extra: &extra, ..JobChoices::default() },
        );
        spec.validate(&mighty_core::wire::PROVIDERS, mighty_core::normalize::permission_modes).unwrap();
        let ci = &spec.triggers[0];
        assert_eq!(
            ci.conditions,
            vec![Condition::new("base", Op::Eq, "main").if_present(), Condition::new("author", Op::NotEq, "dependabot[bot]")]
        );
        assert_eq!(
            (ci.kind, ci.with.pr, ci.policy.once_per, ci.policy.cooldown_minutes),
            (ActionKind::Develop, Some(true), Some(OncePer::Subject), Some(30))
        );
        assert!(matches!(&spec.triggers[1].on, TriggerSource::Bot { bot, on } if bot == "@두부" && on == &[BotOutcome::Failed]));
        assert_eq!(Rule::of(&spec.triggers[1]), Rule::default(), "no rule: a plain ask");
        let mw = &spec.triggers[2];
        let TriggerSource::Mcp { args, preset, allow_write, .. } = &mw.on else { panic!("{:?}", mw.on) };
        assert_eq!((args["project"].as_str(), preset.as_deref(), *allow_write), (Some("MC"), Some("mightywork"), false));
        assert_eq!((mw.kind, mw.with.command.as_deref(), mw.policy.approve), (ActionKind::Run, Some("/check {{task.key}}"), Some(false)));
        assert_eq!(mw.conditions[1], Condition::new("task.to", Op::Eq, "review"));
        assert!(spec.triggers.iter().all(|t| t.prompt == "봐 줘"));
        assert!(matches!(read(json!({ "kind": "bot", "bot": "@*" })), Extra::Bot { on: BotOutcome::Done, .. }), "done by default");
    }

    /// MC-104: each template job says what it watches (a GitHub event, the MightyWork preset, an app event, a standing order), a
    /// schedule nothing.
    #[test]
    fn every_template_job_says_what_it_watches() {
        let source = |id: &str| template(id).unwrap().jobs.iter().map(|j| j.source()).collect::<Vec<_>>();
        assert_eq!(
            source("prReviewer"),
            vec![json!({ "kind": "github", "event": "pr_opened" }), json!({ "kind": "github", "event": "review_requested" })]
        );
        assert_eq!(source("ciDevelop"), vec![json!({ "kind": "github", "event": "ci_failed" })]);
        assert_eq!(source("mwRelease"), vec![json!({ "kind": "mcp", "preset": "mightywork" })]);
        assert_eq!(source("afterRelease"), vec![json!({ "kind": "event", "name": "release.done" })]);
        assert_eq!(source("siteWatch"), vec![json!({ "kind": "standing" })]);
        assert_eq!(source("routine"), vec![Value::Null]);
        for t in &TEMPLATES {
            for job in t.jobs {
                assert_eq!(job.source().is_null(), job.cron().is_some(), "{}", t.id);
            }
        }
    }

    /// MC-236: the release-check bot listens for `loop.merged`, runs once per loop and a few times a day (no endless chain), asks
    /// only about merges into main, and its request carries only values a loop event has (the payload is redacted at the source).
    #[test]
    fn the_loop_release_template_listens_once_per_loop_and_is_capped() {
        let template = TEMPLATES.iter().find(|t| t.id == "loopRelease").expect("the template");
        let locale = Locale::new("en");
        let spec = template.spec(&locale, "", "", None, None);
        assert_eq!(spec.triggers.len(), 1);
        let trigger = &spec.triggers[0];
        assert!(matches!(&trigger.on, TriggerSource::Event { name } if name == LOOP_MERGED_EVENT));
        assert_eq!(trigger.policy.once_per, Some(OncePer::Subject), "one check per merged loop");
        assert_eq!(trigger.policy.daily_cap, Some(LOOP_RELEASE_DAILY_CAP), "a bot's own merges cannot feed it without end");
        assert_eq!(trigger.conditions, vec![Condition::new("data.baseBranch", Op::Eq, "main").if_present()]);
        let prompt = locale.get(template.prompt);
        for token in prompt.split("{{").skip(1).filter_map(|rest| rest.split_once("}}").map(|(name, _)| name.trim())) {
            assert!(LOOP_VARS.contains(&token), "{token} is not a value a loop event carries");
        }
        assert_eq!(template.jobs[0].source(), json!({ "kind": "event", "name": "loop.merged" }));
    }

    /// Review #7: `botWizardCreate` never trusts arbitrary `pickedFolder` paths from the page.
    #[test]
    fn picked_folder_registry_rejects_unapproved_paths_and_accepts_host_recorded_dirs() {
        let dir = std::env::temp_dir().join(format!("mighty-picked-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let dir_str = dir.to_string_lossy().to_string();

        assert!(is_approved_picked_folder(&dir_str).is_none());
        assert!(take_approved_picked_folder(&dir_str).is_none());
        assert!(take_approved_picked_folder("relative/path").is_none());
        assert!(take_approved_picked_folder("/nonexistent-mighty-dir-xyz").is_none());

        remember_picked_folder(&dir);
        assert!(is_approved_picked_folder(&dir_str).is_some());
        let approved = take_approved_picked_folder(&dir_str).expect("host-recorded dir accepted");
        assert_eq!(approved, std::fs::canonicalize(&dir).unwrap());
        assert!(take_approved_picked_folder(&dir_str).is_none(), "consumed after creation");

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// MC-178: folder drop-zone (defaulting `oncePer: subject`) and web/RSS triggers added in the wizard's 언제 step.
    #[test]
    fn folder_and_web_extra_triggers_build_valid_specs() {
        let locale = Locale::new("ko");
        let folder = Extra::read(&json!({
            "kind": "folder",
            "path": "inbox",
            "patterns": ["*.pdf", "*.png"],
            "debounceSecs": 5,
            "recursive": true,
            "prompt": "영수증 정리 {{file.name}}"
        }))
        .unwrap();
        let web = Extra::read(&json!({
            "kind": "web",
            "url": "https://example.com/feed.xml",
            "mode": "feed",
            "everyMinutes": 30,
            "selector": "",
            "keywords": ["릴리스"],
            "prompt": "요약 {{web.title}}"
        }))
        .unwrap();
        assert_eq!(Extra::read(&json!({ "kind": "web", "url": "http://127.0.0.1/" })), Err("bot.wizard.web.invalidUrl"));
        assert_eq!(Extra::read(&json!({ "kind": "folder", "path": "../escape" })), Err("bot.wizard.folder.invalid"));

        let spec = template("blank").unwrap().spec_with(&locale, "", "", &JobChoices { extra: &[folder, web], ..JobChoices::default() });
        spec.validate(&mighty_core::wire::PROVIDERS, mighty_core::normalize::permission_modes).unwrap();
        assert_eq!(spec.triggers.len(), 2);
        assert_eq!(spec.triggers[0].policy.once_per, Some(OncePer::Subject), "folder trigger defaults oncePer: subject");
        assert!(matches!(
            &spec.triggers[0].on,
            TriggerSource::Folder { path: Some(p), patterns, debounce_secs: 5, recursive: true }
                if p == "inbox" && patterns == &vec!["*.pdf".to_string(), "*.png".to_string()]
        ));
        assert!(matches!(
            &spec.triggers[1].on,
            TriggerSource::Web { url, mode: WebMode::Feed, every_minutes: 30, keywords, .. }
                if url == "https://example.com/feed.xml" && keywords == &vec!["릴리스".to_string()]
        ));
    }
}
