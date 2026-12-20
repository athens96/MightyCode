//! MC-499: a browser connection reads the host's state again only when something may have moved.
mod support;
use mighty_core::model::LogEntry;
use mighty_remote::{phone::router::WebRouter, web::Scope};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use support::desk::{World, pane};

#[test]
fn an_idle_connection_skips_the_pass_and_a_host_change_is_noticed_at_once() {
    let world = World::new("web-observe");
    world.desk.set_sessions(vec![pane("p", "w")]);
    let passes = Arc::new(AtomicUsize::new(0));
    let counter = passes.clone();
    world.desk.calls().digest = Some(Arc::new(move |_| {
        counter.fetch_add(1, Ordering::SeqCst);
        None
    }));
    let router = WebRouter::new(&world.router, Scope { workspaces: vec!["w".into()], ..Scope::read_only() });
    let first = router.observe().expect("the first pass");
    let read = passes.load(Ordering::SeqCst);
    assert!(read > 0);
    for _ in 0..5 {
        // The phone's 250 ms tick marks the host's router and reads it whether or not anything moved.
        world.router.changed();
        world.router.observe();
        assert_eq!(router.observe(), None);
    }
    // One pane: each of the host's five passes read it once, the browser's connection not at all.
    assert_eq!(passes.load(Ordering::SeqCst), read + 5, "nothing moved, nothing read");
    world.desk.update(|s| {
        let pane = Arc::make_mut(&mut s.sessions_mut()[0]);
        pane.logs = Some(vec![LogEntry::new("e".into(), "assistant", "done".into(), mighty_core::time::now_o(), None)]);
    });
    // The host's change hook marks its router; every browser connection follows.
    world.router.changed();
    let next = router.observe().expect("a moved state");
    assert!(next > first);
    assert!(passes.load(Ordering::SeqCst) > read);
}
