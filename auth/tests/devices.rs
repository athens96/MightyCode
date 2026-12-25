//! Requests use the same encodings as the Rust desktop and WebCrypto browser.
use base64::{
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD as URL64},
    Engine,
};
use hkdf::Hkdf;
use mighty_code_auth::{
    devices::Devices,
    store::{digest, random, Session, Store, CERTIFICATE_LIFE, MINUTE},
    Error, Result,
};
use p256::ecdsa::{
    signature::{Signer, Verifier},
    Signature, SigningKey, VerifyingKey,
};
use p256::elliptic_curve::Generate;
use rusqlite::params;
use serde_json::{json, Value};
use sha2::Sha256;
use std::sync::{
    atomic::{AtomicI64, Ordering},
    Arc,
};
use x25519_dalek::{PublicKey, StaticSecret};

const START: i64 = 1_800_000_000;
const ORIGIN: &str = "https://studio.example.test";
const HOME: &str = "home";
const AWAY: &str = "away";

struct Service {
    store: Store,
    devices: Devices,
    clock: Arc<AtomicI64>,
}

impl Service {
    fn new() -> Self {
        let clock = Arc::new(AtomicI64::new(START));
        let now = clock.clone();
        Self {
            store: Store::with_clock(":memory:", move || now.load(Ordering::Relaxed)).unwrap(),
            devices: Devices::new(SigningKey::generate(), ORIGIN),
            clock,
        }
    }

    fn advance(&self, seconds: i64) {
        self.clock.fetch_add(seconds, Ordering::Relaxed);
    }

    fn account(&self) -> Session {
        let id = random(32);
        self.store
            .db
            .execute(
                "INSERT INTO accounts VALUES(?,?,?,?,0)",
                params![id, random(32), random(32), random(32)],
            )
            .unwrap();
        self.login(&id)
    }

    fn login(&self, account: &str) -> Session {
        self.store
            .authenticate(&self.store.start(account).unwrap().access)
            .unwrap()
    }

    fn browser(&mut self, session: &Session, path: &str, body: Value) -> Result<Value> {
        self.devices.browser(&self.store, session, path, body, HOME)
    }

    fn host(&mut self, pc: &Computer, path: &str, body: Value) -> Result<Value> {
        self.devices
            .host(&self.store, path, body, &pc.bearer_hash, HOME)
    }

    fn start(&mut self, pc: &Computer, name: &str, short: bool, client: &str) -> Value {
        let mut answer = pc.answer(self, ORIGIN);
        answer["name"] = name.into();
        if short {
            answer["short"] = true.into();
        }
        self.devices
            .host(&self.store, "host/begin", answer, &pc.bearer_hash, client)
            .unwrap()
    }

    fn confirm(&mut self, user: &Session, link: &Value) -> Result<Value> {
        let preview = self.browser(user, "link/inspect", json!({"code":link["code"]}))?;
        self.browser(
            user,
            "link/confirm",
            json!({"code":link["code"],"fingerprint":preview["fingerprint"]}),
        )
    }

    fn approve(&mut self, pc: &Computer, user: &Session) -> Value {
        let link = self.start(pc, "PC", true, HOME);
        assert_eq!(self.confirm(user, &link).unwrap(), json!({"ok":true}));
        link
    }

    fn poll(&mut self, pc: &Computer, link: &Value) -> Result<Value> {
        self.host(pc, "host/poll", json!({"attempt":link["attempt"]}))
    }

    fn profile(&mut self, user: &Session) -> Value {
        self.browser(user, "profile", json!({})).unwrap()
    }
}

struct Computer {
    id: String,
    key: StaticSecret,
    bearer_hash: String,
}

impl Computer {
    fn new(id: u64) -> Self {
        Self {
            id: format!("{id:064x}"),
            key: StaticSecret::random(),
            bearer_hash: digest(random(32)),
        }
    }
    fn machine(&self) -> Value {
        json!({"serverId":self.id})
    }
    fn public_key(&self) -> [u8; 32] {
        PublicKey::from(&self.key).to_bytes()
    }

