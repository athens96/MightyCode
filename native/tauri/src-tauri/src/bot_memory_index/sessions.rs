//! MC-344: opt-in, local, bounded summaries. No command output, images, system notes or live drafts.
use super::*;
use crate::host::Host;
use mighty_core::model::{MessagePhase, RunSession};
use mighty_core::retention::RetentionPolicy;

fn setting(dir: &Path) -> PathBuf {
    dir.join("bot-memory").join("session-summaries.enabled")
}
pub fn enabled(dir: &Path) -> bool {
    setting(dir).is_file() && std::fs::read(setting(dir)).is_ok_and(|v| v == b"1")
}
pub fn set(dir: &Path, on: bool) -> std::io::Result<()> {
    let _one = lock(&ONE);
    std::fs::create_dir_all(dir.join("bot-memory"))?;
    mighty_core::automation::write_atomic(&setting(dir), if on { b"1" } else { b"0" })
}

/// A JSON Web Token: three base64url parts, the first two JSON objects (`eyJ` is `{"`).
static JWT: std::sync::LazyLock<regex::Regex> =
    std::sync::LazyLock::new(|| regex::Regex::new(r"\beyJ[\w-]{8,}\.eyJ[\w-]{8,}\.[\w-]{8,}").expect("valid jwt regex"));

/// What an answer may quote goes through the diagnostics bundle's redactor (URL credentials, `password:` and `"apiKey"` fields,
/// `Authorization` headers, `--password` flags, known tokens, the commit scan's patterns), then the word scan and JWTs.
pub(crate) fn clean(text: &str, limit: usize) -> String {
    let normalized = outside::clean(text);
    let (text, _) = crate::diagnostics::redact::Redactor::for_this_user().redact(&normalized);
    let text = sanitize_secrets_in_words(&text).0;
    JWT.replace_all(&text, crate::diagnostics::redact::REDACTED).chars().take(limit).collect()
}

fn summary(pane: &RunSession) -> Option<(String, String)> {
    if pane.bot.is_some() || pane.mirror.is_some() || pane.parent_session_id.is_some() || pane.kind() != "claude" {
        return None;
    }
    let mut logs = pane.logs().iter().rev();
    let result = logs.find(|e| {
        e.kind() == "assistant"
            && e.activity.is_none()
            && !e.text().trim().is_empty()
            && !matches!(e.phase, Some(MessagePhase::Commentary | MessagePhase::PartialAnswer))
    })?;
    let request = logs.find(|e| e.kind() == "user" && !e.text().trim().is_empty())?;
    if result.id().is_empty() || pane.workspace_id().is_empty() {
        return None;
    }
    let files = pane
        .graph_runs()
        .iter()
        .rev()
        .find(|r| r.input.as_deref() == Some(request.text()))
        .into_iter()
        .flat_map(|r| r.checkpoints())
        .filter(|c| c.kind != "start")
        .flat_map(|c| &c.files)
        .map(|f| clean(&f.path, 120))
        .take(16)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>()
        .join(", ");
    let body = format!("{}\n{}\n{}", clean(request.text(), 640), clean(result.text(), 1600), files);
    Some((format!("{}:{}", pane.id(), result.id()), body))
}

fn prune(conn: &Connection, policy: &RetentionPolicy) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM docs WHERE rowid IN (SELECT rowid FROM (SELECT rowid, at,
        sum(length(cast(body as blob))) OVER (ORDER BY rowid DESC) AS bytes FROM docs)
        WHERE julianday(at) < julianday('now') - ?1 OR bytes > ?2)",
        params![policy.summary_keep_days, policy.summary_max_bytes],
    )?;
    Ok(())
}

fn database(dir: &Path) -> rusqlite::Result<Connection> {
    open(&dir.join("bot-memory/session-summaries.sqlite"))
}
pub fn sweep(dir: &Path, policy: &RetentionPolicy) -> rusqlite::Result<()> {
    let _one = lock(&ONE);
    if dir.join("bot-memory/session-summaries.sqlite").is_file() {
        prune(&database(dir)?, policy)?;
    }
    Ok(())
}

fn record(dir: &Path, workspace: &str, key: &str, body: &str) -> rusqlite::Result<()> {
    let _one = lock(&ONE);
    if !enabled(dir) {
        return Ok(());
    }
    let mut conn = database(dir)?;
    let tx = conn.transaction()?;
    tx.execute(
        "INSERT INTO docs(body,kind,source,pane,bot,at)
      SELECT ?1,'session',?2,?3,'',?4 WHERE NOT EXISTS(SELECT 1 FROM docs WHERE source=?2 AND pane=?3)",
        params![segment(body), key, workspace, chrono::Utc::now().to_rfc3339()],
    )?;
    prune(&tx, &RetentionPolicy::default())?;
    tx.commit()
}

