//! MC-573: 개선 방향, the host's side of [`mighty_delegation::loop_proposals`].
//!
//! - [`look`] asks another agent (the one that judges, never the working one while another is there) what would serve the feature's user
//!   better. First, once per loop, an agent with nothing but a web search looks up how other software does it, from the goal's words
//!   alone; then the evaluator reads a copy of the work with that in hand. Neither can change anything.
//! - [`answer`] takes the person's word on the card (할게요, 안 할게요, 이 루프는 계속 자동 허용) and lets the loop go on once every
//!   proposal has one.

use std::sync::Arc;
use std::time::Duration;

use mighty_core::time;
use mighty_delegation::loop_proposals::{self, PROPOSAL_PAUSE, ProposalStage, Proposed};
use mighty_delegation::loops::{LoopRecord, LoopState};
use serde_json::Value;

use crate::host::{Host, Registry};
use crate::methods::text;
use crate::verify::Context;

const SEARCH_LIMIT: Duration = Duration::from_secs(240);
const LOOK_LIMIT: Duration = Duration::from_secs(600);
/// How long an answer waits for the loop that just paused to let its record go.
const LET_GO_WAITS: u32 = 100;
const LET_GO_EVERY: Duration = Duration::from_millis(100);

/// What another agent proposes for `record` now. `tree`: the folder's files as they are; `exhausted`: agents the loop met at their limit.
pub(crate) async fn look(
    host: &Arc<Host>,
    ctx: &Context,
    record: &LoopRecord,
    stage: ProposalStage,
    tree: Option<String>,
    exhausted: &[String],
) -> Proposed {
    let l = host.locale;
    let agents = crate::loops::judges(host, ctx, record, exhausted).await;
    if agents.is_empty() {
        return Proposed::unavailable(time::now_o(), &l.get("loop.host.judge.noAgent"));
    }
    let secrets = crate::loops::ctx_worktree_secrets(ctx);
    let hide = |text: &str| crate::verify::redact_with(text, &secrets);
    let masked = mighty_delegation::loop_points::masked(record, hide);
    let language = crate::loops::answer_language(host);

    let mut found = Proposed::unavailable(time::now_o(), "");
    found.research = record.proposals.as_ref().and_then(|p| p.research.clone());
    if found.research.is_none() {
        let searched = search(host, ctx, &masked, &agents, language).await;
        found.cost_usd += searched.cost_usd;
        found.research = searched.text.map(|text| hide(&text));
        if found.research.as_deref().is_some_and(loop_proposals::not_for_users) {
            // Nothing a person uses changes: the agent that said so is the one that looked.
            (found.agent, found.model) = (searched.agent, searched.model);
        }
    }
    let research = found.research.clone().unwrap_or_default();
    if loop_proposals::not_for_users(&research) {
        return Proposed { at: time::now_o(), drafts: Some(Vec::new()), ..found };
    }

    let (diff, _copy, place) = match crate::loops::reading_copy(host, ctx, record, tree).await {
        Ok(work) => work,
        Err(reason) => return Proposed { at: time::now_o(), reason, ..found },
    };
    let prompt = hide(&loop_proposals::ask_prompt(&masked, stage, &research, &diff, language));
    for agent in agents {
        crate::loops::show_agent(host, &record.id, &agent);
        let same_agent = agent == ctx.provider;
        let model = same_agent.then(|| ctx.model.clone()).flatten();
        let answer = match crate::advisor::ask_within(host, &agent, model.as_deref(), &prompt, &place.to_string_lossy(), LOOK_LIMIT).await {
            Ok(answer) => answer,
            Err(why) => {
                host.log.line(&format!("loop {}: no proposals of {agent}: {why}", record.id));
                found.reason = why;
                continue;
            }
        };
        let model = answer.model.clone().or(model);
        spent(host, ctx, &agent, model.as_deref(), &answer);
        found.cost_usd += answer.cost_usd.unwrap_or(0.0);
        match loop_proposals::read_answer(&hide(&answer.body), &research) {
            Some(drafts) => {
                return Proposed {
                    at: time::now_o(),
                    drafts: Some(drafts),
                    reason: String::new(),
                    agent: Some(agent),
                    model,
                    same_agent,
                    ..found
                };
            }
            None => {
                host.log.line(&format!("loop {}: {agent}'s proposals could not be read", record.id));
                found.reason = l.get("loop.host.propose.unread");
            }
        }
    }
    Proposed { at: time::now_o(), ..found }
}