    fn answer(&self, service: &mut Service, origin: &str) -> Value {
        let challenge = service.host(self, "host/challenge", json!({})).unwrap();
        let nonce = challenge["nonce"].as_str().unwrap();
        let exchange: [u8; 32] = URL64
            .decode(challenge["key"].as_str().unwrap())
            .unwrap()
            .try_into()
            .unwrap();
        let secret = self.key.diffie_hellman(&PublicKey::from(exchange));
        let key = STANDARD.encode(self.public_key());
        let info = [
            "mighty-account-host-proof-v1",
            origin,
            &self.id,
            &key,
            &self.bearer_hash,
            nonce,
        ]
        .join("\n");
        let mut proof = [0; 32];
        Hkdf::<Sha256>::new(None, secret.as_bytes())
            .expand(info.as_bytes(), &mut proof)
            .unwrap();
        json!({"serverId":self.id,"publicKey":key,"name":"PC","platform":"win32","nonce":nonce,"proof":URL64.encode(proof)})
    }
}

fn registration(key: &SigningKey, user: &Session) -> Value {
    let challenge = digest(format!("mighty-device-v1.{}", user.family));
    let signature: Signature = key.sign(challenge.as_bytes());
    json!({
        "name":"  브라우저  ",
        "key":URL64.encode(key.verifying_key().to_sec1_point(false)),
        "signature":URL64.encode(signature.to_bytes())
    })
}

fn refused(code: u16) -> Result<Value> {
    Err(Error::Status(code))
}

#[test]
fn host_challenge_binds_origin_bearer_and_key_for_two_minutes() {
    let mut service = Service::new();
    let pc = Computer::new(1);
    let other = Computer::new(1);
    assert_eq!(service.host(&pc, "host/begin", pc.machine()), refused(426));
    let answer = pc.answer(&mut service, ORIGIN);
    let elsewhere = pc.answer(&mut service, "https://other.example.test");
    assert_eq!(service.host(&pc, "host/begin", elsewhere), refused(403));
    assert_eq!(
        service.host(&other, "host/begin", answer.clone()),
        refused(403)
    );
    for key in [other.public_key(), [0; 32]] {
        let mut changed = answer.clone();
        changed["publicKey"] = STANDARD.encode(key).into();
        assert_eq!(service.host(&pc, "host/begin", changed), refused(403));
    }
    service.advance(2 * MINUTE);
    assert_eq!(service.host(&pc, "host/begin", answer), refused(403));
    let fresh = pc.answer(&mut service, ORIGIN);
    assert!(service.host(&pc, "host/begin", fresh).is_ok());
}

#[test]
fn invalid_objects_identifiers_names_and_code_flags_are_refused() {
    let mut service = Service::new();
    let pc = Computer::new(2);
    let user = service.account();
    assert_eq!(service.host(&pc, "host/challenge", json!([])), refused(400));
    assert_eq!(
        service.host(&pc, "host/poll", json!({"attempt":"bad"})),
        refused(400)
    );
    assert_eq!(
        service.host(&pc, "host/sync", json!({"serverId":"F".repeat(64)})),
        refused(400)
    );
    assert_eq!(
        service.browser(&user, "profile", json!({"id":"unused"})),
        refused(400)
    );
    assert_eq!(
        service.browser(&user, "link/nearby", json!({"client":AWAY})),
        refused(400)
    );
    let answer = pc.answer(&mut service, ORIGIN);
    for (field, val) in [
        ("name", json!(" ")),
        ("name", json!("line\nbreak")),
        ("name", json!("\u{202e}hidden")),
        ("name", json!("🤖".repeat(33))),
        ("short", json!(false)),
        ("short", Value::Null),
        ("platform", json!("other")),
        ("unknown", json!(1)),
    ] {
        let mut bad = answer.clone();
        bad[field] = val;
        assert_eq!(
            service.host(&pc, "host/begin", bad),
            refused(400),
            "{field}"
        );
    }
    let link = service.start(&pc, "  맥북  ", true, HOME);
    let preview = service
        .browser(&user, "link/inspect", json!({"code":link["code"]}))
        .unwrap();
    assert_eq!(preview["name"], "맥북");
}

