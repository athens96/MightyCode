//! MC-179: Bot Dry Run ("미리보기 실행") — runs a bot's task once read-only to report its plan and expected file changes
//! without changing anything on disk.
//!
//! Write-blocking defense in depth:
//! 1. CLI read-only / plan permission mode checked by `advisor::launch` + `advisor::read_only` (Claude `--permission-mode plan`
//!    with only `Read,Grep,Glob` and write/shell tools disallowed; Codex `--sandbox read-only`; Antigravity `--mode plan --sandbox`;
//!    pi `--tools read,grep,find,ls`). Providers without a read-only mode are refused.
//! 2. On macOS (when `/usr/bin/sandbox-exec` is available), wraps the Dry Run child in a Seatbelt profile that explicitly
//!    allows reading the target folder while denying all `file-write*` inside it.
//! 3. Pre/post-flight [`mighty_files::folder_snapshot::DryRunGuard`] arms before spawn and verifies after exit; if anything
//!    still managed to modify, create, move, or delete a file, the guard reverts every change (moving created files to OS Trash)
//!    and reports a write-block violation.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use mighty_core::automation::outside;
use mighty_core::model::PaneBot;
use mighty_files::folder_snapshot::{DryRunArmError, DryRunGuard, DryRunGuardMode, SnapshotLimits};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use crate::advisor;
use crate::automation::{Item, Job, Origin};
use crate::bot_wizard::{self, Extra, JobChoices, Needs, Rule};
use crate::host::{Host, Registry};
use crate::methods::text as arg;

/// Maximum time a Dry Run may take.
const DRY_RUN_LIMIT: Duration = Duration::from_secs(150);
const OUTPUT_LIMIT: usize = 2 * 1024 * 1024;
const MAX_SUMMARY_CHARS: usize = 400;
const MAX_PLAN_STEPS: usize = 12;
const MAX_EXPECTED_CHANGES: usize = 30;
const MAX_LINE_CHARS: usize = 300;
const MAX_RAW_CHARS: usize = 4_000;

/// One planned file operation reported by a Dry Run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DryRunExpectedChange {
    /// `"create"`, `"modify"`, `"move"`, or `"delete"`.
    pub action: String,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_path: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
}

/// Structured Dry Run report shown to the user before committing to a real run or enabling a schedule.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DryRunPlan {
    pub summary: String,
    #[serde(default)]
    pub plan: Vec<String>,
    #[serde(default)]
    pub expected_changes: Vec<DryRunExpectedChange>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub raw_plan: String,
}

/// Full outcome of a single Dry Run execution.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DryRunOutcome {
    pub plan: DryRunPlan,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
    pub write_blocked: bool,
    /// True when the Dry Run ran inside an OS kernel sandbox (macOS Seatbelt); false on Windows / without Seatbelt.
    pub sandboxed: bool,
    /// True when the guard reverted changes (no-sandbox mode); false when Seatbelt was active (report-only).
    pub reverted: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blocked_paths: Vec<String>,
}

fn cut(text: &str, max: usize) -> String {
    let cleaned = outside::clean(text);
    let trimmed = cleaned.trim();
    if trimmed.chars().count() <= max {
        return trimmed.to_string();
    }
    let mut out: String = trimmed.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn safe_text(text: &str) -> String {
    let (sanitized, _) = mighty_core::shared_memory::sanitize_secrets_in_words(&outside::clean(text));
    crate::git_workbench::redact_secret_text(&sanitized)
}

fn normalize_action(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "create" | "add" | "new" | "a" => "create",
        "delete" | "remove" | "rm" | "d" => "delete",
        "move" | "rename" | "mv" | "r" => "move",
        _ => "modify",
    }
}

/// Builds the read-only Dry Run prompt asking the agent for ONLY its plan and expected file changes.
pub fn build_prompt(handle: &str, instructions: Option<&str>, task_prompt: &str, empty_folder: bool) -> String {
    let safe_handle = outside::clean(handle);
    let standing = instructions.map(str::trim).filter(|s| !s.is_empty());
    let task = task_prompt.trim();
    let mut out = format!(
        "[Mighty Code — Read-Only Dry Run]\n\
         You are simulating one run of the bot @{safe_handle} in DRY RUN (preview) mode.\n\
         CRITICAL RULES:\n\
         - Do NOT create, edit, move, or delete any files.\n\
         - Do NOT run shell commands or external side-effecting actions.\n\
         - You may inspect existing files read-only to build an accurate plan.\n\
         - Respond with ONLY a single JSON object (no other commentary) using this exact schema:\n\
         {{\n  \
           \"summary\": \"One short sentence summarizing what this run would do\",\n  \
           \"plan\": [\"Step 1 ...\", \"Step 2 ...\"],\n  \
           \"expectedChanges\": [\n    \
             {{\"action\": \"create\"|\"modify\"|\"move\"|\"delete\", \"path\": \"relative/path\", \"fromPath\": \"optional old path for move\", \"detail\": \"brief description of how it would change\"}}\n  \
           ]\n\
         }}\n\
         - If the task would not change any files, return \"expectedChanges\": [].\n\
         - Write \"summary\", \"plan\", and \"detail\" in the same language as the instructions and task below.\n\
         - Do not read or output secrets (.env*, keys, tokens, credentials).\n"
    );
    if empty_folder {
        out.push_str("\nFolder note: this bot's standalone folder does not exist yet and will start empty.\n");
    }
    if let Some(inst) = standing {
        out.push_str("\n## Bot standing instructions\n");
        out.push_str(inst);
        out.push('\n');
    }
    out.push_str("\n## Task to simulate\n");
    if task.is_empty() {
        out.push_str("Describe what you would check and which files you would create, modify, move, or delete on a typical run.");
    } else {
        out.push_str(task);
    }
    out.push('\n');
    out
}

