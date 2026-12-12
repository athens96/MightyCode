//! One request-local projection for the desktop panel, companion and mobile. A real checklist is authoritative.
//! Keep original indices so that expanding a milestone can still reveal the matching graph nodes.
use super::steps::{self, ProgressRow, ProgressState};
use mighty_core::graph::MightyGraphRun;
use mighty_core::locale::Locale;
use std::collections::{BTreeMap, HashMap};

struct Update {
    title: String,
    explicit: bool,
}

fn public_update(text: &str) -> Option<Update> {
    let line = text.trim().lines().next()?;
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
        let mut words = part.split_whitespace();
        let Some(mut cmd) = words.next() else { continue };
        if cmd == "cd" {
            words.next();
            let Some(next) = words.next() else { continue };
            cmd = next;
        }
        let args: Vec<_> = words.take(4).collect();
        let first = args.first().copied().unwrap_or("");
        let cmd = cmd.rsplit('/').next().unwrap_or("");
        match cmd {
            "set" | "export" => continue,
            "git" if first == "status" => return "inspect",
            "git" if matches!(first, "diff" | "show" | "log") => return "review",
            "pytest" | "vitest" | "jest" => return "test",
            "cargo" | "npm" | "pnpm" | "yarn" | "npx" | "go" | "bun" | "python" | "python3" | "xcodebuild"
                if args.iter().any(|a| matches!(*a, "test" | "vitest" | "jest" | "pytest")) =>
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

fn classify(text: &str, locale: &Locale) -> &'static str {
    let (label, detail) = text.split_once(" · ").unwrap_or((text, ""));
    let is = |key| label == locale.get(key);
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
        return public_update(raw).filter(|note| note.explicit).map_or_else(|| raw.to_string(), |note| note.title);
    }
    let command = raw.split_once(" -lc ").map_or(raw, |(_, command)| command);
    let phase =
        match run.root_entries().iter().rev().filter_map(|e| e.activity.as_ref()).find(|a| a.kind != "turn").map(|a| a.kind.as_str()) {
            Some("read" | "search") => "inspect",
            Some("edit" | "write") => "edit",
            Some("web") => "web",
            _ => command_phase(command),
        };
    title(phase, None, subject(run.input()), locale)
}

fn merge(summary: &mut ProgressRow, row: &ProgressRow) {
    let rank = |s| match s {
        ProgressState::Failed => 4,
        ProgressState::Current => 3,
        ProgressState::Stopped => 2,
        ProgressState::Pending => 1,
        ProgressState::Done => 0,
    };
    if rank(row.state) > rank(summary.state) {
        summary.state = row.state;
    }
    summary.started_at = [summary.started_at, row.started_at].into_iter().flatten().min_by_key(|t| t.utc_ticks());
    summary.ended_at = if matches!(summary.state, ProgressState::Current | ProgressState::Pending) {
        None
    } else {
        [summary.ended_at, row.ended_at].into_iter().flatten().max_by_key(|t| t.utc_ticks())
    };
}

pub(super) fn summarize(
    request: &MightyGraphRun,
    rows: Vec<ProgressRow>,
    locale: &Locale,
    details: &mut HashMap<usize, Vec<ProgressRow>>,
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
    let mut target = subject(request.input());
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
        if target.is_none()
            && let Some(note) = note
        {
            target = subject(&note.title);
        }
        let mut phase = classify(steps::content(&all[row.index]), locale);
        // Unlabelled helper calls during a named phase stay with that work.
        if phase == "tools" && target.is_some() {
            phase = prior_phase.unwrap_or("tools");
        }
        prior_phase = Some(phase);
        let label = title(phase, note, target, locale);
        if let Some(&position) = positions.get(&label) {
            let previous = &mut result[position];
            merge(previous, &row);
            details.entry(previous.index).or_default().push(row);
        } else {
            positions.insert(label.clone(), result.len());
            result.push(ProgressRow { text: label, ..row.clone() });
            details.insert(row.index, vec![row]);
        }
    }
    // A tool ending between two calls does not mean that the active goal has finished.
    if request.status() == "running"
        && !result.iter().any(|r| r.state == ProgressState::Current)
        && let Some(last) =
            result.iter_mut().find(|r| details.get(&r.index).and_then(|group| group.last()).is_some_and(|step| step.index + 1 == all.len()))
        && last.state == ProgressState::Done
        && !matches!(steps::latest(request.root_entries()), Some((_, true)))
    {
        last.state = ProgressState::Current;
        last.ended_at = None;
    }
    result
}
