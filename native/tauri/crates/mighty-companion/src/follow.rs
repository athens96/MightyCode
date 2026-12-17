//! Which pane the pet follows, and the panel the user chose. A request temporarily covers the panel. It never takes over the
//! user's place in the pager, the preview's source, or the completion countdown. Times are seconds on the caller's clock.

use mighty_core::model::AgentActivity;
use sha2::{Digest, Sha256};

use crate::{animation, carousel};

/// One Claude pane as the pet sees it: its status with the waits folded in (a request for the user, an activity that waits, a run alive
/// only for the notices it awaits all read "waiting", C# `CompanionStatus`), its activity, and its run's start and last sight.
#[derive(Debug, Clone, PartialEq)]
pub struct Agent {
    pub id: String,
    pub status: String,
    pub activity: Option<AgentActivity>,
    /// When its run started (the identity of a run: a new one opens the bubble again).
    pub started: Option<i64>,
    /// When it was last seen working (the tie-breaker of the automatic choice).
    pub last_observed: Option<i64>,
}

/// A manual click is independent of the preference for opening progress automatically.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Panel {
    #[default]
    Closed,
    Progress,
    Preview,
}

/// What a refresh decided.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Followed {
    /// The agent shown, if any.
    pub shown: Option<String>,
    /// Its status ("idle" with none).
    pub status: String,
    /// The busy agents, in the panes' order.
    pub active: Vec<String>,
    /// The page's number among them and how many there are (both 0 for one page).
    pub position: usize,
    pub count: usize,
    /// The animation row.
    pub row: i32,
    /// Which view is underneath any request.
    pub panel: Panel,
    /// A short, automatic result notice may show a finished pane. Manual progress instead shows an empty state when idle.
    pub celebrating: bool,
}

/// The choice kept between refreshes (C#'s `companionPinned`, `companionShown`, `companionAutomatic`, `companionIdentity`,
/// `companionHideAt`, `companionBubble`, `companionRow`, `companionAnimationStart`).
#[derive(Debug, Clone, Default)]
pub struct Follower {
    pinned: Option<String>,
    shown: Option<String>,
    automatic: Option<String>,
    identity: Option<(Option<String>, Option<i64>, bool)>,
    hide_at: Option<f64>,
    panel: Panel,
    /// The source at the moment the preview was opened. Nothing else may supply its local results.
    preview_source: Option<String>,
    /// Time and selected pane of the first outstanding request, until the last one goes.
    interrupt: Option<(f64, String)>,
    row: i32,
    animation_start: f64,
    /// MC-437: the row a press plays and when it started, until its loops are done.
    reaction: Option<(i32, f64)>,
    /// Presses so far, which take turns between a wave and a jump.
    reactions: u32,
}

fn busy(status: &str) -> bool {
    matches!(status, "running" | "waiting" | "starting" | "queued")
}

impl Follower {
    /// The opening preference is evaluated when the panes first arrive. An empty desktop starts with just its pet.
    pub fn panel(&self) -> Panel {
        self.panel
    }

    pub fn preview_source(&self) -> Option<&str> {
        self.preview_source.as_deref()
    }

    /// The request pager overrides even a pinned agent. Its presses never select tasks underneath it.
    pub fn refresh_with_requests(&mut self, agents: &[Agent], requests: &[String], shows_task: bool, now: f64) -> Followed {
        if let Some(first) = requests.first() {
            let (_, selected) = self.interrupt.get_or_insert_with(|| (now, first.clone()));
            if !requests.contains(selected) {
                selected.clone_from(first);
            }
            let id = selected.clone();
            let position = carousel::position(Some(&id), requests).filter(|_| requests.len() > 1).unwrap_or_default();
            self.set_row(animation::row("waiting", None, false), now);
            return Followed {
                shown: Some(id),
                status: "waiting".into(),
                active: requests.to_vec(),
                position,
                count: if position > 0 { requests.len() } else { 0 },
                row: self.row,
                panel: self.panel,
                celebrating: false,
            };
        }
        self.refresh(agents, shows_task, now)
    }

