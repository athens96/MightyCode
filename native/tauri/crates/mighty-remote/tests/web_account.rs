//! The platform JSON transport, real P-256 signatures, device leases and an on-disk profile.
mod support;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use mighty_remote::web::{Access, Admission, Approval, Approve, Refusal};
use serde_json::{Value, json};
use std::sync::Arc;
use support::web_link::*;

/// The prompts the person here saw, in order, with the virtual time each opened and closed and how many were open at once.
#[derive(Default)]
struct Person {
    seen: std::sync::Mutex<Vec<(Approval, tokio::time::Instant)>>,
    closed: std::sync::Mutex<Vec<tokio::time::Instant>>,
    open: std::sync::atomic::AtomicUsize,
    most: std::sync::atomic::AtomicUsize,
}
impl Person {
    /// Answers each prompt after `think`, allowing only `allow` (by device id; `None` allows every one).
    fn asks(self: &Arc<Self>, think: std::time::Duration, allow: Option<String>) -> Approve {
        let person = self.clone();
        Arc::new(move |approval: Approval| {
            let (person, allow) = (person.clone(), allow.clone());
            Box::pin(async move {
                use std::sync::atomic::Ordering::SeqCst;
                let yes = allow.is_none_or(|device| approval.device.as_deref() == Some(device.as_str()));
                person.seen.lock().unwrap().push((approval, tokio::time::Instant::now()));
                let now_open = person.open.fetch_add(1, SeqCst) + 1;
                person.most.fetch_max(now_open, SeqCst);
                tokio::time::sleep(think).await;
                person.open.fetch_sub(1, SeqCst);
                person.closed.lock().unwrap().push(tokio::time::Instant::now());
                yes
            })
        })
    }
}

/// MC-511 S3 / MC-513: a second browser on the account copies the owner's name ("Web · " + the first 6 characters of its device id,
/// as the web names itself). The prompts open one after the other, and each carries the device id this computer derived from the
/// browser's own key, so the two are told apart; the owner's "Allow" is no longer thrown away when the other is let in.
#[tokio::test(start_paused = true)]
async fn two_browsers_with_one_name_are_asked_one_at_a_time_each_by_its_own_key() {
    let h = Host::new();
    h.link().await;
    let (_, owner_device) = h.browser(2, 7, "x");
    let shown = format!("Web · {}", &owner_device[..6]);
    let (owner_input, _) = h.browser(2, 7, &shown);
    let (other_input, other_device) = h.browser(3, 11, &shown);
    assert_ne!(owner_device, other_device);
    let (owner, other) = (h.pending(&owner_input), h.pending(&other_input));
    let person = Arc::new(Person::default());
    let ask = person.asks(std::time::Duration::from_secs(5), None);
    let (a, b) = tokio::join!(h.access.approve(owner, &ask), h.access.approve(other, &ask));
    assert_eq!(person.most.load(std::sync::atomic::Ordering::SeqCst), 1, "one prompt at a time");
    let seen = person.seen.lock().unwrap();
    assert_eq!(seen.len(), 2);
    assert_eq!(seen[0].0.name, seen[1].0.name, "the names are the same");
    assert_eq!(seen[0].0.device.as_deref(), Some(owner_device.as_str()), "first come, first asked");
    assert_eq!(seen[1].0.device.as_deref(), Some(other_device.as_str()));
    assert!(seen[1].1 >= person.closed.lock().unwrap()[0], "the second prompt opens once the first is answered");
    // Both were allowed, and neither answer was thrown away.
    let (a, b) = (a.unwrap().0, b.unwrap().0);
    assert_eq!((a.id.as_str(), b.id.as_str()), (owner_device.as_str(), other_device.as_str()));
    assert!(h.access.valid(&a) && h.access.valid(&b));
}

