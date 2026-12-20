//! MC-503: a pane's Mighty diagram for the browser (`GET /m1/sessions/{id}/mighty`): the pane's fields the diagram reads, its runs as
//! the desktop page holds them, and the first, whole `mighty` message the page gets for it (`MightySent::new().message`), so the
//! browser draws what the desktop draws. The reply travels in one relay frame: one over [`FLOW_LIMIT`] leaves out its oldest runs
//! (`trimmed`), and a single run still too big has its long texts clipped rather than the pane failing.

use mighty_core::model::RunSession;
use mighty_graph::view::{MightyProjection, MightySent};

use super::*;

/// The most the reply may take: a relay frame (`relay::cipher::MAXIMUM_PLAINTEXT`, 1 MiB) less the reply's envelope, with room left.
pub const FLOW_LIMIT: usize = 900_000;

/// The page's `RunSession` fields (models.ts) the diagram reads. The rest of the record (resume id, folders, links to other panes,
/// the transcript, the settings: MC-506 grants those apart) stays on the host; `draft` and `logs` go empty.
const SESSION_FIELDS: [&str; 17] = [
    "id",
    "workspaceId",
    "title",
    "kind",
    "status",
    "model",
    "provider",
    "createdAt",
    "graphRuns",
    "graphViewMode",
    "graphResultSize",
    "graphPlanSize",
    "graphBlockSizes",
    "graphSizesLayout",
    "flowLogCollapsed",
    "todoProgress",
    "planHistory",
];

/// How many times the oldest runs are cut further before the long texts are.
const ROUNDS: usize = 8;

/// The texts a reply still too big with one run is clipped to, in UTF-16 units, longest first. Never under an id's length: the blocks
/// and the runs find each other by id.
const CLIPS: [usize; 4] = [32_768, 8_192, 2_048, 512];

/// `{session, mighty, trimmed}` for one pane: `pane` as the projection drew it (its window, its draft cleared) written as the desktop
/// page receives it (`RunSession::write_page`, the agents' output files left out) and held to [`SESSION_FIELDS`], and `model` as the
/// page's first `mighty` message without its envelope (`kind`, `paneId`). `trimmed`: how many of the oldest runs were left out.
pub fn flow_model(pane: &RunSession, model: &MightyProjection, trimmed: usize) -> Value {
    let mut out = mighty_core::json::JsonOut::page();
    pane.write_page(&mut out);
    let mut session = match serde_json::from_str(&out.finish()) {
        Ok(Value::Object(fields)) => fields,
        _ => Map::new(),
    };
    session.retain(|key, _| SESSION_FIELDS.contains(&key.as_str()));
    session.insert("draft".into(), json!(""));
    session.insert("logs".into(), json!([]));
    let mut mighty = match MightySent::new().message(pane.id(), model) {
        Some(Value::Object(fields)) => fields,
        _ => Map::new(),
    };
    for envelope in ["kind", "paneId", "removed"] {
        mighty.remove(envelope);
    }
    // The first message leaves out what it has none of; the browser reads every member.
    for (key, empty) in [("blocks", json!({})), ("inputs", Value::Null), ("older", json!([])), ("timeline", Value::Null)] {
        mighty.entry(key).or_insert(empty);
    }
    json!({"session": session, "mighty": mighty, "trimmed": trimmed})
}

/// The reply for one pane: `project(skip)` ([`PhoneDesk::web_mighty`]) with more of its oldest runs left out until the body fits
/// [`FLOW_LIMIT`], then the newest run's long texts clipped. None from `project`: the pane is not there (404).
pub(super) fn fit(project: impl Fn(usize) -> Option<Value>, revision: i64) -> Result<MobileReply, MobileError> {
    let mut skip = 0;
    let mut value = Value::Null;
    for _ in 0..ROUNDS {
        value = envelope(project(skip).ok_or_else(not_found)?, revision);
        let body = value_body(&value);
        if body.len() <= FLOW_LIMIT {
            return Ok(reply(200, body));
        }
        match next_skip(&value, body.len()) {
            Some(next) if next > skip => skip = next,
            _ => break,
        }
    }
    for limit in CLIPS {
        clip(&mut value, limit);
        let body = value_body(&value);
        if body.len() <= FLOW_LIMIT {
            return Ok(reply(200, body));
        }
    }
    // Past the last clip the frame's own limit decides (a 413 rather than a frame the relay refuses).
    Ok(reply(200, value_body(&value)))
}

/// `protocol` (written first by [`value_body`]), `revision`, then the model's members.
fn envelope(model: Value, revision: i64) -> Value {
    let mut out = Map::new();
    out.insert("revision".into(), json!(revision));
    if let Value::Object(fields) = model {
        out.extend(fields);
    }
    Value::Object(out)
}

