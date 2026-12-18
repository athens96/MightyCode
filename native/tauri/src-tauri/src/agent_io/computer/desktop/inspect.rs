use super::{Digest, NO_TARGET, Outcome, PRIVATE, Rpc, STALE, Sha256, UNKNOWN, Uuid, Value, clean, json};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct App {
    pub id: &'static str,
    pub name: &'static str,
    bundle: &'static str,
    names: &'static [&'static str],
}

pub(super) const KAKAO: App =
    App {
        id: "kakaotalk", name: "KakaoTalk", bundle: "com.kakao.KakaoTalkMac", names: &["카카오톡", "KakaoTalk", "カカオトーク"]
    };
const CALCULATOR: App = App {
    id: "calculator",
    name: "Calculator",
    bundle: "com.apple.calculator",
    names: &["Calculator", "계산기", "計算機", "计算器", "電卓", "CalculatorApp"],
};
pub(super) fn apps() -> &'static [App] {
    #[cfg(target_os = "macos")]
    return &[
        CALCULATOR,
        App {
            id: "textedit",
            name: "TextEdit",
            bundle: "com.apple.TextEdit",
            names: &["TextEdit", "텍스트 편집기", "テキストエディット", "文本编辑"],
        },
        App { id: "notes", name: "Notes", bundle: "com.apple.Notes", names: &["Notes", "메모", "メモ", "备忘录"] },
        App { id: "calendar", name: "Calendar", bundle: "com.apple.iCal", names: &["Calendar", "캘린더", "カレンダー", "日历"] },
        App {
            id: "reminders",
            name: "Reminders",
            bundle: "com.apple.reminders",
            names: &["Reminders", "미리 알림", "リマインダー", "提醒事项"],
        },
    ];
    #[cfg(not(target_os = "macos"))]
    return &[
        CALCULATOR,
        App { id: "notepad", name: "Notepad", bundle: "", names: &["Notepad", "메모장", "メモ帳", "记事本"] },
        App { id: "paint", name: "Paint", bundle: "", names: &["mspaint", "Paint", "그림판", "ペイント", "画图"] },
        App { id: "word", name: "Word", bundle: "", names: &["WINWORD", "Word", "Microsoft Word"] },
        App { id: "excel", name: "Excel", bundle: "", names: &["EXCEL", "Microsoft Excel"] },
    ];
}

impl App {
    fn search(self) -> &'static str {
        if cfg!(target_os = "macos") { self.bundle } else { self.name }
    }
    fn launch(self) -> Value {
        if cfg!(target_os = "macos") { json!({"bundle_id":self.bundle}) } else { json!({"name":self.name}) }
    }
    fn matches(self, v: &Value) -> bool {
        let name = v["app_name"].as_str().or_else(|| v["name"].as_str()).unwrap_or("");
        let name = name.strip_suffix(".exe").unwrap_or(name);
        if mighty_run::computer_use::is_forbidden_app(name) {
            return false;
        }
        if cfg!(target_os = "macos")
            && let Some(bundle) = v["bundle_id"].as_str()
        {
            return bundle.eq_ignore_ascii_case(self.bundle);
        }
        self.names.iter().any(|a| name.eq_ignore_ascii_case(a))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Window {
    pub app: App,
    pid: u64,
    id: u64,
    pub title: String,
    pub visible: bool,
}

fn positive(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| value.as_str()?.parse().ok()).filter(|&v| v > 0)
}
fn digest(value: Value) -> [u8; 32] {
    Sha256::digest(value.to_string().as_bytes()).into()
}