/// Parses a Dry Run agent's output: reads the first JSON object matching the Dry Run schema, or gracefully falls back to
/// structured markdown extraction while redacting secrets.
pub fn parse_plan(raw_output: &str) -> DryRunPlan {
    let redacted = safe_text(raw_output);
    let mut start = 0;
    while let Some(at) = redacted[start..].find('{') {
        let from = start + at;
        let mut stream = serde_json::Deserializer::from_str(&redacted[from..]).into_iter::<Value>();
        if let Some(Ok(value)) = stream.next()
            && let Some(obj) = value.as_object()
            && (obj.contains_key("summary") || obj.contains_key("plan") || obj.contains_key("expectedChanges"))
        {
            let summary = obj.get("summary").and_then(Value::as_str).map(|s| cut(s, MAX_SUMMARY_CHARS)).unwrap_or_default();
            let plan: Vec<String> = obj
                .get("plan")
                .and_then(Value::as_array)
                .map(|list| {
                    list.iter()
                        .filter_map(Value::as_str)
                        .map(|s| cut(s, MAX_LINE_CHARS))
                        .filter(|s| !s.is_empty())
                        .take(MAX_PLAN_STEPS)
                        .collect()
                })
                .unwrap_or_default();
            let expected_changes: Vec<DryRunExpectedChange> = obj
                .get("expectedChanges")
                .and_then(Value::as_array)
                .map(|list| {
                    list.iter()
                        .filter_map(|item| {
                            let path = cut(item.get("path").and_then(Value::as_str)?, MAX_LINE_CHARS);
                            if path.is_empty() {
                                return None;
                            }
                            let action = normalize_action(item.get("action").and_then(Value::as_str).unwrap_or("modify")).to_string();
                            let from_path =
                                item.get("fromPath").and_then(Value::as_str).map(|s| cut(s, MAX_LINE_CHARS)).filter(|s| !s.is_empty());
                            let detail = item.get("detail").and_then(Value::as_str).map(|s| cut(s, MAX_LINE_CHARS)).unwrap_or_default();
                            Some(DryRunExpectedChange { action, path, from_path, detail })
                        })
                        .take(MAX_EXPECTED_CHANGES)
                        .collect()
                })
                .unwrap_or_default();
            if !summary.is_empty() || !plan.is_empty() || !expected_changes.is_empty() {
                return DryRunPlan { summary, plan, expected_changes, raw_plan: String::new() };
            }
        }
        start = from + 1;
    }

    // Markdown / plain-text fallback when the agent answered in prose instead of JSON.
    let lines: Vec<&str> = redacted.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with("```")).collect();
    let summary = lines.first().map(|l| cut(l.trim_start_matches(['#', '-', '*', ' ']), MAX_SUMMARY_CHARS)).unwrap_or_default();
    let plan: Vec<String> = lines
        .iter()
        .skip(1)
        .filter(|l| {
            l.starts_with("- ")
                || l.starts_with("* ")
                || l.chars().next().is_some_and(|c| c.is_ascii_digit()) && (l.contains(". ") || l.contains(") "))
        })
        .map(|l| cut(l.trim_start_matches(['-', '*', ' ']), MAX_LINE_CHARS))
        .filter(|s| !s.is_empty())
        .take(MAX_PLAN_STEPS)
        .collect();
    DryRunPlan { summary, plan, expected_changes: Vec::new(), raw_plan: cut(&redacted, MAX_RAW_CHARS) }
}

