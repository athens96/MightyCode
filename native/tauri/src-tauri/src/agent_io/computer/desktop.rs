use super::{
    INVALID, Outcome, Scope, UNKNOWN, clean,
    driver::{self, Driver, Rpc},
};
use mighty_run::{computer_use::ComputerTarget, manager::ComputerTurn};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use uuid::Uuid;

mod inspect;
mod kakao;
use inspect::{App, Frame, KAKAO, Window, act, apps, observe, safe, select, windows};

const STALE: &str = "The window, element or conversation is no longer the one observed. Request a fresh read. Never retry a send.";
const NO_TARGET: &str = "No single matching window or control. Have the person open the exact target and leave it visible.";
const PRIVATE: &str = "This window may contain sign-in or protected controls. The person must handle it directly.";

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Task {
    Apps,
    Open { app: String },
    Read { app: String, window: Option<String>, query: Option<String> },
    Click { app: String, element: String },
    Type { app: String, element: String, text: String },
    ChatRead { room: String, limit: Option<usize> },
    ChatSend { room: String, receipt: String, text: String },
}

pub(super) fn supported(id: &str) -> bool {
    app_by_id(id).is_ok()
}

pub(super) fn valid_room(room: &str) -> bool {
    kakao::valid_room(room)
}

impl Task {
    fn target(&self) -> Option<ComputerTarget> {
        match self {
            Self::Apps => None,
            Self::Open { app } | Self::Read { app, .. } | Self::Click { app, .. } | Self::Type { app, .. } => {
                Some(ComputerTarget::App(app.clone()))
            }
            Self::ChatRead { room, .. } | Self::ChatSend { room, .. } => Some(ComputerTarget::KakaoTalk(room.clone())),
        }
    }
}

// Only fingerprints and single-use random references survive a call. A fresh read invalidates the old ones.
struct Receipt {
    turn: ComputerTurn,
    issued: Instant,
    id: Uuid,
    app: &'static str,
    window: [u8; 32],
    state: [u8; 32],
    allowed: Vec<usize>,
}
static LAST: Mutex<Vec<Receipt>> = Mutex::new(Vec::new());
static DESKTOP: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
const VALID: Duration = Duration::from_secs(180);

fn issue(scope: &Scope<'_>, window: &Window, frame: &Frame, id: Uuid, allowed: Vec<usize>) {
    let mut receipts = super::super::lock(&LAST);
    receipts.retain(|r| r.turn.live() && r.issued.elapsed() < VALID && !r.turn.same_turn(&scope.turn));
    if receipts.len() >= 64 {
        receipts.remove(0);
    }
    receipts.push(Receipt {
        turn: scope.turn.clone(),
        issued: Instant::now(),
        id,
        app: window.app.id,
        window: window.signature(),
        state: frame.signature(),
        allowed,
    });
}

fn take(scope: &Scope<'_>, id: &str, app: App) -> Outcome<Receipt> {
    let id = Uuid::parse_str(id).map_err(|_| STALE)?;
    let mut receipts = super::super::lock(&LAST);
    let index = receipts.iter().position(|r| r.turn.same_turn(&scope.turn) && r.id == id && r.app == app.id).ok_or(STALE)?;
    let receipt = receipts.swap_remove(index);
    if receipt.issued.elapsed() >= VALID {
        return Err(STALE);
    }
    Ok(receipt)
}

fn app_by_id(id: &str) -> Outcome<App> {
    apps().iter().copied().find(|a| a.id == id).ok_or(INVALID)
}

fn parse(raw: &str) -> Outcome<Task> {
    let task: Task = serde_json::from_str(raw).map_err(|_| INVALID)?;
    let ok = match &task {
        Task::Apps => true,
        Task::Open { app } => app_by_id(app).is_ok(),
        Task::Read { app, window, query } => {
            app_by_id(app).is_ok() && window.as_deref().is_none_or(|s| clean(s, 200)) && query.as_deref().is_none_or(|s| clean(s, 100))
        }
        Task::Click { app, element } => app_by_id(app).is_ok() && clean(element, 50),
        Task::Type { app, element, text } => {
            app_by_id(app).is_ok()
                && clean(element, 50)
                && clean(text, 500)
                && !inspect::private(text)
                && crate::verify::redact(text) == *text
        }
        Task::ChatRead { room, limit } => kakao::valid_room(room) && (1..=30).contains(&limit.unwrap_or(10)),
        Task::ChatSend { room, receipt, text } => {
            kakao::valid_room(room)
                && Uuid::parse_str(receipt).is_ok()
                && clean(text, 500)
                && !inspect::private(text)
                && crate::verify::redact(text) == *text
        }
    };
    ok.then_some(task).ok_or(INVALID)
}

