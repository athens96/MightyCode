//! MC-526: 다음 루프 개선, the host's side of [`mighty_delegation::loop_points`].
//!
//! - After a loop that needed a repair or was refused ended, one agent that only reads is asked for one point ([`ask_after`]): the agent
//!   that judged the loop, else the loop's own in a conversation of its own. No agent the loop did not use is ever sent its record.
//! - The point waits in the loop's record for the person (`loopPointSave`, `loopPointDrop`). Only a saved one is stored, as a project entry
//!   of the shared memory with the tag `loop-point`, never put into panes by itself (`autoInject` off).
//! - The next loop started in the project is given at most three of them ([`for_start`]), except those switched off (`loop-point-off`).

use std::collections::BTreeMap;
use std::sync::Arc;

use mighty_core::shared_memory::SharedMemoryEntry;
use mighty_core::time;
use mighty_delegation::loop_points::{self, Answer, NextLoopPoint, PointState, TurnWords, UsedPoint};
use mighty_delegation::loops::{LoopRecord, Verdict};
use mighty_delegation::verify::cap_chars;
use serde_json::{Value, json};

use crate::host::{Host, Registry};
use crate::methods::text;
use crate::verify::Context;

/// The shared memory tag of a saved point, and the one more it has while it is switched off.
pub const TAG: &str = "loop-point";
pub const TAG_OFF: &str = "loop-point-off";
const TITLE_CHARS: usize = 80;
const LIMIT: std::time::Duration = std::time::Duration::from_secs(300);

pub fn is_point(entry: &SharedMemoryEntry) -> bool {
    !entry.deleted && entry.tags.iter().any(|t| t == TAG)
}

pub fn is_on(entry: &SharedMemoryEntry) -> bool {
    is_point(entry) && !entry.tags.iter().any(|t| t == TAG_OFF)
}

/// The points a loop starting now is given: the pinned ones first, then the newest.
pub fn chosen(entries: &[SharedMemoryEntry]) -> Vec<UsedPoint> {
    let mut on: Vec<&SharedMemoryEntry> = entries.iter().filter(|e| is_on(e)).collect();
    on.sort_by(|a, b| b.pinned.cmp(&a.pinned).then_with(|| b.updated_at.cmp(&a.updated_at)));
    on.into_iter().take(loop_points::MAXIMUM_POINTS_USED).map(|e| UsedPoint { id: e.id.clone(), text: e.content.clone() }).collect()
}

pub fn for_start(host: &Host, workspace: &str) -> Vec<UsedPoint> {
    chosen(&crate::shared_memory::loop_point_entries(host, workspace))
}

/// Who is asked about `record`: the agent whose judgement counted last (it has read the goal and the work), else the loop's own.
fn order(record: &LoopRecord, own: &str) -> Vec<String> {
    let judge = record
        .judgements
        .iter()
        .rev()
        .filter(|j| matches!(j.verdict, Verdict::Met | Verdict::NotMet))
        .find_map(|j| j.agent.clone())
        .filter(|a| a != own);
    judge.into_iter().chain([own.to_string()]).filter(|a| crate::advisor::ADVISORS.contains(&a.as_str())).collect()
}

/// Looks for a point in the loop that just ended, in the background; the loop's end waits for nothing.
pub fn ask_after(host: &Arc<Host>, ctx: &Context, record: &LoopRecord) {
    if host.smoke.is_some() || host.closing() || !loop_points::worth_asking(record) {
        return;
    }
    let (host, ctx, record) = (host.clone(), ctx.clone(), record.clone());
    tauri::async_runtime::spawn(async move {
        let Some(point) = ask(&host, &ctx, &record).await else { return };
        crate::loops::edit_record(&host, &record.id, |now| {
            // It went on, or was asked again meanwhile: what this answer is about is not the loop's end any more.
            if now.state.finished() && now.iterations.len() == record.iterations.len() && now.next_loop_point == record.next_loop_point {
                now.next_loop_point = Some(point);
            }
        });
    });
}

