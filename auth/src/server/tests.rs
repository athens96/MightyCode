//! Exercise redirects, cookies and the account database through the actual router.
//! Only the exchange with Google's token endpoint is replaced, at compile time.
use super::*;
use crate::{
    admin::{Admin, Service},
    devices::Devices,
    passkeys::Passkeys,
    store::{random, Store, MINUTE},
};
use axum::{body::Body, Extension};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use p256::ecdsa::SigningKey;
use p256::elliptic_curve::Generate;
use rusqlite::params;
use std::collections::BTreeMap;
use tower::ServiceExt;

const ORIGIN: &str = "https://studio.example.test";

fn local() -> App {
    with_backups(None)
}

fn with_backups(backups: Option<std::path::PathBuf>) -> App {
    let client = r#"{"web":{"client_id":"fixture","client_secret":"local"}}"#;
    let google = Google::new(client, ORIGIN).unwrap().with_exchange(|form| {
        let code = &form.iter().find(|(k,_)| k=="code").unwrap().1;
        let (sub, nonce) = code.split_once('.').ok_or(Error::Status(401))?;
        let mailbox = if sub == "recycled" { "owner" } else { sub };
        let claims = json!({
            "iss":"https://accounts.google.com", "aud":"fixture", "azp":"fixture",
            "sub":sub, "email":format!("{mailbox}@example.test"), "email_verified":true,
            "nonce":nonce, "name":format!("Person {sub}"), "exp":unix_time()+3600, "iat":unix_time(),
        });
        let payload = B64.encode(claims.to_string());
        Ok(json!({"id_token":format!("e30.{payload}.fixture")}))
    });
    let store = Store::open(":memory:").unwrap();
    let admin = Admin::new(
        &store,
        ["Owner@example.test".to_owned()],
        Service {
            started: store.now(),
            release_file: None,
            backups,
        },
    )
    .unwrap();
    let accounts = Accounts {
        store,
        admin,
        google: Some(Arc::new(google)),
        devices: Devices::new(SigningKey::generate(), ORIGIN),
        passkeys: Passkeys::new(ORIGIN).unwrap(),
        passkey_signup: false,
        pruned: 0,
    };
    App::new(accounts, ORIGIN, false).unwrap()
}

#[derive(Default, Clone)]
struct Client(BTreeMap<String, String>);
impl Client {
    async fn call(&mut self, app: &App, mut request: Request) -> Response {
        let redirect = request.method() == Method::GET;
        let cookies = self
            .0
            .iter()
            .filter(|(name, _)| !redirect || name.as_str() == "google")
            .map(|(k, v)| format!("__Host-mc-{k}={v}"))
            .collect::<Vec<_>>()
            .join("; ");
        if !cookies.is_empty() {
            request
                .headers_mut()
                .insert(header::COOKIE, cookies.parse().unwrap());
        }
        let peer: SocketAddr = "127.0.0.1:5444".parse().unwrap();
        let response = app
            .router()
            .layer(Extension(ConnectInfo(peer)))
            .oneshot(request)
            .await
            .unwrap();
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        assert_eq!(
            response.headers()[header::X_CONTENT_TYPE_OPTIONS],
            "nosniff"
        );
        for header in response.headers().get_all(header::SET_COOKIE) {
            let text = header.to_str().unwrap();
            let (kv, flags) = text.split_once("; ").unwrap();
            let (name, value) = kv
                .strip_prefix("__Host-mc-")
                .unwrap()
                .split_once('=')
                .unwrap();
            let site = if name == "google" { "Lax" } else { "Strict" };
            let age = flags
                .strip_prefix(&format!(
                    "Path=/; HttpOnly; Secure; SameSite={site}; Max-Age="
                ))
                .unwrap();
            if value.is_empty() {
                assert_eq!(age, "0");
                self.0.remove(name);
            } else {
                assert!(age.parse::<i64>().unwrap() > 0);
                self.0.insert(name.to_owned(), value.to_owned());
            }
        }
        response
    }

