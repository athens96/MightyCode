//! Discoverable, user-verified credentials. Existing user handles are 32
//! bytes, so use WebauthnCore's byte API instead of changing them to UUIDs.
mod browser;
#[cfg(test)]
mod tests;

use crate::{
    store::{digest, random, valid_id, Store, Tokens, MINUTE},
    Error, Result,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use indexmap::IndexMap;
use rusqlite::{params, OptionalExtension};
use serde::Deserialize;
use serde_json::Value;
use std::time::Duration;
use url::Url;
use webauthn_rs_core::{
    internals::AuthenticatorData,
    proto::{
        AttestationConveyancePreference, Authentication, AuthenticationState, COSEAlgorithm,
        COSEKey, Credential, CredentialV3, Registration, RegistrationState, UserVerificationPolicy,
    },
    WebauthnCore,
};

const BAD_INPUT: Error = Error::Status(400);
const DENIED: Error = Error::Status(401);
const FLOW_CAPACITY: usize = 2048;
const PER_CLIENT: usize = 8;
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
    client: String,
    expires: i64,
}

pub struct Passkeys {
    core: WebauthnCore,
    flows: IndexMap<String, Flow>,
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
        let core = WebauthnCore::new_unsafe_experts_only(
            "Mighty Code",
            rp_id,
            vec![url.clone()],
            Duration::from_secs(60),
            Some(false), // exact origin, no subdomains
            Some(false), // exact port
        );
        Ok(Self {
            core,
            flows: IndexMap::new(),
        })
    }

    // Never let one client's pending challenges crowd out everyone else's.
    fn issue(&mut self, challenge: Challenge, client: &str, now: i64) -> String {
        self.flows.retain(|_, flow| flow.expires > now);
        if let Some((index, _)) = self
            .flows
            .values()
            .enumerate()
            .rev()
            .filter(|(_, f)| f.client == client)
            .nth(PER_CLIENT - 1)
        {
            self.flows.shift_remove_index(index);
        }
        if self.flows.len() >= FLOW_CAPACITY {
            self.flows.shift_remove_index(0);
        }
        let ticket = random(32);
        self.flows.insert(
            ticket.clone(),
            Flow {
                client: client.to_owned(),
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
        client: &str,
    ) -> Result<(String, Value)> {
        if matches!(path, "login/options" | "register/options")
            && !input.as_object().is_some_and(|v| v.is_empty())
        {
            return Err(BAD_INPUT);
        }
        let (account, recovery_hash) = match path {
            "login/options" => {
                let builder = self
                    .core
                    .new_challenge_authenticate_builder(
                        vec![],
                        Some(UserVerificationPolicy::Required),
                    )
                    .map_err(|_| Error::Internal)?;
                let (request, state) = self
                    .core
                    .generate_challenge_authenticate(builder)
                    .map_err(|_| Error::Internal)?;
                let options =
                    serde_json::to_value(request.public_key).map_err(|_| Error::Internal)?;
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
        let builder = self
            .core
            .new_challenge_register_builder(&handle, &name, &name)
            .map_err(|_| Error::Internal)?
            .attestation(AttestationConveyancePreference::None)
            .credential_algorithms(vec![
                COSEAlgorithm::EDDSA,
                COSEAlgorithm::ES256,
                COSEAlgorithm::RS256,
            ])
            .require_resident_key(true)
            .user_verification_policy(UserVerificationPolicy::Required)
            .reject_synchronised_authenticators(false);
        let (request, state) = self
            .core
            .generate_challenge_register(builder)
            .map_err(|_| Error::Internal)?;
        let options = serde_json::to_value(request.public_key).map_err(|_| Error::Internal)?;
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
            .register_credential(&response, &state, None)
            .map_err(|_| DENIED)?;
        if !credential.user_verified || credential.cred_id.as_slice() != response.raw_id.as_slice()
        {
            return Err(DENIED);
        }
        let key = stored_key(response.response.attestation_object.as_slice())?;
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
        let Challenge::Login(mut state) = self.take(ticket, store.now())? else {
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
        let handle = response.response.user_handle.as_ref().ok_or(DENIED)?;
        if !valid_id(&account) || B64.encode(handle) != account {
            return Err(DENIED);
        }
        if store.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM members WHERE account=? AND sub IS NOT NULL)",
            [&account],
            |row| row.get::<_, bool>(0),
        )? {
            return Err(Error::Status(403));
        }
        let bytes = B64.decode(key).map_err(|_| DENIED)?;
        let key: serde_cbor_2::Value = serde_cbor_2::from_slice(&bytes).map_err(|_| DENIED)?;
        let mut credential: Credential = CredentialV3 {
            cred_id: response.raw_id.to_vec(),
            cred: COSEKey::try_from(&key).map_err(|_| DENIED)?,
            counter,
            verified: true,
            registration_policy: UserVerificationPolicy::Required,
        }
        .into();
        // Old rows do not record backup eligibility. Support both device-bound
        // and synced keys. authenticate_credential verifies these flags as
        // part of the signed authenticator data before we issue any session.
        credential.backup_eligible = AuthenticatorData::<Authentication>::try_from(
            response.response.authenticator_data.as_slice(),
        )
        .map_err(|_| DENIED)?
        .backup_eligible;
        state.set_allowed_credentials(vec![credential]);
        let checked = self
            .core
            .authenticate_credential(&response, &state)
            .map_err(|_| DENIED)?;
        if !checked.user_verified() {
            return Err(DENIED);
        }
        store.transaction(|| {
            let changed = store.db.execute(
                "UPDATE accounts SET counter=? WHERE id=? AND passkey=? AND counter=?",
                params![checked.counter(), account, response.id, counter],
            )?;
            if changed != 1 {
                return Err(DENIED);
            }
            store.start(&account)
        })
    }
}

// Persist the same base64url COSE_Key as SimpleWebAuthn, so rollback does
// not require rewriting any credentials. Only called after verification.
fn stored_key(attestation: &[u8]) -> Result<String> {
    #[derive(Deserialize)]
    struct Attestation<'a> {
        #[serde(rename = "authData")]
        auth_data: &'a [u8],
    }
    let att: Attestation = serde_cbor_2::from_slice(attestation).map_err(|_| DENIED)?;
    let data = AuthenticatorData::<Registration>::try_from(att.auth_data).map_err(|_| DENIED)?;
    let key = data.acd.ok_or(DENIED)?.credential_pk;
    Ok(B64.encode(serde_cbor_2::to_vec(&key).map_err(|_| Error::Internal)?))
}