/// Checks whether `canon_folder` is equal to, an ancestor of, or inside any denied secret path or `data_dir` (except a
/// standalone bot folder strictly under `<data_dir>/bots/<name>`).
#[cfg(target_os = "macos")]
fn folder_safe_for_dry_run_sandbox(canon_folder: &Path, home: &Path, data_dir: Option<&Path>) -> Result<bool, String> {
    use mighty_run::sandbox::profile::{KEYCHAINS, SECRET_PLACES, canonical, credentials, state_folders};
    let canon_home = canonical(home).ok_or_else(|| "home folder could not be resolved".to_string())?;
    if canon_folder == Path::new("/") || canon_folder == canon_home || canon_home.starts_with(canon_folder) {
        return Err("dry-run folder cannot be home, root, or an ancestor of home".into());
    }
    let mut protected: Vec<PathBuf> = SECRET_PLACES.iter().map(|p| canon_home.join(p)).collect();
    protected.push(canon_home.join(KEYCHAINS));
    for p in ["claude", "codex", "gemini", "opencode", "pi", "hermes"] {
        for rel in credentials(p).iter().chain(state_folders(p).iter()) {
            protected.push(canon_home.join(rel));
        }
    }
    for secret in protected {
        let canon_secret = canonical(&secret).unwrap_or(secret);
        if canon_secret.starts_with(canon_folder) || canon_folder.starts_with(&canon_secret) {
            return Err("dry-run folder overlaps a protected secret path".into());
        }
    }

    let mut inside_standalone_bot_dir = false;
    if let Some(dd) = data_dir {
        let canon_data = canonical(dd).ok_or_else(|| "data folder could not be resolved".to_string())?;
        if canon_data.starts_with(canon_folder) {
            return Err("dry-run folder cannot equal or contain the app data folder".into());
        }
        if canon_folder.starts_with(&canon_data) {
            let bots_root = canon_data.join("bots");
            if canon_folder.starts_with(&bots_root) && canon_folder != bots_root {
                inside_standalone_bot_dir = true;
            } else {
                return Err("dry-run folder inside app data must be a standalone bot folder".into());
            }
        }
    }
    Ok(inside_standalone_bot_dir)
}

/// Builds a macOS Seatbelt profile that denies all `file-write*` inside `folder` and NEVER re-opens any secret path or
/// `data_dir`. Only emits `(allow file-read* (subpath folder))` when `folder` is a standalone bot folder strictly under
/// `<data_dir>/bots/<name>` (and verified not to be an ancestor of any secret path or `data_dir`).
#[cfg(target_os = "macos")]
pub fn dry_run_sandbox_profile(provider: &str, home: &Path, folder: &Path, temp: &Path, data_dir: Option<&Path>) -> Result<String, String> {
    use mighty_run::sandbox::profile::{ProfileInput, canonical, generate};
    let canon_folder = canonical(folder).ok_or_else(|| "dry-run folder could not be resolved".to_string())?;
    let folder_text = canon_folder.to_string_lossy();
    if folder_text.is_empty() || !folder_text.starts_with('/') || folder_text.chars().any(|c| c == '"' || c == '\\' || c.is_control()) {
        return Err("unsupported path for dry-run sandbox".into());
    }
    let needs_bot_read_allow = folder_safe_for_dry_run_sandbox(&canon_folder, home, data_dir)?;
    let input = ProfileInput {
        provider: provider.to_string(),
        home: home.to_path_buf(),
        folder: canon_folder.clone(),
        temp: temp.to_path_buf(),
        data_dir: data_dir.map(Path::to_path_buf),
        state_overrides: Vec::new(),
        sockets: Vec::new(),
        ports: Vec::new(),
        limit_network: false,
        protect_instructions: true,
        read_only: Vec::new(),
    };
    let mut text = generate(&input).map_err(|e| e.to_string())?;
    text.push_str("\n;; MC-179: Dry Run read-only guard on target folder\n");
    if needs_bot_read_allow {
        text.push_str(&format!("(allow file-read* (subpath \"{folder_text}\"))\n"));
    }
    text.push_str(&format!("(deny file-write* (subpath \"{folder_text}\"))\n"));
    Ok(text)
}

#[cfg(target_os = "macos")]
fn write_temp_profile(dir: &Path, text: &str) -> Result<PathBuf, String> {
    use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
    let path = dir.join(format!("dry-run-{}.sb", uuid::Uuid::new_v4().simple()));
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path).map_err(|e| e.to_string())?;
    std::io::Write::write_all(&mut file, text.as_bytes()).map_err(|e| e.to_string())?;
    Ok(path)
}

/// Drops the temp sandbox profile and kills any leftover child process on exit/cancel.
struct DryRunCleanup {
    control: Arc<dyn mighty_platform::process::ChildControl>,
    profile_path: Option<PathBuf>,
}

