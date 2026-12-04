//! MC-28: a pane's conversation forked into a new pane (`새 worktree로 갈라내기`, `여기서 갈라내기`). Where the agent's CLI forks a
//! saved session itself ([`crate::providers::cli_fork`]) the new pane's first run does that; elsewhere, or when the fork stops at an
//! earlier request than the last, the first request carries a handoff summary of the source's work: the user's last request, the plan
//! if there was one, the last result and the files the work changed, each cut to its share of [`FORK_HANDOFF_LIMIT`], every line
//! that looks like a secret replaced by the redactor the host gives.

use mighty_core::model::{FORK_HANDOFF_LIMIT, RunSession};

/// The request the fork took the conversation up to, read from the source pane.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ForkPoint {
    /// The user's request at that point.
    pub request: String,
    /// The plan the agent wrote for it, when there was one.
    pub plan: Option<String>,
    /// The agent's answer.
    pub result: String,
    /// Whether that request is the pane's last one (a CLI fork carries the whole session, so only then can it be used).
    pub is_last: bool,
}

const REQUEST_SHARE: usize = 2_000;
const PLAN_SHARE: usize = 3_500;
const RESULT_SHARE: usize = 4_000;
const FILES_SHOWN: usize = 60;

/// The request `request_id` names in `pane` (a graph run id), or the last one; None when the pane has no request yet.
pub fn fork_point(pane: &RunSession, request_id: Option<&str>) -> Option<ForkPoint> {
    let runs = pane.graph_runs();
    // A notice run belongs to the request before it: requests are the runs a person sent.
    let requests: Vec<usize> = (0..runs.len()).filter(|i| runs[*i].notice_run != Some(true)).collect();
    if !requests.is_empty() {
        let at = match request_id {
            Some(id) => *requests.iter().find(|i| runs[**i].id() == id)?,
            None => *requests.last()?,
        };
        let run = &runs[at];
        let result = run
            .final_output
            .clone()
            .filter(|t| !t.trim().is_empty())
            .or_else(|| {
                run.result_entries.as_ref().and_then(|e| e.iter().rev().find(|e| e.kind() == "assistant")).map(|e| e.text().to_string())
            })
            .unwrap_or_default();
        let plan = pane
            .plan_history
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .rev()
            .find(|p| p.graph_run_id.as_deref() == Some(run.id()))
            .and_then(|p| p.plan.clone())
            .filter(|p| !p.trim().is_empty());
        return Some(ForkPoint { request: run.input().to_string(), plan, result, is_last: requests.last() == Some(&at) });
    }
    // A pane without diagrams (a request id cannot name a point in it): its last request and answer.
    if request_id.is_some() {
        return None;
    }
    let logs = pane.logs();
    let user = logs.iter().rposition(|e| e.kind() == "user")?;
    let result = logs[user..].iter().rev().find(|e| e.kind() == "assistant").map(|e| e.text().to_string()).unwrap_or_default();
    let plan = pane.plan_history.as_deref().and_then(|p| p.last()).and_then(|p| p.plan.clone()).filter(|p| !p.trim().is_empty());
    Some(ForkPoint { request: logs[user].text().to_string(), plan, result, is_last: true })
}

/// `text` cut to `limit` characters, saying it was cut.
fn cut(text: &str, limit: usize) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= limit {
        return trimmed.to_string();
    }
    let kept: String = trimmed.chars().take(limit).collect();
    format!("{kept}\n[… cut]")
}

/// Replaces control characters and newlines in a single-line header field (such as a pane title) so it cannot break header framing.
fn sanitize_header_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut prev_space = false;
    for ch in text.chars() {
        if ch.is_control() || ch.is_whitespace() {
            if !prev_space && !out.is_empty() {
                out.push(' ');
                prev_space = true;
            }
        } else {
            prev_space = false;
            out.push(ch);
        }
    }
    out.trim().to_string()
}

