//! C# `StateStore.Normalize` (MightyCode.Core/StateStore.cs:248) and every rule it calls, in the same order with the same budgets:
//! `ActivitySupport.Normalize`/`Clean` (AgentActivity.cs), `AgentImageSupport.Normalized` (AgentImages.cs),
//! `SessionUsageSupport.Normalize` (SessionUsage.cs), `MightyGraphSupport.Normalized` with the advisor, identity and figures rules
//! (MightyGraph.cs, ExecutionGraph.cs), `GraphBlockPreferences` (GraphBlockPreferences.cs), `ProviderCatalog.NormalizeSettings`
//! (ProviderCatalog.cs), `ClaudePlanMode.NormalizedHistory`, `TodoProgress.Normalized`, `BackgroundWork.Normalized`
//! (ClaudePlanMode.cs), `ShellBlockRunSupport.Normalized` (ShellBlockRuns.cs), `PaneTitle` (PaneTitle.cs), `RenameSupport.ClampTitle`
//! (RenameSupport.cs), `PaneLayout.Normalize` (`layout.rs`), `PhaseModelPreferences.Normalize`, `MobileRemoteSettings.Normalized`,
//! `ReferencePreview.BubbleSize`, `TranscriptRetention`, and the load's `AntigravityMigration`, and `FilePaneKind.Stored`.
//!
//! Where C# throws while it normalizes (a null where it reads a string: a graph run's input, an agent's title or input, an entry's
//! id or timestamp), this fails with the same outcome: the load fails.
//!
//! What C# keeps in a `ConditionalWeakTable` (a pane normalized before is taken as it is) is a cache of a result this computes
//! again: normalizing a normalized pane with at least the budget it was made with gives the same pane.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

use indexmap::IndexMap;

use crate::graph::{
    self, FlowStep, GraphAdvisor, GraphAdvisorCall, GraphAgentFigures, GraphAgentIdentity, GraphBlockSize, MightyGraphAgent,
    MightyGraphRun, terminal,
};
use crate::json::{R, ReadError, escaped_len};
use crate::layout;
use crate::locale::{self, Locale};
use crate::model::{
    AgentActivity, AgentImageRef, AgentRunTiming, AppSnapshot, BackgroundTask, BackgroundWork, KeptPaneWorktree, LogEntry,
    MOBILE_DIRECT_PORT, MobileRemoteSettings, PaneLayoutNode, PaneWorktree, PhaseModelsSnapshot, PlanRecord, RunSession, RunSettings,
    SessionUsage, ShellBlockRun, TodoItem, TodoProgress, Workspace,
};
use crate::time;
use crate::wire::{self, EFFORTS, PROVIDERS, is_identifier, is_model, new_id};

// ── paths ───────────────────────────────────────────────────────────────────────────────────────────────────────────────

/// Which OS's `Path.IsPathFullyQualified` the rules follow: C#'s depends on the OS it runs on, so this does too, chosen once by
/// the host (by default the OS this was built for).
static PATH_STYLE: AtomicU8 = AtomicU8::new(0);

pub fn set_windows_paths(windows: bool) {
    PATH_STYLE.store(if windows { 1 } else { 2 }, Ordering::Relaxed);
}

fn windows_paths() -> bool {
    match PATH_STYLE.load(Ordering::Relaxed) {
        1 => true,
        2 => false,
        _ => cfg!(windows),
    }
}

/// C# `Path.IsPathFullyQualified`.
pub fn fully_qualified(path: &str) -> bool {
    if !windows_paths() {
        return path.starts_with('/');
    }
    let p: Vec<u16> = path.encode_utf16().take(3).collect();
    let separator = |c: u16| c == b'\\' as u16 || c == b'/' as u16;
    if p.len() < 2 {
        return false;
    }
    if separator(p[0]) {
        return p[1] == b'?' as u16 || separator(p[1]);
    }
    p.len() >= 3 && p[1] == b':' as u16 && separator(p[2]) && (p[0] < 128 && (p[0] as u8).is_ascii_alphabetic())
}

/// A host's folder: absolute on the host's own OS, whatever this OS calls absolute (C# `StateStore.RemotePath`).
pub fn remote_path(path: Option<&str>) -> bool {
    let Some(path) = path else { return false };
    let b = path.as_bytes();
    let length = wire::utf16_len(path);
    length > 0
        && length <= 4096
        && !path.contains('\0')
        && (path.starts_with('/')
            || path.starts_with("\\\\")
            || (b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/')))
}

/// C# `StateStore.ValidWorkspace`.
pub fn valid_workspace(w: &Workspace) -> bool {
    let Some(path) = w.path.as_deref() else { return false };
    let length = wire::utf16_len(path);
    if !is_identifier(w.id.as_deref()) || length == 0 || length > 4096 || path.contains('\0') {
        return false;
    }
    if let Some(ssh) = &w.ssh {
        // MC-33: the local folder is the app's empty stand-in; the remote folder and the machine are checked.
        return w.remote.is_none()
            && fully_qualified(path)
            && is_identifier(Some(ssh.machine.as_str()))
            && crate::ssh::valid_remote_dir(&ssh.dir)
            && !wire::clean(&ssh.host, 120).trim().is_empty();
    }
    match &w.remote {
        None => fully_qualified(path),
        Some(r) => {
            r.version == 2
                && is_identifier(r.connection_id.as_deref())
                && is_identifier(r.workspace_id.as_deref())
                && !wire::clean(r.host_name.as_deref().unwrap_or(""), 120).trim().is_empty()
                && remote_path(Some(path))
        }
    }
}

/// C# `DelegationPanes.IsWorkingFolder`.
pub fn is_working_folder(path: Option<&str>) -> bool {
    path.is_some_and(|p| wire::utf16_len(p) <= 4096 && !p.contains('\0') && fully_qualified(p))
}

/// MC-47: [`is_working_folder`] of a pane of an SSH workspace (`ssh`): a folder on its machine, an absolute POSIX path whatever this
/// computer is.
pub fn is_working_folder_on(path: Option<&str>, ssh: bool) -> bool {
    if !ssh {
        return is_working_folder(path);
    }
    path.is_some_and(posix_folder)
}

/// An absolute POSIX path of at most 4,096 UTF-16 units with no control character (an SSH machine's folder).
fn posix_folder(path: &str) -> bool {
    (1..=4096).contains(&wire::utf16_len(path)) && path.starts_with('/') && !path.chars().any(char::is_control)
}

// ── pane worktrees (C# Core/PaneWorktree.cs: the saved records' rules) ──────────────────────────────────────────────────────

/// `PaneWorktreePorts.Lowest` and `Highest`: the PORTs pane worktrees get.
pub const PANE_WORKTREE_LOWEST_PORT: i32 = 4100;
pub const PANE_WORKTREE_HIGHEST_PORT: i32 = 4899;

/// `PaneWorktreePorts.Contains`.
pub fn pane_worktree_port(port: i32) -> bool {
    (PANE_WORKTREE_LOWEST_PORT..=PANE_WORKTREE_HIGHEST_PORT).contains(&port)
}

/// `PaneWorktreeMode.Ask`, `Further`, `Every`.
pub const PANE_WORKTREE_ASK: &str = "ask";
pub const PANE_WORKTREE_FURTHER: &str = "further";
pub const PANE_WORKTREE_EVERY: &str = "every";

/// `PaneWorktreeMode.Of`: a word this build does not know reads as ask.
pub fn pane_worktree_mode(saved: Option<&str>) -> &'static str {
    match saved {
        Some(PANE_WORKTREE_FURTHER) => PANE_WORKTREE_FURTHER,
        Some(PANE_WORKTREE_EVERY) => PANE_WORKTREE_EVERY,
        _ => PANE_WORKTREE_ASK,
    }
}

/// `PaneWorktreeMode.Saved`: the value saved on the workspace, None for the default.
pub fn saved_pane_worktree_mode(mode: Option<&str>) -> Option<String> {
    let mode = pane_worktree_mode(mode);
    (mode != PANE_WORKTREE_ASK).then(|| mode.to_string())
}

/// `PaneWorktreeSetup.NormalizedCommand`: one line, at most 1,000 UTF-16 units; empty is none.
pub fn worktree_setup_command(raw: Option<&str>) -> Option<String> {
    one_line_command(raw, 1000)
}

/// What a pane's record shows of the setup that runs for it: `.mighty.yaml`'s (up to 2,000 characters) and the workspace's (up to
/// 1,000) together, so what is shown is never less than what runs.
const PANE_SETUP_DISPLAY_UNITS: usize = 4200;

fn one_line_command(raw: Option<&str>, units: usize) -> Option<String> {
    let line = raw?.replace(['\r', '\n'], " ");
    let line = line.trim();
    if line.is_empty() || line.contains('\0') {
        return None;
    }
    Some(if wire::utf16_len(line) > units { utf16_prefix(line, units) } else { line.to_string() })
}

/// `PaneWorktreeCopy.MaximumEntries`.
pub const WORKTREE_COPY_MAXIMUM_ENTRIES: usize = 32;

/// Characters a copy or share path never holds: a path from a cloned repo's `.mighty.yaml` must not be able to reach a shell on any
/// platform (the Windows junction was once made with `cmd /c mklink`), nor expand in a pasted command.
const SHELL_METACHARACTERS: &str = "&|^<>%!\"";

/// A format character that changes how text reads without showing (bidi controls, zero-width spaces, the soft hyphen, the BOM): a
/// command or label with one is not what the person approves.
pub fn is_invisible_format_char(c: char) -> bool {
    matches!(c, '\u{00AD}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}')
}

pub fn has_invisible_format_chars(text: &str) -> bool {
    text.chars().any(is_invisible_format_char)
}

/// Whether a path component names git's own folder on a case-insensitive or Windows file system: `.git` in any case, with the
/// trailing dots and spaces Windows ignores, or the 8.3 alias `GIT~1`.
fn is_git_admin_name(part: &str) -> bool {
    let folded = part.trim_end_matches(['.', ' ']).to_lowercase();
    if folded == ".git" {
        return true;
    }
    folded.strip_prefix("git~").is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
}

/// `PaneWorktreeCopy.NormalizedPaths`: the list as saved: relative paths without `..`, a leading separator, `~`, `:` or `.git`, each
/// once, at most 32; None when none is left.
pub fn worktree_copy_paths<'a>(raw: impl IntoIterator<Item = Option<&'a str>>) -> Option<Vec<String>> {
    let mut seen = HashSet::new();
    let mut paths = vec![];
    for entry in raw {
        let mut path = entry.unwrap_or("").trim().replace('\\', "/");
        while let Some(rest) = path.strip_prefix("./") {
            path = rest.to_string();
        }
        let path = path.trim_end_matches('/').to_string();
        let length = wire::utf16_len(&path);
        if length == 0
            || length > 512
            || path.starts_with('/')
            || path.starts_with('~')
            || path.contains('\0')
            || path.contains(':')
            || path.chars().any(|c| c.is_control() || is_invisible_format_char(c) || SHELL_METACHARACTERS.contains(c))
            || path.split('/').any(|part| matches!(part, ".." | "." | "") || is_git_admin_name(part))
            || !seen.insert(path.clone())
        {
            continue;
        }
        paths.push(path);
        if paths.len() == WORKTREE_COPY_MAXIMUM_ENTRIES {
            break;
        }
    }
    (!paths.is_empty()).then_some(paths)
}

/// `DelegationGit.IsObjectName`: a full SHA-1 or SHA-256 object name.
pub fn is_object_name(value: &str) -> bool {
    matches!(value.len(), 40 | 64) && value.bytes().all(|b| b.is_ascii_hexdigit())
}

/// `DelegationPaths.Same`: equal, ignoring case where paths are Windows'.
fn same_path(first: &str, second: &str) -> bool {
    if windows_paths() { ordinal_ignore_case(first, second) == std::cmp::Ordering::Equal } else { first == second }
}

/// `DelegationPaths.IsInside`: `path` lies below `folder` (not beside it, not itself).
fn inside_path(path: &str, folder: &str) -> bool {
    let separator = if windows_paths() { '\\' } else { '/' };
    let ends = folder.ends_with(separator) || windows_paths() && folder.ends_with('/');
    let start = if ends { folder.to_string() } else { format!("{folder}{separator}") };
    let count = start.chars().count();
    let head: String = path.chars().take(count).collect();
    head.chars().count() == count && same_path(&head, &start)
}

/// `PaneWorktree.Normalized`: a saved record, or None when it is not one this app made for `session_id`. A setup still running when
/// the app quit reads as failed (`restoring`).
pub fn pane_worktree(pane: &PaneWorktree, session_id: &str, restoring: bool) -> Option<PaneWorktree> {
    pane_worktree_on(pane, session_id, restoring, false)
}

/// [`pane_worktree`] of a pane of an SSH workspace when `ssh` (MC-47): its paths are the machine's, absolute POSIX paths whatever
/// this computer is.
pub fn pane_worktree_on(pane: &PaneWorktree, session_id: &str, restoring: bool, ssh: bool) -> Option<PaneWorktree> {
    let absolute = |path: Option<&str>| {
        path.is_some_and(|path| {
            if ssh {
                posix_folder(path)
            } else {
                (1..=4096).contains(&wire::utf16_len(path)) && !path.contains('\0') && fully_qualified(path)
            }
        })
    };
    let base = pane.base_branch.as_deref();
    if !absolute(pane.worktree_path.as_deref())
        || !absolute(pane.checkout.as_deref())
        || !pane.branch.as_deref().is_some_and(|branch| crate::model::is_pane_branch(branch, session_id))
        || base.is_none_or(|base| base.is_empty() || base.contains('\0'))
        || !pane_worktree_port(pane.port)
    {
        return None;
    }
    let mut copy =
        PaneWorktree { setup_command: one_line_command(pane.setup_command.as_deref(), PANE_SETUP_DISPLAY_UNITS), ..pane.clone() };
    if copy.setup_command.is_none() {
        copy.setup_status = None;
        copy.setup_exit_code = None;
    } else if !matches!(copy.setup_status.as_deref(), Some(PaneWorktree::RUNNING | PaneWorktree::DONE | PaneWorktree::FAILED)) {
        copy.setup_status = None;
    }
    if restoring && copy.setup_status.as_deref() == Some(PaneWorktree::RUNNING) {
        copy.setup_status = Some(PaneWorktree::FAILED.into());
    }
    if pane.merged_commit.as_deref().is_some_and(|merged| !is_object_name(merged)) {
        copy.merged_commit = None;
    }
    if pane.pre_merge_commit.as_deref().is_some_and(|pre| copy.merged_commit.is_none() || !is_object_name(pre)) {
        copy.pre_merge_commit = None;
    }
    if let Some(folder) = pane.working_folder.as_deref() {
        let worktree = pane.worktree_path();
        let inside = if ssh {
            folder == worktree || folder.starts_with(&format!("{}/", worktree.trim_end_matches('/')))
        } else {
            same_path(folder, worktree) || inside_path(folder, worktree)
        };
        if !absolute(Some(folder)) || !inside {
            copy.working_folder = None;
        }
    }
    // A port block (MC-25) inside the TCP range, at most 100 ports; anything else is dropped (the app assigns a new one).
    let block_ok = matches!((pane.port_base, pane.port_count), (Some(base), Some(count))
        if base > 0 && (1..=100).contains(&count) && base.checked_add(count - 1).is_some_and(|last| last <= 65_535));
    if !block_ok {
        copy.port_base = None;
        copy.port_count = None;
    }
    if copy.note_given != Some(true) {
        copy.note_given = None;
    }
    copy.linked_task = linked_task(pane.linked_task.as_ref());
    Some(copy)
}

/// MC-58: a bot kept as it can be called: a valid handle, its instructions trimmed within their limit (on a character boundary).
pub fn bot(bot: Option<&crate::model::PaneBot>) -> Option<crate::model::PaneBot> {
    let bot = bot?;
    let handle = crate::model::PaneBot::handle_of(&bot.handle)?;
    let instructions = bot.instructions.as_deref().map(str::trim).filter(|t| !t.is_empty()).map(|t| {
        let mut end = t.len().min(crate::model::BOT_INSTRUCTIONS_LIMIT);
        while !t.is_char_boundary(end) {
            end -= 1;
        }
        t[..end].to_string()
    });
    let usage_limit_fallback = bot.usage_limit_fallback.as_deref().map(str::trim).and_then(|raw| {
        if raw.eq_ignore_ascii_case("auto") {
            Some("auto".to_string())
        } else {
            crate::model::USAGE_LIMIT_PROVIDERS.iter().find(|p| p.eq_ignore_ascii_case(raw)).map(|p| (*p).to_string())
        }
    });
    let fallback_origin = bot.fallback_origin.as_ref().and_then(|orig| {
        let provider = crate::model::USAGE_LIMIT_PROVIDERS.iter().find(|p| p.eq_ignore_ascii_case(&orig.provider))?;
        let modes = permission_modes(provider);
        Some(crate::model::BotFallbackOrigin {
            provider: (*provider).to_string(),
            model: orig.model.as_deref().map(|m| wire::clean(m, 120)).filter(|m| !m.is_empty()),
            permission_mode: orig.permission_mode.as_deref().filter(|m| modes.contains(m)).map(str::to_string),
            given_mode: orig.given_mode.as_deref().map(|m| wire::clean(m, 40)).filter(|m| !m.is_empty()),
            resets_at: orig.resets_at.as_deref().map(|r| wire::clean(r, 80)).filter(|r| !r.is_empty()),
            resets_at_epoch: orig.resets_at_epoch.filter(|t| *t > 0),
            switched_at_epoch: orig.switched_at_epoch.filter(|t| *t > 0),
        })
    });
    Some(crate::model::PaneBot {
        handle,
        instructions,
        auto: bot.auto,
        asleep: bot.asleep.filter(|on| *on),
        budget_per_day: bot.budget_per_day.filter(|b| b.is_finite() && *b > 0.0),
        usage_limit_fallback,
        fallback_origin,
    })
}

/// MC-58: one pane per bot name: a later pane (in the saved order) with a name already taken loses it ([`name_bots`] names it again).
/// A mirror's panes are the host's and never count.
fn unique_bots(sessions: &mut [Arc<RunSession>]) {
    let mut seen = HashSet::new();
    for pane in sessions.iter_mut().filter(|p| p.mirror.is_none()) {
        let Some(handle) = pane.bot.as_ref().map(|b| crate::model::PaneBot::key(&b.handle)) else { continue };
        if !seen.insert(handle) {
            Arc::make_mut(pane).bot = None;
        }
    }
}