/// MC-521: with the setting on, a new browser is let in without a question and the app is told once; one disconnected here is asked
/// about again until a person allows it. Every other condition still holds, and the setting survives a restart.
#[tokio::test(start_paused = true)]
async fn new_browsers_are_let_in_without_asking_while_the_setting_is_on() {
    let h = Host::new();
    h.link().await;
    let told = Arc::new(std::sync::Mutex::new(Vec::new()));
    let hears = told.clone();
    h.access.on_joined(Box::new(move |approval| hears.lock().unwrap().push(approval.name)));
    let (input, device) = h.browser(2, 7, "mine");
    assert!(!h.access.auto_allow() && !h.access.automatic(&h.pending(&input)), "off until a person turns it on");
    assert_eq!(h.access.let_in(h.pending(&input)).err(), Some(Refusal::Timeout));
    let waiting = h.pending(&h.browser(3, 9, "asked").0);
    h.access.set_auto_allow(true).unwrap();

    // Two tabs of one browser at once: one grant, both leases good, told of once.
    let (tab, other) = (h.pending(&input), h.pending(&input));
    assert!(h.access.automatic(&tab));
    let (a, b) = (h.access.let_in(tab).unwrap().0, h.access.let_in(other).unwrap().0);
    assert_eq!(a.id, device);
    assert_eq!(a.scope, h.access.initial());
    assert!(h.access.valid(&a) && h.access.valid(&b));
    assert_eq!(*told.lock().unwrap(), ["mine"]);
    // A browser that was being asked about when the setting went on still gets its answer.
    let person = Arc::new(Person::default());
    assert!(h.access.approve(waiting, &person.asks(std::time::Duration::from_secs(1), None)).await.is_ok());

    // Disconnected here (its new certificate is later than that), it does not come straight back.
    h.access.revoke(&device).unwrap();
    assert!(!h.access.valid(&a));
    let mut claims = h.claims();
    claims["iat"] = json!(claims["iat"].as_i64().unwrap() + 1);
    let again = h.credential(claims, 1, 2);
    let reopened = Access::open(h.temp.path().join("web.json"), &h.id.server_id()).unwrap();
    assert!(reopened.auto_allow(), "kept over a restart");
    for access in [&*h.access, &reopened] {
        let Admission::Pending(pending) = access.certificate(&again, "nonce", "client").unwrap() else { panic!("let in") };
        assert!(!access.automatic(&pending));
        assert_eq!(access.let_in(pending).err(), Some(Refusal::Timeout));
    }
    // Once a person allows it, it is an ordinary browser again.
    let ask = person.asks(std::time::Duration::from_secs(1), None);
    assert!(h.access.approve(h.pending(&again), &ask).await.is_ok());
    let saved: Value = serde_json::from_slice(&std::fs::read(h.temp.path().join("web.json")).unwrap()).unwrap();
    assert_eq!(saved["disconnected"], json!([]));
    assert_eq!(told.lock().unwrap().len(), 1);

    // The web switched off, or the grants changed since it asked: not let in.
    let stale = h.pending(&h.browser(4, 9, "late").0);
    h.access.set_scope(None, mighty_remote::web::Scope::default()).unwrap();
    assert_eq!(h.access.let_in(stale).err(), Some(Refusal::Revoked));
    let unread = h.pending(&h.browser(4, 9, "late").0);
    assert_eq!(h.access.let_in(unread).err(), Some(Refusal::Revoked), "nothing is shared for reading");
}

/// 0.8.10 kept a browser disconnected at this computer in the link's `withdrawn` alone: after the update it is asked about too.
#[tokio::test(start_paused = true)]
async fn a_browser_disconnected_before_the_update_is_not_let_in_by_itself() {
    let h = Host::new();
    h.link().await;
    let (input, device) = h.browser(2, 7, "mine");
    let person = Arc::new(Person::default());
    assert!(h.access.approve(h.pending(&input), &person.asks(std::time::Duration::from_secs(1), None)).await.is_ok());
    h.access.revoke(&device).unwrap();
    let path = h.temp.path().join("web.json");
    let mut saved: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    for new in ["auto_allow", "disconnected"] {
        assert!(saved.as_object_mut().unwrap().remove(new).is_some(), "{new}");
    }
    std::fs::write(&path, saved.to_string()).unwrap();
    let updated = Access::open(path, &h.id.server_id()).unwrap();
    updated.set_auto_allow(true).unwrap();
    let mut claims = h.claims();
    claims["iat"] = json!(claims["iat"].as_i64().unwrap() + 1);
    let Admission::Pending(pending) = updated.certificate(&h.credential(claims, 1, 2), "nonce", "client").unwrap() else {
        panic!("let in")
    };
    assert!(!updated.automatic(&pending));
    assert_eq!(updated.let_in(pending).err(), Some(Refusal::Timeout));
}

