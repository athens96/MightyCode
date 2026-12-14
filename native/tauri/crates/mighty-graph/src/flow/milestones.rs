//! One request-local projection for the desktop panel, companion and mobile. A real checklist is authoritative.
//! Keep original indices so that expanding a milestone can still reveal the matching graph nodes.
use super::card;
use super::steps::{self, ProgressRow, ProgressState};
use mighty_core::graph::{FlowStep, MightyGraphRun};
use mighty_core::locale::{self, LANGUAGES, Locale};
use std::collections::{BTreeMap, HashMap};

struct Update {
    title: String,
    explicit: bool,
}

fn public_update(text: &str) -> Option<Update> {
    let line = text.trim().lines().next()?;
    // Keep a stated goal across reading, editing and testing even without Markdown.
    for prefix in ["목표: ", "작업 목표: ", "Goal: ", "目的: ", "目标："] {
        if let Some(goal) = line.strip_prefix(prefix) {
            let mut update = public_update_without_prefix(goal.trim())?;
            update.explicit = true;
            return Some(update);
        }
    }
    public_update_without_prefix(line)
}

fn public_update_without_prefix(line: &str) -> Option<Update> {
    let heading = line.strip_prefix("**").and_then(|s| s.split_once("**")).map(|(name, _)| name.trim());
    let first = heading.unwrap_or_else(|| line.split_once(". ").map_or(line, |(sentence, _)| sentence).split('。').next().unwrap_or(""));
    if !(4..=80).contains(&first.chars().count())
        || ["```", "$ ", "{", "[", "/", "rg ", "git ", "cargo ", "npm "].iter().any(|p| first.starts_with(p))
        || first.contains("://")
        || first.contains(" | ")
    {
        return None;
    }
    Some(Update { title: steps::prose(first)?, explicit: heading.is_some() })
}

// Use a short component named by the user when the provider supplied no goal. Never put a whole prompt in a step.
fn subject(request: &str) -> Option<&str> {
    let line = request.trim().lines().next()?;
    let quoted = line.split_once('`').and_then(|(_, rest)| rest.split_once('`')).map(|(name, _)| name);
    let object = quoted
        .or_else(|| {
            let mut start = 0;
            for word in line.split_whitespace().take(6) {
                let pos = line[start..].find(word)? + start;
                if word.ends_with("으로") || matches!(word, "먼저" | "이제" | "현재" | "기존" | "이" | "공통") {
                    start = pos + word.len();
                } else if let Some(noun) = word.strip_suffix("을").or_else(|| word.strip_suffix("를")) {
                    return line.get(start..pos + noun.len());
                }
            }
            None
        })?
        .trim();
    ((2..=24).contains(&object.chars().count()) && object.chars().all(|c| c.is_alphanumeric() || " ._-".contains(c))).then_some(object)
}

fn command_phase(command: &str) -> &'static str {
    // A shell may prefix the actual command with a working directory or environment setup.
    if command.starts_with("tail ") || command.starts_with("cat ") || command.starts_with("head ") {
        if command.contains("build.log") {
            return "build";
        }
        if command.contains("test.log") {
            return "test";
        }
    }
    for part in command.trim_matches(['"', '\'']).split([';', '&', '\n']) {
        // A subshell, `(cd web && npx vitest run)`, runs the same commands.
        let mut words = part.trim_start().trim_start_matches('(').split_whitespace();
        let Some(mut cmd) = words.next() else { continue };
        if cmd == "cd" {
            words.next();
            let Some(next) = words.next() else { continue };
            cmd = next;
        }
        if cmd.contains('=') && !cmd.starts_with('-') {
            let Some(actual) = words.find(|w| !w.contains('=')) else { continue };
            cmd = actual;
        }
        let args: Vec<_> = words.take(6).collect();
        let first = args.first().copied().unwrap_or("");
        let cmd = cmd.rsplit('/').next().unwrap_or("");
        match cmd {
            "set" | "export" => continue,
            // Echoes and pauses between the work's own calls stay with that work.
            "echo" | "printf" | "sleep" | "true" | ":" => return "helper",
            "git" if first == "status" => return "inspect",
            "git" if matches!(first, "diff" | "show" | "log") => return "review",
            "pytest" | "vitest" | "jest" | "nextest" => return "test",
            "gradlew" | "gradle" | "mvn" | "dotnet" | "swift" | "flutter" if args.contains(&"test") => return "test",
            "gradlew" | "gradle" | "mvn" | "dotnet" | "swift" | "flutter" if args.contains(&"build") => return "build",
            "cargo" | "npm" | "pnpm" | "yarn" | "npx" | "go" | "bun" | "python" | "python3" | "xcodebuild"
                if args.iter().any(|a| matches!(*a, "test" | "nextest" | "vitest" | "jest" | "pytest")) =>
            {
                return "test";
            }
            "tsc" | "make" | "xcodebuild" => return "build",
            "cargo" | "npm" | "pnpm" | "yarn" | "go" | "bun" if args.iter().any(|a| matches!(*a, "build" | "check" | "typecheck")) => {
                return "build";
            }
            "bash" | "sh" if first.contains("build-") => return "build",
            "apply_patch" | "patch" | "tee" => return "edit",
            "cat" if first.starts_with('>') => return "edit",
            "sed" if first.starts_with("-i") => return "edit",
            "rg" | "grep" | "ag" | "find" | "fd" | "cat" | "head" | "tail" | "less" | "ls" | "tree" | "pwd" | "sed" => return "inspect",
            _ => return "tools",
        }
    }
    "tools"
}