/// MC-59: every top-level agent pane of this computer is a bot: one without a name (new, saved before bots, or whose name another
/// pane took) gets one, kept from then on. MC-61: the name is a friendly one in the app's language ([`crate::bot_names::pick`],
/// `language` asked only when a pane needs one), marked as the app's (`auto`); a name saved before that mark, in a workspace and
/// without instructions (one made from the pane's title), is replaced once the same way. The app runs this before it normalizes a
/// change; [`normalize`] itself never names a pane, so it saves what the C# app saves.
pub fn name_bots(state: &mut AppSnapshot, language: impl FnOnce(&AppSnapshot) -> &'static str) {
    name_bots_avoiding(state, language, HashSet::new);
}

/// [`name_bots`], a new name also kept off `reserved` (asked only when a pane needs one; keys as [`crate::model::PaneBot::key`]).
/// MC-425: the app passes the names its schedules and triggers call, so a new pane never takes a closed bot's name and its jobs with it.
pub fn name_bots_avoiding(
    state: &mut AppSnapshot,
    language: impl FnOnce(&AppSnapshot) -> &'static str,
    reserved: impl FnOnce() -> HashSet<String>,
) {
    let remote_ids: HashSet<String> = state.workspaces().iter().filter(|w| w.remote.is_some()).map(|w| w.id().to_string()).collect();
    let home_ids: HashSet<String> = state.workspaces().iter().filter(|w| w.is_bot_home()).map(|w| w.id().to_string()).collect();
    let bot_able = |pane: &RunSession| {
        pane.mirror.is_none() && pane.kind() == "claude" && pane.parent_session_id.is_none() && !remote_ids.contains(pane.workspace_id())
    };
    // A title-made name of an earlier build: the app's, but not yet marked so.
    let renamed = |pane: &RunSession| {
        pane.bot.as_ref().is_some_and(|b| b.auto.is_none() && b.instructions.is_none())
            && bot_able(pane)
            && !home_ids.contains(pane.workspace_id())
    };
    let mut seen = HashSet::new();
    let mut dropped = HashSet::new();
    for pane in state.sessions().iter().filter(|p| p.mirror.is_none()) {
        let Some(bot) = pane.bot.as_ref() else { continue };
        if crate::model::PaneBot::handle_of(&bot.handle).is_none() || renamed(pane) || !seen.insert(crate::model::PaneBot::key(&bot.handle))
        {
            dropped.insert(pane.id().to_string());
        }
    }
    let unnamed: Vec<String> = state
        .sessions()
        .iter()
        .filter(|p| bot_able(p) && (p.bot.is_none() || dropped.contains(p.id())))
        .map(|p| p.id().to_string())
        .collect();
    if dropped.is_empty() && unnamed.is_empty() {
        return;
    }
    let language = if unnamed.is_empty() { "en" } else { language(state) };
    if !unnamed.is_empty() {
        seen.extend(reserved());
    }
    for pane in state.sessions_mut().iter_mut() {
        if !dropped.contains(pane.id()) && !unnamed.iter().any(|id| id == pane.id()) {
            continue;
        }
        let pane = Arc::make_mut(pane);
        pane.bot = None;
        if unnamed.iter().any(|id| id == pane.id()) {
            let handle = crate::bot_names::pick(pane.id(), language, &seen);
            seen.insert(crate::model::PaneBot::key(&handle));
            pane.bot = Some(crate::model::PaneBot { handle, auto: Some(true), ..Default::default() });
        }
    }
}

/// MC-59: a bot name made from a text (MC-61: a friendly name that is taken): its letters and digits, spaces and other marks as `-` (one at a time, none at the
/// ends), cut to fit, `bot` when nothing is left; `-2`, `-3`, … after it while the name is `taken` (compared as [`PaneBot::key`]).
pub fn bot_name(title: &str, taken: &HashSet<String>) -> String {
    use crate::model::{BOT_HANDLE_LIMIT, PaneBot};
    let mut base = String::new();
    for c in title.chars() {
        if c.is_alphanumeric() || matches!(c, '_' | '.') && !base.is_empty() {
            base.push(c);
        } else if !base.is_empty() && !base.ends_with('-') {
            base.push('-');
        }
    }
    let base: String = base.trim_end_matches(['-', '_', '.']).chars().take(BOT_HANDLE_LIMIT).collect();
    let base = match PaneBot::handle_of(base.trim_end_matches(['-', '_', '.'])) {
        Some(name) => name,
        None => "bot".to_string(),
    };
    if !taken.contains(&PaneBot::key(&base)) {
        return base;
    }
    (2..)
        .map(|n| {
            let suffix = format!("-{n}");
            let room = BOT_HANDLE_LIMIT - suffix.chars().count();
            let stem: String = base.chars().take(room).collect();
            format!("{}{suffix}", stem.trim_end_matches(['-', '_', '.']))
        })
        .find(|name| !taken.contains(&PaneBot::key(name)))
        .expect("an unused number")
}

/// MC-28: a fork link kept as it can be shown and acted on: the source a pane id other than the pane's own, the request an id, the
/// mode one of the two words, the summary within its limit; the pending CLI fork only beside a summary or a known mode.
pub fn forked_from(link: Option<&crate::model::ForkedFrom>, own_id: &str) -> Option<crate::model::ForkedFrom> {
    let link = link?;
    if !wire::identifier(&link.pane_id) || link.pane_id == own_id {
        return None;
    }
    let mode = link.mode.as_deref().filter(|m| matches!(*m, crate::model::ForkedFrom::CLI | crate::model::ForkedFrom::HANDOFF));
    Some(crate::model::ForkedFrom {
        pane_id: link.pane_id.clone(),
        request_id: link.request_id.clone().filter(|r| wire::identifier(r)),
        title: link.title.as_deref().map(|t| wire::clean(t, 240)).filter(|t| !t.is_empty()),
        mode: mode.map(str::to_string),
        fork_pending: (link.pending() && mode == Some(crate::model::ForkedFrom::CLI)).then_some(true),
        handoff: link
            .handoff
            .as_deref()
            .map(|h| h.chars().take(crate::model::FORK_HANDOFF_LIMIT).collect::<String>())
            .filter(|h| !h.trim().is_empty()),
    })
}

/// MC-225: validates a continuation link (`continuedFrom`).
pub fn continued_from(link: Option<&crate::model::ContinuationLink>, own_id: &str) -> Option<crate::model::ContinuationLink> {
    let link = link?;
    if !wire::identifier(&link.pane_id) || link.pane_id == own_id {
        return None;
    }
    Some(crate::model::ContinuationLink {
        pane_id: link.pane_id.clone(),
        title: link.title.as_deref().map(|t| wire::clean(t, 240)).filter(|t| !t.is_empty()),
        provider: link.provider.as_deref().filter(|p| wire::PROVIDERS.contains(p)).map(str::to_string),
        handoff: link
            .handoff
            .as_deref()
            .map(|h| h.chars().take(crate::model::FORK_HANDOFF_LIMIT).collect::<String>())
            .filter(|h| !h.trim().is_empty()),
    })
}

/// MC-225: validates outbound continuation links (`continuedTo`), deduplicating by pane id, stripping `handoff`, and capping to the
/// newest [`crate::model::CONTINUATION_LINKS_KEPT`] entries.
pub fn continued_to(links: Option<&Vec<crate::model::ContinuationLink>>, own_id: &str) -> Option<Vec<crate::model::ContinuationLink>> {
    let links = links?;
    let mut out: Vec<crate::model::ContinuationLink> = Vec::new();
    for link in links {
        if !wire::identifier(&link.pane_id) || link.pane_id == own_id {
            continue;
        }
        out.retain(|existing| existing.pane_id != link.pane_id);
        out.push(crate::model::ContinuationLink {
            pane_id: link.pane_id.clone(),
            title: link.title.as_deref().map(|t| wire::clean(t, 240)).filter(|t| !t.is_empty()),
            provider: link.provider.as_deref().filter(|p| wire::PROVIDERS.contains(p)).map(str::to_string),
            handoff: None,
        });
    }
    if out.len() > crate::model::CONTINUATION_LINKS_KEPT {
        let drop_count = out.len() - crate::model::CONTINUATION_LINKS_KEPT;
        out.drain(0..drop_count);
    }
    (!out.is_empty()).then_some(out)
}

/// MC-28: the opinion cards a pane keeps: the newest [`crate::model::OPINION_CARDS_KEPT`], each body within its limit, a known
/// state; one still running when the app last closed is left out on restore (its run went with the app).
pub fn opinions(cards: Option<&Vec<crate::model::OpinionCard>>, restoring: bool) -> Option<Vec<crate::model::OpinionCard>> {
    use crate::model::OpinionCard;
    let cards = cards?;
    let kept: Vec<OpinionCard> = cards
        .iter()
        .filter(|c| wire::identifier(&c.id) && wire::PROVIDERS.contains(&c.provider.as_str()))
        .filter(|c| !(restoring && c.state == OpinionCard::RUNNING))
        .map(|c| OpinionCard {
            id: c.id.clone(),
            provider: c.provider.clone(),
            model: c.model.as_deref().map(|m| wire::clean(m, 200)).filter(|m| !m.is_empty()),
            cost_usd: c.cost_usd.filter(|v| v.is_finite() && *v >= 0.0),
            tokens: c.tokens.filter(|t| *t >= 0),
            question: c.question.as_deref().map(|q| q.chars().take(2_000).collect::<String>()).filter(|q| !q.trim().is_empty()),
            body: c.body.chars().take(crate::model::OPINION_BODY_LIMIT).collect(),
            state: if matches!(c.state.as_str(), OpinionCard::RUNNING | OpinionCard::DONE | OpinionCard::FAILED) {
                c.state.clone()
            } else {
                OpinionCard::DONE.into()
            },
            created_at: c.created_at.clone(),
            group: c.group.clone().filter(|g| wire::identifier(g)),
        })
        .collect();
    let skip = kept.len().saturating_sub(crate::model::OPINION_CARDS_KEPT);
    let kept: Vec<OpinionCard> = kept.into_iter().skip(skip).collect();
    (!kept.is_empty()).then_some(kept)
}

/// MC-29: the compare runs a pane keeps: the newest [`crate::model::COMPARE_RUNS_KEPT`], each with an id, its children known agents
/// with ids (at most [`crate::model::COMPARE_MAXIMUM_ROWS`]), the request and test output within their limits. A test still running
/// when the app last closed is dropped on restore (its process went with the app), so it can run again.
pub fn compare_runs(runs: Option<&Vec<crate::model::CompareRun>>, restoring: bool) -> Option<Vec<crate::model::CompareRun>> {
    use crate::model::{
        COMPARE_MAXIMUM_ROWS, COMPARE_REQUEST_LIMIT, COMPARE_RUNS_KEPT, COMPARE_TEST_OUTPUT_LIMIT, CompareChild, CompareRun,
    };
    let runs = runs?;
    let kept: Vec<CompareRun> = runs
        .iter()
        .filter(|run| wire::identifier(&run.id))
        .map(|run| CompareRun {
            id: run.id.clone(),
            request: run.request.chars().take(COMPARE_REQUEST_LIMIT).collect(),
            base_commit: Some(run.base_commit.as_str())
                .filter(|c| c.len() <= 64 && c.bytes().all(|b| b.is_ascii_hexdigit()))
                .unwrap_or("")
                .to_string(),
            base_branch: run.base_branch.as_deref().map(|b| wire::clean(b, 240)).filter(|b| !b.is_empty()),
            test: run.test.as_deref().map(|t| wire::clean(t, 240)).filter(|t| !t.is_empty()),
            test_name: run.test_name.as_deref().map(|t| wire::clean(t, 240)).filter(|t| !t.is_empty()),
            created_at: run.created_at.clone(),
            children: run
                .children
                .iter()
                .filter(|c| wire::identifier(&c.id) && wire::PROVIDERS.contains(&c.provider.as_str()))
                .take(COMPARE_MAXIMUM_ROWS)
                .map(|c| {
                    let running = c.test_state.as_deref() == Some(CompareChild::TEST_RUNNING);
                    let state = c
                        .test_state
                        .clone()
                        .filter(|s| {
                            matches!(s.as_str(), CompareChild::TEST_RUNNING | CompareChild::TEST_PASSED | CompareChild::TEST_FAILED)
                        })
                        .filter(|_| !(restoring && running));
                    CompareChild {
                        id: c.id.clone(),
                        provider: c.provider.clone(),
                        model: c.model.as_deref().map(|m| wire::clean(m, 200)).filter(|m| !m.is_empty()),
                        failure: c.failure.as_deref().map(|f| wire::clean(f, 1_000)).filter(|f| !f.is_empty()),
                        started_at: c.started_at.clone(),
                        finished_at: c.finished_at.clone(),
                        cost_usd: c.cost_usd.filter(|v| v.is_finite() && *v >= 0.0),
                        port_base: c.port_base.filter(|p| (1..=65_535).contains(p)),
                        port_count: c.port_count.filter(|n| (1..=1_000).contains(n)),
                        test_exit_code: if state.is_some() { c.test_exit_code } else { None },
                        test_output: if state.is_some() {
                            c.test_output.as_deref().map(|o| tail_chars(o, COMPARE_TEST_OUTPUT_LIMIT)).filter(|o| !o.trim().is_empty())
                        } else {
                            None
                        },
                        test_state: state,
                        outcome: c.outcome.clone().filter(|o| matches!(o.as_str(), CompareChild::MERGED | CompareChild::DISCARDED)),
                    }
                })
                .collect(),
        })
        .filter(|run| !run.children.is_empty())
        .collect();
    let skip = kept.len().saturating_sub(COMPARE_RUNS_KEPT);
    let kept: Vec<CompareRun> = kept.into_iter().skip(skip).collect();
    (!kept.is_empty()).then_some(kept)
}

/// The last `limit` characters of `text`.
fn tail_chars(text: &str, limit: usize) -> String {
    let count = text.chars().count();
    text.chars().skip(count.saturating_sub(limit)).collect()
}

/// MC-29: a child's compare link, kept only on a delegated child (`parent` is its parent link) whose group and parent are ids and
/// the parent is that parent; a port block only when it is a real one.
/// MC-52: `own_worktree` (a top-level pane with its own pane worktree) keeps the link of an SSH workspace's compare child, which is a
/// worktree pane on the machine, not a delegated child with a parent.
pub fn compare_member(
    member: Option<&crate::model::CompareMember>,
    parent: Option<&str>,
    own_worktree: bool,
) -> Option<crate::model::CompareMember> {
    let member = member?;
    let linked = parent == Some(member.parent_id.as_str()) || (parent.is_none() && own_worktree && wire::identifier(&member.parent_id));
    if !wire::identifier(&member.group) || !linked {
        return None;
    }
    let block = match (member.port_base, member.port_count) {
        (Some(base), Some(count)) if (1..=65_535).contains(&base) && (1..=1_000).contains(&count) => (Some(base), Some(count)),
        _ => (None, None),
    };
    Some(crate::model::CompareMember {
        group: member.group.clone(),
        parent_id: member.parent_id.clone(),
        port_base: block.0,
        port_count: block.1,
    })
}

fn linked_task(task: Option<&crate::model::LinkedTask>) -> Option<crate::model::LinkedTask> {
    let task = task?;
    let source = wire::clean(&task.source, 32);
    let key = wire::clean(&task.key, 128);
    if !matches!(source.as_str(), "mightywork" | "github") || key.is_empty() {
        return None;
    }
    Some(crate::model::LinkedTask {
        source,
        project: task.project.as_deref().map(|p| wire::clean(p, 128)).filter(|p| !p.is_empty()),
        key,
        title: task.title.as_deref().map(|t| wire::clean(t, 240)).filter(|t| !t.is_empty()),
        url: task.url.as_deref().map(|u| wire::clean(u, 512)).filter(|u| !u.is_empty()),
    })
}

/// `KeptPaneWorktree.Normalized`: the records worth keeping from a saved list: valid ids and worktrees, one per session (the last),
/// the newest 50; None when none is left.
pub fn kept_pane_worktrees(list: Option<&Vec<KeptPaneWorktree>>, restoring: bool) -> Option<Vec<KeptPaneWorktree>> {
    kept_pane_worktrees_on(list, restoring, false)
}

/// [`kept_pane_worktrees`] of an SSH workspace when `ssh` (MC-47).
pub fn kept_pane_worktrees_on(list: Option<&Vec<KeptPaneWorktree>>, restoring: bool, ssh: bool) -> Option<Vec<KeptPaneWorktree>> {
    let list = list?;
    let mut seen = HashSet::new();
    let mut kept: Vec<KeptPaneWorktree> = list
        .iter()
        .rev()
        .filter_map(|record| {
            let id = record.session_id.as_deref();
            if !is_identifier(id) || !seen.insert(record.session_id().to_string()) {
                return None;
            }
            let worktree = pane_worktree_on(record.worktree.as_ref()?, record.session_id(), restoring, ssh)?;
            let title = record.title.as_deref().unwrap_or("");
            Some(KeptPaneWorktree {
                worktree: Some(worktree),
                title: Some(if wire::utf16_len(title) > 200 { utf16_prefix(title, 200) } else { title.to_string() }),
                provider: Some(if PROVIDERS.contains(&record.provider()) { record.provider().to_string() } else { "claude".into() }),
                ..record.clone()
            })
        })
        .take(50)
        .collect();
    kept.reverse();
    (!kept.is_empty()).then_some(kept)
}

/// The pane worktree settings of a workspace (`StateStore.Normalize`): a remote workspace drops them all (they are another Mighty
/// Code's folder's); an SSH workspace keeps them (MC-47: its worktrees are on its machine).
fn workspace_worktree_settings(w: Workspace, restoring: bool) -> Workspace {
    if w.remote.is_some() {
        return Workspace {
            pane_worktree_mode: None,
            worktree_setup_command: None,
            worktree_copy_paths: None,
            kept_pane_worktrees: None,
            ..w
        };
    }
    Workspace {
        pane_worktree_mode: saved_pane_worktree_mode(w.pane_worktree_mode.as_deref()),
        worktree_setup_command: worktree_setup_command(w.worktree_setup_command.as_deref()),
        worktree_copy_paths: w.worktree_copy_paths.as_ref().and_then(|paths| worktree_copy_paths(paths.iter().map(|p| Some(p.as_str())))),
        kept_pane_worktrees: kept_pane_worktrees_on(w.kept_pane_worktrees.as_ref(), restoring, w.ssh.is_some()),
        ..w
    }
}

// ── text ────────────────────────────────────────────────────────────────────────────────────────────────────────────────

/// C# `char.IsControl` / `UnicodeCategory.Control` (Cc).
fn is_control(c: char) -> bool {
    matches!(c as u32, 0x00..=0x1f | 0x7f..=0x9f)
}