impl Window {
    fn parse(app: App, v: &Value) -> Option<Self> {
        if !app.matches(v) || v["kind"] == "window_sharing_indicator" || v["layer"].as_i64().is_some_and(|x| x != 0) {
            return None;
        }
        let title = v["title"].as_str().unwrap_or_default();
        if !title.is_empty() && !clean(title, 240) {
            return None;
        }
        let pid = positive(&v["pid"])?;
        if pid == u64::from(std::process::id()) {
            return None;
        }
        let visible = v["is_minimized"] != true
            && v["minimized"] != true
            && v["is_on_screen"] != false
            && v["on_current_space"] != false
            && v["is_visible"] != false
            && v["visible"] != false
            && v["hidden"] != true;
        Some(Self { app, pid, id: positive(&v["window_id"])?, title: title.to_string(), visible })
    }
    pub fn signature(&self) -> [u8; 32] {
        digest(json!([self.app.id, self.pid, self.id, self.title, self.visible]))
    }
    fn target(&self) -> Value {
        json!({"kind":"window","pid":self.pid,"window_id":self.id})
    }
}

async fn list(rpc: &mut impl Rpc, app: App) -> Outcome<Vec<Window>> {
    let answer = rpc.invoke("list_windows", json!({"app":app.search()})).await?;
    let windows = answer["windows"].as_array().or_else(|| answer.as_array()).ok_or(NO_TARGET)?;
    Ok(windows.iter().filter_map(|w| Window::parse(app, w)).collect())
}

pub(super) async fn windows(rpc: &mut impl Rpc, app: App, launch: bool) -> Outcome<Vec<Window>> {
    let current = list(rpc, app).await?;
    if !current.is_empty() || !launch {
        return Ok(current);
    }
    rpc.invoke("launch_app", app.launch()).await?;
    for _ in 0..10 {
        tokio::time::sleep(Duration::from_millis(220)).await;
        let current = list(rpc, app).await?;
        if !current.is_empty() {
            return Ok(current);
        }
    }
    Err(NO_TARGET)
}

pub(super) fn select(wins: Vec<Window>, title: Option<&str>) -> Outcome<Window> {
    let mut chosen = wins.into_iter().filter(|w| title.is_none_or(|t| w.title == t));
    let one = chosen.next().ok_or(NO_TARGET)?;
    (one.visible && chosen.next().is_none()).then_some(one).ok_or(NO_TARGET)
}

// The platform may expose plain text controls for a one-time code. Never return their values, or paste them.
pub(super) fn private(s: &str) -> bool {
    let lower = s.to_lowercase();
    [
        "password",
        "securetext",
        "passcode",
        "비밀번호",
        "암호",
        "인증번호",
        "인증 번호",
        "verification code",
        "one-time code",
        "security code",
        "login code",
        "パスワード",
        "認証コード",
        "密码",
        "验证码",
        "驗證碼",
    ]
    .iter()
    .any(|word| lower.contains(word))
        || lower.split(|c: char| !c.is_alphanumeric()).any(|w| matches!(w, "otp" | "2fa" | "totp"))
        || (4..=8).contains(&s.trim().len()) && s.trim().bytes().all(|b| b.is_ascii_digit())
}

pub(super) fn safe(s: &str, max: usize) -> String {
    if private(s) {
        return "[redacted]".into();
    }
    crate::verify::redact(s).chars().map(|c| if super::super::unsafe_char(c) { ' ' } else { c }).take(max).collect()
}

#[derive(Clone, Debug)]
pub(super) struct Row {
    pub role: String,
    pub label: String,
    pub value: String,
    pub has_value: bool,
    pub enabled: bool,
    pub hidden: bool,
    token: Option<String>,
    revision: Option<u64>,
    pub openable: bool,
    pub index: Option<u64>,
    pub parent: Option<u64>,
    identity: [u8; 32],
    // The label reads like a sign-in prompt ("비밀번호", "OTP"). Whether that refuses the window depends on where the
    // row sits, which only the whole frame knows.
    pub(super) private_label: bool,
}

