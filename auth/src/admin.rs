//! Administrator membership, operator-supplied service metadata and account controls.
use crate::store::{valid_id, Refusal, Store, DAY, MINUTE};
use crate::{Error, Result};
use rusqlite::{params, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{cell::Cell, collections::HashSet, fs, path::PathBuf, time::UNIX_EPOCH};

// The timer copies the database once a day, within 15 minutes of its hour.
const BACKUP_LATE: i64 = 26 * 60 * MINUTE;

pub struct Service {
    pub started: i64,
    pub release_file: Option<PathBuf>,
    pub backups: Option<PathBuf>,
}

impl Service {
    fn release(&self) -> Option<String> {
        let text = fs::read_to_string(self.release_file.as_ref()?).ok()?;
        let release = text.trim();
        let alpha = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
        if release.len() <= 63
            && release.bytes().next().is_some_and(alpha)
            && release
                .bytes()
                .all(|b| alpha(b) || matches!(b, b'.' | b'-' | b'_'))
        {
            Some(release.to_owned())
        } else {
            None
        }
    }
    fn backups(&self) -> Option<(Option<u64>, usize)> {
        let mut last: Option<u64> = None;
        let mut count = 0;
        for entry in fs::read_dir(self.backups.as_ref()?).ok()? {
            let entry = entry.ok()?;
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            // An old copy can be deleted while the folder is read.
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if !meta.is_file() {
                continue;
            }
            let at = meta
                .modified()
                .ok()?
                .duration_since(UNIX_EPOCH)
                .ok()?
                .as_secs();
            last = Some(last.unwrap_or(0).max(at));
            count += 1;
        }
        Some((last, count))
    }
}

pub struct Admin {
    emails: HashSet<String>,
    service: Service,
    backup: Cell<Option<(i64, &'static str)>>,
}

impl Admin {
    pub fn new(
        store: &Store,
        emails: impl IntoIterator<Item = String>,
        service: Service,
    ) -> Result<Self> {
        let emails = emails
            .into_iter()
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty())
            .collect();
        let instance = Self {
            emails,
            service,
            backup: Cell::new(None),
        };
        // Keep an established operator on upgrade when the address uniquely identifies one subject.
        store.transaction(|| {
            for email in &instance.emails {
                let sub: Option<String> = store
                    .db
                    .query_row(
                        "SELECT min(sub) FROM members WHERE email=? AND sub IS NOT NULL
                   GROUP BY email HAVING count(DISTINCT sub)=1",
                        [email],
                        |r| r.get(0),
                    )
                    .optional()?;
                if let Some(sub) = sub {
                    instance.claim(store, email, &sub)?;
                }
            }
            Ok(())
        })?;
        Ok(instance)
    }
    pub fn is_admin(&self, store: &Store, account: &str) -> Result<bool> {
        let email: Option<String> = store.db.query_row("SELECT m.email FROM members m JOIN admins b ON b.email=m.email AND b.sub=m.sub WHERE m.account=?", [account], |r| r.get(0)).optional()?;
        Ok(email.is_some_and(|address| self.emails.contains(&address)))
    }
    /// The operator list is matched by verified email and bound to its first Google subject.
    pub fn claim(&self, store: &Store, email: &str, sub: &str) -> Result<bool> {
        let email = email.to_lowercase();
        if !self.emails.contains(&email) {
            return Ok(false);
        }
        if store.db.execute(
            "INSERT INTO admins VALUES(?,?,?) ON CONFLICT(email) DO NOTHING",
            params![email, sub, store.now()],
        )? == 1
        {
            store.log(None, "admin-bind")?;
        }
        Ok(store.db.query_row(
            "SELECT sub=? FROM admins WHERE email=?",
            params![sub, email],
            |r| r.get(0),
        )?)
    }
    /// For the public health check: only whether the daily copies still arrive. Anyone can ask,
    /// so the folder is read at most once a minute.
    pub fn backup(&self, now: i64) -> &'static str {
        if let Some((at, state)) = self.backup.get() {
            if (at..at + MINUTE).contains(&now) {
                return state;
            }
        }
        let state = match self.service.backups() {
            Some((Some(last), _)) if now.saturating_sub_unsigned(last) > BACKUP_LATE => "late",
            Some((Some(_), _)) => "ok",
            _ => "none",
        };
        self.backup.set(Some((now, state)));
        state
    }
    pub fn overview(&self, store: &Store) -> Result<Value> {
        let now = store.now();
        let since = now - DAY;
        let scalar = |sql: &str| store.db.query_row(sql, [], |r| r.get::<_, i64>(0));
        let bytes = scalar("PRAGMA page_count")? * scalar("PRAGMA page_size")?;
        let total = scalar("SELECT count(*) FROM accounts")?;
        let count = |status: &str| {
            store.db.query_row(
                "SELECT count(*) FROM members WHERE status=?",
                [status],
                |r| r.get::<_, i64>(0),
            )
        };
        let pending = count("pending")?;
        let blocked = count("blocked")?;
        let (last, backups) = self.service.backups().unwrap_or_default();
        let sessions: i64 = store.db.query_row(
            "SELECT count(*) FROM sessions WHERE revoked IS NULL AND expires>?",
            [now],
            |r| r.get(0),
        )?;
        let sign_in: i64 = store.db.query_row(
            "SELECT count(*) FROM audit WHERE event='sign-in' AND at>?",
            [since],
            |r| r.get(0),
        )?;
        // Older admin pages require the string field 'node'.
        let runtime = concat!("Rust · mighty-code-auth ", env!("CARGO_PKG_VERSION"));
        Ok(json!({
            "release":self.service.release(), "started":self.service.started, "now":now, "dbBytes":bytes,
            "node":runtime, "runtime":runtime, "backup":{"last":last,"count":backups},
            "signup":store.signup()?, "accounts":{"total":total,"pending":pending,"blocked":blocked,"active":total-pending-blocked},
            "devices":scalar("SELECT count(*) FROM devices WHERE revoked IS NULL")?,
            "hosts":scalar("SELECT count(*) FROM hosts")?, "sessions":sessions,
            "events":{"signIn":sign_in,"denied":store.refusals(Refusal::Denied,since)?,"rateLimit":store.refusals(Refusal::RateLimit,since)?}
        }))
    }
    pub fn accounts(&self, store: &Store) -> Result<Value> {
        let mut stmt = store.db.prepare(
            "SELECT a.id,m.email,m.name,coalesce(m.status,'active'),m.created,m.seen,m.sub IS NOT NULL,
             EXISTS(SELECT 1 FROM admins b WHERE b.email=m.email AND b.sub=m.sub),
             (SELECT count(*) FROM hosts h WHERE h.account=a.id),
             (SELECT count(*) FROM devices d WHERE d.account=a.id AND d.revoked IS NULL)
           FROM accounts a LEFT JOIN members m ON m.account=a.id
           ORDER BY coalesce(m.status,'active')='pending' DESC, m.seen IS NULL, m.seen DESC, a.id",
        )?;
        let rows = stmt
            .query_map([], |r| {
                let email: Option<String> = r.get(1)?;
                let google: bool = r.get(6)?;
                let bound: bool = r.get(7)?;
                let admin = google && bound && email.as_ref().is_some_and(|s| self.emails.contains(s));
                Ok(json!({
                  "id":r.get::<_,String>(0)?, "email":email, "name":r.get::<_,Option<String>>(2)?,
                  "status":r.get::<_,String>(3)?, "created":r.get::<_,Option<i64>>(4)?, "seen":r.get::<_,Option<i64>>(5)?,
                  "admin":admin, "google":google, "hosts":r.get::<_,i64>(8)?, "devices":r.get::<_,i64>(9)?
                }))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(json!({"accounts":rows}))
    }
    pub fn act(&self, store: &Store, input: Value) -> Result<Value> {
        if !input.is_object() {
            return Err(Error::Status(400));
        }
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Change {
            id: String,
            action: String,
            #[serde(default)]
            confirm: bool,
        }
        let supplied = input.get("confirm").is_some();
        let Change {
            id,
            action,
            confirm,
        } = serde_json::from_value(input).map_err(|_| Error::Status(400))?;
        if !valid_id(&id)
            || (supplied && !confirm)
            || !matches!(
                action.as_str(),
                "approve" | "unblock" | "block" | "signout" | "delete"
            )
        {
            return Err(Error::Status(400));
        }
        store.transaction(|| {
            let exists: bool = store.db.query_row("SELECT EXISTS(SELECT 1 FROM accounts WHERE id=?)", [&id], |r| r.get(0))?;
            if !exists {
                return Err(Error::Status(404));
            }
            if self.is_admin(store, &id)? {
                return Err(Error::Status(409));
            }
            let now = store.now();
            match action.as_str() {
                "approve" | "unblock" => {
                    let previous = if action == "approve" {
                        "pending"
                    } else {
                        "blocked"
                    };
                    store.db.execute("UPDATE members SET status='active' WHERE account=? AND status=?", params![id, previous])?;
                }
                "block" | "signout" => {
                    store.db.execute("UPDATE sessions SET revoked=? WHERE account=? AND revoked IS NULL", params![now, id])?;
                    if action == "block" {
                        store.db.execute("INSERT INTO members(account,status) VALUES(?,'blocked') ON CONFLICT(account) DO UPDATE SET status=excluded.status", [&id])?;
                        store.db.execute("UPDATE devices SET revoked=? WHERE account=? AND revoked IS NULL", params![now, id])?;
                        store.db.execute("DELETE FROM linking WHERE account=?", [&id])?;
                    }
                }
                "delete" if confirm => {
                    store.db.execute("DELETE FROM accounts WHERE id=?", [&id])?;
                }
                _ => return Err(Error::Status(400)),
            }
            store.log((action != "delete").then_some(id.as_str()), &format!("admin-{action}"))
        })?;
        Ok(json!({"ok":true}))
    }

    pub fn set_signup(&self, store: &Store, input: Value) -> Result<Value> {
        if !input.is_object() {
            return Err(Error::Status(400));
        }
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Mode {
            mode: String,
        }
        let Mode { mode } = serde_json::from_value(input).map_err(|_| Error::Status(400))?;
        if !matches!(mode.as_str(), "approval" | "closed" | "open") {
            return Err(Error::Status(400));
        }
        store.transaction(|| {
            store.db.execute("INSERT INTO settings VALUES('signup',?) ON CONFLICT(key) DO UPDATE SET value=excluded.value", [&mode])?;
            store.log(None, &format!("admin-signup-{mode}"))
        })?;
        Ok(json!({"ok":true}))
    }
}