/// A refusal of one browser leaves the other of the same name to its own answer.
#[tokio::test(start_paused = true)]
async fn the_person_refuses_one_browser_and_allows_the_other() {
    let h = Host::new();
    h.link().await;
    let (owner_input, owner_device) = h.browser(2, 7, "Web · same");
    let (other_input, _) = h.browser(3, 11, "Web · same");
    let (owner, other) = (h.pending(&owner_input), h.pending(&other_input));
    let person = Arc::new(Person::default());
    let ask = person.asks(std::time::Duration::from_secs(2), Some(owner_device.clone()));
    let (a, b) = tokio::join!(h.access.approve(other, &ask), h.access.approve(owner, &ask));
    assert_eq!(a.err(), Some(Refusal::Denied));
    assert_eq!(b.unwrap().0.id, owner_device);
    assert_eq!(h.access.browsers().len(), 1);
}

/// Waiting in line counts toward the browser's 60 s (it gives up at 65 s after `auth_pending`). A browser whose turn comes with less
/// than 10 s left is told `timeout` without a prompt; one whose turn comes earlier is asked for the time it has left.
#[tokio::test(start_paused = true)]
async fn a_browser_waiting_in_line_is_asked_for_the_time_it_has_left() {
    let h = Host::new();
    h.link().await;
    let (first_input, _) = h.browser(2, 7, "first");
    let (late_input, _) = h.browser(3, 11, "late");
    let person = Arc::new(Person::default());
    let slow = person.asks(std::time::Duration::from_secs(55), None);
    let start = tokio::time::Instant::now();
    let (a, b) = tokio::join!(h.access.approve(h.pending(&first_input), &slow), h.access.approve(h.pending(&late_input), &slow));
    assert!(a.is_ok());
    assert_eq!(b.err(), Some(Refusal::Timeout));
    assert_eq!(person.seen.lock().unwrap().len(), 1, "no prompt that would close at once");
    assert!(start.elapsed() <= std::time::Duration::from_secs(60));
    // It tries again and is asked.
    let (late_again, _) = h.browser(3, 12, "late");
    let quick = person.asks(std::time::Duration::from_secs(1), None);
    let (c, d) = tokio::join!(h.access.approve(h.pending(&late_again), &quick), async {
        let (third, _) = h.browser(4, 13, "third");
        let pending = h.pending(&third);
        // Never answered: it waits one turn, then has 59 s at its prompt and runs out of time.
        let never: Approve = Arc::new(|_| Box::pin(std::future::pending()));
        let began = tokio::time::Instant::now();
        let result = h.access.approve(pending, &never).await;
        (result, began.elapsed())
    });
    assert!(c.is_ok());
    assert_eq!(d.0.err(), Some(Refusal::Timeout));
    assert_eq!(d.1, std::time::Duration::from_secs(60));
}

/// Two tabs of one browser share its key. Once the person allows the first, the second is let in without a second prompt.
#[tokio::test(start_paused = true)]
async fn a_second_tab_of_an_allowed_browser_is_not_asked_again() {
    let h = Host::new();
    h.link().await;
    let (one, device) = h.browser(2, 7, "tab");
    let (two, _) = h.browser(2, 8, "tab");
    let (first, second) = (h.pending(&one), h.pending(&two));
    let person = Arc::new(Person::default());
    let ask = person.asks(std::time::Duration::from_secs(3), None);
    let (a, b) = tokio::join!(h.access.approve(first, &ask), h.access.approve(second, &ask));
    assert_eq!(person.seen.lock().unwrap().len(), 1);
    let (a, b) = (a.unwrap().0, b.unwrap().0);
    assert_eq!((a.id.as_str(), b.id.as_str()), (device.as_str(), device.as_str()));
    assert!(h.access.valid(&a) && h.access.valid(&b));
}

