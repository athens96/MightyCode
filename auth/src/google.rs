//! Google OpenID Connect authorization code flow. Only the one-use state is
//! retained here after completion. Outstanding flows live in sealed cookies.
use crate::{
    store::{random, valid_id, MINUTE},
    Error, Result,
};
use aes_gcm::{
    aead::{Aead, AeadCore, OsRng, Payload},
    Aes256Gcm, KeyInit, Nonce,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::BTreeSet,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};
use subtle::ConstantTimeEq;
use url::Url;

pub const FLOW_LIFE: i64 = 10 * MINUTE;
const AUTH_ENDPOINT: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const TOKEN_ENDPOINT: &str = "https://oauth2.googleapis.com/token";
const FLOW_LABEL: &[u8] = b"mighty-code google flow v1";
const USED_CAPACITY: usize = 65_536;
const DENIED: Error = Error::Status(401);
const BAD_GATEWAY: Error = Error::Status(502);

pub struct Identity {
    pub sub: String,
    pub email: String,
    pub name: Option<String>,
    pub link: Option<String>,
    pub family: Option<String>,
}

#[derive(Deserialize)]
struct Client {
    client_id: String,
    client_secret: String,
}

#[derive(Deserialize)]
struct Claims {
    iss: String,
    aud: String,
    #[serde(default, deserialize_with = "claim_string")]
    azp: Option<String>,
    sub: String,
    email: String,
    email_verified: bool,
    nonce: String,
    exp: i64,
    iat: i64,
    #[serde(default, deserialize_with = "claim_string")]
    name: Option<String>,
}

// An optional claim can be absent. If present it must be a string.
fn claim_string<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> std::result::Result<Option<String>, D::Error> {
    String::deserialize(input).map(Some)
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Flow {
    state: String,
    nonce: String,
    verifier: String,
    link: Option<String>,
    family: Option<String>,
    expires: i64,
}

#[cfg(test)]
type MockExchange = dyn Fn(&[(String, String)]) -> Result<Value> + Send + Sync;

pub struct Google {
    client: Client,
    redirect: String,
    http: reqwest::Client,
    seal: Aes256Gcm,
    used: Mutex<BTreeSet<(i64, String)>>,
    #[cfg(test)]
    exchange: Option<Box<MockExchange>>,
}

fn same(a: &str, b: &str) -> bool {
    bool::from(a.as_bytes().ct_eq(b.as_bytes()))
}

fn valid_email(email: &str) -> bool {
    // Same conventional mailbox syntax as z.email() on the previous server.
    static EMAIL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"^[A-Za-z0-9_'+.\-]*[A-Za-z0-9_+\-]@(?:[A-Za-z0-9][A-Za-z0-9\-]*\.)+[A-Za-z]{2,}$",
        )
        .expect("email regex")
    });
    email.len() <= 320 && !email.starts_with('.') && !email.contains("..") && EMAIL.is_match(email)
}

fn display_name(name: String) -> Option<String> {
    static CONTROLS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"[\p{Cc}\p{Cf}]").expect("control and format characters"));
    let clean = CONTROLS.replace_all(&name, "");
    // Keep the original 64 UTF-16 unit limit without splitting a character.
    let mut units = 0;
    let text: String = clean
        .trim()
        .chars()
        .take_while(|c| {
            units += c.len_utf16();
            units <= 64
        })
        .collect();
    (!text.is_empty()).then_some(text)
}

