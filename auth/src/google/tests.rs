use super::*;
use crate::store::digest;
use serde_json::json;
use std::collections::HashMap;

const ORIGIN: &str = "https://studio.example.test";
const CLIENT: &str = r#"{"web":{"client_id":"app.apps.googleusercontent.com","client_secret":"test-secret","project_id":"fixture"}}"#;
const ID: &str = "app.apps.googleusercontent.com";
const NOW: i64 = 1_800_000_000;

fn local() -> Google {
    Google::new(CLIENT, ORIGIN)
        .unwrap()
        .with_exchange(|_| panic!("no provider exchange was expected"))
}

fn query(url: &str) -> HashMap<String, String> {
    Url::parse(url)
        .unwrap()
        .query_pairs()
        .into_owned()
        .collect()
}

fn token(nonce: &str, changes: Value) -> Value {
    let mut claims = json!({
        "iss": "https://accounts.google.com",
        "aud": ID,
        "azp": ID,
        "sub": "test-account_123",
        "email": "OWNER@Example.Test",
        "email_verified": true,
        "name": "  테\u{0}스\u{202e}트   ",
        "nonce": nonce,
        "iat": NOW,
        "exp": NOW + 3600,
    });
    claims
        .as_object_mut()
        .unwrap()
        .extend(changes.as_object().unwrap().clone());
    let payload = B64.encode(serde_json::to_vec(&claims).unwrap());
    json!({"id_token":format!("e30.{payload}.test-signature")})
}

