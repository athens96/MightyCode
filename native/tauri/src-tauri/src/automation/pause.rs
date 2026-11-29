//! MC-144: what 모두 멈추고 지금 자동 실행도 중지 stops: the panes where a schedule's or a trigger's run goes on now, and the requests that
//! wait in a pane's queue behind a run that is someone else's (a person's, say), which goes on.

use std::collections::HashSet;

use mighty_core::automation::records::RunRecord;

/// What to stop.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Plan {
    /// The panes whose run is an automatic one.
    pub stop: Vec<String>,
    /// The records whose request still waits in their pane's queue, with the pane.
    pub queued: Vec<(String, String)>,
}

/// The plan for the unsettled `records`, `awaiting` the ids whose request was queued and has not started.
pub fn plan(records: &[RunRecord], awaiting: &HashSet<String>) -> Plan {
    let mut out = Plan::default();
    for record in records.iter().filter(|r| !r.state.finished()) {
        let Some(pane) = record.pane.clone() else { continue };
        if awaiting.contains(&record.id) {
            out.queued.push((record.id.clone(), pane));
        } else if !out.stop.contains(&pane) {
            out.stop.push(pane);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(id: &str, state: &str, pane: Option<&str>) -> RunRecord {
        serde_json::from_value(serde_json::json!({
            "id": id, "workspace": "w", "workspaceName": "Shop", "name": id, "origin": "app", "kind": "schedule", "reason": "r",
            "firedAt": "2026-11-29T09:00:00Z", "state": state, "pane": pane
        }))
        .unwrap()
    }

    #[test]
    fn a_person_s_run_goes_on_and_what_waits_behind_it_does_not() {
        let records = [
            record("going", "running", Some("a")),
            record("behind-it", "running", Some("a")),
            record("behind-a-person", "running", Some("b")),
            record("card", "blocked", Some("c")),
            record("over", "done", Some("d")),
            record("making-its-pane", "running", None),
        ];
        let awaiting: HashSet<String> = ["behind-it".to_string(), "behind-a-person".to_string()].into();
        let pair = |id: &str, pane: &str| (id.to_string(), pane.to_string());
        assert_eq!(
            plan(&records, &awaiting),
            Plan { stop: vec!["a".into(), "c".into()], queued: vec![pair("behind-it", "a"), pair("behind-a-person", "b")] }
        );
    }
}