fn spent(host: &Arc<Host>, ctx: &Context, agent: &str, model: Option<&str>, answer: &crate::advisor::Answer) {
    crate::usage_report::record_advisor(host, ctx.workspace.id(), agent, model.unwrap_or("default"), answer.cost_usd, answer.tokens);
}

#[derive(Default)]
struct Searched {
    /// None: nobody could search, so the next look tries again.
    text: Option<String>,
    agent: Option<String>,
    model: Option<String>,
    cost_usd: f64,
}

/// How other software does what the goal asks for. The agent has a web search and an empty folder, and is told the goal alone.
async fn search(host: &Arc<Host>, ctx: &Context, record: &LoopRecord, agents: &[String], language: &str) -> Searched {
    let mut searched = Searched::default();
    let prompt = loop_proposals::research_prompt(&record.goal, language);
    let named = record.judge.as_deref().is_some_and(|j| j != "auto");
    for agent in searchers(agents, &ctx.provider, named) {
        if !crate::advisor::ready(host, agent).await {
            continue;
        }
        let Some(place) = crate::loops::JudgeCopy::empty(host) else { break };
        crate::loops::show_agent(host, &record.id, agent);
        match crate::advisor::search_within(host, agent, &prompt, &place.path(), SEARCH_LIMIT).await {
            Ok(answer) => {
                spent(host, ctx, agent, answer.model.as_deref(), &answer);
                searched.cost_usd += answer.cost_usd.unwrap_or(0.0);
                if answer.body.trim().is_empty() {
                    continue;
                }
                searched.text = Some(loop_proposals::research_text(&answer.body));
                (searched.agent, searched.model) = (Some(agent.to_string()), answer.model);
                break;
            }
            Err(why) => host.log.line(&format!("loop {}: {agent} could not search the web: {why}", record.id)),
        }
    }
    searched
}

/// Who searches: the agents that look at the work, in their order. A person who named one agent sends the goal to no other than that one
/// and the loop's `own`.
fn searchers<'a>(agents: &'a [String], own: &'a str, named: bool) -> Vec<&'a str> {
    let own = named.then_some(own).filter(|own| !agents.iter().any(|a| a == own));
    let can = |a: &&str| crate::advisor::SEARCHERS.contains(a);
    agents.iter().map(String::as_str).chain(own).filter(can).collect()
}

/// The person's word on a loop's proposals: `accept` on the one named (none named: on all that wait), `auto` on every later one too.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Answer {
    pub proposal: Option<String>,
    pub accept: Option<bool>,
    pub auto: Option<bool>,
}

impl Answer {
    /// From the page's, the web's or the phone's words; None when they say nothing or something unreadable.
    pub(crate) fn read(args: &Value) -> Option<Answer> {
        let word = |key: &str| match &args[key] {
            Value::Null => Some(None),
            value => value.as_bool().map(Some),
        };
        let proposal = match &args["proposalId"] {
            Value::Null => None,
            Value::String(id) if (1..=16).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric()) => Some(id.clone()),
            _ => return None,
        };
        let answer = Answer { proposal, accept: word("accept")?, auto: word("auto")? };
        (answer.accept.is_some() || answer.auto.is_some()).then_some(answer)
    }
}

