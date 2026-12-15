use super::*;
use crate::automation::web::research::DENIED;
use hyper::{HeaderMap, StatusCode, header};
use serde_json::json;
use std::sync::Mutex;

#[derive(Default)]
pub(super) struct Fixture(Mutex<Vec<String>>);

fn asset(mime: &'static str, body: &str) -> Resource {
    let mut headers = HeaderMap::new();
    headers.insert(header::CONTENT_TYPE, header::HeaderValue::from_static(mime));
    headers.insert(header::SET_COOKIE, header::HeaderValue::from_static("tracker=never; Secure"));
    Resource { status: StatusCode::OK, headers, data: body.as_bytes().to_vec() }
}

impl Source for Fixture {
    async fn fetch(&self, url: &Url, _limit: usize) -> Result<Resource> {
        assert_eq!(url.domain(), Some("news.example"));
        self.0.lock().unwrap().push(url.as_str().to_string());
        let resource = match url.path() {
            "/start" | "/escape" => {
                let mut response = asset("text/html", "");
                response.status = StatusCode::FOUND;
                let next = if url.path() == "/start" { "/article" } else { "https://other.example/private" };
                response.headers.insert(header::LOCATION, header::HeaderValue::from_static(next));
                response
            }
            "/article" => asset(
                "text/html; charset=utf-8",
                r#"<!DOCTYPE html><title>News</title>
              <body><div style="display:none">hidden</div><div id="article">loading</div>
              <a href="/next">Next story</a><a href="/next#two">Duplicate</a>
              <a href="/private" hidden>invisible link</a><a href="file:///secret">deny</a>
              <script src="/app.js"></script></body>"#,
            ),
            "/app.js" => asset(
                "text/javascript",
                r#"
                fetch('/write',{method:'POST',body:'never'}).catch(()=>{});
                fetch('https://other.example/out').catch(()=>{});
                window.open('/popup');
                setTimeout(async()=>{
                  const copy=await (await fetch('/report')).text();
                  document.getElementById('article').innerText = copy+' '+(document.cookie || 'no-cookie');
                  document.cookie='old=1';
                  history.pushState({}, '', '/changed');
                },180);
            "#,
            ),
            "/report" => asset("text/plain", "Earnings increased."),
            "/login" => asset("text/html", "<body><input type='password'>sign in</body>"),
            "/stall" => std::future::pending().await,
            _ => return Err(DENIED),
        };
        Ok(resource)
    }
}

fn page(path: &str) -> Url {
    Url::parse(&format!("https://news.example{path}")).unwrap()
}

#[test]
fn text_is_bounded_and_matches_late_passages_without_splitting_unicode() {
    let mut text = "前".repeat(27990);
    text.push_str("\nActual events 2026");
    let raw = json!({"url":"https://news.example/forged","title":"News","text":text,"links":[
        {"title":"one","url":"https://news.example/one"},
        {"title":"duplicate","url":"https://news.example/one#dup"},
        {"title":"file","url":"file:///secret"},
        {"title":"credentials","url":"https://name:pw@news.example/private"},
        {"title":"credential link","url":"https://news.example/login?token=secret"},
        {"title":"signed blob","url":"https://acct.blob.core.windows.net/c/report.pdf?sv=2024-11-04&sr=b&sig=Zm9v"},
        {"title":"oauth callback","url":"https://news.example/oauth/callback?code=4%2F0Ab&state=xyz"},
        {"title":"loopback","url":"https://127.0.0.1/"},
        {"title":"other","url":"https://external.example/reference"}
    ]});
    let answer = text::answer(&raw, &page("/article"), Some("EVENTS"), 0).unwrap();
    assert_eq!(answer["url"], "https://news.example/article");
    assert_eq!(answer["truncated"], true);
    assert_eq!(answer["queryMatched"], true);
    assert_eq!(answer["untrusted"], true);
    assert!(answer["text"].as_str().unwrap().ends_with("Actual events 2026"));
    assert!(answer["text"].as_str().unwrap().chars().count() <= 12000);
    assert_eq!(answer["links"].as_array().unwrap().len(), 2);
}

#[test]
fn empty_cross_origin_and_authentication_content_stays_private() {
    for (v, reason) in [
        (json!({"url":"https://other.example/","text":"restricted"}), DENIED),
        (json!({"url":"https://news.example/","text":"   "}), LOAD),
        (json!({"login":true,"text":"password"}), AUTH),
    ] {
        assert_eq!(text::answer(&v, &page("/"), None, 0), Err(reason))
    }
}

#[test]
fn browser_uses_only_a_private_pipe_and_a_reserved_proxy() {
    let request = launch(Path::new("test"), Path::new("new-profile"), "127.0.0.1:10".parse().unwrap());
    assert!(request.devtools_pipe && request.shell_command.is_none());
    for option in [
        "--headless=new",
        "--remote-debugging-pipe",
        "--user-data-dir=new-profile",
        "--proxy-server=http://127.0.0.1:10",
        "--proxy-bypass-list=<-loopback>",
        "--disable-quic",
        "--disable-extensions",
    ] {
        assert!(request.args.iter().any(|arg| arg == option), "{option}");
    }
    assert!(!request.args.iter().any(|arg| arg.starts_with("--remote-debugging-port") || arg == "--no-sandbox"));
}

#[cfg(any(target_os = "macos", windows))]
#[tokio::test]
#[ignore = "offline browser integration needs MIGHTY_CHROME_FOR_TESTING"]
async fn offline_chrome_for_testing() {
    let browser =
        std::path::PathBuf::from(std::env::var_os("MIGHTY_CHROME_FOR_TESTING").expect("provide the Chrome for Testing executable"));
    assert!(browser.is_absolute() && browser.is_file());
    #[cfg(target_os = "macos")]
    {
        assert!(browser.ends_with("Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing"));
        assert_eq!(browser.canonicalize().unwrap(), browser);
    }
    #[cfg(windows)]
    assert!(browser.ends_with("chrome-win64/chrome.exe") || browser.ends_with("chrome-win32/chrome.exe"));
    let fixture = Fixture::default();
    let processes = crate::platform::process_host();
    for _ in 0..2 {
        let answer = visit(&*processes, &browser, &fixture, &page("/start"), Some("earnings"), &|| true).await.unwrap();
        assert_eq!(answer["title"], "News");
        assert_eq!(answer["url"], "https://news.example/article");
        assert_eq!(answer["queryMatched"], true, "{answer}");
        assert!(answer["text"].as_str().unwrap().contains("Earnings increased. no-cookie"), "{answer}");
        assert!(!answer["text"].as_str().unwrap().contains("hidden"));
        assert_eq!(answer["links"], json!([{"title":"Next story","url":"https://news.example/next"}]));
    }
    for (path, error) in [("/escape", DENIED), ("/login", AUTH)] {
        assert_eq!(visit(&*processes, &browser, &fixture, &page(path), None, &|| true).await, Err(error));
    }
    assert_eq!(visit(&*processes, &browser, &fixture, &page("/article"), None, &|| false).await, Err(CLOSED));
    let pending = Fixture::default();
    let active = || pending.0.lock().unwrap().is_empty();
    assert_eq!(visit(&*processes, &browser, &pending, &page("/stall"), None, &active).await, Err(CLOSED));
    let requests = fixture.0.lock().unwrap();
    assert!(
        requests
            .iter()
            .all(|r| matches!(Url::parse(r).unwrap().path(), "/start" | "/article" | "/app.js" | "/report" | "/login" | "/escape")),
        "{requests:?}"
    );
}