#[tokio::test]
async fn link_requires_an_https_origin_and_the_pinned_issuer_even_after_a_lost_poll() {
    for platform in ["darwin", "win32"] {
        let h = Host::new();
        for invalid in ["http://bad.example", "https://user@web.example.org", "https://web.example.org/path", "https://web.example.org?"] {
            assert_eq!(h.client.begin(invalid, "computer", platform).await, Err(Refusal::Invalid));
        }
        assert!(h.server.0.posts().is_empty());
        h.begin(platform).await;
        let posts = h.server.0.posts();
        assert_eq!(posts[0].0.url, format!("{ORIGIN}/api/host/challenge"));
        assert_eq!(serde_json::from_slice::<Value>(&posts[0].1).unwrap(), json!({}));
        let (req, body) = &posts[1];
        assert_eq!(req.url, format!("{ORIGIN}/api/host/begin"));
        let mut data: Value = serde_json::from_slice(body).unwrap();
        let bearer = req.headers.iter().find(|(k, _)| k == "Authorization").unwrap().1.strip_prefix("Bearer ").unwrap();
        assert_eq!(posts[0].0.headers, req.headers);
        assert_ne!(mighty_remote::identity::hash(bearer), h.id.server_id());
        // MC-469: the begin proves this computer holds the key it lists; a copy of its serverId and key cannot.
        assert!(proven(&data, bearer));
        let mut copied = data.clone();
        copied["publicKey"] = json!(Host::new().id.public_key());
        assert!(!proven(&copied, bearer));
        assert!(!proven(&data, &format!("{bearer}x")));
        data.as_object_mut().unwrap().remove("proof");
        assert_eq!(
            data,
            json!({"serverId":h.id.server_id(),"name":"Computer","platform":platform,"publicKey":h.id.public_key(),"nonce":NONCE,"short":true})
        );
        h.server.respond(200, json!({"pending":true}));
        assert!(!h.client.poll().await.unwrap());
        h.server.respond(404, json!({}));
        h.server.respond(200, h.sync());
        assert!(h.client.poll().await.unwrap());
        assert_eq!(h.client.linked(), Some((ORIGIN.into(), false)));
        assert!(h.client.code().is_none());
        let mut changed = h.sync();
        changed["issuer"] = json!(point(3));
        h.server.respond(200, changed);
        assert_eq!(h.client.sync().await, Err(Refusal::KeyChanged));
        assert!(matches!(h.access.certificate(&h.credential(h.claims(), 1, 2), "nonce", "client"), Err(Refusal::KeyChanged)));
        h.server.respond(200, json!({"ok":true}));
        h.client.unlink().await.unwrap();
        assert!(h.client.linked().is_none());
        h.link().await;
    }
}