async fn ask(host: &Arc<Host>, ctx: &Context, record: &LoopRecord) -> Option<NextLoopPoint> {
    let secrets = crate::loops::ctx_worktree_secrets(ctx);
    let hide = |text: &str| crate::verify::redact_with(text, &secrets);
    // Masked before the question cuts and joins its parts, and once more as a whole.
    let record = &loop_points::masked(record, hide);
    let rounds = crate::loop_rounds::load(host, &record.id);
    let turns: BTreeMap<u32, TurnWords> = record
        .iterations
        .iter()
        .filter_map(|i| {
            let round = rounds.get(i.run_id.as_deref()?)?;
            let checks = round.checks.iter().filter(|c| c.passed == Some(false)).map(|c| (c.id.clone(), hide(&c.summary))).collect();
            Some((i.n, TurnWords { checks, answer: hide(&round.answer) }))
        })
        .collect();
    let saved: Vec<String> = crate::shared_memory::loop_point_entries(host, &record.workspace_id)
        .into_iter()
        .filter(is_point)
        .map(|e| hide(&e.content))
        .collect();
    let language = crate::loops::answer_language(host);
    let prompt = hide(&loop_points::ask_prompt(record, &turns, &saved, language));
    // An empty folder of its own: the facts are all in the question, and the work is not there to be touched.
    let place = crate::loops::JudgeCopy::empty(host)?;
    for agent in order(record, &ctx.provider) {
        if crate::usage_limit::is_provider_in_cooldown(&agent) || !crate::advisor::ready(host, &agent).await {
            continue;
        }
        let model = (agent == ctx.provider).then(|| ctx.model.clone()).flatten();
        let answer = match crate::advisor::ask_within(host, &agent, model.as_deref(), &prompt, &place.path(), LIMIT).await {
            Ok(answer) => answer,
            Err(why) => {
                host.log.line(&format!("loop {}: no next-loop point of {agent}: {why}", record.id));
                continue;
            }
        };
        let used = answer.model.clone().or(model);
        crate::usage_report::record_advisor(
            host,
            ctx.workspace.id(),
            &agent,
            used.as_deref().unwrap_or("default"),
            answer.cost_usd,
            answer.tokens,
        );
        let mut point = NextLoopPoint {
            at: time::now_o(),
            asked_rounds: record.iterations.len() as u32,
            agent: Some(agent.clone()),
            cost_usd: answer.cost_usd.unwrap_or(0.0),
            ..NextLoopPoint::default()
        };
        match loop_points::read_answer(&hide(&answer.body), &loop_points::facts(record)) {
            Answer::Point { situation, action, evidence } => {
                (point.state, point.situation, point.action, point.evidence) = (PointState::Proposed, situation, action, evidence);
            }
            Answer::Nothing => {}
            Answer::Refused => host.log.line(&format!("loop {}: {agent}'s next-loop point is not in the record: dropped", record.id)),
        }
        return Some(point);
    }
    None
}

/// The loop `id` whose point waits for the person.
fn waiting(host: &Host, id: &str) -> Result<(LoopRecord, NextLoopPoint), String> {
    let l = host.locale;
    let record = crate::loops::find(host, id).ok_or_else(|| l.get("loop.host.error.notFound"))?;
    let point = record.next_loop_point.clone().filter(|p| p.state == PointState::Proposed && record.state.finished());
    point.map(|p| (record, p)).ok_or_else(|| l.get("loop.host.error.pointGone"))
}

