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
    for (column, sql) in [
        ("client", "ALTER TABLE linking ADD COLUMN client TEXT"),
        ("ticket", "ALTER TABLE linking ADD COLUMN ticket TEXT"),
    ] {
        let present: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('linking') WHERE name=?)",
            [column],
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
        self.db.query_row(
            "SELECT account,family,device,fresh,expires FROM sessions WHERE accessHash=? AND accessEnd>? AND expires>? AND revoked IS NULL",
            params![digest(token),now,now],
            |r|Ok(Session{account:r.get(0)?,family:r.get(1)?,device:r.get(2)?,fresh:r.get(3)?,expires:r.get(4)?})
        ).optional()?.ok_or(Error::Status(401))
    }
}
