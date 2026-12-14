use super::*;
use base64::{Engine as _, engine::general_purpose::STANDARD};

struct TestData(PathBuf);
impl TestData {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("mighty-site-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for TestData {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn profiles_and_saved_grants_survive_reopen_and_stay_with_their_workspace() {
    let data = TestData::new();
    let first = SiteStorage::open(&data.0, "workspace/A").unwrap();
    let domain = "example.org";
    assert!(!first.approved(domain));
    crate::control::endpoint::write_private(&first.grant(domain), domain.as_bytes()).unwrap();
    std::fs::write(first.profile.join("marker"), b"local").unwrap();
    let same = SiteStorage::open(&data.0, "workspace/A").unwrap();
    assert_eq!(std::fs::read(same.profile.join("marker")).unwrap(), b"local");
    assert!(same.approved(domain));
    assert!(!same.approved("another.example.org"));
    let other = SiteStorage::open(&data.0, "workspace/B").unwrap();
    assert!(!other.approved(domain));
    assert!(!other.profile.join("marker").exists());
    assert_ne!(same.downloads, other.downloads);
    let args = browser_args(&same.profile, "127.0.0.1:4000".parse().unwrap());
    assert!(args.contains(&format!("--user-data-dir={}", first.profile.display())));
    assert!(args.contains(&"--disable-quic".to_string()));
    assert!(args.contains(&"--remote-debugging-pipe".to_string()));
    assert!(!args.iter().any(|a| a.contains("remote-debugging-port")));
}

#[cfg(unix)]
#[test]
fn never_use_a_link_to_another_profile_or_approval_directory() {
    for name in ["profile", "downloads", "allowed"] {
        let data = TestData::new();
        let first = SiteStorage::open(&data.0, "one").unwrap();
        let root = first.profile.parent().unwrap();
        let other = SiteStorage::open(&data.0, "two").unwrap();
        std::fs::remove_dir(root.join(name)).unwrap();
        std::os::unix::fs::symlink(other.profile.parent().unwrap().join(name), root.join(name)).unwrap();
        assert!(SiteStorage::open(&data.0, "one").is_err());
    }
}

#[test]
fn protect_the_document_before_srcdoc_runs_without_replacing_cookies_or_csp() {
    let site = site("https://example.org/start?a=1").unwrap();
    let original = json!([
        {"name":"Content-Security-Policy","value":"object-src 'none'"},
        {"name":"Set-Cookie","value":"first=1; HttpOnly"},
        {"name":"Set-Cookie","value":"second=2; Secure"},
        {"name":"Content-Length","value":"45"},
        {"name":"Transfer-Encoding","value":"chunked"},
        {"name":"content-ENCODING","value":"gzip"}
    ]);
    let mut response = json!({"requestId":"document","resourceType":"Document",
        "request":{"url":"https://example.org/next","method":"POST"},
        "responseStatusCode":201,"responseStatusText":"Created","responseHeaders":original});
    let Pause::Protect(params) = paused(&site, &response) else { panic!("no document protection") };
    assert_eq!(params["requestId"], "document");
    assert_eq!(params["responseCode"], 201);
    assert_eq!(params["responsePhrase"], "Created");
    let headers = params["responseHeaders"].as_array().unwrap();
    assert_eq!(headers.len(), 4);
    assert_eq!(&headers[..3], &original.as_array().unwrap()[..3]);
    assert_eq!(headers[3], json!({"name":"Content-Security-Policy","value":"connect-src https://example.org"}));
    response["responseHeaders"] = Value::Null;
    assert_eq!(paused(&site, &response), Pause::Block);
    response["responseHeaders"] = json!([]);
    response["resourceType"] = json!("Document");
    response["responseStatusText"] = json!("");
    let Pause::Protect(params) = paused(&site, &response) else { panic!("no document protection") };
    assert!(params.get("responsePhrase").is_none());
    response["request"]["url"] = json!("https://elsewhere.org/");
    assert_eq!(paused(&site, &response), Pause::Block);
}

#[test]
fn check_redirects_and_confirm_sends_at_the_request_stage_only() {
    let origin = site("https://example.org/").unwrap();
    let mut event = json!({"requestId":"write","request":{"url":"https://example.org/next","method":"GET"}});
    assert_eq!(paused(&origin, &event), Pause::Continue);
    event["request"]["hasPostData"] = json!(true);
    assert_eq!(paused(&origin, &event), Pause::Confirm("GET".into()));
    event["request"]["hasPostData"] = json!(false);
    for method in ["POST", "PUT", "DELETE", "PATCH"] {
        event["request"]["method"] = json!(method);
        assert_eq!(paused(&origin, &event), Pause::Confirm(method.to_owned()));
    }
    event["responseErrorReason"] = json!("Failed");
    assert_eq!(paused(&origin, &event), Pause::Continue);
    event.as_object_mut().unwrap().remove("responseErrorReason");
    event["redirectedRequestId"] = json!("prior");
    event["request"]["url"] = json!("https://example.org.attacker.test/");
    assert_eq!(paused(&origin, &event), Pause::Block);
    for invalid in ["https://*.example.org/", "https://bad,example.org/", "https://bad;example.org/", "https://localhost/"] {
        assert!(site(invalid).is_none(), "{invalid}");
    }
}

#[test]
fn popups_and_file_tabs_are_closed_and_redirects_are_rechecked() {
    let owner = "tab";
    let tab = |id: &str, url: &str| json!({"targetId":id,"type":"page","url":url});
    let home = site("https://example.org").unwrap();
    assert!(!close_target(owner, &tab(owner, "https://example.org")));
    assert!(close_target(owner, &tab("popup", "about:blank")));
    assert!(close_target(owner, &tab("popup", "https://elsewhere.org")));
    assert!(close_target(owner, &tab(owner, "file:///tmp/page")));
    assert!(permits(&home, "https://example.org/redirect"));
    assert!(!permits(&home, "https://elsewhere.org/landing"));
}
#[test]
fn workers_lose_their_sockets_and_pages_get_the_same_script() {
    for kind in ["worker", "shared_worker", "service_worker"] {
        assert!(worker(&json!({"type":kind})));
    }
    for kind in ["page", "iframe", "browser", "other"] {
        assert!(!worker(&json!({"type":kind})));
    }
    assert!(frame(&json!({"type":"iframe"})));
    assert!(!frame(&json!({"type":"page"})) && !frame(&json!({"type":"worker"})));
    for name in ["'WebSocket'", "'WebSocketStream'", "'WebTransport'", "configurable:false", "SecurityError"] {
        assert!(NO_SOCKETS.contains(name), "{name}");
    }
}
#[test]
fn only_the_chosen_https_origin_is_reachable() {
    let home = site("https://example.org").unwrap();
    assert!(permits(&home, "https://example.org/assets/logo"));
    for other in [
        "https://example.org.evil.test",
        "https://example.org:8080",
        "file:///tmp/report",
        "http://example.org",
        "https://127.0.0.1",
        "https://[::1]",
        "https://10.0.0.1",
        "https://example.org@elsewhere.org",
    ] {
        assert!(!permits(&home, other));
    }
    assert!(tunnel_request(b"CONNECT example.org:443 HTTP/1.1\r\n", "example.org"));
    assert!(!tunnel_request(b"CONNECT example.org.evil.test:443 HTTP/1.1\r\n", "example.org"));
}

/// Drive the real pipe loop so changing Fetch.enable, confirming POST twice or forwarding a popup cannot pass silently.
#[tokio::test]
async fn browser_arms_both_fetch_stages_before_navigation_and_rechecks_approval() {
    use tokio::io::{AsyncBufReadExt, BufReader};
    let (client, peer) = tokio::io::duplex(64 * 1024);
    let (reader, writer) = tokio::io::split(client);
    let mut cdp = Cdp::over_pipe(Box::new(reader), Box::new(writer));
    let (reader, mut writer) = tokio::io::split(peer);
    let mut reader = BufReader::new(reader).split(0);
    let fake = async move {
        let mut calls: Vec<String> = Vec::new();
        let mut reads = 0;
        while let Some(line) = reader.next_segment().await.unwrap() {
            let command: Value = serde_json::from_slice(&line).unwrap();
            let method = command["method"].as_str().unwrap();
            let params = &command["params"];
            let result = match method {
                "Target.getTargets" => json!({"targetInfos":[{"type":"page","url":"about:blank","targetId":"owner"}]}),
                "Target.attachToTarget" => json!({"sessionId":"tab"}),
                "Fetch.enable" => {
                    let patterns = params["patterns"].as_array().unwrap();
                    assert!(patterns.iter().any(|p| p["requestStage"] == "Request" && p.get("resourceType").is_none()));
                    assert!(patterns.iter().any(|p| p["requestStage"] == "Response" && p["resourceType"] == "Document"));
                    json!({})
                }
                "Page.navigate" => {
                    assert!(calls.iter().any(|m| m == "Fetch.enable"));
                    for (tag, params) in [
                        ("Target.attachedToTarget", json!({"targetInfo":{"type":"page","targetId":"popup"},"waitingForDebugger":true})),
                        ("Fetch.requestPaused", json!({"requestId":"first","request":{"url":"https://example.org/","method":"GET"}})),
                        (
                            "Fetch.requestPaused",
                            json!({"requestId":"first","request":{"url":"https://example.org/","method":"GET"},
                            "responseStatusCode":200,"responseHeaders":[]}),
                        ),
                        ("Fetch.requestPaused", json!({"requestId":"last","request":{"url":"https://example.org/","method":"POST"}})),
                    ] {
                        let event = json!({"method":tag,"params":params});
                        writer.write_all(format!("{event}\0").as_bytes()).await.unwrap();
                    }
                    json!({})
                }
                "Target.closeTarget" => {
                    assert_eq!(params["targetId"], "popup");
                    json!({})
                }
                "Fetch.takeResponseBodyAsStream" => json!({"stream":"stream-1"}),
                "IO.read" => {
                    assert_eq!(params["handle"], "stream-1");
                    reads += 1;
                    if reads == 1 { json!({"data":"€€","eof":false}) } else { json!({"data":"YWJj","base64Encoded":true,"eof":true}) }
                }
                "IO.close" => {
                    assert_eq!(params["handle"], "stream-1");
                    json!({})
                }
                "Fetch.fulfillRequest" => {
                    assert_eq!(params["responseHeaders"][0]["value"], "connect-src https://example.org");
                    assert_eq!(params["responseHeaders"][1]["value"], "9");
                    assert_eq!(params["body"], STANDARD.encode("€€abc"));
                    json!({})
                }
                "Fetch.failRequest" => {
                    assert_eq!(params["requestId"], "last");
                    assert!(calls.iter().any(|s| s == "Target.closeTarget"));
                    assert_eq!(calls.iter().filter(|s| s.as_str() == "Fetch.continueRequest").count(), 1);
                    assert_eq!(calls.last().map(String::as_str), Some("Fetch.fulfillRequest"));
                    break;
                }
                _ => json!({}),
            };
            calls.push(method.to_owned());
            let reply = json!({"id":command["id"], "result":result});
            writer.write_all(format!("{reply}\0").as_bytes()).await.unwrap();
        }
    };
    // The host loses the workspace while the prompt is open. Even a positive reply cannot authorise the old tab.
    let active = std::cell::Cell::new(true);
    let url = site("https://example.org/").unwrap();
    let run = drive(
        &mut cdp,
        &url,
        Path::new("downloads"),
        || active.get(),
        |method| {
            assert_eq!(method, "POST");
            active.set(false);
            std::future::ready(true)
        },
    );
    timeout(Duration::from_secs(5), async {
        let (result, ()) = tokio::join!(run, fake);
        result.unwrap();
        assert!(!active.get());
    })
    .await
    .unwrap();
}
#[test]
fn redirects_and_downloads_do_not_buffer_the_body_or_prompt_twice() {
    let origin = site("https://example.org/").unwrap();
    let mut event = json!({"requestId":"form","request":{"url":"https://example.org/","method":"POST"},
        "responseStatusCode":302,"responseHeaders":[{"name":"Location","value":"/after"}]});
    assert_eq!(paused(&origin, &event), Pause::Continue);
    event["responseStatusCode"] = json!(200);
    event["responseHeaders"] = json!([{"name":"content-Disposition","value":"Attachment; filename=demo.pdf"}]);
    assert_eq!(paused(&origin, &event), Pause::Continue);
    event["responseHeaders"] = json!([{"name":"Content-Disposition","value":"inline"}]);
    assert!(matches!(paused(&origin, &event), Pause::Protect(_)));
    for code in [204, 205, 304] {
        event["responseStatusCode"] = json!(code);
        assert_eq!(paused(&origin, &event), Pause::Continue);
    }
}

/// A real, private Chrome for Testing process and an offline HTTPS fixture. The regular test run never launches a browser.
#[cfg(target_os = "macos")]
#[tokio::test]
#[ignore = "run the local test-browser.mjs fixture with MIGHTY_CHROME_FOR_TESTING"]
async fn offline_site_browser() {
    let root = TestData::new();
    let platform = crate::platform::platform(Some(root.0.clone()), "test.mighty.preview").unwrap();
    let program = PathBuf::from(std::env::var_os("MIGHTY_CHROME_FOR_TESTING").expect("Chrome for Testing required"));
    assert_eq!(Some(&program), browser::chrome_for_testing(&std::env::home_dir().unwrap()).as_ref());
    let spki = std::env::var("MIGHTY_PREVIEW_SPKI").unwrap();
    assert_eq!(STANDARD.decode(&spki).unwrap().len(), 32);
    let port = std::env::var("MIGHTY_PREVIEW_PORT").unwrap().parse().unwrap();
    let domain = "preview-fixture.test";
    for (page, workspace) in [("start", "one"), ("restart", "one"), ("elsewhere", "two")] {
        let storage = SiteStorage::open(&root.0, workspace).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let relay = tokio::spawn(proxy(listener, domain.to_owned(), vec![std::net::SocketAddr::from(([127, 0, 0, 1], port))]));
        let mut args = browser_args(&storage.profile, addr);
        args.splice(
            0..0,
            [
                "--headless=new".into(),
                "--use-mock-keychain".into(),
                "--disable-popup-blocking".into(),
                format!("--ignore-certificate-errors-spki-list={spki}"),
            ],
        );
        let mut request = mighty_platform::SpawnRequest::new(&program, args, &storage.profile);
        request.devtools_pipe = true;
        let mut child = platform.processes.spawn(request).await.expect("launch the test browser");
        browser::drop_output(&mut child);
        let control = child.control();
        let mut cdp = browser::attach_devtools(&mut child).unwrap();
        let url = site(&format!("https://{domain}/{page}")).unwrap();
        let start = Instant::now();
        let confirms = std::cell::Cell::new(0);
        let answers = |method: String| {
            assert_eq!(method, "POST");
            confirms.set(confirms.get() + 1);
            std::future::ready(confirms.get() == 1)
        };
        let ready = PathBuf::from(std::env::var_os("MIGHTY_PREVIEW_MARKERS").unwrap()).join(page);
        let active = || !ready.is_file() && start.elapsed() < Duration::from_secs(20);
        let result = drive(&mut cdp, &url, &storage.downloads, active, answers).await;
        let _ = cdp.send(None, "Browser.close", json!({})).await;
        let _ = timeout(Duration::from_secs(5), control.wait()).await;
        cdp.close().await;
        relay.abort();
        let _ = control.close().await;
        result.unwrap();
        assert!(ready.is_file(), "test did not finish {page}");
        assert_eq!(confirms.get(), if page == "start" { 2 } else { 0 });
    }
}
