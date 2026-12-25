//! MC-144: what stands between an agent and the bots.
//!
//! - The sheet a proposed bot is allowed on ([`lines`], [`show`]): everything the bot would be told and do — its whole instructions,
//!   every schedule's and trigger's request and command, what an update takes away — and what to be careful of
//!   (`mighty_core::bot_risk`), the warnings first. Nothing of the spec is cut short. What no one sees in it is taken out.
//! - One sheet of an agent's at a time ([`Sheet::open`]): the next is refused until the person answers, so they cannot be piled up.
//! - An agent asking a bot that may do more than itself ([`must_ask`]): the request waits for the person, who may allow it once or
//!   for that pane and bot until the app closes ([`ask_person`]).

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

use mighty_core::automation::outside::clean;
use mighty_core::bot_recipe::ImportWarning;
use mighty_core::bot_risk::{Risk, risks, widens};
use mighty_core::bot_spec::BotSpec;
use mighty_core::locale::Locale;
use mighty_native::surface::{DialogButton, DialogResult, DialogSpec};
use mighty_native::ui::{Content, El, Kind, Wrapping};

use crate::host::Host;

/// The tallest a sheet's lines grow before they scroll.
const SHEET_HEIGHT: f64 = 420.0;

static OPEN: AtomicBool = AtomicBool::new(false);

/// The one sheet an agent may have open; dropped, the next may open.
pub struct Sheet;

impl Sheet {
    pub fn open() -> Option<Sheet> {
        // An eagerly constructed Sheet on the rejected path would drop and unlock the first one.
        OPEN.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).ok().map(|_| Sheet)
    }
}

impl Drop for Sheet {
    fn drop(&mut self) {
        OPEN.store(false, Ordering::SeqCst);
    }
}

/// A risk in the app's language.
pub fn risk_words(l: &Locale, agent: &str, risk: &Risk) -> String {
    let words = match risk {
        Risk::Permission(mode) => {
            l.get_with("bot.risk.permission", &[("mode", &mighty_composer::runtime::permission_label(agent, mode, l))])
        }
        Risk::NoBudget => l.get("bot.risk.noBudget"),
        Risk::OutsideInput(name) => l.get_with("bot.risk.outside", &[("name", name)]),
        Risk::Unattended(name) => l.get_with("bot.risk.unattended", &[("name", name)]),
        Risk::Shell(command) => l.get_with("bot.risk.shell", &[("command", command)]),
        Risk::Folder(folder) => l.get_with("bot.risk.folder", &[("folder", folder)]),
    };
    format!("⚠️ {}", clean(&words))
}

/// A text of the spec as the sheet shows it: whole, what no one sees taken out.
fn whole(text: &str) -> String {
    clean(text).trim().to_string()
}

/// MC-177: an untrusted recipe import warning in the app's language.
pub fn import_warning_words(l: &Locale, warning: &ImportWarning) -> String {
    let words = match warning {
        ImportWarning::HiddenUnicode => l.get("bot.recipe.warn.hiddenUnicode"),
        ImportWarning::PromptInjection(snippet) => l.get_with("bot.recipe.warn.promptInjection", &[("snippet", snippet)]),
        ImportWarning::DangerousShell(detail) => l.get_with("bot.recipe.warn.shell", &[("detail", detail)]),
        ImportWarning::OutboundSend(detail) => l.get_with("bot.recipe.warn.outbound", &[("detail", detail)]),
        ImportWarning::SecretStripped => l.get("bot.recipe.warn.secret"),
        ImportWarning::PermissionDowngraded(mode) => l.get_with("bot.recipe.warn.permission", &[("mode", mode)]),
        ImportWarning::FolderStripped => l.get("bot.recipe.warn.folder"),
    };
    format!("⚠️ {}", clean(&words))
}

/// The sheet's lines: who asks, the warnings, the bot, its agent, permission, place, budget and instructions, then each job with its
/// request and command, and the jobs an update takes away. `permission` is the mode its runs will take.
#[cfg(test)]
pub fn lines(l: &Locale, spec: &BotSpec, origin: &str, permission: &str, home: &str, replaced: &[String]) -> Vec<String> {
    lines_with_extra(l, spec, origin, permission, home, replaced, &[])
}