impl Row {
    pub fn addressable(&self) -> bool {
        self.token.is_some() && !self.hidden
    }
    pub fn summary(&self) -> String {
        safe(&format!("{} · {} {}", self.role, self.label, self.value), 350)
    }
    pub fn accepts(&self, typing: bool) -> bool {
        if self.hidden
            || !self.enabled
            || self.token.is_none()
            || super::super::hidden(&self.label)
            || super::super::hidden(&self.value)
            || private(&self.label)
            || private(&self.value)
        {
            return false;
        }
        if typing {
            return self.editor();
        }
        matches!(
            self.role.as_str(),
            "button"
                | "checkbox"
                | "radiobutton"
                | "tab"
                | "tabitem"
                | "row"
                | "listitem"
                | "disclosuretriangle"
                | "switch"
                | "togglebutton"
        ) && (!self.label.is_empty() || !self.value.is_empty())
    }
    // Text a person wrote, as a chat shows it: a static text, a link or a read-only text area, never an input field.
    fn message_text(&self) -> bool {
        self.role == "textarea" || !self.editor()
    }
    pub fn editor(&self) -> bool {
        matches!(self.role.as_str(), "textfield" | "textarea" | "edit" | "textinput" | "textbox" | "searchfield" | "document")
    }
    fn parse(v: &Value, snapshot: &str) -> Outcome<Self> {
        let role = v["role"].as_str().unwrap_or_default().trim_start_matches("AX").trim_start_matches("ControlType.").to_ascii_lowercase();
        let label = v["label"].as_str().or_else(|| v["name"].as_str()).or_else(|| v["title"].as_str()).unwrap_or_default().to_string();
        let value = v["value"].as_str().unwrap_or_default().to_string();
        // The control's own kind (a secure text field) refuses the window wherever it sits. Its label can be what someone
        // wrote, so it is judged later, in the frame.
        let metadata = format!("{role} {} {} {}", v["subrole"], v["identifier"], v["automation_id"]);
        if private(&metadata) || ["is_password", "password", "secure", "is_secure", "protected"].iter().any(|&k| v[k] == true) {
            return Err(PRIVATE);
        }
        if role.chars().any(super::super::unsafe_char) || role.len() > 80 {
            return Err(STALE);
        }
        let mut index = v["index"].as_u64().or_else(|| v["element_index"].as_u64());
        if v["element_index"].as_u64().is_some_and(|i| Some(i) != index) {
            return Err(STALE);
        }
        let token = if let Some(token) = v["element_token"].as_str() {
            let (prefix, i) = token.split_once(':').ok_or(STALE)?;
            let i = i.parse::<u32>().map_err(|_| STALE)? as u64;
            if prefix != snapshot || index.is_some_and(|other| other != i) || token != format!("{snapshot}:{i}") {
                return Err(STALE);
            }
            index = Some(i);
            Some(token.to_string())
        } else {
            index.filter(|&i| u32::try_from(i).is_ok()).map(|i| format!("{snapshot}:{i}"))
        };
        Ok(Self {
            private_label: private(&label),
            role,
            label,
            value,
            has_value: v["value"].is_string(),
            index,
            parent: v["parent"].as_u64().or_else(|| v["parent_index"].as_u64()),
            identity: digest(json!([v["identifier"], v["automation_id"], v["frame"], v["selected"], v["parent"], v["index"]])),
            token,
            revision: None,
            openable: v["actions"].as_array().is_some_and(|a| a.iter().any(|v| matches!(v.as_str(), Some("AXOpen" | "open" | "Open")))),
            enabled: v["enabled"] != false && v["is_enabled"] != false && v["disabled"] != true,
            hidden: v["hidden"] == true
                || v["visible"] == false
                || v["is_visible"] == false
                || v["offscreen"] == true
                || v["is_offscreen"] == true,
        })
    }
}

// The row is a table cell, a list row or sits inside one.
fn in_cell(rows: &[Row], row: &Row) -> bool {
    let cell = |r: &Row| matches!(r.role.as_str(), "cell" | "row" | "listitem");
    let mut current = row;
    for _ in 0..24 {
        if cell(current) {
            return true;
        }
        let Some(parent) = current.parent.and_then(|id| rows.iter().find(|a| a.index == Some(id))) else { return false };
        current = parent;
    }
    false
}

