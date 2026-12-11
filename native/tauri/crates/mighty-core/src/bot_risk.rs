//! MC-144: what a person should know before allowing a bot someone else proposed (an agent's `create_bot` / `update_bot`,
//! `mighty bot new`), and which permission is wider than which — the rule for an agent that asks a bot which may do more than itself.

use crate::automation::spec::{ActionKind, TriggerSource};
use crate::automation::steps::StepKind;
use crate::bot_spec::{BotSpec, BotTrigger};

/// A thing the approval sheet warns of.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Risk {
    /// Its runs ask nothing (`fullAccess`), or let the agent decide (`auto`).
    Permission(String),
    /// Something starts it on its own and nothing caps what it spends in a day.
    NoBudget,
    /// The trigger so named acts on what people outside may write, and the person turned its approval off or it asks for none.
    OutsideInput(String),
    /// The trigger so named runs a command or merges without the person's approval.
    Unattended(String),
    /// The app itself runs this shell command (a standing order's check, a schedule's precheck).
    Shell(String),
    /// It works in a folder that holds more than a project.
    Folder(String),
}

/// How much a permission mode lets an agent do without asking: 0 nothing, up to 4 everything.
pub fn reach(permission: &str) -> u8 {
    match permission {
        "plan" => 0,
        "acceptEdits" => 2,
        "auto" => 3,
        "fullAccess" => 4,
        // manual, onRequest and any name the app does not know (normalized to manual).
        _ => 1,
    }
}

/// MC-176: three plain-language permission presets for everyday users, mapped onto each agent's underlying CLI modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EasyPermission {
    /// Drafts, summaries and proposals only; no file edits.
    ReadOnly,
    /// May create and organize files only inside the bot's own folder.
    FolderOnly,
    /// Runs freely inside the workspace while confirming risky or external actions (claude's `auto`, codex's `onRequest`; not offered where only `fullAccess` is wider).
    FreeConfirm,
}

impl EasyPermission {
    pub const ALL: [EasyPermission; 3] = [EasyPermission::ReadOnly, EasyPermission::FolderOnly, EasyPermission::FreeConfirm];

    pub fn id(self) -> &'static str {
        match self {
            EasyPermission::ReadOnly => "readOnly",
            EasyPermission::FolderOnly => "folderOnly",
            EasyPermission::FreeConfirm => "freeConfirm",
        }
    }

    pub fn parse(id: &str) -> Option<EasyPermission> {
        match id.trim() {
            "readOnly" => Some(EasyPermission::ReadOnly),
            "folderOnly" => Some(EasyPermission::FolderOnly),
            "freeConfirm" => Some(EasyPermission::FreeConfirm),
            _ => None,
        }
    }

    pub fn label_key(self) -> &'static str {
        match self {
            EasyPermission::ReadOnly => "bot.permission.preset.readOnly",
            EasyPermission::FolderOnly => "bot.permission.preset.folderOnly",
            EasyPermission::FreeConfirm => "bot.permission.preset.freeConfirm",
        }
    }

    pub fn hint_key(self) -> &'static str {
        match self {
            EasyPermission::ReadOnly => "bot.permission.preset.readOnlyHint",
            EasyPermission::FolderOnly => "bot.permission.preset.folderOnlyHint",
            EasyPermission::FreeConfirm => "bot.permission.preset.freeConfirmHint",
        }
    }

    /// Underlying CLI permission mode for `provider` (always in `normalize::permission_modes(provider)`), or `None` when the provider
    /// has no mode that does what the preset says: FreeConfirm needs one that runs on its own yet still asks before shell and outside
    /// actions (claude's `auto`, codex's `onRequest`); the others' only wider mode than their FolderOnly one is `fullAccess`, which asks
    /// nothing, so they are not offered it.
    pub fn mode_for(self, provider: &str) -> Option<&'static str> {
        let modes = crate::normalize::permission_modes(provider);
        match self {
            EasyPermission::ReadOnly => Some(if modes.contains(&"plan") { "plan" } else { "manual" }),
            EasyPermission::FolderOnly => Some(if modes.contains(&"acceptEdits") { "acceptEdits" } else { "manual" }),
            EasyPermission::FreeConfirm => ["auto", "onRequest"].into_iter().find(|mode| modes.contains(mode)),
        }
    }

    /// The presets `provider` offers, in [`EasyPermission::ALL`]'s order.
    pub fn offered(provider: &str) -> Vec<EasyPermission> {
        EasyPermission::ALL.into_iter().filter(|preset| preset.mode_for(provider).is_some()).collect()
    }

    /// The easy preset matching `mode` on `provider`, or `None` when `mode` is an advanced/custom CLI mode.
    pub fn from_mode(provider: &str, mode: &str) -> Option<EasyPermission> {
        let mode = mode.trim();
        if mode.is_empty() {
            return None;
        }
        EasyPermission::ALL.into_iter().find(|preset| preset.mode_for(provider) == Some(mode))
    }
}

