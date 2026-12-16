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
