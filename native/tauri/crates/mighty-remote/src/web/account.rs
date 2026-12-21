//! Account trust is local. Only device metadata and signed identity claims cross the account API.
use super::*;
use crate::identity::Identity;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as URL64};
use mighty_platform::http::{HttpsRequest, HttpsSend};
use p256::ecdsa::{Signature, VerifyingKey, signature::Verifier};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Link {
    origin: String,
    issuer: String,
    account: String,
    devices: BTreeSet<String>,
    sessions: BTreeSet<String>,
    blocked: bool,
    pub(super) cutoff: i64,
    pub(super) withdrawn: BTreeMap<String, i64>,
    /// Revoked ids the account server stopped listing, with when it first left them out (MC-499). A server restored from
    /// a backup forgets later revocations, so they stay revoked here until any certificate made before could have run out.
    #[serde(default)]
    missing: BTreeMap<String, i64>,
}

impl Link {
    pub(super) fn accepts(&self, device: &str, session: &str) -> bool {
        !self.blocked && !self.devices.contains(device) && !self.sessions.contains(session)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Claims {
    v: u8,
    account: String,
    device: String,
    session: String,
    server_id: String,
    key: String,
    iat: i64,
    exp: i64,
}

fn bytes(value: &str) -> Result<Vec<u8>, Refusal> {
    URL64.decode(value).map_err(|_| Refusal::Invalid)
}
fn key(value: &str) -> Result<VerifyingKey, Refusal> {
    let raw = bytes(value)?;
    if raw.len() != 65 || raw[0] != 4 {
        return Err(Refusal::Invalid);
    }
    VerifyingKey::from_sec1_bytes(&raw).map_err(|_| Refusal::Invalid)
}
fn verify(point: &str, message: &str, signature: &str) -> Result<(), Refusal> {
    let sig = Signature::from_slice(&bytes(signature)?).map_err(|_| Refusal::Invalid)?;
    key(point)?.verify(message.as_bytes(), &sig).map_err(|_| Refusal::Invalid)
}

impl Access {
    pub fn certificate(&self, input: &Value, nonce: &str, client_key: &str) -> Result<Admission, Refusal> {
        let field = |k: &str| input[k].as_str().ok_or(Refusal::Invalid);
        let certificate = field("certificate")?;
        if certificate.len() > 4096 || nonce.is_empty() || client_key.is_empty() {
            return Err(Refusal::Invalid);
        }
        let (payload, signature) = certificate.split_once('.').ok_or(Refusal::Invalid)?;
        let (server, link) = {
            let state = self.lock();
            if !state.saved.enabled {
                return Err(Refusal::Disabled);
            }
            (state.saved.server.clone(), state.saved.link.clone().ok_or(Refusal::Revoked)?)
        };
        if link.blocked {
            return Err(Refusal::KeyChanged);
        }
        verify(&link.issuer, &format!("mighty-web-cert-v1.{payload}"), signature)?;
        let c: Claims = serde_json::from_slice(&bytes(payload)?).map_err(|_| Refusal::Invalid)?;
        let time = now();
        if c.v != 1
            || c.server_id != server
            || c.account != link.account
            || c.exp <= time
            || c.iat > time + 60
            || c.exp <= c.iat
            || c.exp.saturating_sub(c.iat) > LEASE_SECONDS
            || c.iat <= link.cutoff
            || link.withdrawn.get(&c.device).is_some_and(|cutoff| c.iat <= *cutoff)
            || !link.accepts(&c.device, &c.session)
            || bytes(&c.session)?.len() != 32
            || c.device != URL64.encode(Sha256::digest(bytes(&c.key)?))
        {
            return Err(Refusal::Revoked);
        }
        let proof = format!("mighty-web-proof-v1\n{server}\n{nonce}\n{client_key}\n{certificate}");
        verify(&c.key, &proof, field("proof")?)?;
        let state = self.lock();
        if !state.saved.enabled || state.saved.link.as_ref() != Some(&link) {
            return Err(Refusal::Revoked);
        }
        if let Some(browser) = state.saved.browsers.get(&c.device) {
            if browser.token_hash.is_some() || !browser.scope.read {
                return Err(Refusal::Revoked);
            }
            let mut lease = browser.lease(c.exp);
            lease.session = Some(c.session);
            return Ok(Admission::Ready(lease));
        }
        let browser = Browser {
            id: c.device,
            name: browser_name(field("name")?)?,
            scope: state.saved.initial.clone(),
            generation: random_token(),
            token_hash: None,
            expires: None,
        };
        Ok(Admission::Pending(Pending {
            browser,
            token: None,
            session: Some(c.session),
            expires: c.exp,
            revision: state.revision,
            code: None,
        }))
    }

    fn link(&self) -> Option<Link> {
        self.lock().saved.link.clone()
    }

    fn update_link(&self, expected: Option<&Link>, new: Option<Link>) -> Result<(), Refusal> {
        let mut state = self.lock();
        if state.saved.link.as_ref() != expected {
            return Err(Refusal::Revoked);
        }
        if state.saved.link == new {
            return Ok(());
        }
        let mut next = state.saved.clone();
        next.browsers.retain(|id, b| b.token_hash.is_some() || new.as_ref().is_some_and(|l| !l.devices.contains(id)));
        next.link = new;
        self.save(&mut state, next)
    }
}

#[derive(Clone)]
pub(super) struct Pairing {
    origin: String,
    issuer: String,
    attempt: String,
    code: String,
    server: String,
    expires: i64,
}

pub struct AccountClient {
    identity: Arc<Identity>,
    access: Arc<Access>,
    https: Arc<dyn HttpsSend>,
    busy: tokio::sync::Mutex<()>,
}

fn validate_origin(text: &str) -> Result<String, Refusal> {
    let url = url::Url::parse(text).map_err(|_| Refusal::Invalid)?;
    if url.scheme() != "https"
        || url.port().is_some()
        || url.domain().is_none_or(|d| !d.contains('.'))
        || url.origin().ascii_serialization() != text.trim_end_matches('/')
    {
        return Err(Refusal::Invalid);
    }
    Ok(url.origin().ascii_serialization())
}

#[derive(Deserialize)]
struct Sync {
    account: String,
    issuer: String,
    devices: BTreeSet<String>,
    sessions: BTreeSet<String>,
}

/// `HKDF-SHA256(X25519(secret, exchange), salt = none, info = "mighty-account-host-proof-v1\n" + fields joined by "\n")`:
/// the fields are the origin, serverId, public key (standard base64), bearer hash and nonce, as the account server checks.
fn host_proof(secret: &[u8; 32], exchange: &[u8; 32], fields: &[&str]) -> Result<String, Refusal> {
    let shared = x25519_dalek::StaticSecret::from(*secret).diffie_hellman(&x25519_dalek::PublicKey::from(*exchange));
    if !shared.was_contributory() {
        return Err(Refusal::Invalid);
    }
    let info = std::iter::once("mighty-account-host-proof-v1").chain(fields.iter().copied()).collect::<Vec<_>>().join("\n");
    let mut proof = [0u8; 32];
    hkdf::Hkdf::<Sha256>::new(None, shared.as_bytes()).expand(info.as_bytes(), &mut proof).map_err(|_| Refusal::Invalid)?;
    Ok(URL64.encode(proof))
}

/// The server's lists, plus the ids it stopped listing for less than [`LEASE_SECONDS`] (see [`Link`]'s `missing`).
/// The account server's short code (MC-510): 8 Crockford base32 characters. A server without it still sends 12 hex digits.
const CROCKFORD: &[u8] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
fn valid_code(code: &str) -> bool {
    (code.len() == 12 && code.bytes().all(|b| b.is_ascii_digit() || (b'A'..=b'F').contains(&b)))
        || (code.len() == 8 && code.bytes().all(|b| CROCKFORD.contains(&b)))
}

/// The code as people read it: `XXXX-XXXX` for a short code, three groups of four for an old one.
pub fn display_code(code: &str) -> String {
    let groups: Vec<&str> = code.as_bytes().chunks(4).map(|c| std::str::from_utf8(c).unwrap_or("")).collect();
    groups.join("-")
}

/// The 64 pictures a key fingerprint is shown as, on the app and on the web: native/contracts/fixtures/link-pictures.json.
const PICTURES: [&str; 64] = [
    "🐶", "🐱", "🐭", "🐹", "🐰", "🦊", "🐻", "🐼", "🐨", "🐯", "🦁", "🐮", "🐷", "🐸", "🐵", "🐔", "🐧", "🐦", "🦆", "🦉", "🐴", "🦄",
    "🐝", "🐛", "🦋", "🐌", "🐞", "🐢", "🐍", "🐙", "🦀", "🐬", "🐳", "🦈", "🍎", "🍊", "🍋", "🍌", "🍉", "🍇", "🍓", "🍒", "🍑", "🍍",
    "🥝", "🥕", "🌽", "🍄", "🌵", "🌲", "🌻", "🌹", "🍀", "🌙", "🌈", "🔥", "💧", "🎃", "🎈", "🎁", "🔔", "🎵", "🚀", "🚗",
];

/// Six pictures from the first 36 bits of a base64url fingerprint, so a person can compare two screens at a glance.
pub fn link_pictures(fingerprint: &str) -> Option<[&'static str; 6]> {
    let raw = URL64.decode(fingerprint).ok()?;
    let head: [u8; 5] = raw.get(..5)?.try_into().ok()?;
    let v = head.iter().fold(0u64, |v, b| (v << 8) | u64::from(*b));
    Some(std::array::from_fn(|i| PICTURES[((v >> (34 - 6 * i)) & 63) as usize]))
}

fn merge(link: &Link, sync: Sync, now: i64) -> Link {
    let mut next = link.clone();
    let mut missing = BTreeMap::new();
    let mut carry = |before: &BTreeSet<String>, mut listed: BTreeSet<String>| {
        let gone: Vec<String> = before.difference(&listed).cloned().collect();
        for id in gone {
            let since = link.missing.get(&id).copied().unwrap_or(now);
            if since > now - LEASE_SECONDS {
                missing.insert(id.clone(), since);
                listed.insert(id);
            }
        }
        listed
    };
    next.sessions = carry(&link.sessions, sync.sessions);
    next.devices = carry(&link.devices, sync.devices);
    next.missing = missing;
    next.withdrawn.retain(|_, when| *when > now - LEASE_SECONDS);
    next
}

impl AccountClient {
    pub fn new(identity: Arc<Identity>, access: Arc<Access>, https: Arc<dyn HttpsSend>) -> Self {
        Self { identity, access, https, busy: tokio::sync::Mutex::new(()) }
    }

    pub fn linked(&self) -> Option<(String, bool)> {
        self.access.link().map(|l| (l.origin, l.blocked))
    }

    pub fn code(&self) -> Option<(String, String)> {
        self.access.lock().pairing.as_ref().filter(|p| p.expires > now()).map(|p| (p.origin.clone(), p.code.clone()))
    }

    pub fn awaiting_answer(&self) -> bool {
        self.access.lock().pairing.is_some()
    }

    pub fn link_error(&self) -> Option<Refusal> {
        self.access.lock().pairing_error
    }

    pub fn fingerprint(&self) -> String {
        let point = crate::relay::cipher::public_key(&self.identity.secret());
        URL64.encode(Sha256::digest(point))
    }

    /// The bearer this computer uses with `origin`, derived from its key; the account server keeps only its hash.
    fn bearer(&self, origin: &str) -> Result<Zeroizing<String>, Refusal> {
        let mut secret = Zeroizing::new([0u8; 32]);
        hkdf::Hkdf::<Sha256>::new(Some(origin.as_bytes()), self.identity.secret().as_slice())
            .expand(b"mighty-account-host-v1", secret.as_mut())
            .map_err(|_| Refusal::Invalid)?;
        Ok(Zeroizing::new(URL64.encode(secret.as_slice())))
    }

    async fn post(&self, origin: &str, route: &str, input: Value) -> Result<Value, Refusal> {
        let origin = validate_origin(origin)?;
        let bearer = self.bearer(&origin)?;
        let request = HttpsRequest {
            url: format!("{origin}/api/host/{route}"),
            headers: vec![
                ("Authorization".into(), format!("Bearer {}", bearer.as_str())),
                ("Content-Type".into(), "application/json".into()),
            ],
            timeout: Duration::from_secs(10),
        };
        let (result, _) = self.https.post_json(request, input.to_string().into_bytes(), 256 * 1024).await.map_err(|_| Refusal::Timeout)?;
        match result.status {
            200 => serde_json::from_str(&result.body).map_err(|_| Refusal::Invalid),
            401 | 403 | 404 => Err(Refusal::Revoked),
            _ => Err(Refusal::Busy),
        }
    }

    pub async fn begin(&self, address: &str, name: &str, platform: &str) -> Result<(), Refusal> {
        let _guard = self.busy.lock().await;
        let origin = validate_origin(address)?;
        let revision = {
            let state = self.access.lock();
            if !state.saved.enabled || state.saved.link.is_some() {
                return Err(Refusal::Disabled);
            }
            state.revision
        };
        let server = self.identity.server_id();
        let public_key = self.identity.public_key();
        // The account server cannot check the serverId (the relay token stays here), so it asks for proof that this
        // computer holds the key it lists (MC-469).
        let challenge = self.post(&origin, "challenge", json!({})).await?;
        let nonce = challenge["nonce"].as_str().filter(|n| n.len() <= 128).ok_or(Refusal::Invalid)?;
        let exchange: [u8; 32] =
            challenge["key"].as_str().map(bytes).transpose()?.and_then(|k| k.try_into().ok()).ok_or(Refusal::Invalid)?;
        let secret_hash = URL64.encode(Sha256::digest(self.bearer(&origin)?.as_bytes()));
        let proof = host_proof(&self.identity.secret(), &exchange, &[&origin, &server, &public_key, &secret_hash, nonce])?;
        let result = self
            .post(
                &origin,
                "begin",
                json!({"serverId":server,"publicKey":public_key,
            "name":name,"platform":platform,"nonce":nonce,"proof":proof,"short":true}),
            )
            .await?;
        let text = |k: &str| result[k].as_str().map(String::from).ok_or(Refusal::Invalid);
        let issuer = text("issuer")?;
        key(&issuer)?;
        let code = text("code")?;
        if !valid_code(&code) {
            return Err(Refusal::Invalid);
        }
        let attempt = text("attempt")?;
        if bytes(&attempt)?.len() != 32 {
            return Err(Refusal::Invalid);
        }
        let mut state = self.access.lock();
        if revision != state.revision {
            return Err(Refusal::Revoked);
        }
        state.pairing_error = None;
        state.pairing = Some(Pairing { origin, issuer, server, attempt, code, expires: now() + CODE_SECONDS });
        Ok(())
    }

    pub async fn poll(&self) -> Result<bool, Refusal> {
        let _guard = self.busy.lock().await;
        let pairing = self.access.lock().pairing.clone().ok_or(Refusal::Revoked)?;
        let response = self.poll_pairing(&pairing).await;
        // Switching off invalidates the code, even across off → on while the server replies.
        let mut state = self.access.lock();
        if !state.saved.enabled || state.pairing.as_ref().is_none_or(|p| p.attempt != pairing.attempt) {
            return Err(Refusal::Revoked);
        }
        if pairing.expires <= now() {
            state.pairing = None;
            state.pairing_error = Some(Refusal::Timeout);
            return Err(Refusal::Timeout);
        }
        match response {
            Ok(Some(link)) => {
                let mut next = state.saved.clone();
                next.link = Some(link);
                self.access.save(&mut state, next)?;
                state.pairing = None;
                state.pairing_error = None;
                Ok(true)
            }
            Ok(None) => Ok(false),
            Err(e @ (Refusal::Busy | Refusal::Timeout | Refusal::Unsaved)) => Err(e),
            Err(e) => {
                state.pairing = None;
                state.pairing_error = Some(e);
                Err(e)
            }
        }
    }

    async fn poll_pairing(&self, pairing: &Pairing) -> Result<Option<Link>, Refusal> {
        if pairing.expires <= now() || pairing.server != self.identity.server_id() || !self.access.enabled() {
            return Err(Refusal::Revoked);
        }
        // A successful poll consumes the code. If its reply was lost, sync requires
        // the same host secret and its pinned issuer before we can finish linking.
        let result = match self.post(&pairing.origin, "poll", json!({"attempt":pairing.attempt})).await {
            Err(Refusal::Revoked) => self.post(&pairing.origin, "sync", json!({"serverId":pairing.server})).await?,
            other => other?,
        };
        if result["pending"] == true {
            return Ok(None);
        }
        if result["issuer"] != pairing.issuer {
            return Err(Refusal::KeyChanged);
        }
        // Both the normal poll and a recovered poll must include the current revocations.
        let sync: Sync = serde_json::from_value(result).map_err(|_| Refusal::Invalid)?;
        if bytes(&sync.account)?.len() != 32 || !self.access.enabled() || pairing.server != self.identity.server_id() {
            return Err(Refusal::Invalid);
        }
        Ok(Some(Link {
            origin: pairing.origin.clone(),
            issuer: sync.issuer,
            account: sync.account,
            blocked: false,
            devices: sync.devices,
            sessions: sync.sessions,
            cutoff: 0,
            withdrawn: BTreeMap::new(),
            missing: BTreeMap::new(),
        }))
    }

    pub async fn sync(&self) -> Result<(), Refusal> {
        let _guard = self.busy.lock().await;
        let Some(link) = self.access.link() else { return Ok(()) };
        if link.blocked {
            return Err(Refusal::KeyChanged);
        }
        let data = self.post(&link.origin, "sync", json!({"serverId":self.identity.server_id()})).await;
        if matches!(data, Err(Refusal::Revoked)) {
            self.access.update_link(Some(&link), None)?;
            return Err(Refusal::Revoked);
        }
        let sync: Sync = serde_json::from_value(data?).map_err(|_| Refusal::Invalid)?;
        if sync.account != link.account || sync.issuer != link.issuer {
            let mut next = link.clone();
            next.blocked = true;
            self.access.update_link(Some(&link), Some(next))?;
            return Err(Refusal::KeyChanged);
        }
        self.access.update_link(Some(&link), Some(merge(&link, sync, now())))
    }

    pub async fn unlink(&self) -> Result<(), Refusal> {
        let _guard = self.busy.lock().await;
        let Some(link) = self.access.link() else { return Ok(()) };
        self.access.update_link(Some(&link), None)?;
        match self.post(&link.origin, "unlink", json!({"serverId":self.identity.server_id()})).await {
            Ok(_) | Err(Refusal::Revoked) => Ok(()),
            Err(e) => Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The web reads the same fixture, so a computer and a browser show the same pictures for one key.
    #[test]
    fn pictures_match_the_shared_fixture() {
        let fixture: Value = serde_json::from_str(include_str!("../../../../../contracts/fixtures/link-pictures.json")).unwrap();
        let pictures: Vec<&str> = fixture["pictures"].as_array().unwrap().iter().map(|p| p.as_str().unwrap()).collect();
        assert_eq!(pictures, PICTURES);
        let vectors = fixture["vectors"].as_array().unwrap();
        assert!(!vectors.is_empty());
        for vector in vectors {
            let shown = link_pictures(vector["fingerprint"].as_str().unwrap()).unwrap().concat();
            assert_eq!(shown, vector["pictures"].as_str().unwrap());
        }
        assert_eq!(link_pictures("AAAA"), None, "too short for 36 bits");
    }

    #[test]
    fn codes_are_short_crockford_or_old_hex() {
        assert!(valid_code("7K3QM9XZ"));
        assert!(valid_code("0123456789AB"));
        for bad in ["7K3QM9XU", "7k3qm9xz", "7K3Q-M9XZ", "0123456789AG", "ABC", ""] {
            assert!(!valid_code(bad), "{bad}");
        }
        assert_eq!(display_code("7K3QM9XZ"), "7K3Q-M9XZ");
        assert_eq!(display_code("0123456789AB"), "0123-4567-89AB");
    }

    /// The same inputs as the account server's check in auth/src/devices/proof.rs: the host's proof must match it byte for byte.
    #[test]
    fn the_begin_proof_matches_the_account_servers_vector() {
        let secret = [1u8; 32];
        assert_eq!(
            base64::engine::general_purpose::STANDARD.encode(crate::relay::cipher::public_key(&secret)),
            "pOCSkrZRwni5dyxWn1+puxPZBrRqtoyd+dwrRAn4ogk="
        );
        let exchange: [u8; 32] = bytes("zo060cy2M-x7cMF4FKXHbs0CloUFDTRHRboFhw5YfVk").unwrap().try_into().unwrap();
        let nonce = format!("1800000120.{}.{}", "A".repeat(22), "B".repeat(43));
        let server = "ab".repeat(32);
        let fields = [
            "https://studio.example.test",
            &server,
            "pOCSkrZRwni5dyxWn1+puxPZBrRqtoyd+dwrRAn4ogk=",
            "JFStYcKswE8KIPq_fyvJbyjRnENAUv3v27UbRv5TT4k",
            &nonce,
        ];
        assert_eq!(host_proof(&secret, &exchange, &fields).unwrap(), "t-wVsVp-J6sBNTOJabFcc6Ln8YR4ii-fYFFU39p0EQY");
        // Another computer that copied this one's serverId and public key cannot make the same proof.
        assert_ne!(host_proof(&[3u8; 32], &exchange, &fields).unwrap(), "t-wVsVp-J6sBNTOJabFcc6Ln8YR4ii-fYFFU39p0EQY");
        // A challenge key with no contribution would make the proof guessable.
        assert_eq!(host_proof(&secret, &[0u8; 32], &fields), Err(Refusal::Invalid));
    }

    /// A server restored from a backup forgets revocations made after it; the computer keeps them for a lease (MC-499).
    #[test]
    fn revocations_the_server_forgets_stay_for_a_lease() {
        let set = |ids: &[&str]| ids.iter().map(|s| s.to_string()).collect::<BTreeSet<_>>();
        let sync = |sessions: &[&str], devices: &[&str]| Sync {
            account: "a".into(),
            issuer: "i".into(),
            sessions: set(sessions),
            devices: set(devices),
        };
        let link = Link {
            origin: "https://web.example.org".into(),
            issuer: "i".into(),
            account: "a".into(),
            devices: set(&["d1"]),
            sessions: set(&["s1", "s2"]),
            blocked: false,
            cutoff: 0,
            withdrawn: BTreeMap::new(),
            missing: BTreeMap::new(),
        };
        let t = 1_800_000_000;
        let restored = merge(&link, sync(&["s1"], &[]), t);
        assert!(!restored.accepts("d1", "s9") && !restored.accepts("d9", "s2") && !restored.accepts("d9", "s1"));
        assert!(restored.accepts("d9", "s9"));
        // Still left out later: the time it first went missing counts, not the latest sync.
        let later = merge(&restored, sync(&["s1", "s3"], &[]), t + LEASE_SECONDS - 1);
        assert_eq!(later.sessions, set(&["s1", "s2", "s3"]));
        assert_eq!(later.devices, set(&["d1"]));
        let gone = merge(&later, sync(&["s1", "s3"], &[]), t + LEASE_SECONDS);
        assert_eq!(gone.sessions, set(&["s1", "s3"]));
        assert!(gone.devices.is_empty() && gone.missing.is_empty());
        // An id listed again loses its clock.
        let back = merge(&restored, sync(&["s1", "s2"], &["d1"]), t + 5);
        assert!(back.missing.is_empty());
        // A link saved before this field existed reads with an empty map.
        let mut saved = serde_json::to_value(&link).unwrap();
        saved.as_object_mut().unwrap().remove("missing");
        assert!(serde_json::from_value::<Link>(saved).unwrap() == link);
    }

    /// Raw `r ‖ s` signatures made outside this crate (OpenSSL, through Python's `cryptography`), as Web Crypto signs: one with S high
    /// and one with S low. A p256 or ecdsa update that changes what verifies fails here.
    #[test]
    fn a_fixed_raw_vector_verifies_with_high_and_low_s() {
        let key = "BL18c7iLLptM7aYgIrLai-Exk6W1btwm5994QuJM0LXrBgWtp72oOsaiuA1-MUBA-kf_Frg7rIXO2wFEUbt85xo";
        let high = "4V1-3Cafl1W8ytygaXijaq2ZXx-azkphwRVayLWW9iLu2kmB2nM1EyKGlbJEZP20tbJE-PFo2SIz766Lp9C0Dg";
        let low = "zbOPH_b6T-T9bTghGavLr5gS4cs_l5tHV7cfDNp8oWNn7JWC1cn5Hvf2XgYj2l3YWV7lIDs-ci_CsfzxFMmCFw";
        let message = "mighty-p256-interop-vector";
        assert!(verify(key, message, high).is_ok(), "high S");
        assert!(verify(key, message, low).is_ok(), "low S");
        assert!(verify(key, "mighty-p256-interop-vectoR", high).is_err());
        assert!(verify(key, message, &high[..high.len() - 2]).is_err());
    }
}
