//! MC-185: the bots' security and health check from the app's state: `mighty bot doctor [--fix]` (control `bot.doctor`), the page's
//! `botDoctorRun`, and Settings' 보안·건강 진단 box (settings/doctor.rs). The rules are mighty-core `bot_doctor`'s; this gathers the
//! facts (the bots, their permission and sandbox, budgets, triggers, webhook keys' ages, the CLIs' sign-ins as last read) and the
//! texts the scan reads: each local workspace's (and each bot folder's) `.mighty.yaml` and skills' `SKILL.md`, the home's skills,
//! the app's own schedules and triggers, and each bot's instructions.
//!
//! `fix` only strips hidden characters, from the files and instructions where the app may write (never in a smoke or a read-only
//! run, never the app's own jobs file, which it holds in memory); a command is never rewritten. A `.mighty.yaml` changed this way
//! asks for its approval again, as any change to it does.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use mighty_core::automation::spec::TriggerSource;
use mighty_core::bot_doctor::{self, BotFacts, Facts, Finding, LoginFacts, Severity, WebhookFacts};
use serde_json::{Value, json};

use crate::automation::Item;
use crate::host::{Host, Registry};
use crate::methods::flag;

/// The most files one check reads, and the largest it reads.
const MAX_FILES: usize = 400;
const MAX_FILE_BYTES: u64 = 256 * 1024;
/// The folders under a project or the home where agents keep their skills (each skill a folder with its `SKILL.md`).
/// MC-186: and Mighty Code's own repository skills (`.mighty/skills`, bot_skills.rs).
const SKILL_DIRS: [&str; 6] = [".claude/skills", ".codex/skills", ".agents/skills", ".gemini/skills", ".opencode/skills", ".mighty/skills"];

/// A check's outcome: what it found (after any fix) and what it fixed.
#[derive(Debug, Clone, Default)]
pub struct Report {
    pub findings: Vec<Finding>,
    pub fixed: Vec<String>,
    pub at: String,
}

/// The last check's outcome (Settings' box shows it) and whether one is running.
static LAST: Mutex<Option<Report>> = Mutex::new(None);
static ACTIVE_RUNS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static RUN_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

pub struct RunToken;

