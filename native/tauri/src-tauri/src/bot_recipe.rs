//! MC-177: bot duplication (`botCopy`) and shareable recipe export/import (`.mightybot.json`).
//!
//! - [`copy_bot`]: creates a paused duplicate of an existing bot with a fresh handle and no copied memory.
//! - [`export_bot_recipe`]: exports a sanitized `.mightybot.json` recipe (paths, workspace, repo owners, webhook URLs, secrets and
//!   memory stripped).
//! - [`import_recipe_text`] / [`import_recipe_file`]: parses untrusted `.mightybot.json` input via `mighty_core::bot_recipe::import_recipe`
//!   and ALWAYS routes through `bot::propose_with_warnings` (`bot_guard.rs` approval sheet) before anything is created.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use mighty_core::automation::spec::CatchUp;
use mighty_core::bot_recipe::{MAX_RECIPE_BYTES, export_recipe, import_recipe};
use mighty_core::bot_spec::{BotSchedule, BotSpec, BotTrigger};
use mighty_core::model::{AppSnapshot, PaneBot};
use serde_json::{Value, json};
use tauri::Manager as _;

use crate::automation::{Item, Origin};
use crate::host::{Host, Registry};
use crate::methods::text as arg;

/// Whether `handle` is a bot on `host` or a name a schedule or trigger still calls (MC-425: its jobs would become the new
/// bot's).
pub fn handle_taken(host: &Host, handle: &str) -> bool {
    taken_in(&host.view().snapshot, &crate::automation::called_bots(), handle)
}

fn taken_in(snapshot: &AppSnapshot, called: &HashSet<String>, handle: &str) -> bool {
    snapshot.bot_pane(handle).is_some() || called.contains(&PaneBot::key(handle))
}

/// Generates a handle not yet taken by any bot on `host`, starting from `base` (e.g. `base-2`, `base-3`).
pub fn free_handle(host: &Host, base: &str) -> String {
    let view = host.view();
    let called = crate::automation::called_bots();
    let taken = |cand: &str| taken_in(&view.snapshot, &called, cand);
    let clean = PaneBot::handle_of(base).unwrap_or_else(|| "bot".into());
    if !taken(&clean) {
        return clean;
    }
    for n in 2..=999 {
        let suffix = format!("-{n}");
        let stem_max = 32usize.saturating_sub(suffix.len());
        let stem: String = clean.chars().take(stem_max).collect();
        let cand = format!("{stem}{suffix}");
        if let Some(valid) = PaneBot::handle_of(&cand)
            && !taken(&valid)
        {
            return valid;
        }
    }
    drop(view);
    crate::bot::friendly_name(host)
}

/// Builds a [`BotSpec`] representing the bot on `pane_id` (its settings and app-owned jobs, never its `bot-memory`).
pub fn spec_of_bot(host: &Host, pane_id: &str) -> Result<BotSpec, String> {
    let (handle, provider, model, permission, instructions, budget, workspace, folder, fallback) = {
        let view = host.view();
        let Some(pane) = view.snapshot.session(pane_id) else {
            return Err(host.locale.get("bot.recipe.notFound"));
        };
        let Some(bot) = pane.bot.as_ref() else {
            return Err(host.locale.get("bot.recipe.notFound"));
        };
        let is_independent = view.snapshot.workspace(pane.workspace_id()).is_some_and(mighty_core::model::Workspace::is_bot_home);
        let workspace = (!is_independent).then(|| pane.workspace_id().to_string());
        let folder = is_independent.then(|| pane.working_folder.clone()).flatten();
        let permission = pane.settings.as_ref().map(|s| s.permission_mode.clone()).filter(|p| !p.trim().is_empty());
        let model = pane.model.clone().filter(|m| !m.trim().is_empty());
        (
            bot.handle.clone(),
            pane.provider().to_string(),
            model,
            permission,
            bot.instructions.clone(),
            bot.budget_per_day,
            workspace,
            folder,
            bot.usage_limit_fallback.clone(),
        )
    };

    let mut schedules = Vec::new();
    let mut triggers = Vec::new();
    for job in crate::automation::jobs_of_bot(&handle).into_iter().filter(|j| j.origin == Origin::App) {
        match job.item {
            Item::Schedule(s) => {
                schedules.push(BotSchedule {
                    name: Some(s.name),
                    cron: s.cron,
                    rrule: s.rrule,
                    prompt: s.action.prompt,
                    catch_up: (s.catch_up != CatchUp::default()).then_some(s.catch_up),
                    precheck: s.precheck,
                    kind: s.action.kind,
                    with: s.action.with,
                    steps: s.action.steps,
                });
            }
            Item::Trigger(t) => {
                triggers.push(BotTrigger {
                    name: Some(t.name),
                    on: t.on,
                    conditions: t.conditions,
                    prompt: t.action.prompt,
                    kind: t.action.kind,
                    with: t.action.with,
                    policy: t.policy,
                    steps: t.action.steps,
                });
            }
        }
    }

    Ok(BotSpec {
        name: Some(handle),
        agent: Some(provider),
        model,
        permission,
        workspace,
        folder,
        instructions,
        budget_per_day: budget,
        usage_limit_fallback: fallback,
        schedules,
        triggers,
        add_jobs: false,
        start_paused: true,
    })
}

