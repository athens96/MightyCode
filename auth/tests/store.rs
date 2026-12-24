use mighty_code_auth::store::{
    digest, random, Refusal, Store, ACCESS_LIFE, CERTIFICATE_LIFE, DAY, REFRESH_GRACE, SESSION_LIFE,
};
use mighty_code_auth::{Error, Result};
use rusqlite::{params, Connection};
use std::sync::{
    atomic::{AtomicI64, Ordering},
    Arc,
};

fn fixture() -> (Store, Arc<AtomicI64>, String) {
    let time = Arc::new(AtomicI64::new(1_700_000_000));
    let clock = time.clone();
    let store = Store::with_clock(":memory:", move || clock.load(Ordering::SeqCst)).unwrap();
    let account = random(32);
    store
        .db
        .execute("INSERT INTO accounts VALUES(?,'r','p','k',0)", [&account])
        .unwrap();
    (store, time, account)
}

#[test]
fn migration_keeps_legacy_hosts_and_pending_codes_after_reopening() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("account.sqlite");
    let db = Connection::open(&file)?;
    db.execute_batch("CREATE TABLE accounts(id TEXT PRIMARY KEY,recovery TEXT,passkey TEXT,publicKey TEXT,counter INTEGER);
      CREATE TABLE hosts(serverId TEXT PRIMARY KEY,account TEXT,name TEXT,platform TEXT,publicKey TEXT,secretHash TEXT,lastSeen INTEGER);
      CREATE TABLE linking(codeHash TEXT PRIMARY KEY,attempt TEXT,serverId TEXT,name TEXT,platform TEXT,publicKey TEXT,secretHash TEXT,expires INTEGER,account TEXT);
      INSERT INTO accounts VALUES('a','r','p','k',0);
      INSERT INTO hosts VALUES('m','a','내 컴퓨터','darwin','k','s',100);
      INSERT INTO linking VALUES('x','t','m','내 컴퓨터','darwin','k','s',200,'a');")?;
    drop(db);
    for _ in 0..2 {
        let store = Store::open(&file)?;
        let row:(String,String,Option<String>,Option<String>)=store.db.query_row(
            "SELECT h.name,l.attempt,l.client,l.ticket FROM hosts h JOIN linking l ON h.serverId=l.serverId",[],
            |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)))?;
        assert_eq!(row, ("내 컴퓨터".into(), "t".into(), None, None));
        assert_eq!(store.status("a")?, "active");
        assert_eq!(store.signup()?, "approval");
        let tables: i64 = store.db.query_row(
            "SELECT count(*) FROM sqlite_schema WHERE type='table' AND name NOT LIKE 'sqlite_%'",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(tables, 11);
        let linked: bool = store.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('hosts') WHERE name='account' AND pk>0)",
            [],
            |r| r.get(0),
        )?;
        assert!(linked);
    }
    Ok(())
}

#[test]
fn earlier_session_format_is_read_and_rotated_in_place() -> Result<()> {
    let (db, _, id) = fixture();
    let family = random(32);
    let previous = random(32);
    let access = random(32);
    let time = db.now();
    db.db.execute(
        "INSERT INTO sessions(family,account,accessHash,accessEnd,refreshHash,expires,fresh)
                    VALUES(?,?,?,?,?,?,?)",
        params![
            family,
            id,
            digest(&access),
            time + 30,
            digest(&previous),
            time + 60,
            time
        ],
    )?;
    assert_eq!(db.authenticate(&access)?.account, id);
    let tokens = db.rotate(&previous)?;
    assert!(db.authenticate(&access).is_err());
    assert_eq!(db.authenticate(&tokens.access)?.family, family);
    let stored: String = db.db.query_row(
        "SELECT refreshHash FROM sessions WHERE family=?",
        [family],
        |r| r.get(0),
    )?;
    assert_eq!(stored, digest(tokens.refresh));
    Ok(())
}

