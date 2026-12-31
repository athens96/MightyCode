use super::*;
use crate::phone::desk::MobileLoopRequest;
use mighty_delegation::loops::{Limits, MAXIMUM_GOAL_CHARS};
use std::time::Instant;

/// One short-lived preview per encrypted connection. Only the host holds the executable criteria.
pub(super) struct Draft {
    at: Instant,
    value: Value,
}

impl Draft {
    fn resolve(&self, input: &mut Map<String, Value>) -> Result<(), MobileError> {
        let draft = &self.value;
        if self.at.elapsed() > Duration::from_secs(600)
            || draft["id"] != required(input, "draftId")?
            || draft["workspaceId"] != required(input, "workspaceId")?
            || draft["goal"] != required(input, "goal")?
        {
            return Err(MobileError::Changed);
        }
        let requested = input.get("criteria").and_then(Value::as_array).filter(|v| !v.is_empty()).ok_or(MobileError::Invalid)?;
        let proposed = draft["criteria"].as_array().ok_or(MobileError::Changed)?;
        let mut chosen = Vec::new();
        for criterion in proposed {
            if let Some(id) = criterion["id"].as_str().filter(|id| !id.is_empty())
                && requested.iter().any(|item| item == id)
            {
                chosen.push(criterion.clone());
            }
        }
        if chosen.len() != requested.len() {
            return Err(MobileError::Invalid);
        }
        let limits = input.get("limits").and_then(Value::as_object).ok_or(MobileError::Invalid)?;
        check_fields(limits, &["maxIterations", "maxMinutes", "maxCostUsd"])?;
        let chosen_limits =
            serde_json::from_value::<Limits>(input["limits"].clone()).ok().and_then(Limits::checked).ok_or(MobileError::Invalid)?;
        let max: Limits = serde_json::from_value(draft["limits"].clone()).map_err(|_| MobileError::Changed)?;
        if chosen_limits.max_iterations > max.max_iterations
            || chosen_limits.max_minutes > max.max_minutes
            || chosen_limits.max_cost_usd > max.max_cost_usd
        {
            return Err(MobileError::Invalid);
        }
        input.remove("draftId");
        input.insert("criteria".into(), Value::Array(chosen));
        Ok(())
    }
}

fn visible(record: &Value, desk: &dyn PhoneDesk, scope: &Scope, snapshot: &AppSnapshot, platform: &str) -> bool {
    let (Some(workspace), Some(id)) = (record["workspaceId"].as_str(), record["paneId"].as_str()) else { return false };
    if record["readOnly"] == true
        || !record["computer"].is_null()
        || !snapshot.workspace(workspace).is_some_and(|w| scope.allows_workspace(w))
        || desk.is_remote_session(id)
    {
        return false;
    }
    match snapshot.session(id) {
        Some(pane) => pane.workspace_id() == workspace && scope.allows_pane(snapshot, pane, platform),
        None => matches!(record["state"].as_str(), Some("passed" | "failed" | "stopped")),
    }
}

/// Keeps only the named members of an object; another kind of value is left as it is.
fn only(value: &mut Value, keys: &[&str]) {
    if let Some(map) = value.as_object_mut() {
        map.retain(|key, _| keys.contains(&key.as_str()));
    }
}

/// [`only`] for each row of the list `record[key]`.
fn only_rows(record: &mut Value, key: &str, keys: &[&str]) {
    for row in record.get_mut(key).and_then(Value::as_array_mut).into_iter().flatten() {
        only(row, keys);
    }
}

/// A path inside the project, as git names it: never the computer's own folders.
fn inside_project(path: &Value) -> bool {
    path.as_str().is_some_and(|p| {
        !p.is_empty() && !p.starts_with(['/', '\\', '~']) && !p.contains(':') && !p.split(['/', '\\']).any(|part| part == "..")
    })
}

