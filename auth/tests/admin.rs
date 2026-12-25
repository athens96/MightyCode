use mighty_code_auth::admin::{Admin, Service};
use mighty_code_auth::store::{random, Refusal, Store};
use mighty_code_auth::{Error, Result};
use rusqlite::params;
use serde_json::json;

fn member(db: &Store, email: &str, sub: &str, status: &str) -> Result<String> {
    let id = random(32);
    db.db.execute(
        "INSERT INTO accounts VALUES(?,?,?,'',0)",
        params![id, random(32), random(32)],
    )?;
    db.db.execute(
        "INSERT INTO members(account,email,sub,status) VALUES(?,?,?,?)",
        params![id, email, sub, status],
    )?;
    Ok(id)
}
fn admin(db: &Store) -> Admin {
    Admin::new(
        db,
        ["Owner@example.test".into()],
        Service {
            started: db.now(),
            release_file: None,
            backups: None,
        },
    )
    .unwrap()
}

#[test]
fn operator_is_bound_to_a_verified_subject_even_after_address_reassignment() -> Result<()> {
    let db = Store::open(":memory:")?;
    let owner = member(&db, "owner@example.test", "first", "active")?;
    let operator = admin(&db);
    assert!(operator.is_admin(&db, &owner)?);
    let other = member(&db, "owner@example.test", "second", "active")?;
    assert!(!operator.claim(&db, "owner@example.test", "second")?);
    assert!(!operator.is_admin(&db, &other)?);
    let list = operator.accounts(&db)?;
    for row in list["accounts"].as_array().unwrap() {
        assert_eq!(row["admin"], row["id"] == owner);
    }
    let restarted = admin(&db);
    assert!(restarted.is_admin(&db, &owner)?);
    assert!(!restarted.is_admin(&db, &other)?);
    let removed = Admin::new(
        &db,
        [],
        Service {
            started: db.now(),
            release_file: None,
            backups: None,
        },
    )?;
    assert!(!removed.is_admin(&db, &owner)?);
    for action in ["block", "delete", "signout"] {
        assert_eq!(
            operator.act(&db, json!({"id":owner,"action":action,"confirm":true})),
            Err(Error::Status(409))
        );
    }
    Ok(())
}
#[test]
fn changes_require_named_fields_and_refuse_positional_arrays() -> Result<()> {
    let db = Store::open(":memory:")?;
    let operator = admin(&db);
    let id = member(&db, "one@example.test", "s", "pending")?;
    assert_eq!(
        operator.act(&db, json!([id, "delete", true])),
        Err(Error::Status(400))
    );
    assert_eq!(
        operator.set_signup(&db, json!(["open"])),
        Err(Error::Status(400))
    );
    assert_eq!(db.status(&id)?, "pending");
    assert_eq!(db.signup()?, "approval");
    Ok(())
}

#[test]
fn account_actions_require_confirmation_and_revoke_sessions_and_devices() -> Result<()> {
    let db = Store::open(":memory:")?;
    let operator = admin(&db);
    let id = member(&db, "one@example.test", "s", "pending")?;
    let pair = db.start(&id)?;
    let action = |op: &str| operator.act(&db, json!({"id":id,"action":op}));
    assert_eq!(operator.accounts(&db)?["accounts"][0]["status"], "pending");
    assert_eq!(action("delete"), Err(Error::Status(400)));
    action("approve")?;
    assert_eq!(db.status(&id)?, "active");
    db.db.execute(
        "INSERT INTO devices VALUES(?,?,'one','key',10,NULL)",
        params![id, random(32)],
    )?;
    db.db.execute(
        "INSERT INTO linking(codeHash,attempt,serverId,name,platform,publicKey,secretHash,expires,account)
         VALUES('code','attempt','id','machine','linux','key','secret',4000000000,?)",
        [&id],
    )?;
    action("block")?;
    let waiting: i64 = db
        .db
        .query_row("SELECT COUNT(*) FROM linking", [], |r| r.get(0))?;
    assert_eq!(waiting, 0, "a computer it approved can no longer link");
    assert!(db.authenticate(&pair.access).is_err());
    assert!(db.start(&id).is_err());
    assert_eq!(operator.overview(&db)?["devices"], 0);
    action("approve")?;
    assert_eq!(db.status(&id)?, "blocked");
    action("unblock")?;
    let pair = db.start(&id)?;
    action("signout")?;
    assert!(db.rotate(&pair.refresh).is_err());
    operator.act(&db, json!({"id":id,"action":"delete","confirm":true}))?;
    assert_eq!(operator.accounts(&db)?, json!({"accounts":[]}));
    assert_eq!(action("delete"), Err(Error::Status(404)));
    Ok(())
}

