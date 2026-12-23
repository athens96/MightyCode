use super::*;
use openssl::{
    bn::BigNumContext,
    ec::{EcGroup, EcKey, PointConversionForm},
    hash::MessageDigest,
    nid::Nid,
    pkey::{Id, PKey, Private},
    rsa::Rsa,
    sign::Signer,
};
use serde_cbor_2::Value::{Bytes, Integer, Map, Text};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

const ORIGIN: &str = "https://studio.example.test";
const RP: &str = "studio.example.test";

// Same wire format as the original service's test/passkey.ts. Construct
// COSE keys independently and sign real authenticator data.
type Sign = Box<dyn Fn(&[u8]) -> Vec<u8>>;

struct Authenticator {
    sign: Sign,
    cose: Vec<u8>,
    id: String,
}

fn signer(key: PKey<Private>, digest: MessageDigest) -> Sign {
    Box::new(move |data| {
        let mut signer = if key.id() == Id::ED25519 {
            Signer::new_without_digest(&key)
        } else {
            Signer::new(digest, &key)
        }
        .unwrap();
        signer.sign_oneshot_to_vec(data).unwrap()
    })
}

impl Authenticator {
    fn new(algorithm: i64) -> Self {
        let (sign, mut fields) = match algorithm {
            -7 | -35 => {
                let (nid, curve, len, hash) = if algorithm == -7 {
                    (Nid::X9_62_PRIME256V1, 1, 32, MessageDigest::sha256())
                } else {
                    (Nid::SECP384R1, 2, 48, MessageDigest::sha384())
                };
                let group = EcGroup::from_curve_name(nid).unwrap();
                let key = EcKey::generate(&group).unwrap();
                let data = key
                    .public_key()
                    .to_bytes(
                        &group,
                        PointConversionForm::UNCOMPRESSED,
                        &mut BigNumContext::new().unwrap(),
                    )
                    .unwrap();
                (
                    signer(PKey::from_ec_key(key).unwrap(), hash),
                    vec![
                        (1, Integer(2)),
                        (-1, Integer(curve)),
                        (-2, Bytes(data[1..=len].to_vec())),
                        (-3, Bytes(data[1 + len..].to_vec())),
                    ],
                )
            }
            -8 => {
                let key = PKey::generate_ed25519().unwrap();
                let public = key.raw_public_key().unwrap();
                (
                    signer(key, MessageDigest::null()),
                    vec![(1, Integer(1)), (-1, Integer(6)), (-2, Bytes(public))],
                )
            }
            -257 => {
                let key = Rsa::generate(2048).unwrap();
                let fields = vec![
                    (1, Integer(3)),
                    (-1, Bytes(key.n().to_vec())),
                    (-2, Bytes(key.e().to_vec())),
                ];
                (
                    signer(PKey::from_rsa(key).unwrap(), MessageDigest::sha256()),
                    fields,
                )
            }
            -48 => {
                use ml_dsa::{Keypair, MlDsa44, Signer, SigningKey};
                let key = SigningKey::<MlDsa44>::from_seed(&rand::random::<[u8; 32]>().into());
                let public = key.verifying_key().encode().to_vec();
                let sign: Sign = Box::new(move |data| key.sign(data).encode().to_vec());
                (sign, vec![(1, Integer(7)), (-1, Bytes(public))])
            }
            _ => panic!("unexpected algorithm"),
        };
        fields.push((3, Integer(algorithm.into())));
        let cose = Map(fields.into_iter().map(|(k, v)| (Integer(k), v)).collect());
        Self {
            sign,
            cose: serde_cbor_2::to_vec(&cose).unwrap(),
            id: random(32),
        }
    }

    fn client(options: &Value, kind: &str, origin: &str) -> Vec<u8> {
        serde_json::to_vec(&json!({
            "type":kind, "origin":origin, "challenge":options["challenge"], "crossOrigin":false,
        }))
        .unwrap()
    }

