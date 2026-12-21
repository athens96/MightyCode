//! Computer proof shared with mighty-remote/src/web/account.rs (MC-469).
//! The relay token stays on the computer. Only its account bearer hash is used here.
use super::{label, request};
use crate::store::{random, valid_id, valid_server_id, MINUTE};
use crate::{Error, Result};
use base64::{
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD as URL64},
    Engine,
};
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use rand::{rngs::OsRng, RngCore};
use regex::Regex;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::Sha256;
use std::sync::LazyLock;
use subtle::ConstantTimeEq;
use x25519_dalek::{PublicKey, StaticSecret};

const CHALLENGE_LIFE: i64 = 2 * MINUTE;

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Computer {
    pub server_id: String,
    pub public_key: String,
    pub name: String,
    pub platform: String,
    #[serde(default)]
    pub short: bool,
    nonce: String,
    proof: String,
}

pub(super) struct HostProof {
    origin: String,
    exchange: StaticSecret,
    exchange_key: String,
    nonce_key: [u8; 32],
}

impl HostProof {
    pub(super) fn new(origin: &str) -> Self {
        let exchange = StaticSecret::random_from_rng(OsRng);
        let exchange_key = URL64.encode(PublicKey::from(&exchange).as_bytes());
        let mut nonce_key = [0; 32];
        OsRng.fill_bytes(&mut nonce_key);
        Self {
            origin: origin.to_owned(),
            exchange,
            exchange_key,
            nonce_key,
        }
    }

    fn mac(&self, body: &str, secret_hash: &str) -> Result<Hmac<Sha256>> {
        let mut mac =
            Hmac::<Sha256>::new_from_slice(&self.nonce_key).map_err(|_| Error::Internal)?;
        mac.update(body.as_bytes());
        mac.update(b".");
        mac.update(secret_hash.as_bytes());
        Ok(mac)
    }

    pub(super) fn challenge(&self, now: i64, secret_hash: &str) -> Result<Value> {
        let body = format!("{}.{}", now + CHALLENGE_LIFE, random(16));
        let tag = URL64.encode(self.mac(&body, secret_hash)?.finalize().into_bytes());
        Ok(json!({ "nonce": format!("{body}.{tag}"), "key": self.exchange_key }))
    }

    pub(super) fn verify(&self, now: i64, input: Value, secret_hash: &str) -> Result<Computer> {
        static NONCE: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"^[0-9]{10}\.[A-Za-z0-9_-]{22}\.[A-Za-z0-9_-]{43}$")
                .expect("constant nonce format")
        });
        // Apps from 0.8.6 through 0.8.8 need an update to answer a challenge.
        if input.is_object() && input.get("proof").is_none() {
            return Err(Error::Status(426));
        }
        if input.get("short").is_some_and(|v| v != true) {
            return Err(Error::Status(400));
        }
        let mut host: Computer = request(input)?;
        host.name = label(&host.name)?.to_owned();
        if !valid_server_id(&host.server_id)
            || !matches!(host.platform.as_str(), "darwin" | "win32")
            || !valid_id(&host.proof)
            || !NONCE.is_match(&host.nonce)
        {
            return Err(Error::Status(400));
        }
        let public_key: [u8; 32] = STANDARD
            .decode(&host.public_key)
            .map_err(|_| Error::Status(400))?
            .try_into()
            .map_err(|_| Error::Status(400))?;
        let (body, mac) = host.nonce.rsplit_once('.').ok_or(Error::Status(400))?;
        let expires: i64 = body[..10].parse().map_err(|_| Error::Status(400))?;
        if expires <= now || expires > now + CHALLENGE_LIFE {
            return Err(Error::Status(403));
        }
        let tag = URL64.decode(mac).map_err(|_| Error::Status(403))?;
        self.mac(body, secret_hash)?
            .verify_slice(&tag)
            .map_err(|_| Error::Status(403))?;

        let expected = proof(
            &self.exchange,
            public_key,
            &[
                &self.origin,
                &host.server_id,
                &host.public_key,
                secret_hash,
                &host.nonce,
            ],
        )?;
        if !bool::from(expected.as_bytes().ct_eq(host.proof.as_bytes())) {
            return Err(Error::Status(403));
        }
        Ok(host)
    }
}

fn proof(secret: &StaticSecret, public_key: [u8; 32], fields: &[&str; 5]) -> Result<String> {
    let shared = secret.diffie_hellman(&PublicKey::from(public_key));
    if !shared.was_contributory() {
        return Err(Error::Status(403));
    }
    let info = format!("mighty-account-host-proof-v1\n{}", fields.join("\n"));
    let mut output = [0; 32];
    Hkdf::<Sha256>::new(None, shared.as_bytes())
        .expand(info.as_bytes(), &mut output)
        .map_err(|_| Error::Internal)?;
    Ok(URL64.encode(output))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::digest;

    #[test]
    fn agrees_with_the_desktop_and_the_previous_account_service() {
        let computer = PublicKey::from(&StaticSecret::from([1; 32])).to_bytes();
        let key = STANDARD.encode(computer);
        let server = StaticSecret::from([2; 32]);
        let nonce = format!("1800000120.{}.{}", "A".repeat(22), "B".repeat(43));
        let fields = [
            "https://studio.example.test",
            &"ab".repeat(32),
            &key,
            &digest("bearer"),
            &nonce,
        ];
        assert_eq!(
            proof(&server, computer, &fields).unwrap(),
            "t-wVsVp-J6sBNTOJabFcc6Ln8YR4ii-fYFFU39p0EQY"
        );
        assert_eq!(proof(&server, [0; 32], &fields), Err(Error::Status(403)));
    }
}
