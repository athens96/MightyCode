//! MC-346: every block that leaves a full pane's 400-block window, whichever path pushed it out, stays reachable from the disk archive's chain.
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use mighty_core::model::{AppSnapshot, LogEntry, RunSession, Workspace};
use mighty_platform::fake::{FakeProcessHost, FakeShellEnvironment};
use mighty_run::ServiceEvent;
use mighty_run::model::RunEvent;
use mighty_run::providers::ProviderCatalog;
use mighty_run::service::{RunService, RunServiceOptions};

fn service() -> (RunService, tokio::sync::mpsc::UnboundedReceiver<ServiceEvent>) {
    let workspace = Workspace { id: Some("w".into()), path: Some(std::env::temp_dir().display().to_string()), ..Workspace::default() };
    let pane = Arc::new(RunSession {
        id: Some("agent".into()),
        workspace_id: Some("w".into()),
        kind: Some("claude".into()),
        provider: Some("claude".into()),
        ..RunSession::default()
    });
    let snapshot = AppSnapshot { workspaces: Some(vec![workspace]), sessions: Some(vec![pane]), ..AppSnapshot::default() };
    let catalog =
        Arc::new(ProviderCatalog::new(Arc::new(FakeProcessHost::default()), Arc::new(FakeShellEnvironment::new(BTreeMap::new())), None));
    RunService::new(
        snapshot,
        catalog,
        RunServiceOptions {
            plugin_directory: String::new(),
            permission_card: false,
            remote: None,
            configure: None,
            admitting: None,
            binding: None,
            delegation: None,
        },
    )
}

/// What the host's archive (log_window/archive.rs) stores: (pane, next) -> entry, and how `page` walks it.
fn drain(events: &mut tokio::sync::mpsc::UnboundedReceiver<ServiceEvent>, archive: &mut HashMap<String, LogEntry>) {
    while let Ok(event) = events.try_recv() {
        if let ServiceEvent::OlderLog { before, entry, .. } = event {
            archive.insert(before, *entry);
        }
    }
}
fn reachable(archive: &HashMap<String, LogEntry>, from: &str) -> usize {
    let mut next = from.to_string();
    let mut n = 0;
    while let Some(e) = archive.get(&next) {
        n += 1;
        next = e.id().to_string();
    }
    n
}

#[tokio::test]
async fn a_system_note_at_the_cap_keeps_the_archive_chain() {
    let (service, mut events) = service();
    let mut archive = HashMap::new();
    let mut dropped = 0;
    for i in 0..410 {
        service.receive_for_perf(RunEvent::log("agent", "assistant", &format!("line {i}"), Some("claude")));
    }
    dropped += 10;
    drain(&mut events, &mut archive);
    let first = service.snapshot().session("agent").unwrap().logs()[0].id().to_string();
    println!(
        "after 410 log events: logs={} archived={} reachable from logs[0]={}",
        service.snapshot().session("agent").unwrap().logs().len(),
        archive.len(),
        reachable(&archive, &first)
    );
    // What composer::slash_note / reset_conversation / switch_provider do through View::update -> RunService::update.
    service
        .update(|state| {
            let mut next = state.clone();
            let pane = next.sessions_mut().iter_mut().find(|p| p.id() == "agent").unwrap();
            let mut p = (**pane).clone();
            p.logs.get_or_insert_with(Vec::new).push(LogEntry::new(
                "note-1".into(),
                "system",
                "New conversation".into(),
                "2026-12-12T00:00:00Z".into(),
                Some("claude".into()),
            ));
            *pane = Arc::new(p);
            next
        })
        .unwrap();
    dropped += 1;
    for i in 0..5 {
        service.receive_for_perf(RunEvent::log("agent", "assistant", &format!("after {i}"), Some("claude")));
    }
    dropped += 5;
    drain(&mut events, &mut archive);
    let logs = service.snapshot().session("agent").unwrap().logs().to_vec();
    let first = logs[0].id().to_string();
    println!(
        "after note + 5 events: logs={} entries dropped from memory={} archived={} reachable from logs[0]={}",
        logs.len(),
        dropped,
        archive.len(),
        reachable(&archive, &first)
    );
    assert_eq!(reachable(&archive, &first), dropped, "every entry that left the window should be readable from disk");
}

mod common;

/// A user request typed at the cap: RunService::start applies its user entry itself, not through `receive_locked`.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_typed_at_the_cap_keeps_the_archive_chain() {
    use mighty_run::model::{CliCommand, StartRunRequest};
    let root = tempfile::TempDir::with_prefix("mighty-run-test-review-older-log-").unwrap();
    let work = root.path();
    let folder = work.join("workspace");
    std::fs::create_dir_all(&folder).unwrap();
    let plugin = common::plugin(work);
    let record = work.join("replay");
    let command = CliCommand::new(
        common::fake_text(),
        vec!["--replay-cli".into(), "claude-stream-subagents".into(), record.to_string_lossy().into_owned()],
        Some("2.1.322"),
    );
    let catalog = common::catalog(move |_| Some(command.clone()));
    let (service, mut events) = RunService::new(
        AppSnapshot::default(),
        catalog,
        RunServiceOptions {
            plugin_directory: plugin,
            permission_card: false,
            remote: None,
            configure: None,
            admitting: None,
            binding: None,
            delegation: None,
        },
    );
    let workspace = Workspace { name: Some("workspace".into()), path: Some(folder.to_string_lossy().into_owned()), ..Workspace::default() };
    let initial: Vec<LogEntry> = (0..400)
        .map(|i| LogEntry::new(format!("old-{i}"), "assistant", format!("line {i}"), "2026-12-12T00:00:00Z".into(), Some("claude".into())))
        .collect();
    let pane = RunSession {
        id: Some("p".into()),
        workspace_id: workspace.id.clone(),
        kind: Some("claude".into()),
        provider: Some("claude".into()),
        logs: Some(initial.clone()),
        ..RunSession::default()
    };
    service
        .update(|s| AppSnapshot {
            workspaces: Some(vec![workspace.clone()]),
            sessions: Some(vec![Arc::new(pane.clone())]),
            active_workspace_id: workspace.id.clone(),
            ..s.clone()
        })
        .unwrap();
    assert_eq!(service.snapshot().session("p").unwrap().logs().len(), 400);
    let mut archive = HashMap::new();
    drain(&mut events, &mut archive);
    let _ = service.start(StartRunRequest::new("p", workspace.id.as_deref().unwrap(), "claude", "next request")).await;
    // Right after the start: the user entry is in, old-0 is out of memory.
    let snapshot = service.snapshot();
    drain(&mut events, &mut archive);
    service.dispose().await;
    let logs = snapshot.session("p").unwrap().logs();
    let first = logs[0].id().to_string();
    let gone = initial.iter().filter(|e| !logs.iter().any(|l| l.id() == e.id())).count();
    println!(
        "after start: logs={} last={:?}/{:?} initial entries out of memory={} archived={} reachable from logs[0] ({first})={}",
        logs.len(),
        logs.last().unwrap().kind(),
        logs.last().unwrap().text(),
        gone,
        archive.len(),
        reachable(&archive, &first)
    );
    assert_eq!(reachable(&archive, &first), gone, "the entry the request pushed out should be on disk, linked to logs[0]");
}