/// What a browser is told of a loop. MC-522: what the desktop's loop report shows is here too, member by member: never a criterion's
/// command, a folder, a command's output, the judge's rubric, a pane of another window, or the host's own words for an error.
fn project(record: &mut Value) {
    only(
        record,
        &[
            "id",
            "workspaceId",
            "workspace",
            "paneId",
            "paneOpen",
            "title",
            "goal",
            "state",
            "phase",
            "criteria",
            "limits",
            "costUsd",
            "startedAt",
            "finishedAt",
            "iterations",
            "pausing",
            "pauseReason",
            "stopReason",
            "agentNotes",
            "progress",
            "bot",
            "baseCommit",
            "baseline",
            "requireNewTest",
            "guard",
            "improve",
            "improvements",
            "improveEnd",
            "proposals",
            "nextLoopPoint",
            "usedPoints",
            "judge",
            "judgements",
            "stopDetail",
            "mergedCommit",
            "mergedBaseBranch",
            "completedAt",
            "activeMinutes",
            "activeAt",
            "limitResetsAt",
        ],
    );
    for item in record.get_mut("criteria").and_then(Value::as_array_mut).into_iter().flatten() {
        if let Some(c) = item.as_object_mut() {
            c.remove("check");
        }
    }
    for item in record.get_mut("agentNotes").and_then(Value::as_array_mut).into_iter().flatten() {
        if let Some(note) = item.as_object_mut() {
            note.remove("fromPaneId");
        }
    }
    if let Some(guard) = record.get_mut("guard") {
        only(guard, &["protectedFiles", "touched", "testsAtStart", "testsNow", "skipsAdded", "flags", "unavailable", "unavailableReason"]);
        if let Some(touched) = guard.get_mut("touched").and_then(Value::as_array_mut) {
            touched.retain(inside_project);
        }
    }
    for (key, keys) in [
        ("baseline", &["at", "passed", "failed"][..]),
        ("improve", &["lenses", "rounds"]),
        // Why it stopped, in the page's own words: the criteria, commands, output and message stay on the computer.
        ("stopDetail", &["reason", "phase", "iteration"]),
    ] {
        if let Some(value) = record.get_mut(key) {
            only(value, keys);
        }
    }
    only_rows(
        record,
        "improvements",
        &[
            "round",
            "lens",
            "runId",
            "startedAt",
            "finishedAt",
            "outcome",
            "changedFiles",
            "added",
            "removed",
            "costUsd",
            "failed",
            "flags",
            "proposal",
        ],
    );
    // MC-573: the cards, not what they were made from; why nobody could look is the host's own words.
    if let Some(proposals) = record.get_mut("proposals") {
        only(proposals, &["autoAccept", "items", "asks"]);
        only_rows(
            proposals,
            "items",
            &["id", "stage", "round", "at", "title", "why", "change", "others", "sources", "status", "auto", "decidedAt"],
        );
        only_rows(proposals, "asks", &["stage", "round", "at", "outcome", "agent", "model", "sameAgent", "costUsd"]);
    }
    // MC-578: the point for the next loop and the ones this loop was given.
    if let Some(point) = record.get_mut("nextLoopPoint") {
        only(point, &["at", "state", "situation", "action", "evidence", "agent"]);
        only_rows(point, "evidence", &["kind", "n", "criterion", "text", "times"]);
    }
    only_rows(record, "usedPoints", &["id", "text"]);
    only_rows(record, "judgements", &["at", "verdict", "reason", "agent", "model", "sameAgent", "costUsd"]);
    for judgement in record.get_mut("judgements").and_then(Value::as_array_mut).into_iter().flatten() {
        // A judge's own words; without a verdict the reason is the host's (an error, which may name a folder).
        if !matches!(judgement["verdict"].as_str(), Some("met" | "notMet"))
            && let Some(map) = judgement.as_object_mut()
        {
            map.remove("reason");
        }
    }
}

pub(in crate::phone::router) fn loop_list(desk: &dyn PhoneDesk, scope: &Scope, snapshot: &AppSnapshot, platform: &str) -> Option<Value> {
    let mut data = desk.loops(Some(&scope.workspace_ids(snapshot)))?;
    let enabled = data["enabled"].as_bool()?;
    let list = data["loops"].as_array_mut()?;
    list.retain(|row| enabled && visible(row, desk, scope, snapshot, platform));
    list.iter_mut().for_each(project);
    Some(data)
}