impl Drop for RunToken {
    fn drop(&mut self) {
        ACTIVE_RUNS.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

pub fn begin_run() -> Option<RunToken> {
    ACTIVE_RUNS.compare_exchange(0, 1, std::sync::atomic::Ordering::SeqCst, std::sync::atomic::Ordering::SeqCst).ok().map(|_| RunToken)
}

pub(crate) fn acquire_run_token() -> RunToken {
    ACTIVE_RUNS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    RunToken
}

pub fn last() -> Option<Report> {
    LAST.lock().unwrap_or_else(|p| p.into_inner()).clone()
}

pub fn running() -> bool {
    ACTIVE_RUNS.load(std::sync::atomic::Ordering::SeqCst) > 0
}

/// One text the scan reads.
#[derive(Debug, Clone)]
enum Source {
    /// A file; `writable`: the fix may write it.
    File { path: PathBuf, writable: bool },
    /// A bot's instructions (its pane).
    Instructions { pane: String },
}

#[derive(Debug, Clone)]
struct Scanned {
    subject: String,
    source: Source,
    text: String,
}

fn home() -> Option<PathBuf> {
    std::env::home_dir()
}

/// `path` as shown: under the home as `~/…`.
fn shown(path: &Path) -> String {
    match home().and_then(|h| path.strip_prefix(&h).ok().map(Path::to_path_buf)) {
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

/// The facts the setup's rules read.
fn facts(host: &Arc<Host>) -> Facts {
    let jobs = crate::automation::jobs();
    let (bots, providers): (Vec<BotFacts>, BTreeSet<String>) = {
        let view = host.view();
        let snapshot = &view.snapshot;
        let mut bots = Vec::new();
        let mut providers = BTreeSet::new();
        for pane in snapshot.sessions().iter() {
            let Some(bot) = pane.bot.clone() else { continue };
            let sandboxed = snapshot.workspace(pane.workspace_id()).and_then(|w| w.sandbox_on()).is_some();
            providers.insert(pane.provider().to_string());
            bots.push(BotFacts {
                handle: bot.handle.clone(),
                permission: String::new(),
                sandboxed,
                budget_per_day: bot.budget_per_day,
                jobs: 0,
                outside_triggers: vec![],
                provider: pane.provider().to_string(),
            });
        }
        (bots, providers)
    };
    let bots = bots
        .into_iter()
        .map(|mut bot| {
            let pane = host.view().snapshot.bot_pane(&format!("@{}", bot.handle)).map(|p| p.id().to_string());
            bot.permission = pane.map(|p| crate::automation::permission_of(host, &p)).unwrap_or_else(|| "manual".into());
            let own = crate::automation::jobs_of_bot(&bot.handle);
            bot.jobs = own.iter().filter(|j| j.enabled()).count();
            bot.outside_triggers = own
                .iter()
                .filter(|j| j.enabled())
                .filter_map(|j| match &j.item {
                    Item::Trigger(t) if bot_doctor::from_outside(&t.on) => Some(j.name().to_string()),
                    _ => None,
                })
                .collect();
            bot
        })
        .collect();
    let webhooks = jobs
        .iter()
        .filter(|j| j.runnable() && matches!(&j.item, Item::Trigger(t) if matches!(t.on, TriggerSource::Webhook { .. })))
        .map(|j| WebhookFacts { trigger: j.name().to_string(), age_days: crate::automation::triggers::key_age_days(&j.key) })
        .collect();
    let logins = crate::accounts::statuses(host)
        .into_iter()
        .filter(|s| s.installed && providers.contains(&s.provider))
        .map(|s| LoginFacts { signed_out: s.logged_in == Some(false), provider: s.provider })
        .collect();
    Facts { bots, webhooks, webhook_timestamp: crate::automation::webhook_timestamp(), logins }
}

/// The folders whose `.mighty.yaml` and skills are read: each local workspace's, each bot's own folder.
fn roots(host: &Host) -> Vec<PathBuf> {
    let view = host.view();
    let mut out: Vec<PathBuf> = Vec::new();
    let mut add = |path: &str| {
        let path = PathBuf::from(path);
        if !path.as_os_str().is_empty() && path.is_absolute() && !out.contains(&path) {
            out.push(path);
        }
    };
    for workspace in view.snapshot.workspaces().iter().filter(|w| w.is_local()) {
        add(workspace.path.as_deref().unwrap_or(""));
    }
    for pane in view.snapshot.sessions().iter().filter(|p| p.bot.is_some()) {
        if let Some(folder) = pane.working_folder.as_deref() {
            add(folder);
        }
    }
    out
}

fn is_plain_path(path: &Path, is_dir: bool) -> bool {
    let Ok(meta) = std::fs::symlink_metadata(path) else { return false };
    if meta.file_type().is_symlink() {
        return false;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt as _;
        if meta.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    if is_dir { meta.is_dir() } else { meta.is_file() }
}

fn plain_file_under(base: &Path, target: &Path) -> bool {
    let Ok(rel) = target.strip_prefix(base) else { return false };
    let mut cur = base.to_path_buf();
    let mut parts = rel.components().peekable();
    while let Some(part) = parts.next() {
        cur.push(part);
        let is_dir = parts.peek().is_some();
        if !is_plain_path(&cur, is_dir) {
            return false;
        }
    }
    let (Ok(canon_base), Ok(canon_target)) = (std::fs::canonicalize(base), std::fs::canonicalize(target)) else {
        return false;
    };
    canon_target.starts_with(canon_base)
}

/// Every `<dir>/<skill>/SKILL.md` under `base` with no symlinks or junctions along the path.
fn skills_in(base: &Path, dir: &Path, out: &mut Vec<PathBuf>) {
    if !is_plain_path(dir, true) {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut found: Vec<PathBuf> = entries.flatten().map(|e| e.path().join("SKILL.md")).filter(|p| plain_file_under(base, p)).collect();
    found.sort();
    out.extend(found);
}

/// The files the scan reads (writable: the fix may write them), at most [`MAX_FILES`].
pub(crate) fn files(roots: &[PathBuf], data_dir: &Path) -> Vec<(PathBuf, bool)> {
    let mut paths: Vec<(PathBuf, bool)> = Vec::new();
    for root in roots {
        let yaml = root.join(".mighty.yaml");
        if plain_file_under(root, &yaml) {
            paths.push((yaml, true));
        }
        let mut skills = Vec::new();
        for dir in SKILL_DIRS {
            skills_in(root, &root.join(dir), &mut skills);
        }
        paths.extend(skills.into_iter().map(|p| (p, true)));
    }
    if let Some(home) = home() {
        let mut skills = Vec::new();
        for dir in SKILL_DIRS {
            skills_in(&home, &home.join(dir), &mut skills);
        }
        paths.extend(skills.into_iter().map(|p| (p, true)));
    }
    // MC-186: the person's bot skills (`<data>/bot-skills/<slug>/SKILL.md`).
    let mut skills = Vec::new();
    skills_in(data_dir, &data_dir.join(mighty_core::bot_skills::GLOBAL_DIR), &mut skills);
    paths.extend(skills.into_iter().map(|p| (p, true)));
    // The app's own schedules and triggers: read, never written here (the app holds them in memory).
    let jobs = crate::automation::store::settings_path(data_dir);
    if is_plain_path(&jobs, false) {
        paths.push((jobs, false));
    }
    let mut seen = BTreeSet::new();
    paths.retain(|(p, _)| seen.insert(p.clone()));
    paths.truncate(MAX_FILES);
    paths
}

pub(crate) fn read_small(path: &Path) -> Option<String> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > MAX_FILE_BYTES {
        return None;
    }
    std::fs::read_to_string(path).ok()
}

/// The texts the scan reads: the files (off the runtime's threads) and the bots' instructions.
async fn texts(host: &Arc<Host>) -> Vec<Scanned> {
    let roots = roots(host);
    let data_dir = host.data_dir.clone();
    let mut out: Vec<Scanned> = tauri::async_runtime::spawn_blocking(move || {
        files(&roots, &data_dir)
            .into_iter()
            .filter_map(|(path, writable)| {
                let text = read_small(&path)?;
                Some(Scanned { subject: shown(&path), source: Source::File { path, writable }, text })
            })
            .collect::<Vec<_>>()
    })
    .await
    .unwrap_or_default();
    let view = host.view();
    for pane in view.snapshot.sessions().iter() {
        let Some(bot) = &pane.bot else { continue };
        if let Some(words) = bot.instructions.as_deref().filter(|w| !w.trim().is_empty()) {
            out.push(Scanned {
                subject: format!("@{}", bot.handle),
                source: Source::Instructions { pane: pane.id().to_string() },
                text: words.to_string(),
            });
        }
    }
    out
}

/// Whether this run may change the person's files and the bots' instructions.
fn may_fix(host: &Host) -> bool {
    host.writes() && host.smoke.is_none()
}

/// Strips the hidden characters of one text where it lives. Whether it was changed.
async fn fix_one(host: &Arc<Host>, scanned: &Scanned) -> bool {
    let clean = bot_doctor::strip_hidden(&scanned.text);
    if clean == scanned.text {
        return false;
    }
    match &scanned.source {
        Source::File { path, writable: true } => {
            let (path, text) = (path.clone(), clean);
            tauri::async_runtime::spawn_blocking(move || {
                is_plain_path(&path, false) && mighty_core::automation::write_atomic(&path, text.as_bytes()).is_ok()
            })
            .await
            .unwrap_or(false)
        }
        Source::File { writable: false, .. } => false,
        Source::Instructions { pane } => {
            let mut view = host.view();
            crate::composer::change(&mut view, pane, |p| {
                let mut bot = p.bot.clone().unwrap_or_default();
                bot.instructions = Some(clean.clone());
                mighty_core::model::RunSession { bot: Some(bot), ..p.clone() }
            })
            .is_ok()
        }
    }
}

/// One check: the setup's findings and the scan's; with `fix`, the hidden characters stripped first where the app may.
pub async fn run(host: &Arc<Host>, fix: bool) -> Report {
    let token = acquire_run_token();
    let _run_guard = RUN_LOCK.lock().await;
    run_inner(host, fix, token).await
}

pub async fn run_with_token(host: &Arc<Host>, fix: bool, token: RunToken) -> Report {
    let _run_guard = RUN_LOCK.lock().await;
    run_inner(host, fix, token).await
}

async fn run_inner(host: &Arc<Host>, fix: bool, _token: RunToken) -> Report {
    let mut findings = bot_doctor::diagnose(&facts(host));
    let mut fixed = Vec::new();
    let writes = may_fix(host);
    for scanned in texts(host).await {
        let writable = writes && !matches!(scanned.source, Source::File { writable: false, .. });
        let mut found = bot_doctor::scan(&scanned.subject, &scanned.text, writable);
        if fix && writable && found.iter().any(|f| f.code == "hiddenUnicode") && fix_one(host, &scanned).await {
            fixed.push(scanned.subject.clone());
            found.retain(|f| f.code != "hiddenUnicode");
        }
        findings.extend(found);
    }
    findings.sort_by_key(|f| f.severity);
    if !fixed.is_empty() {
        host.log.line(&format!("bot doctor: hidden characters stripped from {} text(s)", fixed.len()));
    }
    let report = Report { findings, fixed, at: mighty_core::time::now_o() };
    *LAST.lock().unwrap_or_else(|p| p.into_inner()) = Some(report.clone());
    report
}

/// A finding in the app's language.
pub fn message(locale: &mighty_core::locale::Locale, finding: &Finding) -> String {
    locale.get_with(
        &format!("botDoctor.finding.{}", finding.code),
        &[("subject", finding.subject.as_str()), ("detail", finding.detail.as_str())],
    )
}

/// A check's outcome as the CLI and the page read it.
pub fn report_json(locale: &mighty_core::locale::Locale, report: &Report) -> Value {
    let count = |s: Severity| report.findings.iter().filter(|f| f.severity == s).count();
    let findings: Vec<Value> = report
        .findings
        .iter()
        .map(|f| {
            json!({
                "code": f.code,
                "severity": f.severity.name(),
                "subject": f.subject,
                "detail": f.detail,
                "fixable": f.fixable,
                "message": message(locale, f),
            })
        })
        .collect();
    json!({
        "findings": findings,
        "fixed": report.fixed,
        "counts": { "high": count(Severity::High), "warn": count(Severity::Warn), "info": count(Severity::Info) },
        "fixable": report.findings.iter().filter(|f| f.fixable).count(),
        "checkedAt": report.at,
    })
}

/// `mighty bot doctor [--fix]`.
pub async fn run_json(host: &Arc<Host>, fix: bool) -> Value {
    let report = run(host, fix).await;
    crate::native::touch(host, crate::settings::SURFACE);
    report_json(&host.locale, &report)
}

pub fn register(methods: &mut Registry) {
    methods.add("botDoctorRun", |host: Arc<Host>, args| async move { Ok(run_json(&host, flag(&args, "fix")).await) });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scan_reads_each_project_and_home_skill_once_and_never_writes_the_jobs_file() {
        let root = std::env::temp_dir().join(format!("mc185-doctor-{}", mighty_core::wire::new_id()));
        let skill = root.join(".claude/skills/release");
        std::fs::create_dir_all(&skill).unwrap();
        std::fs::write(skill.join("SKILL.md"), "# release").unwrap();
        std::fs::write(root.join(".mighty.yaml"), "schedules: []").unwrap();
        std::fs::create_dir_all(root.join(".codex/skills/empty")).unwrap();
        // MC-186: a repository's Mighty Code skill and the person's bot skill are read too.
        std::fs::create_dir_all(root.join(".mighty/skills/notes")).unwrap();
        std::fs::write(root.join(".mighty/skills/notes/SKILL.md"), "# notes").unwrap();
        let data = root.join("data");
        std::fs::create_dir_all(data.join("bot-skills/mine")).unwrap();
        std::fs::write(data.join("bot-skills/mine/SKILL.md"), "# mine").unwrap();
        std::fs::create_dir_all(data.join("automation")).unwrap();
        std::fs::write(data.join("automation/settings.json"), "{}").unwrap();
        let found = files(&[root.clone(), root.clone()], &data);
        let mine: Vec<&(PathBuf, bool)> = found.iter().filter(|(p, _)| p.starts_with(&root)).collect();
        assert_eq!(mine.len(), 5, "{mine:?}");
        assert!(mine.iter().any(|(p, w)| p.ends_with(".mighty/skills/notes/SKILL.md") && *w));
        assert!(mine.iter().any(|(p, w)| p.ends_with("bot-skills/mine/SKILL.md") && *w));
        assert!(mine.iter().any(|(p, w)| p.ends_with(".mighty.yaml") && *w));
        assert!(mine.iter().any(|(p, w)| p.ends_with("release/SKILL.md") && *w));
        assert!(mine.iter().any(|(p, w)| p.ends_with("automation/settings.json") && !*w), "read, never written");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn every_finding_has_words_in_every_language() {
        let codes = [
            "externalUnsandboxed",
            "noBudget",
            "loginExpired",
            "webhookKeyOld",
            "webhookTimestampOff",
            "hiddenUnicode",
            "dangerousShell",
            "outboundSend",
        ];
        for language in ["ko", "en", "ja", "zh"] {
            let locale = mighty_core::locale::Locale::new(language);
            for code in codes {
                let finding = Finding { code, severity: Severity::Warn, subject: "@a".into(), detail: "d".into(), fixable: false };
                let words = message(&locale, &finding);
                assert!(!words.starts_with("botDoctor."), "{language} {code}: {words}");
                assert!(words.contains("@a"), "{language} {code}: {words}");
            }
        }
    }
}
