//! MC-393: the browser a person is being asked about now, answered here or on a paired phone. The computer's dialog and a phone race
//! for one place in [`State`]: whoever takes it first decides, and the other answer finds nothing to take.
use super::*;
use tokio::sync::oneshot;
use tokio::time::Instant;

/// The answer a phone gave: whether it allowed, and where it hears what became of it.
type Taken = (bool, oneshot::Sender<Result<(), Refusal>>);

/// The ask a phone may answer. Only a browser with a key is here: a one-time code has no pictures to compare, so it is the computer's.
pub(super) struct Offer {
    /// Made for this one ask. Never the device id or the name, so an answer cannot reach the next browser in line.
    id: String,
    name: String,
    scope: Scope,
    device: String,
    until: Instant,
    /// The grants as they stood when the browser asked: once they change, no answer can be granted.
    revision: u64,
    phone: oneshot::Sender<Taken>,
}

/// What a phone is shown of the ask.
#[derive(Clone, Debug)]
pub struct Asking {
    pub id: String,
    /// The name the browser gave itself.
    pub name: String,
    pub scope: Scope,
    /// The browser's device id, for its pictures only.
    pub device: String,
    pub left: Duration,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AnswerError {
    /// No such ask: answered already, out of time, the browser left, or the web was switched off.
    Gone,
    /// The phone's answer was taken, and the computer could not let the browser in.
    Refused(Refusal),
}

/// Takes the offer down however the ask ends: answered here, out of time, or its browser gone.
struct Offered<'a> {
    access: &'a Access,
    id: Option<String>,
}

impl Offered<'_> {
    /// Takes the ask for this computer. False when a phone took it first.
    fn take(&mut self) -> bool {
        let Some(id) = self.id.take() else { return true };
        let mut state = self.access.lock();
        let ours = state.offer.as_ref().is_some_and(|offer| offer.id == id);
        if ours {
            state.offer = None;
        }
        ours
    }
}

impl Drop for Offered<'_> {
    fn drop(&mut self) {
        self.take();
    }
}

impl Access {
    /// Asks the person here and, for a browser with a key, the paired phones, for at most `left`. The first answer is final and ends
    /// the other side's question: dropping `ask`'s future closes the dialog. With a phone's answer comes where it waits for the outcome.
    pub(super) async fn ask(
        &self,
        request: Approval,
        revision: u64,
        left: Duration,
        ask: &Approve,
    ) -> Result<(bool, Option<oneshot::Sender<Result<(), Refusal>>>), Refusal> {
        let (phone, mut answered) = oneshot::channel::<Taken>();
        let id = request.device.is_some().then(random_token);
        if let (Some(id), Some(device)) = (&id, &request.device) {
            self.lock().offer = Some(Offer {
                id: id.clone(),
                name: request.name.clone(),
                scope: request.scope.clone(),
                device: device.clone(),
                until: Instant::now() + left,
                revision,
                phone,
            });
        }
        let mut offered = Offered { access: self, id };
        let here = {
            let dialog = tokio::time::timeout(left, ask(request));
            tokio::select! {
                biased;
                Ok((allow, outcome)) = &mut answered => return Ok((allow, Some(outcome))),
                here = dialog => here,
            }
        };
        // A phone that took the ask while the dialog closed was first: its answer was sent under the same lock.
        if !offered.take()
            && let Ok((allow, outcome)) = answered.await
        {
            return Ok((allow, Some(outcome)));
        }
        here.map(|allow| (allow, None)).map_err(|_| Refusal::Timeout)
    }

    /// The ask a phone may answer now. None once it was answered, ran out of time, its browser left, or the grants changed.
    pub fn asking(&self) -> Option<Asking> {
        let state = self.lock();
        let offer = state.offer.as_ref().filter(|offer| offer.stands(&state))?;
        Some(Asking {
            id: offer.id.clone(),
            name: offer.name.clone(),
            scope: offer.scope.clone(),
            device: offer.device.clone(),
            left: offer.until.saturating_duration_since(Instant::now()),
        })
    }

    /// A paired phone's answer to the ask `id`, by the same checks as an answer here ([`Access::approve`] makes them once more before
    /// it grants). The caller has made sure that it is a phone. Ok once the browser was let in, or refused as the phone said.
    pub async fn answer(&self, id: &str, allow: bool) -> Result<(), AnswerError> {
        let outcome = {
            let mut state = self.lock();
            if !state.offer.as_ref().is_some_and(|offer| offer.id == id && offer.stands(&state)) {
                return Err(AnswerError::Gone);
            }
            let offer = state.offer.take().ok_or(AnswerError::Gone)?;
            let (told, outcome) = oneshot::channel();
            // Taken and sent under one lock: from here this answer is the one that counts.
            offer.phone.send((allow, told)).map_err(|_| AnswerError::Gone)?;
            outcome
        };
        match outcome.await {
            Ok(Ok(())) => Ok(()),
            Ok(Err(Refusal::Denied)) if !allow => Ok(()),
            Ok(Err(refusal)) => Err(AnswerError::Refused(refusal)),
            // The browser left before it could be let in.
            Err(_) => Err(AnswerError::Gone),
        }
    }
}

impl Offer {
    fn stands(&self, state: &State) -> bool {
        state.saved.enabled && state.revision == self.revision && Instant::now() < self.until
    }
}