impl Drop for DryRunCleanup {
    fn drop(&mut self) {
        self.control.kill();
        if let Some(path) = &self.profile_path {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Executes a single read-only Dry Run with CLI read-only enforcement, fail-closed macOS OS sandbox, and `DryRunGuard`.
pub async fn run_dry_run(
    host: &Arc<Host>,
    pane_id: Option<&str>,
    provider: &str,
    model: Option<&str>,
    prompt: &str,
    folder: &Path,
) -> Result<DryRunOutcome, String> {
    let locale = host.locale;
    let name = mighty_run::providers::name(provider);
    let failed = |reason: &str| locale.get_with("advisor.error.failed", &[("agent", name), ("reason", reason)]);
    if !advisor::ADVISORS.contains(&provider) {
        return Err(locale.get_with("bot.dryRun.unsupportedAgent", &[("agent", name)]));
    }
    // Review #1(d): refuse Dry Run while a run is active in this bot's pane or target folder.
    if crate::bot_snapshot::active_run_in_pane_or_folder(host, pane_id, Some(folder)) {
        return Err(locale.get("bot.dryRun.activeRun"));
    }
    let runs = host.runs().cloned().ok_or_else(|| failed("no run engine"))?;
    let command = runs.catalog.find(provider).await.ok_or_else(|| locale.get_with("advisor.note.unavailable", &[("agent", name)]))?;
    let Some(launch) = advisor::launch(provider, model, prompt) else {
        return Err(locale.get_with("bot.dryRun.unsupportedAgent", &[("agent", name)]));
    };
    // Double-check read-only arguments before spawning anything.
    if !advisor::read_only(provider, &launch.args) {
        return Err(locale.get("bot.dryRun.writeBlocked"));
    }

    let environment = if provider == "claude" {
        mighty_run::providers::claude_headless_environment(runs.catalog.environment().as_ref())
    } else {
        runs.catalog.quiet_environment()
    };
    let args = advisor::arguments(host, provider, &command.prefix, &launch.args, &folder.to_string_lossy()).await?;
    #[cfg_attr(not(target_os = "macos"), allow(unused_mut))]
    let mut request =
        host.processes.cli_request(Path::new(&command.binary), &args, folder, &environment).map_err(|e| failed(&e.to_string()))?;

    // Review #3 & #4: fail CLOSED on macOS when `sandbox-exec` is present — if the profile cannot be built or written,
    // refuse the Dry Run rather than launching unsandboxed.
    #[cfg_attr(not(target_os = "macos"), allow(unused_mut))]
    let mut profile_path: Option<PathBuf> = None;
    #[cfg_attr(not(target_os = "macos"), allow(unused_mut))]
    let mut sandbox_applied = false;
    #[cfg(target_os = "macos")]
    {
        if Path::new(mighty_run::sandbox::SANDBOX_EXEC).is_file() {
            let home = mighty_history::history::user_home();
            let temp = std::env::temp_dir();
            let sb = dry_run_sandbox_profile(provider, &home, folder, &temp, Some(&host.data_dir))
                .map_err(|_| locale.get("bot.dryRun.sandboxRefused"))?;
            let path = write_temp_profile(&host.data_dir.join("sandbox"), &sb).map_err(|_| locale.get("bot.dryRun.sandboxRefused"))?;
            mighty_run::sandbox::wrap(&mut request, &path);
            profile_path = Some(path);
            sandbox_applied = true;
        }
    }

    // Review #1(a)-(c) & #3: arm the bounded pre/post-flight guard AFTER determining whether Seatbelt was applied.
    let guard_mode = if sandbox_applied { DryRunGuardMode::ReportOnly } else { DryRunGuardMode::RevertWithTrash };
    let guard_store = crate::bot_snapshot::store_root(&host.data_dir);
    let guard_folder = folder.to_path_buf();
    let guard = match tauri::async_runtime::spawn_blocking(move || {
        DryRunGuard::arm(&guard_store, &guard_folder, SnapshotLimits::default(), guard_mode)
    })
    .await
    .map_err(|e| failed(&e.to_string()))?
    {
        Ok(g) => g,
        Err(DryRunArmError::LimitExceeded(reason)) => {
            if let Some(p) = &profile_path {
                let _ = std::fs::remove_file(p);
            }
            let detail = crate::bot_snapshot::skipped_words(&locale, &reason);
            return Err(locale.get_with("bot.dryRun.folderTooLarge", &[("reason", &detail)]));
        }
        Err(DryRunArmError::Io(e)) => {
            if let Some(p) = &profile_path {
                let _ = std::fs::remove_file(p);
            }
            return Err(failed(&e));
        }
    };

    let mut child = match host.processes.spawn(request).await {
        Ok(child) => child,
        Err(e) => {
            if let Some(p) = &profile_path {
                let _ = std::fs::remove_file(p);
            }
            let _ = tauri::async_runtime::spawn_blocking(move || guard.disarm()).await;
            return Err(failed(&e.to_string()));
        }
    };
    let control = child.control();
    let _cleanup = DryRunCleanup { control: control.clone(), profile_path };

    let errors = child.stderr.take().map(|mut stderr| {
        tokio::spawn(async move {
            let mut kept = Vec::new();
            let mut buffer = [0u8; 4096];
            while let Ok(read) = stderr.read(&mut buffer).await {
                if read == 0 {
                    break;
                }
                kept.extend_from_slice(&buffer[..read]);
                if kept.len() > 16_384 {
                    kept.drain(..kept.len() - 16_384);
                }
            }
            String::from_utf8_lossy(&kept).into_owned()
        })
    });
    let (stdin, stdout, input) = (child.stdin.take(), child.stdout.take(), launch.stdin.clone());
    let work = async move {
        if let Some(mut stdin) = stdin {
            if let Some(text) = &input {
                let _ = stdin.write_all(text.as_bytes()).await;
                let _ = stdin.flush().await;
            }
            drop(stdin);
        }
        let mut output = Vec::new();
        if let Some(mut stdout) = stdout {
            let mut buffer = vec![0u8; 8192];
            while let Ok(read) = stdout.read(&mut buffer).await {
                if read == 0 || output.len() > OUTPUT_LIMIT {
                    break;
                }
                output.extend_from_slice(&buffer[..read]);
            }
        }
        String::from_utf8_lossy(&output).into_owned()
    };
    let outcome = tokio::time::timeout(DRY_RUN_LIMIT, work).await;
    control.kill();
    let _ = control.close().await;

    let trash = crate::platform::file_trash();
    let guard_report =
        tauri::async_runtime::spawn_blocking(move || guard.verify(trash.as_ref())).await.map_err(|e| failed(&e.to_string()))??;

    let error_text = match errors {
        Some(task) => tokio::time::timeout(Duration::from_secs(1), task).await.ok().and_then(Result::ok).unwrap_or_default(),
        None => String::new(),
    };
    let Ok(stdout) = outcome else {
        return Err(locale.get("advisor.error.timeout"));
    };
    let answer = advisor::parse_output(provider, &stdout);
    if answer.body.trim().is_empty() {
        let tail: String = crate::git_workbench::redact_secret_text(error_text.trim())
            .chars()
            .rev()
            .take(400)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        if !tail.is_empty() {
            return Err(failed(&tail));
        }
        return Err(locale.get("advisor.error.empty"));
    }

    let plan = parse_plan(&answer.body);
    let write_blocked = !guard_report.clean;
    if write_blocked {
        host.log.line(&format!(
            "bot dry-run: folder changes detected for {} (sandboxed={sandbox_applied}, reverted={}, paths={:?})",
            folder.display(),
            guard_report.reverted,
            guard_report.blocked_paths
        ));
    }

    Ok(DryRunOutcome {
        plan,
        model: answer.model.or_else(|| model.map(str::to_string)),
        cost_usd: answer.cost_usd,
        write_blocked,
        sandboxed: sandbox_applied,
        reverted: guard_report.reverted,
        blocked_paths: guard_report.blocked_paths,
    })
}

fn job_of(host: &Host, pane: &str, key: &str) -> Option<Job> {
    let handle = host.view().snapshot.session(pane).and_then(|p| p.bot.as_ref().map(|b| b.handle.clone()))?;
    crate::automation::job(key).filter(|j| j.action().bot().is_some_and(|b| PaneBot::key(&b) == PaneBot::key(&handle)))
}

/// Dry Run for an existing bot's job card in `BotHome.tsx`.
async fn home_dry_run(host: &Arc<Host>, args: &Value) -> Value {
    let pane = arg(args, "paneId").unwrap_or_default().to_string();
    let key = arg(args, "key").unwrap_or_default().to_string();
    let Some(job) = job_of(host, &pane, &key) else {
        return json!({ "error": host.locale.get("automation.retry.gone") });
    };
    let (handle, instructions, provider, model, folder) = {
        let view = host.view();
        let Some(session) = view.snapshot.session(&pane) else {
            return json!({ "error": host.locale.get("notice.paneGone") });
        };
        let Some(bot) = session.bot.as_ref() else {
            return json!({ "error": host.locale.get("bot.report.notABot") });
        };
        let folder = session
            .working_folder
            .clone()
            .filter(|f| !f.is_empty())
            .or_else(|| view.snapshot.workspace(session.workspace_id()).map(|w| w.path().to_string()))
            .unwrap_or_default();
        let model = Some(session.model().to_string()).filter(|m| !m.is_empty() && m != "default");
        (bot.handle.clone(), bot.instructions.clone(), session.provider().to_string(), model, folder)
    };
    if folder.is_empty() || !Path::new(&folder).is_dir() {
        return json!({ "error": host.locale.get("bot.dryRun.noFolder") });
    }
    let prompt = build_prompt(&handle, instructions.as_deref(), &job.action().prompt, false);
    match run_dry_run(host, Some(&pane), &provider, model.as_deref(), &prompt, Path::new(&folder)).await {
        Ok(outcome) => json!({
            "ok": true,
            "jobKey": job.key,
            "jobName": job.name(),
            "jobEnabled": job.enabled(),
            "jobOwn": job.origin == Origin::App,
            "schedule": matches!(job.item, Item::Schedule(_)),
            "summary": outcome.plan.summary,
            "plan": outcome.plan.plan,
            "expectedChanges": outcome.plan.expected_changes,
            "rawPlan": outcome.plan.raw_plan,
            "model": outcome.model,
            "costUsd": outcome.cost_usd,
            "writeBlocked": outcome.write_blocked,
            "sandboxed": outcome.sandboxed,
            "reverted": outcome.reverted,
            "blockedPaths": outcome.blocked_paths,
        }),
        Err(error) => json!({ "error": error }),
    }
}

/// Dry Run for the bot wizard's confirm step (`BotWizard.tsx`) before creating the bot.
async fn wizard_dry_run(host: &Arc<Host>, args: &Value) -> Value {
    let locale = host.locale;
    let Some(template) = arg(args, "template").and_then(bot_wizard::template) else {
        return json!({ "error": "unknown template" });
    };
    let text = |key: &str| arg(args, key).map(str::trim).unwrap_or("").to_string();
    let jobs: Option<Vec<bool>> =
        args.get("jobs").and_then(Value::as_array).map(|a| a.iter().map(|v| v.as_bool().unwrap_or(true)).collect());
    let workspace = Some(text("workspace")).filter(|w| !w.is_empty());
    let folder_of = Some(text("folderOf")).filter(|w| !w.is_empty());
    let picked_existing = Some(text("pickedFolder")).filter(|p| !p.is_empty());

    let (repo, command, project) = (text("repo"), text("command"), text("project"));
    if matches!(template.needs, Needs::Command(_)) && command.is_empty() {
        return json!({ "error": locale.get("bot.wizard.needsCommand") });
    }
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
    let extra = match args.get("extra").and_then(Value::as_array).map(|a| a.iter().map(Extra::read).collect::<Result<Vec<_>, _>>()) {
        Some(Err(key)) => return json!({ "error": locale.get(key) }),
        Some(Ok(extra)) => extra,
        None => Vec::new(),
    };
    let prompt_text = text("prompt");
    let choices = JobChoices {
        prompt: &prompt_text,
        on: jobs.as_deref(),
        crons: crons.as_deref(),
        prompts: prompts.as_deref(),
        extra: &extra,
        rules: rules.as_deref(),
        project: &project,
    };
    let spec = template.spec_with(&locale, &repo, &command, &choices);
    let instructions = {
        let written = text("instructions");
        if written.is_empty() { spec.instructions.clone() } else { Some(written) }
    };
    let task_prompt = spec
        .schedules
        .first()
        .map(|s| s.prompt.clone())
        .or_else(|| spec.triggers.first().map(|t| t.prompt.clone()))
        .unwrap_or_else(|| prompt_text.clone());
    let handle = text("name").trim_start_matches('@').to_string();
    let handle = if handle.is_empty() { "bot".to_string() } else { handle };
    let provider = {
        let chosen = text("agent");
        if chosen.is_empty() { "claude".to_string() } else { chosen }
    };
    let model = Some(text("model")).filter(|m| !m.is_empty() && m != "default");

    // Resolve the target folder (without creating the bot yet).
    // Review #7: accept `pickedFolder` from the page ONLY if previously recorded by the host native picker.
    let approved_picked = picked_existing.as_deref().and_then(bot_wizard::is_approved_picked_folder);
    let mut picked_folder_out: Option<String> = approved_picked.as_ref().map(|p| p.to_string_lossy().to_string());
    let mut scratch: Option<PathBuf> = None;
    let folder: PathBuf = if let Some(ws_id) = workspace.as_deref().or(folder_of.as_deref()) {
        let found = {
            let view = host.view();
            view.snapshot
                .workspaces()
                .iter()
                .find(|w| w.id() == ws_id && w.remote.is_none() && w.ssh.is_none() && !w.is_bot_home())
                .map(|w| PathBuf::from(w.path()))
        };
        let Some(dir) = found.filter(|d| d.is_dir()) else {
            return json!({ "error": locale.get_with("bot.error.noWorkspace", &[("name", ws_id)]) });
        };
        dir
    } else if let Some(dir) = approved_picked {
        dir
    } else if args.get("pickFolder").and_then(Value::as_bool) == Some(true) {
        match crate::frame::pick_folder_path(host).await {
            Some(dir) => {
                bot_wizard::remember_picked_folder(&dir);
                picked_folder_out = Some(dir.to_string_lossy().to_string());
                dir
            }
            None => return json!({ "cancelled": true }),
        }
    } else {
        // Standalone bot folder does not exist yet: run in an isolated empty scratch folder.
        let dir = std::env::temp_dir().join(format!("mighty-dryrun-{}", uuid::Uuid::new_v4().simple()));
        if let Err(e) = std::fs::create_dir_all(&dir) {
            return json!({ "error": e.to_string() });
        }
        scratch = Some(dir.clone());
        dir
    };

    let dry_prompt = build_prompt(&handle, instructions.as_deref(), &task_prompt, scratch.is_some());
    let result = run_dry_run(host, None, &provider, model.as_deref(), &dry_prompt, &folder).await;
    if let Some(dir) = scratch {
        let _ = std::fs::remove_dir_all(dir);
    }
    match result {
        Ok(outcome) => json!({
            "ok": true,
            "summary": outcome.plan.summary,
            "plan": outcome.plan.plan,
            "expectedChanges": outcome.plan.expected_changes,
            "rawPlan": outcome.plan.raw_plan,
            "model": outcome.model,
            "costUsd": outcome.cost_usd,
            "writeBlocked": outcome.write_blocked,
            "sandboxed": outcome.sandboxed,
            "reverted": outcome.reverted,
            "blockedPaths": outcome.blocked_paths,
            "pickedFolder": picked_folder_out,
        }),
        Err(error) => json!({ "error": error }),
    }
}

pub fn register(methods: &mut Registry) {
    methods.add("botHomeDryRun", |host: Arc<Host>, args| async move { Ok(home_dry_run(&host, &args).await) });
    methods.add("botWizardDryRun", |host: Arc<Host>, args| async move { Ok(wizard_dry_run(&host, &args).await) });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dry_run_prompt_frames_read_only_rules_and_parses_structured_json() {
        let prompt = build_prompt("tidy", Some("Organize weekly notes."), "Sort files by date", false);
        assert!(prompt.contains("DRY RUN"));
        assert!(prompt.contains("Do NOT create, edit, move, or delete"));
        assert!(prompt.contains("Organize weekly notes."));
        assert!(prompt.contains("Sort files by date"));

        let json_reply = r#"Here is the plan:
```json
{
  "summary": "Move two loose notes into dated folders and create an index.",
  "plan": ["Scan top-level markdown files", "Create 2026-12/index.md", "Move notes into 2026-12/"],
  "expectedChanges": [
    {"action": "create", "path": "2026-12/index.md", "detail": "Summary list of notes"},
    {"action": "move", "fromPath": "note1.md", "path": "2026-12/note1.md", "detail": "Group by month"},
    {"action": "delete", "path": "old.tmp", "detail": "Remove stale temp file"}
  ]
}
```"#;
        let parsed = parse_plan(json_reply);
        assert_eq!(parsed.summary, "Move two loose notes into dated folders and create an index.");
        assert_eq!(parsed.plan.len(), 3);
        assert_eq!(parsed.expected_changes.len(), 3);
        assert_eq!(parsed.expected_changes[0].action, "create");
        assert_eq!(parsed.expected_changes[1].action, "move");
        assert_eq!(parsed.expected_changes[1].from_path.as_deref(), Some("note1.md"));
        assert_eq!(parsed.expected_changes[2].action, "delete");
    }

    #[test]
    fn dry_run_parser_falls_back_to_markdown_and_redacts_secrets() {
        let raw = "Plan summary with ghp_abcdefghijklmnopqrstuvwxyz0123456789AB\n- Inspect notes.md\n- Draft weekly report";
        let parsed = parse_plan(raw);
        assert!(!parsed.summary.contains("ghp_abcdef"), "secrets must be redacted: {}", parsed.summary);
        assert_eq!(parsed.plan, vec!["Inspect notes.md", "Draft weekly report"]);
        assert!(parsed.expected_changes.is_empty());
        assert!(!parsed.raw_plan.contains("ghp_abcdef"));
    }

    /// Checklist #5: on macOS, the Dry Run Seatbelt sandbox blocks real write attempts to the target folder at the OS level,
    /// leaving the folder 100% untouched on disk.
    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn macos_dry_run_sandbox_blocks_writes_to_target_folder_on_disk() {
        if !Path::new(mighty_run::sandbox::SANDBOX_EXEC).is_file() {
            mighty_test_skip::skipped!("sandbox-exec is not here");
            return;
        }
        let root = std::env::temp_dir().join(format!("mighty-dryrun-sb-{}", uuid::Uuid::new_v4().simple()));
        let folder = root.join("bots").join("bot-docs");
        let sb_dir = root.join("profiles");
        std::fs::create_dir_all(&folder).unwrap();
        let original = folder.join("existing.txt");
        std::fs::write(&original, "original content\n").unwrap();

        let home = mighty_history::history::user_home();
        let temp = std::env::temp_dir();
        let profile = dry_run_sandbox_profile("claude", &home, &folder, &temp, Some(&root)).unwrap();
        let canon = std::fs::canonicalize(&folder).unwrap();
        assert!(profile.contains(&format!("(allow file-read* (subpath \"{}\"))", canon.display())));
        assert!(profile.contains(&format!("(deny file-write* (subpath \"{}\"))", canon.display())));

        let profile_path = write_temp_profile(&sb_dir, &profile).unwrap();
        // Attempt to read (allowed), modify existing.txt (must fail), create evil.txt (must fail), and delete existing.txt (must fail).
        let script = format!(
            "cat '{orig}' > /dev/null && (echo hacked > '{orig}' 2>/dev/null; echo evil > '{evil}' 2>/dev/null; rm -f '{orig}' 2>/dev/null; exit 0)",
            orig = canon.join("existing.txt").display(),
            evil = canon.join("evil.txt").display(),
        );
        let req = mighty_platform::SpawnRequest::new(
            mighty_run::sandbox::SANDBOX_EXEC,
            ["-f", &profile_path.to_string_lossy(), "/bin/sh", "-c", &script],
            &folder,
        );
        let _ = mighty_platform::capture(crate::platform::process_host().as_ref(), req, None, Duration::from_secs(10), 64 * 1024)
            .await
            .unwrap();

        // Every write/create/delete was denied by the OS sandbox: disk is 100% unchanged!
        assert_eq!(std::fs::read_to_string(&original).unwrap(), "original content\n");
        assert!(!folder.join("evil.txt").exists());

        let _ = std::fs::remove_dir_all(&root);
    }

    /// Review #3 & #4: sandbox profile refuses home, root, ancestors of secrets/data_dir, arbitrary data_dir subdirs,
    /// and paths with quotes/backslashes; ordinary folders do NOT emit a re-opening `allow file-read*`.
    #[cfg(target_os = "macos")]
    #[test]
    fn macos_dry_run_sandbox_refuses_unsafe_folders_and_does_not_reopen_secrets() {
        let root = std::env::temp_dir().join(format!("mighty-dryrun-sec-{}", uuid::Uuid::new_v4().simple()));
        let fake_home = root.join("home");
        let ssh_dir = fake_home.join(".ssh");
        let data_dir = fake_home.join("Library/Application Support/MightyCode");
        let bot_dir = data_dir.join("bots/tidy");
        let snapshots_dir = data_dir.join("bot-snapshots");
        let docs_dir = fake_home.join("Documents/Notes");
        let bad_quote_dir = root.join("bad\"quote");
        let temp = std::env::temp_dir();

        for d in [&ssh_dir, &bot_dir, &snapshots_dir, &docs_dir, &bad_quote_dir] {
            std::fs::create_dir_all(d).unwrap();
        }

        // Refused: root, home, ancestor of data_dir, data_dir itself, inside data_dir outside bots/, secret path, quote path.
        assert!(dry_run_sandbox_profile("claude", &fake_home, Path::new("/"), &temp, Some(&data_dir)).is_err());
        assert!(dry_run_sandbox_profile("claude", &fake_home, &fake_home, &temp, Some(&data_dir)).is_err());
        assert!(dry_run_sandbox_profile("claude", &fake_home, &fake_home.join("Library"), &temp, Some(&data_dir)).is_err());
        assert!(dry_run_sandbox_profile("claude", &fake_home, &data_dir, &temp, Some(&data_dir)).is_err());
        assert!(dry_run_sandbox_profile("claude", &fake_home, &snapshots_dir, &temp, Some(&data_dir)).is_err());
        assert!(dry_run_sandbox_profile("claude", &fake_home, &ssh_dir, &temp, Some(&data_dir)).is_err());
        assert!(dry_run_sandbox_profile("claude", &fake_home, &bad_quote_dir, &temp, Some(&data_dir)).is_err());

        // Allowed: ordinary docs folder outside data_dir -> denies writes, does NOT emit a trailing allow file-read*.
        let docs_profile = dry_run_sandbox_profile("claude", &fake_home, &docs_dir, &temp, Some(&data_dir)).unwrap();
        let docs_canon = std::fs::canonicalize(&docs_dir).unwrap();
        let tail = docs_profile.split(";; MC-179:").nth(1).unwrap();
        assert!(!tail.contains("allow file-read*"), "ordinary folder must not emit trailing allow file-read*: {tail}");
        assert!(tail.contains(&format!("(deny file-write* (subpath \"{}\"))", docs_canon.display())));

        // Allowed: standalone bot folder `<data_dir>/bots/tidy` -> emits allow file-read* AND deny file-write*.
        let bot_profile = dry_run_sandbox_profile("claude", &fake_home, &bot_dir, &temp, Some(&data_dir)).unwrap();
        let bot_canon = std::fs::canonicalize(&bot_dir).unwrap();
        let bot_tail = bot_profile.split(";; MC-179:").nth(1).unwrap();
        assert!(bot_tail.contains(&format!("(allow file-read* (subpath \"{}\"))", bot_canon.display())));
        assert!(bot_tail.contains(&format!("(deny file-write* (subpath \"{}\"))", bot_canon.display())));

        let _ = std::fs::remove_dir_all(&root);
    }
}