/// The escape sequences `ActivitySupport.Clean` removes: `\x1b(?:\[[0-?]*[ -/]*[@-~]|\][^\x07]*(?:\x07|\x1b\\))`.
fn strip_escapes(value: &str) -> std::borrow::Cow<'_, str> {
    if !value.contains('\u{1b}') {
        return std::borrow::Cow::Borrowed(value);
    }
    let b = value.as_bytes();
    let mut out = String::with_capacity(value.len());
    let mut at = 0;
    let mut kept = 0;
    while at < b.len() {
        if b[at] != 0x1b {
            at += 1;
            continue;
        }
        let end = match b.get(at + 1) {
            Some(b'[') => {
                let mut i = at + 2;
                while i < b.len() && (b'0'..=b'?').contains(&b[i]) {
                    i += 1;
                }
                while i < b.len() && (b' '..=b'/').contains(&b[i]) {
                    i += 1;
                }
                (i < b.len() && (b'@'..=b'~').contains(&b[i])).then_some(i + 1)
            }
            Some(b']') => {
                let rest = &b[at + 2..];
                match rest.iter().position(|c| *c == 0x07) {
                    Some(bell) => Some(at + 2 + bell + 1),
                    None => rest.windows(2).rposition(|w| w == b"\x1b\\").map(|p| at + 2 + p + 2),
                }
            }
            _ => None,
        };
        match end {
            Some(end) => {
                out.push_str(&value[kept..at]);
                kept = end;
                at = end;
            }
            None => at += 1,
        }
    }
    out.push_str(&value[kept..]);
    std::borrow::Cow::Owned(out)
}

/// C# `ActivitySupport.Clean`: escape sequences and control characters (but tab, LF, CR) removed, white space made a space on one
/// line, the first `maximum_bytes` of UTF-8, trimmed.
pub fn activity_clean(value: Option<&str>, maximum_bytes: usize, single_line: bool) -> String {
    let plain = strip_escapes(value.unwrap_or(""));
    let mut out = String::new();
    let mut bytes = 0;
    for c in plain.chars() {
        if is_control(c) && !matches!(c, '\t' | '\n' | '\r') {
            continue;
        }
        let item = if single_line && c.is_whitespace() { ' ' } else { c };
        if bytes + item.len_utf8() > maximum_bytes {
            break;
        }
        out.push(item);
        bytes += item.len_utf8();
    }
    out.trim().to_string()
}

/// C# `ActivitySupport.PrefixUtf8`: the characters that fit `maximum_bytes` of UTF-8.
pub fn prefix_utf8(value: &str, maximum_bytes: usize) -> String {
    let mut end = 0;
    for (at, c) in value.char_indices() {
        if at + c.len_utf8() > maximum_bytes {
            break;
        }
        end = at + c.len_utf8();
    }
    value[..end].to_string()
}

/// C# `RenameSupport.ClampTitle`: control characters removed, at most 120 text elements.
pub fn clamp_title(value: Option<&str>) -> String {
    let clean = wire::clean_default(value);
    if wire::utf16_len(&clean) <= 120 {
        return clean;
    }
    wire::text_elements(&clean, 120).0.to_string()
}

const ATTACHMENT_MARKER: &str = "\u{CCA8}\u{BD80}: ";
const ASK_SKILL: &str = "oh-my-claudecode:ask";
const ASK_TARGETS: [&str; 5] = ["codex", "antigravity", "gemini", "grok", "cursor"];

/// C# `PaneTitle.Shortened`: white space collapsed, at most 40 text elements and "…".
pub fn shortened(raw: &str) -> Option<String> {
    let collapsed = raw.split(char::is_whitespace).filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return None;
    }
    let (head, cut) = wire::text_elements(&collapsed, 40);
    Some(if cut { format!("{head}…") } else { collapsed })
}

/// C# `PaneTitle.FollowsRequests`.
pub fn follows_requests(s: &RunSession) -> bool {
    s.kind() == "claude" && matches!(s.title_mode.as_deref(), None | Some("auto"))
}

/// C# `PaneTitle.Tooltip`: the latest request's words, without its attachment list.
pub fn tooltip(s: &RunSession) -> Option<String> {
    s.logs().iter().rev().filter(|e| e.kind() == "user").find_map(|e| {
        let text = e.text();
        let text =
            if text.starts_with(ATTACHMENT_MARKER) { "" } else { text.split(&format!("\n\n{ATTACHMENT_MARKER}")).next().unwrap_or("") };
        let trimmed = text.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_string())
    })
}

/// C# `AskTargets.Question`: a request asked of another CLI, without its `/oh-my-claudecode:ask <target> ` prefix.
pub fn ask_question(text: &str) -> &str {
    let trimmed = text.trim();
    for target in ASK_TARGETS {
        if let Some(rest) = trimmed.strip_prefix(&format!("/{ASK_SKILL} {target} ")) {
            return rest;
        }
    }
    text
}

/// C# `ProviderCatalog.Name`.
pub fn provider_name(provider: &str) -> &'static str {
    match provider {
        "claude" => "Claude Code",
        "codex" => "Codex CLI",
        "pi" => "pi",
        "opencode" => "opencode CLI",
        "hermes" => "Hermes CLI",
        _ => "Antigravity CLI",
    }
}

/// C# `PaneTitle.AutoTitle`.
pub fn auto_title(s: &RunSession, default_title: &str) -> String {
    match tooltip(s) {
        Some(text) => shortened(ask_question(&text)).unwrap_or_else(|| default_title.to_string()),
        None => default_title.to_string(),
    }
}

/// C# `PaneTitle.Restored`: a pane whose title follows its requests is titled by its latest one again.
pub fn restored_title(s: RunSession) -> RunSession {
    if !follows_requests(&s) {
        return s;
    }
    let fallback =
        if s.resume_id.is_some() && !s.title().is_empty() { s.title().to_string() } else { provider_name(s.provider()).to_string() };
    let title = auto_title(&s, &fallback);
    RunSession { title: Some(title), ..s }
}

/// C# `PaneTitle.NormalizedMode`.
pub fn title_mode(mode: Option<&str>) -> Option<String> {
    mode.filter(|m| matches!(*m, "auto" | "fixed")).map(str::to_string)
}

// ── activity, pictures, usage ───────────────────────────────────────────────────────────────────────────────────────────

const ACTIVITY_KINDS: [&str; 8] = ["turn", "tool", "command", "read", "edit", "search", "web", "agent"];
const ACTIVITY_STATES: [&str; 5] = ["running", "waiting", "completed", "error", "stopped"];
/// `ActivitySupport.MaximumMessageBytes`.
pub const MAXIMUM_MESSAGE_BYTES: usize = 131_072;
const MAXIMUM_DURATION_MS: f64 = 30.0 * 24.0 * 60.0 * 60.0 * 1000.0;

/// C# `ActivitySupport.Normalize`.
pub fn activity(value: &AgentActivity, restoring: bool) -> Option<AgentActivity> {
    if !wire::identifier(&value.id)
        || !PROVIDERS.contains(&value.provider.as_str())
        || !ACTIVITY_KINDS.contains(&value.kind.as_str())
        || !ACTIVITY_STATES.contains(&value.state.as_str())
    {
        return None;
    }
    let optional = |text: Option<&str>, bytes: usize, line: bool| Some(activity_clean(text, bytes, line)).filter(|c| !c.is_empty());
    Some(AgentActivity {
        id: value.id.clone(),
        provider: value.provider.clone(),
        kind: value.kind.clone(),
        summary: activity_clean(Some(&value.summary), 1000, true),
        tool_name: optional(value.tool_name.as_deref(), 160, true),
        output: optional(value.output.as_deref(), 8192, false),
        duration_ms: value
            .duration_ms
            .filter(|d| d.is_finite() && (0.0..=MAXIMUM_DURATION_MS).contains(d) && value.kind != "turn" && terminal(&value.state)),
        state: if restoring && matches!(value.state.as_str(), "running" | "waiting") { "stopped".into() } else { value.state.clone() },
    })
}

const IMAGE_TYPES: [&str; 9] =
    ["image/png", "image/jpeg", "image/gif", "image/webp", "image/heic", "image/heif", "image/tiff", "image/bmp", "image/svg+xml"];

/// C# `AgentImageSupport.MediaType`.
pub fn media_type(value: Option<&str>) -> Option<&'static str> {
    let lower: String = value.unwrap_or("").trim().chars().flat_map(char::to_lowercase).collect();
    let canonical = match lower.as_str() {
        "image/jpg" | "image/pjpeg" => "image/jpeg",
        "image/x-png" => "image/png",
        "image/svg" => "image/svg+xml",
        other => other,
    };
    IMAGE_TYPES.iter().copied().find(|t| *t == canonical)
}

/// C# `AgentImageSupport.Normalized(AgentImageRef)`.
pub fn image(value: &AgentImageRef) -> Option<AgentImageRef> {
    let hash = value.hash.as_deref()?;
    if hash.len() != 64 || !hash.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)) {
        return None;
    }
    let kind = media_type(value.media_type.as_deref())?;
    if !(0..=1_000_000).contains(&value.width) || !(0..=1_000_000).contains(&value.height) || !(1..=20 * 1_048_576).contains(&value.bytes) {
        return None;
    }
    let path = value.path.clone().filter(|p| (p.starts_with('/') || fully_qualified(p)) && p.len() <= 4096 && !p.contains('\0'));
    Some(AgentImageRef {
        media_type: Some(kind.into()),
        source: Some(activity_clean(value.source.as_deref(), 240, true)),
        path,
        ..value.clone()
    })
}

/// C# `AgentImageSupport.Normalized(IEnumerable<AgentImageRef?>)`: the first 16, the valid ones, null when none is left.
pub fn images(values: Option<&Vec<Option<AgentImageRef>>>) -> Option<Vec<Option<AgentImageRef>>> {
    let kept: Vec<Option<AgentImageRef>> = values?.iter().take(16).filter_map(|v| v.as_ref().and_then(image)).map(Some).collect();
    (!kept.is_empty()).then_some(kept)
}

/// C# `AgentImageSupport.ApproximateBytes`.
pub fn approximate_bytes(refs: Option<&Vec<Option<AgentImageRef>>>) -> i64 {
    refs.map(|list| {
        list.iter().flatten().map(|r| 160 + bytes(r.media_type.as_deref()) + bytes(r.source.as_deref()) + bytes(r.path.as_deref())).sum()
    })
    .unwrap_or(0)
}

fn bytes(value: Option<&str>) -> i64 {
    value.map_or(0, |v| v.len() as i64)
}

const MAXIMUM_USAGE_TOKENS: i64 = 9_000_000_000_000;

fn usage_count(value: Option<i64>) -> Option<i64> {
    value.filter(|v| (0..=MAXIMUM_USAGE_TOKENS).contains(v))
}

fn usage_scope(value: Option<&str>) -> bool {
    matches!(value, Some("response" | "run" | "session"))
}

/// C# `SessionUsageSupport.Normalize`.
pub fn session_usage(value: &SessionUsage) -> Option<SessionUsage> {
    if !PROVIDERS.contains(&value.provider.as_str())
        || !usage_scope(Some(&value.token_scope))
        || value.source.is_empty()
        || value.source != activity_clean(Some(&value.source), 80, true)
        || time::parse(Some(&value.updated_at)).is_none()
    {
        return None;
    }
    let input = usage_count(value.input_tokens);
    let output = usage_count(value.output_tokens);
    let cost = value.cost_usd.filter(|c| c.is_finite() && (0.0..=1_000_000_000.0).contains(c));
    let limits = value.rate_limits.as_ref().map(|list| {
        let mut seen = HashSet::new();
        list.iter()
            .filter(|v| !v.kind.is_empty() && v.kind == activity_clean(Some(&v.kind), 80, true))
            .take(16)
            .filter(|v| seen.insert(v.kind.clone()))
            .map(|v| crate::model::SessionRateLimit {
                kind: v.kind.clone(),
                percent_used: v
                    .percent_used
                    .filter(|p| p.is_finite() && *p >= 0.0 && *p <= if v.kind == "spend_limit" { 1_000_000.0 } else { 100.0 }),
                resets_at: v.resets_at.clone().filter(|r| time::parse(Some(r)).is_some()),
            })
            .filter(|v| v.percent_used.is_some() || v.resets_at.is_some())
            .collect()
    });
    Some(SessionUsage {
        model: value.model.clone().filter(|m| wire::model(m)),
        selected_model: value.selected_model.clone().filter(|m| wire::model(m)),
        provider_session_id: value.provider_session_id.clone().filter(|m| wire::identifier(m)),
        input_tokens: input,
        output_tokens: output,
        cache_read_tokens: usage_count(value.cache_read_tokens).filter(|r| input.is_none_or(|i| *r <= i)),
        cache_write_tokens: usage_count(value.cache_write_tokens).filter(|w| input.is_none_or(|i| *w <= i)),
        reasoning_tokens: usage_count(value.reasoning_tokens).filter(|r| output.is_none_or(|o| *r <= o)),
        total_tokens: usage_count(value.total_tokens),
        context_used_tokens: usage_count(value.context_used_tokens),
        context_window_tokens: value.context_window_tokens.filter(|w| (1..=1_000_000_000).contains(w)),
        cost_usd: cost,
        cost_scope: value.cost_scope.clone().filter(|s| cost.is_some() && usage_scope(Some(s))),
        rate_limits: limits,
        rate_limits_updated_at: value.rate_limits_updated_at.clone().filter(|r| time::parse(Some(r)).is_some()),
        ..value.clone()
    })
}

// ── graph runs (MightyGraphSupport.Normalized) ──────────────────────────────────────────────────────────────────────────

/// `MightyGraphSupport.LiveHistoryLimit`.
pub const LIVE_HISTORY_LIMIT: i64 = 2 * 1024 * 1024;
const VALID_STATES: [&str; 6] = ["idle", "running", "waiting", "completed", "error", "stopped"];
const VALID_KINDS: [&str; 4] = ["task", "steer", "compact", "question"];
const ADVISOR_STATES: [&str; 5] = ["consulting", "done", "declined", "error", "stopped"];
const ISOLATIONS: [&str; 2] = ["worktree", "remote"];
const NEWLINES: [char; 7] = ['\n', '\r', '\u{b}', '\u{c}', '\u{85}', '\u{2028}', '\u{2029}'];

fn null(what: &str) -> ReadError {
    ReadError::crash(format!("a null {what} (C# throws while it normalizes)"))
}

/// `MightyGraphSupport.ValidEffort`.
pub fn valid_effort(value: &str) -> bool {
    value == "default" || EFFORTS.contains(&value) || wire::PI_THINKING_LEVELS.contains(&value)
}

/// The `Bounded` of `MightyGraphSupport.Normalized`, charged what it kept: the first `max` UTF-8 bytes, then the trailing
/// continuation bytes taken off, which leaves the last character's lead byte, decoded as U+FFFD (C#'s own rule, kept as it is:
/// any cut text that ends in a character beyond ASCII ends in U+FFFD).
fn bounded(text: Option<&str>, max: i64, budget: &mut i64, what: &str) -> R<String> {
    let text = text.ok_or_else(|| null(what))?;
    let max = max.max(0) as usize;
    if text.len() <= max {
        *budget -= text.len() as i64;
        return Ok(text.to_string());
    }
    let mut kept = &text.as_bytes()[..max];
    while let Some(&last) = kept.last() {
        if last & 0x80 != 0 && last & 0xC0 != 0xC0 {
            kept = &kept[..kept.len() - 1];
        } else {
            break;
        }
    }
    *budget -= kept.len() as i64;
    Ok(String::from_utf8_lossy(kept).into_owned())
}

/// `GraphTime.Kept`.
pub fn graph_time(value: Option<&str>) -> Option<String> {
    value.filter(|v| v.len() <= 80 && time::parse(Some(v)).is_some()).map(str::to_string)
}

/// `GraphAgentIdentity.Normalized`.
pub fn identity(value: &GraphAgentIdentity) -> Option<GraphAgentIdentity> {
    let kind = value.kind.as_deref().map(|t| activity_clean(Some(t), 160, true)).filter(|c| !c.is_empty());
    let model = |m: &Option<String>| m.clone().filter(|m| wire::model(m));
    let result = GraphAgentIdentity {
        kind,
        requested_model: model(&value.requested_model),
        resolved_model: model(&value.resolved_model),
        isolation: value.isolation.clone().filter(|i| ISOLATIONS.contains(&i.as_str())),
    };
    (result != GraphAgentIdentity::default()).then_some(result)
}

pub fn identity_bytes(value: &GraphAgentIdentity) -> i64 {
    bytes(value.kind.as_deref())
        + bytes(value.requested_model.as_deref())
        + bytes(value.resolved_model.as_deref())
        + bytes(value.isolation.as_deref())
}

/// `GraphAgentFigures.Normalized`.
pub fn figures(value: &GraphAgentFigures) -> Option<GraphAgentFigures> {
    let result = GraphAgentFigures {
        started_at: graph_time(value.started_at.as_deref()),
        ended_at: graph_time(value.ended_at.as_deref()),
        tool_calls: value.tool_calls.filter(|n| (0..=1_000_000).contains(n)),
        exit_code: value.exit_code,
    };
    (result != GraphAgentFigures::default()).then_some(result)
}

fn advisor_call_bytes(c: &GraphAdvisorCall) -> i64 {
    [&c.id, &c.caller, &c.started_at, &c.ended_at, &c.state, &c.text, &c.error_code].iter().map(|v| bytes(v.as_deref())).sum()
}

pub fn advisor_bytes(a: &GraphAdvisor) -> i64 {
    bytes(a.model.as_deref()) + a.calls.iter().flatten().flatten().map(advisor_call_bytes).sum::<i64>()
}

/// `GraphAdvisor.Normalized(restoring)`.
pub fn advisor(value: &GraphAdvisor, restoring: bool) -> Option<GraphAdvisor> {
    let calls: &[Option<GraphAdvisorCall>] = value.calls.as_deref().unwrap_or(&[]);
    let mut seen = HashSet::new();
    let mut kept = vec![];
    for call in calls.iter().skip(calls.len().saturating_sub(32)) {
        let Some(call) = call else { continue };
        if !is_identifier(call.id.as_deref())
            || !call.state.as_deref().is_some_and(|s| ADVISOR_STATES.contains(&s))
            || call.caller.as_deref().is_some_and(|c| !wire::identifier(c))
            || !seen.insert(call.id.clone().unwrap_or_default())
        {
            continue;
        }
        let optional =
            |text: Option<&str>, bytes: usize, line: bool| text.map(|t| activity_clean(Some(t), bytes, line)).filter(|c| !c.is_empty());
        kept.push(Some(GraphAdvisorCall {
            started_at: graph_time(call.started_at.as_deref()),
            ended_at: graph_time(call.ended_at.as_deref()),
            state: Some(if restoring && call.state.as_deref() == Some("consulting") {
                "stopped".into()
            } else {
                call.state.clone().unwrap_or_default()
            }),
            redacted: (call.redacted == Some(true)).then_some(true),
            text: optional(call.text.as_deref(), 1024, false),
            error_code: optional(call.error_code.as_deref(), 80, true),
            before_change: (call.before_change == Some(true)).then_some(true),
            followed: (call.followed == Some(true)).then_some(true),
            ..call.clone()
        }));
    }
    let count = (value.total.unwrap_or(0) as i64).max(calls.len() as i64);
    let all = count.min(1_000_000);
    let result = GraphAdvisor {
        model: value.model.clone().filter(|m| wire::model(m)),
        usage: value.usage.and_then(|u| u.normalized()),
        total: (all > kept.len() as i64).then_some(all as i32),
        calls: Some(kept),
    };
    let empty = result.model.is_none() && result.usage.is_none() && result.calls.as_ref().is_none_or(Vec::is_empty);
    (!empty).then_some(result)
}