/// Neutralizes lines in untrusted handoff content that try to impersonate the `## The new request` prompt boundary.
fn neutralize_handoff_headings(text: &str) -> String {
    text.lines()
        .map(|line| {
            let trimmed = line.trim_start();
            if trimmed.get(..18).is_some_and(|start| start.eq_ignore_ascii_case("## the new request")) {
                format!("> {line}")
            } else {
                line.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The handoff summary a forked pane's first request carries: what the source pane (titled `title`) did up to `point`, with the files
/// its work changed. `redact` replaces each line that looks like a secret (the host's `redact_secret_text`), before anything is cut:
/// half a secret no longer looks like one. At most [`FORK_HANDOFF_LIMIT`] characters.
pub fn handoff_summary(title: &str, point: &ForkPoint, changed_files: &[String], redact: &dyn Fn(&str) -> String) -> String {
    let mut out = String::new();
    let title = sanitize_header_text(&cut(&redact(&sanitize_header_text(title)), 120));
    out.push_str("[Mighty Code] This pane was forked from another pane");
    if !title.is_empty() {
        out.push_str(&format!(" (\"{title}\")"));
    }
    out.push_str(". Its conversation does not come along, so here is what was done there so far. Carry on from it.\n");
    if !point.request.trim().is_empty() {
        out.push_str("\n## The user's last request there\n");
        out.push_str(&cut(&redact(&point.request), REQUEST_SHARE));
        out.push('\n');
    }
    if let Some(plan) = point.plan.as_deref().filter(|p| !p.trim().is_empty()) {
        out.push_str("\n## The plan\n");
        out.push_str(&cut(&redact(plan), PLAN_SHARE));
        out.push('\n');
    }
    if !point.result.trim().is_empty() {
        out.push_str("\n## The last result\n");
        out.push_str(&cut(&redact(&point.result), RESULT_SHARE));
        out.push('\n');
    }
    if !changed_files.is_empty() {
        out.push_str("\n## Files changed so far (already in this worktree when they were carried over)\n");
        for file in changed_files.iter().take(FILES_SHOWN) {
            out.push_str("- ");
            out.push_str(&cut(&redact(file), 300));
            out.push('\n');
        }
        if changed_files.len() > FILES_SHOWN {
            out.push_str(&format!("- … and {} more\n", changed_files.len() - FILES_SHOWN));
        }
    }
    out.push_str("\n## The new request\n");
    if out.chars().count() > FORK_HANDOFF_LIMIT {
        let kept: String = out.chars().take(FORK_HANDOFF_LIMIT - 40).collect();
        out = format!("{kept}\n[… cut]\n\n## The new request\n");
    }
    out
}

/// The request a forked pane's first run sends: the summary, then what was typed.
pub fn with_handoff(handoff: &str, input: &str) -> String {
    format!("{}\n{input}", handoff.trim_end())
}

const PARTIAL_STEPS_SHOWN: usize = 25;
const PARTIAL_STEP_CHARS: usize = 200;

fn is_limit_or_auth_text(provider: &str, text: &str) -> bool {
    let trimmed = text.trim();
    trimmed.is_empty() || crate::failure::usage_limit_text(provider, trimmed).is_some() || crate::failure::matches(provider, trimmed)
}

/// MC-224: builds a [`ForkPoint`] for handing off an interrupted run after a usage limit.
///
/// Unlike [`fork_point`]:
/// - Never lets the usage-limit (or auth) error text appear as "The last result".
/// - Captures partial work completed during the interrupted run (non-limit assistant text, concise tool/activity steps, and plan/todo
///   progress) alongside any prior clean result so the next agent continues seamlessly without redoing completed work.
///
/// `redact` takes the steps' secrets out before they are cut to their length.
pub fn usage_limit_point(
    pane: &RunSession,
    provider: &str,
    interrupted_prompt: Option<&str>,
    redact: &dyn Fn(&str) -> String,
) -> ForkPoint {
    let runs = pane.graph_runs();
    let requests: Vec<usize> = (0..runs.len()).filter(|i| runs[*i].notice_run != Some(true)).collect();

    let mut prior_request = String::new();
    let mut prior_result = String::new();
    let mut partial_notes: Vec<String> = Vec::new();
    let mut partial_steps: Vec<String> = Vec::new();

    if !requests.is_empty() {
        let last_idx = *requests.last().unwrap();
        let last = &runs[last_idx];
        let interrupted_is_last = interrupted_prompt
            .map(|p| last.input().trim() == p.trim())
            .unwrap_or_else(|| last.status.as_deref() == Some("error") || last.final_output.as_deref().unwrap_or("").trim().is_empty());

        // Prior completed turn context (if there is a turn before the interrupted one).
        if interrupted_is_last && requests.len() >= 2 {
            let prev = &runs[requests[requests.len() - 2]];
            prior_request = prev.input().to_string();
            let candidate = prev
                .final_output
                .clone()
                .filter(|t| !is_limit_or_auth_text(provider, t))
                .or_else(|| {
                    prev.result_entries
                        .as_ref()
                        .and_then(|entries| {
                            entries.iter().rev().find(|e| e.kind() == "assistant" && !is_limit_or_auth_text(provider, e.text()))
                        })
                        .map(|e| e.text().to_string())
                })
                .unwrap_or_default();
            prior_result = candidate;
        } else if !interrupted_is_last {
            prior_request = last.input().to_string();
            prior_result = last
                .final_output
                .clone()
                .filter(|t| !is_limit_or_auth_text(provider, t))
                .or_else(|| {
                    last.result_entries
                        .as_ref()
                        .and_then(|entries| {
                            entries.iter().rev().find(|e| e.kind() == "assistant" && !is_limit_or_auth_text(provider, e.text()))
                        })
                        .map(|e| e.text().to_string())
                })
                .unwrap_or_default();
        }

        // Partial work from the interrupted graph run itself.
        if interrupted_is_last {
            if let Some(final_out) = last.final_output.as_deref()
                && !is_limit_or_auth_text(provider, final_out)
            {
                partial_notes.push(final_out.trim().to_string());
            } else if let Some(entries) = last.result_entries.as_ref() {
                for entry in entries.iter().filter(|e| e.kind() == "assistant" && !is_limit_or_auth_text(provider, e.text())) {
                    partial_notes.push(entry.text().trim().to_string());
                }
            }
            if let Some(steps) = last.steps.as_ref() {
                for step in steps.iter().take(PARTIAL_STEPS_SHOWN) {
                    let text = step.content.as_deref().or(step.active_form.as_deref()).unwrap_or("").trim();
                    if text.is_empty() {
                        continue;
                    }
                    let status = step.status.as_deref().unwrap_or("pending");
                    partial_steps.push(format!("[{status}] {}", cut(&redact(text), PARTIAL_STEP_CHARS)));
                }
            }
        }
    }

    // Collect concise tool/activity steps & partial assistant text from the interrupted slice of `pane.logs()`.
    // Never includes raw tool output (keeps secrets and bloat out of the handoff summary).
    let logs = pane.logs();
    if let Some(last_user) = logs.iter().rposition(|e| e.kind() == "user") {
        let slice = &logs[last_user + 1..];
        if partial_notes.is_empty() {
            for entry in slice.iter().filter(|e| e.kind() == "assistant" && !is_limit_or_auth_text(provider, e.text())) {
                partial_notes.push(entry.text().trim().to_string());
            }
        }
        if partial_steps.len() < PARTIAL_STEPS_SHOWN {
            for entry in slice {
                if partial_steps.len() >= PARTIAL_STEPS_SHOWN {
                    break;
                }
                if let Some(activity) = entry.activity.as_ref() {
                    let kind = activity.kind.as_str();
                    if kind == "turn" {
                        continue;
                    }
                    let summary = activity.summary.trim();
                    let status = activity.state.as_str();
                    if !summary.is_empty() {
                        let line = if kind.is_empty() {
                            format!("[{status}] {}", cut(&redact(summary), PARTIAL_STEP_CHARS))
                        } else {
                            format!("[{status}] {kind}: {}", cut(&redact(summary), PARTIAL_STEP_CHARS))
                        };
                        if !partial_steps.contains(&line) {
                            partial_steps.push(line);
                        }
                    }
                }
            }
        }
        if prior_request.is_empty() && interrupted_prompt.is_none_or(|p| logs[last_user].text().trim() != p.trim()) {
            prior_request = logs[last_user].text().to_string();
        }
    }

    // Build plan from latest plan_history plus live todo_progress checklist if present.
    let mut plan_parts: Vec<String> = Vec::new();
    if let Some(plan) =
        pane.plan_history.as_deref().and_then(|list| list.iter().rev().find_map(|p| p.plan.as_deref().filter(|t| !t.trim().is_empty())))
    {
        plan_parts.push(plan.trim().to_string());
    }
    if let Some(items) = pane.todo_progress.as_ref().and_then(|t| t.items.as_deref()).filter(|i| !i.is_empty()) {
        let mut lines = Vec::new();
        for item in items.iter().take(PARTIAL_STEPS_SHOWN) {
            let text = item.content.as_deref().unwrap_or("").trim();
            if text.is_empty() {
                continue;
            }
            let status = item.status.as_deref().unwrap_or("pending");
            lines.push(format!("- [{status}] {}", cut(&redact(text), PARTIAL_STEP_CHARS)));
        }
        if !lines.is_empty() {
            plan_parts.push(format!("Checklist:\n{}", lines.join("\n")));
        }
    }
    let plan = (!plan_parts.is_empty()).then(|| plan_parts.join("\n\n"));

    // Assemble clean result: previous clean result + interrupted partial work.
    let mut result_parts: Vec<String> = Vec::new();
    if !prior_result.trim().is_empty() {
        result_parts.push(prior_result.trim().to_string());
    }
    if !partial_notes.is_empty() {
        result_parts.push(format!("Partial progress before usage limit:\n{}", partial_notes.join("\n\n")));
    }
    if !partial_steps.is_empty() {
        result_parts.push(format!(
            "Work steps already attempted before usage limit:\n{}",
            partial_steps.iter().map(|s| format!("- {s}")).collect::<Vec<_>>().join("\n")
        ));
    }

    ForkPoint { request: prior_request, plan, result: result_parts.join("\n\n"), is_last: true }
}

/// MC-224: produces the usage-limit continuation summary by delegating to [`handoff_summary`] so secret redaction and the 12,000-char
/// cap stay identical across fork and usage-limit handoff, while neutralizing spoofed `## The new request` section headers inside
/// untrusted handoff content.
pub fn usage_limit_handoff_summary(
    title: &str,
    pane: &RunSession,
    provider: &str,
    interrupted_prompt: Option<&str>,
    changed_files: &[String],
    redact: &dyn Fn(&str) -> String,
) -> String {
    let mut point = usage_limit_point(pane, provider, interrupted_prompt, redact);
    point.request = neutralize_handoff_headings(&point.request);
    point.plan = point.plan.map(|p| neutralize_handoff_headings(&p));
    point.result = neutralize_handoff_headings(&point.result);
    let safe_files: Vec<String> = changed_files.iter().map(|f| sanitize_header_text(f)).collect();
    handoff_summary(title, &point, &safe_files, redact)
}
