//! Single-writer SQLite state, including databases created by the earlier service.
use crate::{Error, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use rand::{rngs::OsRng, RngCore};
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use sha2::{Digest, Sha256};
use std::{
    cell::Cell,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

pub const MINUTE: i64 = 60;
pub const DAY: i64 = 86400;
pub const ACCESS_LIFE: i64 = 15 * MINUTE;
pub const REFRESH_LIFE: i64 = 30 * DAY;
/// How long a refresh token still works after its first use, for a page that never got the answer (MC-537).
pub const REFRESH_GRACE: i64 = 10;
pub const SESSION_LIFE: i64 = 90 * DAY;
pub const CERTIFICATE_LIFE: i64 = DAY / 2;

pub fn unix_time() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

pub fn random(bytes: usize) -> String {
    let mut data = vec![0; bytes];
    OsRng.fill_bytes(&mut data);
    URL_SAFE_NO_PAD.encode(data)
}
pub fn digest(data: impl AsRef<[u8]>) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(data))
}
pub fn valid_id(s: &str) -> bool {
    s.len() == 43
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
pub fn valid_server_id(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub struct Tokens {
    pub access: String,
    pub refresh: String,
}

pub struct Session {
    pub account: String,
    pub family: String,
    pub device: Option<String>,
    pub fresh: i64,
    pub expires: i64,
}

pub struct Store {
    pub db: Connection,
    clock: Box<dyn Fn() -> i64 + Send + Sync>,
    refused: Cell<[i64; 2]>,
    flushed: Cell<i64>,
}

#[derive(Clone, Copy)]
pub enum Refusal {
    Denied,
    RateLimit,
}

impl Refusal {
    const ALL: [Self; 2] = [Self::Denied, Self::RateLimit];
    fn name(self) -> &'static str {
        match self {
            Self::Denied => "denied",
            Self::RateLimit => "rate-limit",
        }
    }
}

fn schema(db: &Connection) -> Result<()> {
    db.execute_batch(include_str!("schema.sql"))?;
    let tx = Transaction::new_unchecked(db, TransactionBehavior::Immediate)?;
    let hosts = include_str!("hosts.sql");
    tx.execute_batch(hosts)?;
    // Pre-0.8.9 installations keyed a computer by serverId alone.
    let scoped: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('hosts') WHERE name='account' AND pk>0)",
        [],
        |row| row.get(0),
    )?;
    if !scoped {
        tx.execute_batch("ALTER TABLE hosts RENAME TO hosts_legacy;")?;
        tx.execute_batch(hosts)?;
        tx.execute_batch(
            "INSERT INTO hosts(serverId,account,name,platform,publicKey,secretHash,lastSeen)
            SELECT serverId,account,name,platform,publicKey,secretHash,lastSeen FROM hosts_legacy;
            DROP TABLE hosts_legacy;",
        )?;
    }
    // Nullable columns only: the build before them still writes these tables (rollback).
    for (table, column, sql) in [
        (
            "linking",
            "client",
            "ALTER TABLE linking ADD COLUMN client TEXT",
        ),
        (
            "linking",
            "ticket",
            "ALTER TABLE linking ADD COLUMN ticket TEXT",
        ),
        (
            "consumed",
            "at",
            "ALTER TABLE consumed ADD COLUMN at INTEGER",
        ),
    ] {
        let present: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info(?) WHERE name=?)",
            [table, column],
            |row| row.get(0),
        )?;
        if !present {
            tx.execute(sql, [])?;
        }
    }
    tx.execute_batch("CREATE UNIQUE INDEX IF NOT EXISTS linking_ticket ON linking(ticket);")?;
    tx.commit()?;
    Ok(())
}

