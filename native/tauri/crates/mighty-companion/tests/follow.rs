//! Which agent the pet follows (C# MainWindow.Companion.cs `RefreshCompanion` and the pager's actions): the most pressing one, a page
//! the user turned to while its agent is busy, a finished run's six seconds, and the card key's guard.

use mighty_companion::follow::{self, Agent, Follower, Panel};

fn agent(id: &str, status: &str, seen: i64) -> Agent {
    Agent { id: id.into(), status: status.into(), activity: None, started: Some(1), last_observed: Some(seen) }
}

#[test]
fn the_most_pressing_agent_is_followed_until_one_is_paged_to() {
    let mut follower = Follower::default();
    let agents = [agent("a", "running", 5), agent("b", "waiting", 1), agent("c", "running", 9)];
    let followed = follower.refresh(&agents, true, 0.0);
    assert_eq!(
        (followed.shown.as_deref(), followed.row, followed.position, followed.count),
        (Some("b"), 6, 2, 3),
        "a waiting agent comes first"
    );
    assert_eq!(followed.panel, Panel::Progress, "another agent opens the bubble");
    let pages: Vec<String> = agents.iter().map(|a| a.id.clone()).collect();
    follower.page(&pages, 1);
    assert_eq!(follower.refresh(&agents, true, 1.0).shown.as_deref(), Some("c"), "the next page is pinned");
    let done = [agent("a", "running", 5), agent("b", "waiting", 1), agent("c", "completed", 9)];
    assert_eq!(follower.refresh(&done, true, 2.0).shown.as_deref(), Some("b"), "a pin clears once its agent is no longer busy");
}

#[test]
fn a_finished_run_celebrates_for_six_seconds_then_puts_its_bubble_away() {
    let mut follower = Follower::default();
    let done = [agent("a", "completed", 1)];
    let first = follower.refresh(&done, true, 10.0);
    assert!(first.panel == Panel::Progress && first.row == 4, "{first:?}");
    let later = follower.refresh(&done, true, 16.5);
    assert!(later.panel == Panel::Closed && later.row == 0, "{later:?}");
    // A click on the pet opens it again, and it stays.
    follower.advance();
    assert_eq!(follower.refresh(&done, true, 30.0).panel, Panel::Progress);
    follower.advance();
    assert_eq!(follower.refresh(&done, true, 40.0).panel, Panel::Preview);
}

#[test]
fn a_request_card_is_keyed_by_its_tool_and_input() {
    let one = follow::card_key(Some(("run", "req", "Bash", "{\"command\":\"ls\"}")), Some("run"));
    let other = follow::card_key(Some(("run", "req", "Bash", "{\"command\":\"rm\"}")), Some("run"));
    assert!(one.starts_with("run|req|") && one.len() == "run|req|".len() + 64 && one != other);
    assert_eq!(follow::card_key(None, Some("pane")), "pane");
    assert_eq!(follow::card_key(None, None), "idle");
}

/// Review M4: the pager's raised hand turns to the pane of the oldest request, whatever order a refresh lists them in.
#[test]
fn the_raised_hand_turns_to_the_oldest_request() {
    let pair = |key: &str, pane: &str| (key.to_string(), pane.to_string());
    let mut waiting = follow::Waiting::default();
    assert!(waiting.observe(&[pair("a|1", "a")]).is_empty());
    waiting.observe(&[pair("c|3", "c"), pair("b|2", "b"), pair("a|1", "a")]);
    assert_eq!(waiting.panes(), ["a", "c", "b"]);
    assert_eq!(waiting.observe(&[pair("b|2", "b"), pair("c|3", "c")]), ["a|1"]);
    assert_eq!(waiting.panes(), ["c", "b"]);
    let mut follower = Follower::default();
    follower.refresh(&[agent("b", "waiting", 9), agent("c", "waiting", 1)], true, 0.0);
    follower.pin_pending(&waiting.panes());
    assert_eq!(follower.refresh(&[agent("b", "waiting", 9), agent("c", "waiting", 1)], true, 1.0).shown.as_deref(), Some("c"));
}

#[test]
fn every_click_advances_even_when_idle_and_the_notice_setting_is_off() {
    for show in [false, true] {
        let mut follower = Follower::default();
        assert_eq!(follower.refresh(&[], show, 0.0).panel, Panel::Closed);
        // MC-461: presses take turns between progress and the preview; they never put the bubble away.
        for panel in [Panel::Progress, Panel::Preview, Panel::Progress, Panel::Preview, Panel::Progress] {
            follower.advance();
            assert_eq!(follower.refresh(&[], show, 1.0).panel, panel);
        }
        follower.close();
        let current = [agent("a", "running", 5)];
        let view = follower.refresh(&current, show, 2.0);
        assert_eq!(view.panel, if show { Panel::Progress } else { Panel::Closed });
    }
}