/// Keeps the person's answer. The loop that waited for it goes on once no proposal waits any more.
pub(crate) async fn answer(host: &Arc<Host>, id: &str, answer: Answer, web: bool) -> Result<LoopRecord, String> {
    let l = host.locale;
    let find = || crate::loops::find(host, id).ok_or_else(|| l.get("loop.host.error.notFound"));
    let record = find()?;
    if record.proposals.is_none() || record.state.finished() {
        return Err(l.get("loop.host.error.proposalGone"));
    }
    if let Some(auto) = answer.auto {
        crate::loops::set_auto_accept(host, id, auto);
    }
    // 계속 자동 허용 is a yes to all that wait now.
    let everything = answer.auto == Some(true);
    if !waits(&record) {
        return if answer.auto.is_some() { find() } else { Err(l.get("loop.host.error.proposalGone")) };
    }
    let Some(accept) = everything.then_some(true).or(answer.accept) else { return find() };
    // The page hears of the pause a moment before the driver lets the record go; what is written before that, it writes over.
    let mut waited = 0;
    while crate::loops::is_driven(id) {
        waited += 1;
        if waited > LET_GO_WAITS || !waits(&find()?) {
            return Err(l.get("loop.host.error.proposalGone"));
        }
        tokio::time::sleep(LET_GO_EVERY).await;
    }
    let named = answer.proposal.as_deref().filter(|_| !everything);
    let mut left = None;
    let kept = crate::loops::edit_record(host, id, |record| {
        if waits(record)
            && let Some(proposals) = record.proposals.as_mut()
            && proposals.answer(named, accept, everything, &time::now_o())
        {
            left = Some(proposals.waiting());
        }
    })
    .ok_or_else(|| l.get("loop.host.error.notFound"))?;
    match left {
        None => Err(l.get("loop.host.error.proposalGone")),
        Some(0) => crate::loops::resume_from(host, id, web).await,
        Some(_) => Ok(kept),
    }
}

/// Whether the loop is paused for the person's word on a proposal.
pub(crate) fn waits(record: &LoopRecord) -> bool {
    record.state == LoopState::Paused
        && record.pause_reason.as_deref() == Some(PROPOSAL_PAUSE)
        && record.proposals.as_ref().is_some_and(|p| p.waiting() > 0)
}

pub fn register(methods: &mut Registry) {
    methods.add("loopProposalAnswer", |host: Arc<Host>, args| async move {
        let id = text(&args, "id").filter(|v| !v.is_empty()).ok_or_else(|| "Invalid request.".to_string())?;
        let said = Answer::read(&args).ok_or_else(|| "Invalid request.".to_string())?;
        serde_json::to_value(answer(&host, id, said, false).await?).map_err(|e| e.to_string())
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use mighty_delegation::loop_proposals::{ProposalDraft, Proposals};
    use serde_json::json;

    #[test]
    fn only_agents_that_can_be_held_to_a_search_search() {
        let agents = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        assert_eq!(searchers(&agents(&["codex", "gemini", "pi", "claude"]), "claude", false), ["codex", "claude"]);
        assert_eq!(searchers(&agents(&["gemini"]), "claude", true), ["claude"], "the one named cannot: the loop's own does");
        assert_eq!(searchers(&agents(&["codex"]), "claude", true), ["codex", "claude"], "no other agent is sent the goal");
        assert_eq!(searchers(&agents(&["claude"]), "claude", true), ["claude"]);
        assert!(searchers(&agents(&["gemini"]), "pi", true).is_empty());
    }

    #[test]
    fn an_answer_says_yes_no_or_always() {
        let read = |args: Value| Answer::read(&args);
        let one = Answer { proposal: Some("p2".into()), accept: Some(false), auto: None };
        assert_eq!(read(json!({ "proposalId": "p2", "accept": false })), Some(one));
        assert_eq!(read(json!({ "auto": true })), Some(Answer { auto: Some(true), ..Answer::default() }));
        for bad in [
            json!({}),
            json!({ "proposalId": "p1" }),
            json!({ "accept": "yes" }),
            json!({ "proposalId": 3, "accept": true }),
            json!({ "proposalId": "../p1", "accept": true }),
        ] {
            assert_eq!(read(bad.clone()), None, "{bad}");
        }
    }

    #[test]
    fn a_loop_waits_for_the_person_only_while_a_proposal_does() {
        let mut record = LoopRecord::draft("l".into(), "p", "w", "goal", Vec::new());
        assert!(!waits(&record));
        let mut proposals = Proposals::default();
        let draft = ProposalDraft { title: "t".into(), why: "w".into(), change: "c".into(), ..ProposalDraft::default() };
        proposals.take_in(ProposalStage::Direction, 0, Proposed { drafts: Some(vec![draft]), ..Proposed::unavailable("now".into(), "") });
        record.proposals = Some(proposals);
        (record.state, record.pause_reason) = (LoopState::Paused, Some(PROPOSAL_PAUSE.into()));
        assert!(waits(&record));
        record.pause_reason = None;
        assert!(!waits(&record), "the person paused it");
        record.pause_reason = Some(PROPOSAL_PAUSE.into());
        record.proposals.as_mut().unwrap().answer(None, true, false, "now");
        assert!(!waits(&record));
    }
}