    async fn post(&mut self, app: &App, path: &str, body: Value, code: u16) -> Value {
        let req = Request::post(format!("/api/{path}"))
            .header(header::ORIGIN, ORIGIN)
            .header("X-Mighty-Web", "1")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        let res = self.call(app, req).await;
        assert_eq!(res.status().as_u16(), code, "{path}");
        assert_eq!(res.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN], ORIGIN);
        assert_eq!(res.headers()[header::VARY], "Origin");
        let body: Value =
            serde_json::from_slice(&to_bytes(res.into_body(), LIMIT).await.unwrap()).unwrap();
        if code != 200 {
            assert_eq!(body, json!({"error":code}));
        }
        body
    }

    async fn start(&mut self, app: &App, subject: &str) -> String {
        let body = self.post(app, "google/start", json!({}), 200).await;
        let url = url::Url::parse(body["url"].as_str().unwrap()).unwrap();
        assert_eq!(url.host_str(), Some("accounts.google.com"));
        assert!(self.0.contains_key("google"));
        let params: BTreeMap<_, _> = url.query_pairs().into_owned().collect();
        format!(
            "state={}&code={subject}.{}",
            params["state"], params["nonce"]
        )
    }

    async fn callback(&mut self, app: &App, query: &str, expected: &str) {
        let request = Request::get(format!("/api/google/callback?{query}"))
            .body(Body::empty())
            .unwrap();
        let res = self.call(app, request).await;
        assert_eq!(res.status(), StatusCode::SEE_OTHER);
        assert_eq!(
            res.headers()[header::LOCATION],
            format!("/#signin={expected}")
        );
        assert!(!self.0.contains_key("google"));
        assert!(to_bytes(res.into_body(), LIMIT).await.unwrap().is_empty());
    }

    async fn login(&mut self, app: &App, subject: &str, expected: &str) {
        let query = self.start(app, subject).await;
        self.callback(app, &query, expected).await;
    }
    async fn profile(&mut self, app: &App) -> Value {
        self.post(app, "profile", json!({}), 200).await
    }

    async fn existing_account(&mut self, app: &App, fresh_seconds_ago: i64) -> String {
        let account = random(32);
        let lock = app.accounts.lock().await;
        let store = &lock.store;
        store
            .db
            .execute(
                "INSERT INTO accounts VALUES(?,?,?,'key',0)",
                params![account, random(32), random(32)],
            )
            .unwrap();
        let pair = store.start(&account).unwrap();
        store
            .db
            .execute(
                "UPDATE sessions SET fresh=fresh-? WHERE account=?",
                params![fresh_seconds_ago, account],
            )
            .unwrap();
        self.0.insert("access".into(), pair.access);
        self.0.insert("refresh".into(), pair.refresh);
        account
    }
}

#[tokio::test]
async fn approval_signup_modes_and_operator_controls_round_trip() {
    let app = local();
    let mut owner = Client::default();
    let mut guest = Client::default();
    owner.login(&app, "owner", "ok").await;
    let me = owner.profile(&app).await;
    assert_eq!(me["admin"], true);
    assert_eq!(me["email"], "owner@example.test");
    guest.login(&app, "guest", "pending").await;
    let waiting = guest.profile(&app).await;
    assert_eq!(waiting["status"], "pending");
    assert_eq!(waiting["admin"], false);
    guest
        .post(&app, "certificate", json!({"serverId":"a".repeat(64)}), 403)
        .await;
    guest.post(&app, "admin/accounts", json!({}), 403).await;
    let list = owner.post(&app, "admin/accounts", json!({}), 200).await;
    let id = &waiting["account"];
    assert_eq!(list["accounts"][0]["id"], *id);
    owner
        .post(
            &app,
            "admin/account",
            json!({"id":me["account"],"action":"block"}),
            409,
        )
        .await;
    owner
        .post(
            &app,
            "admin/account",
            json!({"id":id,"action":"approve"}),
            200,
        )
        .await;
    assert_eq!(guest.profile(&app).await["status"], "active");
    guest.post(&app, "admin/overview", json!({}), 403).await;
    owner
        .post(
            &app,
            "admin/account",
            json!({"id":id,"action":"block"}),
            200,
        )
        .await;
    guest.post(&app, "profile", json!({}), 401).await;
    guest.login(&app, "guest", "blocked").await;
    owner
        .post(
            &app,
            "admin/account",
            json!({"id":id,"action":"unblock"}),
            200,
        )
        .await;
    guest.login(&app, "guest", "ok").await;
    owner
        .post(
            &app,
            "admin/account",
            json!({"id":id,"action":"signout"}),
            200,
        )
        .await;
    guest.post(&app, "refresh", json!({}), 401).await;
    let mut visitor = Client::default();
    owner
        .post(&app, "admin/signup", json!({"mode":"closed"}), 200)
        .await;
    visitor.login(&app, "visitor", "closed").await;
    assert!(!visitor.0.contains_key("access"));
    owner
        .post(&app, "admin/signup", json!({"mode":"open"}), 200)
        .await;
    visitor.login(&app, "visitor", "ok").await;
    owner
        .post(&app, "admin/signup", json!({"mode":"invalid"}), 400)
        .await;
    owner
        .post(
            &app,
            "admin/account",
            json!({"id":id,"action":"delete"}),
            400,
        )
        .await;
    owner
        .post(
            &app,
            "admin/account",
            json!({"id":id,"action":"delete","confirm":true}),
            200,
        )
        .await;
    let stats = owner.post(&app, "admin/overview", json!({}), 200).await;
    assert_eq!(
        stats["accounts"],
        json!({"total":2,"active":2,"pending":0,"blocked":0})
    );
    assert_eq!(stats["signup"], "open");
    assert_eq!(stats["events"]["denied"], 2);
    assert!(stats["runtime"].as_str().unwrap().starts_with("Rust"));
}

