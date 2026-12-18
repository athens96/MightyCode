//! MC-492: what each request cost, tied to the request that started its run. A run starts as one user entry of its pane (the request)
//! and its diagram run; when it ends, what the agent said it cost (the usage ledger's figure for that run) is kept under that entry and
//! that run, never under "the pane's latest request" or "the oldest one waiting". Two requests whose runs end in another order than they
//! started (two panes of the same bot, a worktree child) each keep their own; a run that ends without a start this app saw (it began
//! before the app restarted) is tied to nothing. A run whose agent gave no cost keeps none: nothing is guessed.
//!
//! Kept in `<data>/request-costs.json`, so a cost stays tied to its request after the app opens again; a run's end counted twice (an
//! event sent again) is kept once.
//!
//! Read by `bot_answer` (bot.rs: a request's own `costUsd`) and the bots' reports (bot_report.rs: a report of a request that was no
//! schedule's run gets its run's cost), which the phone reads too.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};

use serde::{Deserialize, Serialize};

use crate::host::Host;

/// The most requests' costs kept; the oldest go first.
pub const MAXIMUM_KEPT: usize = 2048;

/// One run's cost, under the request (the user entry) it started as.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestCost {
    pub pane: String,
    /// The user entry the run started as.
    pub entry: String,
    /// The diagram run it was (reports name it), when it had one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<String>,
    #[serde(rename = "costUSD")]
    pub cost_usd: f64,
    /// RFC 3339: when it ended.
    pub at: String,
}

/// The run going on in a pane: the request it started as.
#[derive(Debug, Clone, PartialEq)]
struct Going {
    entry: String,
    run: Option<String>,
}

/// The kept costs, and (not kept) each pane's run going on now.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct RequestCosts {
    #[serde(default)]
    costs: Vec<RequestCost>,
    #[serde(skip)]
    going: HashMap<String, Going>,
}

impl RequestCosts {
    /// A run started in `pane` as the user entry `entry` (its diagram run `run`).
    pub fn started(&mut self, pane: &str, entry: &str, run: Option<&str>) {
        self.going.insert(pane.to_string(), Going { entry: entry.to_string(), run: run.map(str::to_string) });
    }

    /// The run going on in `pane` ended, costing `cost` when the agent said: kept under its request. None when no start of it was seen
    /// (it is tied to nothing), when it cost nothing known, or when that run's end was already kept (sent twice).
    pub fn finished(&mut self, pane: &str, cost: Option<f64>, at: &str) -> Option<RequestCost> {
        let going = self.going.remove(pane)?;
        let cost = cost.filter(|c| c.is_finite() && *c >= 0.0)?;
        let kept = |c: &RequestCost| c.pane == pane && c.entry == going.entry && c.run == going.run;
        if going.run.is_some() && self.costs.iter().any(kept) {
            return None;
        }
        let record = RequestCost { pane: pane.to_string(), entry: going.entry, run: going.run, cost_usd: cost, at: at.to_string() };
        self.costs.push(record.clone());
        if self.costs.len() > MAXIMUM_KEPT {
            let over = self.costs.len() - MAXIMUM_KEPT;
            self.costs.drain(..over);
        }
        Some(record)
    }

    /// What the request `entry` of `pane` cost (each of its runs together); None when no cost of it is known.
    pub fn of_entry(&self, pane: &str, entry: &str) -> Option<f64> {
        sum(self.costs.iter().filter(|c| c.pane == pane && c.entry == entry))
    }

    /// What the diagram run `run` cost; None when it is not known.
    pub fn of_run(&self, run: &str) -> Option<f64> {
        sum(self.costs.iter().filter(|c| c.run.as_deref() == Some(run)))
    }

    /// The costs read from `file` (none when it is missing or damaged).
    pub fn load(file: &Path) -> RequestCosts {
        std::fs::read(file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
    }

    /// The costs written to `file` (the runs going on are not).
    pub fn save(&self, file: &Path) -> std::io::Result<()> {
        let bytes = serde_json::to_vec(self).map_err(std::io::Error::other)?;
        mighty_core::automation::write_atomic(file, &bytes)
    }
}

fn sum<'a>(costs: impl Iterator<Item = &'a RequestCost>) -> Option<f64> {
    costs.map(|c| c.cost_usd).fold(None, |total, cost| Some(total.unwrap_or(0.0) + cost))
}

struct Book {
    loaded: bool,
    costs: RequestCosts,
}

static BOOK: LazyLock<Mutex<Book>> = LazyLock::new(|| Mutex::new(Book { loaded: false, costs: RequestCosts::default() }));

fn file(host: &Host) -> PathBuf {
    host.data_dir.join("request-costs.json")
}

fn with_book<T>(host: &Host, run: impl FnOnce(&mut RequestCosts) -> T) -> T {
    let mut book = BOOK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if !book.loaded {
        let going = std::mem::take(&mut book.costs.going);
        book.costs = RequestCosts::load(&file(host));
        book.costs.going = going;
        book.loaded = true;
    }
    run(&mut book.costs)
}

/// The user entry a run of `pane` starts as: its newest request in the run service's state (the request was laid in before the start).
fn starting_entry(host: &Host, pane: &str) -> Option<String> {
    let snapshot = host.runs()?.service.snapshot();
    let session = snapshot.session(pane)?;
    session.logs().iter().rev().find(|e| e.kind() == "user").map(|e| e.id().to_string()).filter(|id| !id.is_empty())
}

