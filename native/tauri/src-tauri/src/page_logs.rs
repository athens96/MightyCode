//! MC-330: large strings kept out of the desktop page's memory. A tool output reaches the page as a preview and its size (the page's
//! `JsonOut` in delta.rs, mighty-core's `output_preview`); `activityOutput` hands the whole output back when its block is unfolded. A
//! log picture is served as bytes on the `mightyimage` protocol (`<imageBase>/<paneId>/<hash>`), so the page holds an address, not
//! a data URL. The phone, the remote mirror and the CLI build from the host's state and still get everything.

use std::sync::Arc;

use mighty_core::model::{AgentImageRef, AppSnapshot, LogEntry, RunSession};
use percent_encoding::percent_decode_str;
use serde_json::Value;
use tauri::Manager;

use crate::host::{Host, Registry};
use crate::methods::text;

/// The custom protocol log pictures are served on (`http://mightyimage.localhost/…` on Windows, `mightyimage://localhost/…` on the Mac).
pub const IMAGE_PROTOCOL: &str = "mightyimage";
/// How many pictures are read at once (each up to 8 MB in memory): a page asking for hundreds waits.
const IMAGE_READS: usize = 8;
static IMAGE_PERMITS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(IMAGE_READS);
/// The longest pane id an address may carry.
const PANE_ID_LIMIT: usize = 128;

/// A pane's entries the page may show a tool call of: its log, then its runs' request, agent and result entries.
fn entries(pane: &RunSession) -> impl Iterator<Item = &LogEntry> {
    pane.logs().iter().chain(
        pane.graph_runs().iter().flat_map(|run| {
            run.root_entries().iter().chain(run.agents().iter().flat_map(|agent| agent.entries())).chain(run.result_entries())
        }),
    )
}

/// The whole output of the tool call `entry` in pane `pane`, as the host holds it; None when the pane, the entry or its output is
/// gone (a pane whose body is on disk has no entries here, and none is read for this).
pub fn activity_output(snapshot: &AppSnapshot, pane: &str, entry: &str) -> Option<String> {
    let pane = snapshot.session(pane)?;
    entries(pane).filter(|e| e.id() == entry).find_map(|e| e.activity.as_ref()?.output.clone())
}

/// The picture `hash` names in pane `pane`'s log (as `imageAction` finds it).
pub fn log_image(snapshot: &AppSnapshot, pane: &str, hash: &str) -> Option<AgentImageRef> {
    let pane = snapshot.session(pane)?;
    pane.logs().iter().flat_map(|e| e.images.iter().flatten().flatten()).find(|i| i.hash.as_deref() == Some(hash)).cloned()
}

/// Where the page's picture addresses start: the protocol as the OS's webview reaches it (on Windows under the page's own scheme,
/// as the frame hosts are, files.rs).
pub fn image_base(scheme: &str) -> String {
    if cfg!(windows) { format!("{scheme}://{IMAGE_PROTOCOL}.localhost") } else { format!("{IMAGE_PROTOCOL}://localhost") }
}

/// An address's path read as `/<paneId>/<hash>`: the pane id percent-decoded and made of letters, digits, `-` and `_` only,
/// the hash 64 hex digits. None for anything else; nothing from the path ever names a file.
fn image_path(path: &str) -> Option<(String, String)> {
    let (pane, hash) = path.strip_prefix('/')?.split_once('/')?;
    let pane = percent_decode_str(pane).decode_utf8().ok()?;
    let pane_ok = (1..=PANE_ID_LIMIT).contains(&pane.len()) && pane.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'));
    let hash_ok = hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit());
    (pane_ok && hash_ok).then(|| (pane.into_owned(), hash.to_string()))
}

fn not_found() -> tauri::http::Response<Vec<u8>> {
    tauri::http::Response::builder().status(404).header("Cache-Control", "no-store").body(Vec::new()).unwrap_or_default()
}

/// The picture's response: its bytes and kind, never sniffed, kept by the webview for a day (the address names the bytes by hash).
fn image_response(bytes: Vec<u8>, kind: &str) -> tauri::http::Response<Vec<u8>> {
    tauri::http::Response::builder()
        .status(200)
        .header("Content-Type", kind)
        .header("X-Content-Type-Options", "nosniff")
        .header("Cache-Control", "private, max-age=86400")
        .header("Content-Security-Policy", "default-src 'none'; sandbox")
        .body(bytes)
        .unwrap_or_default()
}

/// The `mightyimage` protocol: `GET /<paneId>/<hash>` answered with the picture that pane's log names by that hash, read from the
/// picture cache off the page's thread (an SVG drawn to PNG, at most 8 MB, as `imageData` did), at most [`IMAGE_READS`] at once;
/// 404 for anything else. Only the app's own window asks.
pub fn image_protocol(
    context: tauri::UriSchemeContext<'_, crate::host::Shell>,
    request: tauri::http::Request<Vec<u8>>,
    responder: tauri::UriSchemeResponder,
) {
    let app = context.app_handle().clone();
    let from_main = context.webview_label() == crate::host::WINDOW;
    let get = request.method() == tauri::http::Method::GET;
    let wanted = image_path(request.uri().path());
    tauri::async_runtime::spawn(async move {
        let Some((pane, hash)) = wanted.filter(|_| from_main && get) else { return responder.respond(not_found()) };
        let Some(host) = app.try_state::<Arc<Host>>().map(|s| s.inner().clone()) else { return responder.respond(not_found()) };
        let image = log_image(&host.view().snapshot, &pane, &hash);
        let (Some(image), Ok(engine)) = (image, host.engine()) else { return responder.respond(not_found()) };
        let Ok(_reading) = IMAGE_PERMITS.acquire().await else { return responder.respond(not_found()) };
        let cache = engine.images.clone();
        let kind = image.media_type.clone().unwrap_or_else(|| "image/png".into());
        let served = crate::files::bounded(move || crate::files::web_image_bytes(cache.data(&image), &kind)).await.flatten();
        match served {
            Some((bytes, kind)) => responder.respond(image_response(bytes, &kind)),
            None => responder.respond(not_found()),
        }
    });
}