/// 저장: the point, with the person's edits, into the project's shared memory.
pub(crate) fn save(host: &Arc<Host>, id: &str, situation: &str, action: &str) -> Result<LoopRecord, String> {
    let l = host.locale;
    let (record, _) = waiting(host, id)?;
    let secrets = crate::loops::loop_worktree_secrets(host, &record.workspace_id, &record.pane_id);
    let clean = |t: &str| mighty_delegation::loops::sanitize_note_text(&crate::verify::redact_with(t, &secrets), loop_points::POINT_CHARS);
    let (situation, action) = (clean(situation), clean(action));
    if situation.is_empty() || action.is_empty() {
        return Err(l.get("loop.host.error.pointEmpty"));
    }
    let entry = crate::shared_memory::save_loop_point(
        host,
        &record.workspace_id,
        &cap_chars(&action, TITLE_CHARS),
        &loop_points::point_text(&situation, &action),
    )?;
    // What was stored is what the record shows: a secret the store masked is masked here too.
    let (situation, action) = stored(&entry.content);
    crate::loops::edit_record(host, id, |r| {
        if let Some(point) = r.next_loop_point.as_mut() {
            (point.state, point.situation, point.action) = (PointState::Saved, situation, action);
            point.entry_id = Some(entry.id);
        }
    })
    .ok_or_else(|| l.get("loop.host.error.notFound"))
}

/// A stored point's situation and action. A mask that took the arrow with it leaves one text.
fn stored(content: &str) -> (String, String) {
    let (situation, action) = content.split_once("\n→ ").unwrap_or((content, ""));
    (situation.to_string(), action.to_string())
}

/// 버리기: nothing is kept but that the person said no, so the loop is not asked again.
pub(crate) fn drop_point(host: &Arc<Host>, id: &str) -> Result<LoopRecord, String> {
    waiting(host, id)?;
    crate::loops::edit_record(host, id, |r| {
        if let Some(point) = r.next_loop_point.as_mut() {
            *point = NextLoopPoint {
                at: point.at.clone(),
                state: PointState::Dropped,
                asked_rounds: point.asked_rounds,
                agent: point.agent.clone(),
                cost_usd: point.cost_usd,
                ..NextLoopPoint::default()
            };
        }
    })
    .ok_or_else(|| host.locale.get("loop.host.error.notFound"))
}

/// The saved points of the workspace's project, and how its loops with and without them went.
fn list(host: &Host, workspace: &str) -> Value {
    let mut entries: Vec<SharedMemoryEntry> =
        crate::shared_memory::loop_point_entries(host, workspace).into_iter().filter(is_point).collect();
    entries.sort_by(|a, b| b.pinned.cmp(&a.pinned).then_with(|| b.updated_at.cmp(&a.updated_at)));
    let given: Vec<String> = chosen(&entries).into_iter().map(|p| p.id).collect();
    let points: Vec<Value> = entries
        .iter()
        .map(|e| json!({ "id": e.id, "text": e.content, "on": is_on(e), "given": given.contains(&e.id), "updatedAt": e.updated_at }))
        .collect();
    let comparison =
        crate::loops::with_store(host, |s| (loop_points::compare(s.loops.iter().filter(|r| r.workspace_id == workspace)), false));
    json!({ "points": points, "most": loop_points::MAXIMUM_POINTS_USED, "comparison": comparison })
}

