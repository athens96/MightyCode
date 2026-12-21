//! A pending link can be taken once, by code or from the network client that began it.
//! Only the computer can finish it, using its attempt and bearer.
use super::{challenge, Devices};
use crate::store::{
    digest, random, valid_id, valid_server_id, Session, Store, CERTIFICATE_LIFE, MINUTE,
};
use crate::{Error, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use rand::{rngs::OsRng, RngCore};
use rusqlite::{params, OptionalExtension, Row};
use serde_json::{json, Value};

const CROCKFORD: &[u8] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

fn short_code(bytes: [u8; 5]) -> String {
    let mut buffer = [0; 8];
    buffer[3..].copy_from_slice(&bytes);
    let bits = u64::from_be_bytes(buffer);
    (0..8)
        .rev()
        .map(|i| CROCKFORD[((bits >> (5 * i)) & 31) as usize] as char)
        .collect()
}

fn code(short: bool) -> String {
    if short {
        let mut bytes = [0; 5];
        OsRng.fill_bytes(&mut bytes);
        short_code(bytes)
    } else {
        // 0.8.9 expects twelve uppercase hexadecimal characters.
        format!("{:012X}", OsRng.next_u64() >> 16)
    }
}

fn valid_code(value: &str) -> bool {
    (value.len() == 12
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'A'..=b'F').contains(&b)))
        || (value.len() == 8 && value.bytes().all(|b| CROCKFORD.contains(&b)))
}

fn fingerprint(public_key: &str) -> Result<String> {
    Ok(digest(
        STANDARD.decode(public_key).map_err(|_| Error::Internal)?,
    ))
}

struct Host {
    id: String,
    name: String,
    platform: String,
    public_key: String,
}

impl Host {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get("serverId")?,
            name: row.get("name")?,
            platform: row.get("platform")?,
            public_key: row.get("publicKey")?,
        })
    }

    fn preview(&self) -> Result<Value> {
        Ok(json!({
            "serverId": self.id,
            "name": self.name,
            "platform": self.platform,
            "publicKey": self.public_key,
            "fingerprint": fingerprint(&self.public_key)?,
        }))
    }
}

pub(super) enum Lookup<'a> {
    Code(&'a str),
    Nearby { ticket: &'a str, client: &'a str },
}

impl Lookup<'_> {
    fn pending(&self, store: &Store) -> Result<(String, Host)> {
        let read = |row: &Row<'_>| Ok((row.get::<_, String>("attempt")?, Host::read(row)?));
        let row = match self {
            Self::Code(code) if valid_code(code) => store.db.query_row(
                "SELECT attempt,serverId,name,platform,publicKey FROM linking
                 WHERE codeHash=? AND expires>? AND account IS NULL",
                params![digest(code), store.now()],
                read,
            ),
            Self::Nearby { ticket, client } if valid_id(ticket) => store.db.query_row(
                "SELECT attempt,serverId,name,platform,publicKey FROM linking
                 WHERE ticket=? AND client=? AND expires>? AND account IS NULL",
                params![ticket, client, store.now()],
                read,
            ),
            _ => return Err(Error::Status(400)),
        };
        row.optional()?.ok_or(Error::Status(404))
    }
}

pub(super) fn inspect(store: &Store, code: &str) -> Result<Value> {
    Lookup::Code(code).pending(store)?.1.preview()
}

pub(super) fn nearby(store: &Store, client: &str) -> Result<Value> {
    let now = store.now();
    let mut statement = store.db.prepare(
        "SELECT ticket,name,platform,publicKey,expires FROM linking
         WHERE client=? AND ticket IS NOT NULL AND account IS NULL AND expires>?
         ORDER BY expires DESC, rowid DESC LIMIT 3",
    )?;
    let mut rows = statement.query(params![client, now])?;
    let mut computers = Vec::new();
    while let Some(row) = rows.next()? {
        // Neither the address nor the computer's public key leaves the service here.
        computers.push(json!({
            "ticket": row.get::<_, String>("ticket")?,
            "name": row.get::<_, String>("name")?,
            "platform": row.get::<_, String>("platform")?,
            "expires": row.get::<_, i64>("expires")?,
            "fingerprint": fingerprint(&row.get::<_, String>("publicKey")?)?,
        }));
    }
    Ok(json!({ "now": now, "computers": computers }))
}