#[test]
fn code_linking_works_across_clients_and_consumes_each_code_and_attempt_once() {
    let mut service = Service::new();
    let user = service.account();
    let other = service.account();
    for (n, short) in [(3, false), (4, true)] {
        let pc = Computer::new(n);
        let link = service.start(&pc, "Computer", short, AWAY);
        let code = link["code"].as_str().unwrap();
        assert_eq!(code.len(), if short { 8 } else { 12 });
        let stored: String = service
            .store
            .db
            .query_row(
                "SELECT codeHash FROM linking WHERE attempt=?",
                [link["attempt"].as_str().unwrap()],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(stored, digest(code));
        assert_eq!(service.poll(&Computer::new(n), &link), refused(404));
        assert_eq!(service.poll(&pc, &link).unwrap(), json!({"pending":true}));
        assert_eq!(
            service.browser(
                &user,
                "link/confirm",
                json!({"code":code,"fingerprint":random(32)})
            ),
            refused(409)
        );
        assert_eq!(service.confirm(&user, &link).unwrap(), json!({"ok":true}));
        assert_eq!(service.confirm(&other, &link), refused(404));
        assert_eq!(service.poll(&pc, &link).unwrap()["account"], user.account);
        assert_eq!(service.poll(&pc, &link), refused(404));
        assert_eq!(service.profile(&other)["computers"], json!([]));
    }
    assert_eq!(
        service.profile(&user)["computers"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn a_code_from_before_nearby_survives_upgrade_without_becoming_discoverable() {
    let mut service = Service::new();
    let user = service.account();
    let pc = Computer::new(14);
    // A row written by 0.8.9 has no network client and no ticket.
    let attempt = random(32);
    let code = "123456789ABC";
    service.store.db.execute(
        "INSERT INTO linking(codeHash,attempt,serverId,name,platform,publicKey,secretHash,expires)
         VALUES(?,?,?,'Mac','darwin',?,?,?)",
        params![digest(code),attempt,pc.id,STANDARD.encode(pc.public_key()),pc.bearer_hash, START+60],
    ).unwrap();
    let link = json!({"code":code,"attempt":attempt});
    assert_eq!(
        service.browser(&user, "link/nearby", json!({})).unwrap()["computers"],
        json!([])
    );
    service.confirm(&user, &link).unwrap();
    assert_eq!(service.confirm(&user, &link), refused(404));
    assert_eq!(service.poll(&pc, &link).unwrap()["account"], user.account);
    assert_eq!(service.poll(&pc, &link), refused(404));
    assert_eq!(service.profile(&user)["computers"][0]["name"], "Mac");
}

#[test]
fn nearby_lists_only_three_local_unclaimed_previews_and_enforces_ticket_lifetime() {
    let mut service = Service::new();
    let user = service.account();
    for n in 1..=3 {
        service.start(&Computer::new(n), &format!("PC {n}"), n % 2 == 0, HOME);
    }
    let local = Computer::new(4);
    let recent = service.start(&local, "PC 4", true, HOME);
    service.start(&Computer::new(5), "Elsewhere", true, AWAY);
    let found = service.browser(&user, "link/nearby", json!({})).unwrap();
    assert_eq!(found["now"], START);
    let rows = found["computers"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    for (i, machine) in rows.iter().enumerate() {
        assert_eq!(machine["name"], format!("PC {}", 4 - i));
        assert_eq!(machine["expires"], START + 5 * MINUTE);
        assert_eq!(machine.as_object().unwrap().len(), 5);
        for field in ["ticket", "name", "platform", "fingerprint", "expires"] {
            assert!(machine.get(field).is_some());
        }
    }
    let body = json!({"ticket":rows[0]["ticket"],"fingerprint":rows[0]["fingerprint"]});
    assert_eq!(
        service
            .devices
            .browser(&service.store, &user, "link/claim", body.clone(), AWAY),
        refused(404)
    );
    let mut changed = body.clone();
    changed["fingerprint"] = random(32).into();
    assert_eq!(service.browser(&user, "link/claim", changed), refused(409));
    let claimed = service.browser(&user, "link/claim", body.clone()).unwrap();
    assert_eq!(claimed["name"], "PC 4");
    assert_eq!(claimed["fingerprint"], rows[0]["fingerprint"]);
    assert_eq!(service.browser(&user, "link/claim", body), refused(404));
    assert_eq!(service.confirm(&user, &recent), refused(404));
    assert_eq!(
        service.poll(&local, &recent).unwrap()["account"],
        user.account
    );
    let pc = Computer::new(6);
    let pending = service.start(&pc, "Expiring", true, HOME);
    let next = service.browser(&user, "link/nearby", json!({})).unwrap();
    let item = &next["computers"][0];
    assert_eq!(item["name"], "Expiring");
    service.advance(5 * MINUTE);
    assert_eq!(service.confirm(&user, &pending), refused(404));
    assert_eq!(service.poll(&pc, &pending), refused(404));
    assert_eq!(
        service.browser(
            &user,
            "link/claim",
            json!({"ticket":item["ticket"],"fingerprint":item["fingerprint"]})
        ),
        refused(404)
    );
    assert_eq!(
        service.browser(&user, "link/nearby", json!({})).unwrap()["computers"],
        json!([])
    );
}

#[test]
fn the_same_server_id_in_two_accounts_keeps_separate_keys_and_bearers() {
    let mut service = Service::new();
    let first = service.account();
    let second = service.account();
    let a = Computer::new(7);
    let b = Computer::new(7);
    for (pc, user) in [(&a, &first), (&b, &second)] {
        let link = service.approve(pc, user);
        assert_eq!(service.poll(pc, &link).unwrap()["account"], user.account);
    }
    assert_eq!(
        service.profile(&first)["computers"][0]["publicKey"],
        STANDARD.encode(a.public_key())
    );
    assert_eq!(
        service.profile(&second)["computers"][0]["publicKey"],
        STANDARD.encode(b.public_key())
    );
    service.host(&a, "host/unlink", a.machine()).unwrap();
    assert_eq!(service.host(&a, "host/sync", a.machine()), refused(401));
    assert_eq!(
        service.host(&b, "host/sync", b.machine()).unwrap()["account"],
        second.account
    );
}

#[test]
fn both_confirmation_and_poll_recheck_the_account_key() {
    let mut service = Service::new();
    let user = service.account();
    let a = Computer::new(8);
    let b = Computer::new(8);
    let first = service.approve(&a, &user);
    let concurrent = service.approve(&b, &user);
    service.poll(&a, &first).unwrap();
    assert_eq!(service.poll(&b, &concurrent), refused(409));
    let changed = service.start(&b, "Other", true, HOME);
    assert_eq!(service.confirm(&user, &changed), refused(409));
    let near = service.browser(&user, "link/nearby", json!({})).unwrap();
    let item = &near["computers"][0];
    assert_eq!(
        service.browser(
            &user,
            "link/claim",
            json!({"ticket":item["ticket"],"fingerprint":item["fingerprint"]})
        ),
        refused(409)
    );
    assert_eq!(service.poll(&b, &changed).unwrap(), json!({"pending":true}));
    let same = service.approve(&a, &user);
    assert_eq!(service.poll(&a, &same).unwrap()["account"], user.account);
}

#[test]
fn replacing_a_link_or_unlinking_retires_only_that_computers_old_attempts() {
    let mut service = Service::new();
    let first = service.account();
    let second = service.account();
    let pc = Computer::new(9);
    let another = Computer::new(10);
    let old = service.approve(&pc, &first);
    service.poll(&pc, &old).unwrap();
    let stale = service.approve(&pc, &first);
    let latest = service.approve(&pc, &second);
    assert_eq!(service.poll(&pc, &stale), refused(404));
    assert_eq!(
        service.poll(&pc, &latest).unwrap()["account"],
        second.account
    );
    assert_eq!(service.profile(&first)["computers"], json!([]));
    let overlap = service.approve(&pc, &second);
    let other = service.approve(&another, &first);
    service.store.prune().unwrap();
    service.host(&pc, "host/unlink", pc.machine()).unwrap();
    assert_eq!(service.poll(&pc, &overlap), refused(404));
    assert_eq!(
        service.poll(&another, &other).unwrap()["account"],
        first.account
    );
}

#[test]
fn accepts_a_registration_signed_by_webcrypto() {
    // Public fixture from WebCrypto, generated independently of the Rust P-256 library.
    // ECDSA / SHA-256 signs the UTF-8 bytes of the challenge and returns r || s.
    let family = "0123456789012345678901234567890123456789012";
    let proof = json!({
        "name":"Browser",
        "key":"BIVd1fTUf2C__I2LBrtMTArPoz-1bok_tbrdED78syDGNb-bpMfy2n3PLgdyqmngETd_LCkI6DAx3sTMAGrpWqU",
        "signature":"NiA-U0klxQAtZ1i0MLUlff6u6L6SqwErmBQD9IZTPBTAe2J3ialg6vx_gEKW75Uf_3hJ2Q8O61JmqUx10-CjKg",
    });
    let mut service = Service::new();
    let user = service.account();
    let token = service.store.start(&user.account).unwrap().access;
    service
        .store
        .db
        .execute(
            "UPDATE sessions SET family=? WHERE accessHash=?",
            params![family, digest(&token)],
        )
        .unwrap();
    let session = service.store.authenticate(&token).unwrap();
    assert_eq!(
        service.profile(&session)["challenge"],
        "pLZAq8crJ8Itmy8VtnOMHF8-Jzqr_xl66YlC2dlulek"
    );
    assert_eq!(
        service.browser(&session, "device/register", proof).unwrap(),
        json!({"id":"YNVs_dznrT40E9gsE8mtM5RNJ8rXxoPU8qR5RMKFf9A"})
    );
}

#[test]
fn registration_survives_relogin_and_the_certificate_matches_the_desktop_wire() {
    let mut service = Service::new();
    let pc = Computer::new(11);
    let user = service.account();
    let other = service.account();
    let link = service.approve(&pc, &user);
    service.poll(&pc, &link).unwrap();
    let key = SigningKey::generate();
    let expected = digest(key.verifying_key().to_sec1_point(false));
    let proof = registration(&key, &user);
    assert_eq!(
        service.profile(&user)["challenge"],
        digest(format!("mighty-device-v1.{}", user.family))
    );
    assert_eq!(
        service.browser(&other, "device/register", proof.clone()),
        refused(403)
    );
    assert_eq!(
        service.browser(&user, "certificate", pc.machine()),
        refused(404)
    );
    assert_eq!(
        service
            .browser(&user, "device/register", proof.clone())
            .unwrap(),
        json!({"id":expected})
    );
    // A concurrent request authenticated before the first registration cannot replace
    // this session's key. The candidate device must also roll back.
    let race = registration(&SigningKey::generate(), &user);
    assert_eq!(
        service.browser(&user, "device/register", race),
        refused(409)
    );

    // Issue a fresh session and register the same device, then reload its stored binding.
    let tokens = service.store.start(&user.account).unwrap();
    let second = service.store.authenticate(&tokens.access).unwrap();
    let device = registration(&key, &second);
    service.browser(&second, "device/register", device).unwrap();
    let mut attached = service.store.authenticate(&tokens.access).unwrap();
    assert_eq!(attached.device.as_deref(), Some(expected.as_str()));
    let profile = service.profile(&attached);
    assert_eq!(profile["devices"].as_array().unwrap().len(), 1);
    assert_eq!(profile["device"], expected);
    assert_eq!(profile["devices"][0]["name"], "브라우저");
    assert_eq!(profile["devices"][0]["seen"], START * 1000);
    assert_eq!(profile["computers"][0]["lastSeen"], START * 1000);
    assert_eq!(
        profile["computers"][0]["fingerprint"],
        digest(pc.public_key())
    );
    let alternate = registration(&SigningKey::generate(), &attached);
    assert_eq!(
        service.browser(&attached, "device/register", alternate),
        refused(409)
    );
    assert_eq!(
        service.browser(&attached, "certificate", Computer::new(12).machine()),
        refused(404)
    );
    let cert = service
        .browser(&attached, "certificate", pc.machine())
        .unwrap();
    let (payload, raw_signature) = cert["certificate"]
        .as_str()
        .unwrap()
        .split_once('.')
        .unwrap();
    let issuer =
        VerifyingKey::from_sec1_bytes(&URL64.decode(link["issuer"].as_str().unwrap()).unwrap())
            .unwrap();
    let signature = Signature::from_slice(&URL64.decode(raw_signature).unwrap()).unwrap();
    issuer
        .verify(
            format!("mighty-web-cert-v1.{payload}").as_bytes(),
            &signature,
        )
        .unwrap();
    let claims = URL64.decode(payload).unwrap();
    let point = proof["key"].as_str().unwrap();
    let expires = START + CERTIFICATE_LIFE;
    let json = format!(
        r#"{{"v":1,"account":"{}","device":"{}","session":"{}","serverId":"{}","key":"{}","iat":{},"exp":{}}}"#,
        attached.account, expected, attached.family, pc.id, point, START, expires
    );
    assert_eq!(claims, json.as_bytes());
    assert_eq!(cert["expires"], expires);
    attached.expires = START + 60;
    assert_eq!(
        service
            .browser(&attached, "certificate", pc.machine())
            .unwrap()["expires"],
        START + 60
    );
    service.store.revoke(&attached.account, &expected).unwrap();
    assert_eq!(
        service.browser(&attached, "certificate", pc.machine()),
        refused(403)
    );
    let again = service.login(&user.account);
    assert_eq!(
        service.browser(&again, "device/register", registration(&key, &again)),
        refused(403)
    );
}

#[test]
fn a_certificate_is_only_for_a_computer_of_the_same_account() {
    let mut service = Service::new();
    let owner = service.account();
    let pc = Computer::new(14);
    let link = service.approve(&pc, &owner);
    service.poll(&pc, &link).unwrap();
    for (account, expected) in [
        (owner.account, None),
        (service.account().account, Some(404)),
    ] {
        let access = service.store.start(&account).unwrap().access;
        let user = service.store.authenticate(&access).unwrap();
        let proof = registration(&SigningKey::generate(), &user);
        service.browser(&user, "device/register", proof).unwrap();
        let user = service.store.authenticate(&access).unwrap();
        let answer = service.browser(&user, "certificate", pc.machine());
        assert_eq!(answer.err(), expected.map(Error::Status));
    }
}

#[test]
fn revoking_a_browser_in_one_account_leaves_it_in_another() {
    let mut service = Service::new();
    let key = SigningKey::generate();
    let accounts = [service.account().account, service.account().account];
    let [mine, theirs] = accounts.map(|account| {
        let access = service.store.start(&account).unwrap().access;
        let user = service.store.authenticate(&access).unwrap();
        let device = service
            .browser(&user, "device/register", registration(&key, &user))
            .unwrap();
        (account, access, device["id"].as_str().unwrap().to_owned())
    });
    assert_eq!(mine.2, theirs.2, "one browser key is one device id");
    service.store.revoke(&mine.0, &mine.2).unwrap();
    assert!(service.store.authenticate(&mine.1).is_err());
    let other = service.store.authenticate(&theirs.1).unwrap();
    assert_eq!(service.profile(&other)["devices"][0]["id"], theirs.2);
}

#[test]
fn first_host_poll_and_sync_include_only_this_accounts_revocations() {
    let mut service = Service::new();
    let owner = service.account();
    let other = service.account();
    for user in [&owner, &other] {
        let proof = registration(&SigningKey::generate(), user);
        let device = service.browser(user, "device/register", proof).unwrap();
        service
            .store
            .revoke(&user.account, device["id"].as_str().unwrap())
            .unwrap();
    }
    let user = service.login(&owner.account);
    let pc = Computer::new(13);
    let link = service.approve(&pc, &user);
    let mut poll = service.poll(&pc, &link).unwrap();
    assert_eq!(poll["pending"], false);
    assert_eq!(poll["account"], user.account);
    assert_eq!(poll["issuer"], link["issuer"]);
    assert_eq!(poll["devices"].as_array().unwrap().len(), 1);
    assert_eq!(poll["sessions"], json!([owner.family]));
    poll.as_object_mut().unwrap().remove("pending");
    assert_eq!(service.host(&pc, "host/sync", pc.machine()).unwrap(), poll);
    service.advance(CERTIFICATE_LIFE);
    poll["sessions"] = json!([]);
    assert_eq!(service.host(&pc, "host/sync", pc.machine()).unwrap(), poll);
}
