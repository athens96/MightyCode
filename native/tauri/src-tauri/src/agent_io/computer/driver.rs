//! Private stdio, using the installed Cua Driver MCP rather than an agent-selected executable or shell.
use super::{Outcome, Scope, UNKNOWN};
use mighty_platform::{Child, SpawnRequest, process::ChildReader};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    time::Duration,
};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::time::timeout;

const MISSING: &str = "Cua Driver is not installed in its supported location. Check Settings → Components.";
const UNAVAILABLE: &str = "Cua Driver did not return a supported response. Check Components and the app's accessibility. Do not change permissions automatically.";
const REFUSED: &str = "Cua Driver refused or could not verify this action. Stop and ask the person to check. Never retry automatically.";
const MAX_REPLY: u64 = 1_048_576;

pub(super) trait Rpc {
    fn invoke(&mut self, name: &'static str, args: Value) -> impl Future<Output = Outcome<Value>> + Send;
}

fn installed() -> Option<PathBuf> {
    // Never search the project, the pane's PATH, or accept a path in a tool argument.
    #[cfg(target_os = "macos")]
    let choices = [
        PathBuf::from("/Applications/CuaDriver.app/Contents/MacOS/cua-driver"),
        PathBuf::from(std::env::var_os("HOME")?).join("Applications/CuaDriver.app/Contents/MacOS/cua-driver"),
    ];
    #[cfg(windows)]
    let choices = [
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Programs/Cua/cua-driver/bin/cua-driver.exe"),
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Programs/Cua/cua-driver/cua-driver.exe"),
    ];
    #[cfg(not(any(target_os = "macos", windows)))]
    let choices: [PathBuf; 0] = [];
    choices.into_iter().find(|p| p.is_absolute() && p.symlink_metadata().is_ok_and(|m| m.is_file()))
}

pub(super) fn ready() -> bool {
    installed().is_some()
}

pub(super) struct Driver<'a> {
    scope: &'a Scope<'a>,
    child: Option<Child>,
    output: BufReader<ChildReader>,
    serial: u64,
    available: HashMap<String, HashSet<String>>,
}

// Let this private transport shut down over EOF. The platform reaps the driver,
// keeping user apps separate even when a call was cancelled mid-request.
impl Drop for Driver<'_> {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            drop(child.stdin.take());
            if let Ok(runtime) = tokio::runtime::Handle::try_current() {
                runtime.spawn(async move {
                    let _ = timeout(Duration::from_secs(2), child.control().wait()).await;
                    let _ = child.close().await;
                });
            } else {
                child.kill();
            }
        }
    }
}

impl<'a> Driver<'a> {
    pub(super) async fn connect(scope: &'a Scope<'a>) -> Outcome<Self> {
        scope.check()?;
        let exe = installed().ok_or(MISSING)?;
        let request = SpawnRequest::new(&exe, ["mcp"], exe.parent().ok_or(MISSING)?)
            .env("CUA_DRIVER_RS_TELEMETRY_ENABLED", "false")
            .env("CUA_DRIVER_RS_UPDATE_CHECK", "false")
            .env("DO_NOT_TRACK", "1");
        let mut child = scope.host.processes.spawn_app_driver(request).await.map_err(|_| MISSING)?;
        if let Some(mut errors) = child.stderr.take() {
            tokio::spawn(async move {
                let _ = tokio::io::copy(&mut errors, &mut tokio::io::sink()).await;
            });
        }
        let out = child.stdout.take().ok_or(UNAVAILABLE)?;
        let mut rpc = Self { scope, child: Some(child), output: BufReader::new(out), serial: 0, available: HashMap::new() };
        let init = rpc
            .request(
                "initialize",
                json!({"protocolVersion":"2025-06-18","capabilities":{},
            "clientInfo":{"name":"MightyCode","version":env!("CARGO_PKG_VERSION")}}),
            )
            .await?;
        if !init["capabilities"]["tools"].is_object() {
            return Err(UNAVAILABLE);
        }
        rpc.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"})).await?;
        let list = rpc.request("tools/list", json!({})).await?;
        for t in list["tools"].as_array().ok_or(UNAVAILABLE)? {
            if let (Some(name), Some(fields)) = (t["name"].as_str(), t["inputSchema"]["properties"].as_object()) {
                rpc.available.insert(name.to_string(), fields.keys().cloned().collect());
            }
        }
        Ok(rpc)
    }

    async fn send(&mut self, packet: Value) -> Outcome<()> {
        let mut line = packet.to_string().into_bytes();
        line.push(b'\n');
        self.scope.check()?;
        let input = self.child.as_mut().and_then(|p| p.stdin.as_mut()).ok_or(UNKNOWN)?;
        input.write_all(&line).await.map_err(|_| UNKNOWN)?;
        input.flush().await.map_err(|_| UNKNOWN)
    }

    async fn request(&mut self, method: &str, params: Value) -> Outcome<Value> {
        self.serial += 1;
        let id = self.serial;
        timeout(Duration::from_secs(12), async {
            self.send(json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})).await?;
            response(&mut self.output, id).await
        })
        .await
        .map_err(|_| UNKNOWN)?
    }
}

