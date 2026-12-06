//! MC-65: one bot as a spec — its name, agent, model, permission, where it works, its instructions, its daily budget and the
//! schedules and triggers sent to it — the same JSON whichever way it comes: the 봇 group's + (a template), another agent's
//! `create_bot` / `update_bot` tool, or `mighty bot new --spec`. The app shows it on an approval sheet before anything is made.
//! MC-99: a trigger (and a schedule) may say what it does (`do`, `with`) and a trigger its `policy`, as settings' do.

use serde::{Deserialize, Serialize};

use crate::automation::condition::Condition;
use crate::automation::policy::Policy;
use crate::automation::spec::{Action, ActionKind, CatchUp, FireMode, ScheduleSpec, SourceRead, TriggerSource, TriggerSpec, With};
use crate::automation::steps::Step;
use crate::model::{BOT_INSTRUCTIONS_LIMIT, PaneBot, USAGE_LIMIT_PROVIDERS};

/// The most schedules, and triggers, one spec makes.
pub const MAX_JOBS: usize = 16;
/// The largest spec read, in bytes.
pub const MAX_SPEC_BYTES: usize = 64 * 1024;

/// A schedule of the bot: when (a cron line or an RRULE) and what it is asked.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BotSchedule {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cron: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rrule: Option<String>,
    #[serde(default)]
    pub prompt: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catch_up: Option<CatchUp>,
    /// MC-144: a shell command that must exit 0 for the schedule to run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub precheck: Option<String>,
    /// MC-99: what it does and what that takes.
    #[serde(default, rename = "do", skip_serializing_if = "ActionKind::is_ask")]
    pub kind: ActionKind,
    #[serde(default, rename = "with", skip_serializing_if = "With::is_empty")]
    pub with: With,
    /// MC-187: a recipe of up to six steps run in place of the one request.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<Step>,
}

/// A trigger of the bot: what it listens to (as a trigger's `on`), which of its events it takes (MC-97: `where`, as a trigger's; an
/// old `on.filter` is read as conditions) and what it is asked.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "BotTriggerRead")]
pub struct BotTrigger {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub on: TriggerSource,
    #[serde(default, rename = "where", skip_serializing_if = "Vec::is_empty")]
    pub conditions: Vec<Condition>,
    pub prompt: String,
    /// MC-99: what it does, what that takes, and its policy.
    #[serde(default, rename = "do", skip_serializing_if = "ActionKind::is_ask")]
    pub kind: ActionKind,
    #[serde(default, rename = "with", skip_serializing_if = "With::is_empty")]
    pub with: With,
    #[serde(default, skip_serializing_if = "Policy::is_empty")]
    pub policy: Policy,
    /// MC-187: a recipe of up to six steps run in place of the one request.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<Step>,
}