// A step's words are in the language the app had when the call was recorded, not always the one the panel is drawn in.
pub(super) fn classify(text: &str) -> &'static str {
    let (label, detail) = text.split_once(" · ").unwrap_or((text, ""));
    let is = |key: &str| LANGUAGES.iter().any(|language| locale::catalogue(language).get(key).is_some_and(|words| words == label));
    if is("antigravity.permission.kind.command") {
        command_phase(detail)
    } else if is("permission.tool.write") || is("permission.tool.edit") {
        "edit"
    } else if is("permission.tool.read") || is("permission.tool.grep") || is("permission.tool.glob") || is("run.activityStep.list") {
        "inspect"
    } else if is("permission.tool.webSearch") || is("permission.tool.webFetch") || is("run.activityStep.browser") {
        "web"
    } else if let Some(tool) = detail.strip_prefix("mightywork · ") {
        match tool {
            "get_task" | "list_tasks" | "search" => "requirements",
            "update_task" | "add_comment" | "create_task" => "report",
            _ => "tools",
        }
    } else {
        "tools"
    }
}

fn title(phase: &str, note: Option<&Update>, target: Option<&str>, locale: &Locale) -> String {
    if let Some(note) = note
        && (note.explicit || (target.is_none() && matches!(phase, "inspect" | "tools")))
    {
        return note.title.clone();
    }
    let phase_name = locale.get(&format!("graph.phase.{phase}"));
    if let Some(target) = target
        && !matches!(phase, "requirements" | "report")
    {
        return format!("{target} {phase_name}");
    }
    phase_name
}

/// Between checklist updates, the live line uses the same vocabulary as the milestone list.
pub(super) fn current_label(run: &MightyGraphRun, raw: &str, prose: bool, locale: &Locale) -> String {
    if prose {
        // `raw` lost its marks (`steps::prose`): a bold heading is read from what was said.
        let said = run
            .root_entries()
            .iter()
            .rev()
            .find(|e| e.activity.is_none() && e.kind() == "assistant" && steps::prose(card::last_line(e.text())).is_some())
            .map_or(raw, |e| card::last_line(e.text()));
        return public_update(said).filter(|note| note.explicit).map_or_else(|| raw.to_string(), |note| note.title);
    }
    let phase =
        match run.root_entries().iter().rev().filter_map(|e| e.activity.as_ref()).find(|a| a.kind != "turn").map(|a| a.kind.as_str()) {
            Some("read" | "search") => "inspect",
            Some("edit" | "write") => "edit",
            Some("web") => "web",
            Some("command") => match command_phase(raw.split_once(" -lc ").map_or(raw, |(_, command)| command)) {
                "helper" => "tools",
                phase => phase,
            },
            // A sub-agent's task or another tool's summary is no shell command: it says itself what is under way.
            _ => return raw.to_string(),
        };
    title(phase, None, subject(run.input()), locale)
}