/// runs.rs: a run of an agent pane starts (`RequestStarting`).
pub fn on_request_starting(host: &Arc<Host>, request: &mighty_run::model::StartRunRequest) {
    if request.kind == "shell" {
        return;
    }
    let Some(entry) = starting_entry(host, &request.session_id) else { return };
    with_book(host, |costs| costs.started(&request.session_id, &entry, request.graph_run_id.as_deref()));
}

/// runs.rs: the run of `pane` ended with what the ledger counted it cost: kept under its request, and a bot's report of that run (a
/// request that was no schedule's run) gets it.
pub fn on_run_finished(host: &Arc<Host>, pane: &str, cost: Option<f64>) {
    let at = chrono::Utc::now().to_rfc3339();
    let kept = with_book(host, |costs| {
        let kept = costs.finished(pane, cost, &at)?;
        let total = kept.run.as_deref().and_then(|run| costs.of_run(run));
        if host.writes() {
            let _ = costs.save(&file(host));
        }
        Some((kept, total))
    });
    if let Some((RequestCost { run: Some(run), .. }, Some(total))) = kept {
        crate::bot_report::run_cost(host, &run, total);
    }
}

/// What the request `entry` of `pane` cost, when known.
pub fn of_entry(host: &Host, pane: &str, entry: &str) -> Option<f64> {
    with_book(host, |costs| costs.of_entry(pane, entry))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A and B start in two panes of one bot; B ends first: each keeps its own cost, never the other's.
    #[test]
    fn requests_that_end_out_of_order_keep_their_own_costs() {
        let mut costs = RequestCosts::default();
        costs.started("bot-pane", "entry-a", Some("run-a"));
        costs.started("bot-child", "entry-b", Some("run-b"));
        costs.finished("bot-child", Some(0.20), "t1").unwrap();
        costs.finished("bot-pane", Some(0.05), "t2").unwrap();
        assert_eq!(costs.of_entry("bot-pane", "entry-a"), Some(0.05));
        assert_eq!(costs.of_entry("bot-child", "entry-b"), Some(0.20));
        assert_eq!((costs.of_run("run-a"), costs.of_run("run-b")), (Some(0.05), Some(0.20)));
        // In one pane, the next request's run is its own.
        costs.started("bot-pane", "entry-c", Some("run-c"));
        costs.finished("bot-pane", Some(0.30), "t3").unwrap();
        assert_eq!(costs.of_entry("bot-pane", "entry-a"), Some(0.05), "an earlier request keeps its cost");
        assert_eq!(costs.of_entry("bot-pane", "entry-c"), Some(0.30));
    }

    /// No cost is guessed: a run that gave none, a run whose start was not seen, and a request never run are unknown.
    #[test]
    fn an_unknown_cost_stays_unknown() {
        let mut costs = RequestCosts::default();
        costs.started("p", "e1", Some("r1"));
        assert_eq!(costs.finished("p", None, "t"), None, "the agent said no cost");
        assert_eq!(costs.of_entry("p", "e1"), None);
        assert_eq!(costs.finished("p", Some(0.4), "t"), None, "a run whose start this app never saw is tied to nothing");
        assert_eq!(costs.of_entry("p", "e1"), None);
        costs.started("p", "e2", None);
        assert_eq!(costs.finished("p", Some(f64::NAN), "t"), None, "no number that is none");
        assert_eq!(costs.of_entry("p", "never"), None);
    }

    /// Kept across the app opening again, and one run's end counted once.
    #[test]
    fn costs_outlive_a_restart_and_are_kept_once() {
        let dir = std::env::temp_dir().join(format!("mc492-request-costs-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("request-costs.json");
        let mut costs = RequestCosts::default();
        costs.started("p", "e1", Some("r1"));
        costs.finished("p", Some(0.12), "t").unwrap();
        costs.started("p", "e2", Some("r2"));
        costs.save(&path).unwrap();
        let mut again = RequestCosts::load(&path);
        assert_eq!(again.of_entry("p", "e1"), Some(0.12));
        assert_eq!(again.finished("p", Some(0.5), "t"), None, "a run going on before the restart is tied to nothing after it");
        again.started("p", "e1", Some("r1"));
        assert_eq!(again.finished("p", Some(0.12), "t"), None, "the same run's end sent again is kept once");
        assert_eq!(again.of_entry("p", "e1"), Some(0.12));
        // One request whose run went on as a second run (continued after a switch) adds that run.
        again.started("p", "e1", Some("r1b"));
        again.finished("p", Some(0.03), "t").unwrap();
        assert!((again.of_entry("p", "e1").unwrap() - 0.15).abs() < 1e-9);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn only_the_newest_are_kept() {
        let mut costs = RequestCosts::default();
        for n in 0..MAXIMUM_KEPT + 5 {
            costs.started("p", &format!("e{n}"), Some(&format!("r{n}")));
            costs.finished("p", Some(0.01), "t");
        }
        assert_eq!(costs.costs.len(), MAXIMUM_KEPT);
        assert_eq!(costs.of_entry("p", "e0"), None);
        assert_eq!(costs.of_entry("p", &format!("e{}", MAXIMUM_KEPT + 4)), Some(0.01));
    }
}