#[tokio::test]
async fn callbacks_bind_the_initiating_browser_and_revoke_only_the_replaced_login() {
    let app = local();
    let mut owner = Client::default();
    let mut stranger = Client::default();
    let query = owner.start(&app, "owner").await;
    let mut replay = owner.clone();
    stranger.callback(&app, &query, "failed").await;
    owner.callback(&app, &query, "ok").await;
    replay.callback(&app, &query, "failed").await;
    stranger
        .callback(&app, "error=access_denied&state=unused", "cancelled")
        .await;
    assert!(replay.0.is_empty());
    let mut old = owner.clone();
    let mut independent = Client::default();
    independent.login(&app, "owner", "ok").await;
    owner.login(&app, "owner", "ok").await;
    assert_ne!(owner.0["refresh"], old.0["refresh"]);
    old.post(&app, "profile", json!({}), 401).await;
    old.post(&app, "refresh", json!({}), 401).await;
    assert_eq!(independent.profile(&app).await["admin"], true);
    stranger.login(&app, "recycled", "pending").await;
    assert_eq!(stranger.profile(&app).await["admin"], false);
    assert_eq!(owner.profile(&app).await["admin"], true);
}

#[tokio::test]
async fn only_a_recent_live_passkey_session_can_link_an_unused_google_account() {
    let app = local();
    let mut user = Client::default();
    let mut other = Client::default();
    let account = user.existing_account(&app, 0).await;
    assert_eq!(user.profile(&app).await["google"], false);
    other.login(&app, "other", "pending").await;
    user.login(&app, "other", "taken").await;
    assert_eq!(user.profile(&app).await["account"], account);
    user.login(&app, "person", "ok").await;
    let linked = user.profile(&app).await;
    assert_eq!(linked["account"], account);
    assert_eq!(linked["google"], true);
    let mut again = Client::default();
    again.login(&app, "person", "ok").await;
    assert_eq!(again.profile(&app).await["account"], account);

    let mut stale = Client::default();
    stale.existing_account(&app, 5 * MINUTE + 1).await;
    stale.post(&app, "refresh", json!({}), 200).await;
    stale.post(&app, "google/start", json!({}), 403).await;
    stale
        .post(&app, "delete", json!({"confirm":true}), 403)
        .await;
    let mut cancelled = Client::default();
    let id = cancelled.existing_account(&app, 0).await;
    let query = cancelled.start(&app, "new").await;
    cancelled.post(&app, "logout", json!({}), 200).await;
    cancelled.callback(&app, &query, "failed").await;
    let accounts = app.accounts.lock().await;
    let linked: bool = accounts
        .store
        .db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM members WHERE account=? AND sub IS NOT NULL)",
            [id],
            |r| r.get(0),
        )
        .unwrap();
    assert!(!linked);
}

#[tokio::test]
async fn an_account_waiting_for_approval_can_still_delete_itself() {
    let app = local();
    let mut guest = Client::default();
    guest.login(&app, "guest", "pending").await;
    guest
        .post(&app, "delete", json!({"confirm":true}), 200)
        .await;
    let accounts = app.accounts.lock().await;
    let left: i64 = accounts
        .store
        .db
        .query_row("SELECT COUNT(*) FROM accounts", [], |r| r.get(0))
        .unwrap();
    assert_eq!(left, 0);
}

#[tokio::test]
async fn a_second_browser_cannot_replace_the_google_account_linked_meanwhile() {
    let app = local();
    let mut first = Client::default();
    let account = first.existing_account(&app, 0).await;
    let pair = app.accounts.lock().await.store.start(&account).unwrap();
    let mut second = Client::default();
    second.0.insert("access".into(), pair.access);
    second.0.insert("refresh".into(), pair.refresh);
    let late = second.start(&app, "intruder").await;
    first.login(&app, "person", "ok").await;
    second.callback(&app, &late, "taken").await;
    let mut again = Client::default();
    again.login(&app, "person", "ok").await;
    assert_eq!(again.profile(&app).await["account"], account);
}