    pub fn refresh(&mut self, agents: &[Agent], shows_task: bool, now: f64) -> Followed {
        let restoring = self.interrupt.take();
        if let Some((since, _)) = &restoring {
            if let Some(deadline) = &mut self.hide_at {
                *deadline += (now - since).max(0.0);
            }
            self.pinned.clone_from(&self.shown);
        }
        let active: Vec<String> = agents.iter().filter(|a| busy(&a.status)).map(|a| a.id.clone()).collect();
        // OrderByDescending(Priority).ThenByDescending(LastObservedAt).FirstOrDefault(): the first of the greatest.
        let mut automatic: Option<&Agent> = None;
        for agent in agents {
            let key = (animation::priority(&agent.status), agent.last_observed.unwrap_or(i64::MIN));
            if automatic.is_none_or(|best| key > (animation::priority(&best.status), best.last_observed.unwrap_or(i64::MIN))) {
                automatic = Some(agent);
            }
        }
        self.automatic = automatic.map(|a| a.id.clone());
        self.shown = carousel::shown(self.pinned.as_deref(), &active, self.automatic.as_deref()).map(str::to_string);
        if self.pinned.as_ref().is_some_and(|pin| !active.contains(pin)) {
            self.pinned = None;
        }
        let current = agents.iter().find(|a| Some(&a.id) == self.shown.as_ref());
        let status = current.map_or_else(|| "idle".to_string(), |a| a.status.clone());
        let identity = (current.map(|a| a.id.clone()), current.and_then(|a| a.started), status == "completed");
        if self.identity.as_ref() != Some(&identity) {
            self.identity = Some(identity);
            // A finished run's notice keeps its deadline when its pane goes away or turns idle, so it never stays open on nothing.
            let notice = self.hide_at.take();
            // The first refresh after the last request restores the covered screen. The next genuine run change can open it again.
            if self.panel != Panel::Preview
                && restoring.is_none()
                && shows_task
                && (busy(&status) || status == "completed" || status == "error")
            {
                self.panel = Panel::Progress;
                self.hide_at = (status == "completed").then_some(now + 6.0);
            } else if self.panel == Panel::Progress {
                self.hide_at = notice;
            }
        }
        if self.hide_at.is_some_and(|hide| hide <= now) {
            self.close();
        }
        let celebrating = self.hide_at.is_some();
        self.set_row(animation::row(&status, current.and_then(|a| a.activity.as_ref()), celebrating), now);
        let position = if active.len() > 1 { carousel::position(self.shown.as_deref(), &active).unwrap_or(0) } else { 0 };
        let count = if position > 0 { active.len() } else { 0 };
        Followed { shown: self.shown.clone(), status, active, position, count, row: self.row, panel: self.panel, celebrating }
    }

    fn set_row(&mut self, row: i32, now: f64) {
        if row != self.row {
            self.row = row;
            self.animation_start = now;
        }
    }

    /// Seconds into the current row's loop (for [`crate::pet::frame`]).
    pub fn animation_elapsed(&self, now: f64) -> f64 {
        now - self.animation_start
    }

    /// MC-437: a press on the pet plays a wave or a jump, taking turns, then the pet goes back to what its agent is doing.
    pub fn react(&mut self, now: f64) {
        let row = if self.reactions.is_multiple_of(2) { animation::WAVE } else { animation::JUMP };
        self.reactions = self.reactions.wrapping_add(1);
        self.reaction = Some((row, now));
    }

    /// The row to draw and the seconds into its loop: a press's reaction while it plays, else the status row.
    pub fn pose(&self, now: f64) -> (i32, f64) {
        match self.reaction {
            Some((row, start)) if now >= start && now - start < animation::reaction_seconds(row) => (row, now - start),
            _ => (self.row, self.animation_elapsed(now)),
        }
    }

    pub fn shown(&self) -> Option<&str> {
        self.shown.as_deref()
    }

    /// Each press/release on the pet advances once, even if there is no agent or automatic notices are disabled.
    pub fn advance(&mut self) {
        let source = self.shown.clone();
        self.advance_from(source.as_deref());
    }

