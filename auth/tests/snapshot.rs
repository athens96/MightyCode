use mighty_code_auth::store::{random, Store};
use rusqlite::{params, Connection};
use std::{fs, path::Path, process::Command};
use tempfile::tempdir;

const CLI: &str = env!("CARGO_BIN_EXE_mighty-code-backup");

fn run(action: &str, source: &Path, destination: &Path) -> bool {
    Command::new(CLI)
        .arg(action)
        .arg(source)
        .arg(destination)
        .output()
        .unwrap()
        .status
        .success()
}

fn count(db: &Connection, sql: &str) -> i64 {
    db.query_row(sql, [], |row| row.get(0)).unwrap()
}

#[test]
fn offline_restore_preserves_the_link_and_revokes_the_snapshot_credentials() {
    let root = tempdir().unwrap();
    let live = root.path().join("live.sqlite");
    let saved = root.path().join("before.sqlite");
    let restored = root.path().join("다시 시작.sqlite");
    let store = Store::open(&live).unwrap();
    let owner = random(32);
    store
        .db
        .execute(
            "INSERT INTO accounts VALUES(?1,'recovery','passkey','key',0)",
            [&owner],
        )
        .unwrap();
    store
        .db
        .execute(
            "INSERT INTO hosts VALUES('computer',?1,'호스트','darwin','pub','hash',1000)",
            [&owner],
        )
        .unwrap();
    store
        .db
        .execute(
            "INSERT INTO devices VALUES(?1,'browser','브라우저','pub',1000,NULL)",
            [&owner],
        )
        .unwrap();
    store
        .db
        .execute(
            "INSERT INTO devices VALUES(?1,'old','구형','pub',500,123)",
            [&owner],
        )
        .unwrap();
    store.db.execute("INSERT INTO linking (codeHash,attempt,serverId,name,platform,publicKey,secretHash,expires) VALUES ('code','pending','new','새 기기','darwin','pub','sec',9999999999)",[]).unwrap();
    let tokens = store.start(&owner).unwrap();
    let session = store.authenticate(&tokens.access).unwrap();
    assert!(root.path().join("live.sqlite-wal").is_file());
    assert!(run("backup", &live, &saved));
    let before = fs::read(&saved).unwrap();
    assert!(run("restore", &saved, &restored));
    assert_eq!(fs::read(&saved).unwrap(), before);
    #[cfg(unix)]
    for path in [&saved, &restored] {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    assert!(store.authenticate(&tokens.access).is_ok());
    assert_eq!(count(&store.db, "SELECT count(*) FROM linking"), 1);
    let copy = Store::open(&restored).unwrap();
    assert!(copy.authenticate(&tokens.access).is_err());
    assert!(copy
        .db
        .prepare("SELECT 1 FROM sessions WHERE family=?1 AND account=?2 AND revoked IS NOT NULL")
        .unwrap()
        .exists(params![session.family, owner])
        .unwrap());
    assert_eq!(
        count(
            &copy.db,
            "SELECT count(*) FROM hosts WHERE serverId='computer'"
        ),
        1
    );
    assert_eq!(
        count(
            &copy.db,
            "SELECT count(*) FROM devices WHERE revoked IS NOT NULL"
        ),
        2
    );
    assert_eq!(
        count(&copy.db, "SELECT revoked FROM devices WHERE id='old'"),
        123
    );
    assert_eq!(count(&copy.db, "SELECT count(*) FROM linking"), 0);
    assert!(!run("restore", &saved, &live));
    assert!(store.authenticate(&tokens.access).is_ok());
}

#[test]
fn refuses_preexisting_files_and_journals() {
    let root = tempdir().unwrap();
    let live = root.path().join("live.sqlite");
    let _store = Store::open(&live).unwrap();
    for (index, suffix) in ["", "-wal", "-shm", "-journal"].iter().enumerate() {
        let target = root.path().join(format!("{index}.sqlite"));
        let existing = root.path().join(format!("{index}.sqlite{suffix}"));
        fs::write(&existing, b"saved").unwrap();
        assert!(!run("backup", &live, &target));
        assert!(!run("restore", &live, &target));
        assert_eq!(fs::read(&existing).unwrap(), b"saved");
        if !suffix.is_empty() {
            assert!(!target.exists())
        }
    }
    #[cfg(unix)]
    {
        let target = root.path().join("dangling");
        std::os::unix::fs::symlink("missing", &target).unwrap();
        assert!(!run("backup", &live, &target));
        assert!(target.is_symlink());
    }
}

#[test]
fn missing_wrong_or_inconsistent_database_does_not_publish_a_copy() {
    let root = tempdir().unwrap();
    let source = root.path().join("source");
    let output = root.path().join("output");
    assert!(!run("restore", &source, &output));
    assert!(!source.exists());
    let db = Store::open(&source).unwrap();
    db.db
        .execute_batch(
            "PRAGMA foreign_keys=OFF;
        INSERT INTO devices VALUES('missing','dev','browser','pub',1000,NULL);",
        )
        .unwrap();
    assert!(!run("backup", &source, &output));
    db.db
        .execute_batch("DELETE FROM devices; DROP TABLE audit;")
        .unwrap();
    assert!(!run("backup", &source, &output));
    assert!(!run("restore", &source, &output));
    drop(db);
    assert!(!output.exists());
    let remaining: Vec<_> = root
        .path()
        .read_dir()
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(remaining, vec![source]);
}

#[test]
fn concurrent_backups_publish_one_complete_copy() {
    use std::{sync::Barrier, thread};

    let root = tempdir().unwrap();
    let source = root.path().join("source.sqlite");
    let saved = root.path().join("shared.sqlite");
    let store = Store::open(&source).unwrap();
    store
        .db
        .execute("INSERT INTO accounts VALUES('owner','a','b','c',0)", [])
        .unwrap();
    let start = Barrier::new(2);
    thread::scope(|scope| {
        let attempt = || {
            start.wait();
            run("backup", &source, &saved)
        };
        let first = scope.spawn(attempt);
        let second = scope.spawn(attempt);
        assert_ne!(first.join().unwrap(), second.join().unwrap());
    });
    let db = Connection::open(&saved).unwrap();
    assert_eq!(
        count(&db, "SELECT COUNT(*) FROM accounts WHERE id='owner'"),
        1
    );
    assert!(root.path().read_dir().unwrap().all(|entry| !entry
        .unwrap()
        .file_name()
        .to_string_lossy()
        .contains(".mighty-snapshot-")));
}

#[test]
fn preflight_needs_no_database_and_failure_omits_sensitive_paths() {
    let root = tempdir().unwrap();
    let invoke = |args: &[&str]| {
        Command::new(CLI)
            .current_dir(root.path())
            .args(args)
            .output()
            .unwrap()
    };
    let version = invoke(&["--version"]);
    assert!(version.status.success());
    assert_eq!(
        String::from_utf8(version.stdout).unwrap().trim(),
        concat!("mighty-code-backup ", env!("CARGO_PKG_VERSION"))
    );
    let failure = invoke(&["restore", "private-account-name", "private-destination"]);
    assert!(!failure.status.success());
    assert!(failure.stdout.is_empty());
    assert!(!String::from_utf8(failure.stderr)
        .unwrap()
        .contains("private-"));
    assert_eq!(root.path().read_dir().unwrap().count(), 0);
}
