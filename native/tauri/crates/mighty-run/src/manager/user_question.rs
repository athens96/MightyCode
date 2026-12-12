//! A question opened by the pane's own Agent IO binding. Codex exec has no
//! app-server response channel. Keep the card alive across short MCP calls.
use super::*;
use crate::questionnaire::agent;
use tokio::sync::watch;

pub(super) struct Card {
    display: ToolPermissionRequest,
    result: watch::Sender<Option<Value>>,
}

impl Card {
    fn open(session: &str, spec: &Value) -> Result<Self> {
        let invalid = || RunError::Invalid(strings::get("permission.error.noAnswers"));
        let questions = spec.get("questions").ok_or_else(invalid)?;
        let items = crate::codex_approval::questions::items(questions, true).ok_or_else(invalid)?;
        let id = mighty_core::wire::new_id();
        let display = agent::request(&id, session, &id, &items).ok_or_else(invalid)?;
        Ok(Self { display, result: watch::channel(None).0 })
    }
    fn settle(&mut self, answers: Option<&indexmap::IndexMap<String, UserQuestionAnswer>>) -> Result<ToolPermissionRequest> {
        if self.display.state != "pending" {
            return Err(RunError::State(copy::already_settled()));
        }
        let result = if let Some(answers) = answers {
            let checked = agent::answers(&self.display, answers)?;
            let values = checked
                .into_iter()
                .map(|(title, (options, typed))| json!({"title":title,"answer":options.first().unwrap_or(&typed)}))
                .collect::<Vec<_>>();
            self.display.state = "answered".into();
            json!({"status":"answered","answers":values})
        } else {
            self.display.state = "cancelled".into();
            json!({"status":"cancelled"})
        };
        self.result.send_replace(Some(result));
        Ok(self.display.clone())
    }
}

impl RunManager {
    /// Only the active pane's tool can open or collect its own request. A pending
    /// result is never a user's decision, even if no one replies before timeout.
    pub async fn ask_user(&self, session: &str, spec: &Value) -> Result<Value> {
        let gone = || RunError::State(copy::already_settled());
        let run = self.run(session).ok_or_else(gone)?;
        let sink = self.inner.options.permission_requested.as_ref().ok_or_else(gone)?;
        let (id, mut rx, display) = {
            let mut slot = lock(&run.user_question);
            if run.finalizing.load(Ordering::SeqCst) || run.finished.load(Ordering::SeqCst) || run.cancel.is_cancelled() {
                return Err(gone());
            }
            let mut display = None;
            if let Some(request) = spec.get("requestId").filter(|id| !id.is_null()) {
                if slot.as_ref().is_none_or(|c| Some(c.display.id.as_str()) != request.as_str()) {
                    return Err(gone());
                }
            } else if let Some(existing) = slot.as_ref() {
                return Ok(json!({"status":"busy","requestId":existing.display.id}));
            } else {
                let card = Card::open(session, spec)?;
                display = Some(card.display.clone());
                *slot = Some(card);
            }
            let card = slot.as_ref().ok_or_else(gone)?;
            (card.display.id.clone(), card.result.subscribe(), display)
        };
        if let Some(display) = display {
            sink(display);
        }
        let result = tokio::select! {
            _=run.cancel.cancelled()=> return Err(gone()),
            result=tokio::time::timeout(Duration::from_secs(15),rx.wait_for(Option::is_some))=>match result {
                Ok(Ok(value))=>value.clone().ok_or_else(gone)?,
                Ok(Err(_))=>return Err(gone()),
                Err(_)=>return Ok(json!({"status":"pending","requestId":id})),
            }
        };
        let mut slot = lock(&run.user_question);
        // Other subscribers own the same settled result. Only retire our own slot.
        if slot.as_ref().is_some_and(|card| card.display.id == id) {
            *slot = None;
        }
        Ok(result)
    }

    pub(super) fn answer_local_question(
        &self,
        run: &Run,
        id: &str,
        allow: bool,
        answers: Option<&indexmap::IndexMap<String, UserQuestionAnswer>>,
    ) -> Result<bool> {
        let display = {
            let mut slot = lock(&run.user_question);
            let Some(card) = slot.as_mut().filter(|card| card.display.id == id) else { return Ok(false) };
            if allow {
                return Err(RunError::State(copy::cannot_allow()));
            }
            card.settle(answers)?
        };
        if let Some(sink) = &self.inner.options.permission_requested {
            sink(display);
        }
        Ok(true)
    }
}

pub(super) fn close(run: &Run, inner: &Inner) {
    let card = lock(&run.user_question).take();
    if let Some(mut card) = card
        && let Ok(display) = card.settle(None)
        && let Some(sink) = &inner.options.permission_requested
    {
        sink(display);
    }
}
