//! Discoverable credentials with mandatory user verification. Preserve
//! SimpleWebAuthn's 32-byte user handles and raw COSE public keys.
mod browser;
#[cfg(test)]
mod tests;

use crate::{
    config::Client,
    store::{digest, random, valid_id, Store, Tokens, MINUTE},
    Error, Result,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use indexmap::IndexMap;
use passkey_auth::{
    Attachment, AuthenticationState, CosePublicKey, CredentialId, PasskeyCredential,
    RegistrationState, Webauthn,
};
use rusqlite::{params, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};
use url::Url;

// Match the old Node registration options, including the two optional key types.
const ALGORITHMS: [i64; 5] = [-48, -35, -8, -7, -257];

const BAD_INPUT: Error = Error::Status(400);
const DENIED: Error = Error::Status(401);
const FLOW_CAPACITY: usize = 2048;
const PER_CLIENT: usize = 8;
// Generous for the many phones behind one /48, yet no block can take more than an eighth.
const PER_BLOCK: usize = 256;
pub const FLOW_LIFE: i64 = 5 * MINUTE;

enum Challenge {
    Login(AuthenticationState),
    Register {
        state: RegistrationState,
        account: String,
        recovery_hash: Option<String>,
    },
}

struct Flow {
    challenge: Challenge,
    client: Client,
    expires: i64,
}

pub struct Passkeys {
    core: Webauthn,
    flows: IndexMap<String, Flow>,
}

/// The most frequent name, or on a tie the one that appears first.
fn busiest<'a>(names: impl Iterator<Item = &'a String>) -> Option<String> {
    let mut counts = IndexMap::<&String, usize>::new();
    for name in names {
        *counts.entry(name).or_default() += 1;
    }
    let (name, _) = counts.iter().rev().max_by_key(|(_, n)| **n)?;
    Some((*name).clone())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Recovery {
    code: String,
}

impl Passkeys {
    pub fn new(origin: &str) -> Result<Self> {
        let url = Url::parse(origin).map_err(|_| Error::Internal)?;
        let rp_id = url.host_str().ok_or(Error::Internal)?;
        if url.scheme() != "https"
            || url.origin().ascii_serialization() != origin
            || !rp_id.contains('.')
        {
            return Err(Error::Internal);
        }
        let core = Webauthn::new(rp_id, "Mighty Code", origin)
            .authenticator_attachment(Attachment::Any)
            .require_user_verification(true)
            .require_user_handle(true)
            .strict_base64(true)
            .allow_es384(true)
            .allow_ml_dsa(true);
        Ok(Self {
            core,
            flows: IndexMap::new(),
        })
    }

    fn drop_oldest(&mut self, of: impl Fn(&Flow) -> bool) {
        if let Some(index) = self.flows.values().position(of) {
            self.flows.shift_remove_index(index);
        }
    }

    // Never let one client's or one network's pending challenges crowd out everyone else's.
    // At capacity this walks the table a few times and removes at most one flow per limit.
    fn issue(&mut self, challenge: Challenge, client: &Client, now: i64) -> String {
        self.flows.retain(|_, flow| flow.expires > now);
        let mine = |f: &Flow| f.client.key == client.key;
        if self.flows.values().filter(|f| mine(f)).count() >= PER_CLIENT {
            self.drop_oldest(mine);
        }
        let near = || {
            let flows = self.flows.values().map(|f| &f.client);
            flows.filter(|c| c.block == client.block).map(|c| &c.key)
        };
        if near().count() >= PER_BLOCK {
            // Neighbours in the block can be strangers: take it from the one holding the most.
            if let Some(key) = busiest(near()) {
                self.drop_oldest(|f| f.client.key == key);
            }
        }
        if self.flows.len() >= FLOW_CAPACITY {
            if let Some(block) = busiest(self.flows.values().map(|f| &f.client.block)) {
                self.drop_oldest(|f| f.client.block == block);
            }
        }
        let ticket = random(32);
        self.flows.insert(
            ticket.clone(),
            Flow {
                client: client.clone(),
                challenge,
                expires: now + FLOW_LIFE,
            },
        );
        ticket
    }

    fn take(&mut self, ticket: &str, now: i64) -> Result<Challenge> {
        self.flows
            .shift_remove(ticket)
            .filter(|f| f.expires > now)
            .map(|f| f.challenge)
            .ok_or(DENIED)
    }

    pub fn begin(
        &mut self,
        store: &Store,
        path: &str,
        input: Value,
        client: &Client,
    ) -> Result<(String, Value)> {
        let fields = input.as_object().ok_or(BAD_INPUT)?;
        if matches!(path, "login/options" | "register/options") && !fields.is_empty() {
            return Err(BAD_INPUT);
        }
        let (account, recovery_hash) = match path {
            "login/options" => {
                let (request, state) = self.core.start_authentication(&[]);
                let options = serde_json::to_value(request).map_err(|_| Error::Internal)?;
                return Ok((
                    self.issue(Challenge::Login(state), client, store.now()),
                    options,
                ));
            }
            "register/options" => (random(32), None),
            "recover/options" => {
                let Recovery { code } = serde_json::from_value(input).map_err(|_| BAD_INPUT)?;
                if code.len() != 32 || B64.decode(&code).is_err() {
                    return Err(BAD_INPUT);
                }
                let hash = digest(code);
                let account = store
                    .db
                    .query_row("SELECT id FROM accounts WHERE recovery=?", [&hash], |r| {
                        r.get::<_, String>(0)
                    })
                    .optional()?
                    .filter(|id| valid_id(id))
                    .ok_or(DENIED)?;
                (account, Some(hash))
            }
            _ => return Err(Error::Status(404)),
        };
        let handle = B64.decode(&account).map_err(|_| DENIED)?;
        let name = format!("Mighty Code {}", &account[..8]);
        let (mut request, state) = self.core.start_registration(&handle, &name, "", &[]);
        request.authenticator_selection.resident_key = Some("required");
        request
            .pub_key_cred_params
            .retain(|p| ALGORITHMS.contains(&p.alg));
        request
            .pub_key_cred_params
            .sort_by_key(|p| ALGORITHMS.iter().position(|alg| *alg == p.alg));
        let mut options = serde_json::to_value(request).map_err(|_| Error::Internal)?;
        // Keep the browser's SimpleWebAuthn option shape even for empty lists.
        options["authenticatorSelection"]["requireResidentKey"] = Value::Bool(true);
        options["excludeCredentials"] = json!([]);
        options["extensions"] = json!({"credProps":true});
        options["hints"] = json!([]);
        let challenge = Challenge::Register {
            state,
            account,
            recovery_hash,
        };
        Ok((self.issue(challenge, client, store.now()), options))
    }

    pub fn register(
        &mut self,
        store: &Store,
        ticket: &str,
        input: Value,
    ) -> Result<(Tokens, String)> {
        let Challenge::Register {
            state,
            account,
            recovery_hash,
        } = self.take(ticket, store.now())?
        else {
            return Err(DENIED);
        };
        let response = browser::registration(input)?;
        let credential = self
            .core
            .finish_registration(&state, &response)
            .map_err(|_| DENIED)?;
        if credential.id.to_b64url() != response.id {
            return Err(DENIED);
        }
        let key = credential.public_key_cose.as_bytes();
        // The library can also accept the larger ML-DSA variants, which the
        // old service does not advertise. Keep the accepted list identical.
        let fields: std::collections::BTreeMap<i64, serde_cbor_2::Value> =
            serde_cbor_2::from_slice(key).map_err(|_| DENIED)?;
        let Some(serde_cbor_2::Value::Integer(alg)) = fields.get(&3) else {
            return Err(DENIED);
        };
        if !ALGORITHMS.contains(&i64::try_from(*alg).map_err(|_| DENIED)?) {
            return Err(DENIED);
        }
        let key = B64.encode(key);
        let id = response.id;
        let recovery = random(24);
        let tokens = store.transaction(|| {
            if store.db.query_row(
                "SELECT EXISTS(SELECT 1 FROM accounts WHERE passkey=?)",
                [&id], |row| row.get::<_, bool>(0),
            )? {
                return Err(Error::Status(409));
            }
            if let Some(hash) = recovery_hash {
                let changed = store.db.execute(
                    "UPDATE accounts SET recovery=?,passkey=?,publicKey=?,counter=? WHERE id=? AND recovery=?",
                    params![digest(&recovery), id, key, credential.counter, account, hash],
                )?;
                if changed != 1 {
                    return Err(DENIED);
                }
                let now = store.now();
                store.db.execute(
                    "UPDATE devices SET revoked=? WHERE account=? AND revoked IS NULL", params![now, account],
                )?;
                store.db.execute(
                    "UPDATE sessions SET revoked=? WHERE account=? AND revoked IS NULL", params![now, account],
                )?;
                // Pending device confirmations were authorized with the old passkey.
                store.db.execute("DELETE FROM linking WHERE account=?", [&account])?;
                store.log(Some(&account), "recover")?;
            } else {
                store.db.execute(
                    "INSERT INTO accounts(id,recovery,passkey,publicKey,counter) VALUES(?,?,?,?,?)",
                    params![account, digest(&recovery), id, key, credential.counter],
                )?;
                store.log(Some(&account), "register")?;
            }
            store.start(&account)
        })?;
        Ok((tokens, recovery))
    }

    pub fn login(&mut self, store: &Store, ticket: &str, input: Value) -> Result<Tokens> {
        let Challenge::Login(state) = self.take(ticket, store.now())? else {
            return Err(DENIED);
        };
        let response = browser::assertion(input)?;
        let (account, key, counter): (String, String, u32) = store
            .db
            .query_row(
                "SELECT id,publicKey,counter FROM accounts WHERE passkey=?",
                [&response.id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?
            .ok_or(DENIED)?;
        let handle = response.user_handle.as_deref().ok_or(DENIED)?;
        if !valid_id(&account) || handle != account {
            return Err(DENIED);
        }
        if store.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM members WHERE account=? AND sub IS NOT NULL)",
            [&account],
            |row| row.get::<_, bool>(0),
        )? {
            return Err(Error::Status(403));
        }
        let credential = PasskeyCredential::new(
            CredentialId::from_b64url(&response.id).map_err(|_| DENIED)?,
            CosePublicKey(B64.decode(key).map_err(|_| DENIED)?),
            counter,
        );
        let checked = self
            .core
            .finish_authentication(&state, &response, &credential)
            .map_err(|_| DENIED)?;
        if !checked.user_verified {
            return Err(DENIED);
        }
        store.transaction(|| {
            let changed = store.db.execute(
                "UPDATE accounts SET counter=? WHERE id=? AND passkey=? AND counter=?",
                params![checked.new_counter, account, response.id, counter],
            )?;
            if changed != 1 {
                return Err(DENIED);
            }
            store.start(&account)
        })
    }
}