impl Google {
    /// Accept the Google Cloud web client download or its inner object.
    pub fn new(client_json: &str, origin: &str) -> Result<Self> {
        let mut doc: Value = serde_json::from_str(client_json).map_err(|_| Error::Internal)?;
        let inner = doc
            .get_mut("web")
            .filter(|web| !web.is_null())
            .map(Value::take)
            .unwrap_or(doc);
        if !inner.is_object() {
            return Err(Error::Internal);
        }
        let client: Client = serde_json::from_value(inner).map_err(|_| Error::Internal)?;
        if [&client.client_id, &client.client_secret]
            .iter()
            .any(|v| v.is_empty() || v.encode_utf16().count() > 256)
        {
            return Err(Error::Internal);
        }
        let http = reqwest::Client::builder()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(10))
            .build()
            .map_err(|_| Error::Internal)?;
        Ok(Self {
            client,
            redirect: format!("{origin}/api/google/callback"),
            http,
            seal: Aes256Gcm::new(&Aes256Gcm::generate_key(OsRng)),
            used: Mutex::default(),
            #[cfg(test)]
            exchange: None,
        })
    }

    #[cfg(test)]
    pub fn with_exchange(
        mut self,
        exchange: impl Fn(&[(String, String)]) -> Result<Value> + Send + Sync + 'static,
    ) -> Self {
        self.exchange = Some(Box::new(exchange));
        self
    }

    pub fn begin(
        &self,
        link: Option<String>,
        family: Option<String>,
        now: i64,
    ) -> Result<(String, String)> {
        // PKCE S256 (RFC 7636 §4.2). Reuse the service's base64url helpers
        // for the 64-character verifier and its SHA-256 challenge.
        let verifier = random(48);
        let challenge = crate::store::digest(&verifier);
        let flow = Flow {
            state: random(32),
            nonce: random(32),
            verifier,
            link,
            family,
            expires: now + FLOW_LIFE,
        };
        let iv = Aes256Gcm::generate_nonce(&mut OsRng);
        let mut data = iv.to_vec();
        let plain = serde_json::to_vec(&flow).map_err(|_| Error::Internal)?;
        let sealed = self
            .seal
            .encrypt(
                &iv,
                Payload {
                    msg: &plain,
                    aad: FLOW_LABEL,
                },
            )
            .map_err(|_| Error::Internal)?;
        data.extend(sealed);
        let mut url = Url::parse(AUTH_ENDPOINT).map_err(|_| Error::Internal)?;
        url.query_pairs_mut()
            .append_pair("client_id", &self.client.client_id)
            .append_pair("redirect_uri", &self.redirect)
            .append_pair("response_type", "code")
            .append_pair("scope", "openid email profile")
            .append_pair("state", &flow.state)
            .append_pair("nonce", &flow.nonce)
            .append_pair("code_challenge", &challenge)
            .append_pair("code_challenge_method", "S256")
            .append_pair("prompt", "select_account");
        Ok((url.to_string(), B64.encode(data)))
    }

    fn consume(&self, state: &str, sealed: &str, now: i64) -> Result<Flow> {
        if !(40..=1024).contains(&sealed.len()) {
            return Err(DENIED);
        }
        let bytes = B64.decode(sealed).map_err(|_| DENIED)?;
        let (iv, msg) = bytes.split_at_checked(12).ok_or(DENIED)?;
        let iv: [u8; 12] = iv.try_into().map_err(|_| DENIED)?;
        let payload = Payload {
            msg,
            aad: FLOW_LABEL,
        };
        let plain = self
            .seal
            .decrypt(&Nonce::from(iv), payload)
            .map_err(|_| DENIED)?;
        let flow: Flow = serde_json::from_slice(&plain).map_err(|_| DENIED)?;
        if flow.expires <= now
            || !same(&flow.state, state)
            || flow.link.as_deref().is_some_and(|id| !valid_id(id))
            || flow.family.as_deref().is_some_and(|id| !valid_id(id))
        {
            return Err(DENIED);
        }
        // Check and mark as one operation before starting network I/O.
        let mut used = self.used.lock().map_err(|_| Error::Internal)?;
        while used.first().is_some_and(|(expiry, _)| *expiry <= now) {
            used.pop_first();
        }
        let entry = (flow.expires, flow.state.clone());
        if used.contains(&entry) {
            return Err(DENIED);
        }
        // A slow callback can expire before all the cached ones. Evict
        // before insertion so this callback cannot evict its own state.
        if used.len() >= USED_CAPACITY {
            used.pop_first();
        }
        used.insert(entry);
        Ok(flow)
    }

    async fn exchange_code(&self, code: &str, verifier: String) -> Result<Value> {
        let form = [
            ("code".to_owned(), code.to_owned()),
            ("client_id".to_owned(), self.client.client_id.clone()),
            (
                "client_secret".to_owned(),
                self.client.client_secret.clone(),
            ),
            ("redirect_uri".to_owned(), self.redirect.clone()),
            ("grant_type".to_owned(), "authorization_code".to_owned()),
            ("code_verifier".to_owned(), verifier),
        ];
        #[cfg(test)]
        if let Some(exchange) = &self.exchange {
            return exchange(&form);
        }
        let mut reply = self
            .http
            .post(TOKEN_ENDPOINT)
            .header(reqwest::header::ACCEPT, "application/json")
            .form(&form)
            .send()
            .await
            .map_err(|_| BAD_GATEWAY)?;
        if !reply.status().is_success() {
            return Err(BAD_GATEWAY);
        }
        let mut body = Vec::new();
        while let Some(chunk) = reply.chunk().await.map_err(|_| BAD_GATEWAY)? {
            if body.len() + chunk.len() > 64 * 1024 {
                return Err(BAD_GATEWAY);
            }
            body.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&body).map_err(|_| BAD_GATEWAY)
    }

    pub async fn finish(
        &self,
        state: &str,
        code: &str,
        sealed: &str,
        now: i64,
    ) -> Result<Identity> {
        let flow = self.consume(state, sealed, now)?;
        if !(1..=2048).contains(&code.len()) || !code.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(Error::Status(400));
        }
        let start = Instant::now();
        // OIDC Core 3.1.3.7 §6: the ID token comes only from the fixed Google
        // endpoint via validated TLS, never from the browser or a redirect.
        let answer = self.exchange_code(code, flow.verifier).await?;
        let now = now + start.elapsed().as_secs() as i64;
        let token = answer["id_token"]
            .as_str()
            .filter(|t| t.len() <= 8192)
            .ok_or(BAD_GATEWAY)?;
        let mut segments = token.split('.');
        let (Some(header), Some(payload), Some(signature), None) = (
            segments.next(),
            segments.next(),
            segments.next(),
            segments.next(),
        ) else {
            return Err(DENIED);
        };
        if header.is_empty() || signature.is_empty() {
            return Err(DENIED);
        }
        let bytes = B64.decode(payload).map_err(|_| DENIED)?;
        if bytes.trim_ascii_start().first() != Some(&b'{') {
            return Err(DENIED);
        }
        let claims: Claims = serde_json::from_slice(&bytes).map_err(|_| DENIED)?;
        if !matches!(
            claims.iss.as_str(),
            "https://accounts.google.com" | "accounts.google.com"
        ) || claims.aud != self.client.client_id
            || claims
                .azp
                .as_ref()
                .is_some_and(|azp| azp != &self.client.client_id)
            || !(1..=255).contains(&claims.sub.len())
            || !claims
                .sub
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            || !claims.email_verified
            || !valid_email(&claims.email)
            || claims.exp <= now
            || claims.iat > now + 5 * MINUTE
            || !same(&claims.nonce, &flow.nonce)
        {
            return Err(DENIED);
        }
        Ok(Identity {
            sub: claims.sub,
            email: claims.email.to_ascii_lowercase(),
            name: claims.name.and_then(display_name),
            link: flow.link,
            family: flow.family,
        })
    }
}

#[cfg(test)]
mod tests;