/// [`lines`] with additional warnings (e.g. MC-177 recipe import prompt-injection/static scan warnings) placed right at the top.
pub fn lines_with_extra(
    l: &Locale,
    spec: &BotSpec,
    origin: &str,
    permission: &str,
    home: &str,
    replaced: &[String],
    extra_warnings: &[String],
) -> Vec<String> {
    let agent = spec.agent();
    let mut lines = vec![l.get_with("bot.approve.origin", &[("origin", &whole(origin))])];
    lines.extend(extra_warnings.iter().map(|w| {
        let body = w.trim_start_matches("⚠️").trim_start_matches('⚠').trim();
        format!("⚠️ {}", clean(body))
    }));
    lines.extend(risks(spec, permission, home).iter().map(|risk| risk_words(l, agent, risk)));
    let name = spec.handle().map(|h| format!("@{h}")).unwrap_or_else(|| l.get("bot.approve.friendlyName"));
    let model = spec.model.as_deref().map(|m| format!(" · {}", whole(m))).unwrap_or_default();
    lines.push(format!("{name} · {}{model}", mighty_run::providers::name(agent)));
    lines.push(format!("{}: {}", l.get("bot.dialog.permission"), mighty_composer::runtime::permission_label(agent, permission, l)));
    lines.push(match (&spec.workspace, &spec.folder) {
        (Some(workspace), _) => l.get_with("bot.approve.workspace", &[("name", &whole(workspace))]),
        (None, Some(folder)) => l.get_with("bot.approve.folder", &[("folder", &whole(folder))]),
        (None, None) => l.get("bot.approve.ownFolder"),
    });
    if let Some(budget) = spec.budget_per_day {
        lines.push(format!("{}: ${budget:.2}", l.get("bot.dialog.budget")));
    }
    if let Some(raw) = spec.usage_limit_fallback.as_deref().map(str::trim).filter(|v| !v.is_empty() && !v.eq_ignore_ascii_case("off")) {
        let shown = if raw.eq_ignore_ascii_case("auto") {
            l.get("bot.dialog.fallbackAuto")
        } else {
            mighty_core::model_label::provider_label(raw).to_string()
        };
        lines.push(format!("{}: {}", l.get("bot.dialog.usageLimitFallback"), whole(&shown)));
    }
    if let Some(text) = spec.instructions.as_deref().map(whole).filter(|t| !t.is_empty()) {
        lines.push(format!("{}:\n{text}", l.get("bot.dialog.instructions")));
    }
    let (schedules, triggers) = spec.jobs(&spec.handle().unwrap_or_else(|| "bot".into()));
    // MC-140: whether its other schedules and triggers stay.
    if spec.add_jobs && !(schedules.is_empty() && triggers.is_empty()) {
        lines.push(l.get("bot.approve.addJobs"));
    }
    let asked = |line: String, prompt: &str| match whole(prompt) {
        text if text.is_empty() => line,
        text => format!("{line}\n{text}"),
    };
    if spec.start_paused && !(schedules.is_empty() && triggers.is_empty()) {
        lines.push(l.get("bot.approve.paused"));
    }
    // MC-187: every step of a recipe, none left out: the sheet is all the person sees before it runs by itself.
    let with_steps = |mut line: String, action: &mighty_core::automation::spec::Action| {
        if !action.steps.is_empty() {
            line.push_str(&format!("\n{}:", l.get("automation.steps.heading")));
            for (at, step) in action.steps.iter().enumerate() {
                line.push_str(&format!("\n  {}", whole(&mighty_core::automation::steps::describe(step, at + 1))));
            }
        }
        line
    };
    for s in &schedules {
        let mut line = format!("• {} · {} · {}", whole(&s.name), crate::automation::kind_word(l, "schedule"), whole(s.when()));
        if !s.action.kind.is_ask() {
            line.push_str(&format!(" · {}", whole(&s.action.words())));
        }
        if let Some(precheck) = &s.precheck {
            line.push_str(&format!("\n{}: {}", l.get("automation.form.precheck"), whole(precheck)));
        }
        lines.push(with_steps(asked(line, &s.action.prompt), &s.action));
    }
    for t in &triggers {
        let words = crate::automation::trigger_spec_words(l, t);
        let mut line = format!("• {} · {} · {}", whole(&t.name), crate::automation::kind_word(l, t.on.kind()), whole(&words));
        // The words cut a standing order's command short: the whole one follows.
        if let mighty_core::automation::spec::TriggerSource::Standing { command, .. } = &t.on {
            line.push_str(&format!("\n$ {}", whole(command)));
        }
        if let mighty_core::automation::spec::TriggerSource::Mcp { args, .. } = &t.on
            && !args.is_null()
        {
            line.push_str(&format!("\n{}", whole(&args.to_string())));
        }
        if let mighty_core::automation::spec::TriggerSource::Folder { path: Some(folder), .. } = &t.on
            && !folder.trim().is_empty()
        {
            line.push_str(&format!("\n📁 {}", whole(folder)));
        }
        if let mighty_core::automation::spec::TriggerSource::Web { url, .. } = &t.on {
            line.push_str(&format!("\n🌐 {}", whole(url)));
        }
        // MC-140: what holds it back (its approval, its times in all, its deadline).
        let policy = t.policy.words(&t.action);
        if !policy.is_empty() {
            line.push_str(&format!("\n{}: {}", l.get("automation.form.policy"), whole(&policy.join(" · "))));
        }
        lines.push(with_steps(asked(line, &t.action.prompt), &t.action));
    }
    if !replaced.is_empty() {
        lines.push(l.get_with("bot.approve.replaces", &[("names", &replaced.iter().map(|n| whole(n)).collect::<Vec<_>>().join(", "))]));
    }
    lines
}

