//! MC-1. An opt-in, outbound-only transport. One private conversation and one active request per desktop.
#[cfg(test)]
mod delivery_tests;
mod gateway;
#[cfg(test)]
mod privacy_tests;
use super::{Host, endpoint};
use mighty_core::{locale::Locale, permission::ToolPermissionRequest};
use mighty_platform::http::{HttpsRequest, HttpsSend};
use mighty_run::{
    plan_mode::PlanDecision,
    questionnaire::{UserQuestionAnswer, UserQuestionnaire},
};
use serde_json::{Value, json};
use std::{collections::HashMap, sync::Arc, time::Duration};

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    token: String,
    #[serde(default)]
    user: i64,
    gateway: Option<gateway::Channel>,
    // Friendly alias -> (workspace id, pane id). No arbitrary CLI arguments or paths.
    targets: HashMap<String, [String; 2]>,
}

impl Config {
    fn valid(&self) -> bool {
        (if let Some(channel) = &self.gateway {
            channel.valid(&self.token) && self.user == 0
        } else {
            self.user > 0
                && self.token.split_once(':').is_some_and(|(id, key)| {
                    !id.is_empty()
                        && id.bytes().all(|b| b.is_ascii_digit())
                        && key.len() >= 20
                        && key.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
                })
        }) && !self.targets.is_empty()
            && self.targets.keys().all(|k| mighty_core::model::PaneBot::valid_handle(k))
    }
    fn accepts(&self, update: &Value) -> bool {
        let callback = &update["callback_query"];
        let (from, message) =
            if callback.is_object() { (&callback["from"], &callback["message"]) } else { (&update["message"]["from"], &update["message"]) };
        message["chat"]["type"] == "private"
            && message["chat"]["id"] == self.user
            && from["id"] == self.user
            && from["is_bot"] == false
            && message.get("forward_origin").is_none()
            && message.get("via_bot").is_none()
    }
    async fn call(&self, http: &dyn HttpsSend, method: &str, body: Value) -> Option<Value> {
        let req = HttpsRequest {
            url: format!("https://api.telegram.org/bot{}/{method}", self.token),
            headers: vec![("Content-Type".into(), "application/json".into())],
            timeout: Duration::from_secs(12),
        };
        let reply = http.post(req, body.to_string().into_bytes(), 512 * 1024).await.ok()?;
        if reply.status != 200 {
            return None;
        }
        let value: Value = serde_json::from_str(&reply.body).ok()?;
        (value["ok"] == true).then(|| value["result"].clone())
    }
    async fn send(&self, http: &dyn HttpsSend, text: &str, buttons: Vec<Value>) -> bool {
        if let Some(channel) = &self.gateway {
            return channel.send(http, &self.token, text, buttons).await;
        }
        let mut body = json!({"chat_id":self.user,"text":text,"protect_content":true,"link_preview_options":{"is_disabled":true}});
        if !buttons.is_empty() {
            body["reply_markup"] = json!({"inline_keyboard":buttons});
        }
        self.call(http, "sendMessage", body).await.is_some()
    }
}

struct Job {
    pane: String,
    prompt: String,
    alias: String,
    status: String,
    card: Option<Card>,
    desktop_only: Option<String>,
    // MC-353: the desktop's language, for the notices and buttons the job sends.
    locale: Locale,
}

/// MC-353: a pane state in the desktop's language (`gone` when the pane closed).
fn status_text(locale: Locale, status: &str) -> String {
    match status {
        "running" | "blocked" | "idle" | "done" | "failed" | "stopped" | "gone" => locale.get(&format!("messenger.status.{status}")),
        other => other.to_owned(),
    }
}

struct Card {
    request: ToolPermissionRequest,
    nonce: String,
    text: String,
    choices: Vec<String>,
}

fn safe(text: &str) -> bool {
    !text.trim().is_empty()
        && text.len() <= 240
        && !text.contains(['/', '\\', '`', '{', '}', '=', '<', '>'])
        && !text.chars().any(char::is_control)
        // Keep address-like tokens on the desktop. A standalone @handle is still a mention.
        && !text.split_whitespace().any(|word| word.rsplit_once('@').is_some_and(|(local, host)| !local.is_empty() && !host.is_empty()))
        && crate::git_workbench::redact_secret_text(text) == text
        && mighty_core::automation::outside::clean(text) == text
}