fn can_control(state: &str, verb: &str) -> bool {
    matches!(
        (state, verb),
        ("running", "pause" | "stop" | "note" | "proposal")
            | ("paused", "resume" | "stop" | "note" | "proposal")
            | ("passed" | "failed" | "stopped", "point")
    )
}

impl WebRouter {
    pub(super) async fn loop_request(&self, device: &str, method: &str, route: &[&str], mut input: Map<String, Value>) -> Routed {
        let desk = self.router.inner.desk.clone();
        let platform = self.router.inner.options.platform;
        let scope = self.scope.clone();
        let snapshot = desk.snapshot();
        let allowed = scope.workspace_ids(&snapshot);
        let (id, verb) = match (method, route) {
            ("GET", []) => {
                return blocking(move || {
                    loop_list(desk.as_ref(), &scope, &snapshot, platform).map(|value| value_reply(200, &value)).ok_or_else(not_found)
                })
                .await;
            }
            ("POST", [verb @ ("draft" | "start")]) => {
                if !allowed.iter().any(|id| Some(id.as_str()) == text(&input, "workspaceId")) {
                    return Err(not_found());
                }
                let goal = required(&input, "goal")?;
                if goal.trim().is_empty() || goal.contains('\0') || goal.chars().count() > MAXIMUM_GOAL_CHARS {
                    return Err(MobileError::Invalid);
                }
                if *verb == "draft" {
                    check_fields(&input, &["workspaceId", "goal"])?;
                } else {
                    let fields = ["workspaceId", "goal", "draftId", "agent", "criteria", "limits"];
                    // MC-578: what the loop does once its criteria pass, as the desktop's sheet asks it; the host reads each value.
                    let choices = ["improve", "judge", "rubric", "propose", "usePoints"];
                    check_fields(&input, &[&fields[..], &choices[..]].concat())?;
                    if !self.agents().iter().any(|id| Some(id.as_str()) == text(&input, "agent")) {
                        return Err(MobileError::Invalid);
                    }
                    let mut preview = self.draft.lock().unwrap_or_else(|e| e.into_inner());
                    preview.as_ref().ok_or(MobileError::Changed)?.resolve(&mut input)?;
                    *preview = None;
                }
                ("", *verb)
            }
            ("GET", [id, "rounds"]) | ("POST", [id, "note" | "pause" | "resume" | "stop" | "proposal" | "point"]) => {
                let data = loop_list(desk.as_ref(), &scope, &snapshot, platform).ok_or_else(not_found)?;
                let row = data["loops"].as_array().and_then(|rows| rows.iter().find(|item| item["id"] == *id)).ok_or_else(not_found)?;
                let verb = route[1];
                if verb == "rounds" {
                    let id = id.to_string();
                    return blocking(move || {
                        let value = desk.loop_rounds(&id, Some(&allowed)).ok_or_else(not_found)??;
                        Ok(value_reply(200, &value))
                    })
                    .await;
                }
                if !can_control(row["state"].as_str().unwrap_or_default(), verb) {
                    return Err(MobileError::Changed);
                }
                let fields: &[&str] = match verb {
                    "note" => &["text"],
                    "proposal" => &["proposalId", "accept", "auto"],
                    "point" => &["save", "situation", "action"],
                    _ => &[],
                };
                check_fields(&input, fields)?;
                (*id, verb)
            }
            _ => return Err(not_found()),
        };
        let request =
            MobileLoopRequest { id: id.to_owned(), verb: verb.into(), body: input, device: device.to_owned(), allowed: Some(allowed) };
        let mut value = desk.web_loop_action(request).await?;
        if verb == "draft" {
            *self.draft.lock().unwrap_or_else(|e| e.into_inner()) = Some(Draft { at: Instant::now(), value: value.clone() });
        } else {
            self.router.changed();
        }
        project(&mut value);
        Ok(value_reply(200, &value))
    }
}

#[cfg(test)]
mod tests;
