//! Older local transcript pages. Only a live pane can request its own earlier blocks.
//! Rows link to their immediate successor, so a reset or missing chunk cannot splice unrelated history.
use crate::host::{Host, Registry};
use crate::methods::text;
use mighty_core::{Wire, json::JsonOut, model::LogEntry};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, mpsc};

const PAGE: usize = 64;
const MAX_ROW: usize = 1024 * 1024;
const MAX_BYTES: usize = 64 * 1024 * 1024;
const FILE: &str = "older-log.sqlite";
enum Work {
    Append(PathBuf, String, String, Box<LogEntry>),
    Forget(PathBuf, String),
}
static QUEUE: LazyLock<mpsc::SyncSender<Work>> = LazyLock::new(|| {
    let (tx, rx) = mpsc::sync_channel(64);
    std::thread::spawn(move || {
        for work in rx {
            match work {
                Work::Append(dir, pane, next, entry) => {
                    let _ = insert(&dir, &pane, &next, &entry);
                }
                Work::Forget(dir, pane) => {
                    if dir.join(FILE).is_file()
                        && let Ok(db) = database(&dir)
                    {
                        let _ = db.execute("DELETE FROM blocks WHERE pane=?1", [pane]);
                    }
                }
            }
        }
    });
    tx
});

pub fn append(host: &Host, pane: String, next: String, entry: LogEntry) {
    if QUEUE.try_send(Work::Append(host.data_dir.clone(), pane, next, Box::new(entry))).is_err() {
        host.log.line("Older log queue full, skipped one block");
    }
}
pub fn forget(host: &Host, pane: &str) {
    if host.writes() {
        let action = Work::Forget(host.data_dir.clone(), pane.to_owned());
        if let Err(mpsc::TrySendError::Full(action)) = QUEUE.try_send(action) {
            tauri::async_runtime::spawn_blocking(move || {
                let _ = QUEUE.send(action);
            });
        }
    }
}
pub fn sweep(dir: &Path, live: &std::collections::HashSet<String>) -> rusqlite::Result<()> {
    if !dir.join(FILE).is_file() {
        return Ok(());
    }
    let db = database(dir)?;
    let mut statement = db.prepare("SELECT DISTINCT pane FROM blocks")?;
    let panes = statement.query_map([], |row| row.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    for pane in panes {
        if !live.contains(&pane) {
            db.execute("DELETE FROM blocks WHERE pane=?1", [pane])?;
        }
    }
    Ok(())
}

fn database(dir: &Path) -> rusqlite::Result<Connection> {
    let db = Connection::open(dir.join(FILE))?;
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS blocks(pane TEXT, next TEXT, id TEXT, body TEXT, bytes INTEGER, PRIMARY KEY(pane,next));
        CREATE INDEX IF NOT EXISTS by_entry ON blocks(pane,id);
        CREATE TABLE IF NOT EXISTS total(bytes INTEGER,n INTEGER);
        INSERT INTO total SELECT 0,0 WHERE NOT EXISTS (SELECT 1 FROM total);
        CREATE TRIGGER IF NOT EXISTS inserted AFTER INSERT ON blocks BEGIN UPDATE total SET bytes=bytes+new.bytes,n=n+1; END;
        CREATE TRIGGER IF NOT EXISTS removed AFTER DELETE ON blocks BEGIN UPDATE total SET bytes=bytes-old.bytes,n=n-1; END;
        PRAGMA recursive_triggers=ON;",
    )?;
    Ok(db)
}
fn insert(dir: &Path, pane: &str, next: &str, entry: &LogEntry) -> rusqlite::Result<()> {
    let mut out = JsonOut::new();
    entry.write(&mut out);
    let body = out.finish();
    if body.len() > MAX_ROW || entry.id().is_empty() || next.is_empty() || entry.id() == next {
        return Ok(());
    }
    let mut db = database(dir)?;
    let tx = db.transaction()?;
    tx.execute("INSERT OR REPLACE INTO blocks VALUES(?1,?2,?3,?4,?5)", params![pane, next, entry.id(), body, body.len()])?;
    while tx.query_row("SELECT bytes>?1 OR n>10000 FROM total", [MAX_BYTES], |row| row.get::<_, bool>(0))? {
        if tx.execute("DELETE FROM blocks WHERE rowid=(SELECT min(rowid) FROM blocks)", [])? == 0 {
            break;
        }
    }
    tx.commit()
}
fn page(dir: &Path, pane: &str, before: &str) -> rusqlite::Result<Value> {
    if !dir.join(FILE).is_file() {
        return Ok(json!([]));
    }
    let db = Connection::open_with_flags(dir.join(FILE), rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut query = db.prepare("SELECT body FROM blocks WHERE pane=?1 AND next=?2")?;
    let mut next = before.to_owned();
    let mut rows = Vec::new();
    let mut size = 0;
    let mut seen = std::collections::HashSet::new();
    while rows.len() < PAGE && size < MAX_ROW && seen.insert(next.clone()) {
        let Some(body) = query.query_row(params![pane, next], |row| row.get::<_, String>(0)).optional()? else { break };
        let Ok(value) = serde_json::from_str(&body) else { break };
        let Ok(entry) = LogEntry::read(&value) else { break };
        next = entry.id().to_owned();
        let mut out = JsonOut::page();
        entry.write(&mut out);
        let text = out.finish();
        size += text.len();
        if let Ok(row) = serde_json::from_str::<Value>(&text) {
            rows.push(row);
        }
    }
    rows.reverse();
    Ok(Value::Array(rows))
}
pub fn output(dir: &Path, pane: &str, entry: &str) -> Option<String> {
    let db = Connection::open_with_flags(dir.join(FILE), rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    let body: String = db.query_row("SELECT body FROM blocks WHERE pane=?1 AND id=?2", params![pane, entry], |row| row.get(0)).ok()?;
    LogEntry::read(&serde_json::from_str(&body).ok()?).ok()?.activity?.output
}
pub fn register(methods: &mut Registry) {
    methods.add("olderLogPage", |host: Arc<Host>, args| async move {
        let (Some(id), Some(before)) = (text(&args, "paneId"), text(&args, "before")) else {
            return Ok(json!([]));
        };
        if host.view().snapshot.session(id).is_none() {
            return Ok(json!([]));
        }
        let (dir, id, before) = (host.data_dir.clone(), id.to_owned(), before.to_owned());
        tauri::async_runtime::spawn_blocking(move || page(&dir, &id, &before)).await.map_err(|e| e.to_string())?.map_err(|e| e.to_string())
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pages_follow_the_panes_own_anchor() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir_all(&dir).unwrap();
        for i in 0..65 {
            insert(&dir, "p", &(i + 1).to_string(), &LogEntry::new(i.to_string(), "assistant", "text".into(), "t".into(), None)).unwrap();
        }
        let rows = page(&dir, "p", "65").unwrap();
        assert_eq!(rows[0]["id"], "1");
        assert_eq!(rows[63]["id"], "64");
        assert_eq!(page(&dir, "p", "1").unwrap()[0]["id"], "0");
        assert_eq!(page(&dir, "other", "65").unwrap(), json!([]));
        sweep(&dir, &Default::default()).unwrap();
        assert_eq!(page(&dir, "p", "65").unwrap(), json!([]));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
