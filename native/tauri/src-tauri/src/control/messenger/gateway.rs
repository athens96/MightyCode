//! Slack Socket Mode and Discord Gateway. Only messages and buttons from the configured
//! user in the configured channel reach the same jobs as Telegram.
use super::*;
use futures_util::{SinkExt, StreamExt};
use mighty_platform::ProxyResolver;
use tokio::time::{Instant, timeout};

#[derive(serde::Deserialize)]
#[serde(tag = "provider", rename_all = "lowercase", deny_unknown_fields)]
pub(super) enum Channel {
    Slack { user: String, channel: String, app_token: String },
    Discord { user: String, channel: String },
}

enum Input {
    Command(String, String),
    Click(String),
}

fn identifier(s: &str) -> bool {
    !s.is_empty() && s.len() <= 32 && s.bytes().all(|b| b.is_ascii_alphanumeric())
}

async fn post(http: &dyn HttpsSend, url: String, auth: Option<String>, body: Value) -> Option<Value> {
    let mut headers = vec![
        ("Content-Type".into(), "application/json; charset=utf-8".into()),
        ("User-Agent".into(), "DiscordBot (https://github.com/athens96/MightyCode, 1.0)".into()),
    ];
    if let Some(value) = auth {
        headers.push(("Authorization".into(), value));
    }
    let reply =
        http.post(HttpsRequest { url, headers, timeout: Duration::from_secs(8) }, body.to_string().into_bytes(), 128 * 1024).await.ok()?;
    if reply.status == 204 {
        return Some(Value::Null);
    }
    if reply.status != 200 {
        return None;
    }
    serde_json::from_str(&reply.body).ok()
}

impl Channel {
    pub(super) fn valid(&self, token: &str) -> bool {
        let clean = |s: &str| s.len() >= 20 && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'));
        clean(token)
            && match self {
                Self::Slack { user, channel, app_token } => {
                    identifier(user)
                        && identifier(channel)
                        && token.starts_with("xoxb-")
                        && app_token.starts_with("xapp-")
                        && clean(app_token)
                }
                Self::Discord { user, channel } => [user, channel].iter().all(|s| identifier(s) && s.bytes().all(|b| b.is_ascii_digit())),
            }
    }
    async fn address(&self, http: &dyn HttpsSend) -> Option<String> {
        match self {
            Self::Discord { .. } => Some("wss://gateway.discord.gg/?v=10&encoding=json".into()),
            Self::Slack { app_token, .. } => {
                let reply =
                    post(http, "https://slack.com/api/apps.connections.open".into(), Some(format!("Bearer {app_token}")), json!({}))
                        .await?;
                let url = url::Url::parse(reply["url"].as_str()?).ok()?;
                (url.scheme() == "wss" && url.domain()?.ends_with(".slack.com")).then(|| url.to_string())
            }
        }
    }
    fn fresh(&self, packet: &Value, now: i64) -> bool {
        let sent = match self {
            Self::Slack { .. } => packet["payload"]["event_time"].as_i64(),
            Self::Discord { .. } => {
                packet["d"]["timestamp"].as_str().and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok()).map(|t| t.timestamp())
            }
        };
        sent.is_some_and(|time| (now - 60..=now + 5).contains(&time))
    }

    fn input(&self, packet: &Value) -> Option<Input> {
        match self {
            Self::Slack { user, channel, .. } => {
                let p = &packet["payload"];
                let e = &p["event"];
                if packet["type"] == "events_api"
                    && e["type"] == "message"
                    && e["user"] == *user
                    && e["channel"] == *channel
                    && e.get("subtype").is_none()
                    && e.get("bot_id").is_none()
                {
                    return Some(Input::Command(p["event_id"].as_str()?.into(), e["text"].as_str()?.into()));
                }
                if packet["type"] == "interactive"
                    && p["type"] == "block_actions"
                    && p["user"]["id"] == *user
                    && p["channel"]["id"] == *channel
                {
                    return Some(Input::Click(p["actions"][0]["value"].as_str()?.into()));
                }
            }
            Self::Discord { user, channel } => {
                let d = &packet["d"];
                if d["channel_id"] != *channel {
                    return None;
                }
                if packet["t"] == "MESSAGE_CREATE" && d["author"]["id"] == *user && d["author"]["bot"] != true && d["webhook_id"].is_null()
                {
                    return Some(Input::Command(d["id"].as_str()?.into(), d["content"].as_str()?.into()));
                }
                if packet["t"] == "INTERACTION_CREATE" && d["type"] == 3 && d["data"]["component_type"] == 2 {
                    let actor = if d["member"].is_object() { &d["member"]["user"] } else { &d["user"] };
                    if actor["id"] == *user {
                        return Some(Input::Click(d["data"]["custom_id"].as_str()?.into()));
                    }
                }
            }
        }
        None
    }
    fn message(&self, text: &str, buttons: Vec<Value>) -> Value {
        let mut rows = Vec::new();
        let choices: Vec<_> = buttons.into_iter().filter_map(|row| row.as_array()?.first().cloned()).collect();
        match self {
            Self::Slack { channel, .. } => {
                rows.push(json!({"type":"section","text":{"type":"plain_text","text":text}}));
                if !choices.is_empty() {
                    let elements: Vec<_> = choices
                        .iter()
                        .enumerate()
                        .map(|(i, b)| {
                            json!({"type":"button","action_id":format!("choice_{i}"),
                             "text":{"type":"plain_text","text":b["text"]},"value":b["callback_data"]})
                        })
                        .collect();
                    rows.push(json!({"type":"actions","elements":elements}));
                }
                json!({"channel":channel,"text":text,"mrkdwn":false,"unfurl_links":false,"unfurl_media":false,"blocks":rows})
            }
            Self::Discord { .. } => {
                for group in choices.chunks(5) {
                    let components: Vec<_> =
                        group.iter().map(|b| json!({"type":2,"style":2,"label":b["text"],"custom_id":b["callback_data"]})).collect();
                    rows.push(json!({"type":1,"components":components}));
                }
                json!({"content":text,"allowed_mentions":{"parse":[]},"components":rows,"flags":4})
            }
        }
    }
    pub(super) async fn send(&self, http: &dyn HttpsSend, token: &str, text: &str, buttons: Vec<Value>) -> bool {
        let body = self.message(text, buttons);
        match self {
            Self::Slack { .. } => post(http, "https://slack.com/api/chat.postMessage".into(), Some(format!("Bearer {token}")), body)
                .await
                .is_some_and(|r| r["ok"] == true),
            Self::Discord { channel, .. } => {
                post(http, format!("https://discord.com/api/v10/channels/{channel}/messages"), Some(format!("Bot {token}")), body)
                    .await
                    .is_some()
            }
        }
    }
}

