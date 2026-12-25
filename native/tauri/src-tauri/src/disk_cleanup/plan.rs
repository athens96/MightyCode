//! GitHub #101: the cleanup window's candidates from what was found under the worktree root, and which of them it picks by default.
//! Pure: the host gathers the folders, their owners and git's answers ([`super`]); this decides.

use std::collections::HashSet;
use std::path::Path;
use std::time::SystemTime;

use serde::Serialize;

use super::measure::Usage;

/// Who a folder under the root belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Owner {
    /// A delegated child that was merged, closed or failed: its card's discard takes the worktree and its branch.
    Child { id: String, title: String, state: &'static str },
    /// A pane worktree kept after its pane closed (a bot's among them): the worktree list's 삭제 takes it.
    Kept { workspace_id: String, session_id: String, title: String, workspace: String, bot: bool },
    /// What nothing names any more (MC-80's leftovers).
    Leftover { title: String },
    /// An open pane, a live child or anything else the app still uses: only its build caches are offered. `busy` while a run goes;
    /// `open` while any pane (a terminal too) works in it, so its caches are never chosen by default (a dev server may use them).
    InUse { title: String, busy: bool, open: bool },
}

/// One folder under the root as the host found it.
#[derive(Debug, Clone)]
pub struct Found {
    /// The folder's name (a session id).
    pub name: String,
    pub path: String,
    pub owner: Owner,
    pub total: Usage,
    /// The ignored build caches in it (their path, what they take).
    pub caches: Vec<(String, Usage)>,
    /// Files changed and not committed (staged or not, or new and not ignored).
    pub uncommitted: bool,
    /// Commits no other branch holds: they go with the worktree's branch.
    pub unmerged: bool,
}

/// A row of the cleanup window.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    /// `wt:<name>` for a whole worktree, `cache:<name>/<relative path>` for a cache in one. Also the pin's key.
    pub id: String,
    /// `child`, `kept`, `bot`, `leftover` or `cache`.
    pub kind: &'static str,
    pub title: String,
    /// The workspace, the child's state or the cache's folder inside its worktree.
    pub detail: String,
    pub path: String,
    pub bytes: u64,
    /// Milliseconds since 1970 of the newest change in it.
    pub last_used: Option<i64>,
    pub uncommitted: bool,
    pub unmerged: bool,
    /// A run goes in the worktree now.
    pub busy: bool,
    pub pinned: bool,
    /// Chosen when the window opens.
    pub selected: bool,
    /// A cache's worktree when that worktree is a candidate too: removing the worktree takes the cache with it.
    pub parent: Option<String>,
}

/// The id of the whole worktree `name`.
pub fn worktree_id(name: &str) -> String {
    format!("wt:{name}")
}

/// The id of the cache at `cache` inside the worktree `name` at `worktree`.
pub fn cache_id(name: &str, worktree: &str, cache: &str) -> String {
    let relative = Path::new(cache).strip_prefix(worktree).map(|p| p.to_string_lossy().replace('\\', "/")).unwrap_or_default();
    format!("cache:{name}/{relative}")
}

/// The window's rows: each worktree that may go as a whole, then each build cache, largest first within each. A pinned row, one with
/// uncommitted files or unmerged commits, and one a run uses now are never chosen by default; a cache only when it is old.
pub fn candidates(found: &[Found], pins: &HashSet<String>, now: SystemTime) -> Vec<Candidate> {
    let mut whole = Vec::new();
    let mut caches = Vec::new();
    for f in found {
        let parent = match &f.owner {
            Owner::InUse { .. } => None,
            owner => {
                let id = worktree_id(&f.name);
                let (kind, title, detail) = match owner {
                    Owner::Child { title, state, .. } => ("child", title.clone(), (*state).to_string()),
                    Owner::Kept { title, workspace, bot, .. } => (if *bot { "bot" } else { "kept" }, title.clone(), workspace.clone()),
                    Owner::Leftover { title } => ("leftover", title.clone(), String::new()),
                    Owner::InUse { .. } => unreachable!(),
                };
                let pinned = pins.contains(&id);
                whole.push(Candidate {
                    selected: !pinned && !f.uncommitted && !f.unmerged,
                    id: id.clone(),
                    kind,
                    title,
                    detail,
                    path: f.path.clone(),
                    bytes: f.total.bytes,
                    last_used: f.total.newest_ms(),
                    uncommitted: f.uncommitted,
                    unmerged: f.unmerged,
                    busy: false,
                    pinned,
                    parent: None,
                });
                Some(id)
            }
        };
        let (title, busy, open) = match &f.owner {
            Owner::Child { title, .. } | Owner::Kept { title, .. } | Owner::Leftover { title } => (title.clone(), false, false),
            Owner::InUse { title, busy, open } => (title.clone(), *busy, *open),
        };
        for (path, usage) in &f.caches {
            let id = cache_id(&f.name, &f.path, path);
            let pinned = pins.contains(&id);
            caches.push(Candidate {
                selected: !pinned && !busy && !open && usage.is_old(now),
                kind: "cache",
                title: title.clone(),
                detail: id.split_once('/').map(|(_, rel)| rel.to_string()).unwrap_or_default(),
                path: path.clone(),
                bytes: usage.bytes,
                last_used: usage.newest_ms(),
                uncommitted: false,
                unmerged: false,
                busy,
                pinned,
                parent: parent.clone(),
                id,
            });
        }
    }
    whole.sort_by_key(|c| std::cmp::Reverse(c.bytes));
    caches.sort_by_key(|c| std::cmp::Reverse(c.bytes));
    whole.extend(caches);
    whole
}