pub fn register(methods: &mut Registry) {
    // The whole output of a tool call whose block the page unfolds (it holds a preview, MC-330); null once it is gone.
    methods.add("activityOutput", |host: Arc<Host>, args| async move {
        let (Some(pane), Some(entry)) = (text(&args, "paneId"), text(&args, "entryId")) else { return Ok(Value::Null) };
        let session = host.view().snapshot.session(pane).cloned();
        let Some(session) = session else { return Ok(Value::Null) };
        let output = activity_output(&host.view().snapshot, pane, entry);
        if let Some(output) = output {
            return Ok(Value::from(output));
        }
        let older = crate::history::loaded(&host, &session);
        let output = older
            .iter()
            .flat_map(|run| run.root_entries().iter().chain(run.result_entries()).chain(run.agents().iter().flat_map(|a| a.entries())))
            .filter(|e| e.id() == entry)
            .find_map(|e| e.activity.as_ref()?.output.clone());
        if let Some(output) = output {
            return Ok(Value::from(output));
        }
        let (dir, pane, entry) = (host.data_dir.clone(), pane.to_owned(), entry.to_owned());
        let archived = tauri::async_runtime::spawn_blocking(move || crate::log_window::archive::output(&dir, &pane, &entry))
            .await
            .map_err(|e| e.to_string())?;
        Ok(archived.map_or(Value::Null, Value::from))
    });
    // Where the page's log picture addresses start (`<base>/<paneId>/<hash>`).
    methods.add("imageBase", |host: Arc<Host>, _| async move { Ok(Value::from(image_base(crate::files::frame_scheme(&host.app)))) });
}

#[cfg(test)]
mod tests {
    use super::*;
    use mighty_core::Wire;
    use serde_json::json;

    fn snapshot() -> AppSnapshot {
        let hash = "a".repeat(64);
        AppSnapshot::read(&json!({"version": 1, "workspaces": [{"id": "w1", "path": "/w", "createdAt": "t"}], "sessions": [{"id": "s1", "workspaceId": "w1", "createdAt": "t",
            "logs": [
                {"id": "e1", "kind": "assistant", "text": "", "timestamp": "t", "activity": {"id": "a1", "provider": "claude", "kind": "command", "state": "completed", "summary": "ls", "output": "whole\nlog\noutput"}},
                {"id": "e2", "kind": "image", "text": "shot", "timestamp": "t", "images": [{"hash": hash, "mediaType": "image/png", "width": 1, "height": 1, "bytes": 1, "source": "a.png"}]}],
            "graphRuns": [{"id": "r1", "rootEntries": [], "resultEntries": [], "agents": [{"id": "g1", "entries": [
                {"id": "e3", "kind": "assistant", "text": "", "timestamp": "t", "activity": {"id": "a3", "provider": "claude", "kind": "command", "state": "completed", "summary": "cat", "output": "agent output"}}]}]}]}]}))
        .unwrap()
    }

    #[test]
    fn the_whole_output_comes_from_the_hosts_log_and_runs() {
        let state = snapshot();
        assert_eq!(activity_output(&state, "s1", "e1").as_deref(), Some("whole\nlog\noutput"));
        assert_eq!(activity_output(&state, "s1", "e3").as_deref(), Some("agent output"), "an agent's entry in a run");
        assert_eq!(activity_output(&state, "s1", "e2"), None, "no tool call");
        assert_eq!(activity_output(&state, "s1", "nope"), None);
        assert_eq!(activity_output(&state, "gone", "e1"), None);
    }

    #[test]
    fn a_picture_address_names_a_pane_and_a_hash_only() {
        let hash = "0123456789abcdefABCDEF0123456789abcdef0123456789abcdef0123456789";
        assert_eq!(image_path(&format!("/s1/{hash}")), Some(("s1".into(), hash.into())));
        assert_eq!(image_path(&format!("/a%2Db_c/{hash}")).map(|p| p.0), Some("a-b_c".into()), "percent-decoded");
        for bad in [
            format!("/s1/{}", &hash[1..]),
            format!("/s1/{hash}/x"),
            format!("/s1/{}", "g".repeat(64)),
            format!("/../{hash}"),
            format!("/%2F..%2Fetc/{hash}"),
            format!("//{hash}"),
            format!("/{}/{hash}", "s".repeat(PANE_ID_LIMIT + 1)),
            format!("s1/{hash}"),
            "/".into(),
        ] {
            assert_eq!(image_path(&bad), None, "{bad}");
        }
    }

    #[test]
    fn a_picture_is_found_only_in_its_panes_log() {
        let state = snapshot();
        let hash = "a".repeat(64);
        assert_eq!(log_image(&state, "s1", &hash).and_then(|i| i.source), Some("a.png".into()));
        assert!(log_image(&state, "s1", &"b".repeat(64)).is_none());
        assert!(log_image(&state, "s2", &hash).is_none());
        let page = image_base("http");
        if cfg!(windows) { assert_eq!(page, "http://mightyimage.localhost") } else { assert_eq!(page, "mightyimage://localhost") }
    }
}