fn check_key(store: &Store, account: &str, machine: &str, public_key: &str) -> Result<()> {
    let changed = store.db.query_row(
        "SELECT EXISTS(SELECT 1 FROM hosts WHERE account=? AND serverId=? AND publicKey<>?)",
        [account, machine, public_key],
        |row| row.get::<_, bool>(0),
    )?;
    if changed {
        return Err(Error::Status(409));
    }
    Ok(())
}

pub(super) fn settle(
    store: &Store,
    session: &Session,
    lookup: Lookup<'_>,
    expected: &str,
) -> Result<Value> {
    if !valid_id(expected) {
        return Err(Error::Status(400));
    }
    store.transaction(|| {
        let (attempt, host) = lookup.pending(store)?;
        let preview = host.preview()?;
        if preview["fingerprint"] != expected {
            return Err(Error::Status(409));
        }
        check_key(store, &session.account, &host.id, &host.public_key)?;
        // The attempt is unique and has just been looked up under this write transaction.
        let changed = store.db.execute(
            "UPDATE linking SET account=? WHERE attempt=? AND expires>? AND account IS NULL",
            params![session.account, attempt, store.now()],
        )?;
        if changed != 1 {
            return Err(Error::Status(409));
        }
        store.log(Some(&session.account), "confirm-computer")?;
        Ok(preview)
    })
}

fn retire(store: &Store, machine: &str, secret_hash: &str) -> Result<()> {
    store.db.execute(
        "DELETE FROM linking WHERE serverId=? AND secretHash=?",
        [machine, secret_hash],
    )?;
    Ok(())
}

