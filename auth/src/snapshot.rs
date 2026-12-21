//! SQLite online copies. The live service can keep writing to the WAL during backup.
//! A restore is always published at a new path, with active credentials invalidated.
use crate::store::random;
use rusqlite::{
    backup::{Backup, StepResult},
    Connection, OpenFlags,
};
use std::{
    error::Error,
    fs::{self, OpenOptions},
    io::{self, ErrorKind},
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Backup,
    Restore,
}

const SUFFIXES: [&str; 4] = ["", "-wal", "-shm", "-journal"];

fn database_files(path: &Path) -> impl Iterator<Item = PathBuf> + '_ {
    SUFFIXES.into_iter().map(move |suffix| {
        let mut name = path.as_os_str().to_owned();
        name.push(suffix);
        PathBuf::from(name)
    })
}

fn require_new(path: &Path) -> io::Result<()> {
    for file in database_files(path) {
        match fs::symlink_metadata(file) {
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(e),
            Ok(_) => {
                return Err(io::Error::new(
                    ErrorKind::AlreadyExists,
                    "existing file or journal",
                ))
            }
        }
    }
    Ok(())
}

struct Temporary(PathBuf);
impl Drop for Temporary {
    fn drop(&mut self) {
        for file in database_files(&self.0) {
            let _ = fs::remove_file(file);
        }
    }
}

pub fn snapshot(action: Action, source: &Path, destination: &Path) -> Result<(), Box<dyn Error>> {
    require_new(destination)?;
    if !fs::symlink_metadata(source)?.is_file() {
        return Err("expected an existing regular database file".into());
    }
    let db = Connection::open_with_flags(source, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let path = destination.with_file_name(format!(".mighty-snapshot-{}", random(24)));
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(&path)?;
    let temporary = Temporary(path);
    let mut copy = Connection::open_with_flags(&temporary.0, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    {
        let job = Backup::new(&db, &mut copy)?;
        let started = Instant::now();
        loop {
            match job.step(256)? {
                StepResult::Done => break,
                StepResult::Busy | StepResult::Locked => thread::sleep(Duration::from_millis(50)),
                StepResult::More => thread::yield_now(),
                _ => return Err("unexpected backup state".into()),
            }
            if started.elapsed() > Duration::from_secs(60) {
                return Err("online backup timed out".into());
            }
        }
    }
    // Only the main file is published. Restore transactions must not depend on a WAL.
    copy.execute_batch("PRAGMA journal_mode=DELETE; PRAGMA trusted_schema=OFF;")?;
    if action == Action::Restore {
        // Keep the revoked identifiers so connected computers also learn of the revocations.
        copy.execute_batch(
            "PRAGMA secure_delete=ON;
            BEGIN IMMEDIATE;
            UPDATE sessions SET revoked=unixepoch() WHERE revoked IS NULL;
            UPDATE devices SET revoked=unixepoch() WHERE revoked IS NULL;
            DELETE FROM linking;
            COMMIT;",
        )?;
    }
    if copy.query_row("PRAGMA integrity_check", [], |row| row.get::<_, String>(0))? != "ok"
        || copy.prepare("PRAGMA foreign_key_check")?.exists([])?
    {
        return Err("failed SQLite integrity check".into());
    }
    // The shared schema predates Google accounts and must work for a pre-upgrade backup.
    for table in [
        "accounts", "hosts", "devices", "sessions", "linking", "consumed", "audit",
    ] {
        copy.prepare(&format!("SELECT 1 FROM {table} LIMIT 1"))?
            .exists([])?;
    }
    copy.close().map_err(|(_, e)| e)?;
    file.sync_all()?;
    require_new(destination)?;
    // Unlike rename, a hard link never replaces the destination, even across a race.
    fs::hard_link(&temporary.0, destination)?;
    // The VM can stop the running service as soon as this command returns.
    // Persist the published name as well as the contents before acknowledging success.
    #[cfg(target_os = "linux")]
    {
        let dir = destination
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        fs::File::open(dir)?.sync_all()?;
    }
    Ok(())
}
