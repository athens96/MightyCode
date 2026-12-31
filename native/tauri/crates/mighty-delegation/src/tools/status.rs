//! The status tools (C# Core/DelegationStatusTools.cs; M/DelegationStatusTools.swift:39-58): a parent reads where its children stand.
//! Both only read the delegation file, so neither changes anything. Neither lists or reads a child the human started. Owner: W7-A.

use crate::coordinator::{Coordinator, not_your_child_message};
use crate::copy::DelegationCopyKind;
use crate::request::{DelegationCaller, DelegationChildStatus, DelegationChildSummary, DelegationPermissionStatus, DelegationResponse};

impl Coordinator {
    /// list_children from `caller`: its children in the order they were made, each with its id, agent, state and current report
    /// revision. None is an empty list.
    pub(crate) fn list_children(&self, caller: &DelegationCaller) -> DelegationResponse {
        let state = self.lock();
        let children = state
            .file
            .children
            .iter()
            .filter(|child| child.parent_session_id == caller.pane_id && child.notifies_parent())
            .map(DelegationChildSummary::of)
            .collect();
        DelegationResponse { children: Some(children), ..DelegationResponse::default() }
    }

    /// child_status(child) from `caller`: that child's state, the head of its current report and that report's body. An id that is not
    /// one of the caller's children is answered with an error.
    pub(crate) fn child_status(&self, id: &str, caller: &DelegationCaller) -> DelegationResponse {
        let id = id.trim();
        let state = self.lock();
        match state.file.children.iter().find(|c| c.id == id && c.parent_session_id == caller.pane_id && c.notifies_parent()) {
            Some(child) => DelegationResponse {
                status: Some(DelegationChildStatus::of(child, state.file.copy(&child.id, DelegationCopyKind::Report))),
                ..DelegationResponse::default()
            },
            None => DelegationResponse::failure(not_your_child_message(id)),
        }
    }

    /// child_status as the tool answers it: [`Coordinator::child_status`], and for a child whose last run ended on refused actions
    /// (MC-120) what was refused, whether its card is still open, and the pane's mode then and now — read from the pane as it is. MC-604: with
    /// why its last run ended in an error.
    pub(crate) async fn child_status_now(&self, id: &str, caller: &DelegationCaller) -> DelegationResponse {
        let mut response = self.child_status(id, caller);
        let Some(status) = response.status.as_mut() else { return response };
        status.run_error = self.host_run_error(&status.id).await;
        if matches!(
            status.state,
            mighty_core::shell::ChildState::Closed | mighty_core::shell::ChildState::Discarded | mighty_core::shell::ChildState::Failed
        ) {
            self.inner.permission_waits.lock().unwrap_or_else(|p| p.into_inner()).remove(&status.id);
            return response;
        }
        let refused_in_mode = self.inner.permission_waits.lock().unwrap_or_else(|p| p.into_inner()).get(&status.id).cloned();
        let Some(refused_in_mode) = refused_in_mode else { return response };
        let wait = self.host_permission_wait(&status.id).await;
        let mode = self.host_pane_state(&status.id).await.map(|pane| pane.permission_mode);
        let mode_changed = mode.as_deref().is_some_and(|now| !refused_in_mode.is_empty() && now != refused_in_mode);
        let waiting = wait.is_some();
        let next = match (waiting, mode_changed) {
            (true, false) => {
                "A human must allow the refused actions on the child's card or change its pane's mode; then send it a follow_up."
            }
            (true, true) => "Its pane's mode changed since the refusal; send it a follow_up to carry on (its card is still open).",
            (false, _) => "Its card was answered; send it a follow_up to carry on.",
        };
        status.permission = Some(DelegationPermissionStatus {
            state: if waiting { "waitingForPermission" } else { "answered" }.to_string(),
            denied: wait.map(|wait| wait.denied).unwrap_or_default(),
            refused_in_mode,
            mode,
            mode_changed,
            next: next.to_string(),
        });
        response
    }
}