#[test]
fn preview_keeps_its_source_through_new_work_and_user_requests() {
    let mut follower = Follower::default();
    let shown = [agent("a", "running", 1)];
    follower.refresh(&shown, true, 0.0);
    follower.advance();
    let changed = [agent("b", "running", 8)];
    assert_eq!(follower.refresh(&changed, true, 9.0).panel, Panel::Preview);
    assert_eq!(follower.preview_source(), Some("a"));
    let requests = ["c".to_owned(), "d".to_owned()];
    let request = follower.refresh_with_requests(&changed, &requests, true, 10.0);
    assert_eq!(request.shown.as_deref(), Some("c"));
    follower.advance();
    follower.close();
    follower.page(&requests, 1);
    let next = follower.refresh_with_requests(&changed, &requests, true, 13.0);
    assert_eq!(next.shown.as_deref(), Some("d"));
    assert_eq!(follower.refresh_with_requests(&changed, &[], true, 16.0).panel, Panel::Preview);
    assert_eq!(follower.preview_source(), Some("a"));
    follower.advance();
    assert_eq!(follower.refresh(&changed, true, 17.0).panel, Panel::Progress, "a press on the preview goes back to progress");
    assert_eq!(follower.preview_source(), None);
}

#[test]
fn only_the_completion_timer_runs_and_only_while_the_notice_is_visible() {
    let mut follower = Follower::default();
    let done = [agent("a", "completed", 0)];
    follower.refresh(&done, true, 0.0);
    let requests = ["b".to_owned()];
    follower.refresh_with_requests(&done, &requests, true, 2.5);
    follower.advance();
    follower.refresh_with_requests(&done, &requests, true, 31.0);
    assert!(follower.refresh_with_requests(&done, &[], true, 32.5).celebrating);
    assert_eq!(follower.refresh(&done, true, 35.999).panel, Panel::Progress);
    assert_eq!(follower.refresh(&done, true, 36.0).panel, Panel::Closed);
    follower.refresh_with_requests(&done, &requests, true, 36.1);
    follower.advance();
    assert_eq!(follower.refresh_with_requests(&done, &[], true, 36.2).panel, Panel::Closed);
    let other = [agent("b", "completed", 1)];
    assert_eq!(follower.refresh(&other, true, 37.0).panel, Panel::Progress);
    follower.advance();
    assert_eq!(follower.refresh(&other, true, 73.0).panel, Panel::Preview);
}

#[test]
fn an_automatic_completion_notice_closes_even_if_its_pane_goes_away() {
    let mut follower = Follower::default();
    let first = follower.refresh(&[agent("a", "completed", 1)], true, 0.0);
    assert!(first.panel == Panel::Progress && first.celebrating, "{first:?}");
    // The finished pane is closed two seconds into its six-second notice.
    assert_eq!(follower.refresh(&[], true, 2.0).panel, Panel::Progress, "the notice keeps its six seconds");
    assert_eq!(follower.refresh(&[], true, 6.0).panel, Panel::Closed, "and then goes away");
    // A panel the user opened stays open on an empty state.
    follower.advance();
    assert_eq!(follower.refresh(&[], true, 60.0).panel, Panel::Progress);
}

#[test]
fn a_press_plays_a_wave_or_a_jump_then_the_status_row_returns() {
    use mighty_companion::animation::{JUMP, WAVE, reaction_seconds};
    let mut follower = Follower::default();
    let busy = [agent("a", "running", 1)];
    let row = follower.refresh(&busy, true, 0.0).row;
    assert_eq!(follower.pose(1.0), (row, 1.0), "no press, the status row");
    follower.react(2.0);
    assert_eq!(follower.pose(2.5), (WAVE, 0.5), "the first press waves");
    // A refresh while it plays does not cut it short.
    follower.refresh(&busy, true, 3.0);
    assert_eq!(follower.pose(3.0).0, WAVE);
    let wave = reaction_seconds(WAVE);
    assert!((1.2..2.0).contains(&wave), "whole loops of at least 1.2 s: {wave}");
    assert_eq!(follower.pose(2.0 + wave).0, row, "then the agent's row again");
    follower.react(10.0);
    assert_eq!(follower.pose(10.1).0, JUMP, "the next press jumps");
    follower.react(11.0);
    assert_eq!(follower.pose(11.1).0, WAVE, "a press during a reaction starts the next one");
}