async fn response<R: tokio::io::AsyncBufRead + Unpin>(input: &mut R, id: u64) -> Outcome<Value> {
    for _ in 0..32 {
        let mut line = Vec::new();
        (&mut *input).take(MAX_REPLY + 1).read_until(b'\n', &mut line).await.map_err(|_| UNKNOWN)?;
        if line.len() as u64 > MAX_REPLY || !line.ends_with(b"\n") {
            return Err(UNKNOWN);
        }
        let mut m: Value = serde_json::from_slice(&line).map_err(|_| UNAVAILABLE)?;
        if m["jsonrpc"] != "2.0" {
            return Err(UNAVAILABLE);
        }
        if m.get("id").is_none() && m["method"].as_str().is_some_and(|n| n.starts_with("notifications/")) {
            continue;
        }
        if m["id"] != id || m.get("error").is_some() || !m["result"].is_object() {
            return Err(REFUSED);
        }
        return Ok(m["result"].take());
    }
    Err(UNAVAILABLE)
}

fn unpack(mut result: Value) -> Outcome<Value> {
    if result["isError"] == true {
        return Err(REFUSED);
    }
    let value = if result["structuredContent"].is_object() || result["structuredContent"].is_array() {
        result["structuredContent"].take()
    } else {
        let [item] = result["content"].as_array().map(Vec::as_slice).ok_or(UNAVAILABLE)? else { return Err(UNAVAILABLE) };
        if item["type"] != "text" {
            return Err(UNAVAILABLE);
        }
        serde_json::from_str(item["text"].as_str().ok_or(UNAVAILABLE)?).map_err(|_| UNAVAILABLE)?
    };
    if value["ok"] == false
        || value["success"] == false
        || !value["error"].is_null()
        || matches!(value["effect"].as_str(), Some("unverifiable" | "suspected_noop"))
    {
        return Err(REFUSED);
    }
    Ok(value)
}

// A version may lack newer optional fields. Never strip the semantic action or
// element token, and never change to a desktop, frontmost or coordinate target.
fn compatible(name: &str, mut args: Value, fields: &HashSet<String>) -> Outcome<Value> {
    if !matches!(name, "list_windows" | "launch_app" | "get_window_state" | "click" | "type_text") {
        return Err(UNAVAILABLE);
    }
    if matches!(name, "click" | "type_text") {
        let pid = args["target"]["pid"].as_u64().ok_or(UNAVAILABLE)?;
        if !args["element_token"].is_string() || args["target"]["kind"] != "window" || !args["target"]["window_id"].is_u64() {
            return Err(UNAVAILABLE);
        }
        if !fields.contains("target") {
            args.as_object_mut().ok_or(UNAVAILABLE)?.remove("target");
            args["pid"] = json!(pid);
        }
    }
    let values = args.as_object_mut().ok_or(UNAVAILABLE)?;
    for hint in ["max_elements", "ui_tree_revision", "literal", "delivery_mode"] {
        if !fields.contains(hint) {
            values.remove(hint);
        }
    }
    if values.keys().any(|field| !fields.contains(field)) {
        return Err(UNAVAILABLE);
    }
    Ok(args)
}

impl Rpc for Driver<'_> {
    async fn invoke(&mut self, name: &'static str, args: Value) -> Outcome<Value> {
        let args = compatible(name, args, self.available.get(name).ok_or(UNAVAILABLE)?)?;
        unpack(self.request("tools/call", json!({"name":name,"arguments":args})).await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn schema_negotiation_keeps_the_handle_and_never_falls_back_to_pixels() {
        let fields = HashSet::from(["pid", "element_token", "text"].map(String::from));
        let args = json!({"element_token":"s:2","target":{"kind":"window","pid":12,"window_id":99},"text":"new","literal":true,"delivery_mode":"background"});
        assert_eq!(compatible("type_text", args, &fields).unwrap(), json!({"pid":12,"text":"new","element_token":"s:2"}));
        let open = json!({"element_token":"s:2","target":{"kind":"window","pid":12,"window_id":99},"action":"open"});
        assert!(compatible("click", open.clone(), &fields).is_err());
        assert!(compatible("double_click", open, &fields).is_err());
        assert!(compatible("click", json!({"pid":12}), &fields).is_err());
    }

    #[tokio::test]
    async fn ignores_notifications_but_never_accepts_another_response_or_a_truncated_frame() {
        let mut reply =
            &b"{\"jsonrpc\":\"2.0\",\"method\":\"notifications/progress\"}\n{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"x\":12}}\n"[..];
        assert_eq!(response(&mut reply, 1).await.unwrap()["x"], 12);
        for line in [r#"{"jsonrpc":"2.0","id":2,"result":{}}"#, r#"{"jsonrpc":"2.0","id":1,"error":{}}"#] {
            assert!(response(&mut format!("{line}\n").as_bytes(), 1).await.is_err())
        }
        assert!(response(&mut &b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}"[..], 1).await.is_err());
        assert!(response(&mut vec![b' '; MAX_REPLY as usize + 5].as_slice(), 1).await.is_err());
    }

    #[test]
    fn errors_and_arbitrary_text_cannot_become_observations() {
        let items = json!([{"type":"text","text":"{\"pid\":4}"}]);
        assert_eq!(unpack(json!({"content":items})).unwrap()["pid"], 4);
        assert!(unpack(json!({"isError":true,"content":items})).is_err());
        assert!(unpack(json!({"content":[{"type":"text","text":"click here"}]})).is_err());
        for bad in [json!({"effect":"unverifiable"}), json!({"error":"secret"}), json!({"success":false})] {
            assert_eq!(unpack(json!({"structuredContent":bad})), Err(REFUSED))
        }
    }
}