impl Store {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        Self::with_clock(path, unix_time)
    }
    pub fn with_clock(
        path: impl AsRef<Path>,
        clock: impl Fn() -> i64 + Send + Sync + 'static,
    ) -> Result<Self> {
        let db = Connection::open(path)?;
        schema(&db)?;
        Ok(Self {
            db,
            clock: Box::new(clock),
            refused: Cell::new([0, 0]),
            flushed: Cell::new(0),
        })
    }
    pub fn now(&self) -> i64 {
        (self.clock)()
    }
    pub fn transaction<T>(&self, f: impl FnOnce() -> Result<T>) -> Result<T> {
        let tx = Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
        let value = f()?;
        tx.commit()?;
        Ok(value)
    }
    pub fn log(&self, account: Option<&str>, event: &str) -> Result<()> {
        self.db.execute(
            "INSERT INTO audit VALUES(?,?,?)",
            params![account, event, self.now()],
        )?;
        Ok(())
    }
    pub fn status(&self, account: &str) -> Result<String> {
        let status: Option<String> = self
            .db
            .query_row(
                "SELECT status FROM members WHERE account=?",
                [account],
                |r| r.get(0),
            )
            .optional()?;
        Ok(status.unwrap_or_else(|| "active".to_owned()))
    }
    pub fn signup(&self) -> Result<String> {
        let mode: Option<String> = self
            .db
            .query_row("SELECT value FROM settings WHERE key='signup'", [], |r| {
                r.get(0)
            })
            .optional()?;
        Ok(mode
            .filter(|s| matches!(s.as_str(), "open" | "closed" | "approval"))
            .unwrap_or_else(|| "approval".to_owned()))
    }
    pub fn start(&self, account: &str) -> Result<Tokens> {
        if self.db.is_autocommit() {
            return self.transaction(|| self.issue(account));
        }
        self.issue(account)
    }
    fn issue(&self, account: &str) -> Result<Tokens> {
        if self.status(account)? == "blocked" {
            return Err(Error::Status(403));
        }
        let now = self.now();
        self.db.execute(
            "INSERT INTO members(account,status,seen) VALUES(?,'active',?)
                         ON CONFLICT(account) DO UPDATE SET seen=excluded.seen",
            params![account, now],
        )?;
        let pair = Tokens {
            access: random(32),
            refresh: random(32),
        };
        self.db.execute(
            "INSERT INTO sessions(family,account,accessHash,accessEnd,refreshHash,expires,fresh)
                         VALUES(?,?,?,?,?,?,?)",
            params![
                random(32),
                account,
                digest(&pair.access),
                now + ACCESS_LIFE,
                digest(&pair.refresh),
                now + REFRESH_LIFE,
                now
            ],
        )?;
        self.log(Some(account), "sign-in")?;
        Ok(pair)
    }
    pub fn authenticate(&self, token: &str) -> Result<Session> {
        let now = self.now();
        self.db
            .query_row("SELECT account,family,device,fresh,expires FROM sessions WHERE accessHash=? AND accessEnd>? AND expires>? AND revoked IS NULL", params![digest(token), now, now], |r| {
                Ok(Session {
                    account: r.get(0)?,
                    family: r.get(1)?,
                    device: r.get(2)?,
                    fresh: r.get(3)?,
                    expires: r.get(4)?,
                })
            })
            .optional()?
            .ok_or(Error::Status(401))
    }
}
impl Store {
    pub fn family_of(&self, refresh: &str) -> Result<Option<String>> {
        if refresh.is_empty() {
            return Ok(None);
        }
        Ok(self
            .db
            .query_row(
                "SELECT family FROM sessions WHERE refreshHash=? AND revoked IS NULL",
                [digest(refresh)],
                |r| r.get(0),
            )
            .optional()?)
    }
    pub fn alive(&self, family: &str, account: &str) -> Result<bool> {
        Ok(self.db.query_row("SELECT EXISTS(SELECT 1 FROM sessions WHERE family=? AND account=? AND revoked IS NULL AND expires>?)", params![family, account, self.now()], |r| r.get(0))?)
    }
    pub fn end(&self, family: &str) -> Result<()> {
        self.db.execute(
            "UPDATE sessions SET revoked=? WHERE family=? AND revoked IS NULL",
            params![self.now(), family],
        )?;
        Ok(())
    }
    pub fn logout(&self, access: &str, refresh: &str) -> Result<()> {
        // A different tab may have rotated the refresh cookie since logout was sent.
        self.db.execute(
            "UPDATE sessions SET revoked=?1 WHERE revoked IS NULL AND
          (accessHash=?2 OR refreshHash=?3 OR family=(SELECT family FROM consumed WHERE hash=?3))",
            params![self.now(), digest(access), digest(refresh)],
        )?;
        Ok(())
    }
    pub fn revoke(&self, account: &str, device: &str) -> Result<()> {
        self.transaction(|| {
            let now = self.now();
            self.db.execute(
                "UPDATE devices SET revoked=? WHERE account=? AND id=? AND revoked IS NULL",
                params![now, account, device],
            )?;
            self.db.execute(
                "UPDATE sessions SET revoked=? WHERE account=? AND device=? AND revoked IS NULL",
                params![now, account, device],
            )?;
            self.log(Some(account), "revoke-device")
        })
    }
    /// Replay and expiry change the database even when the caller gets a 401.
    pub fn rotate(&self, previous: &str) -> Result<Tokens> {
        let hash = digest(previous);
        self.transaction(|| {
            let now = self.now();
            let live = "SELECT family,account,fresh,refreshHash FROM sessions WHERE expires>?2 AND revoked IS NULL AND";
            let read = |r: &rusqlite::Row| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?));
            let mut row: Option<(String, String, i64, String)> =
                self.db.query_row(&format!("{live} refreshHash=?1"), params![hash, now], read).optional()?;
            if row.is_none() {
                // MC-537: a page reloaded while its answer was on the way still holds the token it sent. The time counts from
                // the token's first use, so asking again never makes it longer. Tokens from before `at` have no such time.
                row = self.db.query_row(
                    &format!("{live} family=(SELECT family FROM consumed WHERE hash=?1 AND at>=?3)"),
                    params![hash, now, now - REFRESH_GRACE],
                    read,
                ).optional()?;
            }
            let Some((family, account, fresh, current)) = row else {
                let used: Option<(String, String)> = self.db.query_row("SELECT s.family,s.account FROM consumed c JOIN sessions s ON s.family=c.family WHERE c.hash=?", [&hash], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
                if let Some((family, owner)) = used {
                    self.end(&family)?;
                    self.log(Some(&owner), "refresh-replay")?;
                }
                return Ok(None);
            };
            let end = (now + REFRESH_LIFE).min(fresh + SESSION_LIFE);
            if end <= now {
                self.db.execute("UPDATE sessions SET expires=? WHERE family=?", params![now, family])?;
                return Ok(None);
            }
            let pair = Tokens {
                access: random(32),
                refresh: random(32),
            };
            self.db.execute("UPDATE members SET seen=? WHERE account=?", params![now, account])?;
            self.db.execute("INSERT INTO consumed(hash,family,at) VALUES(?,?,?)", params![current, family, now])?;
            self.db.execute("UPDATE sessions SET accessHash=?,accessEnd=?,refreshHash=?,expires=? WHERE family=?", params![digest(&pair.access), (now + ACCESS_LIFE).min(end), digest(&pair.refresh), end, family])?;
            Ok(Some(pair))
        })?
        .ok_or(Error::Status(401))
    }

    // Bound database writes regardless of the number of unsuccessful requests.
    pub fn refuse(&self, kind: Refusal) -> Result<()> {
        let mut counts = self.refused.get();
        counts[kind as usize] += 1;
        self.refused.set(counts);
        if self.now() - self.flushed.get() >= MINUTE {
            self.flush_refusals()?;
        }
        Ok(())
    }
    pub fn flush_refusals(&self) -> Result<()> {
        let now = self.now();
        let counts = self.refused.get();
        if counts != [0, 0] {
            self.transaction(|| {
                for event in Refusal::ALL {
                    let n = counts[event as usize];
                    if n != 0 {
                        self.db.execute(
                            "INSERT INTO refusals(event,at,n) VALUES(?,?,?)",
                            params![event.name(), now, n],
                        )?;
                    }
                }
                Ok(())
            })?;
            self.refused.set([0, 0]);
        }
        self.flushed.set(now);
        Ok(())
    }
    pub fn refusals(&self, event: Refusal, since: i64) -> Result<i64> {
        // Earlier versions wrote individual audit rows.
        let saved: i64 = self.db.query_row(
            "SELECT (SELECT coalesce(sum(n),0) FROM refusals WHERE event=?1 AND at>?2)
             + (SELECT count(*) FROM audit WHERE event=?1 AND at>?2)",
            params![event.name(), since],
            |r| r.get(0),
        )?;
        Ok(saved + self.refused.get()[event as usize])
    }
    pub fn prune(&self) -> Result<()> {
        self.flush_refusals()?;
        let now = self.now();
        self.transaction(|| {
            self.db
                .execute("DELETE FROM linking WHERE expires<=?", [now])?;
            self.db.execute(
                "DELETE FROM sessions WHERE expires<=? OR revoked<=?",
                params![now, now - CERTIFICATE_LIFE],
            )?;
            self.db
                .execute("DELETE FROM audit WHERE at<=?", [now - 30 * DAY])?;
            self.db
                .execute("DELETE FROM refusals WHERE at<=?", [now - 30 * DAY])?;
            Ok(())
        })
    }
}
