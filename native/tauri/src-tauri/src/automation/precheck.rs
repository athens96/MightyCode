//! MC-144: a schedule's precheck: its shell command run in the workspace folder before the schedule runs, as a standing order's check is
//! (the login shell's environment, 60 seconds). Exit 0 runs it; any other exit is a quiet skip (nothing to do now, nothing spent);
//! one that cannot start or takes too long is a skip that says so.

use std::sync::Arc;
use std::time::Duration;

use mighty_delegation::run_actions::ScriptOutcome;

use super::{Item, Job};
use crate::host::Host;

/// How long a precheck may run.
pub const TIMEOUT: Duration = Duration::from_secs(60);

/// What a precheck came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Go,
    /// Nothing to do now: its exit code.
    Nothing(i32),
    /// It could not say (why).
    Broken(String),
}

/// What the outcome says.
pub fn read(outcome: &ScriptOutcome) -> Verdict {
    if let Some(error) = &outcome.error {
        return Verdict::Broken(error.clone());
    }
    if outcome.timed_out {
        return Verdict::Broken(format!("{} s", TIMEOUT.as_secs()));
    }
    match outcome.exit_code {
        Some(0) => Verdict::Go,
        // MC-148: the shell found no such command, or may not run it (cmd.exe's 9009): a mistyped check never quietly stops a schedule.
        Some(code @ (126 | 127 | 9009)) => {
            let last = outcome.output.lines().rev().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default();
            let last: String = last.chars().take(160).collect();
            Verdict::Broken(if last.is_empty() { format!("exit {code}") } else { format!("{last} (exit {code})") })
        }
        Some(code) => Verdict::Nothing(code),
        None => Verdict::Broken("-".into()),
    }
}

/// The verdict of `job`'s precheck; [`Verdict::Go`] without one.
pub async fn check(host: &Arc<Host>, job: &Job) -> Verdict {
    let Item::Schedule(schedule) = &job.item else { return Verdict::Go };
    let Some(command) = schedule.precheck.as_deref().map(str::trim).filter(|c| !c.is_empty()) else { return Verdict::Go };
    let folder = std::path::Path::new(&job.workspace_path);
    if !folder.is_dir() {
        return Verdict::Broken(job.workspace_path.clone());
    }
    let mut request = crate::repo_tasks::shell_request(command, folder);
    for (key, value) in crate::repo_tasks::login_shell_env(host, Some(folder)).await {
        request = request.env(key, value);
    }
    read(&mighty_delegation::run_actions::run_bounded(host.processes.as_ref(), request, TIMEOUT).await)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_check_whose_command_is_not_there_says_so() {
        let outcome =
            |code: i32, output: &str| ScriptOutcome { exit_code: Some(code), timed_out: false, output: output.into(), error: None };
        for code in [126, 127, 9009] {
            assert!(
                matches!(read(&outcome(code, "sh: gh-open: command not found\n")), Verdict::Broken(why) if why.contains("command not found"))
            );
        }
        assert!(matches!(read(&outcome(127, "")), Verdict::Broken(why) if why == "exit 127"));
        assert!(matches!(read(&outcome(1, "")), Verdict::Nothing(1)));
    }

    #[test]
    fn only_exit_zero_runs_the_schedule() {
        let of = |exit_code, timed_out, error: Option<&str>| {
            read(&ScriptOutcome { exit_code, timed_out, output: String::new(), error: error.map(str::to_string) })
        };
        assert_eq!(of(Some(0), false, None), Verdict::Go);
        assert_eq!(of(Some(1), false, None), Verdict::Nothing(1));
        assert!(matches!(of(None, true, None), Verdict::Broken(_)));
        assert_eq!(of(None, false, Some("no shell")), Verdict::Broken("no shell".into()));
        assert!(matches!(of(None, false, None), Verdict::Broken(_)), "ended by a signal");
    }
}