    fn registration(&self, options: &Value) -> Value {
        let id = B64.decode(&self.id).unwrap();
        let mut auth = Sha256::digest(options["rp"]["id"].as_str().unwrap().as_bytes()).to_vec();
        auth.push(0x45); // attested credential data, user verified and present
        auth.extend([0; 20]); // counter, AAGUID
        auth.extend((id.len() as u16).to_be_bytes());
        auth.extend(id);
        auth.extend(&self.cose);
        let attestation = Map(BTreeMap::from([
            (Text("fmt".into()), Text("none".into())),
            (Text("attStmt".into()), Map(BTreeMap::new())),
            (Text("authData".into()), Bytes(auth)),
        ]));
        json!({
            "id":self.id, "rawId":self.id, "type":"public-key", "clientExtensionResults":{},
            "response":{
                "clientDataJSON":B64.encode(Self::client(options, "webauthn.create", ORIGIN)),
                "attestationObject":B64.encode(serde_cbor_2::to_vec(&attestation).unwrap()),
            },
        })
    }

    fn login(&self, options: &Value, account: &str, counter: u32) -> Value {
        self.assertion(options, account, counter, 0x05, ORIGIN, RP)
    }

    fn assertion(
        &self,
        options: &Value,
        account: &str,
        counter: u32,
        flags: u8,
        origin: &str,
        rp: &str,
    ) -> Value {
        let client = Self::client(options, "webauthn.get", origin);
        let mut auth = Sha256::digest(rp).to_vec();
        auth.push(flags);
        auth.extend(counter.to_be_bytes());
        let mut data = auth.clone();
        data.extend(Sha256::digest(&client));
        let signature = (self.sign)(&data);
        json!({
            "id":self.id, "rawId":self.id, "type":"public-key", "clientExtensionResults":{},
            "response":{
                "clientDataJSON":B64.encode(client), "authenticatorData":B64.encode(auth),
                "signature":B64.encode(signature), "userHandle":account,
            },
        })
    }
}

fn client(address: &str) -> Client {
    Client::new(address)
}

fn setup() -> (Store, Passkeys) {
    (
        Store::open(":memory:").unwrap(),
        Passkeys::new(ORIGIN).unwrap(),
    )
}

fn signup(db: &Store, keys: &mut Passkeys, auth: &Authenticator) -> (String, Tokens, String) {
    let (ticket, options) = keys
        .begin(db, "register/options", json!({}), &client("owner"))
        .unwrap();
    assert_eq!(options["rp"]["id"], RP);
    assert_eq!(
        options["authenticatorSelection"]["userVerification"],
        "required"
    );
    assert_eq!(options["authenticatorSelection"]["residentKey"], "required");
    let (tokens, code) = keys
        .register(db, &ticket, auth.registration(&options))
        .unwrap();
    let account = db.authenticate(&tokens.access).unwrap().account;
    assert_eq!(options["user"]["id"], account);
    (account, tokens, code)
}

fn begin_login(db: &Store, keys: &mut Passkeys) -> (String, Value) {
    let (ticket, options) = keys
        .begin(db, "login/options", json!({}), &client("owner"))
        .unwrap();
    assert_eq!(options["rpId"], RP);
    assert_eq!(options["userVerification"], "required");
    (ticket, options)
}