/// `MightyGraphSupport.IsHeartbeatBlock`.
pub fn is_heartbeat_block(agent: &MightyGraphAgent) -> R<bool> {
    if agent.kind.is_some() {
        return Ok(false);
    }
    let input = agent.input.as_deref().ok_or_else(|| null("graph agent input"))?;
    if !input.is_empty()
        || agent.identity.is_some()
        || agent.usage.is_some()
        || agent.response_records.is_some()
        || agent.background == Some(true)
        || agent.source_block_id.is_some()
    {
        return Ok(false);
    }
    let entries = agent.entries.as_deref().ok_or_else(|| null("graph agent entries"))?;
    if entries.is_empty() {
        return Ok(false);
    }
    for e in entries {
        if e.kind() != "assistant" {
            return Ok(false);
        }
        if !e.id.as_deref().ok_or_else(|| null("graph entry id"))?.ends_with("-answer") {
            return Ok(false);
        }
    }
    Ok(true)
}

/// `MightyGraphSupport.Clip`.
fn clip(text: Option<&str>, maximum: i64, budget: &mut i64) -> String {
    let value = activity_clean(text, maximum.min((*budget).max(0)).max(0) as usize, false);
    *budget -= value.len() as i64;
    value
}

/// `MightyGraphSupport.Entries`.
fn graph_entries(values: &[LogEntry], restoring: bool, budget: &mut i64) -> R<Vec<LogEntry>> {
    let mut ids = HashSet::new();
    let mut result = vec![];
    for original in values.iter().skip(values.len().saturating_sub(100)).rev() {
        let id = original.id.as_deref().ok_or_else(|| null("graph entry id"))?;
        let timestamp = original.timestamp.as_deref().ok_or_else(|| null("graph entry timestamp"))?;
        let overhead = 256 + id.len() as i64 + timestamp.len() as i64;
        if *budget < overhead
            || !wire::identifier(id)
            || !ids.insert(id.to_string())
            || !crate::model::STORED_KINDS.contains(&original.kind())
        {
            continue;
        }
        *budget -= overhead;
        let pictures = if original.kind() == "image" { images(original.images.as_ref()) } else { None };
        *budget -= approximate_bytes(pictures.as_ref());
        let mut entry = LogEntry { text: Some(clip(original.text.as_deref(), 32_768, budget)), images: pictures, ..original.clone() };
        if let Some(a) = &entry.activity {
            entry.activity = activity(a, restoring).map(|a| {
                let summary = clip(Some(&a.summary), 1_000, budget);
                let output = a.output.as_deref().map(|o| clip(Some(o), 8_192, budget));
                AgentActivity { summary, output, ..a }
            });
        }
        result.push(entry);
    }
    result.reverse();
    Ok(result)
}

/// `MightyGraphSupport.LimitedEntries`: one allowance per list, charged to the shared budget.
fn limited_entries(values: Option<&[LogEntry]>, maximum: i64, restoring: bool, budget: &mut i64, what: &str) -> R<Vec<LogEntry>> {
    let values = values.ok_or_else(|| null(what))?;
    let allowance = maximum.min(*budget);
    let mut remaining = allowance;
    let result = graph_entries(values, restoring, &mut remaining)?;
    *budget -= allowance - remaining;
    Ok(result)
}

fn break_cycles(agents: &mut [MightyGraphAgent]) {
    let ids: HashSet<String> = agents.iter().map(|a| a.id().to_string()).collect();
    let parents: std::collections::HashMap<String, Option<String>> =
        agents.iter().map(|a| (a.id().to_string(), a.parent_id.clone())).collect();
    for agent in agents.iter_mut() {
        let Some(parent) = agent.parent_id.clone() else { continue };
        let mut visited = HashSet::from([agent.id().to_string()]);
        let mut current = Some(parent);
        while let Some(at) = current {
            if !ids.contains(&at) || !visited.insert(at.clone()) {
                agent.parent_id = None;
                break;
            }
            current = parents.get(&at).cloned().flatten();
        }
    }
}

/// `MightyGraphSupport.ApplyProvider`.
pub fn apply_provider(run: &mut MightyGraphRun, provider: &str) {
    let p = if PROVIDERS.contains(&provider) { provider } else { "claude" };
    run.provider = Some(p.into());
    let label = |e: &LogEntry| LogEntry {
        provider: Some(p.into()),
        activity: e.activity.as_ref().map(|a| AgentActivity { provider: p.into(), ..a.clone() }),
        ..e.clone()
    };
    run.root_entries = Some(run.root_entries().iter().map(label).collect());
    run.result_entries = Some(run.result_entries().iter().map(label).collect());
    for agent in run.agents.iter_mut().flatten() {
        agent.entries = Some(agent.entries().iter().map(label).collect());
    }
}

const NOTICE_SECTION_MARK: &str = "\n\n---\n\n**";

/// `MightyGraphSupport.RefreshResult`.
pub fn refresh_result(run: &mut MightyGraphRun) {
    let notice_ended = run.is_notice() && matches!(run.status(), "error" | "stopped");
    let final_output = run.final_output.clone().unwrap_or_default();
    if !(run.status() == "completed" && run.settled() || run.reopened_with_reply() || notice_ended) || final_output.is_empty() {
        run.result_entries = Some(vec![]);
        return;
    }
    let ts = run
        .result_entries()
        .first()
        .and_then(|e| e.timestamp.clone())
        .or_else(|| run.root_entries().last().and_then(|e| e.timestamp.clone()))
        .or_else(|| Some(time::now_o()));
    let provider = run.provider.clone().unwrap_or_else(|| "claude".into());
    let entry = LogEntry {
        id: Some(format!("{}-result", run.id())),
        kind: Some("assistant".into()),
        text: Some(final_output.clone()),
        timestamp: ts,
        provider: Some(provider),
        activity: None,
        images: None,
        phase: None,
        source: None,
    };
    run.result_entries = Some(vec![entry.clone()]);
    let own = final_output.split(NOTICE_SECTION_MARK).next().unwrap_or("");
    let root = run.root_entries.get_or_insert_with(Vec::new);
    if !root.iter().any(|e| e.kind() == "assistant" && (e.text() == final_output || e.text() == own)) {
        match root.iter().position(|e| e.id == entry.id) {
            Some(at) => root[at] = entry,
            None => root.push(entry),
        }
    }
}

/// `MightyGraphSupport.Normalized(values, restoring, ref budget, provider)`.
pub fn graph_runs(values: &[MightyGraphRun], restoring: bool, budget: &mut i64, provider: Option<&str>) -> R<Vec<MightyGraphRun>> {
    let mut ids = HashSet::new();
    let mut result = vec![];
    for run in values.iter().skip(values.len().saturating_sub(128)).rev() {
        let claude = provider.or(run.provider.as_deref()).unwrap_or("claude") == "claude";
        let all = run.agents.as_deref().ok_or_else(|| null("graph run agents"))?;
        let mut seen_agents = HashSet::new();
        let mut agents = vec![];
        for a in all.iter().take(128) {
            if !is_identifier(a.id.as_deref()) || (claude && is_heartbeat_block(a)?) {
                continue;
            }
            if seen_agents.insert(a.id().to_string()) {
                agents.push(a);
            }
        }
        let overhead = 512
            + bytes(run.id.as_deref())
            + bytes(run.source_run_id.as_deref())
            + agents.iter().map(|a| 512 + bytes(a.id.as_deref()) + bytes(a.parent_id.as_deref())).sum::<i64>();
        if *budget < overhead || !is_identifier(run.id.as_deref()) || !ids.insert(run.id().to_string()) {
            continue;
        }
        *budget -= overhead;

        let mut r = MightyGraphRun {
            id: run.id.clone(),
            source_run_id: run.source_run_id.clone().filter(|s| wire::identifier(s)),
            input: Some(bounded(run.input.as_deref(), 32_768, budget, "graph run input")?),
            status: Some(if run.status.as_deref().is_some_and(|s| VALID_STATES.contains(&s)) {
                run.status().into()
            } else {
                "stopped".into()
            }),
            usage: run.usage.and_then(|u| u.normalized()),
            node_model_label: run.node_model_label.clone(),
            configured_model: run.configured_model.clone(),
            root_entries: Some(vec![]),
            result_entries: Some(vec![]),
            agents: Some(vec![]),
            response_records: run.response_records.clone(),
            notice_run: (run.notice_run == Some(true)).then_some(true),
            configured_effort: run.configured_effort.clone().filter(|e| valid_effort(e)),
            configured_advisor: run.configured_advisor.clone().filter(|m| wire::model(m)),
            source: run.source.clone(),
            ..MightyGraphRun::default()
        };
        r.advisor = run.advisor.as_ref().and_then(|a| advisor(a, restoring)).filter(|a| advisor_bytes(a) <= (*budget).max(0));
        *budget -= r.advisor.as_ref().map_or(0, advisor_bytes);
        r.notice_title = match (&r.notice_run, &run.notice_title) {
            (Some(true), Some(title)) => Some(bounded(Some(title), 240, budget, "notice title")?).filter(|t| !t.is_empty()),
            _ => None,
        };

        let resolved = match provider.or(run.provider.as_deref()) {
            Some(p) => p.to_string(),
            None => run
                .root_entries
                .as_deref()
                .ok_or_else(|| null("graph run root entries"))?
                .iter()
                .filter_map(|e| e.provider.as_deref())
                .find(|p| PROVIDERS.contains(p))
                .unwrap_or("claude")
                .to_string(),
        };
        r.provider = Some(if PROVIDERS.contains(&resolved.as_str()) { resolved } else { "claude".into() });
        if restoring && !terminal(r.status()) {
            r.status = Some("stopped".into());
        }

        r.final_output = match &run.final_output {
            None => None,
            Some(text) => {
                let limit = 32_768i64.min(((*budget).max(0)) / 3);
                Some(bounded(Some(text), limit, budget, "final output")?)
            }
        };
        if let Some(text) = &r.final_output {
            *budget -= text.len() as i64 * 2;
        }
        r.root_entries = Some(limited_entries(run.root_entries.as_deref(), 131_072, restoring, budget, "graph run root entries")?);
        if r.notice_run != Some(true) {
            if let Some(saved) = &run.steps {
                r.steps = Some(flow_steps(saved, budget)?);
            }
            if let Some(aside) = &run.steps_aside {
                r.steps_aside = Some(flow_steps(aside, budget)?).filter(|steps| !steps.is_empty());
            }
        }
        r.steps_carried = run
            .steps_carried
            .as_ref()
            .map(|keys| {
                keys.iter()
                    .take(256)
                    .map(|k| if wire::utf16_len(k) > 1_100 { utf16_prefix(k, 1_100) } else { k.clone() })
                    .collect::<Vec<_>>()
            })
            .filter(|keys| !keys.is_empty());
        r.checkpoints = checkpoints(run.checkpoints());

        let mut built = vec![];
        for agent in agents {
            let mut a = MightyGraphAgent {
                id: agent.id.clone(),
                parent_id: agent.parent_id.clone().filter(|p| wire::identifier(p) && Some(p) != agent.id.as_ref()),
                title: Some(bounded(agent.title.as_deref(), 240, budget, "graph agent title")?),
                input: Some(bounded(agent.input.as_deref(), 16_384, budget, "graph agent input")?),
                status: Some(if agent.status.as_deref().is_some_and(|s| VALID_STATES.contains(&s)) {
                    agent.status().into()
                } else {
                    "stopped".into()
                }),
                kind: agent.kind.clone().filter(|k| VALID_KINDS.contains(&k.as_str())),
                usage: agent.usage.and_then(|u| u.normalized()),
                activity_generation: agent.activity_generation.filter(|g| (0..=1_000_000).contains(g)),
                response_records: agent.response_records.clone(),
                background: (agent.background == Some(true)).then_some(true),
                source_block_id: agent.source_block_id.clone().filter(|s| wire::identifier(s)),
                ..MightyGraphAgent::default()
            };
            a.identity = if a.kind.is_none() { agent.identity.as_ref().and_then(identity) } else { None };
            *budget -= a.identity.as_ref().map_or(0, identity_bytes);
            a.figures = if matches!(a.kind.as_deref(), None | Some("task")) { agent.figures.as_ref().and_then(figures) } else { None };
            a.notice_reply = match &agent.notice_reply {
                Some(reply) => Some(bounded(Some(reply), 32_768, budget, "notice reply")?).filter(|r| !r.is_empty()),
                None => None,
            };
            a.output_file = agent.output_file.clone().filter(|f| f.len() <= 4096 && !f.contains(NEWLINES));
            *budget -= bytes(a.output_file.as_deref());
            if restoring && !terminal(a.status()) {
                a.status = Some("stopped".into());
            }
            a.entries = Some(limited_entries(agent.entries.as_deref(), 65_536, restoring, budget, "graph agent entries")?);
            built.push(a);
        }
        break_cycles(&mut built);
        r.agents = Some(built);
        let provider_now = r.provider.clone().unwrap_or_else(|| "claude".into());
        apply_provider(&mut r, &provider_now);
        refresh_result(&mut r);
        result.push(r);
    }
    result.reverse();
    Ok(result)
}

/// The first `units` UTF-16 units of `value` (a cut surrogate pair's high half written as U+FFFD, as `Wire.Json` writes it).
fn utf16_prefix(value: &str, units: usize) -> String {
    let mut out = String::new();
    let mut count = 0;
    for c in value.chars() {
        let width = c.len_utf16();
        if count + width > units {
            if width == 2 && count < units {
                out.push('\u{FFFD}');
            }
            break;
        }
        count += width;
        out.push(c);
    }
    out
}

// ── block sizes (GraphBlockPreferences) ─────────────────────────────────────────────────────────────────────────────────

type BlockSizes = IndexMap<String, Option<GraphBlockSize>>;

fn clean_size(id: &str, size: Option<&GraphBlockSize>) -> Option<GraphBlockSize> {
    let length = wire::utf16_len(id);
    if length == 0 || length > 512 || id.chars().any(is_control) {
        return None;
    }
    size?.normalized_for(id)
}

/// `GraphBlockPreferences.SplittingExecution`: sizes saved before the 실행 split move once.
pub fn splitting_execution(values: Option<&BlockSizes>) -> Option<BlockSizes> {
    let values = values?;
    let mut result = values.clone();
    for (id, size) in values {
        if graph::node_suffix(id) != Some("request") {
            continue;
        }
        result.shift_remove(id);
        let moved = format!("{}{}", &id[..id.len() - "request".len()], graph::WORK_SUFFIX);
        result.entry(moved).or_insert(*size);
    }
    (!result.is_empty()).then_some(result)
}

/// Extracts `(run_id, suffix)` from a length-prefixed graph node id `<utf8_len>:<run_id>:<suffix>`.
fn node_run_id(node_id: &str) -> Option<(&str, &str)> {
    let colon = node_id.find(':')?;
    if colon == 0 || !node_id[..colon].bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let count: usize = node_id[..colon].parse().ok()?;
    let separator = colon.checked_add(1)?.checked_add(count)?;
    if separator >= node_id.len() || node_id.as_bytes()[separator] != b':' {
        return None;
    }
    Some((node_id.get(colon + 1..separator)?, node_id.get(separator + 1..)?))
}

/// Preserves up to 256 validated `graphBlockSizes` entries for a cold (`body_on_disk`) pane against `kept_run_ids` + `"pending-input"`.
pub fn cold_block_sizes(values: Option<&BlockSizes>, kept_ids: &[String]) -> Option<BlockSizes> {
    let values = values.filter(|v| !v.is_empty())?;
    let kept_set: HashSet<&str> = kept_ids.iter().map(String::as_str).collect();
    let mut result = BlockSizes::new();
    for (id, raw) in values {
        if result.len() >= 256 {
            break;
        }
        let Some(raw) = raw.as_ref().filter(|sz| sz.width.is_finite() && sz.width > 0.0 && sz.height.is_finite() && sz.height > 0.0) else {
            continue;
        };
        let valid_owner = id == graph::PENDING_NODE_ID
            || node_run_id(id).is_some_and(|(run_id, suffix)| !suffix.is_empty() && kept_set.contains(run_id))
            || kept_ids
                .iter()
                .any(|rid| id == rid.as_str() || id.strip_prefix(rid.as_str()).is_some_and(|rest| rest.starts_with(':') && rest.len() > 1));
        if !valid_owner {
            continue;
        }
        if let Some(size) = clean_size(id, Some(raw)) {
            result.insert(id.clone(), Some(size));
        }
    }
    (!result.is_empty()).then_some(result)
}

/// `GraphBlockPreferences.Normalize(values, runs)`: only the pane's own blocks, its newest turns first.
pub fn block_sizes(values: Option<&BlockSizes>, runs: &[MightyGraphRun]) -> Option<BlockSizes> {
    let values = values.filter(|v| !v.is_empty())?;
    let mut result = BlockSizes::new();
    let mut places = 0;
    let retain = |ids: &[String], result: &mut BlockSizes, places: &mut usize| {
        if *places >= 1_024 {
            return;
        }
        let mut kept = false;
        for id in ids {
            if let Some(size) = clean_size(id, values.get(id).and_then(Option::as_ref)) {
                result.insert(id.clone(), Some(size));
                kept = true;
            }
        }
        if kept {
            *places += 1;
        }
    };
    retain(&[graph::PENDING_NODE_ID.to_string()], &mut result, &mut places);
    for run in runs.iter().rev() {
        let id = run.id();
        retain(&[graph::node_id(id, "request"), graph::node_id(id, graph::WORK_SUFFIX)], &mut result, &mut places);
        if run.settled() {
            retain(&[graph::node_id(id, "result")], &mut result, &mut places);
        }
        for agent in run.agents() {
            retain(&[graph::node_id(id, &format!("agent:{}", agent.id()))], &mut result, &mut places);
        }
        let records = graph::node_id(id, graph::PLAN_RECORD_SUFFIX);
        let mut keys: Vec<&String> = values.keys().filter(|k| k.starts_with(&records)).collect();
        keys.sort_by(|a, b| ordinal(a, b));
        for key in keys {
            retain(std::slice::from_ref(key), &mut result, &mut places);
        }
        if places >= 1_024 {
            break;
        }
    }
    (!result.is_empty()).then_some(result)
}