/// Duplicates the bot on `pane_id` with a fresh handle, jobs paused, and no memory copied.
async fn copy_bot(host: &Arc<Host>, pane_id: &str) -> Value {
    let mut spec = match spec_of_bot(host, pane_id) {
        Ok(spec) => spec,
        Err(error) => return json!({ "error": error }),
    };
    let source_handle = spec.handle().unwrap_or_else(|| "bot".into());
    let new_handle = free_handle(host, &source_handle);
    spec.name = Some(new_handle.clone());
    spec.start_paused = true;
    spec.add_jobs = false;
    // Rename copied jobs so they never collide with the source bot's app jobs in the same workspace.
    for (i, s) in spec.schedules.iter_mut().enumerate() {
        s.name = Some(format!("{new_handle}-schedule-{}", i + 1));
    }
    for (i, t) in spec.triggers.iter_mut().enumerate() {
        t.name = Some(format!("{new_handle}-trigger-{}", i + 1));
    }
    // Give standalone bots in default data dir their own folder instead of sharing the source bot's folder.
    let source_default_dir = host.data_dir.join("bots").join(&source_handle);
    if let Some(folder) = spec.folder.as_deref()
        && std::path::Path::new(folder) == source_default_dir
    {
        spec.folder = None;
    }
    let handle = match crate::bot::create_from_spec(host, &spec).await {
        Ok(handle) => handle,
        Err(error) => return json!({ "error": error }),
    };
    let pane = host.view().snapshot.bot_pane(&handle).map(|p| p.id().to_string());
    let Some(pane) = pane else {
        return json!({ "error": "the copied bot pane is gone" });
    };
    host.log.line(&format!("bot: copied @{source_handle} as @{handle}"));
    json!({ "paneId": pane, "handle": handle })
}

async fn pick_save_recipe(host: &Host, default_name: &str) -> Option<PathBuf> {
    use tauri_plugin_dialog::DialogExt;
    let (sender, receiver) = tokio::sync::oneshot::channel();
    let mut dialog = host
        .app
        .dialog()
        .file()
        .set_file_name(format!("{default_name}.mightybot.json"))
        .add_filter("Mighty Bot Recipe", &["mightybot.json", "json"]);
    if let Some(window) = host.app.get_webview_window(crate::host::WINDOW) {
        dialog = dialog.set_parent(&window);
    }
    dialog.save_file(move |path| {
        let _ = sender.send(path);
    });
    receiver.await.ok().flatten().and_then(|path| path.into_path().ok())
}

async fn pick_open_recipe(host: &Host) -> Option<PathBuf> {
    use tauri_plugin_dialog::DialogExt;
    let (sender, receiver) = tokio::sync::oneshot::channel();
    let mut dialog = host.app.dialog().file().add_filter("Mighty Bot Recipe", &["mightybot.json", "json"]);
    if let Some(window) = host.app.get_webview_window(crate::host::WINDOW) {
        dialog = dialog.set_parent(&window);
    }
    dialog.pick_file(move |file| {
        let _ = sender.send(file);
    });
    receiver.await.ok().flatten().and_then(|file| file.into_path().ok())
}