async fn acknowledge(http: &dyn HttpsSend, data: &Value) -> Option<Value> {
    let id = data["id"].as_str()?;
    let token = data["token"].as_str()?;
    if !identifier(id) || token.is_empty() || !token.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.')) {
        return None;
    }
    post(http, format!("https://discord.com/api/v10/interactions/{id}/{token}/callback"), None, json!({"type":6})).await
}

pub(super) fn start(host: &Arc<Host>, cfg: Config, code: String, http: Arc<dyn HttpsSend>, proxy: Arc<dyn ProxyResolver>) {
    let weak = Arc::downgrade(host);
    tauri::async_runtime::spawn(async move {
        let Some(channel) = cfg.gateway.as_ref() else { return };
        let discord = matches!(channel, Channel::Discord { .. });
        let http = http.as_ref();
        let started = Instant::now();
        let mut paired = false;
        let mut job: Option<Job> = None;
        let mut seen = std::collections::VecDeque::new();
        let mut retry = false;
        loop {
            if retry {
                tokio::time::sleep(Duration::from_secs(15)).await;
            }
            retry = true;
            if !weak.upgrade().is_some_and(|h| !h.closing()) || (!paired && started.elapsed().as_secs() >= 600) {
                return;
            }
            let Some(url) = channel.address(http).await else { continue };
            let Ok(Ok(mut socket)) = timeout(Duration::from_secs(12), mighty_remote::relay::host::dial(&url, proxy.as_ref())).await else {
                continue;
            };
            let mut sequence = Value::Null;
            let mut heartbeat: Option<(Instant, Duration)> = None;
            let mut waiting = false;
            let mut tick = tokio::time::interval(Duration::from_secs(2));
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                let Some(host) = weak.upgrade().filter(|h| !h.closing()) else { return };
                if !paired && started.elapsed().as_secs() >= 600 {
                    return;
                }
                let frame = tokio::select! {
                    _=tick.tick()=>{
                        if let Some((due,period))=heartbeat && Instant::now()>=due{
                            if waiting || socket.send(json!({"op":1,"d":sequence}).to_string().into()).await.is_err(){break;}
                            waiting=true;
                            heartbeat=Some((Instant::now()+period,period));
                        }
                        if let Some(j)=job.as_mut() && !j.update(&host,&cfg,http).await{job=None;}
                        continue;
                    }
                    incoming=socket.next()=>incoming
                };
                let Some(Ok(frame)) = frame else { break };
                if frame.is_close() {
                    break;
                }
                if !frame.is_text() {
                    let _ = socket.flush().await;
                    continue;
                }
                let Ok(packet) = serde_json::from_slice::<Value>(&frame.into_data()) else { continue };
                if discord {
                    if packet["s"].is_number() {
                        sequence = packet["s"].clone();
                    }
                    match packet["op"].as_i64() {
                        Some(10) => {
                            let Some(ms) = packet["d"]["heartbeat_interval"].as_u64().filter(|m| (5000..=120000).contains(m)) else {
                                break;
                            };
                            let period = Duration::from_millis(ms);
                            heartbeat = Some((Instant::now() + period / 2, period));
                            let identify = json!({"op":2,"d":{"token":cfg.token,"intents":37376,"properties":{"os":std::env::consts::OS,"browser":"MightyCode","device":"MightyCode"}}});
                            if socket.send(identify.to_string().into()).await.is_err() {
                                break;
                            }
                        }
                        Some(1) => {
                            if socket.send(json!({"op":1,"d":sequence}).to_string().into()).await.is_err() {
                                break;
                            }
                        }
                        Some(11) => waiting = false,
                        Some(7 | 9) => break,
                        _ => {}
                    }
                } else {
                    if packet["type"] == "disconnect" {
                        break;
                    }
                    if let Some(id) = packet["envelope_id"].as_str()
                        && socket.send(json!({"envelope_id":id}).to_string().into()).await.is_err()
                    {
                        break;
                    }
                }
                match channel.input(&packet) {
                    Some(Input::Command(id, text)) => {
                        if seen.contains(&id) || !channel.fresh(&packet, chrono::Utc::now().timestamp()) {
                            continue;
                        }
                        if seen.len() >= 256 {
                            seen.pop_front();
                        }
                        seen.push_back(id);
                        let line = if let Some(rest) = text.strip_prefix('!') { format!("/{rest}") } else { text };
                        if !paired {
                            if line.strip_prefix("/pair ") == Some(&code) {
                                paired = true;
                                cfg.send(http, &host.locale.get_with("messenger.paired", &[("command", "!run")]), vec![]).await;
                            }
                        } else if line.starts_with("/run ") {
                            if job.is_none() {
                                job = Job::begin(&host, &cfg, &line).await;
                                if job.is_none() {
                                    cfg.send(http, &host.locale.get("messenger.checkTarget"), vec![]).await;
                                }
                            } else {
                                cfg.send(http, &host.locale.get("messenger.taskActive"), vec![]).await;
                            }
                        }
                    }
                    Some(Input::Click(value)) if paired => {
                        if discord && acknowledge(http, &packet["d"]).await.is_none() {
                            continue;
                        }
                        let ok = if let Some(j) = job.as_mut() { j.decide(&host, &value).await } else { false };
                        cfg.send(http, &host.locale.get(if ok { "messenger.answered" } else { "messenger.expired" }), vec![]).await;
                    }
                    _ => {}
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn slack_checks_user_and_channel_on_both_paths() {
        let c = Channel::Slack { user: "U1".into(), channel: "C1".into(), app_token: String::new() };
        let mut msg = json!({"type":"events_api","payload":{"event_id":"e1","event":{"type":"message","user":"U1","channel":"C1","text":"!run main go"}}});
        assert!(matches!(c.input(&msg), Some(Input::Command(..))));
        msg["payload"]["event_time"] = json!(100);
        assert!(c.fresh(&msg, 150));
        assert!(!c.fresh(&msg, 161));
        msg["payload"]["event"]["channel"] = json!("C2");
        assert!(c.input(&msg).is_none());
        let mut click = json!({"type":"interactive","payload":{"type":"block_actions","user":{"id":"U1"},"channel":{"id":"C1"},"actions":[{"value":"x"}]}});
        assert!(matches!(c.input(&click), Some(Input::Click(_))));
        click["payload"]["user"]["id"] = json!("U2");
        assert!(c.input(&click).is_none());
    }
    #[test]
    fn discord_buttons_retain_their_ids_and_block_mentions() {
        let c = Channel::Discord { user: "1".into(), channel: "2".into() };
        let msg = c.message("@everyone", vec![json!([{"text":"yes","callback_data":"xyz"}])]);
        assert_eq!(msg["allowed_mentions"]["parse"], json!([]));
        assert_eq!(msg["components"][0]["components"][0]["custom_id"], "xyz");
        let mut click = json!({"t":"INTERACTION_CREATE","d":{"channel_id":"2","type":3,"member":{"user":{"id":"1"}},"data":{"component_type":2,"custom_id":"xyz"}}});
        assert!(matches!(c.input(&click), Some(Input::Click(_))));
        click["d"]["member"]["user"]["id"] = json!("3");
        assert!(c.input(&click).is_none());
    }
}