/// Whether an agent working under `caller` asking a bot that works under `bot` would get done what it must ask for itself: the bot
/// works without asking (`auto`, `fullAccess`), or edits for one that only plans, and may do more than the caller.
pub fn widens(caller: &str, bot: &str) -> bool {
    let (caller, bot) = (reach(caller), reach(bot));
    bot > caller && (bot >= 3 || (caller == 0 && bot >= 2))
}

/// Whether people the person may not know can write what the source brings (MC-185: the doctor's rule too).
pub fn from_outside(source: &TriggerSource) -> bool {
    match source {
        TriggerSource::Github { .. }
        | TriggerSource::Linear { .. }
        | TriggerSource::Webhook { .. }
        | TriggerSource::Mcp { .. }
        | TriggerSource::Web { .. }
        | TriggerSource::Folder { .. } => true,
        TriggerSource::Standing { .. } | TriggerSource::Event { .. } | TriggerSource::Bot { .. } => false,
    }
}

/// Folders that hold a person's whole life or the system, not a project (`home` is the person's own folder).
pub fn is_wide_folder(folder: &str, home: &str) -> bool {
    wide_folder(folder, home)
}

/// Folders that hold a person's whole life or the system, not a project (`home` is the person's own folder).
fn wide_folder(folder: &str, home: &str) -> bool {
    let plain = |p: &str| {
        let p = p.trim().replace('\\', "/");
        // MC-148: the same folder however it is written: no empty and no `.` part.
        let parts: Vec<&str> = p.split('/').filter(|part| !part.is_empty() && *part != ".").collect();
        let p = format!("{}{}", if p.starts_with('/') { "/" } else { "" }, parts.join("/")).to_lowercase();
        // Where the Mac keeps them.
        let p = match p.strip_prefix("/private") {
            Some(rest) if ["/etc", "/var"].iter().any(|root| rest == *root || rest.starts_with(&format!("{root}/"))) => rest.to_string(),
            _ => p,
        };
        if p.ends_with(':') { format!("{p}/") } else { p }
    };
    let home = plain(home);
    let raw = folder.trim();
    let folder = match raw.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with(['/', '\\']) => plain(&format!("{home}{rest}")),
        _ => plain(raw),
    };
    let inside = |name: &str| folder == format!("{home}/{name}") || folder.starts_with(&format!("{home}/{name}/"));
    // The home itself, or any folder above it (`/`, `/Users`, `C:/`).
    home == folder
        || folder == "/"
        || home.starts_with(&format!("{}/", folder.trim_end_matches('/')))
        || folder.split('/').any(|part| part == "..")
        || [".ssh", ".aws", ".gnupg", ".config", ".claude", ".codex", ".kube", "library/keychains"].iter().any(|n| inside(n))
        || ["/etc", "/system", "/usr", "/bin", "/sbin", "c:/windows"]
            .iter()
            .any(|root| folder == *root || folder.starts_with(&format!("{root}/")))
}

fn name_of(trigger: &BotTrigger, n: usize) -> String {
    trigger.name.clone().filter(|t| !t.trim().is_empty()).unwrap_or_else(|| format!("{}-{n}", trigger.on.kind()))
}