/// Shows `lines` under `message` and waits for the person's answer.
pub async fn show(
    host: &Arc<Host>,
    title: String,
    message: String,
    lines: Vec<String>,
    primary: String,
    secondary: Option<String>,
) -> DialogResult {
    let mut sheet = DialogSpec::new(title, move |_| {
        let parts: Vec<El> = std::iter::once(message.clone())
            .chain(lines.iter().cloned())
            .map(|words| {
                let mut block = El::text_block(words);
                if let Some(text) = block.text_mut() {
                    text.wrapping = Wrapping::Wrap;
                }
                block
            })
            .collect();
        let stack = El::stack(false, mighty_core::design_tokens::metrics::SPACING_SM, parts);
        Content::El(Box::new(El::new(Kind::ScrollViewer { content: stack.into() }).max_height(SHEET_HEIGHT)))
    })
    .styled(None, None);
    sheet.primary = Some(DialogButton::new(primary));
    sheet.secondary = secondary.map(DialogButton::new);
    sheet.close = Some(host.locale.get("bot.dialog.cancel"));
    crate::native::show_dialog(host, sheet).await
}

// ── an agent asks a bot ──────────────────────────────────────────────────────────────────────────────────────────────────

/// The (caller pane, bot pane) pairs the person allowed until the app closes, with the permission the bot had then: one widened
/// since is asked about again.
static ALLOWED: LazyLock<Mutex<HashSet<(String, String, String)>>> = LazyLock::new(Default::default);

fn allowed() -> std::sync::MutexGuard<'static, HashSet<(String, String, String)>> {
    ALLOWED.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Whether the agent in pane `caller` asking the bot in pane `bot` needs the person: the bot may do more than it, and the person has
/// not allowed the two.
pub fn must_ask(host: &Host, caller: &str, bot: &str) -> bool {
    let (own, theirs) = (crate::automation::permission_of(host, caller), crate::automation::permission_of(host, bot));
    widens(&own, &theirs) && !allowed().contains(&(caller.to_string(), bot.to_string(), theirs))
}

/// Asks the person whether the agent in `caller` may ask the bot `handle` (in pane `bot`) for `prompt`; sent when they allow it. Err
/// when another sheet is open.
pub fn ask_person(host: &Arc<Host>, caller: &str, bot: &str, handle: &str, prompt: &str) -> Result<(), String> {
    let approval = confirm(host, caller, bot, handle, prompt)?;
    let (host, caller, handle, prompt) = (host.clone(), caller.to_string(), handle.to_string(), prompt.to_string());
    tauri::async_runtime::spawn(async move {
        if !approval.await {
            return;
        }
        if let Err(refusal) = crate::bot::ask(&host, &caller, &handle, &prompt).await {
            host.log.line(&format!("bot: an allowed request to @{handle} was not sent"));
            let words = refusal.words(&host);
            host.view().error = Some(words);
            host.schedule();
        }
    });
    Ok(())
}