#[test]
fn registration_preserves_cose_and_login_advances_the_counter_once() {
    let (db, mut keys) = setup();
    let auth = Authenticator::new(-7);
    let (account, _, code) = signup(&db, &mut keys, &auth);
    let (key, hash): (String, String) = db
        .db
        .query_row(
            "SELECT publicKey,recovery FROM accounts WHERE id=? AND passkey=?",
            params![account, auth.id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(key, B64.encode(&auth.cose));
    assert_eq!(hash, digest(code));
    let (ticket, options) = begin_login(&db, &mut keys);
    let response = auth.login(&options, &account, 1);
    let signed = keys.login(&db, &ticket, response.clone()).unwrap();
    assert_eq!(db.authenticate(&signed.access).unwrap().account, account);
    assert!(matches!(keys.login(&db, &ticket, response), Err(DENIED)));
    let (ticket, options) = begin_login(&db, &mut keys);
    assert!(matches!(
        keys.login(&db, &ticket, auth.login(&options, &account, 1)),
        Err(DENIED)
    ));
    let (ticket, options) = begin_login(&db, &mut keys);
    keys.login(&db, &ticket, auth.login(&options, &account, 2))
        .unwrap();
    let (ticket, options) = keys
        .begin(&db, "register/options", json!({}), &client("other"))
        .unwrap();
    assert!(matches!(
        keys.register(&db, &ticket, auth.registration(&options)),
        Err(Error::Status(409))
    ));
}

#[test]
fn advertises_and_registers_the_original_servers_credential_types() {
    let (db, mut keys) = setup();
    let (_, options) = keys
        .begin(&db, "register/options", json!({}), &client("owner"))
        .unwrap();
    assert_eq!(
        options["authenticatorSelection"]["requireResidentKey"],
        true
    );
    assert_eq!(options["attestation"], "none");
    assert_eq!(options["user"]["displayName"], "");
    assert_eq!(options["excludeCredentials"], json!([]));
    assert_eq!(options["extensions"], json!({"credProps":true}));
    assert_eq!(options["hints"], json!([]));
    let algs: Vec<_> = options["pubKeyCredParams"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["alg"].as_i64().unwrap())
        .collect();
    assert_eq!(algs, [-48, -35, -8, -7, -257]);
    for algorithm in algs {
        let auth = Authenticator::new(algorithm);
        let (account, _, _) = signup(&db, &mut keys, &auth);
        let (ticket, options) = begin_login(&db, &mut keys);
        let signed = keys
            .login(&db, &ticket, auth.login(&options, &account, 1))
            .unwrap();
        assert_eq!(db.authenticate(&signed.access).unwrap().account, account);
    }
}

#[test]
fn existing_keys_including_synced_passkeys_need_no_re_registration() {
    let (db, mut keys) = setup();
    for algorithm in ALGORITHMS {
        let auth = Authenticator::new(algorithm);
        let account = random(32);
        db.db
            .execute(
                "INSERT INTO accounts VALUES(?,?,?,?,0)",
                params![account, random(32), auth.id, B64.encode(&auth.cose)],
            )
            .unwrap();
        for flags in [0x05, 0x0d, 0x1d] {
            let (ticket, options) = begin_login(&db, &mut keys);
            let response = auth.assertion(&options, &account, 0, flags, ORIGIN, RP);
            let signed = keys.login(&db, &ticket, response).unwrap();
            assert_eq!(db.authenticate(&signed.access).unwrap().account, account);
        }
    }
}

#[test]
fn recovery_replaces_one_key_and_revokes_only_that_accounts_old_access() {
    let (db, mut keys) = setup();
    let original = Authenticator::new(-7);
    let (owner, old_tokens, code) = signup(&db, &mut keys, &original);
    let (other, other_tokens, _) = signup(&db, &mut keys, &Authenticator::new(-7));
    for account in [&owner, &other] {
        db.db
            .execute(
                "INSERT INTO devices VALUES(?,'device','phone','key',0,NULL)",
                [account],
            )
            .unwrap();
        db.db.execute(
            "INSERT INTO linking(codeHash,attempt,serverId,name,platform,publicKey,secretHash,expires,account)
             VALUES(?1,?1,'id','machine','linux','key','secret',4000000000,?1)",
            [account],
        ).unwrap();
    }
    let begin = |keys: &mut Passkeys| {
        keys.begin(
            &db,
            "recover/options",
            json!({"code":code}),
            &client("owner"),
        )
    };
    let (ticket, options) = begin(&mut keys).unwrap();
    let (concurrent, pending) = begin(&mut keys).unwrap();
    assert_eq!(options["user"]["id"], owner);
    let replacement = Authenticator::new(-7);
    let (tokens, next_code) = keys
        .register(&db, &ticket, replacement.registration(&options))
        .unwrap();
    assert_ne!(code, next_code);
    assert_eq!(db.authenticate(&tokens.access).unwrap().account, owner);
    assert!(matches!(begin(&mut keys), Err(DENIED)));
    let stale = Authenticator::new(-7);
    assert!(matches!(
        keys.register(&db, &concurrent, stale.registration(&pending)),
        Err(DENIED)
    ));
    assert!(matches!(db.authenticate(&old_tokens.access), Err(DENIED)));
    assert_eq!(
        db.authenticate(&other_tokens.access).unwrap().account,
        other
    );
    for query in [
        "SELECT account FROM devices WHERE revoked IS NULL",
        "SELECT account FROM linking",
    ] {
        let remaining = db
            .db
            .prepare(query)
            .unwrap()
            .query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        assert_eq!(remaining, [other.as_str()]);
    }
    let (ticket, options) = begin_login(&db, &mut keys);
    assert!(matches!(
        keys.login(&db, &ticket, original.login(&options, &owner, 1)),
        Err(DENIED)
    ));
    let (ticket, options) = begin_login(&db, &mut keys);
    keys.login(&db, &ticket, replacement.login(&options, &owner, 1))
        .unwrap();
}

#[test]
fn rejects_wrong_origin_rp_flags_signature_owner_challenge_and_google_only_accounts() {
    let (db, mut keys) = setup();
    let auth = Authenticator::new(-7);
    let (account, _, _) = signup(&db, &mut keys, &auth);
    for (flags, origin, rp) in [
        (0x01, ORIGIN, RP), // missing user verification
        (0x04, ORIGIN, RP), // missing user presence
        (0x15, ORIGIN, RP), // backed up yet not eligible
        (0x05, "https://sub.studio.example.test", RP),
        (0x05, "https://studio.example.test:444", RP),
        (0x05, ORIGIN, "example.test"),
    ] {
        let (ticket, options) = begin_login(&db, &mut keys);
        let response = auth.assertion(&options, &account, 1, flags, origin, rp);
        assert!(matches!(keys.login(&db, &ticket, response), Err(DENIED)));
        // A failed attempt consumes its challenge too.
        assert!(matches!(
            keys.login(&db, &ticket, auth.login(&options, &account, 1)),
            Err(DENIED)
        ));
    }
    for key in ["signature", "userHandle"] {
        let (ticket, options) = begin_login(&db, &mut keys);
        let mut response = auth.login(&options, &account, 1);
        response["response"][key] = json!(random(32));
        assert!(matches!(keys.login(&db, &ticket, response), Err(DENIED)));
    }
    let (ticket, mut options) = begin_login(&db, &mut keys);
    options["challenge"] = json!(random(32));
    assert!(matches!(
        keys.login(&db, &ticket, auth.login(&options, &account, 1)),
        Err(DENIED)
    ));
    db.db
        .execute(
            "UPDATE members SET sub='google' WHERE account=?",
            [&account],
        )
        .unwrap();
    let (ticket, options) = begin_login(&db, &mut keys);
    assert!(matches!(
        keys.login(&db, &ticket, auth.login(&options, &account, 1)),
        Err(Error::Status(403))
    ));
}

#[test]
fn validates_request_shapes_and_registration_origin_and_binds_the_credential_id() {
    let (db, mut keys) = setup();
    for (path, input) in [
        ("recover/options", json!([random(24)])),
        ("recover/options", json!({"code":random(32)})),
        ("recover/options", json!({"code":random(24),"id":"extra"})),
        ("register/options", json!({"id":"extra"})),
        ("login/options", json!([])),
    ] {
        assert!(matches!(
            keys.begin(&db, path, input, &client("owner")),
            Err(BAD_INPUT)
        ));
    }
    let auth = Authenticator::new(-7);
    let begin = |keys: &mut Passkeys| {
        keys.begin(&db, "register/options", json!({}), &client("owner"))
            .unwrap()
    };
    let (ticket, _) = begin(&mut keys);
    assert!(matches!(
        keys.register(
            &db,
            &ticket,
            json!([auth.id, auth.id, "public-key", "platform", {}, {}])
        ),
        Err(BAD_INPUT)
    ));
    let (ticket, options) = begin(&mut keys);
    let mut response = auth.registration(&options);
    response["response"] = json!(["abc", "abc", [], null, null, null]);
    assert!(matches!(
        keys.register(&db, &ticket, response),
        Err(BAD_INPUT)
    ));
    let (ticket, options) = begin_login(&db, &mut keys);
    let mut response = auth.login(&options, &random(32), 1);
    response["response"] = json!(["abc", "abc", "abc", random(32)]);
    assert!(matches!(keys.login(&db, &ticket, response), Err(BAD_INPUT)));
    let (ticket, options) = begin(&mut keys);
    let mut response = auth.registration(&options);
    response["response"]["unknown"] = json!("unexpected");
    assert!(matches!(
        keys.register(&db, &ticket, response),
        Err(BAD_INPUT)
    ));
    let (ticket, options) = begin(&mut keys);
    let mut response = auth.registration(&options);
    response["response"]["clientDataJSON"] = json!(B64.encode(Authenticator::client(
        &options,
        "webauthn.create",
        "https://different.example.test",
    )));
    assert!(matches!(keys.register(&db, &ticket, response), Err(DENIED)));
    let (ticket, options) = begin(&mut keys);
    let mut response = auth.registration(&options);
    let id = random(32);
    response["id"] = json!(id);
    response["rawId"] = json!(id);
    assert!(matches!(keys.register(&db, &ticket, response), Err(DENIED)));
}

#[test]
fn tickets_expire_and_one_busy_client_cannot_evict_others() {
    use std::sync::{
        atomic::{AtomicI64, Ordering},
        Arc,
    };
    let clock = Arc::new(AtomicI64::new(1_800_000_000));
    let now = Arc::clone(&clock);
    let db = Store::with_clock(":memory:", move || now.load(Ordering::Relaxed)).unwrap();
    let mut keys = Passkeys::new(ORIGIN).unwrap();
    let auth = Authenticator::new(-7);
    let (account, _, _) = signup(&db, &mut keys, &auth);
    let (mine, options) = begin_login(&db, &mut keys);
    for _ in 0..150 {
        for n in 0..15 {
            keys.begin(
                &db,
                "login/options",
                json!({}),
                &client(&format!("client-{n}")),
            )
            .unwrap();
        }
    }
    assert_eq!(keys.flows.len(), 1 + 15 * PER_CLIENT);
    keys.login(&db, &mine, auth.login(&options, &account, 1))
        .unwrap();
    let (first, options) = begin_login(&db, &mut keys);
    for _ in 0..PER_CLIENT {
        begin_login(&db, &mut keys);
    }
    assert!(matches!(
        keys.login(&db, &first, auth.login(&options, &account, 2)),
        Err(DENIED)
    ));
    let (latest, options) = begin_login(&db, &mut keys);
    clock.fetch_add(FLOW_LIFE, Ordering::Relaxed);
    assert!(matches!(
        keys.login(&db, &latest, auth.login(&options, &account, 2)),
        Err(DENIED)
    ));
    begin_login(&db, &mut keys);
    assert_eq!(keys.flows.len(), 1);
}

#[test]
fn rotating_through_ipv6_networks_cannot_evict_anothers_login() {
    let (db, mut keys) = setup();
    let auth = Authenticator::new(-7);
    let (account, _, _) = signup(&db, &mut keys, &auth);
    let victims = ["192.0.2.1", "2001:db8:ffff:1::1"];
    let neighbour = "2001:db8:1:1::1";
    let mut counter = 0;
    // (attacking /48s, /64s in each, victims). One /56 fits in a single /48. The many /48s could
    // fill the table three times. A neighbour in the attacked /48 outlasts a smaller crowd while
    // the table has room: in a full one, the busiest block gives up its oldest flow.
    for (blocks, networks, victims) in [
        (1, 256, &victims[..]),
        (24, 32, &victims[..]),
        (1, 64, &[neighbour][..]),
    ] {
        keys.flows.clear();
        let begin = |keys: &mut Passkeys, address: &str| {
            keys.begin(&db, "login/options", json!({}), &client(address))
                .unwrap()
        };
        // Begun before the flood, so these are the globally oldest flows.
        let logins: Vec<_> = victims.iter().map(|v| (*v, begin(&mut keys, v))).collect();
        for block in 1..=blocks {
            for network in 0..networks {
                let address = format!("2001:db8:{block:x}:{:x}::1", 0x4200 + network);
                for _ in 0..PER_CLIENT {
                    begin(&mut keys, &address);
                }
            }
            let block = client(&format!("2001:db8:{block:x}::")).block;
            let held = keys.flows.values().filter(|f| f.client.block == block);
            assert!(held.count() <= PER_BLOCK);
            assert!(keys.flows.len() <= FLOW_CAPACITY);
        }
        for (victim, (ticket, options)) in logins {
            counter += 1;
            keys.login(&db, &ticket, auth.login(&options, &account, counter))
                .unwrap_or_else(|_| panic!("{victim} lost its login to {blocks} block(s)"));
        }
    }
}

#[test]
fn ipv4_clients_share_no_block_limit() {
    let (db, mut keys) = setup();
    for n in 0..=PER_BLOCK {
        let address = format!("198.51.{}.{}", 100 + n / 256, n % 256);
        keys.begin(&db, "login/options", json!({}), &client(&address))
            .unwrap();
    }
    assert_eq!(keys.flows.len(), PER_BLOCK + 1);
}
