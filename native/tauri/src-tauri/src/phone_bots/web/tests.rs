use super::*;
use mighty_core::{
    automation::spec::{Action, FireMode, ScheduleSpec},
    model::{RunSession, Workspace},
};

fn job(workspace: &str, name: &str) -> Job {
    Job {
        key: format!("{workspace}:app:s:{name}"),
        workspace: workspace.into(),
        workspace_name: "shop".into(),
        workspace_path: "/private".into(),
        origin: Origin::App,
        approved: true,
        error: None,
        item: Item::Schedule(ScheduleSpec {
            name: name.into(),
            cron: Some("0 9 * * *".into()),
            enabled: true,
            action: Action {
                prompt: "private prompt".into(),
                mode: FireMode::Heartbeat,
                pane: Some("@helper".into()),
                ..Default::default()
            },
            ..Default::default()
        }),
    }
}
fn desk() -> AppSnapshot {
    let workspace = |id: &str| Workspace { id: Some(id.into()), bot_home: Some(id == "home"), ..Default::default() };
    let bot = |id: &str, handle: &str| {
        Arc::new(RunSession {
            id: Some(id.into()),
            workspace_id: Some("home".into()),
            kind: Some("claude".into()),
            bot: Some(PaneBot { handle: handle.into(), ..Default::default() }),
            ..Default::default()
        })
    };
    AppSnapshot {
        workspaces: Some(vec![workspace("home"), workspace("one"), workspace("two")]),
        sessions: Some(vec![bot("1", "helper"), bot("2", "private")]),
        ..Default::default()
    }
}

#[test]
fn independent_bots_need_their_own_grant_and_jobs_are_filtered_before_name_resolution() {
    let snapshot = desk();
    let mut scope = Scope { workspaces: vec!["one".into(), "home".into()], ..Scope::read_only() };
    let jobs = [job("two", "daily"), job("one", "daily"), job("home", "weekly")];
    assert!(visible(&snapshot, &scope, &jobs).is_empty());
    scope.bots.push("1".into());
    let rows = visible(&snapshot, &scope, &jobs);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].bot.id, "1");
    assert_eq!(rows[0].unique("daily").unwrap().workspace, "one");
    assert_eq!(rows[0].scheduled().count(), 2);
    assert!(!rows[0].owns("two:app:s:daily"));
    scope.workspaces.push("two".into());
    assert!(visible(&snapshot, &scope, &jobs)[0].unique("daily").is_none());
    assert!(visible(&snapshot, &scope, &[])[0].unique("weekly").is_none());
}
#[test]
fn reused_handles_cannot_reveal_reports_of_an_old_pane() {
    let scope = Scope { bots: vec!["1".into()], ..Scope::read_only() };
    let rows = visible(&desk(), &scope, &[]);
    let mut report: Report =
        serde_json::from_value(json!({"id":"report","pane":"old","handle":"helper","summary":"secret","at":"now","status":"ok"})).unwrap();
    assert!(!rows[0].report(&report));
    report.pane = Some("1".into());
    assert!(rows[0].report(&report));
    report.handle = "private".into();
    assert!(!rows[0].report(&report));
}

/// MC-522: the bot home's runs, in the browser: only the jobs it sees, and no error text, step, file change or other pane.
#[test]
fn runs_are_those_of_visible_jobs_without_errors_steps_or_other_panes() {
    let l = Locale::new("en");
    let mut scope = Scope { workspaces: vec!["one".into()], bots: vec!["1".into()], ..Scope::read_only() };
    let jobs = [job("one", "daily"), job("two", "hidden")];
    let record = |id: &str, workspace: &str, name: &str, pane: &str| -> RunRecord {
        serde_json::from_value(json!({
            "id":id,"workspace":workspace,"name":name,"origin":"app","kind":"schedule","reason":"r","firedAt":"2026-12-01T00:00:00Z",
            "state":"failed","error":"/private SECRET","pane":pane,"url":"file:///SECRET",
            "steps":[{"id":"s","kind":"run","state":"failed","ms":1,"note":"SECRET"}]
        }))
        .unwrap()
    };
    let records = [record("a", "one", "daily", "1"), record("b", "two", "hidden", "1"), record("c", "one", "daily", "SECRET")];
    let rows = visible(&desk(), &scope, &jobs);
    let runs = run_rows(&l, &rows[0], &records, &HashSet::new(), &HashSet::new());
    assert_eq!(runs.iter().map(|r| r["id"].as_str().unwrap()).collect::<Vec<_>>(), ["a", "c"]);
    assert_eq!((runs[0]["pane"].as_str(), runs[1].get("pane")), (Some("1"), None));
    assert!(!json!(runs).to_string().contains("SECRET"), "{runs:?}");
    // The day's spending is told only when every job of the bot is seen.
    assert!(!rows[0].whole(&jobs));
    scope.workspaces.push("two".into());
    assert!(visible(&desk(), &scope, &jobs)[0].whole(&jobs));
}

/// A job another bot's end starts: the reason names that bot, so it is told only to a browser that sees it.
#[test]
fn a_run_names_the_bot_that_began_it_only_to_a_browser_that_sees_that_bot() {
    let l = Locale::new("en");
    let scope = Scope { workspaces: vec!["one".into()], bots: vec!["1".into()], ..Scope::read_only() };
    let chained: mighty_core::automation::spec::TriggerSpec = serde_json::from_value(json!({
        "name":"after","on":{"type":"bot","bot":"@private","on":["done"]},"action":{"prompt":"p","mode":"heartbeat","pane":"@helper"}
    }))
    .unwrap();
    let jobs = [job("one", "daily"), Job { key: "one:app:t:after".into(), item: Item::Trigger(chained), ..job("one", "after") }];
    let record = |id: &str, name: &str, kind: &str, reason: &str| -> RunRecord {
        serde_json::from_value(json!({
            "id":id,"workspace":"one","name":name,"origin":"app","kind":kind,"reason":reason,
            "firedAt":"2026-12-01T00:00:00Z","state":"done","pane":"1"
        }))
        .unwrap()
    };
    let records = [record("a", "after", "bot", "@private done"), record("b", "daily", "schedule", "Schedule")];
    let rows = visible(&desk(), &scope, &jobs);
    let runs = |bots: &[&str]| run_rows(&l, &rows[0], &records, &HashSet::new(), &bots.iter().map(|b| PaneBot::key(b)).collect());
    let hidden = runs(&["helper"]);
    assert_eq!(hidden.len(), 2, "{hidden:?}");
    assert!(!json!(hidden).to_string().contains("private"), "{hidden:?}");
    assert_eq!(hidden[1]["reason"], "Schedule");
    assert_eq!(runs(&["helper", "private"])[0]["reason"], "@private done");
}

#[test]
fn a_wrong_definition_keeps_its_error_on_the_computer() {
    let l = Locale::new("en");
    let mut wrong = job("one", "daily");
    assert_eq!(held(&l, &wrong, false), None);
    assert!(held(&l, &wrong, true).is_some());
    wrong.error = Some("/private/.mighty.yaml".into());
    assert_eq!(held(&l, &wrong, false), None);
}
