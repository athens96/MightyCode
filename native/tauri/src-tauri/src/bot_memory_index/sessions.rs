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

fn clean(text: &str, limit: usize) -> String {
    let normalized = outside::clean(text);
    let (text, _) = mighty_core::shared_memory::sanitize_secrets(&normalized);
    sanitize_secrets_in_words(&text).0.chars().take(limit).collect()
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

pub fn capture(host: &Host, pane: &std::sync::Arc<RunSession>) {
    if !host.writes() || host.smoke.is_some() {
        return;
    }
    let pane = pane.clone();
    let dir = host.data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || {
        if !enabled(&dir) {
            return;
        }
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
}