#[test]
fn a_reloaded_page_keeps_its_session_only_for_a_moment() -> Result<()> {
    let (db, clock, id) = fixture();
    let replays = || {
        db.db.query_row(
            "SELECT count(*) FROM audit WHERE event='refresh-replay'",
            [],
            |r| r.get::<_, i64>(0),
        )
    };
    let first = db.start(&id)?;
    // The answer is lost, twice: the page still holds the token it sent.
    let lost = db.rotate(&first.refresh)?;
    clock.fetch_add(REFRESH_GRACE / 2, Ordering::SeqCst);
    let lost_again = db.rotate(&first.refresh)?;
    clock.fetch_add(REFRESH_GRACE - REFRESH_GRACE / 2, Ordering::SeqCst);
    let kept = db.rotate(&first.refresh)?;
    for old in [&first.access, &lost.access, &lost_again.access] {
        assert!(db.authenticate(old).is_err(), "one access token at a time");
    }
    assert_eq!(db.authenticate(&kept.access)?.account, id);
    assert_eq!(replays()?, 0);
    // Using it again did not make its time longer. A second later it is a replay, and the whole family ends.
    clock.fetch_add(1, Ordering::SeqCst);
    assert!(matches!(db.rotate(&first.refresh), Err(Error::Status(401))));
    assert!(db.authenticate(&kept.access).is_err());
    assert!(db.rotate(&kept.refresh).is_err());
    assert_eq!(replays()?, 1);
    Ok(())
}

#[test]
fn a_used_token_never_brings_back_an_ended_session() -> Result<()> {
    let (db, clock, id) = fixture();
    let ended = db.start(&id)?;
    let next = db.rotate(&ended.refresh)?;
    db.logout(&next.access, &next.refresh)?;
    assert!(db.rotate(&ended.refresh).is_err(), "signed out");
    let expired = db.start(&id)?;
    db.rotate(&expired.refresh)?;
    db.db.execute("UPDATE sessions SET expires=?", [db.now()])?;
    assert!(db.rotate(&expired.refresh).is_err(), "expired");
    // The grace never carries a session past its last sign-in's limit.
    let long = db.start(&id)?;
    db.rotate(&long.refresh)?;
    db.db
        .execute("UPDATE sessions SET fresh=fresh-?", [SESSION_LIFE])?;
    clock.fetch_add(1, Ordering::SeqCst);
    assert!(
        db.rotate(&long.refresh).is_err(),
        "past the last sign-in's limit"
    );
    Ok(())
}

#[test]
fn a_token_used_before_the_update_gets_no_second_use() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("account.sqlite");
    let store = Store::open(&file)?;
    store
        .db
        .execute("INSERT INTO accounts VALUES('a','r','p','k',0)", [])?;
    let first = store.start("a")?;
    let next = store.rotate(&first.refresh)?;
    // The table as the build before this one made it.
    store
        .db
        .execute_batch("ALTER TABLE consumed DROP COLUMN at;")?;
    drop(store);
    let store = Store::open(&file)?;
    assert!(store.authenticate(&next.access).is_ok());
    // That build, started again on this database, still writes its row.
    store.db.execute(
        "INSERT INTO consumed(hash,family) SELECT 'x',family FROM consumed",
        [],
    )?;
    assert!(store.rotate(&first.refresh).is_err());
    assert!(store.authenticate(&next.access).is_err());
    Ok(())
}

#[test]
fn reuse_revokes_only_the_affected_family_and_pruning_removes_its_consumed_tokens() -> Result<()> {
    let (db, clock, id) = fixture();
    let one = db.start(&id)?;
    let other = db.start(&id)?;
    let new = db.rotate(&one.refresh)?;
    clock.fetch_add(REFRESH_GRACE + 1, Ordering::SeqCst);
    assert!(matches!(db.rotate(&one.refresh), Err(Error::Status(401))));
    assert!(db.authenticate(&new.access).is_err());
    assert!(db.rotate(&new.refresh).is_err());
    assert_eq!(db.authenticate(&other.access)?.account, id);
    let count = || {
        db.db
            .query_row("SELECT count(*) FROM consumed", [], |r| r.get::<_, i64>(0))
    };
    db.prune()?;
    assert_eq!(count()?, 1);
    clock.fetch_add(CERTIFICATE_LIFE, Ordering::SeqCst);
    db.prune()?;
    assert_eq!(count()?, 0);
    let index: bool = db.db.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_index_list('consumed') WHERE name='consumed_family')",
        [],
        |r| r.get(0),
    )?;
    assert!(index);
    let plan: String = db.db.query_row(
        "EXPLAIN QUERY PLAN DELETE FROM consumed WHERE family=?",
        ["test"],
        |r| r.get("detail"),
    )?;
    assert!(plan.contains("consumed_family"));
    Ok(())
}