/// What the sheet warns of, the gravest first. `permission` is the mode the bot's runs will take (the spec's, else the bot's own now).
pub fn risks(spec: &BotSpec, permission: &str, home: &str) -> Vec<Risk> {
    let mut out = vec![];
    if reach(permission) >= 3 {
        out.push(Risk::Permission(permission.to_string()));
    }
    if let Some(folder) = spec.folder.as_deref().filter(|f| wide_folder(f, home)) {
        out.push(Risk::Folder(folder.trim().to_string()));
    }
    for (i, trigger) in spec.triggers.iter().enumerate() {
        let kind = crate::automation::spec::kind_of(trigger.kind, &trigger.steps);
        let acts = matches!(kind, ActionKind::Run) || (kind == ActionKind::Develop && trigger.with.merge());
        let asks = trigger.policy.approve.unwrap_or(acts);
        if acts && !asks {
            out.push(Risk::Unattended(name_of(trigger, i + 1)));
        }
        let works = matches!(kind, ActionKind::Develop | ActionKind::Run) || (kind == ActionKind::Ask && reach(permission) >= 3);
        if from_outside(&trigger.on) && works && !asks && trigger.conditions.is_empty() {
            out.push(Risk::OutsideInput(name_of(trigger, i + 1)));
        }
        if let TriggerSource::Standing { command, .. } = &trigger.on {
            out.push(Risk::Shell(command.trim().to_string()));
        }
        // MC-178: a folder trigger pointing at the home directory or a sensitive system folder warns the person.
        if let TriggerSource::Folder { path: Some(folder), .. } = &trigger.on
            && !folder.trim().is_empty()
            && wide_folder(folder, home)
        {
            out.push(Risk::Folder(folder.trim().to_string()));
        }
    }
    out.extend(spec.schedules.iter().filter_map(|s| s.precheck.as_deref()).map(|c| Risk::Shell(c.trim().to_string())));
    // MC-187: the app runs a recipe's shell steps by itself, too.
    let steps = spec.schedules.iter().flat_map(|s| &s.steps).chain(spec.triggers.iter().flat_map(|t| &t.steps));
    out.extend(steps.filter(|s| s.kind == StepKind::Shell).filter_map(|s| s.run.as_deref()).map(|c| Risk::Shell(c.trim().to_string())));
    if spec.budget_per_day.is_none() && !(spec.schedules.is_empty() && spec.triggers.is_empty()) {
        out.push(Risk::NoBudget);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(json: serde_json::Value) -> BotSpec {
        BotSpec::parse(&json.to_string()).unwrap()
    }

    #[test]
    fn an_agent_may_not_borrow_a_wider_permission() {
        for (caller, bot, wider) in [
            ("manual", "fullAccess", true),
            ("acceptEdits", "auto", true),
            ("auto", "fullAccess", true),
            ("plan", "acceptEdits", true),
            ("manual", "acceptEdits", false),
            ("plan", "manual", false),
            ("fullAccess", "fullAccess", false),
            ("fullAccess", "manual", false),
            ("nonsense", "fullAccess", true),
        ] {
            assert_eq!(widens(caller, bot), wider, "{caller} → {bot}");
        }
    }

    #[test]
    fn a_proposed_bot_is_warned_of_what_it_could_do() {
        let quiet = spec(serde_json::json!({"name": "a", "instructions": "x"}));
        assert!(risks(&quiet, "manual", "/Users/kim").is_empty());
        let wild = spec(serde_json::json!({
            "name": "a", "permission": "fullAccess", "folder": "~/.ssh",
            "schedules": [{"cron": "0 9 * * *", "prompt": "p", "precheck": "test -f x"}],
            "triggers": [
                {"name": "ci", "on": {"type": "github", "events": ["pr_opened"]}, "prompt": "fix", "do": "develop"},
                {"on": {"type": "webhook"}, "do": "run", "with": {"command": "/release"}, "policy": {"approve": false}},
                {"on": {"type": "standing", "command": "curl x", "everyMinutes": 10, "dailyCap": 2}, "prompt": "p"}
            ]
        }));
        assert_eq!(
            risks(&wild, "fullAccess", "/Users/kim"),
            vec![
                Risk::Permission("fullAccess".into()),
                Risk::Folder("~/.ssh".into()),
                Risk::OutsideInput("ci".into()),
                Risk::Unattended("webhook-2".into()),
                Risk::OutsideInput("webhook-2".into()),
                Risk::Shell("curl x".into()),
                Risk::Shell("test -f x".into()),
                Risk::NoBudget,
            ]
        );
        let careful = spec(serde_json::json!({
            "name": "a", "budgetPerDay": 2.0,
            "triggers": [{"on": {"type": "webhook"}, "do": "run", "with": {"command": "/release"}}]
        }));
        assert!(risks(&careful, "manual", "/Users/kim").is_empty(), "a run asks by default");
    }

    #[test]
    fn a_folder_that_holds_more_than_a_project_is_told() {
        for wide in
            ["~", "~/", "/", "/Users", "/Users/kim/", "/users/KIM", "~/.claude", "/Users/kim/.aws/x", "/etc", "~/code/../.ssh", "/System/x"]
        {
            assert!(wide_folder(wide, "/Users/kim"), "{wide}");
        }
        for same in ["~/.", "/Users/kim/.", "/Users//kim", "~/./.ssh", "~//.ssh", "/private/etc", "/private/etc/x", "//"] {
            assert!(wide_folder(same, "/Users/kim"), "{same}");
        }
        for fine in ["~/code/shop", "/Users/kim/code", "/tmp/x", "~/.claudette", "/etcetera", "/Users/kimberly/x"] {
            assert!(!wide_folder(fine, "/Users/kim"), "{fine}");
        }
        for wide in ["C:\\", "C:\\Users", "c:\\users\\kim", "C:\\Windows\\System32"] {
            assert!(wide_folder(wide, "C:\\Users\\kim"), "{wide}");
        }
        assert!(!wide_folder("D:\\work", "C:\\Users\\kim"));
    }

    #[test]
    fn a_recipe_s_shell_step_is_a_run_to_the_sheet() {
        let shell = |approve: Option<bool>| {
            let mut trigger = serde_json::json!({
                "name": "pr", "on": {"type": "github", "events": ["pr_opened"]},
                "steps": [{"id": "t", "do": "shell", "run": "npm test"}, {"id": "w", "do": "ask", "prompt": "fix"}]
            });
            if let Some(a) = approve {
                trigger["policy"] = serde_json::json!({ "approve": a });
            }
            spec(serde_json::json!({"name": "a", "budgetPerDay": 1.0, "triggers": [trigger]}))
        };
        assert_eq!(risks(&shell(None), "manual", "/Users/kim"), vec![Risk::Shell("npm test".into())], "it asks by default, as a run does");
        assert_eq!(
            risks(&shell(Some(false)), "manual", "/Users/kim"),
            vec![Risk::Unattended("pr".into()), Risk::OutsideInput("pr".into()), Risk::Shell("npm test".into())]
        );
    }

    /// MC-176: every easy permission preset maps onto a valid CLI permission mode for every provider and round-trips cleanly.
    #[test]
    fn easy_permission_presets_map_to_valid_provider_modes() {
        for provider in crate::wire::PROVIDERS {
            let valid = crate::normalize::permission_modes(provider);
            for preset in EasyPermission::offered(provider) {
                let mode = preset.mode_for(provider).unwrap();
                assert!(valid.contains(&mode), "{provider} {:?} -> {mode} not in {valid:?}", preset);
                assert_eq!(EasyPermission::parse(preset.id()), Some(preset));
            }
        }
        assert_eq!(EasyPermission::ReadOnly.mode_for("claude"), Some("plan"));
        assert_eq!(EasyPermission::FolderOnly.mode_for("claude"), Some("acceptEdits"));
        assert_eq!(EasyPermission::FreeConfirm.mode_for("claude"), Some("auto"));
        assert_eq!(EasyPermission::from_mode("claude", "plan"), Some(EasyPermission::ReadOnly));
        assert_eq!(EasyPermission::from_mode("claude", "acceptEdits"), Some(EasyPermission::FolderOnly));
        assert_eq!(EasyPermission::from_mode("claude", "auto"), Some(EasyPermission::FreeConfirm));
        assert_eq!(EasyPermission::from_mode("claude", "fullAccess"), None, "fullAccess stays under advanced");
        assert_eq!(EasyPermission::from_mode("claude", "manual"), None, "explicit manual stays under advanced");
        assert_eq!(EasyPermission::ReadOnly.mode_for("codex"), Some("manual"));
        assert_eq!(EasyPermission::FolderOnly.mode_for("codex"), Some("acceptEdits"));
        assert_eq!(EasyPermission::FreeConfirm.mode_for("codex"), Some("onRequest"));
        assert_eq!(EasyPermission::from_mode("codex", "onRequest"), Some(EasyPermission::FreeConfirm));
        assert_eq!(EasyPermission::from_mode("codex", "fullAccess"), None);
        assert_eq!(EasyPermission::FolderOnly.mode_for("pi"), Some("manual"), "pi never escalates folderOnly to fullAccess");
    }

    /// The preset that says it confirms risky actions never maps to a mode that asks nothing, and a bot in fullAccess is never shown as it.
    #[test]
    fn the_confirming_preset_is_never_full_access() {
        for provider in crate::wire::PROVIDERS {
            assert_ne!(EasyPermission::FreeConfirm.mode_for(provider), Some("fullAccess"), "{provider}");
            assert_eq!(EasyPermission::from_mode(provider, "fullAccess"), None, "{provider}");
        }
        for provider in ["gemini", "pi", "opencode", "hermes"] {
            assert_eq!(EasyPermission::FreeConfirm.mode_for(provider), None, "{provider} has no mode that runs freely and still asks");
            assert!(!EasyPermission::offered(provider).contains(&EasyPermission::FreeConfirm), "{provider}");
        }
    }

    /// MC-178: a folder trigger pointing at home or a system folder triggers Risk::Folder, and web/folder triggers are from_outside.
    #[test]
    fn folder_and_web_triggers_report_expected_risks() {
        let wide_watch = spec(serde_json::json!({
            "name": "drop",
            "budgetPerDay": 2.0,
            "triggers": [
                {"name": "home-watch", "on": {"type": "folder", "path": "~"}, "prompt": "p"},
                {"name": "rss", "on": {"type": "web", "url": "https://example.com/feed.xml"}, "prompt": "p"}
            ]
        }));
        let found = risks(&wide_watch, "fullAccess", "/Users/kim");
        assert!(found.contains(&Risk::Folder("~".into())), "{found:?}");
        assert!(found.contains(&Risk::OutsideInput("home-watch".into())), "{found:?}");
        assert!(found.contains(&Risk::OutsideInput("rss".into())), "{found:?}");
        assert!(is_wide_folder("/etc", "/Users/kim"));
        assert!(!is_wide_folder("inbox", "/Users/kim"));
    }
}
