//! MC-225: Reciprocal ContinuationLink wire round-trip and normalization invariants.

use std::sync::Arc;

use mighty_core::json::{JsonOut, Wire};
use mighty_core::model::{AppSnapshot, ContinuationLink, FORK_HANDOFF_LIMIT, RunSession, Workspace};
use mighty_core::normalize;
use serde_json::Value;

#[test]
fn continuation_links_round_trip_and_sanitize() {
    let ws = Workspace {
        id: Some("ws1".into()),
        name: Some("Repo".into()),
        path: Some(if cfg!(windows) { r"C:\repo".into() } else { "/repo".into() }),
        ..Workspace::default()
    };
    let mut links = Vec::new();
    // Self-link must be dropped; duplicates deduplicated; handoff stripped on continued_to; capped to 8 newest.
    links.push(ContinuationLink { pane_id: "p1".into(), title: Some("self".into()), provider: Some("claude".into()), handoff: None });
    for i in 0..10 {
        links.push(ContinuationLink {
            pane_id: format!("peer-{i}"),
            title: Some(format!("Peer {i}")),
            provider: Some("codex".into()),
            handoff: Some("should-be-stripped".into()),
        });
    }
    let long_handoff = "x".repeat(FORK_HANDOFF_LIMIT + 500);
    let p1 = RunSession {
        id: Some("p1".into()),
        workspace_id: Some("ws1".into()),
        kind: Some("claude".into()),
        provider: Some("claude".into()),
        continued_from: Some(ContinuationLink {
            pane_id: "p0".into(),
            title: Some("Original".into()),
            provider: Some("claude".into()),
            handoff: Some(long_handoff),
        }),
        continued_to: Some(links),
        ..RunSession::default()
    };
    let snap = AppSnapshot { workspaces: Some(vec![ws]), sessions: Some(vec![Arc::new(p1)]), ..AppSnapshot::default() };
    let normalized = normalize::normalize(&snap, false).unwrap();
    let s = normalized.session("p1").unwrap();

    let from = s.continued_from.as_ref().expect("continued_from kept");
    assert_eq!(from.pane_id, "p0");
    assert_eq!(from.handoff.as_ref().unwrap().chars().count(), FORK_HANDOFF_LIMIT);

    let to = s.continued_to.as_ref().expect("continued_to kept");
    assert_eq!(to.len(), 8, "capped to 8 newest links");
    assert!(to.iter().all(|l| l.pane_id != "p1"), "self-link removed");
    assert!(to.iter().all(|l| l.handoff.is_none()), "handoff stripped from outbound links");
    assert_eq!(to.first().unwrap().pane_id, "peer-2");
    assert_eq!(to.last().unwrap().pane_id, "peer-9");

    let mut out = JsonOut::new();
    normalized.write_with(&mut out, true, false);
    let parsed: Value = serde_json::from_str(&out.finish()).unwrap();
    let reloaded = AppSnapshot::read(&parsed).unwrap();
    assert_eq!(reloaded.session("p1").unwrap().continued_from, s.continued_from);
    assert_eq!(reloaded.session("p1").unwrap().continued_to, s.continued_to);
}