#[tokio::test]
async fn browser_must_prove_its_own_key_account_expiry_and_target_for_every_connection() {
    let h = Host::new();
    h.link().await;
    let check = |input: &Value| h.access.certificate(input, "nonce", "client");
    assert!(matches!(check(&h.credential(h.claims(), 3, 2)), Err(Refusal::Invalid)));
    assert!(matches!(check(&h.credential(h.claims(), 1, 3)), Err(Refusal::Invalid)));
    for (key, value) in [
        ("account", json!(B64.encode([2; 32]))),
        ("device", json!(B64.encode([2; 32]))),
        ("serverId", json!("other")),
        ("iat", json!(1)),
        ("iat", json!(chrono::Utc::now().timestamp() + 3600)),
        ("exp", json!(1)),
        ("v", json!(2)),
    ] {
        let mut claims = h.claims();
        claims[key] = value;
        assert!(check(&h.credential(claims, 1, 2)).is_err(), "{key}");
    }
    let input = h.credential(h.claims(), 1, 2);
    assert!(h.access.certificate(&input, "other", "client").is_err());
    assert!(h.access.certificate(&input, "nonce", "other").is_err());
    let Admission::Pending(request) = check(&input).unwrap() else { panic!() };
    let yes: Approve = Arc::new(|_| Box::pin(async { true }));
    let (lease, token) = h.access.approve(request, &yes).await.unwrap();
    assert!(token.is_none());
    assert!(h.access.valid(&lease));
    assert!(matches!(check(&input), Ok(Admission::Ready(_))));
    let saved = Access::open(h.temp.path().join("web.json"), &h.id.server_id()).unwrap();
    assert!(matches!(saved.certificate(&input, "nonce", "client"), Ok(Admission::Ready(_))));
    assert_eq!(h.client.sync().await, Err(Refusal::Timeout));
    assert!(h.access.valid(&lease));
    let mut expired = lease.clone();
    expired.expires = 0;
    assert!(!h.access.valid(&expired));
    let mut update = h.sync();
    update["sessions"] = json!([h.claims()["session"]]);
    h.server.respond(200, update.clone());
    h.client.sync().await.unwrap();
    assert!(!h.access.valid(&lease));
    assert!(check(&input).is_err());
    let mut fresh = h.claims();
    fresh["session"] = json!(B64.encode([10; 32]));
    let login = h.credential(fresh, 1, 2);
    assert!(matches!(check(&login), Ok(Admission::Ready(_))));
    update["devices"] = json!([lease.id]);
    h.server.respond(200, update);
    h.client.sync().await.unwrap();
    assert!(h.access.browsers().is_empty());
    assert!(check(&login).is_err());
    h.server.respond(401, json!({}));
    assert_eq!(h.client.sync().await, Err(Refusal::Revoked));
    assert!(h.client.linked().is_none());
}

/// A browser holds its certificate for hours: switching the web off, or disconnecting that browser, ends the one it has.
#[tokio::test]
async fn a_certificate_from_before_a_disconnect_or_the_switch_is_not_used_again() {
    let h = Host::new();
    h.link().await;
    let yes: Approve = Arc::new(|_| Box::pin(async { true }));
    let (input, device) = h.browser(2, 7, "one");
    let (other, _) = h.browser(3, 9, "other");
    h.access.approve(h.pending(&input), &yes).await.unwrap();
    h.access.approve(h.pending(&other), &yes).await.unwrap();
    let refused = |input: &Value| matches!(h.access.certificate(input, "nonce", "client"), Err(Refusal::Revoked));
    h.access.revoke(&device).unwrap();
    assert!(refused(&input), "disconnected");
    assert!(!refused(&other), "the other browser stays");
    h.access.set_enabled(false).unwrap();
    h.access.set_enabled(true).unwrap();
    assert!(refused(&other), "the web was switched off since");
    // One made after both is asked about again.
    let mut later = h.claims();
    later["iat"] = json!(later["iat"].as_i64().unwrap() + 30);
    h.pending(&h.credential(later, 1, 2));
}

/// A browser whose reading was taken away is refused at the door, not let in to an empty page.
#[tokio::test]
async fn a_browser_that_may_not_read_is_refused() {
    let h = Host::new();
    h.link().await;
    let (input, device) = h.browser(2, 7, "one");
    let yes: Approve = Arc::new(|_| Box::pin(async { true }));
    h.access.approve(h.pending(&input), &yes).await.unwrap();
    h.access.set_scope(Some(&device), mighty_remote::web::Scope::default()).unwrap();
    assert!(matches!(h.access.certificate(&input, "nonce", "client"), Err(Refusal::Revoked)));
}

#[tokio::test]
async fn no_more_than_32_browsers_are_let_in() {
    let h = Host::new();
    h.link().await;
    h.access.set_auto_allow(true).unwrap();
    for n in 2..34 {
        h.access.let_in(h.pending(&h.browser(n, n, "one").0)).unwrap();
    }
    assert_eq!(h.access.let_in(h.pending(&h.browser(34, 34, "one more").0)).err(), Some(Refusal::Busy));
    assert_eq!(h.access.browsers().len(), 32);
}
