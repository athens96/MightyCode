//! Account operations run serially on the SQLite connection. Only the OAuth
//! code exchange involves a remote service and runs outside this lock.
use crate::{
    admin::Admin,
    config::Client,
    devices::Devices,
    google::{Google, Identity},
    passkeys::Passkeys,
    store::{digest, random, valid_id, valid_server_id, Session, Store, Tokens, MINUTE},
    Error, Result,
};
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};
use std::sync::Arc;

pub struct Accounts {
    pub store: Store,
    pub admin: Admin,
    pub devices: Devices,
    pub google: Option<Arc<Google>>,
    pub passkeys: Passkeys,
    pub passkey_signup: bool,
    pub pruned: i64,
}

#[derive(Default)]
pub struct Browser {
    pub access: String,
    pub refresh: String,
    pub flow: String,
    pub account: Option<String>,
}

pub enum Reply {
    Json(Value),
    Passkey(Value, String),
    Google(String, String),
    SignedIn(Value, Tokens),
    SignedOut,
}

pub struct SignIn {
    pub result: &'static str,
    pub pair: Option<Tokens>,
}
impl SignIn {
    pub fn without_session(result: &'static str) -> Self {
        Self { result, pair: None }
    }
}

fn empty(input: &Value) -> Result<()> {
    if input.as_object().is_some_and(|v| v.is_empty()) {
        Ok(())
    } else {
        Err(Error::Status(400))
    }
}
fn field<'a>(input: &'a Value, key: &str, valid: fn(&str) -> bool) -> Result<&'a str> {
    input
        .as_object()
        .filter(|o| o.len() == 1)
        .and_then(|o| o.get(key))
        .and_then(Value::as_str)
        .filter(|s| valid(s))
        .ok_or(Error::Status(400))
}

impl Accounts {
    pub fn prune(&mut self) -> Result<()> {
        let now = self.store.now();
        if self.pruned + MINUTE < now {
            self.store.prune()?;
            self.pruned = now;
        }
        Ok(())
    }
    fn google_start(&self, browser: &Browser) -> Result<Reply> {
        let db = &self.store;
        let google = self.google.as_ref().ok_or(Error::Status(503))?;
        let (link, family) = match db.authenticate(&browser.access) {
            Ok(session) => {
                let linked: bool = db.db.query_row(
                    "SELECT EXISTS(SELECT 1 FROM members WHERE account=? AND sub IS NOT NULL)",
                    [&session.account],
                    |r| r.get(0),
                )?;
                if !linked && session.fresh + 5 * MINUTE < db.now() {
                    return Err(Error::Status(403));
                }
                ((!linked).then_some(session.account), Some(session.family))
            }
            Err(Error::Status(401)) => (None, db.family_of(&browser.refresh)?),
            Err(e) => return Err(e),
        };
        let (url, sealed) = google.begin(link, family, db.now())?;
        Ok(Reply::Google(url, sealed))
    }

    /// Admit a verified Google identity and rotate the prior family as a single transaction.
    /// The Strict cookies can be absent on the cross-site redirect.
    pub fn admit(&self, person: Identity, browser: &Browser) -> Result<SignIn> {
        let db = &self.store;
        db.transaction(|| {
            if let Some(link) = &person.link {
                let Some(family) = &person.family else {
                    return Ok(SignIn::without_session("failed"));
                };
                if !db.alive(family, link)? {
                    return Ok(SignIn::without_session("failed"));
                }
            }
            let operator = self.admin.claim(db, &person.email, &person.sub)?;
            let existing: Option<String> = db.db.query_row("SELECT account FROM members WHERE sub=?", [&person.sub], |r| r.get(0)).optional()?;
            let account = match (existing, &person.link) {
                (Some(id), Some(link)) if id != *link => return Ok(SignIn::without_session("taken")),
                (Some(id), _) => id,
                (None, Some(link)) => {
                    let linked: bool = db.db.query_row("SELECT EXISTS(SELECT 1 FROM members WHERE account=? AND sub IS NOT NULL)", [link], |r| r.get(0))?;
                    if linked {
                        return Ok(SignIn::without_session("taken"));
                    }
                    db.db.execute(
                        "INSERT INTO members(account,sub,email,name,status,created) VALUES(?,?,?,?,'active',NULL)
                         ON CONFLICT(account) DO UPDATE SET sub=excluded.sub,email=excluded.email,name=excluded.name",
                        params![link, person.sub, person.email, person.name],
                    )?;
                    db.log(Some(link), "google-link")?;
                    link.clone()
                }
                (None, None) => {
                    let mode = db.signup()?;
                    if !operator && mode == "closed" {
                        return Ok(SignIn::without_session("closed"));
                    }
                    let id = random(32);
                    let status = if operator || mode == "open" {
                        "active"
                    } else {
                        "pending"
                    };
                    db.db.execute("INSERT INTO accounts VALUES(?,?,?,'',0)", params![id, digest(random(32)), format!("google:{id}")])?;
                    db.db.execute("INSERT INTO members(account,sub,email,name,status,created) VALUES(?,?,?,?,?,?)", params![id, person.sub, person.email, person.name, status, db.now()])?;
                    db.log(Some(&id), "register")?;
                    id
                }
            };
            db.db.execute("UPDATE members SET email=?,name=? WHERE account=?", params![person.email, person.name, account])?;
            if operator {
                db.db.execute("UPDATE members SET status='active' WHERE account=? AND status<>'active'", [&account])?;
            }
            let result = match db.status(&account)?.as_str() {
                "blocked" => {
                    db.log(Some(&account), "blocked-sign-in")?;
                    return Ok(SignIn::without_session("blocked"));
                }
                "pending" => "pending",
                "active" => "ok",
                _ => return Err(Error::Internal),
            };
            db.logout(&browser.access, &browser.refresh)?;
            if let Some(family) = &person.family {
                db.end(family)?;
            }
            Ok(SignIn {
                result,
                pair: Some(db.start(&account)?),
            })
        })
    }