pub(super) struct Frame {
    pub rows: Vec<Row>,
    pub truncated: bool,
}
impl Frame {
    fn parse(win: &Window, v: &Value) -> Outcome<Self> {
        if !v["degraded_reason"].is_null() && v["degraded_reason"] != "" {
            return Err(NO_TARGET);
        }
        if !win.visible
            || (v.get("app_name").is_some() || v.get("bundle_id").is_some()) && !win.app.matches(v)
            || v.get("pid").is_some() && positive(&v["pid"]) != Some(win.pid)
            || v.get("window_id").is_some() && positive(&v["window_id"]) != Some(win.id)
            || v["window_title"].as_str().is_some_and(|s| s != win.title)
        {
            return Err(STALE);
        }
        let snapshot = v["snapshot_id"].as_str().filter(|s| clean(s, 80)).ok_or(NO_TARGET)?;
        let elements = v["elements"].as_array().filter(|e| !e.is_empty() && e.len() <= 300).ok_or(NO_TARGET)?;
        let mut rows = elements.iter().map(|el| Row::parse(el, snapshot)).collect::<Outcome<Vec<_>>>()?;
        for row in &mut rows {
            row.revision = v["ui_tree_revision"].as_u64();
        }
        let mut ids = std::collections::HashSet::new();
        if rows.iter().filter_map(|r| r.index).any(|id| !ids.insert(id)) {
            return Err(STALE);
        }
        // A sign-in window shows itself in its title and in the labels of its fields and prompts. In KakaoTalk only, a
        // message in a chat cell that says "비밀번호" or "OTP" is what someone wrote, not a sign-in prompt: the room is
        // still read, and that row's text is never shown. KakaoTalk shows messages as text areas in cells, so a text
        // area there cannot be told from a code field; a text field in a cell, or any such row in another app, refuses
        // the window.
        let chat = win.app == KAKAO;
        if private(&win.title) || rows.iter().any(|r| r.private_label && !(chat && r.message_text() && in_cell(&rows, r))) {
            return Err(PRIVATE);
        }
        Ok(Self { rows, truncated: v["truncated"] == true || v["truncation_reason"].as_str().is_some_and(|s| !s.is_empty()) })
    }
    pub fn signature(&self) -> [u8; 32] {
        digest(json!([
            self.truncated,
            self.rows
                .iter()
                .map(|r| json!([r.identity, r.index, r.parent, r.role, r.label, r.value, r.has_value, r.enabled, r.hidden, r.openable]))
                .collect::<Vec<_>>()
        ]))
    }
    pub fn verify_effect(&self, after: &Self, index: usize, text: Option<&str>) -> Outcome<()> {
        if after.truncated || after.signature() == self.signature() {
            return Err(UNKNOWN);
        }
        if let Some(s) = text {
            let before = self.rows.get(index).ok_or(UNKNOWN)?;
            let updated = after.rows.get(index).ok_or(UNKNOWN)?;
            if updated.hidden
                || !updated.has_value
                || updated.role != before.role
                || updated.label != before.label
                || updated.index != before.index
                || updated.parent != before.parent
                || updated.identity != before.identity
                || updated.value.matches(s).count() <= before.value.matches(s).count()
            {
                return Err(UNKNOWN);
            }
        }
        Ok(())
    }

    pub fn expose(&self, key: Uuid, query: Option<&str>, w: &Window) -> (Value, Vec<usize>) {
        let mut allowed = Vec::new();
        let query = query.unwrap_or_default().to_lowercase();
        let rows = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, e)| !e.hidden && (e.label.len() + e.value.len() > 0 || e.editor()))
            .filter(|(_, r)| r.summary().to_lowercase().contains(&query))
            .take(60)
            .map(|(index, r)| {
                let display = |s: &str, len| {
                    // A 4–8 digit calculator display is a result rather than a one-time credential.
                    if w.app == CALCULATOR && !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) {
                        s.chars().take(len).collect()
                    } else {
                        safe(s, len)
                    }
                };
                // A row labelled like a sign-in prompt was let through as a chat message: none of its text is shown.
                let value = if r.private_label { "[redacted]".to_string() } else { display(&r.value, 420) };
                let mut info = json!({"role":r.role,"label":display(&r.label,130),"value":value});
                if !self.truncated && (r.accepts(false) || r.accepts(true)) {
                    allowed.push(index);
                    info["element"] = json!(format!("{key}:{index}"));
                    info["operation"] = json!(if r.editor() { "type" } else { "click" });
                }
                info
            })
            .collect::<Vec<_>>();
        (json!({"app":w.app.id,"window":safe(&w.title,200),"elements":rows,"limited":self.truncated||rows.len()==60}), allowed)
    }
}