#[test]
fn overview_keeps_legacy_field_and_summarizes_only_backup_metadata() -> Result<()> {
    let db = Store::open(":memory:")?;
    let folder = tempfile::tempdir().unwrap();
    let release = folder.path().join("version");
    let backups = folder.path().join("copies");
    std::fs::create_dir(&backups).unwrap();
    std::fs::write(&release, "abc123\n").unwrap();
    std::fs::write(backups.join("snapshot.sqlite"), b"test").unwrap();
    std::fs::write(backups.join(".partial"), b"test").unwrap();
    let op = Admin::new(
        &db,
        [],
        Service {
            started: db.now() - 60,
            release_file: Some(release.clone()),
            backups: Some(backups),
        },
    )?;
    db.refuse(Refusal::Denied)?;
    let report = op.overview(&db)?;
    assert_eq!(report["backup"]["count"], 1);
    assert_eq!(report["events"]["denied"], 1);
    assert_eq!(report["node"], report["runtime"]);
    assert!(report["runtime"].as_str().unwrap().starts_with("Rust"));
    assert_eq!(report["release"], "abc123");
    std::fs::write(&release, "invalid release").unwrap();
    assert_eq!(op.overview(&db)?["release"], serde_json::Value::Null);
    for mode in ["open", "approval", "closed"] {
        op.set_signup(&db, json!({"mode":mode}))?;
        assert_eq!(op.overview(&db)?["signup"], mode);
    }
    assert_eq!(
        op.set_signup(&db, json!({"mode":"any"})),
        Err(Error::Status(400))
    );
    Ok(())
}

#[test]
fn backup_health_reports_only_a_state_and_reads_the_folder_once_a_minute() -> Result<()> {
    let db = Store::open(":memory:")?;
    let folder = tempfile::tempdir().unwrap();
    let service = |backups| Service {
        started: 0,
        release_file: None,
        backups,
    };
    let now = db.now();
    let hour = 3600;
    assert_eq!(Admin::new(&db, [], service(None))?.backup(now), "none");
    let missing = folder.path().join("missing");
    assert_eq!(
        Admin::new(&db, [], service(Some(missing)))?.backup(now),
        "none"
    );
    let op = Admin::new(&db, [], service(Some(folder.path().to_owned())))?;
    assert_eq!(op.backup(now), "none");
    let copy = |name: &str, age: i64| {
        let file = std::fs::File::create(folder.path().join(name)).unwrap();
        let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs((now - age) as u64);
        file.set_modified(at).unwrap();
    };
    copy(".partial", 0);
    copy("old.sqlite", 40 * hour);
    assert_eq!(op.backup(now + 59), "none"); // still the answer of a minute ago
    assert_eq!(op.backup(now + 60), "late");
    copy("new.sqlite", hour);
    assert_eq!(op.backup(now + 120), "ok"); // the newest one counts
    assert_eq!(op.backup(now + 25 * hour), "ok");
    assert_eq!(op.backup(now + 25 * hour + 60), "late");
    // A clock set back must not keep an old answer.
    assert_eq!(op.backup(now), "ok");
    Ok(())
}