/// `StringComparer.Ordinal`: by UTF-16 units.
pub fn ordinal(a: &str, b: &str) -> std::cmp::Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// `StringComparer.OrdinalIgnoreCase`: UTF-16 units compared upper-cased (a character whose upper case is more than one keeps itself).
pub fn ordinal_ignore_case(a: &str, b: &str) -> std::cmp::Ordering {
    let upper = |s: &str| -> Vec<u16> {
        s.chars()
            .flat_map(|c| {
                let u = if c.is_ascii() {
                    c.to_ascii_uppercase()
                } else {
                    c.to_uppercase().next().filter(|_| c.to_uppercase().count() == 1).unwrap_or(c)
                };
                let mut buf = [0u16; 2];
                u.encode_utf16(&mut buf).to_vec()
            })
            .collect()
    };
    upper(a).cmp(&upper(b))
}

// ── settings, plans, checklists, background work, shell block runs ──────────────────────────────────────────────────────

/// `ProviderCatalog.PermissionModes(provider)`.
pub fn permission_modes(provider: &str) -> &'static [&'static str] {
    match provider {
        "pi" => &["manual", "fullAccess"],
        "hermes" => &["manual", "acceptEdits", "fullAccess"],
        "codex" => &["manual", "onRequest", "acceptEdits", "fullAccess"],
        "claude" => &["plan", "manual", "acceptEdits", "auto", "fullAccess"],
        _ => &["manual", "plan", "acceptEdits", "fullAccess"],
    }
}

/// `ProviderCatalog.NormalizeSettings`.
pub fn settings(provider: &str, value: Option<&RunSettings>) -> RunSettings {
    let default = RunSettings::default();
    let v = value.unwrap_or(&default);
    let permission =
        if permission_modes(provider).contains(&v.permission_mode.as_str()) { v.permission_mode.clone() } else { "manual".into() };
    let effort_ok = provider != "gemini" && wire::run_efforts(provider).contains(&v.effort.as_str());
    let claude = provider == "claude";
    let codex = provider == "codex";
    RunSettings {
        effort: if effort_ok { v.effort.clone() } else { "default".into() },
        max_turns: if claude { v.max_turns.filter(|t| (1..=1000).contains(t)) } else { None },
        max_budget_usd: if claude { v.max_budget_usd.filter(|b| *b > 0.0 && *b <= 10_000.0) } else { None },
        fast_mode: codex && v.fast_mode,
        web_search: if codex && matches!(v.web_search.as_str(), "disabled" | "cached" | "live") {
            v.web_search.clone()
        } else {
            "default".into()
        },
        network_access: codex && matches!(permission.as_str(), "acceptEdits" | "onRequest") && v.network_access,
        advisor: if claude { v.advisor.clone().filter(|a| wire::model(a)) } else { None },
        permission_mode: permission,
    }
}

const PLAN_OUTCOMES: [&str; 4] = ["approvedAuto", "approvedConfirm", "revised", "cancelled"];

fn plan_bounded(record: PlanRecord) -> PlanRecord {
    let original = record.plan.clone().unwrap_or_default();
    let plan = prefix_utf8(&original, 32_768);
    let feedback = record.feedback.as_deref().map(|f| prefix_utf8(f, 4_096)).filter(|f| !f.is_empty());
    PlanRecord {
        plan_truncated: if wire::utf16_len(&plan) < wire::utf16_len(&original) { Some(true) } else { record.plan_truncated },
        plan: Some(plan),
        feedback,
        ..record
    }
}

fn plan_cost(r: &PlanRecord) -> usize {
    bytes(r.plan.as_deref()) as usize + bytes(r.feedback.as_deref()) as usize
}

fn plan_budgeted(mut list: Vec<PlanRecord>) -> Vec<PlanRecord> {
    let mut used = 0;
    for i in (0..list.len()).rev() {
        let mut record = list[i].clone();
        if used + plan_cost(&record) > 98_304 {
            let plan = record.plan.clone().unwrap_or_default();
            let lines: Vec<&str> = plan.split('\n').take(8).collect();
            let summary = prefix_utf8(&lines.join("\n"), 1_024);
            if summary.len() < plan.len() {
                record.plan = Some(summary);
                record.plan_truncated = Some(true);
            }
            if let Some(feedback) = &record.feedback {
                record.feedback = Some(prefix_utf8(feedback, 512));
            }
            list[i] = record.clone();
        }
        used += plan_cost(&record);
    }
    list
}

/// `ClaudePlanMode.NormalizedHistory`.
pub fn plan_history(history: Option<&Vec<PlanRecord>>) -> Option<Vec<PlanRecord>> {
    let history = history?;
    let list: Vec<PlanRecord> = history
        .iter()
        .filter(|r| {
            is_identifier(r.id.as_deref())
                && r.plan.as_deref().is_some_and(|p| !p.is_empty())
                && r.outcome.as_deref().is_some_and(|o| PLAN_OUTCOMES.contains(&o))
                && time::parse(r.decided_at.as_deref()).is_some()
        })
        .map(|r| {
            plan_bounded(PlanRecord {
                run_id: Some(r.run_id.clone().unwrap_or_default()),
                received_at: r.received_at.clone().or_else(|| r.decided_at.clone()),
                graph_run_id: r.graph_run_id.clone().filter(|g| wire::identifier(g)),
                launch_override: (r.launch_override.as_deref() == Some("plan")).then(|| "plan".into()),
                ..r.clone()
            })
        })
        .collect();
    let list: Vec<PlanRecord> = list.iter().skip(list.len().saturating_sub(10)).cloned().collect();
    (!list.is_empty()).then(|| plan_budgeted(list))
}

/// `TodoProgress.Normalized`.
pub fn todo_progress(value: Option<&TodoProgress>) -> Option<TodoProgress> {
    let value = value?;
    let items: Vec<TodoItem> = value
        .items
        .iter()
        .flatten()
        .map(|item| {
            let content = activity_clean(item.content.as_deref(), 1024, true);
            let active = item.active_form.as_deref().map(|a| activity_clean(Some(a), 1024, true)).filter(|a| !a.is_empty());
            let id = item.id.as_deref().map(|i| activity_clean(Some(i), 128, true)).filter(|i| !i.is_empty());
            let status = match item.status.as_deref() {
                Some(s @ ("pending" | "in_progress" | "completed")) => s.to_string(),
                // MC-336: only a tool call can fail; a plan's item has no failed state.
                Some("failed") if id.as_deref().is_some_and(|i| i.starts_with(&ACTIVITY_STEP[3..])) => "failed".into(),
                _ => "pending".into(),
            };
            TodoItem { content: Some(content), status: Some(status), active_form: active, id }
        })
        .filter(|i| i.content.as_deref().is_some_and(|c| !c.is_empty()))
        .collect();
    Some(TodoProgress { items: Some(newest_todos(items, MAXIMUM_TODOS)), run_id: value.run_id.clone().filter(|r| wire::identifier(r)) })
}

/// The most items a saved checklist keeps.
pub const MAXIMUM_TODOS: usize = 100;

/// A checklist cut to `limit` items, in its own order: the oldest finished ones go first, so a long session's new steps (the
/// ones the progress panel draws) are never the ones left out; only when the unfinished alone are too many, the oldest of them.
/// (Keeping the first `limit`, as before, dropped every task made after the hundredth.)
pub fn newest_todos(items: Vec<TodoItem>, limit: usize) -> Vec<TodoItem> {
    if items.len() <= limit {
        return items;
    }
    let mut over = items.len() - limit;
    let mut kept: Vec<TodoItem> = items
        .into_iter()
        .filter(|item| {
            if over > 0 && matches!(item.status.as_deref(), Some("completed" | "failed")) {
                over -= 1;
                return false;
            }
            true
        })
        .collect();
    let extra = kept.len().saturating_sub(limit);
    kept.drain(..extra);
    kept
}

/// The most steps a request run keeps (MC-336: a request without a plan has one per tool call, and a finished one stays).
pub const MAXIMUM_FLOW_STEPS: usize = 500;
pub const MAXIMUM_ACTIVITY_STEPS: usize = 2000;

/// A run's saved steps, bounded. A tool call's step may have failed (MC-336); a plan's item is pending, in progress or done.
fn flow_steps(saved: &[FlowStep], budget: &mut i64) -> R<Vec<FlowStep>> {
    let mut steps = vec![];
    let limit = if saved.first().and_then(|s| s.key.as_deref()).is_some_and(|k| k.starts_with("id:activity:")) {
        MAXIMUM_ACTIVITY_STEPS
    } else {
        MAXIMUM_FLOW_STEPS
    };
    for step in saved.iter().take(limit) {
        let key = step.key.as_deref().ok_or_else(|| null("flow step key"))?;
        let key = if wire::utf16_len(key) > 1_100 { utf16_prefix(key, 1_100) } else { key.to_string() };
        let content = bounded(step.content.as_deref(), 1_024, budget, "flow step content")?;
        let active = match &step.active_form {
            Some(form) => Some(bounded(Some(form), 1_024, budget, "flow step form")?),
            None => None,
        };
        let status = match step.status.as_deref() {
            Some(s @ ("pending" | "in_progress" | "completed")) => s.to_string(),
            Some("failed") if key.starts_with(ACTIVITY_STEP) => "failed".into(),
            _ => "pending".into(),
        };
        steps.push(FlowStep {
            key: Some(key),
            content: Some(content),
            active_form: active,
            status: Some(status),
            started_at: step.started_at.clone().filter(|t| time::parse(Some(t)).is_some()),
            ended_at: step.ended_at.clone().filter(|t| time::parse(Some(t)).is_some()),
        });
    }
    Ok(steps)
}

/// The key of a step that is one of the main agent's tool calls (mighty-run `checklist::ACTIVITY_ID` under `id:`).
const ACTIVITY_STEP: &str = "id:activity:";

/// `BackgroundTaskTracker.ValidId`.
fn valid_task_id(value: Option<&str>) -> bool {
    value.is_some_and(|v| !v.is_empty() && v.len() <= 128 && !v.chars().any(|c| is_control(c) || c == ' '))
}

/// `BackgroundWork.Normalized`.
pub fn background_work(value: Option<&BackgroundWork>, restoring: bool) -> Option<BackgroundWork> {
    let value = value?;
    let tasks: Vec<BackgroundTask> = value
        .tasks
        .iter()
        .flatten()
        .filter(|t| valid_task_id(t.id.as_deref()) && time::parse(t.started_at.as_deref()).is_some())
        .map(|t| {
            let summary = t.summary.as_deref().map(|s| activity_clean(Some(s), 4096, false)).filter(|s| !s.is_empty());
            let status = match t.status.as_deref() {
                Some(s @ ("running" | "completed" | "failed" | "stopped" | "unknown")) => s.to_string(),
                _ => "unknown".into(),
            };
            BackgroundTask {
                kind: Some(if matches!(t.kind.as_deref(), Some("agent" | "shell")) {
                    t.kind.clone().unwrap_or_default()
                } else {
                    "other".into()
                }),
                description: Some(activity_clean(t.description.as_deref(), 1024, true)),
                summary,
                status: Some(if restoring && status == "running" { "unknown".into() } else { status }),
                ended_at: t.ended_at.clone().filter(|e| time::parse(Some(e)).is_some()),
                tool_use_id: t.tool_use_id.clone().filter(|i| wire::identifier(i)),
                ..t.clone()
            }
        })
        .collect();
    let tasks: Vec<BackgroundTask> = tasks.iter().skip(tasks.len().saturating_sub(32)).cloned().collect();
    (!tasks.is_empty()).then_some(BackgroundWork { tasks: Some(tasks), turn_ended: value.turn_ended || restoring })
}

const SHELL_STATES: [&str; 5] = ["running", "completed", "failed", "stopped", "interrupted"];

/// `ShellBlockRunSupport.IsKey`: `<entryId>#<n>`.
fn is_shell_key(key: Option<&str>) -> bool {
    let Some(key) = key else { return false };
    let Some(at) = key.rfind('#').filter(|at| *at > 0) else { return false };
    let index = &key[at + 1..];
    wire::identifier(&key[..at]) && (1..=4).contains(&index.len()) && index.bytes().all(|b| b.is_ascii_digit())
}

/// `ShellBlockRunSupport.Tail`: the end that fits 16 KB of UTF-8.
pub fn shell_tail(text: &str) -> String {
    if wire::utf16_len(text) * 3 <= 16_384 || text.len() <= 16_384 {
        return text.to_string();
    }
    let mut bytes = 0;
    let mut start = text.len();
    for (at, c) in text.char_indices().rev() {
        if bytes + c.len_utf8() > 16_384 {
            break;
        }
        bytes += c.len_utf8();
        start = at;
    }
    text[start..].to_string()
}

/// `ShellBlockRunSupport.Normalized`.
pub fn shell_block_runs(runs: Option<&Vec<ShellBlockRun>>, restoring: bool) -> Option<Vec<ShellBlockRun>> {
    let runs = runs.filter(|r| !r.is_empty())?;
    let mut kept: Vec<ShellBlockRun> = vec![];
    for run in runs {
        let command_ok = run.command.as_deref().is_some_and(|c| !c.trim().is_empty() && !c.contains('\0') && c.len() <= 65_536);
        if !is_shell_key(run.key.as_deref())
            || !command_ok
            || !run.state.as_deref().is_some_and(|s| SHELL_STATES.contains(&s))
            || run.started_at.as_deref().is_none_or(str::is_empty)
        {
            continue;
        }
        let state = if restoring && run.state.as_deref() == Some("running") {
            "interrupted".to_string()
        } else {
            run.state.clone().unwrap_or_default()
        };
        let output = run.output.as_deref().map(shell_tail).unwrap_or_default();
        let ended = run.ended_at.clone().filter(|e| wire::utf16_len(e) <= 64);
        let value = ShellBlockRun { state: Some(state), output: Some(output), ended_at: ended, ..run.clone() };
        if let Some(at) = kept.iter().position(|r| r.key == value.key) {
            kept.remove(at);
        }
        kept.push(value);
    }
    if kept.len() > 64 {
        kept.drain(..kept.len() - 64);
    }
    (!kept.is_empty()).then_some(kept)
}

// ── the rest of the state ───────────────────────────────────────────────────────────────────────────────────────────────

/// `PhaseModelPreferences.Normalize`.
pub fn phase_models(value: Option<&PhaseModelsSnapshot>) -> Option<PhaseModelsSnapshot> {
    let v = value?;
    let model = |name: &Option<String>| Some(if is_model(name.as_deref()) { name.clone().unwrap_or_default() } else { "default".into() });
    let effort = |e: &Option<String>| e.clone().filter(|e| EFFORTS.contains(&e.as_str()));
    let codex_effort = |e: &Option<String>| e.clone().filter(|e| wire::CODEX_EFFORTS.contains(&e.as_str()));
    Some(PhaseModelsSnapshot {
        claude_main: model(&v.claude_main),
        claude_opus_alias: model(&v.claude_opus_alias),
        claude_sonnet_alias: model(&v.claude_sonnet_alias),
        claude_haiku_alias: model(&v.claude_haiku_alias),
        claude_subagent_default: model(&v.claude_subagent_default),
        codex_review_model: model(&v.codex_review_model),
        codex_subagent_default: model(&v.codex_subagent_default),
        codex_plan_mode_reasoning_effort: Some(codex_effort(&v.codex_plan_mode_reasoning_effort).unwrap_or_else(|| "default".into())),
        claude_main_effort: effort(&v.claude_main_effort),
        codex_main_effort: codex_effort(&v.codex_main_effort),
        codex_subagent_effort: codex_effort(&v.codex_subagent_effort),
    })
}

/// `MobileRelayHost.NormalizeRelay`: `ws(s)://host[:port]`, or null for anything `Uri` would not take as one (the parts .NET's
/// `Uri` checks that matter for a relay address: scheme, host, user info, fragment, port). Plain `ws://` (or `http://`) only on this
/// computer itself (loopback: a relay run for a check or by hand); anywhere else the relay must be `wss://`, so its TLS hides the host
/// token from the network.
pub fn normalize_relay(value: &str) -> Option<String> {
    if value.trim().is_empty() || wire::utf16_len(value) > 256 || value.chars().any(char::is_whitespace) {
        return None;
    }
    let input = if value.contains("://") { value.to_string() } else { format!("wss://{value}") };
    let (scheme, rest) = input.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    let default_port = match scheme.as_str() {
        "ws" | "http" => 80,
        "wss" | "https" => 443,
        _ => return None,
    };
    if rest.contains('#') {
        return None;
    }
    let authority = rest.split(['/', '?']).next().unwrap_or("");
    if authority.contains('@') || authority.is_empty() {
        return None;
    }
    let (host, port) = if let Some(bracketed) = authority.strip_prefix('[') {
        let (inside, after) = bracketed.split_once(']')?;
        (format!("[{}]", inside.to_ascii_lowercase()), after.strip_prefix(':'))
    } else {
        match authority.rsplit_once(':') {
            Some((h, p)) => (h.to_ascii_lowercase(), Some(p)),
            None => (authority.to_ascii_lowercase(), None),
        }
    };
    if host.is_empty() || !host.is_ascii() {
        return None;
    }
    let port: u32 = match port {
        None => default_port,
        Some(p) if !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) => p.parse().ok().filter(|p| *p <= 65535)?,
        Some(_) => return None,
    };
    let secure = matches!(scheme.as_str(), "https" | "wss");
    if !secure && !loopback_host(&host) {
        return None;
    }
    let (scheme, default) = if secure { ("wss", 443) } else { ("ws", 80) };
    Some(if port == default { format!("{scheme}://{host}") } else { format!("{scheme}://{host}:{port}") })
}

/// `localhost`, an IPv4 address in 127.0.0.0/8 or `[::1]` (the host as [`normalize_relay`] lowers it).
fn loopback_host(host: &str) -> bool {
    if host == "localhost" || host == "[::1]" {
        return true;
    }
    host.parse::<std::net::Ipv4Addr>().is_ok_and(|address| address.is_loopback())
}

/// `MobileRemoteSettings.Normalized`.
pub fn mobile_remote(value: Option<&MobileRemoteSettings>) -> MobileRemoteSettings {
    let value = value.cloned().unwrap_or_default();
    let port = if (1024..=65535).contains(&value.direct_port) { value.direct_port } else { MOBILE_DIRECT_PORT };
    let relay = value.relay_url.as_deref().unwrap_or("").trim().to_string();
    if relay.is_empty() {
        return MobileRemoteSettings { relay_url: Some(String::new()), direct_port: port, ..value };
    }
    match normalize_relay(&relay) {
        Some(valid) => MobileRemoteSettings { relay_url: Some(valid), direct_port: port, ..value },
        None => MobileRemoteSettings { enabled: false, relay_url: Some(String::new()), direct_port: port, ..value },
    }
}

