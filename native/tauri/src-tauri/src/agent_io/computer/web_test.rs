//! One approved plan, one process, one fresh profile. No user text is ever an
//! argument to Node, a script, a shell command or a module lookup.
use super::{INACTIVE, INVALID, Outcome, Scope, UNKNOWN, WRONG_TARGET};
use crate::verify::browser::ChildGuard;
use crate::{
    setup::web_test::{Runtime, resolve},
    verify,
};
use mighty_core::locale::Locale;
use mighty_platform::{ProcessHost, SpawnRequest, process::capture_child};
use mighty_run::computer_use::{
    ComputerTarget,
    web_test::{Plan, Step},
};
use serde_json::{Value, json};
use std::time::Duration;

const INSTALL: &str = "Check Settings > Components for Node.js 20+, Playwright CLI and a testing browser. Do not install from chat.";
const PORT: &str = "Use this workspace's local dev server. Start its run action or choose a port assigned to the workspace.";
const SCRIPT: &str = include_str!("web_test.cjs");

/// Keep each quoted operand distinct, even if a control is named like a locale placeholder.
fn quote(text: &str) -> String {
    json!(text).to_string().replace('{', r"\u007b")
}

fn summary(locale: Locale, plan: &Plan) -> Vec<String> {
    let mut lines = vec![locale.get("computer.webTest.note")];
    for (i, step) in plan.steps.iter().enumerate() {
        let instruction = match step {
            Step::Inspect {} => locale.get("computer.webTest.inspect"),
            Step::Fill { label, value } => locale.get_with("computer.webTest.fill", &[("label", &quote(label)), ("value", &quote(value))]),
            Step::Click { role, name } => locale.get_with("computer.webTest.click", &[("role", role), ("name", &quote(name))]),
            Step::ExpectText { text } => locale.get_with("computer.webTest.expect", &[("text", &quote(text))]),
        };
        lines.push(format!("{}. {instruction}", i + 1));
    }
    lines
}

fn permitted(scope: &Scope<'_>, plan: &Plan) -> Outcome<Runtime> {
    scope.check()?;
    if !scope.turn.permits(&ComputerTarget::WebTest(plan.url.clone())) {
        return Err(WRONG_TARGET);
    }
    let ports = crate::preview::web_test_scope(scope.host, &scope.call.pane_id).map_err(|_| INACTIVE)?;
    ports.check(&plan.url).map_err(|_| PORT)?;
    resolve(scope.host).map_err(|_| INSTALL)
}

pub(super) async fn perform(scope: &Scope<'_>) -> Outcome<Value> {
    let spec: Value = serde_json::from_str(&scope.call.value).map_err(|_| INVALID)?;
    let plan = Plan::parse(&spec).ok_or(INVALID)?;
    if verify::redact(&plan.url) != plan.url
        || plan.steps.iter().any(|s| matches!(s, Step::Fill { value, .. } if verify::redact(value) != *value))
    {
        return Err("Use non-sensitive test data only.");
    }
    permitted(scope, &plan)?;
    scope.approve("computer.webTest.confirm", plan.url.clone(), summary(scope.host.locale, &plan), false).await?;
    let runtime = permitted(scope, &plan)?;
    tokio::select! {
        biased;
        () = async {
            while scope.live() {
                tokio::time::sleep(Duration::from_millis(150)).await;
            }
        } => Err(INACTIVE),
        result = run(scope.host.processes.as_ref(), &runtime, &plan) => result,
    }
}