#[test]
fn reads_cloud_download_and_web_client_but_rejects_missing_credentials() {
    assert!(Google::new(CLIENT, ORIGIN).is_ok());
    assert!(Google::new(r#"{"client_id":"id","client_secret":"secret"}"#, ORIGIN).is_ok());
    assert!(Google::new(
        r#"{"web":null,"client_id":"id","client_secret":"secret"}"#,
        ORIGIN,
    )
    .is_ok());
    for invalid in [
        "",
        "{}",
        r#"{"web":null}"#,
        r#"["id","secret"]"#,
        r#"{"web":["id","secret"]}"#,
        r#"{"web":{"client_id":"id","client_secret":""}}"#,
        r#"{"installed":{"client_id":"id","client_secret":"secret"}}"#,
    ] {
        assert!(Google::new(invalid, ORIGIN).is_err());
    }
}

#[test]
fn a_late_callback_cannot_evict_its_own_replay_marker_from_a_full_cache() {
    let google = local();
    let (url, cookie) = google.begin(None, None, NOW).unwrap();
    let state = &query(&url)["state"];
    // These callbacks all began later but finished first.
    google
        .used
        .lock()
        .unwrap()
        .extend((0..USED_CAPACITY).map(|n| (NOW + FLOW_LIFE + 1, n.to_string())));
    let now = NOW + FLOW_LIFE - 1;
    google.consume(state, &cookie, now).unwrap();
    assert!(matches!(google.consume(state, &cookie, now), Err(DENIED)));
    let used = google.used.lock().unwrap();
    assert_eq!(used.len(), USED_CAPACITY);
    assert!(used.contains(&(NOW + FLOW_LIFE, state.clone())));
}

#[test]
fn s256_matches_rfc7636_appendix_b() {
    assert_eq!(
        digest("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
        "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
    );
}

#[tokio::test]
async fn exchanges_code_with_pkce_once_and_preserves_link_and_family() {
    let google = local();
    let link = Some(random(32));
    let family = Some(random(32));
    let (start, cookie) = google.begin(link.clone(), family.clone(), NOW).unwrap();
    assert!(start.starts_with("https://accounts.google.com/o/oauth2/v2/auth?"));
    assert!(!start.contains("test-secret"));
    assert!(cookie.len() < 1024);
    let params = query(&start);
    assert_eq!(params["scope"], "openid email profile");
    assert_eq!(params["prompt"], "select_account");
    assert_eq!(params["response_type"], "code");
    assert_eq!(params["client_id"], ID);
    assert_eq!(
        params["redirect_uri"],
        format!("{ORIGIN}/api/google/callback")
    );
    assert_eq!(params["code_challenge_method"], "S256");
    let state = params["state"].clone();
    let google = google.with_exchange(move |fields| {
        let form: HashMap<_, _> = fields.iter().cloned().collect();
        assert_eq!(form["client_id"], ID);
        assert_eq!(form["client_secret"], "test-secret");
        assert_eq!(form["code"], "code-1");
        assert_eq!(form["redirect_uri"], params["redirect_uri"]);
        assert_eq!(form["grant_type"], "authorization_code");
        assert_eq!(form["code_verifier"].len(), 64);
        assert_eq!(digest(&form["code_verifier"]), params["code_challenge"]);
        Ok(token(&params["nonce"], json!({})))
    });
    let person = google
        .finish(&state, "code-1", &cookie, NOW + 15)
        .await
        .unwrap();
    assert_eq!(person.email, "owner@example.test");
    assert_eq!(person.sub, "test-account_123");
    assert_eq!(person.name.as_deref(), Some("테스트"));
    assert_eq!(person.link, link);
    assert_eq!(person.family, family);
    assert!(matches!(
        google.finish(&state, "code-1", &cookie, NOW + 16).await,
        Err(DENIED)
    ));
}

#[tokio::test]
async fn rejects_wrong_browser_corrupted_expired_or_restarted_flow_without_invalidating_owner() {
    let g = local();
    let (url, cookie) = g.begin(None, None, NOW).unwrap();
    let params = query(&url);
    let state = &params["state"];
    let (_, other) = g.begin(None, None, NOW).unwrap();
    let mut changed = B64.decode(&cookie).unwrap();
    changed[20] ^= 1;
    for invalid in ["".to_owned(), other, B64.encode(changed), "x".repeat(1025)] {
        assert!(matches!(
            g.finish(state, "ok", &invalid, NOW).await,
            Err(DENIED)
        ));
    }
    assert!(matches!(
        g.finish("wrong", "ok", &cookie, NOW).await,
        Err(DENIED)
    ));
    assert!(matches!(
        local().finish(state, "ok", &cookie, NOW).await,
        Err(DENIED)
    ));
    let (later, another_cookie) = g.begin(None, None, NOW).unwrap();
    let response = token(&params["nonce"], json!({"iss":"accounts.google.com"}));
    let g = g.with_exchange(move |_| Ok(response.clone()));
    let person = g.finish(state, "ok", &cookie, NOW + 1).await.unwrap();
    assert!(person.link.is_none() && person.family.is_none());
    assert!(matches!(
        g.finish(
            &query(&later)["state"],
            "ok",
            &another_cookie,
            NOW + FLOW_LIFE
        )
        .await,
        Err(DENIED)
    ));
}

#[tokio::test]
async fn rejects_missing_or_invalid_provider_claims_and_malformed_responses() {
    for change in [
        json!({"iss":"https://example.test"}),
        json!({"aud":"different"}),
        json!({"azp":"different"}),
        json!({"azp":null}),
        json!({"name":null}),
        json!({"sub":"incorrect sub"}),
        json!({"nonce":"no"}),
        json!({"email_verified":false}),
        json!({"email":"no-at"}),
        json!({"email":"a..b@example.com"}),
        json!({"exp":NOW}),
        json!({"iat":NOW+301}),
        json!({"sub":null}),
    ] {
        let google = local();
        let (to, cookie) = google.begin(None, None, NOW).unwrap();
        let params = query(&to);
        let answer = token(&params["nonce"], change);
        let google = google.with_exchange(move |_| Ok(answer.clone()));
        assert!(matches!(
            google.finish(&params["state"], "c", &cookie, NOW).await,
            Err(DENIED)
        ));
    }
    for answer in [
        json!({}),
        json!({"id_token":"x"}),
        json!({"id_token":"x".repeat(8193)}),
    ] {
        let google = local().with_exchange(move |_| Ok(answer.clone()));
        let (url, cookie) = google.begin(None, None, NOW).unwrap();
        assert!(google
            .finish(&query(&url)["state"], "c", &cookie, NOW)
            .await
            .is_err());
    }
}

#[tokio::test]
async fn invalid_code_and_provider_failure_both_consume_the_state() {
    let google = local();
    let (url, cookie) = google.begin(None, None, NOW).unwrap();
    let state = &query(&url)["state"];
    assert!(matches!(
        google.finish(state, "bad code", &cookie, NOW).await,
        Err(Error::Status(400))
    ));
    assert!(matches!(
        google.finish(state, "retry", &cookie, NOW).await,
        Err(DENIED)
    ));
    let (url, cookie) = google.begin(None, None, NOW).unwrap();
    let state = &query(&url)["state"];
    let google = google.with_exchange(|_| Err(BAD_GATEWAY));
    assert!(matches!(
        google.finish(state, "code", &cookie, NOW).await,
        Err(BAD_GATEWAY)
    ));
    assert!(matches!(
        google.finish(state, "retry", &cookie, NOW).await,
        Err(DENIED)
    ));
}

#[tokio::test]
async fn pending_authorizations_do_not_fill_the_one_time_cache() {
    let g = local();
    let (first, cookie) = g.begin(None, None, NOW).unwrap();
    for _ in 0..2050 {
        g.begin(None, None, NOW).unwrap();
    }
    assert!(g.used.lock().unwrap().is_empty());
    let params = query(&first);
    let answer = token(&params["nonce"], json!({}));
    let g = g.with_exchange(move |_| Ok(answer.clone()));
    let a = g.finish(&params["state"], "c", &cookie, NOW);
    let b = g.finish(&params["state"], "c", &cookie, NOW);
    let (a, b) = tokio::join!(a, b);
    assert_ne!(a.is_ok(), b.is_ok());
}