/// `ReferencePreview.BubbleSize`.
pub fn bubble_size(width: Option<f64>, height: Option<f64>) -> (Option<f64>, Option<f64>) {
    (width.filter(|w| w.is_finite() && *w > 0.0).map(|w| w.max(300.0)), height.filter(|h| h.is_finite() && *h > 0.0).map(|h| h.max(200.0)))
}

/// C# `DesignMetrics.Layout`.
pub const SIDEBAR_MIN: f64 = 210.0;
pub const SIDEBAR_DEFAULT: f64 = 252.0;
pub const SIDEBAR_MAX: f64 = 360.0;
const LAYOUTS: [&str; 5] = ["grid", "columns", "focus", "tabs", "custom"];
const SETTINGS_PANES: [&str; 10] = ["general", "models", "styles", "tools", "cli", "mobile", "remote", "companion", "about", "labs"];
/// `TranscriptRetention.MaximumEntries`.
pub const MAXIMUM_ENTRIES: usize = 400;
/// The remote mirror's workspaces held at most (C# `RemoteProtocol.MaximumConnections * RemoteProtocol.MaximumSharedWorkspaces`).
pub const MAXIMUM_MIRROR_WORKSPACES: usize = 16 * 64;
/// The remote mirror's panes held at most (C# `RemoteProtocol.MaximumConnections * RemoteMirrorProtocol.MaximumSessions`).
pub const MAXIMUM_MIRROR_SESSIONS: usize = 16 * 128;

/// `FilePaneKind.IsFilePane`, `WorkMapPaneKind.IsWorkMap`, `AgentIOPaneKind.IsAgentIO`.
pub fn is_files(kind: &str) -> bool {
    kind == "files"
}
pub fn is_work_map(kind: &str) -> bool {
    kind == "workmap"
}
pub fn is_agent_io(kind: &str) -> bool {
    kind == "agent-terminal"
}

/// One normalize's running text budget (`textBudget`, 2 MiB of JSON).
struct Budget {
    text: i64,
}

impl Budget {
    /// `Bounded(text, limit)`: `Wire.Clean` within the limit and a sixth of what is left, charged its JSON size.
    fn bounded(&mut self, text: Option<&str>, limit: i64) -> String {
        let result = wire::clean(text.unwrap_or(""), limit.min((self.text / 6).max(0)) as usize);
        self.text -= escaped_len(&result) as i64;
        result
    }
}

fn normalize_log(log: &LogEntry, restoring: bool, budget: &mut Budget) -> LogEntry {
    let mut activity = log.activity.as_ref().and_then(|a| activity(a, restoring));
    if let Some(a) = activity.as_mut() {
        a.summary = budget.bounded(Some(&a.summary), 1000);
        a.output = a.output.as_deref().map(|o| budget.bounded(Some(o), 8192));
    }
    let limit = if log.kind() == "assistant" { MAXIMUM_MESSAGE_BYTES as i64 } else { 32768 };
    LogEntry {
        text: Some(budget.bounded(log.text.as_deref(), limit)),
        provider: log.provider.clone().filter(|p| PROVIDERS.contains(&p.as_str())),
        activity,
        images: if log.kind() == "image" { images(log.images.as_ref()) } else { None },
        ..log.clone()
    }
}

fn normalize_session(
    s: &RunSession,
    restoring: bool,
    remote_ids: &HashSet<String>,
    ssh_ids: &HashSet<String>,
    budget: &mut Budget,
) -> R<RunSession> {
    let ssh = ssh_ids.contains(s.workspace_id());
    let kind = s.kind();
    // A files pane runs nothing and keeps nothing but its title.
    if is_files(kind) || is_work_map(kind) {
        return Ok(RunSession {
            id: s.id.clone(),
            workspace_id: s.workspace_id.clone(),
            kind: s.kind.clone(),
            title: Some(clamp_title(s.title.as_deref())),
            ..RunSession::default()
        });
    }
    let provider = if PROVIDERS.contains(&s.provider()) { s.provider().to_string() } else { "claude".into() };
    let logs: Vec<&LogEntry> =
        s.logs().iter().filter(|l| is_identifier(l.id.as_deref()) && crate::model::STORED_KINDS.contains(&l.kind())).collect();
    let logs: Vec<LogEntry> = logs
        .iter()
        .skip(logs.len().saturating_sub(MAXIMUM_ENTRIES))
        .map(|l| normalize_log(l, restoring, budget))
        .filter(|l| !l.text().is_empty())
        .collect();
    let mut timing =
        if kind == "shell" { None } else { s.run_timing.filter(AgentRunTiming::is_valid).or_else(|| AgentRunTiming::infer(&logs)) };
    if let Some(t) = timing {
        timing = Some(if restoring {
            t.interrupt()
        } else if s.status() == "running" {
            t.observe(None)
        } else {
            t
        });
    }
    let usage = if kind == "claude" && s.session_usage.as_ref().is_some_and(|u| u.provider == provider) {
        s.session_usage.as_ref().and_then(session_usage)
    } else {
        None
    };
    let view_mode = (kind == "claude" && graph::GRAPH_PROVIDERS.contains(&provider.as_str())).then(|| "mighty".to_string());
    let mut graph_budget = LIVE_HISTORY_LIMIT;
    let graph_runs = match &s.graph_runs {
        Some(runs) if !runs.is_empty() => Some(graph_runs(runs, restoring, &mut graph_budget, None)?).filter(|r| !r.is_empty()),
        _ => None,
    };
    let sizes =
        if s.graph_sizes_layout.is_none() { splitting_execution(s.graph_block_sizes.as_ref()) } else { s.graph_block_sizes.clone() };
    let plan_mode = kind == "claude" && provider == "claude";
    let shell = kind == "shell";
    let normalized = RunSession {
        title: Some(clamp_title(s.title.as_deref())),
        draft: Some(budget.bounded(s.draft.as_deref(), 100_000)),
        model: Some(if is_model(s.model.as_deref()) { s.model().to_string() } else { "default".into() }),
        settings: Some(settings(&provider, s.settings.as_ref())),
        resume_id: s.resume_id.clone().filter(|r| wire::session_identifier(r)),
        status: Some(
            match (restoring, s.status()) {
                (true, "running") => {
                    if shell {
                        "idle"
                    } else {
                        "stopped"
                    }
                }
                (_, status @ ("idle" | "running" | "completed" | "error" | "stopped")) => status,
                _ => "idle",
            }
            .into(),
        ),
        logs: Some(logs),
        run_timing: timing,
        session_usage: usage,
        current_activity: if restoring { None } else { s.current_activity.as_ref().and_then(|a| activity(a, false)) },
        tool_progress: if restoring || s.status() != "running" { IndexMap::new() } else { s.tool_progress.clone() },
        agent_view_mode: view_mode,
        graph_view_mode: if shell { None } else { crate::model::graph_view_mode(s.graph_view_mode.as_deref()) },
        graph_result_size: if shell { None } else { s.graph_result_size.as_ref().and_then(GraphBlockSize::normalized) },
        graph_plan_size: if shell { None } else { s.graph_plan_size.as_ref().and_then(GraphBlockSize::normalized) },
        graph_sizes_layout: Some(graph::SPLIT_LAYOUT),
        graph_block_sizes: if shell {
            None
        } else if s.body_on_disk {
            cold_block_sizes(sizes.as_ref(), &s.kept_run_ids())
        } else {
            block_sizes(sizes.as_ref(), graph_runs.as_deref().unwrap_or(&[]))
        },
        graph_runs,
        title_mode: title_mode(s.title_mode.as_deref()),
        plan_history: if plan_mode { plan_history(s.plan_history.as_ref()) } else { None },
        todo_progress: if plan_mode || kind == "claude" && provider == "codex" { todo_progress(s.todo_progress.as_ref()) } else { None },
        background_work: if plan_mode { background_work(s.background_work.as_ref(), restoring || s.status() != "running") } else { None },
        parent_session_id: s.parent_session_id.clone().filter(|p| kind == "claude" && wire::identifier(p) && Some(p) != s.id.as_ref()),
        // A terminal pane keeps its folder too: "open a terminal in this worktree" (PaneWorktree.cs).
        working_folder: s
            .working_folder
            .clone()
            .filter(|_| matches!(kind, "claude" | "shell") && is_working_folder_on(s.working_folder.as_deref(), ssh)),
        // A pane worktree belongs to a top-level agent pane that works in its folder; never a child's, never a remote workspace's.
        pane_worktree: s
            .pane_worktree
            .as_ref()
            .filter(|_| {
                kind == "claude"
                    && !remote_ids.contains(s.workspace_id())
                    && s.parent_session_id.is_none()
                    && is_working_folder_on(s.working_folder.as_deref(), ssh)
            })
            .and_then(|pane| pane_worktree_on(pane, s.id(), restoring, ssh)),
        ask_target: if plan_mode && !remote_ids.contains(s.workspace_id()) { s.ask_target.clone() } else { None },
        linked_task: if kind == "claude" { linked_task(s.linked_task.as_ref()) } else { None },
        forked_from: if kind == "claude" { forked_from(s.forked_from.as_ref(), s.id()) } else { None },
        continued_from: if kind == "claude" { continued_from(s.continued_from.as_ref(), s.id()) } else { None },
        continued_to: if kind == "claude" { continued_to(s.continued_to.as_ref(), s.id()) } else { None },
        bot: if kind == "claude" && s.parent_session_id.is_none() && !remote_ids.contains(s.workspace_id()) {
            bot(s.bot.as_ref())
        } else {
            None
        },
        opinions: if kind == "claude" { opinions(s.opinions.as_ref(), restoring) } else { None },
        compare_runs: if kind == "claude" { compare_runs(s.compare_runs.as_ref(), restoring) } else { None },
        compare_member: if kind == "claude" {
            compare_member(s.compare_member.as_ref(), s.parent_session_id.as_deref(), s.pane_worktree.is_some())
        } else {
            None
        },
        shell_block_runs: if kind == "claude" { shell_block_runs(s.shell_block_runs.as_ref(), restoring) } else { None },
        provider: Some(provider),
        ..s.clone()
    };
    Ok(if restoring { restored_title(normalized) } else { normalized })
}

/// The text budget each pane's normalize gets (`textBudget`, 2 MiB of JSON). It was one budget shared by every pane of this PC; with
/// the split state each pane is normalized, written and read on its own, so none depends on another's size.
pub const PANE_TEXT_BUDGET: i64 = 2 * 1024 * 1024;

/// What a save keeps between its normalizes: each pane's last normalized result, taken again while the pane is the same object
/// (`Arc`) and the remote workspaces are the same. A running pane is normalized every time (its timing is observed then).
#[derive(Debug, Default)]
pub struct PaneCache {
    panes: HashMap<String, (Arc<RunSession>, Arc<RunSession>)>,
    remote_ids: HashSet<String>,
    ssh_ids: HashSet<String>,
}

impl PaneCache {
    fn take(&self, pane: &Arc<RunSession>) -> Option<Arc<RunSession>> {
        let (input, output) = self.panes.get(pane.id())?;
        (Arc::ptr_eq(input, pane) && (pane.status() != "running" || pane.started_at().is_some())).then(|| output.clone())
    }

    pub fn remove(&mut self, id: &str) {
        self.panes.remove(id);
    }
}

/// One pane normalized as a load normalizes it (`restoring`), with a budget of its own: a pane whose body is read after the state
/// loaded. `remote` says its workspace is another computer's.
pub fn restored_pane(pane: &RunSession, remote: bool) -> R<RunSession> {
    restored_pane_in(pane, remote, false)
}

/// [`restored_pane`] of a pane whose workspace is an SSH workspace when `ssh` (MC-47: its folders are the machine's).
pub fn restored_pane_in(pane: &RunSession, remote: bool, ssh: bool) -> R<RunSession> {
    let remote_ids: HashSet<String> = if remote { [pane.workspace_id().to_string()].into() } else { HashSet::new() };
    let ssh_ids: HashSet<String> = if ssh { [pane.workspace_id().to_string()].into() } else { HashSet::new() };
    normalize_session(pane, true, &remote_ids, &ssh_ids, &mut Budget { text: PANE_TEXT_BUDGET })
}

/// C# `StateStore.Normalize(value, restoring)`.
pub fn normalize(value: &AppSnapshot, restoring: bool) -> R<AppSnapshot> {
    normalize_with(value, restoring, None)
}

/// [`normalize`], each unchanged pane taken from `cache` (a save's), which then holds this normalize's panes.
pub fn normalize_with(value: &AppSnapshot, restoring: bool, mut cache: Option<&mut PaneCache>) -> R<AppSnapshot> {
    if value.version != 1 {
        return Ok(AppSnapshot::default());
    }
    let phase = phase_models(value.phase_models.as_ref());
    let mut seen = HashSet::new();
    // The remote mirror's workspaces (W9-J) are held beside this PC's 64, as many as its connections may share (16 × 64).
    let (mut own_workspaces, mut mirror_workspaces) = (0usize, 0usize);
    let workspaces: Vec<Workspace> = value
        .workspaces()
        .iter()
        .filter(|w| valid_workspace(w))
        .filter(|w| seen.insert(w.id().to_string()))
        .filter(|w| {
            if w.remote.as_ref().is_some_and(|r| r.mirror) {
                mirror_workspaces += 1;
                mirror_workspaces <= MAXIMUM_MIRROR_WORKSPACES
            } else {
                own_workspaces += 1;
                own_workspaces <= 64
            }
        })
        .map(|w| Workspace {
            name: Some(wire::clean(w.name.as_deref().unwrap_or(""), 120)),
            remote: w.remote.as_ref().map(|r| crate::model::RemoteWorkspaceReference {
                host_name: Some(wire::clean(r.host_name.as_deref().unwrap_or(""), 120)),
                ..r.clone()
            }),
            ssh: w.ssh.as_ref().map(|r| crate::model::SshWorkspaceRef { host: wire::clean(&r.host, 120), ..r.clone() }),
            ..w.clone()
        })
        .map(|w| workspace_worktree_settings(w, restoring))
        .collect();
    let ids: HashSet<String> = workspaces.iter().map(|w| w.id().to_string()).collect();
    let remote_ids: HashSet<String> = workspaces.iter().filter(|w| w.remote.is_some()).map(|w| w.id().to_string()).collect();
    let ssh_ids: HashSet<String> = workspaces.iter().filter(|w| w.ssh.is_some()).map(|w| w.id().to_string()).collect();
    let all = value.sessions();
    let mut seen = HashSet::new();
    let mut listed: Vec<&Arc<RunSession>> = vec![];
    for s in all {
        let kind = s.kind();
        let keep = is_identifier(s.id.as_deref())
            && ids.contains(s.workspace_id())
            && s.workspace_id.is_some()
            // 0.5 has no browser pane: one an older version saved (C# and the Mac restored them) is left out here, and the layout
            // normalize below drops its tab like any other pane that is gone.
            && (matches!(kind, "claude" | "shell")
                || !restoring && is_files(kind) && s.id() == format!("files:{}", s.workspace_id())
                || !restoring && is_work_map(kind) && s.id() == format!("workmap:{}", s.workspace_id())
                || !restoring
                    && is_agent_io(kind)
                    && s.owner_session_id.as_deref().is_some_and(|owner| {
                        s.id() == format!("{kind}:{owner}")
                            && all
                                .iter()
                                .any(|p| p.id.as_deref() == Some(owner) && p.kind() == "claude" && p.workspace_id == s.workspace_id)
                    }));
        if !keep || !seen.insert(s.id().to_string()) {
            continue;
        }
        listed.push(s);
    }
    // This PC's 128 panes take the text budget first; the remote mirror's panes (the host's, bounded there) are held beside them with a
    // budget of their own, so a connected host's transcripts never cut this PC's. Only a mirror pane of a mirror workspace is one.
    let mirror_ids: HashSet<&str> = workspaces.iter().filter(|w| w.remote.as_ref().is_some_and(|r| r.mirror)).map(|w| w.id()).collect();
    let mut normalized: HashMap<String, Arc<RunSession>> = HashMap::new();
    if let Some(cache) = cache.as_deref_mut()
        && (cache.remote_ids != remote_ids || cache.ssh_ids != ssh_ids)
    {
        cache.panes.clear();
        cache.remote_ids = remote_ids.clone();
        cache.ssh_ids = ssh_ids.clone();
    }
    let mut kept: HashMap<String, (Arc<RunSession>, Arc<RunSession>)> = HashMap::new();
    for s in listed.iter().filter(|s| s.mirror.is_none() && !mirror_ids.contains(s.workspace_id())).take(layout::MAXIMUM_SESSIONS) {
        let pane = match cache.as_deref().filter(|_| !restoring).and_then(|c| c.take(s)) {
            Some(pane) => pane,
            None => Arc::new(normalize_session(s, restoring, &remote_ids, &ssh_ids, &mut Budget { text: PANE_TEXT_BUDGET })?),
        };
        kept.insert(s.id().to_string(), ((*s).clone(), pane.clone()));
        normalized.insert(s.id().to_string(), pane);
    }
    if let Some(cache) = cache {
        cache.panes = kept;
    }
    let mut mirror_budget = Budget { text: 16 * 1024 * 1024 };
    for s in listed
        .iter()
        .filter(|s| s.mirror.is_some() && mirror_ids.contains(s.workspace_id()) && s.kind() == "claude")
        .take(MAXIMUM_MIRROR_SESSIONS)
    {
        normalized.insert(s.id().to_string(), Arc::new(normalize_session(s, restoring, &remote_ids, &ssh_ids, &mut mirror_budget)?));
    }
    let mut sessions: Vec<Arc<RunSession>> = listed.iter().filter_map(|s| normalized.remove(s.id())).collect();
    unique_bots(&mut sessions);
    let workspace_id = match &value.active_workspace_id {
        Some(id) if ids.contains(id) => Some(id.clone()),
        _ => workspaces.first().map(|w| w.id().to_string()),
    };
    let expanded = value.expanded_workspace_ids.as_ref().map(|list| {
        let mut kept: Vec<String> = list.iter().filter(|id| ids.contains(*id)).cloned().collect();
        kept.sort_by(|a, b| ordinal(a, b));
        kept.dedup();
        kept
    });
    let in_active = |s: &&Arc<RunSession>| s.workspace_id.is_some() && s.workspace_id == workspace_id;
    let active_session_id = sessions
        .iter()
        .filter(in_active)
        .find(|s| s.id.is_some() && s.id == value.active_session_id)
        .or_else(|| sessions.iter().find(in_active))
        .map(|s| s.id().to_string());
    let saved_selection = |key: &str| value.pane_layout_active_session_ids.as_ref().and_then(|m| m.get(key)).cloned().flatten();
    let pane_ids = |workspace: &str| -> Vec<String> {
        sessions.iter().filter(|s| s.workspace_id() == workspace).map(|s| s.id().to_string()).collect()
    };
    let layouts = value.pane_layouts.as_ref().map(|saved| {
        let mut kept = IndexMap::new();
        for (key, node) in saved.iter().filter(|(key, _)| ids.contains(*key)) {
            let active = if Some(key) == workspace_id.as_ref() { active_session_id.clone() } else { saved_selection(key) };
            if let Some(node) = layout::normalize(node.as_ref(), &pane_ids(key), active.as_deref()) {
                kept.insert(key.clone(), Some(node));
            }
        }
        kept
    });
    fn selected(node: Option<&PaneLayoutNode>) -> Option<String> {
        let node = node?;
        if node.kind() == "tabs" {
            return node.selected_session_id.clone().or_else(|| node.session_ids.as_ref().and_then(|ids| ids.first().cloned().flatten()));
        }
        node.children.iter().flatten().find_map(|c| selected(c.as_ref()))
    }
    let mut modes = IndexMap::new();
    let mut selections = IndexMap::new();
    for workspace in &workspaces {
        let id = workspace.id();
        let root = layouts.as_ref().and_then(|l| l.get(id)).and_then(Option::as_ref);
        let saved_mode = value.pane_layout_modes.as_ref().and_then(|m| m.get(id)).cloned().flatten();
        let mode = match saved_mode {
            Some(mode) if LAYOUTS.contains(&mode.as_str()) => mode,
            _ if value.pane_layout_modes.is_none()
                && value.layout() == "focus"
                && value.layout.is_some()
                && Some(id) == workspace_id.as_deref() =>
            {
                "focus".into()
            }
            _ => match root {
                Some(root) => if root.kind() == "tabs" { "tabs" } else { "custom" }.into(),
                None if matches!(value.layout.as_deref(), Some("grid" | "columns" | "tabs")) => value.layout().to_string(),
                None => "grid".into(),
            },
        };
        modes.insert(id.to_string(), Some(mode));
        let panes = pane_ids(id);
        let preferred = if Some(id) == workspace_id.as_deref() { active_session_id.clone() } else { saved_selection(id) };
        let chosen = preferred.filter(|p| panes.contains(p)).or_else(|| selected(root)).or_else(|| panes.first().cloned());
        if let Some(chosen) = chosen {
            selections.insert(id.to_string(), Some(chosen));
        }
    }
    let trusted: Option<IndexMap<String, Option<String>>> = value.trusted_status_lines.as_ref().map(|lines| {
        lines
            .iter()
            .filter(|(k, v)| wire::identifier(k) && v.as_deref().is_some_and(|v| (1..=64).contains(&wire::utf16_len(v))))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    });
    let usage_limit_agents = value.usage_limit_agents.as_ref().map(|items| {
        let mut seen = HashSet::new();
        items.iter().filter(|id| crate::model::USAGE_LIMIT_PROVIDERS.contains(&id.as_str()) && seen.insert(id.as_str())).cloned().collect()
    });
    let (bubble_width, bubble_height) = bubble_size(value.reference_bubble_width, value.reference_bubble_height);
    Ok(AppSnapshot {
        phase_models: phase,
        workspaces: Some(workspaces),
        sessions: Some(sessions),
        active_workspace_id: workspace_id,
        active_session_id,
        expanded_workspace_ids: expanded,
        pane_layouts: layouts,
        pane_layout_modes: Some(modes),
        pane_layout_active_session_ids: Some(selections),
        layout: Some(if value.layout.as_deref().is_some_and(|l| LAYOUTS.contains(&l)) {
            value.layout().to_string()
        } else {
            "grid".into()
        }),
        theme: Some(if value.theme.as_deref() == Some("light") { "light" } else { "dark" }.into()),
        sidebar_width: if value.sidebar_width.is_finite() { value.sidebar_width.clamp(SIDEBAR_MIN, SIDEBAR_MAX) } else { SIDEBAR_DEFAULT },
        reference_bubble_width: bubble_width,
        reference_bubble_height: bubble_height,
        usage_limit_agents,
        trusted_status_lines: trusted.filter(|t| !t.is_empty()),
        language_preference: Some(match value.language_preference.as_deref() {
            Some(l) if locale::LANGUAGES.contains(&l) => l.to_string(),
            _ => "system".into(),
        }),
        mobile_remote: Some(mobile_remote(value.mobile_remote.as_ref())),
        settings_pane: Some(match value.settings_pane.as_deref() {
            Some(p) if SETTINGS_PANES.contains(&p) => p.to_string(),
            _ => "general".into(),
        }),
        ..value.clone()
    })
}

