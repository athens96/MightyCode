//! MC-329: the page holds a window of each pane's log (delta.rs `Bridge::window_start`). `extendLogWindow` puts older entries in
//! an on-screen pane's window, sent by the next delta; `paneLogText` is the pane menu's 실행 기록 복사 from the host's whole log,
//! which the page no longer has.

pub mod archive;

use std::sync::Arc;

use mighty_core::locale::Locale;
use mighty_core::model::LogEntry;
use mighty_core::model_label::provider_label;
use serde_json::Value;

use crate::delta::WINDOW_STEP;
use crate::host::{Host, Registry};
use crate::methods::{flag, number, text};

/// The most entries one `extendLogWindow` adds.
const MAX_STEP: usize = 1000;

pub fn register(methods: &mut Registry) {
    archive::register(methods);
    // Replies null; the entries come with the next delta.
    methods.add("extendLogWindow", |host: Arc<Host>, args| async move {
        let count = number(&args, "count").filter(|n| *n >= 1.0).map_or(WINDOW_STEP, |n| (n as usize).min(MAX_STEP));
        if let Some(id) = text(&args, "paneId") {
            host.extend_log_window(id, count);
        }
        Ok(Value::Null)
    });
    // With `copy`, the text goes to the system clipboard here (a page write after the call would no longer be the click's)
    // and the reply is null.
    methods.add("paneLogText", |host: Arc<Host>, args| async move {
        let locale = text(&args, "language").map_or(host.locale, Locale::new);
        // The pane's record under the lock, its text made after.
        let pane = text(&args, "paneId").and_then(|id| host.view().snapshot.session(id).cloned());
        let Some(pane) = pane else { return Ok(Value::Null) };
        let log = log_text(pane.logs(), pane.provider(), &locale);
        if !flag(&args, "copy") || host.smoke.is_some() {
            return Ok(Value::String(log));
        }
        tauri::async_runtime::spawn_blocking(move || crate::platform::clipboard().write_text(&log))
            .await
            .map_err(|error| error.to_string())?
            .map_err(|error| error.to_string())?;
        Ok(Value::Null)
    });
}

/// An entry's role as the copy names it (pane/log.ts `role`, SessionPaneView.swift `role(_:)`).
fn role(entry: &LogEntry, provider: &str, locale: &Locale) -> String {
    match entry.kind.as_deref() {
        Some("user") => locale.get("pane.log.roleUser"),
        Some("assistant") => provider_label(entry.provider.as_deref().unwrap_or(provider)).to_string(),
        Some("output") => locale.get("composer.sessionInfo.output"),
        Some("error") => locale.get("session.state.error"),
        _ => locale.get("pane.log.roleSystem"),
    }
}

/// pane/log.ts `logText`: each entry "[role] text", a blank line between them.
pub fn log_text(logs: &[LogEntry], provider: &str, locale: &Locale) -> String {
    logs.iter()
        .map(|entry| format!("[{}] {}", role(entry, provider, locale), entry.text.as_deref().unwrap_or("")))
        .collect::<Vec<_>>()
        .join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The same text pane/log.test.ts pins for the page's copy.
    #[test]
    fn the_log_text_names_each_role() {
        let entry = |kind: &str, text: &str, provider: Option<&str>| {
            LogEntry::new(format!("{kind}-{text}"), kind, text.into(), "t".into(), provider.map(str::to_string))
        };
        let logs = [
            entry("user", "hi", None),
            entry("assistant", "hello", None),
            entry("assistant", "from codex", Some("codex")),
            entry("output", "ls", None),
            entry("error", "boom", None),
            entry("system", "note", None),
        ];
        let en = Locale::new("en");
        assert_eq!(
            log_text(&logs, "claude", &en),
            format!(
                "[{}] hi\n\n[Claude] hello\n\n[Codex] from codex\n\n[{}] ls\n\n[{}] boom\n\n[{}] note",
                en.get("pane.log.roleUser"),
                en.get("composer.sessionInfo.output"),
                en.get("session.state.error"),
                en.get("pane.log.roleSystem")
            )
        );
        assert_eq!(log_text(&[], "claude", &en), "");
    }
}