pub(super) async fn perform(scope: &Scope<'_>) -> Outcome<Value> {
    let task = parse(&scope.call.value)?;
    let Some(target) = task.target() else {
        return Ok(json!({"apps":apps().iter().map(|a|json!({"app":a.id,"name":a.name})).collect::<Vec<_>>(),
            "kakaotalk":["chat_read","chat_send"],"driverInstalled":driver::ready()}));
    };
    if !scope.turn.permits(&target) {
        return Err(super::WRONG_TARGET);
    }
    let _owner = DESKTOP.try_lock().map_err(|_| "Another desktop action is in progress.")?;
    if matches!(task, Task::Open { .. } | Task::Read { .. } | Task::ChatRead { .. }) {
        super::super::lock(&LAST).retain(|r| !r.turn.same_turn(&scope.turn));
    }
    let l = scope.host.locale;
    match task {
        Task::Apps => unreachable!(),
        Task::Open { app } => {
            let app = app_by_id(&app)?;
            scope.approve("computer.action.open", app.name.into(), vec![l.get("computer.action.openNote")], false).await?;
            let mut driver = Driver::connect(scope).await?;
            let found = windows(&mut driver, app, true).await?;
            if !found.iter().any(|w| w.visible) {
                return Err(NO_TARGET);
            }
            Ok(json!({"app":app.id,"windows":found.iter().filter(|w| w.visible).take(12).map(|w|safe(&w.title,200)).collect::<Vec<_>>()}))
        }
        Task::Read { app, window, query } => {
            let app = app_by_id(&app)?;
            scope
                .approve(
                    "computer.action.read",
                    app.name.into(),
                    vec![
                        window.clone().unwrap_or_else(|| l.get("computer.action.onlyWindow")),
                        query.clone().unwrap_or_default(),
                        l.get("computer.action.readNote"),
                    ],
                    false,
                )
                .await?;
            let mut driver = Driver::connect(scope).await?;
            let target = select(windows(&mut driver, app, false).await?, window.as_deref())?;
            let frame = observe(&mut driver, &target).await?;
            let id = Uuid::new_v4();
            let (response, allowed) = frame.expose(id, query.as_deref(), &target);
            issue(scope, &target, &frame, id, allowed);
            Ok(response)
        }
        Task::Click { app, element } => operate(scope, app_by_id(&app)?, &element, None).await,
        Task::Type { app, element, text } => operate(scope, app_by_id(&app)?, &element, Some(&text)).await,
        Task::ChatRead { room, limit } => {
            let limit = limit.unwrap_or(10);
            scope
                .approve(
                    "computer.action.chatRead",
                    format!("KakaoTalk · {room}"),
                    vec![l.get_with("computer.action.chatNote", &[("count", &limit.to_string())])],
                    false,
                )
                .await?;
            let mut driver = Driver::connect(scope).await?;
            let (target, frame) = kakao::find(&mut driver, &room).await?;
            if !kakao::has_transcript(&frame) {
                // The approved room window is described by roles and container names only, so the person can see
                // why its messages were not identified. Nothing is read and no reply receipt is issued.
                return Ok(json!({"room":room,"visibleRows":[],"canReply":false,"stopped":kakao::NO_TRANSCRIPT,
                    "structure":kakao::outline(&frame)}));
            }
            let messages = kakao::messages(&frame, limit)?;
            let mut response = json!({"room":room,"visibleRows":messages,"limited":!kakao::complete(&frame),
                "scope":"visible accessibility text only","canReply":false});
            match kakao::reply_issue(&frame) {
                None => {
                    let id = Uuid::new_v4();
                    issue(scope, &target, &frame, id, Vec::new());
                    response["receipt"] = json!(id.to_string());
                    response["canReply"] = json!(true);
                }
                // Why no receipt was issued, and the structure (roles only, never text) to show where the box is.
                Some(reason) => {
                    response["replyStopped"] = json!(reason);
                    response["structure"] = kakao::outline(&frame);
                }
            }
            Ok(response)
        }
        Task::ChatSend { room, receipt, text } => {
            let prior = take(scope, &receipt, KAKAO)?;
            scope
                .approve(
                    "computer.action.chatSend",
                    format!("KakaoTalk · {room}"),
                    vec![l.get("computer.action.chatSendNote"), text.clone()],
                    true,
                )
                .await?;
            if prior.issued.elapsed() >= VALID {
                return Err(STALE);
            }
            let mut driver = Driver::connect(scope).await?;
            kakao::send(&mut driver, &room, &text, prior.window, prior.state).await
        }
    }
}