impl Devices {
    pub(super) fn begin(
        &self,
        store: &Store,
        input: Value,
        secret_hash: &str,
        client: &str,
    ) -> Result<Value> {
        let machine = self.proof.verify(store.now(), input, secret_hash)?;
        let attempt = random(32);
        store.transaction(|| {
            retire(store, &machine.server_id, secret_hash)?;
            // The short code space is shared by all live attempts. Keep the unique index
            // authoritative and choose another code in the unlikely event of a collision.
            for _ in 0..3 {
                let code = code(machine.short);
                let created = store.db.execute(
                    "INSERT INTO linking(codeHash,attempt,serverId,name,platform,publicKey,
                                         secretHash,expires,account,client,ticket)
                     VALUES(?,?,?,?,?,?,?,?,NULL,?,?) ON CONFLICT(codeHash) DO NOTHING",
                    params![
                        digest(&code),
                        attempt,
                        machine.server_id,
                        machine.name,
                        machine.platform,
                        machine.public_key,
                        secret_hash,
                        store.now() + 5 * MINUTE,
                        client,
                        random(32),
                    ],
                )?;
                if created == 1 {
                    return Ok(json!({ "code": code, "attempt": attempt, "issuer": self.issuer }));
                }
            }
            Err(Error::Internal)
        })
    }

    pub(super) fn poll(&self, store: &Store, attempt: &str, secret_hash: &str) -> Result<Value> {
        store.transaction(|| {
            let (account, machine, public_key): (Option<String>, String, String) = store
                .db
                .query_row(
                    "SELECT account,serverId,publicKey FROM linking
                     WHERE attempt=? AND secretHash=? AND expires>?",
                    params![attempt, secret_hash, store.now()],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
                .optional()?
                .ok_or(Error::Status(404))?;
            let Some(account) = account else {
                return Ok(json!({ "pending": true }));
            };
            if !valid_id(&account) || !valid_server_id(&machine) {
                return Err(Error::Internal);
            }
            // Another confirmation could have completed since the browser accepted.
            check_key(store, &account, &machine, &public_key)?;
            let prior: Option<String> = store
                .db
                .query_row(
                    "SELECT account FROM hosts WHERE serverId=? AND secretHash=? AND account<>?",
                    [&machine, secret_hash, &account],
                    |row| row.get(0),
                )
                .optional()?;
            if let Some(owner) = prior {
                store.log(Some(&owner), "unlink")?;
            }
            // Each account pins its own computer key. The same bearer can recover a lost link.
            store.db.execute(
                "DELETE FROM hosts WHERE serverId=? AND (secretHash=? OR account=?)",
                [&machine, secret_hash, &account],
            )?;
            store.db.execute(
                "INSERT INTO hosts(serverId,account,name,platform,publicKey,secretHash,lastSeen)
                 SELECT serverId,account,name,platform,publicKey,secretHash,?
                 FROM linking WHERE attempt=?",
                params![store.now() * 1000, attempt],
            )?;
            retire(store, &machine, secret_hash)?;
            let mut trust = self.trust(store, &account)?;
            trust["pending"] = Value::Bool(false);
            Ok(trust)
        })
    }

    pub(super) fn sync(
        &self,
        store: &Store,
        machine: &str,
        secret_hash: &str,
        unlink: bool,
    ) -> Result<Value> {
        store.transaction(|| {
            let account: String = store
                .db
                .query_row(
                    "SELECT account FROM hosts WHERE serverId=? AND secretHash=?",
                    [machine, secret_hash],
                    |row| row.get(0),
                )
                .optional()?
                .ok_or(Error::Status(401))?;
            if !valid_id(&account) {
                return Err(Error::Internal);
            }
            if unlink {
                store.db.execute(
                    "DELETE FROM hosts WHERE serverId=? AND secretHash=?",
                    [machine, secret_hash],
                )?;
                retire(store, machine, secret_hash)?;
                store.log(Some(&account), "unlink")?;
                return Ok(json!({ "ok": true }));
            }
            store.db.execute(
                "UPDATE hosts SET lastSeen=? WHERE serverId=? AND secretHash=?",
                params![store.now() * 1000, machine, secret_hash],
            )?;
            self.trust(store, &account)
        })
    }

    fn trust(&self, store: &Store, account: &str) -> Result<Value> {
        let devices = store
            .db
            .prepare("SELECT id FROM devices WHERE account=? AND revoked IS NOT NULL")?
            .query_map([account], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<String>>>()?;
        let sessions = store
            .db
            .prepare("SELECT family FROM sessions WHERE account=? AND revoked>?")?
            .query_map(params![account, store.now() - CERTIFICATE_LIFE], |r| {
                r.get(0)
            })?
            .collect::<rusqlite::Result<Vec<String>>>()?;
        Ok(json!({
            "account": account,
            "issuer": self.issuer,
            "devices": devices,
            "sessions": sessions,
        }))
    }
}

pub(super) fn profile(store: &Store, session: &Session) -> Result<Value> {
    let mut statement = store.db.prepare(
        "SELECT serverId,name,platform,publicKey,lastSeen FROM hosts
         WHERE account=? ORDER BY lastSeen DESC",
    )?;
    let mut rows = statement.query([&session.account])?;
    let mut computers = Vec::new();
    while let Some(row) = rows.next()? {
        let mut machine = Host::read(row)?.preview()?;
        machine["lastSeen"] = Value::from(row.get::<_, i64>("lastSeen")?);
        computers.push(machine);
    }
    let devices = store
        .db
        .prepare(
            "SELECT id,name,seen FROM devices
             WHERE account=? AND revoked IS NULL ORDER BY seen DESC",
        )?
        .query_map([&session.account], |row| {
            Ok(json!({
                "id": row.get::<_, String>(0)?,
                "name": row.get::<_, String>(1)?,
                "seen": row.get::<_, i64>(2)?,
            }))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(json!({
        "account": session.account,
        "device": session.device,
        "challenge": challenge(session),
        "computers": computers,
        "devices": devices,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_codes_match_the_two_desktop_generations() {
        assert_eq!(short_code([0; 5]), "00000000");
        assert_eq!(short_code([0xff; 5]), "ZZZZZZZZ");
        assert_eq!(short_code([0x01, 0x23, 0x45, 0x67, 0x89]), "04HMASW9");
        for code in ["04HMASW9", "0123456789AB"] {
            assert!(valid_code(code));
        }
        for code in [
            "04HM-ASW9",
            "04hmasw9",
            "04HMASWO",
            "04HMASWI",
            "04HMASWL",
            "04HMASWU",
            "0123456789A",
            "G123456789AB",
        ] {
            assert!(!valid_code(code));
        }
    }
}