pub fn register(methods: &mut Registry) {
    let need = |args: &Value, name: &str| {
        text(args, name).map(str::to_string).filter(|v| !v.trim().is_empty()).ok_or_else(|| "Invalid request.".to_string())
    };
    methods.add("loopPoints", move |host: Arc<Host>, args| async move { Ok(list(&host, &need(&args, "workspaceId")?)) });
    methods.add("loopPointSave", move |host: Arc<Host>, args| async move {
        let record =
            save(&host, &need(&args, "id")?, text(&args, "situation").unwrap_or_default(), text(&args, "action").unwrap_or_default())?;
        serde_json::to_value(record).map_err(|e| e.to_string())
    });
    methods.add("loopPointDrop", move |host: Arc<Host>, args| async move {
        serde_json::to_value(drop_point(&host, &need(&args, "id")?)?).map_err(|e| e.to_string())
    });
    // One saved point (`pointId`) switched on or off, or deleted.
    methods.add("loopPointSet", move |host: Arc<Host>, args| async move {
        let workspace = need(&args, "workspaceId")?;
        let on = args["on"].as_bool().ok_or_else(|| "Invalid request.".to_string())?;
        crate::shared_memory::set_loop_point(&host, &workspace, &need(&args, "pointId")?, Some(on))?;
        Ok(list(&host, &workspace))
    });
    methods.add("loopPointDelete", move |host: Arc<Host>, args| async move {
        let workspace = need(&args, "workspaceId")?;
        crate::shared_memory::set_loop_point(&host, &workspace, &need(&args, "pointId")?, None)?;
        Ok(list(&host, &workspace))
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use mighty_core::shared_memory::{MemoryScope, SharedMemoryBook, UpsertMemoryInput};

    fn book() -> SharedMemoryBook {
        let mut book = SharedMemoryBook::new("d", "Mac");
        for (n, tags) in [vec![TAG], vec![TAG, TAG_OFF], vec!["note"], vec![TAG], vec![TAG], vec![TAG]].into_iter().enumerate() {
            let input = UpsertMemoryInput {
                id: Some(format!("e{n}")),
                scope: MemoryScope::Project { workspace_id: "w".into(), project_slug: "o/r".into() },
                key: format!("k{n}"),
                title: "t".into(),
                content: format!("when {n}\n→ do {n}"),
                tags: tags.into_iter().map(str::to_string).collect(),
                auto_inject: false,
                pinned: n == 0,
            };
            book.upsert(input).unwrap();
            book.entries[n].updated_at = format!("2026-12-24T00:00:0{n}Z");
        }
        book
    }

    #[test]
    fn a_loop_is_given_the_pinned_then_the_newest_points_that_are_on() {
        let ids = |book: &SharedMemoryBook| chosen(&book.entries).into_iter().map(|p| p.id).collect::<Vec<_>>();
        let mut book = book();
        assert_eq!(ids(&book), ["e0", "e5", "e4"], "never the switched-off one, nor another note");
        book.mark_deleted("e5");
        assert_eq!(ids(&book), ["e0", "e4", "e3"]);
    }

    #[test]
    fn a_saved_point_is_shown_as_it_was_stored() {
        assert_eq!(stored("when a\n→ do b"), ("when a".into(), "do b".into()));
        assert_eq!(stored("[REDACTED_SECRET]"), ("[REDACTED_SECRET]".into(), String::new()), "never the text from before the mask");
    }

    /// Panes are never given them: only a loop's goal request carries them.
    #[test]
    fn a_saved_point_is_not_put_into_panes() {
        assert_eq!(book().render_for_run("w", Some("o/r"), 4096), None);
    }

    #[test]
    fn only_agents_the_loop_used_are_asked() {
        let mut record = LoopRecord::draft("l".into(), "p", "w", "goal", Vec::new());
        assert_eq!(order(&record, "claude"), ["claude"]);
        let judged = |agent: &str, verdict: &str| {
            serde_json::from_value(json!({ "at": "", "verdict": verdict, "agent": agent, "reason": "" })).unwrap()
        };
        record.judgements = vec![judged("codex", "notMet"), judged("gemini", "unavailable")];
        assert_eq!(order(&record, "claude"), ["codex", "claude"], "one that gave no judgement was not read by it");
        assert_eq!(order(&record, "opencode"), ["codex"], "an agent without a read-only mode is not asked");
        record.judgements = vec![judged("claude", "met")];
        assert_eq!(order(&record, "claude"), ["claude"]);
    }

    /// What the judge is asked never holds the points the loop was given.
    #[test]
    fn the_judge_never_reads_the_points() {
        let mut record = LoopRecord::draft("l".into(), "p", "w", "goal", Vec::new());
        record.used_points = vec![UsedPoint { id: "1".into(), text: "when x → SECRETPOINT".into() }];
        let prompt = crate::loops::judge_prompt_with_secrets(&record, "codex", "diff", "English", &[]);
        assert!(!prompt.contains("SECRETPOINT"));
    }
}
