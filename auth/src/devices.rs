//! Computer links and browser certificates. The HTTP layer has already authenticated the
//! session or extracted the host's bearer hash, and determined the network client.
mod links;
mod proof;

use crate::store::{digest, valid_id, valid_server_id, Session, Store, CERTIFICATE_LIFE};
use crate::{Error, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as URL64, Engine};
use p256::ecdsa::{
    signature::{Signer, Verifier},
    Signature, SigningKey, VerifyingKey,
};
use regex::Regex;
use rusqlite::{params, OptionalExtension};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::LazyLock;

pub struct Devices {
    signing_key: SigningKey,
    issuer: String,
    proof: proof::HostProof,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Machine {
    server_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Attempt {
    attempt: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Browser {
    name: String,
    key: String,
    signature: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Code {
    code: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Confirm {
    code: String,
    fingerprint: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Claim {
    ticket: String,
    fingerprint: String,
}

// A serde struct may also deserialize from a sequence. This API only accepts objects.
fn request<T: DeserializeOwned>(input: Value) -> Result<T> {
    if !input.is_object() {
        return Err(Error::Status(400));
    }
    serde_json::from_value(input).map_err(|_| Error::Status(400))
}

fn label(name: &str) -> Result<&str> {
    static CONTROL: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"[\p{Cc}\p{Cf}]").expect("constant character classes"));
    // Keep JavaScript's trim and length semantics on both sides of the API.
    let name = name.trim_matches(|c: char| c == '\u{feff}' || (c != '\u{85}' && c.is_whitespace()));
    if name.is_empty() || name.encode_utf16().count() > 64 || CONTROL.is_match(name) {
        return Err(Error::Status(400));
    }
    Ok(name)
}

fn machine(input: Value) -> Result<String> {
    let Machine { server_id } = request(input)?;
    if !valid_server_id(&server_id) {
        return Err(Error::Status(400));
    }
    Ok(server_id)
}

fn challenge(session: &Session) -> String {
    digest(format!("mighty-device-v1.{}", session.family))
}

impl Devices {
    pub fn new(key: SigningKey, origin: &str) -> Self {
        Self {
            issuer: URL64.encode(key.verifying_key().to_encoded_point(false)),
            signing_key: key,
            proof: proof::HostProof::new(origin),
        }
    }

    pub fn host(
        &mut self,
        store: &Store,
        path: &str,
        input: Value,
        secret_hash: &str,
        client: &str,
    ) -> Result<Value> {
        match path {
            "host/challenge" => {
                request::<Empty>(input)?;
                self.proof.challenge(store.now(), secret_hash)
            }
            "host/begin" => self.begin(store, input, secret_hash, client),
            "host/poll" => {
                let Attempt { attempt } = request(input)?;
                if !valid_id(&attempt) {
                    return Err(Error::Status(400));
                }
                self.poll(store, &attempt, secret_hash)
            }
            "host/sync" | "host/unlink" => {
                self.sync(store, &machine(input)?, secret_hash, path == "host/unlink")
            }
            _ => Err(Error::Status(404)),
        }
    }

    pub fn browser(
        &mut self,
        store: &Store,
        session: &Session,
        path: &str,
        input: Value,
        client: &str,
    ) -> Result<Value> {
        match path {
            "profile" => {
                request::<Empty>(input)?;
                links::profile(store, session)
            }
            "device/register" => register(store, session, request(input)?),
            "certificate" => self.certificate(store, session, &machine(input)?),
            "link/inspect" => {
                let Code { code } = request(input)?;
                links::inspect(store, &code)
            }
            "link/confirm" => {
                let Confirm { code, fingerprint } = request(input)?;
                links::settle(store, session, links::Lookup::Code(&code), &fingerprint)?;
                Ok(json!({ "ok": true }))
            }
            "link/nearby" => {
                request::<Empty>(input)?;
                links::nearby(store, client)
            }
            "link/claim" => {
                let Claim {
                    ticket,
                    fingerprint,
                } = request(input)?;
                links::settle(
                    store,
                    session,
                    links::Lookup::Nearby {
                        ticket: &ticket,
                        client,
                    },
                    &fingerprint,
                )
            }
            _ => Err(Error::Status(404)),
        }
    }

    fn certificate(&self, store: &Store, session: &Session, machine: &str) -> Result<Value> {
        let device = session.device.as_deref().ok_or(Error::Status(404))?;
        let account = session.account.as_str();
        if !store.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM hosts WHERE account=? AND serverId=?)",
            [account, machine],
            |r| r.get::<_, bool>(0),
        )? {
            return Err(Error::Status(404));
        }
        let key: String = store
            .db
            .query_row(
                "SELECT key FROM devices WHERE account=? AND id=? AND revoked IS NULL",
                [account, device],
                |r| r.get(0),
            )
            .optional()?
            .ok_or(Error::Status(403))?;
        let iat = store.now();
        let exp = session.expires.min(iat + CERTIFICATE_LIFE);

        // The desktop checks the signature over this exact base64url string.
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Claims<'a> {
            v: u8,
            account: &'a str,
            device: &'a str,
            session: &'a str,
            server_id: &'a str,
            key: &'a str,
            iat: i64,
            exp: i64,
        }
        let claims = Claims {
            v: 1,
            account,
            device,
            session: &session.family,
            server_id: machine,
            key: &key,
            iat,
            exp,
        };
        let payload = URL64.encode(serde_json::to_vec(&claims).map_err(|_| Error::Internal)?);
        let message = format!("mighty-web-cert-v1.{payload}");
        let signature: Signature = self
            .signing_key
            .try_sign(message.as_bytes())
            .map_err(|_| Error::Internal)?;
        let certificate = format!("{payload}.{}", URL64.encode(signature.to_bytes()));
        Ok(json!({ "certificate": certificate, "expires": exp }))
    }
}

fn register(store: &Store, session: &Session, request: Browser) -> Result<Value> {
    let name = label(&request.name)?;
    let point = URL64.decode(&request.key).map_err(|_| Error::Status(400))?;
    let signature = URL64
        .decode(&request.signature)
        .map_err(|_| Error::Status(400))?;
    if point.len() != 65 || point[0] != 4 || signature.len() != 64 {
        return Err(Error::Status(400));
    }
    let id = digest(&point);
    if session
        .device
        .as_ref()
        .is_some_and(|current| current != &id)
    {
        return Err(Error::Status(409));
    }
    let key = VerifyingKey::from_sec1_bytes(&point).map_err(|_| Error::Status(403))?;
    let signature = Signature::from_slice(&signature).map_err(|_| Error::Status(403))?;
    key.verify(challenge(session).as_bytes(), &signature)
        .map_err(|_| Error::Status(403))?;

    store.transaction(|| {
        let updated = store.db.execute(
            "INSERT INTO devices(account, id, name, key, seen, revoked) VALUES(?,?,?,?,?,NULL)
             ON CONFLICT(account,id) DO UPDATE SET seen=excluded.seen WHERE revoked IS NULL",
            params![session.account, id, name, request.key, store.now() * 1000],
        )?;
        if updated == 0 {
            return Err(Error::Status(403));
        }
        let attached = store.db.execute(
            "UPDATE sessions SET device=? WHERE family=? AND account=? AND revoked IS NULL
             AND (device IS NULL OR device=?)",
            [&id, &session.family, &session.account, &id],
        )?;
        if attached == 0 {
            return Err(Error::Status(409));
        }
        if session.device.is_none() {
            store.log(Some(&session.account), "browser")?;
        }
        Ok(json!({ "id": id }))
    })
}