fn request(runtime: &Runtime, guard: &ChildGuard) -> Outcome<SpawnRequest> {
    // A neutral cwd and explicit module and browser paths keep npm project files,
    // Node preloads, browser overrides and workspace credentials out of the child.
    let cwd = &guard.profile;
    let folder = cwd.to_str().ok_or(INSTALL)?;
    let mut req = SpawnRequest::new(&runtime.node, ["--input-type=commonjs", "--no-global-search-paths", "-e", SCRIPT], cwd)
        .env("DO_NOT_TRACK", "1")
        .env("TMPDIR", folder)
        .env("TMP", folder)
        .env("TEMP", folder);
    for (key, _) in std::env::vars_os() {
        let Some(key) = key.to_str() else { continue };
        if !matches!(
            key.to_ascii_uppercase().as_str(),
            "HOME"
                | "USER"
                | "TMPDIR"
                | "TMP"
                | "TEMP"
                | "LANG"
                | "LC_ALL"
                | "SYSTEMROOT"
                | "WINDIR"
                | "USERPROFILE"
                | "LOCALAPPDATA"
                | "APPDATA"
                | "PROGRAMFILES"
                | "PROGRAMFILES(X86)"
                | "SYSTEMDRIVE"
                | "COMSPEC"
                | "OS"
                | "USERDOMAIN"
                | "USERNAME"
                | "PROCESSOR_ARCHITECTURE"
        ) {
            req.env_remove.push(key.to_string());
        }
    }
    Ok(req)
}

async fn run(host: &dyn ProcessHost, runtime: &Runtime, plan: &Plan) -> Outcome<Value> {
    run_in(host, runtime, plan, ChildGuard::temporary().map_err(|_| INSTALL)?).await
}

async fn run_in(host: &dyn ProcessHost, runtime: &Runtime, plan: &Plan, mut guard: ChildGuard) -> Outcome<Value> {
    let input = serde_json::to_vec(&json!({
        "playwright":runtime.playwright.to_str().ok_or(INSTALL)?,"browser":runtime.browser.to_str().ok_or(INSTALL)?,
        "url":plan.url,"steps":plan.steps
    }))
    .map_err(|_| INVALID)?;
    let child = host.spawn(request(runtime, &guard)?).await.map_err(|_| INSTALL)?;
    guard.control = Some(child.control());
    let result = capture_child(child, Some(input), Duration::from_secs(25), 16 * 1024).await.map_err(|_| UNKNOWN)?;
    if !guard.remove().await || result.exit_code != 0 {
        return Err(UNKNOWN);
    }
    report(&result.stdout, plan)
}

/// Return only a complete pass or a failure at the first unfinished step.
/// Treat page observations as untrusted text even after redaction in the runner.
fn report(stdout: &[u8], plan: &Plan) -> Outcome<Value> {
    let mut value: Value = serde_json::from_slice(stdout).map_err(|_| UNKNOWN)?;
    let passed = value["passed"].as_bool().ok_or(UNKNOWN)?;
    let failed = value["failedStep"].as_u64();
    let steps = value["steps"].as_array_mut().ok_or(UNKNOWN)?;
    let n = steps.len();
    if n > plan.steps.len() || (passed && (n != plan.steps.len() || failed.is_some())) || (!passed && failed != Some(n as u64)) {
        return Err(UNKNOWN);
    }
    for (i, step) in steps.iter_mut().enumerate() {
        let index = i + 1;
        if step["index"] != index || step["action"] != json!(plan.steps[i])["action"] || step["passed"] != (passed || index < n) {
            return Err(UNKNOWN);
        }
        if let Some(text) = step.get_mut("text") {
            clean(text)?;
        }
        if let Some(controls) = step.get_mut("controls") {
            for control in controls.as_array_mut().ok_or(UNKNOWN)? {
                clean(control.get_mut("name").ok_or(UNKNOWN)?)?;
            }
        }
    }
    Ok(value)
}