/// `AntigravityModels`, the slugs of `ProviderCatalog.Fallback("gemini")` after its default.
const ANTIGRAVITY_MODELS: [&str; 13] = [
    "gemini-4-argon-medium",
    "gemini-4-argon-high",
    "gemini-4-argon-low",
    "gemini-3.8-flash-high",
    "gemini-3.8-flash-medium",
    "gemini-3.8-flash-low",
    "claude-opus-5-5-low",
    "claude-opus-5-5-medium",
    "claude-opus-5-5-high",
    "claude-sonnet-5-5-low",
    "claude-sonnet-5-5-medium",
    "claude-sonnet-5-5-high",
    "gpt-oss-120b-medium",
];

/// C# `AntigravityMigration.Migrated`: a `gemini` pane as agy can run it, with a note in its log for each change.
pub fn antigravity_migrated(session: &RunSession, locale: &Locale) -> RunSession {
    if session.kind() != "claude" || session.provider() != "gemini" {
        return session.clone();
    }
    let mut value = session.clone();
    let mut logs = session.logs().to_vec();
    let model = value.model.clone();
    if !(model.as_deref() == Some("default") || model.as_deref().is_some_and(|m| ANTIGRAVITY_MODELS.contains(&m))) {
        let shown = activity_clean(model.as_deref(), 200, true);
        logs.push(LogEntry::new(
            new_id(),
            "system",
            locale.get_with("run.notice.antigravityModelReset", &[("model", &shown)]),
            time::now_o(),
            None,
        ));
        value.model = Some("default".into());
    }
    if value.resume_id.is_some() {
        logs.push(LogEntry::new(new_id(), "system", locale.get("run.notice.antigravityConversationCleared"), time::now_o(), None));
        value.resume_id = None;
    }
    value.logs = Some(logs);
    value
}

/// C# `FilePaneKind.Stored`: what is written to disk, without files, work map and agent IO panes.
pub fn stored(snapshot: &AppSnapshot) -> AppSnapshot {
    let files: HashSet<String> = snapshot
        .sessions()
        .iter()
        .filter(|s| is_files(s.kind()) || is_work_map(s.kind()) || is_agent_io(s.kind()))
        .map(|s| s.id().to_string())
        .collect();
    if files.is_empty() {
        return snapshot.clone();
    }
    let sessions: Vec<Arc<RunSession>> = snapshot.sessions().iter().filter(|s| !files.contains(s.id())).cloned().collect();
    let layouts = snapshot.pane_layouts.as_ref().map(|saved| {
        let mut kept = IndexMap::new();
        for (workspace, node) in saved {
            let panes: Vec<String> = sessions.iter().filter(|s| s.workspace_id() == workspace).map(|s| s.id().to_string()).collect();
            if let Some(node) = layout::normalize(node.as_ref(), &panes, None) {
                kept.insert(workspace.clone(), Some(node));
            }
        }
        kept
    });
    AppSnapshot {
        active_session_id: snapshot.active_session_id.clone().filter(|id| !files.contains(id)),
        pane_layout_active_session_ids: snapshot.pane_layout_active_session_ids.as_ref().map(|m| {
            m.iter().filter(|(_, v)| v.as_deref().is_none_or(|v| !files.contains(v))).map(|(k, v)| (k.clone(), v.clone())).collect()
        }),
        sessions: Some(sessions),
        pane_layouts: layouts,
        ..snapshot.clone()
    }
}

/// A run's checkpoints as kept: real trees only (hex object names), the latest [`crate::graph::MAXIMUM_CHECKPOINTS`] with the first (the
/// request's start) always among them, at most [`crate::graph::MAXIMUM_CHECKPOINT_FILES`] files each (the rest counted), texts and paths cut
/// short.
pub fn checkpoints(saved: &[crate::graph::RunCheckpoint]) -> Option<Vec<crate::graph::RunCheckpoint>> {
    let object = |name: &str| matches!(name.len(), 40 | 64) && name.bytes().all(|b| b.is_ascii_hexdigit());
    let short = |text: &str, limit: usize| if wire::utf16_len(text) > limit { utf16_prefix(text, limit) } else { text.to_string() };
    let mut kept: Vec<crate::graph::RunCheckpoint> = saved
        .iter()
        .filter(|c| object(&c.tree) && c.base.as_deref().is_none_or(object))
        .map(|c| {
            let listed = c.files.len().min(crate::graph::MAXIMUM_CHECKPOINT_FILES);
            let more = c.more.unwrap_or(0).max(0) + (c.files.len() - listed) as i64;
            crate::graph::RunCheckpoint {
                kind: match c.kind.as_str() {
                    k @ ("start" | "step" | "turn" | "end") => k.to_string(),
                    _ => "turn".into(),
                },
                at: c.at.clone().filter(|t| time::parse(Some(t)).is_some()),
                label: c.label.as_deref().map(|l| short(l, 1_024)),
                step_key: c.step_key.as_deref().map(|k| short(k, 1_100)),
                tree: c.tree.clone(),
                base: c.base.clone(),
                files: c.files[..listed]
                    .iter()
                    .map(|f| crate::graph::CheckpointFile {
                        path: short(&f.path, 4_096),
                        old_path: f.old_path.as_deref().map(|p| short(p, 4_096)),
                        status: match f.status.as_str() {
                            s @ ("A" | "M" | "D" | "R" | "T") => s.to_string(),
                            _ => "M".into(),
                        },
                        added: f.added.filter(|n| *n >= 0),
                        removed: f.removed.filter(|n| *n >= 0),
                    })
                    .collect(),
                more: (more > 0).then_some(more),
            }
        })
        .collect();
    if kept.len() > crate::graph::MAXIMUM_CHECKPOINTS {
        let first = kept.remove(0);
        let skip = kept.len() + 1 - crate::graph::MAXIMUM_CHECKPOINTS;
        kept = std::iter::once(first).chain(kept.into_iter().skip(skip)).collect();
    }
    (!kept.is_empty()).then_some(kept)
}

#[cfg(test)]
mod tests {

    /// MC-31: a pane on an issue keeps its record when its branch is the one its id names, and only that one.
    #[test]
    fn a_pane_worktree_on_an_issue_branch_is_kept_only_for_its_own_id() {
        let folder = if windows_paths() { "C:\\w\\lin-ENG-1-fix" } else { "/w/lin-ENG-1-fix" };
        let checkout = if windows_paths() { "C:\\repo" } else { "/repo" };
        let record = |branch: &str| crate::model::PaneWorktree {
            worktree_path: Some(folder.into()),
            checkout: Some(checkout.into()),
            branch: Some(branch.into()),
            base_branch: Some("main".into()),
            port: PANE_WORKTREE_LOWEST_PORT,
            ..crate::model::PaneWorktree::default()
        };
        assert!(pane_worktree(&record("lin/ENG-1-fix"), "lin-ENG-1-fix", false).is_some());
        assert!(pane_worktree(&record("mighty/lin-ENG-1-fix"), "lin-ENG-1-fix", false).is_some());
        assert!(pane_worktree(&record("lin/ENG-2-other"), "lin-ENG-1-fix", false).is_none());
        assert!(pane_worktree(&record("mw/ENG-1-fix"), "mw-ENG-1-fix", false).is_some());
        assert!(pane_worktree(&record("other/ENG-1-fix"), "other-ENG-1-fix", false).is_none());
        assert!(pane_worktree(&record("mighty/lin-ENG-1-fix"), "other", false).is_none());
    }

    /// MC-47: an SSH workspace's pane worktree is kept with the machine's POSIX paths whatever this computer is, and the workspace
    /// keeps its worktree settings; a POSIX path is never taken for a local pane's on Windows.
    #[test]
    fn an_ssh_workspaces_pane_worktree_keeps_its_machines_paths() {
        let record = crate::model::PaneWorktree {
            worktree_path: Some("/home/me/.mightycode/worktrees/p1".into()),
            checkout: Some("/srv/app".into()),
            branch: Some("mighty/p1".into()),
            base_branch: Some("main".into()),
            port: PANE_WORKTREE_LOWEST_PORT,
            working_folder: Some("/home/me/.mightycode/worktrees/p1/sub".into()),
            ..crate::model::PaneWorktree::default()
        };
        let kept = pane_worktree_on(&record, "p1", false, true).unwrap();
        assert_eq!(kept.working_folder.as_deref(), Some("/home/me/.mightycode/worktrees/p1/sub"));
        let outside = crate::model::PaneWorktree { working_folder: Some("/home/me/other".into()), ..record.clone() };
        assert_eq!(pane_worktree_on(&outside, "p1", false, true).unwrap().working_folder, None);
        assert!(
            pane_worktree_on(&crate::model::PaneWorktree { checkout: Some("~/app".into()), ..record.clone() }, "p1", false, true).is_none()
        );
        assert_eq!(pane_worktree(&record, "p1", false).is_some(), !windows_paths(), "a local pane reads paths with this computer's rules");
        assert!(is_working_folder_on(Some("/srv/app"), true) && !is_working_folder_on(Some("relative"), true));
        let ssh = crate::model::Workspace {
            id: Some("w".into()),
            ssh: Some(crate::model::SshWorkspaceRef { machine: "m".into(), dir: "/srv/app".into(), host: "box".into() }),
            pane_worktree_mode: Some(PANE_WORKTREE_EVERY.into()),
            kept_pane_worktrees: Some(vec![crate::model::KeptPaneWorktree {
                session_id: Some("p1".into()),
                worktree: Some(record.clone()),
                ..crate::model::KeptPaneWorktree::default()
            }]),
            ..crate::model::Workspace::default()
        };
        let normalized = workspace_worktree_settings(ssh, false);
        assert_eq!(normalized.pane_worktree_mode.as_deref(), Some(PANE_WORKTREE_EVERY));
        assert_eq!(normalized.kept_pane_worktrees.map(|k| k.len()), Some(1));
    }

    #[test]
    fn copy_paths_refuse_git_folder_aliases_and_shell_metacharacters() {
        for bad in [
            ".git/config",
            ".GIT/config",
            ".Git",
            ".git.",
            ".git ",
            "a/.git./b",
            "GIT~1/config",
            "git~12",
            "x&calc",
            "a|b",
            "a^b",
            "a<b",
            "a>b",
            "a%PATH%",
            "a!b",
            "a\"b",
            "a\nb",
        ] {
            assert_eq!(worktree_copy_paths([Some(bad)]), None, "{bad:?} must be refused");
        }
        assert_eq!(worktree_copy_paths([Some(".env"), Some("node_modules"), Some("gitignore.txt"), Some("git~x")]).unwrap().len(), 4);
    }

    fn todo(content: &str, status: &str) -> TodoItem {
        TodoItem { content: Some(content.into()), status: Some(status.into()), active_form: None, id: Some(content.into()) }
    }

    #[test]
    fn a_long_checklist_keeps_its_newest_steps() {
        // 120 tasks: the first 110 finished, the last 10 new. The 20 left out are the oldest finished ones.
        let items: Vec<TodoItem> = (0..120)
            .map(|i| {
                todo(
                    &format!("t{i}"),
                    if i < 110 {
                        "completed"
                    } else if i == 110 {
                        "in_progress"
                    } else {
                        "pending"
                    },
                )
            })
            .collect();
        let kept = newest_todos(items, 100);
        assert_eq!(kept.len(), 100);
        assert_eq!(kept.first().and_then(|t| t.content.as_deref()), Some("t20"));
        assert_eq!(kept.last().and_then(|t| t.content.as_deref()), Some("t119"));
        // An unfinished old task stays, ahead of the finished ones after it.
        let mut items: Vec<TodoItem> = (0..105).map(|i| todo(&format!("t{i}"), "completed")).collect();
        items[0] = todo("t0", "pending");
        let kept = newest_todos(items, 100);
        assert_eq!(kept.iter().map(|t| t.content.as_deref().unwrap_or("")).take(2).collect::<Vec<_>>(), ["t0", "t6"]);
        // Too many unfinished: the newest are kept.
        let items: Vec<TodoItem> = (0..103).map(|i| todo(&format!("t{i}"), "pending")).collect();
        assert_eq!(newest_todos(items, 100).first().and_then(|t| t.content.as_deref()), Some("t3"));
        // Through todo_progress, as the tracker and the state file both read it.
        let progress = TodoProgress {
            items: Some((0..130).map(|i| todo(&format!("s{i}"), if i < 125 { "completed" } else { "pending" })).collect()),
            run_id: None,
        };
        let items = todo_progress(Some(&progress)).and_then(|p| p.items).unwrap_or_default();
        assert_eq!(items.len(), 100);
        assert_eq!(items.last().and_then(|t| t.content.as_deref()), Some("s129"));
    }

    use super::*;
    use crate::json::{JsonOut, Wire};

    fn state(text: &str) -> AppSnapshot {
        AppSnapshot::read(&serde_json::from_str(text).unwrap()).unwrap()
    }