/// What applying `chosen` removes, in order: the chosen worktrees that are not pinned, then the chosen caches that are neither pinned
/// nor busy nor inside a worktree that goes anyway.
pub fn to_remove<'a>(rows: &'a [Candidate], chosen: &HashSet<String>) -> Vec<&'a Candidate> {
    let picked = |c: &&Candidate| chosen.contains(&c.id) && !c.pinned;
    let whole: Vec<&Candidate> = rows.iter().filter(|c| c.kind != "cache").filter(picked).collect();
    let going: HashSet<&str> = whole.iter().map(|c| c.id.as_str()).collect();
    let caches = rows
        .iter()
        .filter(|c| c.kind == "cache")
        .filter(picked)
        .filter(|c| !c.busy && c.parent.as_deref().is_none_or(|p| !going.contains(p)));
    whole.into_iter().chain(caches).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn usage(bytes: u64, age_days: u64, now: SystemTime) -> Usage {
        Usage { bytes, newest: Some(now - Duration::from_secs(age_days * 24 * 60 * 60)) }
    }

    fn found(name: &str, owner: Owner, bytes: u64, caches: Vec<(&str, Usage)>, now: SystemTime) -> Found {
        let path = format!("/root/{name}");
        Found {
            name: name.into(),
            path: path.clone(),
            owner,
            total: usage(bytes, 1, now),
            caches: caches.into_iter().map(|(rel, u)| (format!("{path}/{rel}"), u)).collect(),
            uncommitted: false,
            unmerged: false,
        }
    }

    #[test]
    fn worktrees_with_work_left_pinned_or_in_use_are_never_chosen_by_default() {
        let now = SystemTime::now();
        let merged = found("merged-1", Owner::Child { id: "merged-1".into(), title: "A".into(), state: "merged" }, 900, vec![], now);
        let mut dirty = found(
            "kept-1",
            Owner::Kept { workspace_id: "w".into(), session_id: "kept-1".into(), title: "B".into(), workspace: "W".into(), bot: false },
            500,
            vec![],
            now,
        );
        dirty.uncommitted = true;
        let mut ahead = found("left-1", Owner::Leftover { title: "C".into() }, 400, vec![], now);
        ahead.unmerged = true;
        let pinned = found(
            "bot-1",
            Owner::Kept { workspace_id: "w".into(), session_id: "bot-1".into(), title: "D".into(), workspace: "W".into(), bot: true },
            300,
            vec![],
            now,
        );
        let live = found("open-1", Owner::InUse { title: "E".into(), busy: true, open: true }, 9_999, vec![], now);
        let pins: HashSet<String> = [worktree_id("bot-1")].into_iter().collect();
        let rows = candidates(&[merged, dirty, ahead, pinned, live], &pins, now);
        let picked: Vec<(&str, &str, bool)> = rows.iter().map(|c| (c.id.as_str(), c.kind, c.selected)).collect();
        assert_eq!(
            picked,
            [("wt:merged-1", "child", true), ("wt:kept-1", "kept", false), ("wt:left-1", "leftover", false), ("wt:bot-1", "bot", false)],
            "largest first; an open pane's worktree is no candidate"
        );
        assert!(rows[3].pinned);
        // A pinned one stays even when the page names it (a pin set after the list was shown).
        let named: HashSet<String> = ["wt:merged-1", "wt:bot-1"].map(String::from).into();
        assert_eq!(to_remove(&rows, &named).iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["wt:merged-1"]);
    }

    #[test]
    fn only_old_caches_of_idle_worktrees_are_chosen_and_a_going_worktree_takes_its_caches() {
        let now = SystemTime::now();
        let open = found(
            "open-1",
            Owner::InUse { title: "Open".into(), busy: false, open: false },
            10_000,
            vec![("target", usage(8_000, 10, now)), ("web/node_modules", usage(1_000, 0, now))],
            now,
        );
        let running = found(
            "run-1",
            Owner::InUse { title: "Run".into(), busy: true, open: true },
            5_000,
            vec![("target", usage(4_000, 10, now))],
            now,
        );
        let shown = found(
            "term-1",
            Owner::InUse { title: "Term".into(), busy: false, open: true },
            900,
            vec![("target", usage(800, 10, now))],
            now,
        );
        let merged = found(
            "merged-1",
            Owner::Child { id: "merged-1".into(), title: "M".into(), state: "merged" },
            3_000,
            vec![("node_modules", usage(2_000, 10, now))],
            now,
        );
        let rows = candidates(&[open, running, merged, shown], &HashSet::new(), now);
        assert!(rows.iter().any(|c| c.id == "cache:term-1/target" && !c.selected), "a pane's worktree keeps its old caches by default");
        let caches: Vec<(&str, &str, bool, Option<&str>)> = rows
            .iter()
            .filter(|c| c.kind == "cache")
            .map(|c| (c.id.as_str(), c.detail.as_str(), c.selected, c.parent.as_deref()))
            .collect();
        assert_eq!(
            caches,
            [
                ("cache:open-1/target", "target", true, None),
                ("cache:run-1/target", "target", false, None),
                ("cache:merged-1/node_modules", "node_modules", true, Some("wt:merged-1")),
                ("cache:open-1/web/node_modules", "web/node_modules", false, None),
                ("cache:term-1/target", "target", false, None),
            ]
        );
        let chosen: HashSet<String> =
            ["wt:merged-1", "cache:merged-1/node_modules", "cache:open-1/target", "cache:run-1/target"].map(String::from).into();
        let going: Vec<&str> = to_remove(&rows, &chosen).iter().map(|c| c.id.as_str()).collect();
        assert_eq!(going, ["wt:merged-1", "cache:open-1/target"], "the merged worktree takes its cache; a busy one stays");
    }
}