impl BotTrigger {
    /// A trigger on `on` that asks `prompt` (every event, no policy).
    pub fn ask(on: TriggerSource, prompt: String) -> BotTrigger {
        BotTrigger {
            name: None,
            on,
            conditions: vec![],
            prompt,
            kind: ActionKind::Ask,
            with: With::default(),
            policy: Policy::default(),
            steps: vec![],
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BotTriggerRead {
    #[serde(default)]
    name: Option<String>,
    on: SourceRead,
    #[serde(default, rename = "where")]
    conditions: Vec<Condition>,
    #[serde(default)]
    prompt: String,
    #[serde(default, rename = "do")]
    kind: ActionKind,
    #[serde(default, rename = "with")]
    with: With,
    #[serde(default)]
    policy: Policy,
    #[serde(default)]
    steps: Vec<Step>,
}

impl From<BotTriggerRead> for BotTrigger {
    fn from(read: BotTriggerRead) -> BotTrigger {
        let (on, conditions) = read.on.with(read.conditions);
        BotTrigger {
            name: read.name,
            on,
            conditions,
            prompt: read.prompt,
            kind: read.kind,
            with: read.with,
            policy: read.policy,
            steps: read.steps,
        }
    }
}

/// One bot as a spec.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BotSpec {
    /// Its name (no `@`); a friendly one in the app's language when none is given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The agent (`claude`, `codex`, …); `claude` when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The permission mode its runs take (one of the agent's); the agent's default when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission: Option<String>,
    /// A workspace (its id or name) it works in as a workspace bot; an independent bot when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<String>,
    /// An independent bot's folder; `<data>/bots/<name>` when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget_per_day: Option<f64>,
    /// MC-226: fallback agent on usage limit for independent bots (`off` / `auto` / `claude` / `codex` / `gemini`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage_limit_fallback: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub schedules: Vec<BotSchedule>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub triggers: Vec<BotTrigger>,
    /// MC-140: `update_bot` adds these schedules and triggers to the bot's (one of the same name is replaced) instead of replacing
    /// them all.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub add_jobs: bool,
    /// MC-188: its schedules and triggers are made turned off (the person turns them on once they have seen the bot work). A
    /// template's and a sentence's draft start so: nothing is spent before the person says so.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub start_paused: bool,
}

impl BotSpec {
    /// Reads a spec from JSON text (at most [`MAX_SPEC_BYTES`]).
    pub fn parse(text: &str) -> Result<BotSpec, String> {
        if text.len() > MAX_SPEC_BYTES {
            return Err(format!("the spec is larger than {} KB", MAX_SPEC_BYTES / 1024));
        }
        serde_json::from_str(text).map_err(|e| format!("the spec is not valid: {e}"))
    }

    pub fn agent(&self) -> &str {
        self.agent.as_deref().map(str::trim).filter(|a| !a.is_empty()).unwrap_or("claude")
    }

    /// The name as given, made a handle (`@` and spaces aside); None when none is given.
    pub fn handle(&self) -> Option<String> {
        self.name.as_deref().map(str::trim).filter(|n| !n.is_empty()).and_then(PaneBot::handle_of)
    }

    /// The schedules and triggers it makes for the bot `handle`: each sent to `@handle` (a heartbeat) with the bot's agent and model,
    /// named as given or `<kind>-<n>`.
    pub fn jobs(&self, handle: &str) -> (Vec<ScheduleSpec>, Vec<TriggerSpec>) {
        let action = |prompt: &str, kind: ActionKind, with: &With, steps: &[Step]| Action {
            prompt: prompt.trim().to_string(),
            agent: Some(self.agent().to_string()),
            model: self.model.clone().filter(|m| !m.trim().is_empty()),
            worktree: false,
            mode: FireMode::Heartbeat,
            pane: Some(format!("@{handle}")),
            kind,
            with: with.clone(),
            steps: steps.to_vec(),
        };
        let named = |name: &Option<String>, kind: &str, n: usize| {
            name.as_deref().map(str::trim).filter(|n| !n.is_empty()).map(str::to_string).unwrap_or_else(|| format!("{handle}-{kind}-{n}"))
        };
        let schedules = self
            .schedules
            .iter()
            .enumerate()
            .map(|(i, s)| ScheduleSpec {
                name: named(&s.name, "schedule", i + 1),
                cron: s.cron.clone().filter(|c| !c.trim().is_empty()),
                rrule: s.rrule.clone().filter(|r| !r.trim().is_empty()),
                catch_up: s.catch_up.unwrap_or_default(),
                precheck: s.precheck.as_deref().map(str::trim).filter(|c| !c.is_empty()).map(str::to_string),
                enabled: !self.start_paused,
                action: action(&s.prompt, s.kind, &s.with, &s.steps),
            })
            .collect();
        let triggers = self
            .triggers
            .iter()
            .enumerate()
            .map(|(i, t)| TriggerSpec {
                name: named(&t.name, "trigger", i + 1),
                on: t.on.clone(),
                enabled: !self.start_paused,
                conditions: t.conditions.clone(),
                action: action(&t.prompt, t.kind, &t.with, &t.steps),
                policy: t.policy.clone(),
            })
            .collect();
        (schedules, triggers)
    }

    /// MC-140: whether one of its jobs is given the name `name`.
    pub fn names_job(&self, name: &str) -> bool {
        self.schedules.iter().map(|s| &s.name).chain(self.triggers.iter().map(|t| &t.name)).flatten().any(|n| n.trim() == name)
    }

    /// MC-140: names each job left without one after those in `taken` (the bot's jobs), so a job added beside them replaces none.
    pub fn name_jobs(&mut self, handle: &str, taken: &[String]) {
        let mut used: Vec<String> = taken.to_vec();
        used.extend(self.schedules.iter().map(|s| &s.name).chain(self.triggers.iter().map(|t| &t.name)).flatten().cloned());
        let mut free = |kind: &str| {
            let name = (1..).map(|n| format!("{handle}-{kind}-{n}")).find(|name| !used.contains(name)).unwrap_or_default();
            used.push(name.clone());
            Some(name)
        };
        let unnamed = |name: &Option<String>| name.as_deref().is_none_or(|n| n.trim().is_empty());
        for job in self.schedules.iter_mut().filter(|s| unnamed(&s.name)) {
            job.name = free("schedule");
        }
        for job in self.triggers.iter_mut().filter(|t| unnamed(&t.name)) {
            job.name = free("trigger");
        }
    }

    /// Why it cannot be made: an unknown agent or permission, a bad name, budget, folder or job. `providers` are the agents the app
    /// runs; `permissions` gives an agent's modes.
    pub fn validate(&self, providers: &[&str], permissions: impl Fn(&str) -> &'static [&'static str]) -> Result<(), String> {
        let agent = self.agent();
        if !providers.contains(&agent) {
            return Err(format!("unknown agent '{agent}': use {}", providers.join(", ")));
        }
        if let Some(name) = self.name.as_deref().map(str::trim).filter(|n| !n.is_empty())
            && PaneBot::handle_of(name).is_none()
        {
            return Err(format!("'{name}' is not a bot's name: 1 to 32 letters or digits (-, _ and . between them)"));
        }
        if let Some(mode) = self.permission.as_deref()
            && !permissions(agent).contains(&mode)
        {
            return Err(format!("'{mode}' is not a permission of {agent}: use {}", permissions(agent).join(", ")));
        }
        if let Some(model) = &self.model
            && (model.chars().count() > 120 || model.chars().any(char::is_control))
        {
            return Err("the model name is not valid".into());
        }
        if self.instructions.as_deref().is_some_and(|t| t.trim().len() > BOT_INSTRUCTIONS_LIMIT) {
            return Err("the instructions are longer than 16 KB".into());
        }
        if let Some(budget) = self.budget_per_day
            && !(budget.is_finite() && budget > 0.0)
        {
            return Err("budgetPerDay is a number of dollars above 0".into());
        }
        if let Some(raw) = self.usage_limit_fallback.as_deref().map(str::trim).filter(|v| !v.is_empty())
            && !raw.eq_ignore_ascii_case("off")
        {
            if self.workspace.is_some() {
                return Err("usageLimitFallback is only supported for independent bots".into());
            }
            if !raw.eq_ignore_ascii_case("auto") {
                let Some(known) = USAGE_LIMIT_PROVIDERS.iter().find(|p| p.eq_ignore_ascii_case(raw)) else {
                    return Err(format!("usageLimitFallback must be off, auto, or one of: {}", USAGE_LIMIT_PROVIDERS.join(", ")));
                };
                if known.eq_ignore_ascii_case(agent) {
                    return Err("usageLimitFallback cannot be the same as the bot's agent".into());
                }
            }
        }
        if self.folder.as_deref().is_some_and(|f| f.trim().is_empty() || f.chars().any(char::is_control)) {
            return Err("the folder is not a path".into());
        }
        if self.folder.is_some() && self.workspace.is_some() {
            return Err("a workspace bot works in its workspace: give a folder or a workspace, not both".into());
        }
        if self.schedules.len() > MAX_JOBS || self.triggers.len() > MAX_JOBS {
            return Err(format!("at most {MAX_JOBS} schedules and {MAX_JOBS} triggers"));
        }
        let (schedules, triggers) = self.jobs(&self.handle().unwrap_or_else(|| "bot".into()));
        for spec in &schedules {
            spec.validate(providers).map_err(|e| format!("schedule '{}': {e}", spec.name))?;
        }
        for spec in &triggers {
            spec.validate(providers).map_err(|e| format!("trigger '{}': {e}", spec.name))?;
        }
        let mut names: Vec<&str> = schedules.iter().map(|s| s.name.as_str()).chain(triggers.iter().map(|t| t.name.as_str())).collect();
        names.sort_unstable();
        if names.windows(2).any(|w| w[0] == w[1]) {
            return Err("two jobs share a name".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::automation::spec::GitHubEvent;

    const PROVIDERS: [&str; 2] = ["claude", "codex"];

    fn modes(agent: &str) -> &'static [&'static str] {
        crate::normalize::permission_modes(agent)
    }

    #[test]
    fn a_spec_reads_from_json_and_makes_jobs_sent_to_its_bot() {
        let spec = BotSpec::parse(
            r#"{"name":"PR집사","agent":"codex","permission":"acceptEdits","instructions":"Review PRs.","budgetPerDay":3,
                "schedules":[{"cron":"0 9 * * 1-5","prompt":"Summarize open PRs."}],
                "triggers":[{"name":"new-pr","on":{"type":"github","events":["pr_opened"],"repo":"owner/repo"},"prompt":"Review it."}]}"#,
        )
        .unwrap();
        assert!(spec.validate(&PROVIDERS, modes).is_ok());
        assert_eq!(spec.handle().as_deref(), Some("PR집사"));
        let (schedules, triggers) = spec.jobs("PR집사");
        assert_eq!(schedules[0].name, "PR집사-schedule-1");
        assert_eq!(schedules[0].action.bot().as_deref(), Some("PR집사"));
        assert_eq!(schedules[0].action.agent(), "codex");
        assert_eq!(triggers[0].name, "new-pr");
        assert_eq!(triggers[0].on, TriggerSource::Github { events: vec![GitHubEvent::PrOpened], repo: Some("owner/repo".into()) });
        let back = BotSpec::parse(&serde_json::to_string(&spec).unwrap()).unwrap();
        assert_eq!(back, spec, "it writes the shape it reads");
    }

    /// MC-97: a trigger's `where` reaches its job; an agent's old `filter` is read as conditions; a bad condition is refused.
    #[test]
    fn a_spec_s_trigger_takes_where_and_an_old_filter() {
        let spec = BotSpec::parse(
            r#"{"triggers":[{"on":{"type":"github","events":["pr_opened"],"filter":{"base":"main"}},
                "where":[{"labels":{"has":"bot:dev"}}],"prompt":"Review it."}]}"#,
        )
        .unwrap();
        assert!(spec.validate(&PROVIDERS, modes).is_ok());
        let (_, triggers) = spec.jobs("dev");
        assert_eq!(triggers[0].conditions.iter().map(|c| c.words()).collect::<Vec<_>>(), vec!["base?=main", "labels has bot:dev"]);
        let back = BotSpec::parse(&serde_json::to_string(&spec).unwrap()).unwrap();
        assert_eq!(back, spec);
        let bad = BotSpec::parse(r#"{"triggers":[{"on":{"type":"webhook"},"where":[{"a":{"matches":"("}}],"prompt":"p"}]}"#).unwrap();
        assert!(bad.validate(&PROVIDERS, modes).unwrap_err().contains("regular expression"));
        assert!(
            BotSpec::parse(r#"{"triggers":[{"on":{"type":"webhook"},"prompt":"p","sneaky":1}]}"#).is_err(),
            "unknown fields are refused"
        );
    }

    /// MC-99: a trigger's `do`, `with` and `policy` reach its job and read back; a run without its command is refused; a spec
    /// without them reads as before (`ask`).
    #[test]
    fn a_spec_s_trigger_takes_do_with_and_policy() {
        let spec = BotSpec::parse(
            r#"{"name":"릴리스","triggers":[{"on":{"type":"event","name":"release.asked"},"do":"run",
                "with":{"command":"/release {{data.version}}"},"policy":{"oncePer":"subject"}}]}"#,
        )
        .unwrap();
        assert!(spec.validate(&PROVIDERS, modes).is_ok());
        let (_, triggers) = spec.jobs("릴리스");
        assert_eq!(triggers[0].action.kind, ActionKind::Run);
        assert_eq!(triggers[0].action.with.command.as_deref(), Some("/release {{data.version}}"));
        assert!(triggers[0].policy.approves(&triggers[0].action), "a run asks first by default");
        assert_eq!(BotSpec::parse(&serde_json::to_string(&spec).unwrap()).unwrap(), spec);
        let wrong = |json: &str| BotSpec::parse(json).and_then(|s| s.validate(&PROVIDERS, modes)).unwrap_err();
        assert!(wrong(r#"{"triggers":[{"on":{"type":"webhook"},"do":"run"}]}"#).contains("with.command"));
        assert!(wrong(r#"{"triggers":[{"on":{"type":"webhook"},"do":"ask","with":{"pr":true},"prompt":"p"}]}"#).contains("with.pr"));
        assert!(wrong(r#"{"schedules":[{"cron":"0 9 * * *","do":"run","with":{"command":"/x"}}]}"#).contains("approval"));
        let plain = BotSpec::parse(r#"{"triggers":[{"on":{"type":"webhook"},"prompt":"p"}]}"#).unwrap();
        assert_eq!(plain.triggers[0].kind, ActionKind::Ask);
        assert!(!serde_json::to_string(&plain).unwrap().contains("\"do\""), "ask is not written");
    }

    /// MC-187: a recipe of steps reaches its job and reads back; seven steps are refused; a spec without steps writes none.
    #[test]
    fn a_spec_s_job_takes_steps() {
        let spec = BotSpec::parse(
            r#"{"name":"점검","schedules":[{"cron":"0 9 * * *","steps":[
                {"id":"check","do":"shell","run":"npm test"},
                {"id":"pick","do":"decide","prompt":"Fix? {{steps.check.output}}","routes":["quiet","fix"]},
                {"id":"work","do":"ask","prompt":"Fix: {{steps.check.output}}","when":"steps.pick.route == fix"}]}]}"#,
        )
        .unwrap();
        assert!(spec.validate(&PROVIDERS, modes).is_ok());
        let (schedules, _) = spec.jobs("점검");
        assert_eq!(schedules[0].action.steps.len(), 3);
        assert_eq!(BotSpec::parse(&serde_json::to_string(&spec).unwrap()).unwrap(), spec);
        let seven = (0..7).map(|i| format!(r#"{{"id":"s{i}","do":"shell","run":"true"}}"#)).collect::<Vec<_>>().join(",");
        let wrong = BotSpec::parse(&format!(r#"{{"schedules":[{{"cron":"0 9 * * *","steps":[{seven}]}}]}}"#)).unwrap();
        assert!(wrong.validate(&PROVIDERS, modes).unwrap_err().contains("at most 6"));
        let plain = BotSpec::parse(r#"{"schedules":[{"cron":"0 9 * * *","prompt":"p"}]}"#).unwrap();
        assert!(!serde_json::to_string(&plain).unwrap().contains("steps"));
        assert!(crate::bot_risk::risks(&spec, "manual", "/h").contains(&crate::bot_risk::Risk::Shell("npm test".into())));
    }

    /// MC-188: a spec that starts paused makes its jobs turned off; without it they are on, as before.
    #[test]
    fn a_spec_may_start_paused() {
        let json = |paused: &str| {
            format!(
                r#"{{"name":"a","schedules":[{{"cron":"0 9 * * *","prompt":"p"}}],"triggers":[{{"on":{{"type":"webhook"}},"prompt":"p"}}]{paused}}}"#
            )
        };
        let on = BotSpec::parse(&json("")).unwrap();
        let (s, t) = on.jobs("a");
        assert!(s[0].enabled && t[0].enabled);
        assert!(!serde_json::to_string(&on).unwrap().contains("startPaused"));
        let off = BotSpec::parse(&json(r#","startPaused":true"#)).unwrap();
        let (s, t) = off.jobs("a");
        assert!(!s[0].enabled && !t[0].enabled);
        assert_eq!(BotSpec::parse(&serde_json::to_string(&off).unwrap()).unwrap(), off);
    }

    #[test]
    fn a_spec_says_what_is_wrong() {
        let wrong = |json: &str| BotSpec::parse(json).and_then(|s| s.validate(&PROVIDERS, modes)).unwrap_err();
        assert!(wrong(r#"{"agent":"nope"}"#).contains("unknown agent"));
        assert!(wrong(r#"{"name":"two words"}"#).contains("not a bot's name"));
        assert!(wrong(r#"{"agent":"codex","permission":"plan"}"#).contains("not a permission"));
        assert!(wrong(r#"{"budgetPerDay":0}"#).contains("budgetPerDay"));
        assert!(wrong(r#"{"folder":"/tmp/x","workspace":"w1"}"#).contains("not both"));
        assert!(wrong(r#"{"schedules":[{"cron":"every day","prompt":"p"}]}"#).contains("schedule"));
        assert!(wrong(r#"{"schedules":[{"name":"a","cron":"0 9 * * *","prompt":"p"}],"triggers":[{"name":"a","on":{"type":"webhook"},"prompt":"q"}]}"#).contains("share a name"));
        assert!(wrong(r#"{"sneaky":true}"#).contains("not valid"), "unknown fields are refused");
        assert!(BotSpec::parse(&"x".repeat(MAX_SPEC_BYTES + 1)).unwrap_err().contains("larger"));
        assert!(BotSpec::parse("{}").unwrap().validate(&PROVIDERS, modes).is_ok(), "an empty spec is a plain Claude bot");
    }
}