    fn root() -> &'static str {
        if cfg!(windows) { "C:\\\\work\\\\a" } else { "/work/a" }
    }

    #[test]
    fn restore_stops_running_panes_and_fills_defaults() {
        let s = state(&format!(
            r#"{{"version":1,"workspaces":[{{"id":"w1","name":"A","path":"{}"}}],"sessions":[
                {{"id":"s1","workspaceId":"w1","status":"running","titleMode":"fixed","title":"One"}},
                {{"id":"s2","workspaceId":"w1","kind":"shell","status":"running","title":"Two"}},
                {{"id":"s3","workspaceId":"gone","title":"Orphan"}}]}}"#,
            root()
        ));
        let page = normalize(&s, true).unwrap();
        assert_eq!(page.sessions().len(), 2);
        assert_eq!(page.sessions()[0].status(), "stopped");
        assert_eq!(page.sessions()[1].status(), "idle");
        assert_eq!(page.active_workspace_id.as_deref(), Some("w1"));
        assert_eq!(page.active_session_id.as_deref(), Some("s1"));
        assert_eq!(page.pane_layout_modes.as_ref().unwrap()["w1"].as_deref(), Some("grid"));
        assert_eq!(page.sidebar_width, 252.0);
    }

    /// MC-58: a bot is kept on a top-level agent pane with a valid handle, one pane per handle (the first in order), its
    /// instructions trimmed; it survives a write and a read; `@handle` finds its pane.
    #[test]
    fn a_bot_is_kept_valid_and_unique_and_found_by_its_handle() {
        let long = "x".repeat(crate::model::BOT_INSTRUCTIONS_LIMIT + 10);
        let s = state(&format!(
            r#"{{"version":1,"workspaces":[{{"id":"w1","name":"A","path":"{}"}}],"sessions":[
                {{"id":"s1","workspaceId":"w1","titleMode":"fixed","title":"One","bot":{{"handle":"reviewer","instructions":"  Review.  "}}}},
                {{"id":"s2","workspaceId":"w1","titleMode":"fixed","title":"Two","bot":{{"handle":"reviewer"}}}},
                {{"id":"s3","workspaceId":"w1","titleMode":"fixed","title":"Three","bot":{{"handle":"Bad Name"}}}},
                {{"id":"s4","workspaceId":"w1","kind":"shell","titleMode":"fixed","title":"Four","bot":{{"handle":"shell"}}}},
                {{"id":"s5","workspaceId":"w1","titleMode":"fixed","title":"Five","parentSessionId":"s1","bot":{{"handle":"child"}}}},
                {{"id":"s6","workspaceId":"w1","titleMode":"fixed","title":"Six","bot":{{"handle":"ci-fixer","instructions":"{long}"}}}}]}}"#,
            root()
        ));
        let page = normalize(&s, true).unwrap();
        let bot = |id: &str| page.session(id).and_then(|p| p.bot.clone());
        assert_eq!(
            bot("s1"),
            Some(crate::model::PaneBot { handle: "reviewer".into(), instructions: Some("Review.".into()), ..Default::default() })
        );
        assert_eq!(bot("s2"), None, "a handle already taken");
        assert_eq!(bot("s3"), None, "not a handle");
        assert_eq!(bot("s4"), None, "a terminal pane is no bot");
        assert_eq!(bot("s5"), None, "a delegated child is no bot");
        assert_eq!(bot("s6").and_then(|b| b.instructions).map(|t| t.len()), Some(crate::model::BOT_INSTRUCTIONS_LIMIT));
        assert_eq!(page.bot_pane("@Reviewer").map(|p| p.id()), Some("s1"));
        assert_eq!(page.pane_or_bot("@ci-fixer").map(|p| p.id()), Some("s6"));
        assert_eq!(page.pane_or_bot("s2").map(|p| p.id()), Some("s2"));
        assert!(page.bot_pane("@nobody").is_none());
        assert_eq!(page.bots().count(), 2);
        // MC-59: the app's naming pass gives the others names (MC-61: friendly ones in the app's language).
        let mut named = s.clone();
        name_bots(&mut named, |_| "ko");
        let named = normalize(&named, true).unwrap();
        let handle = |id: &str| named.session(id).and_then(|p| p.bot.clone()).map(|b| b.handle);
        let korean = crate::bot_names::names("ko");
        assert!(
            ["s2", "s3"].iter().all(|id| handle(id).is_some_and(|h| korean.contains(&h.as_str()))),
            "{:?}",
            (handle("s2"), handle("s3"))
        );
        assert_eq!(handle("s1").as_deref(), Some("reviewer"), "a name with instructions stays");
        assert_eq!((handle("s4"), handle("s5")), (None, None), "a terminal and a child are no bots");
        assert_eq!(named.bots().count(), 4);
        let again = AppSnapshot::read(&serde_json::from_str(&crate::json::Wire::to_json(&page)).unwrap()).unwrap();
        assert_eq!(again.session("s1").and_then(|p| p.bot.clone()), bot("s1"), "a write and a read keep it");
    }

    /// MC-58: a bot's name may be 한글 or any script, with capitals and `-`, `_`, `.` inside; it is kept composed and as written,
    /// compared without case, so `@Reviewer` and `@reviewer` are one bot and a 한글 name typed decomposed finds the composed one.
    #[test]
    fn a_bot_name_may_be_korean_or_any_script_and_is_compared_without_case() {
        use crate::model::PaneBot;
        for name in ["리뷰어", "코드_리뷰.v2", "Reviewer", "審查", "ci-fixer", "a"] {
            assert!(PaneBot::handle_of(name).is_some(), "{name}");
        }
        for name in ["", "@", "코드 리뷰", "-x", "_x", ".x", "a/b", "a@b", "a:b", "x\u{0}", &"가".repeat(33)] {
            assert!(PaneBot::handle_of(name).is_none(), "{name:?}");
        }
        let decomposed = "\u{1105}\u{1175}\u{1107}\u{1172}\u{110B}\u{1165}"; // 리뷰어, as macOS may hand it over
        assert_eq!(PaneBot::handle_of(decomposed).as_deref(), Some("리뷰어"));
        let s = state(&format!(
            r#"{{"version":1,"workspaces":[{{"id":"w1","name":"A","path":"{}"}}],"sessions":[
                {{"id":"s1","workspaceId":"w1","titleMode":"fixed","title":"One","bot":{{"handle":"리뷰어"}}}},
                {{"id":"s2","workspaceId":"w1","titleMode":"fixed","title":"Two","bot":{{"handle":"Reviewer"}}}},
                {{"id":"s3","workspaceId":"w1","titleMode":"fixed","title":"Three","bot":{{"handle":"reviewer"}}}}]}}"#,
            root()
        ));
        let page = normalize(&s, true).unwrap();
        assert_eq!(page.session("s2").and_then(|p| p.bot.clone()).map(|b| b.handle).as_deref(), Some("Reviewer"), "kept as written");
        assert!(page.session("s3").is_some_and(|p| p.bot.is_none()), "the same name without case is taken");
        assert_eq!(page.bot_pane("@리뷰어").map(|p| p.id()), Some("s1"));
        assert_eq!(page.bot_pane(&format!("@{decomposed}")).map(|p| p.id()), Some("s1"));
        assert_eq!(page.bot_pane("@REVIEWER").map(|p| p.id()), Some("s2"));
    }

    /// MC-59: a pane's bot name made from its title: letters and digits kept, the rest one `-`, cut to 32, numbered while taken.
    #[test]
    fn a_bot_name_is_made_from_the_title_and_numbered_while_taken() {
        let none = HashSet::new();
        assert_eq!(bot_name("Claude", &none), "Claude");
        assert_eq!(bot_name("코드 리뷰 (2)", &none), "코드-리뷰-2");
        assert_eq!(bot_name("  fix the build!! ", &none), "fix-the-build");
        assert_eq!(bot_name("…", &none), "bot");
        assert_eq!(bot_name(&"가".repeat(40), &none).chars().count(), 32);
        let taken: HashSet<String> = ["claude".to_string(), "claude-2".to_string()].into();
        assert_eq!(bot_name("Claude", &taken), "Claude-3");
        let long: HashSet<String> = [crate::model::PaneBot::key(&"a".repeat(32))].into();
        let numbered = bot_name(&"a".repeat(40), &long);
        assert!(numbered.ends_with("-2") && numbered.chars().count() == 32, "{numbered}");
    }

    /// MC-59: agent panes saved before bots get names from the naming pass (MC-61: friendly ones in the app's language, marked as the
    /// app's), kept once given; a terminal and a child do not; normalize alone names nothing (it saves what the C# app saves).
    #[test]
    fn every_top_level_agent_pane_becomes_a_bot_on_load() {
        let s = state(&format!(
            r#"{{"version":1,"workspaces":[{{"id":"w1","name":"A","path":"{}"}}],"sessions":[
                {{"id":"s1","workspaceId":"w1","titleMode":"fixed","title":"Claude"}},
                {{"id":"s2","workspaceId":"w1","titleMode":"fixed","title":"Claude"}},
                {{"id":"s3","workspaceId":"w1","kind":"shell","titleMode":"fixed","title":"Shell"}},
                {{"id":"s4","workspaceId":"w1","titleMode":"fixed","title":"Child","parentSessionId":"s1"}}]}}"#,
            root()
        ));
        assert_eq!(normalize(&s, true).unwrap().bots().count(), 0, "normalize names nothing");
        let mut s = s;
        name_bots(&mut s, |_| "en");
        let page = normalize(&s, true).unwrap();
        let name = |id: &str| page.session(id).and_then(|p| p.bot.clone()).map(|b| b.handle);
        let english = crate::bot_names::names("en");
        let (one, two) = (name("s1").unwrap(), name("s2").unwrap());
        assert!(english.contains(&one.as_str()) && english.contains(&two.as_str()) && one != two, "{one} {two}");
        assert_eq!(page.session("s1").and_then(|p| p.bot.clone()).and_then(|b| b.auto), Some(true));
        assert_eq!((name("s3"), name("s4")), (None, None));
        let mut renamed = page.clone();
        let pane = renamed.sessions_mut().iter_mut().find(|p| p.id() == "s1").unwrap();
        Arc::make_mut(pane).title = Some("Something else".into());
        name_bots(&mut renamed, |_| "ko");
        assert_eq!(
            normalize(&renamed, false).unwrap().session("s1").and_then(|p| p.bot.clone()).map(|b| b.handle),
            Some(one),
            "a name stays, whatever the title or the language"
        );
    }

    /// MC-425: a new pane's name keeps off the names the app's schedules and triggers call (a closed bot's jobs stay its own), and
    /// the app is asked for them only when a pane needs a name.
    #[test]
    fn a_new_name_keeps_off_the_names_jobs_call() {
        let s = state(&format!(
            r#"{{"version":1,"workspaces":[{{"id":"w1","name":"A","path":"{}"}}],"sessions":[
                {{"id":"s1","workspaceId":"w1","titleMode":"fixed","title":"Claude"}}]}}"#,
            root()
        ));
        let name = |s: &AppSnapshot| s.session("s1").and_then(|p| p.bot.clone()).map(|b| b.handle).unwrap();
        let mut free = s.clone();
        name_bots(&mut free, |_| "ko");
        let first = name(&free);
        let mut kept_off = s;
        name_bots_avoiding(&mut kept_off, |_| "ko", || HashSet::from([crate::model::PaneBot::key(&first)]));
        let other = name(&kept_off);
        assert_ne!(other, first, "the name a job calls is not given");
        assert!(crate::bot_names::names("ko").contains(&other.as_str()), "{other}");
        let mut named = kept_off.clone();
        name_bots_avoiding(&mut named, |_| "ko", || panic!("asked though no pane needs a name"));
        assert_eq!(name(&named), other, "a pane keeps the name it has");
    }

    /// MC-64: a bot's sleep and its own daily budget survive a write and a read; a budget of zero or less, and `asleep: false`, are
    /// not kept.
    #[test]
    fn a_bot_keeps_its_sleep_and_its_daily_budget() {
        let s = state(&format!(
            r#"{{"version":1,"workspaces":[{{"id":"w1","name":"A","path":"{}"}}],"sessions":[
                {{"id":"s1","workspaceId":"w1","titleMode":"fixed","title":"T","bot":{{"handle":"콩이","auto":true,"asleep":true,"budgetPerDay":2.5}}}},
                {{"id":"s2","workspaceId":"w1","titleMode":"fixed","title":"T","bot":{{"handle":"보리","asleep":false,"budgetPerDay":0}}}}]}}"#,
            root()
        ));
        let page = normalize(&s, true).unwrap();
        let bot = |id: &str| page.session(id).and_then(|p| p.bot.clone()).unwrap();
        assert!(bot("s1").is_asleep() && bot("s1").budget_per_day == Some(2.5));
        assert!(!bot("s2").is_asleep() && bot("s2").budget_per_day.is_none());
        let json = crate::json::Wire::to_json(&page);
        assert!(json.contains("\"asleep\":true") && json.contains("\"budgetPerDay\":2.5"));
        let again = AppSnapshot::read(&serde_json::from_str(&json).unwrap()).unwrap();
        assert_eq!(again.session("s1").and_then(|p| p.bot.clone()), Some(bot("s1")));
    }

    /// MC-61: a name an earlier build made from the title (no `auto` mark, no instructions, in a workspace) is replaced once by a
    /// friendly one; the user's name (`auto: false`), a bot with instructions and an independent bot keep theirs.
    #[test]
    fn a_name_made_from_the_title_is_replaced_by_a_friendly_one() {
        let s = state(&format!(
            r#"{{"version":1,"workspaces":[{{"id":"w1","name":"A","path":"{0}"}},{{"id":"home","name":"Bots","path":"{0}/bots","botHome":true}}],"sessions":[
                {{"id":"s1","workspaceId":"w1","titleMode":"fixed","title":"이창은 봇이 아니야","bot":{{"handle":"이창은-봇이-아니야"}}}},
                {{"id":"s2","workspaceId":"w1","titleMode":"fixed","title":"T","bot":{{"handle":"테스트","auto":false}}}},
                {{"id":"s3","workspaceId":"w1","titleMode":"fixed","title":"T","bot":{{"handle":"reviewer","instructions":"Review."}}}},
                {{"id":"s4","workspaceId":"home","titleMode":"fixed","title":"T","bot":{{"handle":"helper"}}}}]}}"#,
            root()
        ));
        let mut s = s;
        name_bots(&mut s, |_| "ko");
        let page = normalize(&s, true).unwrap();
        let name = |id: &str| page.session(id).and_then(|p| p.bot.clone()).map(|b| b.handle).unwrap();
        assert!(crate::bot_names::names("ko").contains(&name("s1").as_str()), "{}", name("s1"));
        assert_eq!((name("s2"), name("s3"), name("s4")), ("테스트".into(), "reviewer".into(), "helper".into()));
        let mut again = page.clone();
        name_bots(&mut again, |_| "en");
        assert_eq!(normalize(&again, false).unwrap().session("s1").and_then(|p| p.bot.clone()).map(|b| b.handle), Some(name("s1")));
    }

    /// 0.5 has no browser pane: a state an older version saved with one (and an agent's browser pane, and the browser's settings)
    /// loads, and the panes, their tabs and the settings are gone, the pane beside them selected instead.
    #[test]
    fn an_old_browser_pane_is_dropped_on_load() {
        let s = state(&format!(
            r#"{{"version":1,"workspaces":[{{"id":"w1","path":"{}"}}],"sessions":[
                {{"id":"s1","workspaceId":"w1","title":"Claude"}},
                {{"id":"b1","workspaceId":"w1","kind":"browser","title":"Web","workspaceProfileKey":"w1"}},
                {{"id":"agent-browser:s1","workspaceId":"w1","kind":"agent-browser","ownerSessionId":"s1"}}],
              "activeWorkspaceId":"w1","activeSessionId":"b1","paneLayoutActiveSessionIds":{{"w1":"b1"}},
              "paneLayouts":{{"w1":{{"id":"root","kind":"split","axis":"horizontal","ratio":0.5,"children":[
                {{"id":"g1","kind":"tabs","sessionIds":["s1"],"selectedSessionId":"s1"}},
                {{"id":"g2","kind":"tabs","sessionIds":["b1","agent-browser:s1"],"selectedSessionId":"b1"}}]}}}},
              "browserEngineEnabled":true,"agentWebOpenChoices":{{"w1":"inApp"}}}}"#,
            root()
        ));
        for restoring in [true, false] {
            let page = normalize(&s, restoring).unwrap();
            let ids: Vec<&str> = page.sessions().iter().map(|s| s.id()).collect();
            assert_eq!(ids, ["s1"], "restoring {restoring}");
            let layout = page.pane_layouts.as_ref().and_then(|l| l.get("w1").cloned().flatten()).expect("w1 keeps a layout");
            assert_eq!(layout::sessions(&layout), ["s1"], "the browser tabs are gone");
            assert_eq!(page.active_session_id.as_deref(), Some("s1"));
            assert_eq!(page.pane_layout_active_session_ids.as_ref().unwrap()["w1"].as_deref(), Some("s1"));
            let mut out = JsonOut::new();
            page.write(&mut out);
            let text = out.finish();
            for gone in ["\"b1\"", "agent-browser", "browserEngineEnabled", "agentWebOpenChoices"] {
                assert!(!text.contains(gone), "{gone} is not written: {text}");
            }
        }
    }

    #[test]
    fn an_automatic_title_follows_the_latest_request() {
        let s = state(&format!(
            r#"{{"version":1,"workspaces":[{{"id":"w1","path":"{}"}}],"sessions":[{{"id":"s1","workspaceId":"w1","title":"Claude","logs":[
                {{"id":"l1","kind":"user","text":"first","timestamp":"2026-10-01T00:00:00Z"}},
                {{"id":"l2","kind":"user","text":"  fix   the\nbuild  ","timestamp":"2026-10-01T00:00:00Z"}}]}}]}}"#,
            root()
        ));
        assert_eq!(normalize(&s, true).unwrap().sessions()[0].title(), "fix the build");
    }

    #[test]
    fn shortened_cuts_at_forty_elements() {
        assert_eq!(shortened(&"a".repeat(50)).unwrap(), format!("{}…", "a".repeat(40)));
        assert_eq!(shortened("   "), None);
    }

    #[test]
    fn activity_clean_strips_escapes_and_trims() {
        assert_eq!(activity_clean(Some("  \u{1b}[31mred\u{1b}[0m\u{1}  "), 100, false), "red");
        assert_eq!(activity_clean(Some("\u{1b}]0;title\u{7}x"), 100, false), "x");
        assert_eq!(activity_clean(Some("a\nb\tc"), 100, true), "a b c");
        assert_eq!(activity_clean(Some("가나다"), 7, false), "가나");
    }

    #[test]
    fn relays_normalize_as_uri_does() {
        assert_eq!(normalize_relay("relay.example.com").as_deref(), Some("wss://relay.example.com"));
        assert_eq!(normalize_relay("https://Relay.Example.com:443/x?y").as_deref(), Some("wss://relay.example.com"));
        // Plain ws:// only on this computer: anywhere else the host token would cross the network in the clear.
        assert_eq!(normalize_relay("http://h:8080"), None);
        assert_eq!(normalize_relay("ws://relay.example.com"), None);
        assert_eq!(normalize_relay("ws://192.168.0.10:8787"), None);
        assert_eq!(normalize_relay("ws://127.0.0.1:8787").as_deref(), Some("ws://127.0.0.1:8787"));
        assert_eq!(normalize_relay("http://LocalHost:9000").as_deref(), Some("ws://localhost:9000"));
        assert_eq!(normalize_relay("ws://[::1]:8787").as_deref(), Some("ws://[::1]:8787"));
        assert_eq!(normalize_relay("ftp://h"), None);
        assert_eq!(normalize_relay("wss://u@h"), None);
    }
}