pub(super) async fn observe(rpc: &mut impl Rpc, w: &Window) -> Outcome<Frame> {
    if !w.visible {
        return Err(NO_TARGET);
    }
    let state = rpc
        .invoke(
            "get_window_state",
            json!({"pid":w.pid,"window_id":w.id,"tree_format":"elements",
        "include_screenshot":false,"max_elements":250}),
        )
        .await?;
    Frame::parse(w, &state)
}

pub(super) async fn act(rpc: &mut impl Rpc, w: &Window, row: &Row, method: &'static str, text: Option<&str>) -> Outcome<()> {
    if !w.visible || row.hidden || !row.enabled {
        return Err(NO_TARGET);
    }
    let mut args = json!({"target":w.target(),"element_token":row.token.as_deref().ok_or(STALE)?,"delivery_mode":"background"});
    if let Some(revision) = row.revision {
        args["ui_tree_revision"] = json!(revision);
    }
    let method = match (method, text) {
        ("open", None) if row.openable => {
            args["action"] = json!("open");
            "click"
        }
        ("click", None) => "click",
        ("type_text", Some(s)) => {
            args["text"] = json!(s);
            args["literal"] = json!(true);
            "type_text"
        }
        _ => return Err(NO_TARGET),
    };
    let answer = rpc.invoke(method, args).await?;
    if answer["delivered"] == false || answer["effect"] == "unverifiable" {
        return Err(UNKNOWN);
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn returned_handles_are_scoped_to_the_query_and_the_visible_result_limit() {
        let w = Window { visible: true, app: CALCULATOR, id: 1, pid: 42, title: "Calculator".into() };
        let rows = (0..75).map(|i| json!({"index":i,"label":format!("Key {i}"),"role":"AXButton"})).collect::<Vec<_>>();
        let frame = Frame::parse(&w, &json!({"snapshot_id":"s01","elements":rows})).unwrap();
        let (_, allowed) = frame.expose(Uuid::new_v4(), Some("Key 34"), &w);
        assert_eq!(allowed, [34]);
        let (_, allowed) = frame.expose(Uuid::new_v4(), None, &w);
        assert_eq!(allowed.len(), 60);
        assert!(!allowed.contains(&60));
        let limited = Frame::parse(&w, &json!({"snapshot_id":"s02","elements":rows,"truncated":true})).unwrap();
        assert_ne!(frame.signature(), limited.signature());
        assert!(limited.expose(Uuid::new_v4(), None, &w).1.is_empty());
        let num = json!({"snapshot_id":"z","elements":[{"role":"AXStaticText","value":"12345"}]});
        let (read, _) = Frame::parse(&w, &num).unwrap().expose(Uuid::new_v4(), None, &w);
        assert_eq!(read["elements"][0]["value"], "12345");
        let mut locked = num;
        locked["degraded_reason"] = json!("screen_locked");
        assert!(Frame::parse(&w, &locked).is_err());
    }
    #[test]
    fn typing_is_only_confirmed_in_the_same_visible_control() {
        let window = Window { pid: 89, app: CALCULATOR, id: 5, title: "Sheet".into(), visible: true };
        let view = |a: &str, b: &str, hidden: bool| {
            Frame::parse(
                &window,
                &json!({"snapshot_id":"s","elements":[
                    {"index":0,"role":"AXTextField","value":a,"hidden":hidden},
                    {"index":1,"role":"AXTextField","value":b}
                ]}),
            )
            .unwrap()
        };
        let original = view("", "", false);
        assert_eq!(original.verify_effect(&view("new", "", false), 0, Some("new")), Ok(()));
        assert_eq!(original.verify_effect(&view("", "new", false), 0, Some("new")), Err(UNKNOWN));
        assert_eq!(original.verify_effect(&view("new", "", true), 0, Some("new")), Err(UNKNOWN));
        assert_eq!(original.verify_effect(&original, 0, None), Err(UNKNOWN));
    }
    #[test]
    fn rejects_a_wrong_app_pid_or_hidden_target() {
        let p = json!({"window_id":32,"pid":88,"app_name":"Terminal","title":"Calculator"});
        assert!(Window::parse(CALCULATOR, &p).is_none());
        let p = json!({"window_id":32,"pid":88,"app_name":"Calculator","title":"Test","minimized":true});
        let hidden = Window::parse(CALCULATOR, &p).unwrap();
        assert!(!hidden.visible);
        assert!(select(vec![hidden.clone()], None).is_err());
        let visible = Window { visible: true, id: 3, ..hidden.clone() };
        assert!(select(vec![visible, hidden], Some("Test")).is_err());
        let r = Row::parse(&json!({"role":"AXButton","label":"1","hidden":true,"index":0}), "s1").unwrap();
        assert!(!r.accepts(false));
    }
}

#[cfg(test)]
mod integrity {
    use super::*;
    #[test]
    fn untrusted_labels_cannot_reorder_prompt_content_or_forge_a_control() {
        let text = "ok\n\u{202e}cancel";
        let row = Row::parse(&json!({"role":"AXButton","label":text,"element_index":1}), "a").unwrap();
        assert!(!row.accepts(false));
        assert_eq!(row.index, Some(1));
        assert!(!row.summary().contains(['\u{202e}', '\n']));
        for v in [
            json!({"index":1,"element_token":"wrong:1"}),
            json!({"element_index":1,"element_token":"a:2"}),
            json!({"role":"Edit","is_password":true}),
        ] {
            assert!(Row::parse(&v, "a").is_err());
        }
        for s in ["Your verification code is 672890", "OTP 9564", "123456"] {
            assert_eq!(safe(s, 500), "[redacted]");
        }
    }
}

// MC-419 review: only KakaoTalk's message cells hold what someone wrote. Elsewhere a row labelled like a sign-in
// prompt still refuses the window, and a message row that reads like one never shows its text.
#[cfg(test)]
mod private_rows {
    use super::*;
    fn tree(field: &str) -> Value {
        json!({"snapshot_id":"n1","elements":[
            {"role":"AXWindow","index":0,"label":"Notes"},
            {"role":"AXRow","index":1,"parent":0},
            {"role":"AXCell","index":2,"parent":1},
            {"role":field,"index":3,"parent":2,"label":"Bank password","value":"pin 4821 pw Tr0ub4dor&3"}
        ]})
    }
    #[test]
    fn a_password_row_outside_kakaotalk_still_refuses_the_window() {
        // Calculator is on both platforms' lists (Notes is Mac-only).
        let w = Window { visible: true, app: CALCULATOR, id: 7, pid: 77, title: "Notes".into() };
        for field in ["AXStaticText", "AXTextArea", "AXLink"] {
            assert_eq!(Frame::parse(&w, &tree(field)).err(), Some(PRIVATE), "{field}");
        }
    }
    #[test]
    fn a_kakaotalk_cell_labelled_like_a_code_is_read_without_its_text() {
        let w = Window { visible: true, app: KAKAO, id: 2, pid: 712, title: "Work".into() };
        let page = json!({"snapshot_id":"k9","elements":[
            {"role":"AXWindow","index":0,"label":"Work"},
            {"role":"AXCell","index":1,"parent":0},
            {"role":"AXTextArea","index":2,"parent":1,"label":"인증번호","value":"A7K-93Q"}
        ]});
        let frame = Frame::parse(&w, &page).unwrap();
        let view = serde_json::to_string(&frame.expose(Uuid::new_v4(), None, &w).0).unwrap();
        assert!(!view.contains("A7K-93Q"), "{view}");
    }
}