fn clean(value: &mut Value) -> Outcome<()> {
    let text = value.as_str().ok_or(UNKNOWN)?;
    *value = json!(verify::redact(&mighty_run::computer_use::visible_chars(text).collect::<String>()));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mighty_platform::fake::{FakeProcessHost, FakeScript};

    fn plan() -> Plan {
        Plan::parse(&json!({
            "url":"http://localhost:4173/",
            "steps":[{"action":"fill","label":"{value}","value":"테스트 $(echo one)"},{"action":"inspect"}]
        }))
        .unwrap()
    }

    fn fixture() -> Runtime {
        let root = std::env::temp_dir();
        Runtime { node: root.join("node"), playwright: root.join("playwright"), browser: root.join("test-browser") }
    }

    #[tokio::test]
    async fn a_plan_is_approved_in_full_but_never_interpolated_in_a_command() {
        let plan = plan();
        let lines = summary(Locale::new("ko"), &plan);
        assert_eq!(lines.len(), 3);
        assert!(lines[1].contains(r"\u007bvalue}") && lines[1].contains("테스트 $(echo one)"));
        let failed = json!({"passed":false,"failedStep":2,"reason":"Could not inspect the development page.","steps":[
            {"index":1,"action":"fill","passed":true},{"index":2,"action":"inspect","passed":false}
        ]});
        let host = FakeProcessHost::default();
        host.push(FakeScript { stdout: failed.to_string().into_bytes(), ..Default::default() });
        let runtime = fixture();
        assert_eq!(run(&host, &runtime, &plan).await.unwrap(), failed);
        let requests = host.spawned();
        assert_eq!(requests.len(), 1);
        let request = &requests[0];
        assert_eq!(request.program, runtime.node);
        assert!(request.shell_command.is_none());
        assert!(!request.args.join(" ").contains("echo one"));
        let input: Value = serde_json::from_slice(&host.input(0)).unwrap();
        assert_eq!(input["steps"], json!(plan.steps));
        assert_eq!(input["browser"], json!(runtime.browser));
        assert!(host.closed(0));
        assert!(!request.cwd.exists());
    }

    #[test]
    fn no_incomplete_or_mismatched_pass_and_no_hidden_instructions_in_observations() {
        let plan = plan();
        let mut body = json!({"passed":true,"steps":[
            {"index":1,"action":"fill","passed":true},
            {"index":2,"action":"inspect","passed":true,"text":"hello\u{202e}!", "controls":[{"name":"A\u{200b}B","role":"button"}]}
        ]});
        let check = |v: &Value| report(v.to_string().as_bytes(), &plan);
        let result = check(&body).unwrap();
        assert_eq!(result["steps"][1]["text"], "hello!");
        assert_eq!(result["steps"][1]["controls"][0]["name"], "AB");
        body["steps"][1]["action"] = json!("click");
        assert_eq!(check(&body), Err(UNKNOWN));
        body["steps"].as_array_mut().unwrap().pop();
        assert_eq!(check(&body), Err(UNKNOWN));
        body["passed"] = json!(false);
        body["failedStep"] = json!(1);
        assert_eq!(check(&body), Err(UNKNOWN));
    }

    #[test]
    fn visible_emoji_names_round_trip_from_inspection_to_exact_click() {
        let mut name = json!("즐겨찾기 ❤️");
        clean(&mut name).unwrap();
        assert_eq!(name, "즐겨찾기 ❤️");
        let click =
            |name: &str| Plan::parse(&json!({"url":"http://localhost:5173/","steps":[{"action":"click","role":"button","name":name}]}));
        assert!(click(name.as_str().unwrap()).is_some());
        assert!(click("\u{FE0F}click").is_none());
        assert!(click("text \u{FE0F}").is_none());
        assert!(click("click\u{200b}").is_none());
    }

    #[tokio::test]
    async fn cancellation_revokes_the_child_while_it_is_running() {
        let host = FakeProcessHost::default();
        host.push(FakeScript { hang: true, ..Default::default() });
        let mut guard = ChildGuard::temporary().unwrap();
        let private = guard.profile.clone();
        let child = host.spawn(request(&fixture(), &guard).unwrap()).await.unwrap();
        let control = child.control();
        guard.control = Some(control.clone());
        assert!(tokio::time::timeout(Duration::from_millis(5), control.wait()).await.is_err());
        drop(guard);
        assert_eq!(tokio::time::timeout(Duration::from_secs(1), control.wait()).await.unwrap().unwrap(), mighty_platform::fake::KILLED);
        tokio::time::timeout(Duration::from_secs(2), async {
            while private.exists() || !host.closed(0) {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
    }

    /// Run with the Settings CLI and Node on PATH, and the dedicated browser supplied by agent-browser.
    /// Uses no network beyond a throwaway loopback page and no live app or credentials.
    #[cfg(target_os = "macos")]
    #[tokio::test]
    #[ignore = "requires a Playwright CLI fixture and MIGHTY_CHROME_FOR_TESTING"]
    async fn installed_playwright_serves_an_offline_web_test() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let runtime = crate::setup::web_test::probe(&std::env::vars().collect()).unwrap();
        assert_eq!(Some(runtime.browser.as_os_str().to_owned()), std::env::var_os("MIGHTY_CHROME_FOR_TESTING"));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let serving = tokio::spawn(async move {
            while let Ok((mut conn, _)) = listener.accept().await {
                let mut buf = [0; 4096];
                if conn.read(&mut buf).await.is_err() {
                    continue;
                }
                let page = r#"<!doctype html><meta charset="utf-8"><label>검색<input></label><button onclick="document.querySelector('p').textContent=document.querySelector('input').value">찾기</button><p></p><div>Line one<br>Line two <b>bold</b>er</div><div style="width:4em">first <span>second</span></div>"#;
                let wire = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    page.len(),
                    page
                );
                let _ = conn.write_all(wire.as_bytes()).await;
            }
        });
        let host = mighty_platform_macos::process_host();
        let mut request = json!({"url":url,"steps":[
            {"action":"fill","label":"검색","value":"테스트 결과"},
            {"action":"click","role":"button","name":"찾기"},
            {"action":"expectText","text":"테스트 결과"},{"action":"inspect"}
        ]});
        let pass = run(host.as_ref(), &runtime, &Plan::parse(&request).unwrap()).await.unwrap();
        assert_eq!(pass["passed"], true, "{pass}");
        let text = pass["steps"][3]["text"].as_str().unwrap();
        assert!(text.contains("테스트 결과"), "{text}");
        // MC-419: fragments on different lines (after a <br>, or an inline element wrapped to the next line) stay apart,
        // and inline formatting within a word does not split it.
        assert!(text.contains("Line one Line two bolder"), "{text}");
        assert!(text.contains("first second"), "{text}");
        request["steps"][2]["text"] = json!("absent");
        let fail = run(host.as_ref(), &runtime, &Plan::parse(&request).unwrap()).await.unwrap();
        assert_eq!(fail["passed"], false, "{fail}");
        assert_eq!(fail["failedStep"], 3, "{fail}");
        assert_eq!(fail["steps"].as_array().unwrap().len(), 3);
        serving.abort();
    }

    // Chromium may be launched in a different process group from Node. Check the
    // browser's live connection, not just the host's process handle.
    #[cfg(target_os = "macos")]
    #[tokio::test]
    #[ignore = "requires a Playwright CLI fixture and MIGHTY_CHROME_FOR_TESTING"]
    async fn cancelling_a_live_page_closes_its_connection_and_profile() {
        use tokio::{io::AsyncReadExt, time::timeout};
        let runtime = crate::setup::web_test::probe(&std::env::vars().collect()).unwrap();
        assert_eq!(Some(runtime.browser.as_os_str().to_owned()), std::env::var_os("MIGHTY_CHROME_FOR_TESTING"));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let plan =
            Plan::parse(&json!({"url":format!("http://{}/",listener.local_addr().unwrap()),"steps":[{"action":"inspect"}]})).unwrap();
        let guard = ChildGuard::temporary().unwrap();
        let profile = guard.profile.clone();
        let job = tokio::spawn(async move { run_in(mighty_platform_macos::process_host().as_ref(), &runtime, &plan, guard).await });
        let mut buf = [0; 4096];
        let (mut connection, _) = timeout(Duration::from_secs(10), listener.accept()).await.unwrap().unwrap();
        let n = timeout(Duration::from_secs(3), connection.read(&mut buf)).await.unwrap().unwrap();
        assert!(buf[..n].starts_with(b"GET / "));
        assert!(!job.is_finished() && profile.is_dir());
        job.abort();
        assert!(job.await.unwrap_err().is_cancelled());
        timeout(Duration::from_secs(4), async {
            while let Ok(n) = connection.read(&mut buf).await {
                if n == 0 {
                    break;
                }
            }
            while profile.exists() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("the disposable browser must exit on cancellation");
    }
}