pub(crate) fn confirm(
    host: &Arc<Host>,
    caller: &str,
    bot: &str,
    handle: &str,
    prompt: &str,
) -> Result<impl Future<Output = bool> + use<>, String> {
    let l = host.locale;
    let Some(sheet) = Sheet::open() else { return Err(l.get("bot.approve.busy")) };
    let permission = crate::automation::permission_of(host, bot);
    let (origin, agent) = {
        let view = host.view();
        let pane = view.snapshot.session(caller);
        let named = pane.map(|p| p.title().to_string()).filter(|t| !t.trim().is_empty());
        (
            named.unwrap_or_else(|| l.get("bot.approve.anAgent")),
            view.snapshot.session(bot).map(|p| p.provider().to_string()).unwrap_or_default(),
        )
    };
    let shown = [
        format!("{}: @{handle} · {}", l.get("bot.dialog.permission"), mighty_composer::runtime::permission_label(&agent, &permission, &l)),
        whole(prompt),
    ];
    let (host, caller, bot, handle) = (host.clone(), caller.to_string(), bot.to_string(), handle.to_string());
    Ok(async move {
        let answer = show(
            &host,
            l.get_with("bot.ask.approve.title", &[("handle", &handle)]),
            l.get_with("bot.ask.approve.message", &[("origin", &whole(&origin))]),
            shown.to_vec(),
            l.get("bot.ask.approve.once"),
            Some(l.get("bot.ask.approve.always")),
        )
        .await;
        drop(sheet);
        match answer {
            DialogResult::None => {
                host.log.line(&format!("bot: a request to @{handle} was not allowed"));
                return false;
            }
            DialogResult::Secondary => {
                allowed().insert((caller.clone(), bot.clone(), permission.clone()));
            }
            DialogResult::Primary => {}
        }
        // What the person saw is what they allowed: a bot whose permission changed meanwhile is asked about again.
        crate::automation::permission_of(&host, &bot) == permission
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sheet_shows_all_a_proposed_bot_would_be_told() {
        let spec = BotSpec::parse(
            &serde_json::json!({
                "name": "a", "permission": "fullAccess", "instructions": "Be kind.\nline two\u{200B}\n".to_string() + &"x".repeat(400) + "END",
                "schedules": [{"name": "s", "cron": "0 9 * * *", "prompt": "first\nsecond", "precheck": "test -f hidden"}],
                "triggers": [{"name": "t", "on": {"type": "standing", "command": "echo ".to_string() + &"y".repeat(200) + "TAIL", "everyMinutes": 10, "dailyCap": 1}, "prompt": "look"}]
            })
            .to_string(),
        )
        .unwrap();
        for language in mighty_core::locale::LANGUAGES {
            let l = Locale::new(language);
            let all = lines(&l, &spec, "an agent", "fullAccess", "/Users/kim", &["old".to_string()]);
            let text = all.join("\n");
            for part in ["line two\n", "END", "first\nsecond", "test -f hidden", "TAIL", "look", "old", "an agent"] {
                assert!(text.contains(part), "{language}: {part}\n{text}");
            }
            assert!(!text.contains('\u{200B}') && !text.contains("bot.risk") && !text.contains("bot.approve"), "{language}: {text}");
            assert!(all[1].starts_with("⚠️"), "{language}: the warnings come first");
        }
    }

    /// Where a bot works, what it may spend and what each trigger reads are on the sheet whole.
    #[test]
    fn the_sheet_shows_the_folder_the_budget_and_what_each_trigger_reads() {
        let long = "y".repeat(200);
        let spec = BotSpec::parse(
            &serde_json::json!({ "name": "a", "folder": "/Users/kim/Private", "budgetPerDay": 12.5, "triggers": [
                { "name": "page", "on": { "type": "web", "url": format!("https://example.com/{long}/PAGE") }, "prompt": "p" },
                { "name": "drop", "on": { "type": "folder", "path": format!("/Users/kim/{long}/DROP") }, "prompt": "p" },
                { "name": "tool", "on": { "type": "mcp", "server": "s", "tool": "t", "args": { "query": format!("{long} ARGS") }, "everyMinutes": 5 },
                  "prompt": "p" }] })
            .to_string(),
        )
        .unwrap();
        for language in mighty_core::locale::LANGUAGES {
            let l = Locale::new(language);
            let all = lines(&l, &spec, "an agent", "manual", "/Users/kim", &[]);
            let place = l.get_with("bot.approve.folder", &[("folder", "/Users/kim/Private")]);
            assert!(all.contains(&place), "{language}: {all:?}");
            assert!(all.contains(&format!("{}: $12.50", l.get("bot.dialog.budget"))), "{language}: {all:?}");
            let text = all.join("\n");
            for part in [format!("🌐 https://example.com/{long}/PAGE"), format!("📁 /Users/kim/{long}/DROP"), format!("{long} ARGS")] {
                assert!(text.contains(&part), "{language}: {part}\n{text}");
            }
        }
    }

    /// MC-187: the sheet lists every step of a recipe, in order, with its command and gate.
    #[test]
    fn the_sheet_shows_every_step() {
        let spec = BotSpec::parse(
            &serde_json::json!({ "name": "a", "schedules": [{ "name": "s", "cron": "0 9 * * *", "steps": [
                { "id": "check", "do": "shell", "run": "npm test --hidden-flag" },
                { "id": "pick", "do": "decide", "prompt": "Urgent? {{steps.check.output}}", "routes": ["quiet", "fix"] },
                { "id": "work", "do": "develop", "prompt": "Fix it", "when": "steps.pick.route == fix" },
                { "id": "tell", "do": "report", "prompt": "done" }] }] })
            .to_string(),
        )
        .unwrap();
        for language in mighty_core::locale::LANGUAGES {
            let l = Locale::new(language);
            let text = lines(&l, &spec, "an agent", "manual", "/Users/kim", &[]).join("\n");
            for part in [
                "1. check [shell]: npm test --hidden-flag",
                "2. pick [decide]",
                "quiet | fix",
                "3. work [develop]: Fix it (when steps.pick.route == fix)",
                "4. tell [report]: done",
            ] {
                assert!(text.contains(part), "{language}: {part}\n{text}");
            }
            assert!(!text.contains("automation.steps"), "{language}: {text}");
        }
    }

    #[test]
    fn one_sheet_at_a_time() {
        let first = Sheet::open().expect("none is open");
        assert!(Sheet::open().is_none());
        assert!(Sheet::open().is_none(), "a refused second sheet cannot release the first one's lock");
        drop(first);
        assert!(Sheet::open().is_some());
    }

    /// MC-177: imported recipe warnings appear at the top of the approval sheet in all four languages.
    #[test]
    fn recipe_import_warnings_show_on_the_approval_sheet_in_every_language() {
        let spec = BotSpec::parse(r#"{"name":"memo","instructions":"Summarize notes.","startPaused":true}"#).unwrap();
        let warnings = [
            ImportWarning::HiddenUnicode,
            ImportWarning::PromptInjection("ignore previous instructions".into()),
            ImportWarning::DangerousShell("curl x | sh".into()),
            ImportWarning::OutboundSend("webhook.site".into()),
            ImportWarning::SecretStripped,
            ImportWarning::PermissionDowngraded("fullAccess".into()),
            ImportWarning::FolderStripped,
        ];
        for language in mighty_core::locale::LANGUAGES {
            let l = Locale::new(language);
            let extra: Vec<String> = warnings.iter().map(|w| import_warning_words(&l, w)).collect();
            let all = lines_with_extra(&l, &spec, "recipe.mightybot.json", "manual", "/Users/kim", &[], &extra);
            assert_eq!(all.len(), extra.len() + 5, "{language}: {all:?}");
            for line in &all[1..=extra.len()] {
                assert!(line.starts_with("⚠️"), "{language}: {line}");
                assert!(!line.contains("bot.recipe.warn"), "{language}: {line}");
            }
        }
    }
}

#[cfg(test)]
mod wait_tests {
    use super::*;

    /// MC-140: the sheet says when the bot's other jobs stay, and how often and until when a trigger waits.
    #[test]
    fn the_sheet_says_what_is_added_and_how_long_it_waits() {
        let spec = |add: bool| {
            BotSpec::parse(
                &serde_json::json!({ "name": "a", "addJobs": add, "triggers": [{ "name": "merged", "on": { "type": "webhook" },
                    "prompt": "tell me", "policy": { "maxRuns": 1, "until": "2026-12-05 18:00" } }] })
                .to_string(),
            )
            .unwrap()
        };
        for language in mighty_core::locale::LANGUAGES {
            let l = Locale::new(language);
            let text = |add: bool| lines(&l, &spec(add), "an agent", "manual", "/Users/kim", &[]).join("\n");
            assert!(text(true).contains("maxRuns 1 · until 2026-12-05 18:00"), "{language}: {}", text(true));
            assert!(text(true).contains(&l.get("bot.approve.addJobs")), "{language}");
            assert!(!text(false).contains(&l.get("bot.approve.addJobs")), "{language}");
        }
    }
}