impl Card {
    fn make(r: ToolPermissionRequest, locale: Locale) -> Option<Self> {
        if r.state != "pending" || !safe(&r.tool_name) {
            return None;
        }
        let (text, choices) = if r.can_answer_questions {
            let questions = UserQuestionnaire::parse(&r.input_json)?.questions;
            let [q] = questions.as_slice() else { return None };
            if q.multi_select
                || !safe(&q.question)
                || q.options.is_empty()
                || q.options.iter().any(|o| !safe(&o.label) || o.label.len() > 60)
            {
                return None;
            }
            (q.question.clone(), q.options.iter().map(|o| o.label.clone()).collect())
        } else {
            if !safe(&r.summary) {
                return None;
            }
            let mut labels = vec![locale.get("messenger.card.deny")];
            if r.can_allow || r.can_answer_plan {
                labels.push(locale.get(if r.can_answer_plan { "messenger.card.approvePlan" } else { "messenger.card.allowOnce" }));
            }
            (format!("{} · {}", r.tool_name, r.summary), labels)
        };
        Some(Self { request: r, nonce: uuid::Uuid::new_v4().simple().to_string(), text, choices })
    }
    fn buttons(&self) -> Vec<Value> {
        self.choices.iter().enumerate().map(|(i, label)| json!([{"text":label,"callback_data":format!("{}:{i}",self.nonce)}])).collect()
    }
    fn choice(&self, data: &str) -> Option<usize> {
        let (nonce, i) = data.split_once(':')?;
        let index: usize = i.parse().ok()?;
        (self.nonce == nonce && index < self.choices.len()).then_some(index)
    }
}

impl Job {
    async fn begin(host: &Arc<Host>, config: &Config, line: &str) -> Option<Self> {
        let (alias, task) = line.strip_prefix("/run ")?.split_once(' ')?;
        let [workspace, pane] = config.targets.get(alias)?;
        if task.trim().is_empty() || task.len() > 4000 || crate::loops::active_for_pane(host, pane).is_some() {
            return None;
        }
        let handle = {
            let view = host.view();
            let p = view.snapshot.session(pane)?;
            if p.workspace_id() != workspace || p.mirror.is_some() || view.snapshot.workspace(workspace)?.remote.is_some() {
                return None;
            }
            p.bot.as_ref()?.handle.clone()
        };
        crate::bot::available(host, &handle).ok()?;
        if !matches!(crate::bot::state(host, pane), Some("idle" | "done" | "failed" | "stopped")) {
            return None;
        }
        let prompt = format!("[Messenger {}] {}", uuid::Uuid::new_v4(), mighty_core::automation::outside::clean(task.trim()));
        crate::phone::directed_send(host, pane, &prompt, mighty_core::model::RequestSourceKind::Messenger.into()).await.ok()?;
        crate::automation::chain::sent(pane, &prompt, true);
        Some(Self {
            pane: pane.clone(),
            prompt,
            alias: alias.to_owned(),
            status: String::new(),
            card: None,
            desktop_only: None,
            locale: host.locale,
        })
    }
    fn current(&self, host: &Host) -> bool {
        host.view().snapshot.session(&self.pane).and_then(|p| crate::bot::latest_request(p.logs())) == Some(self.prompt.as_str())
    }
    fn pending(&self, host: &Host) -> Option<ToolPermissionRequest> {
        host.runs()?.service.pending_permissions(&self.pane).into_iter().find(crate::styles::shows)
    }
    async fn decide(&mut self, host: &Host, data: &str) -> bool {
        let Some(card) = self.card.as_ref() else { return false };
        let Some(index) = card.choice(data) else { return false };
        if !self.current(host) || self.pending(host).as_ref() != Some(&card.request) || crate::automation::paused() {
            return false;
        }
        let Some(runs) = host.runs() else { return false };
        let card = self.card.take().unwrap();
        let r = card.request;
        if r.can_answer_questions {
            let answers = [(card.text, UserQuestionAnswer::new(&[&card.choices[index]], None))].into_iter().collect();
            runs.service.answer_questionnaire(&self.pane, &r.id, &answers).await.is_ok()
        } else if r.can_answer_plan {
            let decision = if index == 0 { PlanDecision::cancel() } else { PlanDecision::approve_confirm_each() };
            runs.service.answer_plan(&self.pane, &r.id, &decision).await.is_ok()
        } else {
            runs.service.respond_to_tool_permission(&self.pane, &r.id, index == 1).await.is_ok()
        }
    }
    async fn update(&mut self, host: &Host, cfg: &Config, http: &dyn HttpsSend) -> bool {
        let status = crate::bot::state(host, &self.pane).unwrap_or("gone");
        if !self.current(host) {
            if self.status.is_empty() && status == "running" {
                return true;
            }
            cfg.send(http, &self.locale.get("messenger.taskChanged"), vec![]).await;
            return false;
        }
        if status != self.status {
            cfg.send(http, &format!("{} · {}", self.alias, status_text(self.locale, status)), vec![]).await;
            self.status = status.into();
        }
        if !matches!(status, "running" | "blocked") {
            return false;
        }
        self.notify_pending(self.pending(host), cfg, http).await;
        true
    }
    async fn notify_pending(&mut self, request: Option<ToolPermissionRequest>, cfg: &Config, http: &dyn HttpsSend) {
        if self.card.as_ref().map(|c| &c.request) != request.as_ref() {
            self.card = None;
            if let Some(r) = request {
                if self.desktop_only.as_ref() == Some(&r.id) {
                    return;
                }
                let id = r.id.clone();
                if let Some(card) = Card::make(r, self.locale) {
                    if cfg.send(http, &format!("{} · {}", self.alias, card.text), card.buttons()).await {
                        self.card = Some(card);
                    }
                } else if cfg.send(http, &self.locale.get("messenger.reviewOnDesktop"), vec![]).await {
                    self.desktop_only = Some(id);
                }
            }
        }
    }
}

