//! MC-393: a paired phone lets a new browser in, or refuses it, as the computer's own dialog does: `GET /m1/web-approvals` (the browser
//! being asked about now, if any) and `POST /m1/web-approvals/{id}/allow|deny`. Only a phone may: a browser must not let a browser in,
//! nor may a paired computer, so neither reaches these ([`Router::route`] and [`super::WebRouter`]). The phone only says yes or no; what
//! is granted is the computer's, which checks everything again before it grants ([`crate::web::Access::answer`]).
use super::*;
use crate::web::{AnswerError, Asking, Scope, link_pictures};

/// The host lets a phone answer for a new browser.
pub const CAPABILITY: &str = "webApproval";
/// The `notify` scope a phone hears when the ask appeared or went.
pub const SCOPE: &str = "webApprovals";

const PATH: &str = "/m1/web-approvals";

pub(super) fn is_path(path: &str) -> bool {
    path.strip_prefix(PATH).is_some_and(|rest| rest.is_empty() || rest.starts_with(['/', '?']))
}

/// Whether every existing workspace and bot of the grant is one the phone sees. A phone held to the shared workspaces neither learns of
/// another nor opens it to a browser.
fn within(scope: &Scope, snapshot: &AppSnapshot, allowed: Option<&[String]>) -> bool {
    let Some(allowed) = allowed else { return true };
    let seen = |id: &str| allowed.iter().any(|a| a == id);
    scope.workspaces.iter().all(|id| snapshot.workspace(id).is_none() || seen(id))
        && scope.bots.iter().all(|id| snapshot.session(id).is_none_or(|pane| seen(pane.workspace_id())))
}

impl Router {
    /// Whether a phone would be shown the ask for `scope`.
    pub fn offers_web_approval(&self, scope: &Scope) -> bool {
        let inner = &self.inner;
        let snapshot = inner.desk.snapshot();
        inner.web_access().is_some() && within(scope, &snapshot, inner.allowed(&snapshot).as_deref())
    }
}

impl Inner {
    fn web_access(&self) -> Option<Arc<crate::web::Access>> {
        if self.web.is_some() {
            return None;
        }
        self.options.web_access.as_ref().and_then(|lookup| lookup())
    }

    fn web_ask(&self, access: &crate::web::Access, snapshot: &AppSnapshot, allowed: Option<&[String]>) -> Option<Asking> {
        access.asking().filter(|ask| within(&ask.scope, snapshot, allowed))
    }

    /// What `/m1/state`'s `webApprovalsRevision` follows: the ask's id, empty while nobody waits. None without the web.
    pub(super) fn web_approvals_digest(&self, snapshot: &AppSnapshot, allowed: Option<&[String]>) -> Option<String> {
        let access = self.web_access()?;
        Some(self.web_ask(&access, snapshot, allowed).map(|ask| ask.id).unwrap_or_default())
    }

    pub(super) async fn web_approval_route(&self, device: &MobileDevice, method: &str, path: &str, body: Option<&RawValue>) -> Routed {
        // A paired computer has its own routes (`DesktopRouter`); refused here too, should one ever be handed to the phones' router.
        if device.desktop {
            return Err(not_found());
        }
        let access = self.web_access().ok_or_else(not_found)?;
        if device.is_legacy() {
            return Err(MobileError::request(403, locale().get("phone.screenShare.refusal.legacyClient"), Some("legacyClient")));
        }
        if path.contains('?') {
            return Err(request(400, "Unexpected query argument."));
        }
        let rest: Vec<&str> = path[PATH.len()..].split('/').skip(1).collect();
        let snapshot = self.desk.snapshot();
        let allowed = self.allowed(&snapshot);
        let ask = self.web_ask(&access, &snapshot, allowed.as_deref());
        match (method, rest.as_slice()) {
            ("GET", []) => {
                let approvals: Vec<Value> = ask.iter().filter_map(|ask| self.web_approval(ask, &snapshot)).collect();
                Ok(value_reply(200, &json!({"protocol":1, "computer":self.desk.host_name(), "approvals":approvals})))
            }
            ("POST", [id, verb @ ("allow" | "deny")]) => {
                // Yes or no, and nothing else: the phone cannot ask for another grant.
                if body.is_some_and(|raw| raw.get().trim() != "null") && !body_object(body, MAXIMUM_BODY)?.is_empty() {
                    return Err(MobileError::Invalid);
                }
                if ask.is_none_or(|ask| ask.id != *id) {
                    return Err(gone());
                }
                let result = access.answer(id, *verb == "allow").await;
                self.changed();
                match result {
                    Ok(()) => Ok(ok()),
                    Err(AnswerError::Gone) => Err(gone()),
                    Err(AnswerError::Refused(refusal)) => {
                        Err(MobileError::request(409, "The browser could not be allowed.", Some(refusal.reason())))
                    }
                }
            }
            _ => Err(not_found()),
        }
    }

    /// The ask as the phone draws it. The device id stays here: only its pictures go out. None when it has none.
    fn web_approval(&self, ask: &Asking, snapshot: &AppSnapshot) -> Option<Value> {
        let pictures = link_pictures(&ask.device)?;
        let scope = &ask.scope;
        // The same items the computer's dialog lists: shared workspaces of this computer and independent bots that exist.
        let workspaces: Vec<Value> = snapshot
            .workspaces()
            .iter()
            .filter(|w| w.is_local() && !w.is_bot_home() && scope.workspaces.iter().any(|id| id == w.id()))
            .map(|w| json!({"name":w.name(), "path":w.path()}))
            .collect();
        let bots: Vec<&str> = snapshot
            .bots()
            .filter(|pane| scope.bots.iter().any(|id| id == pane.id()))
            .filter(|pane| snapshot.workspace(pane.workspace_id()).is_some_and(|w| w.is_local() && w.is_bot_home()))
            .filter_map(|pane| pane.bot.as_ref().map(|bot| bot.handle.as_str()))
            .collect();
        Some(json!({
            "id":ask.id, "name":ask.name, "pictures":pictures, "secondsLeft":ask.left.as_secs(),
            "access":{"read":scope.read, "execute":scope.execute, "respond":scope.respond, "settings":scope.settings},
            "workspaces":workspaces, "bots":bots
        }))
    }
}

fn gone() -> MobileError {
    MobileError::request(404, "This browser is no longer waiting for an answer.", Some("gone"))
}