/// How many of the oldest runs to leave out so the reply fits: each run is taken to cost its share of the whole reply by the size of
/// its own record (its blocks grow with it), and the newest runs are kept while they fit. At least one more run goes than before, and
/// the newest always stays; None with one run or none left.
fn next_skip(value: &Value, size: usize) -> Option<usize> {
    let runs = value["session"]["graphRuns"].as_array().filter(|runs| runs.len() > 1)?;
    let sizes: Vec<usize> = runs.iter().map(|run| value_body(run).len()).collect();
    let scale = size as f64 / sizes.iter().sum::<usize>().max(1) as f64;
    let budget = FLOW_LIMIT as f64 / scale;
    let (mut kept, mut used) = (0, 0.0);
    for run in sizes.iter().rev() {
        used += *run as f64;
        if used > budget {
            break;
        }
        kept += 1;
    }
    let kept = kept.clamp(1, runs.len() - 1);
    let trimmed = value["trimmed"].as_u64().unwrap_or(0) as usize;
    Some(trimmed + runs.len() - kept)
}

/// Every text longer than `limit` UTF-16 units cut to it, with an ellipsis that says so.
fn clip(value: &mut Value, limit: usize) {
    match value {
        Value::String(text) if wire::utf16_len(text) > limit => {
            let mut cut = wire::clean(text, limit.saturating_sub(1));
            cut.push('…');
            *text = cut;
        }
        Value::Array(items) => items.iter_mut().for_each(|item| clip(item, limit)),
        Value::Object(fields) => fields.values_mut().for_each(|item| clip(item, limit)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A model of `runs` runs, each carrying `size` bytes of output in its record and its block, as the desk would answer it with
    /// `skip` of the oldest left out.
    fn model(runs: usize, size: usize, skip: usize) -> Value {
        let kept: Vec<usize> = (skip.min(runs - 1)..runs).collect();
        let text = |n: usize| format!("run {n} ") + &"x".repeat(size);
        json!({
            "session": {
                "id": "p", "kind": "claude", "draft": "", "logs": [],
                "graphRuns": kept.iter().map(|n| json!({"id": format!("r{n}"), "finalOutput": text(*n)})).collect::<Vec<_>>(),
            },
            "mighty": {
                "blocks": kept.iter().map(|n| (format!("r{n}:result"), json!({"title": text(*n)}))).collect::<Map<_, _>>(),
                "inputs": {}, "older": [], "timeline": null,
            },
            "trimmed": skip.min(runs - 1),
        })
    }

    fn read(reply: &MobileReply) -> Value {
        assert_eq!(reply.status, 200, "{}", reply.body);
        serde_json::from_str(&reply.body).expect("a JSON reply")
    }

    #[test]
    fn a_small_pane_goes_whole() {
        let reply = fit(|skip| Some(model(2, 100, skip)), 7).expect("a reply");
        let value = read(&reply);
        assert_eq!((value["protocol"].clone(), value["revision"].clone(), value["trimmed"].clone()), (json!(1), json!(7), json!(0)));
        assert_eq!(value["session"]["graphRuns"].as_array().map(Vec::len), Some(2));
    }

    #[test]
    fn a_pane_too_big_for_a_frame_leaves_out_its_oldest_runs() {
        let asked = std::sync::Mutex::new(vec![]);
        let reply = fit(
            |skip| {
                asked.lock().unwrap().push(skip);
                Some(model(40, 60_000, skip))
            },
            3,
        )
        .expect("a reply");
        assert!(reply.body.len() <= FLOW_LIMIT, "{} bytes", reply.body.len());
        let value = read(&reply);
        let trimmed = value["trimmed"].as_u64().expect("trimmed") as usize;
        let runs = value["session"]["graphRuns"].as_array().expect("runs");
        assert!(trimmed > 0 && trimmed + runs.len() == 40, "{trimmed} + {}", runs.len());
        assert_eq!(runs.last().unwrap()["id"], "r39", "the newest run stays");
        assert_eq!(runs[0]["id"], format!("r{trimmed}"));
        assert!(runs.len() >= 5, "the reply keeps as many runs as fit: {}", runs.len());
        assert!(asked.lock().unwrap().len() <= 3, "a few projections, not one per run: {:?}", asked.lock().unwrap());
    }

    #[test]
    fn one_run_too_big_is_clipped_rather_than_refused() {
        // Non-ASCII goes as \uXXXX: six bytes on the wire for each of these.
        let reply = fit(
            |skip| {
                let mut value = model(3, 10, skip);
                for run in value["session"]["graphRuns"].as_array_mut().unwrap() {
                    run["finalOutput"] = json!("한".repeat(400_000));
                }
                Some(value)
            },
            1,
        )
        .expect("a reply");
        assert!(reply.body.len() <= FLOW_LIMIT, "{} bytes", reply.body.len());
        let value = read(&reply);
        assert_eq!(value["trimmed"], 2, "every older run went first");
        let output = value["session"]["graphRuns"][0]["finalOutput"].as_str().unwrap();
        assert!(output.ends_with('…') && output.chars().count() <= 32_768, "{}", output.chars().count());
        assert_eq!(value["session"]["graphRuns"][0]["id"], "r2", "ids are never clipped");
    }

    #[test]
    fn a_pane_the_desk_cannot_project_is_not_found() {
        assert_eq!(fit(|_| None, 1).err(), Some(not_found()));
    }
}