pub(super) fn start(host: &Arc<Host>, platform: &mighty_platform::Platform) {
    if !host.writes() || std::env::var("MIGHTY_MESSENGER").as_deref() != Ok("1") {
        return;
    }
    let folder = endpoint::folder(&host.data_dir);
    let path = folder.join("messenger.json");
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if !path.metadata().is_ok_and(|m| m.mode() & 0o077 == 0) {
            return;
        }
    }
    let Some(config) = endpoint::read_small(&path).and_then(|s| serde_json::from_str::<Config>(&s).ok()).filter(Config::valid) else {
        return;
    };
    let Some(ports) = tauri::Manager::try_state::<crate::platform::Ports>(&host.app) else { return };
    let http = ports.https.clone();
    let code = endpoint::new_token();
    if endpoint::write_private(&folder.join("messenger-pair"), code.as_bytes()).is_err() {
        return;
    }
    if config.gateway.is_some() {
        gateway::start(host, config, code, http, platform.proxy.clone());
        return;
    }
    let weak = Arc::downgrade(host);
    tauri::async_runtime::spawn(async move {
        let mut paired = false;
        let mut offset = 0;
        let mut job: Option<Job> = None;
        let http = http.as_ref();
        let started = chrono::Utc::now().timestamp();
        while let Some(host) = weak.upgrade().filter(|h| !h.closing()) {
            if !paired && chrono::Utc::now().timestamp() - started >= 600 {
                break;
            }
            let updates = config
                .call(http, "getUpdates", json!({"timeout":3,"limit":10,"offset":offset,"allowed_updates":["message","callback_query"]}))
                .await;
            if host.closing() {
                break;
            }
            let Some(Value::Array(batch)) = updates else {
                tokio::time::sleep(Duration::from_secs(10)).await;
                continue;
            };
            for item in batch {
                let Some(id) = item["update_id"].as_i64().filter(|id| *id >= offset) else { continue };
                offset = id + 1;
                if !config.accepts(&item) {
                    continue;
                }
                if let Some(data) = item["callback_query"]["data"].as_str() {
                    let ok = if let Some(j) = job.as_mut() { j.decide(&host, data).await } else { false };
                    config
                        .call(
                            http,
                            "answerCallbackQuery",
                            json!({"callback_query_id":item["callback_query"]["id"],"text":host.locale.get(if ok{"messenger.answered"}else{"messenger.expired"})}),
                        )
                        .await;
                    continue;
                }
                let Some(line) = item["message"]["text"].as_str() else { continue };
                let now = chrono::Utc::now().timestamp();
                if !item["message"]["date"].as_i64().is_some_and(|t| t >= started && (now - 60..=now + 5).contains(&t)) {
                    continue;
                }
                if !paired {
                    if line.strip_prefix("/pair ") == Some(&code) && now - started < 600 {
                        paired = true;
                        config.send(http, &host.locale.get_with("messenger.paired", &[("command", "/run")]), vec![]).await;
                    }
                } else if job.is_none() {
                    job = Job::begin(&host, &config, line).await;
                    if job.is_none() {
                        config.send(http, &host.locale.get("messenger.checkTarget"), vec![]).await;
                    }
                } else {
                    config.send(http, &host.locale.get("messenger.taskActive"), vec![]).await;
                }
            }
            if let Some(j) = job.as_mut()
                && !j.update(&host, &config, http).await
            {
                job = None;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    pub(super) fn en() -> Locale {
        Locale::new("en")
    }
    #[test]
    fn notices_and_buttons_follow_the_desktop_language() {
        let ko = Locale::new("ko");
        let mut r = ToolPermissionRequest::new("a", "b", "c", "Bash", "{}", "Build");
        r.can_allow = true;
        let card = Card::make(r, ko).unwrap();
        assert_eq!(card.choices, [ko.get("messenger.card.deny"), ko.get("messenger.card.allowOnce")]);
        assert_ne!(card.choices[0], "Deny");
        for key in ["taskChanged", "reviewOnDesktop", "answered", "expired", "paired", "checkTarget", "taskActive"] {
            let key = format!("messenger.{key}");
            assert_ne!(ko.get(&key), key);
            assert_ne!(ko.get(&key), en().get(&key));
        }
        assert!(ko.get_with("messenger.paired", &[("command", "!run")]).contains("!run"));
        assert_eq!(status_text(en(), "blocked"), en().get("messenger.status.blocked"));
        assert_ne!(status_text(ko, "running"), "running");
        assert_eq!(status_text(ko, "unknown"), "unknown");
    }
    #[test]
    fn direct_sender_and_chat_must_both_match() {
        let c = Config { token: String::new(), user: 41, gateway: None, targets: HashMap::new() };
        let mut msg = json!({"message":{"from":{"id":41,"is_bot":false},"chat":{"id":41,"type":"private"}}});
        assert!(c.accepts(&msg));
        // Words someone else wrote, sent on by the person or through another bot, are not the person's.
        for (key, value) in [("forward_origin", json!({"type":"user"})), ("via_bot", json!({"id":7}))] {
            let mut passed_on = msg.clone();
            passed_on["message"][key] = value;
            assert!(!c.accepts(&passed_on), "{key}");
        }
        msg["message"]["chat"]["type"] = json!("group");
        assert!(!c.accepts(&msg));
        assert!(!c.accepts(&json!({"callback_query":{"from":{"id":42,"is_bot":false},"message":{"chat":{"id":41,"type":"private"}}}})));
    }
    #[test]
    fn plan_and_question_permissions_use_their_own_capabilities() {
        let mut plan = ToolPermissionRequest::new("a", "run", "tool", "ExitPlanMode", r#"{"plan":"Build tests"}"#, "Build tests");
        plan.can_allow = false;
        plan.can_answer_plan = true;
        let card = Card::make(plan, en()).unwrap();
        assert_eq!(card.choices, ["Deny", "Approve plan · confirm each edit"]);
        let payload = json!({"questions":[{"header":"Choice","question":"Which color?","multiSelect":false,
            "options":[{"label":"Blue","description":""},{"label":"Green","description":""}]}]});
        let mut question = ToolPermissionRequest::new("b", "run", "tool", "AskUserQuestion", &payload.to_string(), "");
        question.can_allow = false;
        question.can_answer_questions = true;
        let card = Card::make(question, en()).unwrap();
        assert_eq!(card.choices, ["Blue", "Green"]);
        assert_eq!(card.choice(card.buttons()[1][0]["callback_data"].as_str().unwrap()), Some(1));
    }
    #[test]
    fn no_raw_input_or_replayed_choice() {
        let mut r = ToolPermissionRequest::new("a", "b", "c", "Bash", "secret raw code", "Build");
        r.can_allow = false;
        let card = Card::make(r.clone(), en()).unwrap();
        assert_eq!(card.choices, ["Deny"]);
        let buttons = card.buttons();
        let data = buttons[0][0]["callback_data"].as_str().unwrap();
        assert_eq!(card.choice(data), Some(0));
        assert_eq!(Card::make(r.clone(), en()).unwrap().choice(data), None);
        assert!(!card.text.contains("secret"));
        r.summary = "/home/file".into();
        assert!(Card::make(r, en()).is_none());
    }
}