#[test]
fn stale_logout_terminates_the_newer_cookie_from_another_tab() -> Result<()> {
    let (db, _, id) = fixture();
    let old = db.start(&id)?;
    let new = db.rotate(&old.refresh)?;
    let family = db.family_of(&new.refresh)?.unwrap();
    db.logout(&old.access, &old.refresh)?;
    assert!(!db.alive(&family, &id)?);
    assert!(db.authenticate(&new.access).is_err());
    assert!(db.family_of(&new.refresh)?.is_none());
    Ok(())
}

#[test]
fn session_cannot_live_past_ninety_days_even_with_frequent_refresh() -> Result<()> {
    let (db, clock, id) = fixture();
    let start = db.now();
    let mut pair = db.start(&id)?;
    for delta in [25 * DAY, 50 * DAY, 75 * DAY, SESSION_LIFE - 1] {
        clock.store(start + delta, Ordering::SeqCst);
        pair = db.rotate(&pair.refresh)?;
    }
    assert_eq!(db.authenticate(&pair.access)?.expires, start + SESSION_LIFE);
    clock.fetch_add(1, Ordering::SeqCst);
    assert!(db.rotate(&pair.refresh).is_err());
    assert!(db.authenticate(&pair.access).is_err());
    Ok(())
}

#[test]
fn expired_access_and_revoked_device_are_rejected() -> Result<()> {
    let (db, clock, id) = fixture();
    let token = db.start(&id)?;
    let family = db.authenticate(&token.access)?.family;
    let device = random(32);
    db.db.execute(
        "INSERT INTO devices VALUES(?,?,'Browser','test',1,NULL)",
        params![id, device],
    )?;
    db.db.execute(
        "UPDATE sessions SET device=? WHERE family=?",
        params![device, family],
    )?;
    clock.fetch_add(ACCESS_LIFE, Ordering::SeqCst);
    assert!(db.authenticate(&token.access).is_err());
    let new = db.rotate(&token.refresh)?;
    assert_eq!(
        db.authenticate(&new.access)?.device.as_deref(),
        Some(device.as_str())
    );
    db.revoke(&id, &device)?;
    assert!(db.authenticate(&new.access).is_err());
    assert!(db.rotate(&new.refresh).is_err());
    Ok(())
}

#[test]
fn refusals_are_batched_and_include_unflushed_and_legacy_counts() -> Result<()> {
    let (db, clock, _) = fixture();
    db.log(None, "denied")?;
    let since = db.now() - DAY;
    for _ in 0..500 {
        db.refuse(Refusal::Denied)?;
    }
    for _ in 0..120 {
        db.refuse(Refusal::RateLimit)?;
    }
    assert_eq!(db.refusals(Refusal::Denied, since)?, 501);
    assert_eq!(db.refusals(Refusal::RateLimit, since)?, 120);
    db.flush_refusals()?;
    let writes: i64 = db
        .db
        .query_row("SELECT count(*) FROM refusals", [], |r| r.get(0))?;
    assert!(writes <= 3);
    assert_eq!(db.refusals(Refusal::Denied, since)?, 501);
    clock.fetch_add(31 * DAY, Ordering::SeqCst);
    db.prune()?;
    assert_eq!(db.refusals(Refusal::Denied, since)?, 0);
    Ok(())
}
