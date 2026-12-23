//! Keep the browser's same-origin API separate from the host's bearer API.
use crate::{
    api::{Accounts, Browser, Reply, SignIn},
    config::Client,
    google::Google,
    limits::Attempts,
    store::{digest, unix_time, valid_id, Refusal, Tokens, ACCESS_LIFE, REFRESH_LIFE},
    Error, Result,
};
use axum::{
    body::to_bytes,
    extract::{ConnectInfo, Request, State},
    http::{header, HeaderMap, HeaderValue, Method, StatusCode},
    response::{IntoResponse, Response},
    Json, Router,
};
use serde_json::{json, Value};
use std::{
    net::SocketAddr,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::Mutex as AsyncMutex;

const LIMIT: usize = 32768;

#[derive(Clone)]
pub struct App {
    origin: HeaderValue,
    trust_proxy: bool,
    attempts: Arc<Mutex<Attempts>>,
    google: Option<Arc<Google>>,
    accounts: Arc<AsyncMutex<Accounts>>,
}

impl App {
    pub fn new(accounts: Accounts, origin: &str, trust_proxy: bool) -> Result<Self> {
        let url = url::Url::parse(origin).map_err(|_| Error::Internal)?;
        if url.scheme() != "https"
            || url.origin().ascii_serialization() != origin
            || !url.host_str().is_some_and(|host| host.contains('.'))
        {
            return Err(Error::Internal);
        }
        Ok(Self {
            origin: HeaderValue::from_str(origin).map_err(|_| Error::Internal)?,
            trust_proxy,
            attempts: Arc::new(Mutex::default()),
            google: accounts.google.clone(),
            accounts: Arc::new(AsyncMutex::new(accounts)),
        })
    }
    pub fn router(&self) -> Router {
        Router::new().fallback(handle).with_state(self.clone())
    }
    /// Queue before entering the blocking pool: SQLite and device proof checks
    /// must never stall the network tasks or fill the pool with waiting threads.
    async fn run<T: Send + 'static>(
        &self,
        op: impl FnOnce(&mut Accounts) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let mut guard = self.accounts.clone().lock_owned().await;
        tokio::task::spawn_blocking(move || op(&mut guard))
            .await
            .map_err(|_| Error::Internal)?
    }
    pub async fn flush(&self) -> Result<()> {
        self.run(|a| a.store.flush_refusals()).await
    }
    async fn refusal(&self, status: u16) {
        let kind = match status {
            401 => Refusal::Denied,
            429 => Refusal::RateLimit,
            _ => return,
        };
        let _ = self.run(move |a| a.store.refuse(kind)).await;
    }
    fn client(&self, headers: &HeaderMap, peer: SocketAddr, path: &str) -> Result<Client> {
        let client = if self.trust_proxy {
            let address = single(headers, "x-real-ip")?.ok_or(Error::Status(400))?;
            Client::new(address)
        } else {
            Client::new(&peer.ip().to_string())
        };
        self.attempts
            .lock()
            .map_err(|_| Error::Internal)?
            .take(&client.key, path, unix_time())?;
        Ok(client)
    }
    async fn callback(&self, req: Request, peer: SocketAddr) -> Result<SignIn> {
        self.client(req.headers(), peer, "google/callback")?;
        let google = self.google.as_ref().ok_or(Error::Status(503))?;
        let mut state = None;
        let mut code = None;
        for (name, value) in url::form_urlencoded::parse(req.uri().query().unwrap_or("").as_bytes())
        {
            match name.as_ref() {
                "error" if !value.is_empty() => return Ok(SignIn::without_session("cancelled")),
                "state" if state.is_none() => state = Some(value.into_owned()),
                "code" if code.is_none() => code = Some(value.into_owned()),
                _ => {}
            }
        }
        let browser = browser(req.headers())?;
        let sealed = read_cookie(req.headers(), "__Host-mc-google=");
        drop(req);
        let person = google
            .finish(
                state.as_deref().unwrap_or_default(),
                code.as_deref().unwrap_or_default(),
                &sealed,
                unix_time(),
            )
            .await?;
        self.run(move |a| a.admit(person, &browser)).await
    }

    async fn dispatch(&self, req: Request, peer: SocketAddr, cors: &mut bool) -> Result<Reply> {
        let (parts, body) = req.into_parts();
        if parts.method == Method::GET
            && parts.uri.path() == "/healthz"
            && parts.uri.query().is_none()
        {
            return self
                .run(|a| {
                    a.store
                        .db
                        .prepare("SELECT 1 FROM accounts LIMIT 1")?
                        .exists([])?;
                    // A late copy needs a person, not a restart: it changes neither ok nor the status.
                    let backup = a.admin.backup(a.store.now());
                    Ok(Reply::Json(json!({"ok":true,"backup":backup})))
                })
                .await;
        }
        if parts.method != Method::POST || parts.uri.query().is_some() {
            return Err(Error::Status(404));
        }
        let path = parts
            .uri
            .path()
            .strip_prefix("/api/")
            .ok_or(Error::Status(404))?
            .to_owned();
        let host = path.starts_with("host/");
        let headers = &parts.headers;
        if host {
            if headers.contains_key(header::ORIGIN)
                || headers.contains_key(header::COOKIE)
                || headers.contains_key("sec-fetch-site")
            {
                return Err(Error::Status(403));
            }
        } else {
            if single(headers, "origin")?.map(str::as_bytes) != Some(self.origin.as_bytes())
                || single(headers, "x-mighty-web")? != Some("1")
                || single(headers, "sec-fetch-site")?.is_some_and(|s| s != "same-origin")
            {
                return Err(Error::Status(403));
            }
            *cors = true;
        }
        let client = self.client(headers, peer, &path)?;
        if single(headers, "content-type")?
            .and_then(|s| s.split(';').next())
            .map(str::trim)
            != Some("application/json")
        {
            return Err(Error::Status(415));
        }
        let bytes = tokio::time::timeout(Duration::from_secs(15), to_bytes(body, LIMIT))
            .await
            .map_err(|_| Error::Status(408))?
            .map_err(|_| Error::Status(413))?;
        let input: Value = serde_json::from_slice(&bytes).map_err(|_| Error::Status(400))?;
        if host {
            let bearer = single(headers, "authorization")?
                .and_then(|s| s.strip_prefix("Bearer "))
                .filter(|s| valid_id(s))
                .ok_or(Error::Status(401))?;
            let hash = digest(bearer);
            self.run(move |a| {
                a.prune()?;
                a.devices
                    .host(&a.store, &path, input, &hash, &client.key)
                    .map(Reply::Json)
            })
            .await
        } else {
            let who = browser(headers)?;
            self.run(move |a| {
                a.prune()?;
                a.browser(&path, input, &client, who)
            })
            .await
        }
    }
}