/// A pane whose body went to disk holds only its digest's clipped tail (answers cut short, no diagram runs): it is summarised from
/// the body file instead, as a hot pane is from memory.
fn warmed(dir: &Path, pane: &RunSession) -> RunSession {
    match pane.body_on_disk.then(|| mighty_core::store::read_cold_body(dir, pane.id())).flatten() {
        Some((logs, graph_runs)) => RunSession { logs: Some(logs), graph_runs, body_on_disk: false, stored_digest: None, ..pane.clone() },
        None => pane.clone(),
    }
}

/// Call it before the pane leaves the state: the next save removes a closed pane's body file.
pub fn capture(host: &Host, pane: &std::sync::Arc<RunSession>) {
    if !host.writes() || host.smoke.is_some() || !enabled(&host.data_dir) {
        return;
    }
    // Read now, while the body file is still there; only the summary and the write wait for a blocking thread.
    let pane = if pane.body_on_disk { std::sync::Arc::new(warmed(&host.data_dir, pane)) } else { pane.clone() };
    let dir = host.data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let Some((key, body)) = summary(&pane) else { return };
        let _ = record(&dir, pane.workspace_id(), &key, &body);
    });
}

pub fn lookup(dir: &Path, query: &str, workspace: Option<&str>, limit: usize) -> Result<Vec<Hit>, String> {
    let _one = lock(&ONE);
    if !enabled(dir) {
        return Ok(vec![]);
    }
    let conn = database(dir).map_err(|e| e.to_string())?;
    prune(&conn, &RetentionPolicy::default()).map_err(|e| e.to_string())?;
    search_scoped(&conn, query, None, workspace, limit).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mighty_core::Wire;
    use mighty_core::graph::{CheckpointFile, MightyGraphRun, RunCheckpoint};
    use mighty_core::model::LogEntry;
    #[test]
    fn opt_in_redaction_scope_and_retention() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let pane = RunSession::read(&serde_json::json!({"id":"p","workspaceId":"w","kind":"claude","createdAt":"t","logs":[
          {"id":"q","kind":"user","text":"orchard api_key=sk-abcdefghijklmnopqrstuvwxyz0123456789","timestamp":"t"},
          {"id":"a","kind":"assistant","text":"orchard completed","timestamp":"t"},
          {"id":"next","kind":"assistant","phase":"commentary","text":"exclude this","timestamp":"t"}]}))
        .unwrap();
        let (key, body) = summary(&pane).unwrap();
        assert!(!body.contains("abcdefghijklmnopqrstuvwxyz") && !body.contains("exclude this"));
        record(&dir, "w", &key, &body).unwrap();
        assert!(!dir.exists());
        set(&dir, true).unwrap();
        for _ in 0..2 {
            record(&dir, "w", &key, &body).unwrap();
        }
        assert!(lookup(&dir, "orchard", Some("elsewhere"), 10).unwrap().is_empty());
        let hits = lookup(&dir, "orchard", Some("w"), 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert!(render("orchard", &hits, |_| "session".into()).contains("<<<"));
        set(&dir, false).unwrap();
        assert!(lookup(&dir, "orchard", None, 10).unwrap().is_empty());
        set(&dir, true).unwrap();
        let conn = database(&dir).unwrap();
        prune(&conn, &RetentionPolicy { summary_max_bytes: 1, ..Default::default() }).unwrap();
        assert!(lookup(&dir, "orchard", None, 10).unwrap().is_empty());
        record(&dir, "w", &key, &body).unwrap();
        conn.execute("UPDATE docs SET at='2000-01-01T00:00:00Z'", []).unwrap();
        sweep(&dir, &RetentionPolicy::default()).unwrap();
        assert_eq!(conn.query_row("SELECT count(*) FROM docs", [], |r| r.get::<_, usize>(0)).unwrap(), 0);
        drop(conn);
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn entry(id: &str, kind: &str, text: &str) -> LogEntry {
        LogEntry { id: Some(id.into()), kind: Some(kind.into()), text: Some(text.into()), ..LogEntry::default() }
    }

    fn pane_with(request: &str, answer: &str, files: &[&str]) -> RunSession {
        let checkpoint = RunCheckpoint {
            kind: "turn".into(),
            tree: "4b825dc642cb6eb9a060e54bf8d69288fbee4904".into(),
            files: files.iter().map(|p| CheckpointFile { path: (*p).into(), status: "M".into(), ..CheckpointFile::default() }).collect(),
            ..RunCheckpoint::default()
        };
        RunSession {
            id: Some("p".into()),
            workspace_id: Some("w".into()),
            kind: Some("claude".into()),
            logs: Some(vec![entry("q", "user", request), entry("a", "assistant", answer)]),
            graph_runs: Some(vec![MightyGraphRun {
                id: Some("r".into()),
                input: Some(request.into()),
                status: Some("completed".into()),
                agents: Some(vec![]),
                checkpoints: Some(vec![checkpoint]),
                ..MightyGraphRun::default()
            }]),
            ..RunSession::default()
        }
    }

    /// Secrets in the shapes an answer quotes them (config files, URLs, headers, flags, tokens) are masked before they are kept.
    #[test]
    fn every_secret_shape_is_masked_before_it_is_kept() {
        let cases = [
            ("db-url", "The staging URL is postgres://admin:S3cretPassw0rd99@db.internal:5432/app", "S3cretPassw0rd99"),
            ("yaml", "config.yml has\npassword: hunter2hunter2hunter2\nuser: admin", "hunter2hunter2hunter2"),
            ("json", r#"I set {"apiKey": "9f8e7d6c5b4a39281706f5e4d3c2b1a0"} in config.json"#, "9f8e7d6c5b4a39281706f5e4d3c2b1a0"),
            ("basic", "curl -H 'Authorization: Basic dXNlcjpTdXBlclNlY3JldFBhc3M=' https://x", "dXNlcjpTdXBlclNlY3JldFBhc3M="),
            (
                "jwt",
                "the token is eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.SflKxwRJSMeKKF2QT4fwpMeJf36POk6yJV_adQssw5c ok",
                "SflKxwRJSMeKKF2QT4fwpMeJf36POk6yJV_adQssw5c",
            ),
            ("aws-secret", "export AWS_SECRET_ACCESS_KEY=wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY", "wJalrXUtnFEMI/K7MDENG"),
            (
                "npm",
                "//registry.npmjs.org/:_authToken=npm_abcdefghijklmnopqrstuvwxyz0123456789",
                "npm_abcdefghijklmnopqrstuvwxyz0123456789",
            ),
            ("cli-flag", "run it with --password Tr0ub4dor&3xyzzy and it works", "Tr0ub4dor&3xyzzy"),
            ("ghp", "token ghp_abcdefghijklmnopqrstuvwxyz0123456789AB", "ghp_abcdefghijklmnopqrstuvwxyz0123456789AB"),
        ];
        let leaked: Vec<_> = cases
            .iter()
            .filter(|(_, text, secret)| summary(&pane_with("show me the config", text, &[])).unwrap().1.contains(secret))
            .map(|(name, ..)| *name)
            .collect();
        assert!(leaked.is_empty(), "kept unmasked: {leaked:?}");
    }

    #[test]
    fn a_secret_never_reaches_the_search_answer() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        set(&dir, true).unwrap();
        let pane = pane_with(
            "deploy staging",
            "Deployed staging. I exported AWS_SECRET_ACCESS_KEY=wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY and DATABASE_URL=postgres://admin:S3cretPassw0rd99@db.internal:5432/app first.",
            &[],
        );
        let (key, body) = summary(&pane).unwrap();
        record(&dir, "w", &key, &body).unwrap();
        let out = render("staging AWS", &lookup(&dir, "staging AWS", Some("w"), 10).unwrap(), |_| "workspace".into());
        std::fs::remove_dir_all(dir).unwrap();
        assert!(out.contains("staging") && !out.contains("wJalrXUtnFEMI") && !out.contains("S3cretPassw0rd99"), "{out}");
    }

    /// A pane idle long enough to have its body on disk is summarised from that body, as a hot one is: the whole answer and its files.
    #[test]
    fn a_cold_pane_is_summarised_from_its_body_on_disk() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let answer = format!("{} TAILWORD", "word ".repeat(250));
        let hot = pane_with("change the parser", &answer, &["src/parser.rs", "src/lexer.rs"]);
        let expected = summary(&hot).unwrap();
        let workspace = mighty_core::model::Workspace {
            id: Some("w".into()),
            name: Some("w".into()),
            path: Some(dir.join("w").to_string_lossy().into_owned()),
            created_at: Some("2026-12-01T00:00:00Z".into()),
            ..Default::default()
        };
        let initial = mighty_core::model::AppSnapshot {
            workspaces: Some(vec![workspace]),
            sessions: Some(vec![std::sync::Arc::new(RunSession { created_at: Some("2026-12-01T00:00:00Z".into()), ..hot.clone() })]),
            ..Default::default()
        };
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(mighty_core::store::STATE_FILE), initial.to_json()).unwrap();
        let mut store = mighty_core::store::Store::new(dir.clone(), None, true);
        let loaded = store.load(&mighty_core::locale::Locale::new("en")).unwrap();
        store.save(&loaded).unwrap();
        let cold = hot.evicted_to_disk();
        assert_ne!(summary(&cold), Some(expected.clone()), "the digest alone loses the files and the end of the answer");
        assert_eq!(summary(&warmed(&dir, &cold)), Some(expected));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
