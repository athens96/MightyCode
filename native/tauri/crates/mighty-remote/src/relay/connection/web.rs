use super::*;
use crate::phone::router::{MAXIMUM_BODY, WebRouter};
use crate::web::{Access, Admission, Lease, Refusal, Service};
use serde_json::{Value, json};

pub(super) struct Peer {
    access: Arc<Access>,
    router: WebRouter,
    lease: Lease,
}

impl Peer {
    fn valid(&self) -> bool {
        self.access.valid(&self.lease)
    }

    pub(super) fn request(self: Arc<Self>, method: String, path: String, body: Option<Box<RawValue>>) -> BoxFuture<'static, MobileReply> {
        Box::pin(async move {
            if !self.valid() {
                return MobileReply::error(403, "Access revoked.", Some("revoked"));
            }
            if body.as_ref().is_some_and(|b| b.get().len() > MAXIMUM_BODY) {
                return MobileReply::error(413, "Request too large.", None);
            }
            let Ok(body) = body.map(|raw| serde_json::from_str::<Value>(raw.get())).transpose() else {
                return MobileReply::error(400, "Invalid browser request.", None);
            };
            self.access.request(&self.lease, &self.router, &method, &path, body).await
        })
    }
}

impl Connection {
    pub(crate) fn is_web(&self) -> bool {
        lock(&self.web).is_some()
    }

    /// Whether the device is another computer's Mighty Code.
    pub(crate) fn is_desktop(&self) -> bool {
        lock(&self.device).as_ref().is_some_and(|device| device.desktop)
    }

    /// MC-514: a browser's `{"type":"visibility","hidden":…}` frame. Its state is looked at less often while its tab is hidden.
    pub(super) fn web_visibility(&self, hidden: bool) {
        if let Some(peer) = lock(&self.web).as_ref() {
            peer.router.set_hidden(hidden);
        }
    }

    pub(crate) fn web_revoked(&self) -> bool {
        lock(&self.web).as_ref().is_some_and(|p| !p.valid())
    }

    pub(crate) async fn close_web(&self) {
        if !self.web_revoked() {
            return;
        }
        let notice = self.send_and_wait(br#"{"type":"revoked"}"#.to_vec());
        let _ = tokio::time::timeout(Duration::from_millis(500), notice).await;
        self.cancel();
    }

    pub(super) async fn web_auth(
        &self,
        service: &Arc<Service>,
        auth: &Value,
        nonce: &str,
        client_key: &str,
        phones: bool,
    ) -> Result<String, Refusal> {
        let credentials = &auth["credentials"];
        let admission = if credentials["kind"] == "certificate" {
            service.access.certificate(credentials, nonce, client_key)?
        } else {
            service.access.admit(serde_json::from_value(credentials.clone()).map_err(|_| Refusal::Invalid)?)?
        };
        let (lease, token) = match admission {
            Admission::Ready(lease) => (lease, None),
            // MC-521: new browsers are let in without asking. No `auth_pending`: nobody is asked.
            Admission::Pending(pending) if service.access.automatic(&pending) => service.access.let_in(pending)?,
            Admission::Pending(pending) => {
                // MC-393: `phone` only when a paired phone can answer too, so the page's words are true. Older pages ignore it.
                let mut waiting = json!({"type":"auth_pending","timeout":60});
                if phones && pending.phone_scope().is_some_and(|scope| service.router.offers_web_approval(scope)) {
                    waiting["phone"] = json!(true);
                }
                self.send(waiting.to_string().into_bytes()).await;
                service.access.approve(pending, &service.approve).await?
            }
        };
        if !service.access.valid(&lease) {
            return Err(Refusal::Revoked);
        }
        let id = lease.id.clone();
        let message = json!({
            "type":"auth_ok","role":"web","id":id,"expires":lease.expires,
            "token":token.as_ref().map(|s|s.as_str())
        });
        let router = WebRouter::new(&service.router, lease.scope.clone()).named(&lease.name);
        *lock(&self.web) = Some(Arc::new(Peer { access: service.access.clone(), router, lease }));
        self.authenticated.store(true, Ordering::SeqCst);
        self.send(message.to_string().into_bytes()).await;
        Ok(id)
    }

    pub(super) async fn watch_web(self: Arc<Self>) {
        let Some(peer) = lock(&self.web).clone() else { return };
        let mut ticks = 0u32;
        loop {
            // Old receipts go at the connection's start and every quarter hour, not only when a browser sends something.
            if ticks.is_multiple_of(900) {
                let access = peer.access.clone();
                let _ = tokio::task::spawn_blocking(move || access.sweep_requests()).await;
            }
            ticks = ticks.wrapping_add(1);
            tokio::time::sleep(Duration::from_secs(1)).await;
            if !peer.valid() {
                self.close_web().await;
                return;
            }
            let router = peer.router.clone();
            if let Ok(Some(revision)) = tokio::task::spawn_blocking(move || router.observe()).await
                && peer.valid()
            {
                self.send(json!({"type":"notify","scope":"state","revision":revision}).to_string().into_bytes()).await;
            }
        }
    }
}