    pub fn browser(
        &mut self,
        path: &str,
        input: Value,
        client: &Client,
        browser: Browser,
    ) -> Result<Reply> {
        let db = &self.store;
        if !self.passkey_signup
            && matches!(path, "register/options" | "recover/options" | "register")
        {
            return Err(Error::Status(404));
        }
        match path {
            "google/start" => {
                empty(&input)?;
                return self.google_start(&browser);
            }
            "register/options" | "login/options" | "recover/options" => {
                let (ticket, options) = self.passkeys.begin(db, path, input, client)?;
                return Ok(Reply::Passkey(options, ticket));
            }
            "register" => {
                let (tokens, recovery) = self.passkeys.register(db, &browser.flow, input)?;
                db.logout(&browser.access, &browser.refresh)?;
                return Ok(Reply::SignedIn(json!({"recovery":recovery}), tokens));
            }
            "login" => {
                let tokens = self.passkeys.login(db, &browser.flow, input)?;
                db.logout(&browser.access, &browser.refresh)?;
                return Ok(Reply::SignedIn(json!({"ok":true}), tokens));
            }
            "refresh" => {
                empty(&input)?;
                return Ok(Reply::SignedIn(
                    json!({"ok":true}),
                    db.rotate(&browser.refresh)?,
                ));
            }
            "logout" => {
                empty(&input)?;
                db.logout(&browser.access, &browser.refresh)?;
                return Ok(Reply::SignedOut);
            }
            _ => {}
        }
        let session = db.authenticate(&browser.access)?;
        if browser
            .account
            .is_some_and(|expected| expected != session.account)
        {
            return Err(Error::Status(403));
        }
        let status = db.status(&session.account)?;
        if status != "active" && !matches!(path, "profile" | "delete") {
            return Err(Error::Status(403));
        }
        if path.starts_with("admin/") {
            if !self.admin.is_admin(db, &session.account)? {
                return Err(Error::Status(403));
            }
            let value = match path {
                "admin/overview" => {
                    empty(&input)?;
                    self.admin.overview(db)?
                }
                "admin/accounts" => {
                    empty(&input)?;
                    self.admin.accounts(db)?
                }
                "admin/account" => self.admin.act(db, input)?,
                "admin/signup" => self.admin.set_signup(db, input)?,
                _ => return Err(Error::Status(404)),
            };
            return Ok(Reply::Json(value));
        }
        let data = match path {
            "profile" => self.profile(&session, input, &client.key, &status)?,
            "device/revoke" => {
                db.revoke(&session.account, field(&input, "id", valid_id)?)?;
                json!({"ok":true})
            }
            "unlink" => {
                let server_id = field(&input, "serverId", valid_server_id)?;
                db.transaction(|| {
                    db.db.execute(
                        "DELETE FROM hosts WHERE account=? AND serverId=?",
                        params![session.account, server_id],
                    )?;
                    // A confirmed re-link still waiting for the desktop to poll
                    // must not bring this computer back after a browser unlink.
                    db.db.execute(
                        "DELETE FROM linking WHERE account=? AND serverId=?",
                        params![session.account, server_id],
                    )?;
                    db.log(Some(&session.account), "unlink")
                })?;
                json!({"ok":true})
            }
            "delete" => {
                if input != json!({"confirm":true}) {
                    return Err(Error::Status(400));
                }
                if session.fresh + 5 * MINUTE < db.now() {
                    return Err(Error::Status(403));
                }
                db.db
                    .execute("DELETE FROM accounts WHERE id=?", [session.account])?;
                return Ok(Reply::SignedOut);
            }
            _ => self
                .devices
                .browser(db, &session, path, input, &client.key)?,
        };
        Ok(Reply::Json(data))
    }

    fn profile(
        &mut self,
        session: &Session,
        input: Value,
        client: &str,
        status: &str,
    ) -> Result<Value> {
        let db = &self.store;
        let mut fields = self
            .devices
            .browser(db, session, "profile", input, client)?;
        let (email, name, google): (Option<String>, Option<String>, bool) = db
            .db
            .query_row(
                "SELECT email,name,sub IS NOT NULL FROM members WHERE account=?",
                [&session.account],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?
            .unwrap_or_default();
        fields["email"] = json!(email);
        fields["name"] = json!(name);
        fields["status"] = json!(status);
        fields["admin"] = json!(self.admin.is_admin(db, &session.account)?);
        fields["google"] = json!(google);
        Ok(fields)
    }
}