fn single<'a>(headers: &'a HeaderMap, key: &str) -> Result<Option<&'a str>> {
    let mut it = headers.get_all(key).iter();
    let value = it
        .next()
        .map(HeaderValue::to_str)
        .transpose()
        .map_err(|_| Error::Status(400))?;
    if it.next().is_some() {
        return Err(Error::Status(400));
    }
    Ok(value)
}
fn read_cookie(headers: &HeaderMap, prefix: &str) -> String {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|s| s.to_str().ok())
        .flat_map(|s| s.split(';'))
        .find_map(|s| s.trim().strip_prefix(prefix))
        .unwrap_or_default()
        .to_owned()
}
fn browser(headers: &HeaderMap) -> Result<Browser> {
    Ok(Browser {
        access: read_cookie(headers, "__Host-mc-access="),
        refresh: read_cookie(headers, "__Host-mc-refresh="),
        flow: read_cookie(headers, "__Host-mc-flow="),
        account: single(headers, "x-mighty-account")?.map(str::to_owned),
    })
}

fn set_cookie(res: &mut Response, name: &str, value: &str, seconds: i64) -> Result<()> {
    let site = if name == "google" { "Lax" } else { "Strict" };
    let mut header = HeaderValue::from_str(&format!(
        "__Host-mc-{name}={value}; Path=/; HttpOnly; Secure; SameSite={site}; Max-Age={seconds}"
    ))
    .map_err(|_| Error::Internal)?;
    header.set_sensitive(true);
    res.headers_mut().append(header::SET_COOKIE, header);
    Ok(())
}
fn cookies(res: &mut Response, pair: Option<Tokens>) -> Result<()> {
    if let Some(pair) = pair {
        set_cookie(res, "access", &pair.access, ACCESS_LIFE)?;
        set_cookie(res, "refresh", &pair.refresh, REFRESH_LIFE)?;
    } else {
        set_cookie(res, "access", "", 0)?;
        set_cookie(res, "refresh", "", 0)?;
    }
    Ok(())
}
fn response(reply: Reply) -> Result<Response> {
    match reply {
        Reply::Json(value) => Ok(Json(value).into_response()),
        Reply::Passkey(options, ticket) => {
            let mut res = Json(options).into_response();
            set_cookie(&mut res, "flow", &ticket, crate::passkeys::FLOW_LIFE)?;
            Ok(res)
        }
        Reply::Google(url, sealed) => {
            let mut res = Json(json!({"url":url})).into_response();
            set_cookie(&mut res, "google", &sealed, crate::google::FLOW_LIFE)?;
            Ok(res)
        }
        Reply::SignedIn(data, pair) => session_response(data, Some(pair)),
        Reply::SignedOut => session_response(json!({"ok":true}), None),
    }
}

fn session_response(data: Value, pair: Option<Tokens>) -> Result<Response> {
    let mut res = Json(data).into_response();
    cookies(&mut res, pair)?;
    set_cookie(&mut res, "flow", "", 0)?;
    Ok(res)
}

fn finish(sign_in: SignIn) -> Result<Response> {
    let mut res = StatusCode::SEE_OTHER.into_response();
    let to = HeaderValue::from_str(&format!("/#signin={}", sign_in.result))
        .map_err(|_| Error::Internal)?;
    res.headers_mut().insert(header::LOCATION, to);
    res.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static("text/plain"));
    if sign_in.pair.is_some() {
        cookies(&mut res, sign_in.pair)?;
    }
    set_cookie(&mut res, "google", "", 0)?;
    Ok(res)
}

async fn handle(
    State(app): State<App>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    req: Request,
) -> Response {
    let mut cors = false;
    let result = if req.method() == Method::GET && req.uri().path() == "/api/google/callback" {
        match app.callback(req, peer).await {
            Ok(outcome) => finish(outcome),
            Err(error) => {
                if !matches!(error, Error::Status(429 | 503)) {
                    app.refusal(401).await;
                }
                finish(SignIn::without_session("failed"))
            }
        }
    } else {
        app.dispatch(req, peer, &mut cors).await.and_then(response)
    };
    let mut res = match result {
        Ok(res) => res,
        Err(error) => {
            let status = match error {
                Error::Status(n) => n,
                Error::Internal => 500,
            };
            app.refusal(status).await;
            let mut res = (
                StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
                Json(json!({"error":status})),
            )
                .into_response();
            if status == 429 {
                res.headers_mut()
                    .insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
            }
            res
        }
    };
    let h = res.headers_mut();
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    if cors {
        h.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, app.origin.clone());
        h.insert(header::VARY, HeaderValue::from_static("Origin"));
    }
    res
}

#[cfg(test)]
mod tests;