#[tokio::test]
async fn account_routes_keep_browser_and_host_headers_separate() {
    let app = local();
    let mut user = Client::default();
    user.existing_account(&app, 0).await;
    for name in ["register/options", "recover/options", "register"] {
        user.post(&app, name, json!({}), 404).await;
    }
    user.post(&app, "login/options", json!({}), 200).await;
    let req = Request::post("/api/profile")
        .header(header::ORIGIN, ORIGIN)
        .header("X-Mighty-Web", "1")
        .header("X-Mighty-Account", random(32))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from("{}"))
        .unwrap();
    assert_eq!(user.call(&app, req).await.status(), StatusCode::FORBIDDEN);
    for name in ["origin", "cookie", "sec-fetch-site"] {
        let req = Request::post("/api/host/challenge")
            .header(name, ORIGIN)
            .header(header::AUTHORIZATION, format!("Bearer {}", random(32)))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from("{}"))
            .unwrap();
        let response = Client::default().call(&app, req).await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        assert!(!response
            .headers()
            .contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN));
    }
}

#[tokio::test]
async fn a_call_is_json_of_at_most_32_kib() {
    let app = local();
    let padded = |length: usize| format!("{{}}{}", " ".repeat(length - 2));
    for (kind, body, status) in [
        ("application/json; charset=utf-8", padded(LIMIT), 200),
        ("application/json", padded(LIMIT + 1), 413),
        ("text/plain", padded(2), 415),
    ] {
        let request = Request::post("/api/login/options")
            .header(header::ORIGIN, ORIGIN)
            .header("X-Mighty-Web", "1")
            .header(header::CONTENT_TYPE, kind)
            .body(Body::from(body))
            .unwrap();
        let response = Client::default().call(&app, request).await;
        assert_eq!(response.status().as_u16(), status, "{kind}");
    }
}

#[tokio::test]
async fn a_header_sent_twice_is_refused_rather_than_read_once() {
    let app = local();
    for (name, second) in [
        ("origin", "https://another.example.test"),
        ("sec-fetch-site", "cross-site"),
        ("x-mighty-account", "another"),
    ] {
        let first = match name {
            "origin" => ORIGIN,
            "sec-fetch-site" => "same-origin",
            _ => "one",
        };
        let mut request = Request::post("/api/login/options")
            .header("X-Mighty-Web", "1")
            .header(header::CONTENT_TYPE, "application/json")
            .header(name, first)
            .header(name, second);
        if name != "origin" {
            request = request.header(header::ORIGIN, ORIGIN);
        }
        let request = request.body(Body::from("{}")).unwrap();
        let response = Client::default().call(&app, request).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{name}");
    }
}

#[tokio::test]
async fn health_stays_ok_when_the_backup_is_late_or_missing() {
    let folder = tempfile::tempdir().unwrap();
    let copy = std::fs::File::create(folder.path().join("private-name.sqlite")).unwrap();
    copy.set_modified(std::time::UNIX_EPOCH).unwrap();
    for (backups, state) in [(None, "none"), (Some(folder.path().to_owned()), "late")] {
        let request = Request::get("/healthz").body(Body::empty()).unwrap();
        let app = with_backups(backups);
        let response = Client::default().call(&app, request).await;
        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), LIMIT).await.unwrap();
        // The deploy scripts look for this text. Nothing else about the backup is public.
        assert!(std::str::from_utf8(&body).unwrap().contains(r#""ok":true"#));
        let body: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(body, json!({"ok":true,"backup":state}));
    }
}

#[tokio::test]
async fn refused_calls_are_counted_in_memory_then_persisted_in_batches() {
    let app = local();
    let mut client = Client::default();
    for i in 0..1000 {
        client
            .post(
                &app,
                "login/options",
                json!({}),
                if i < 20 { 200 } else { 429 },
            )
            .await;
    }
    for _ in 0..50 {
        client.post(&app, "profile", json!({}), 401).await;
    }
    {
        let accounts = app.accounts.lock().await;
        let stats = accounts.admin.overview(&accounts.store).unwrap();
        assert_eq!(stats["events"]["denied"], 50);
        assert_eq!(stats["events"]["rateLimit"], 980);
    }
    app.flush().await.unwrap();
    let accounts = app.accounts.lock().await;
    let (rows, total): (u32, u32) = accounts
        .store
        .db
        .query_row("SELECT count(*),sum(n) FROM refusals", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap();
    assert!(rows < 10);
    assert_eq!(total, 1030);
}