    /// When progress is empty the app supplies the currently selected conversation, never a random finished pane.
    /// MC-461: presses take turns between progress and the preview and never put the bubble away; the preview's close button,
    /// a finished run's notice timing out and the settings still do.
    pub fn advance_from(&mut self, source: Option<&str>) {
        if self.interrupt.is_some() {
            return;
        }
        self.hide_at = None;
        match self.panel {
            Panel::Closed | Panel::Preview => {
                self.panel = Panel::Progress;
                self.preview_source = None;
            }
            Panel::Progress => {
                self.panel = Panel::Preview;
                self.preview_source = source.map(str::to_string);
            }
        }
    }

    pub fn close(&mut self) {
        if self.interrupt.is_none() {
            self.hide_at = None;
            self.panel = Panel::Closed;
            self.preview_source = None;
        }
    }

    /// Explicitly switching the preference may dismiss a progress card but leaves a manually opened preview intact.
    pub fn set_bubble(&mut self, open: bool) {
        if self.panel != Panel::Preview && self.interrupt.is_none() {
            self.hide_at = None;
            self.panel = if open && self.shown.is_some() { Panel::Progress } else { Panel::Closed };
        }
    }

    /// The pager's raised hand (`pending`): the first other agent with a request becomes the page.
    pub fn pin_pending(&mut self, requesting: &[String]) {
        self.pinned = requesting.iter().find(|id| Some(id.as_str()) != self.shown.as_deref()).cloned();
    }

    /// `previous` or `next` among `pages` (the busy agents and those with a request): pinned there, unless it is the one the pet would
    /// follow anyway.
    pub fn page(&mut self, pages: &[String], offset: i64) {
        if let Some((_, selected)) = &mut self.interrupt {
            if let Some(next) = carousel::step(Some(selected), pages, offset) {
                *selected = next;
            }
        } else if let Some(next) = carousel::step(self.shown.as_deref(), pages, offset) {
            self.pinned = if Some(&next) == self.automatic.as_ref() { None } else { Some(next) };
        }
    }
}

/// C# `PermissionKey(request)`: a request by its run and its id.
pub fn permission_key(run_id: &str, request_id: &str) -> String {
    format!("{run_id}|{request_id}")
}

/// The key a card's presses answer for (C# `companionCardKey`): a request's key and the SHA-256 of its tool and input (so a request
/// whose input changed is another card), else the agent shown, else `idle`.
pub fn card_key(request: Option<(&str, &str, &str, &str)>, shown: Option<&str>) -> String {
    match request {
        Some((run_id, request_id, tool, input)) => {
            let digest = Sha256::digest(format!("{tool}{input}").as_bytes());
            let hex: String = digest.iter().map(|b| format!("{b:02X}")).collect();
            format!("{}|{hex}", permission_key(run_id, request_id))
        }
        None => shown.unwrap_or("idle").to_string(),
    }
}

/// The requests waiting on the user in the order they were first seen (C#'s `companionPermissions`, whose insertion order the pager's
/// raised hand follows): each by its key and its pane.
#[derive(Debug, Clone, Default)]
pub struct Waiting {
    order: Vec<(String, String)>,
}

impl Waiting {
    /// The requests waiting now (`(key, pane)`, in the order to add new ones); the keys of those that wait no longer.
    pub fn observe(&mut self, now: &[(String, String)]) -> Vec<String> {
        let gone: Vec<String> =
            self.order.iter().filter(|(key, _)| !now.iter().any(|(k, _)| k == key)).map(|(key, _)| key.clone()).collect();
        self.order.retain(|(key, _)| now.iter().any(|(k, _)| k == key));
        for (key, pane) in now {
            if !self.order.iter().any(|(k, _)| k == key) {
                self.order.push((key.clone(), pane.clone()));
            }
        }
        gone
    }

    /// The panes with a request, oldest request first, each once.
    pub fn panes(&self) -> Vec<String> {
        let mut panes: Vec<String> = Vec::new();
        for (_, pane) in &self.order {
            if !panes.contains(pane) {
                panes.push(pane.clone());
            }
        }
        panes
    }
}
