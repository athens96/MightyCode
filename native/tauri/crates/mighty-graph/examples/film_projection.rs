//! MC-463: the diagram's words for the intro video (marketing/intro-video). It reads demo panes from stdin and prints each pane's `mighty`
//! message, made by the very projection the app pushes to its page, so the film never shows words the app would not.
//! stdin: `[{"session": RunSession, "cards": {execution key: card}, "open": [block id]}]`; stdout: `[{"session", "mighty"}]`.

use std::collections::HashMap;
use std::io::Read;

use mighty_core::json::Wire;
use mighty_core::locale::Locale;
use mighty_core::model::RunSession;
use mighty_graph::images::AgentImageLocation;
use mighty_graph::ouroboros_execution;
use mighty_graph::view::{ExecutionDashboard, MightyPane, MightySent, Sources, project};
use serde_json::{Value, json};

struct Cards(Value);

impl ExecutionDashboard for Cards {
    fn block_status(&self, key: &str) -> String {
        self.0[key]["status"].as_str().unwrap_or("starting").into()
    }
    fn card(&self, key: &str, _list_open: bool) -> Option<Value> {
        self.0.get(key).cloned()
    }
}

fn main() {
    let mut text = String::new();
    std::io::stdin().read_to_string(&mut text).expect("stdin");
    let panes: Vec<Value> = serde_json::from_str(&text).expect("a list of panes");
    let locale = Locale::new("ko");
    let locate = |_: &str, _: Option<&str>| AgentImageLocation::Refused;
    let zone = chrono::FixedOffset::east_opt(9 * 3600);
    let mut out = vec![];
    for pane in panes {
        let mut session = RunSession::read(&pane["session"]).expect("a pane");
        for run in session.graph_runs.iter_mut().flatten() {
            mighty_core::normalize::refresh_result(run);
        }
        let links = ouroboros_execution::extract(session.graph_runs());
        let executions: Vec<(String, String)> = links.iter().map(|l| (l.run_id.clone(), l.key())).collect();
        let dashboard = Cards(pane["cards"].clone());
        let mut state = MightyPane::default();
        state.expanded.extend(pane["open"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from));
        let sources = Sources {
            older: &[],
            history: None,
            pending_plan: false,
            executions: &executions,
            dashboard: &dashboard,
            root: None,
            images: &locate,
            tails: &HashMap::new(),
            definitions: &HashMap::new(),
            catalog: None,
            style: None,
            animations: true,
            zone,
            earlier_requests: 0,
        };
        let model = project(&session, &mut state, &sources, &locale);
        let mighty = MightySent::new().message(session.id(), &model);
        let session: Value = serde_json::from_str(&session.to_json()).expect("the pane's JSON");
        out.push(json!({ "session": session, "mighty": mighty }));
    }
    println!("{}", Value::from(out));
}