/// MC-396: a completed request can reach its goal by another route. Only the automatic summary
/// can count failed attempts as finished. The original calls and the test results keep their states.
fn settle(summary: &mut ProgressRow, members: &[ProgressRow], all: &[FlowStep], request_completed: bool) {
    let rank = |s| match s {
        ProgressState::Current => 4,
        ProgressState::Failed => 3,
        ProgressState::Stopped => 2,
        ProgressState::Pending => 1,
        ProgressState::Done => 0,
    };
    let mut succeeded = std::collections::HashSet::new();
    summary.state = members
        .iter()
        .rev()
        .filter_map(|member| {
            let operation = steps::content(&all[member.index]);
            if !request_completed && member.state == ProgressState::Done {
                succeeded.insert(operation);
            } else if member.state == ProgressState::Failed && (request_completed || succeeded.contains(operation)) {
                return None;
            }
            Some(member.state)
        })
        .max_by_key(|s| rank(*s))
        .unwrap_or(ProgressState::Done);
    // Sum only gaps outside the union of calls, including overlapping parallel work once.
    let mut intervals = members
        .iter()
        .filter_map(|m| {
            let start = steps::unix_ms(m.started_at.as_ref()?);
            let end = m.ended_at.as_ref().map(steps::unix_ms).unwrap_or(i64::MAX);
            (end >= start).then_some((start, end))
        })
        .collect::<Vec<_>>();
    intervals.sort_unstable();
    let mut through = None;
    for (start, end) in intervals {
        let prior = through.unwrap_or(start);
        summary.waiting_ms += (start - prior).max(0);
        through = Some(end.max(prior));
    }
    summary.started_at = members.iter().filter_map(|m| m.started_at).min_by_key(|t| t.utc_ticks());
    summary.ended_at = if matches!(summary.state, ProgressState::Current | ProgressState::Pending) {
        None
    } else {
        members.iter().filter_map(|m| m.ended_at).max_by_key(|t| t.utc_ticks())
    };
}

/// Whether a step may be named for `target`: a file name only names calls that touched it, or the tests, builds and reviews of the
/// work on it, which name no file of their own.
fn names(target: &str, phase: &str, text: &str) -> bool {
    !target.contains('.') || matches!(phase, "test" | "build" | "review") || text.contains(target)
}

pub(super) fn summarize(
    request: &MightyGraphRun,
    rows: Vec<ProgressRow>,
    locale: &Locale,
    details: &mut HashMap<usize, Vec<ProgressRow>>,
    request_completed: bool,
) -> Vec<ProgressRow> {
    let automatic = |row: &ProgressRow| row.id.starts_with("id:activity:");
    if !rows.iter().any(automatic) {
        return rows;
    }
    let notes: BTreeMap<_, _> = request
        .root_entries()
        .iter()
        .filter_map(|entry| {
            if entry.kind() != "assistant" || entry.activity.is_some() {
                return None;
            }
            let time = mighty_core::time::parse(entry.timestamp.as_deref())?;
            Some((time.utc_ticks(), public_update(entry.text())?))
        })
        .collect();
    // The user's own target names the whole request; one the agent said names only the calls after it, until it says the next.
    let requested = subject(request.input());
    let mut positions = HashMap::<String, usize>::new();
    let mut prior_phase = None;
    let all = steps::steps(request);
    let mut result: Vec<ProgressRow> = Vec::new();
    for row in rows {
        if !automatic(&row) {
            positions.clear();
            prior_phase = None;
            result.push(row);
            continue;
        }
        let note = row.started_at.and_then(|t| notes.range(..=t.utc_ticks()).next_back().map(|(_, n)| n));
        let text = steps::content(&all[row.index]);
        let mut phase = classify(text);
        // Echoes and pauses during a named phase stay with that work; any other call of no known kind is its own step.
        if phase == "helper" {
            phase = prior_phase.unwrap_or("tools");
        }
        prior_phase = Some(phase);
        let named = requested.or_else(|| note.and_then(|n| subject(&n.title)));
        let target = named.filter(|target| names(target, phase, text));
        // Nor is it named by the sentence that says that file, unless that sentence is a heading.
        let note = if named.is_some() && target.is_none() { note.filter(|n| n.explicit) } else { note };
        let label = title(phase, note, target, locale);
        if let Some(&position) = positions.get(&label) {
            let previous = &result[position];
            details.entry(previous.index).or_default().push(row);
        } else {
            positions.insert(label.clone(), result.len());
            result.push(ProgressRow { text: label, ..row.clone() });
            details.insert(row.index, vec![row]);
        }
    }
    for summary in result.iter_mut().filter(|r| automatic(r)) {
        if let Some(members) = details.get(&summary.index) {
            settle(summary, members, all, request_completed);
        }
    }
    // A tool ending between two calls does not mean that the active goal has finished.
    if request.status() == "running"
        && !result.iter().any(|r| r.state == ProgressState::Current)
        && let Some(last) =
            result.iter_mut().find(|r| details.get(&r.index).and_then(|group| group.last()).is_some_and(|step| step.index + 1 == all.len()))
        && matches!(last.state, ProgressState::Done | ProgressState::Failed)
        && !matches!(steps::latest(request.root_entries()), Some((_, true)))
    {
        last.state = ProgressState::Current;
        // Keep the completed interval frozen until another call starts.
    }
    result
}
