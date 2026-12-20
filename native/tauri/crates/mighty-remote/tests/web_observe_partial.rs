//! A browser given a workspace the phone does not see (the phone held to its shared workspaces) still notices a change there at
//! the next tick, not at the quiet pass (0.8.9 release review).
mod support;
use mighty_core::model::{LogEntry, MobileRemoteSettings};
use mighty_remote::{phone::router::WebRouter, web::Scope};
use std::sync::Arc;
use support::desk::{World, pane};

#[test]
fn a_change_in_a_workspace_only_the_browser_sees_is_noticed_at_once() {
    let world = World::new("web-observe-partial");
    world.desk.set_sessions(vec![pane("p", "w")]);
    // The phone is held to the workspaces shared with it: none here. The browser is given workspace `w`.
    world.desk.update(|s| s.mobile_remote = Some(MobileRemoteSettings { phone_shared_only: true, ..MobileRemoteSettings::default() }));
    world.desk.calls().shared = vec![];
    let router = WebRouter::new(&world.router, Scope { workspaces: vec!["w".into()], ..Scope::read_only() });
    let first = router.observe().expect("the first pass");
    // The phone's tick, as in web_observe.rs.
    world.router.changed();
    world.router.observe();
    assert_eq!(router.observe(), None);
    // A run event in the browser's pane: the host's change hook marks its router.
    world.desk.update(|s| {
        let pane = Arc::make_mut(&mut s.sessions_mut()[0]);
        pane.logs = Some(vec![LogEntry::new("e".into(), "assistant", "done".into(), mighty_core::time::now_o(), None)]);
    });
    world.router.changed();
    let next = router.observe();
    assert!(next.is_some_and(|n| n > first), "the browser's state did not move after a change in its own pane: {next:?}");
}