/// Exports the bot on `pane_id` to a `.mightybot.json` recipe chosen by the user.
async fn export_bot_recipe(host: &Arc<Host>, pane_id: &str) -> Value {
    let spec = match spec_of_bot(host, pane_id) {
        Ok(spec) => spec,
        Err(error) => return json!({ "error": error }),
    };
    let handle = spec.handle().unwrap_or_else(|| "bot".into());
    let recipe = export_recipe(&spec);
    let body = match serde_json::to_string_pretty(&recipe) {
        Ok(body) => body,
        Err(error) => return json!({ "error": error.to_string() }),
    };
    let Some(path) = pick_save_recipe(host, &handle).await else {
        return json!({ "cancelled": true });
    };
    if let Err(error) = std::fs::write(&path, format!("{body}\n")) {
        return json!({ "error": error.to_string() });
    }
    host.log.line(&format!("bot: exported @{handle} recipe to {}", path.display()));
    json!({
        "ok": true,
        "path": path.to_string_lossy(),
        "note": host.locale.get_with("bot.recipe.exported", &[("handle", &handle)]),
    })
}

/// Parses untrusted `.mightybot.json` text and ALWAYS opens the `bot_guard.rs` approval sheet before anything is created.
pub fn propose_recipe_text(host: &Arc<Host>, text: &str, filename: Option<&str>) -> Result<(), String> {
    let l = host.locale;
    let mut imported = import_recipe(text).map_err(|reason| l.get_with("bot.recipe.invalid", &[("reason", &reason)]))?;
    if let Some(handle) = imported.spec.handle()
        && handle_taken(host, &handle)
    {
        imported.spec.name = Some(free_handle(host, &handle));
    }
    let warnings: Vec<String> = imported.warnings.iter().map(|w| crate::bot_guard::import_warning_words(&l, w)).collect();
    let origin = match filename.map(str::trim).filter(|f| !f.is_empty()) {
        Some(name) => l.get_with("bot.recipe.originFile", &[("file", name)]),
        None => l.get("bot.recipe.origin"),
    };
    let serialized = serde_json::to_string(&imported.spec).map_err(|e| e.to_string())?;
    crate::bot::propose_with_warnings(host, &serialized, false, origin, &warnings)
}

/// Picks a `.mightybot.json` file, enforces the size limit before reading, and opens the approval sheet.
async fn import_recipe_file(host: &Arc<Host>) -> Value {
    let l = host.locale;
    let Some(path) = pick_open_recipe(host).await else {
        return json!({ "cancelled": true });
    };
    let meta = match std::fs::metadata(&path) {
        Ok(meta) => meta,
        Err(error) => return json!({ "error": error.to_string() }),
    };
    if meta.len() > MAX_RECIPE_BYTES as u64 {
        return json!({ "error": l.get_with("bot.recipe.tooLarge", &[("kb", &(MAX_RECIPE_BYTES / 1024).to_string())]) });
    }
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) => return json!({ "error": error.to_string() }),
    };
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
    match propose_recipe_text(host, &text, name.as_deref()) {
        Ok(()) => json!({ "ok": true }),
        Err(error) => json!({ "error": error }),
    }
}

pub fn register(methods: &mut Registry) {
    methods.add("botCopy", |host: Arc<Host>, args| async move {
        let Some(pane) = arg(&args, "paneId") else { return Ok(json!({ "error": host.locale.get("bot.recipe.notFound") })) };
        Ok(copy_bot(&host, pane).await)
    });
    methods.add("botExportRecipe", |host: Arc<Host>, args| async move {
        let Some(pane) = arg(&args, "paneId") else { return Ok(json!({ "error": host.locale.get("bot.recipe.notFound") })) };
        Ok(export_bot_recipe(&host, pane).await)
    });
    methods.add("botImportRecipeFile", |host: Arc<Host>, _args| async move { Ok(import_recipe_file(&host).await) });
    methods.add("botImportRecipeText", |host: Arc<Host>, args| async move {
        let text = arg(&args, "text").unwrap_or_default();
        let filename = arg(&args, "filename");
        Ok(match propose_recipe_text(&host, text, filename) {
            Ok(()) => json!({ "ok": true }),
            Err(error) => json!({ "error": error }),
        })
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// MC-425: a recipe or draft named after a closed bot that a schedule still calls is renamed, as one named after a live bot is.
    #[test]
    fn a_name_a_schedule_still_calls_is_taken() {
        let snapshot = AppSnapshot::default();
        let called: HashSet<String> = [PaneBot::key("Latte")].into();
        assert!(taken_in(&snapshot, &called, "Latte"));
        assert!(taken_in(&snapshot, &called, "latte"));
        assert!(!taken_in(&snapshot, &called, "Mocha"));
        assert!(!taken_in(&snapshot, &HashSet::new(), "Latte"));
    }
}