async fn operate(scope: &Scope<'_>, app: App, element: &str, text: Option<&str>) -> Outcome<Value> {
    let (key, index) = element.split_once(':').ok_or(STALE)?;
    let index: usize = index.parse().map_err(|_| STALE)?;
    let prior = take(scope, key, app)?;
    if !prior.allowed.contains(&index) {
        return Err(STALE);
    }
    let mut driver = Driver::connect(scope).await?;
    let find = |wins: Vec<Window>| {
        let mut found = wins.into_iter().filter(|w| w.visible && w.signature() == prior.window);
        let w = found.next().ok_or(STALE)?;
        if found.next().is_some() {
            return Err(STALE);
        }
        Ok(w)
    };
    let target = find(windows(&mut driver, app, false).await?)?;
    let frame = observe(&mut driver, &target).await?;
    let row = frame.rows.get(index).ok_or(STALE)?;
    if frame.truncated || prior.state != frame.signature() || !row.accepts(text.is_some()) {
        return Err(STALE);
    }
    let mut details = vec![safe(&target.title, 200), row.summary()];
    if let Some(s) = text {
        details.push(s.to_string())
    }
    scope
        .approve(if text.is_some() { "computer.action.type" } else { "computer.action.click" }, app.name.to_string(), details, false)
        .await?;
    let same = find(windows(&mut driver, app, false).await?)?;
    let fresh = observe(&mut driver, &same).await?;
    if fresh.signature() != prior.state || prior.issued.elapsed() >= VALID {
        return Err(STALE);
    }
    let row = fresh.rows.get(index).filter(|r| r.accepts(text.is_some())).ok_or(STALE)?;
    act(&mut driver, &same, row, if text.is_some() { "type_text" } else { "click" }, text).await?;
    let after = find(windows(&mut driver, app, false).await.map_err(|_| UNKNOWN)?).map_err(|_| UNKNOWN)?;
    let view = observe(&mut driver, &after).await.map_err(|_| UNKNOWN)?;
    fresh.verify_effect(&view, index, text)?;
    Ok(json!({"stateChanged":true,"verified":if text.is_some(){"text_observed"}else{"screen_changed"},"retry":false}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_processes_arbitrary_actions_message_injection_and_ambiguous_inputs() {
        for invalid in [
            json!({"action":"read","app":"Terminal"}),
            json!({"action":"read","app":"kakaotalk"}),
            json!({"action":"type","app":"kakaotalk","text":"x","element":"x"}),
            json!({"action":"click","app":apps()[0].id,"element":"x","pid":1}),
            json!({"action":"chat_read","room":"x\nroom"}),
            json!({"action":"chat_read","room":"a","limit":31}),
            json!({"action":"chat_send","room":"a","text":"yes","receipt":"yes"}),
            json!({"action":"chat_send","room":"a","text":"x\r\n","receipt":Uuid::new_v4().to_string()}),
            json!({"action":"run_script","script":"alert()"}),
            json!({"action":"open","app":"../../test"}),
        ] {
            assert!(parse(&invalid.to_string()).is_err(), "{invalid}");
        }
        assert!(parse(r#"{"action":"chat_read","room":"업무 공유","limit":5}"#).is_ok());
    }

    #[test]
    fn rooms_and_replies_keep_emoji_presentation_selectors_but_not_hidden_ones() {
        for room in ["우리 가족 ❤\u{fe0f}", "팀 ☀\u{fe0f} 공지", "개발 1\u{fe0f}\u{20e3}팀", "가족 😀"] {
            assert!(valid_room(room), "{room:?}");
            assert!(parse(&json!({"action":"chat_read","room":room}).to_string()).is_ok(), "{room:?}");
            let send = json!({"action":"chat_send","room":"a","text":format!("{room} 확인"),"receipt":Uuid::new_v4().to_string()});
            assert!(parse(&send.to_string()).is_ok(), "{room:?}");
        }
        for room in ["\u{fe0f}가족", "가족 \u{fe0f}", "가\u{fe0f}\u{fe0f}족", "가\u{fe00}족", "가\u{200b}족"] {
            assert!(!valid_room(room), "{room:?}");
        }
    }
}
