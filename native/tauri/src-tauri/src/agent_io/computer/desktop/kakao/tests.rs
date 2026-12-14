use super::*;
use std::collections::VecDeque;

#[derive(Default)]
struct Fixture {
    windows: VecDeque<Value>,
    frames: VecDeque<Value>,
    actions: Vec<(&'static str, Value)>,
    fail_click: bool,
}
impl Rpc for Fixture {
    async fn invoke(&mut self, method: &'static str, args: Value) -> Outcome<Value> {
        match method {
            "list_windows" => self.windows.pop_front().ok_or(NO_TARGET),
            "get_window_state" => {
                assert_eq!(args["include_screenshot"], false);
                assert_eq!(args["tree_format"], "elements");
                self.frames.pop_front().ok_or(NO_TARGET)
            }
            "launch_app" => {
                self.actions.push((method, args));
                Ok(json!({"pid":712}))
            }
            "click" | "type_text" => {
                assert_eq!(args["target"]["kind"], "window");
                assert_eq!(args["target"]["pid"], 712);
                assert_eq!(args["delivery_mode"], "background");
                assert!(args.get("x").is_none() && args.get("y").is_none());
                self.actions.push((method, args));
                if self.fail_click && method == "click" { Err(UNKNOWN) } else { Ok(json!({"ok":true})) }
            }
            _ => panic!("Unexpected method {method}"),
        }
    }
}
use super::super::NO_TARGET;
fn window(id: u64, title: &str) -> Value {
    json!({"window_id":id,"title":title,"app_name":"KakaoTalk","pid":712})
}
fn rooms() -> Value {
    json!({"windows":[window(1,"KakaoTalk"),window(2,"Work")]})
}
fn frame(snap: &str, draft: &str, last: &str) -> Value {
    json!({"pid":712,"window_id":2,"snapshot_id":snap,"elements":[
        {"role":"AXStaticText","parent":17,"value":"old"},
        {"role":"AXStaticText","parent":17,"value":"hidden","visible":false},
        {"role":"AXStaticText","parent":17,"value":last},
        {"role":"AXTextArea","label":"Message","value":draft,"element_token":format!("{snap}:3")},
        {"role":"AXButton","label":SEND[0],"enabled":!draft.is_empty(),"element_token":format!("{snap}:4")},
        {"role":"AXList","label":"Chat messages","index":17},
        {"role":"AXStaticText","value":"sidebar must not leak"}
    ]})
}
fn fixture() -> Fixture {
    Fixture {
        windows: vec![rooms(); 12].into(),
        frames: vec![
            frame("s1", "", "last"),
            frame("s2", "", "last"),
            frame("s3", "ok", "last"),
            frame("final", "ok", "last"),
            frame("s4", "", "ok"),
        ]
        .into(),
        ..Fixture::default()
    }
}
async fn attempt(f: &mut Fixture) -> Outcome<Value> {
    let (w, s) = locate(f, "Work").await?;
    send(f, "Work", "ok", w.signature(), s.signature()).await
}
#[tokio::test]
async fn the_read_is_bounded_and_the_click_uses_the_token_after_typing() {
    let mut f = fixture();
    let (w, s) = locate(&mut f, "Work").await.unwrap();
    assert_eq!(messages(&s, 1).unwrap(), ["last"]);
    assert_eq!(messages(&s, 30).unwrap(), ["old", "last"]);
    assert!(f.actions.is_empty());
    let result = send(&mut f, "Work", "ok", w.signature(), s.signature()).await.unwrap();
    assert_eq!(result["deliveryConfirmed"], false);
    assert_eq!(f.actions.len(), 2);
    assert_eq!(f.actions[0].1["element_token"], "s2:3");
    assert_eq!(f.actions[1].1["element_token"], "final:4");
    assert_eq!(f.actions[1].1["target"]["window_id"], 2);
}

#[tokio::test]
async fn launches_only_kakao_and_selects_the_single_matching_row() {
    let mut f = fixture();
    f.windows.push_front(json!({"windows":[window(1,"KakaoTalk")]}));
    f.windows.push_front(json!({"windows":[]}));
    f.frames.push_front(json!({"window_id":1,"snapshot_id":"a","elements":[
        {"role":"AXRow","label":"Other","element_token":"a:1"},
        {"role":"AXRow","label":"Work","actions":["AXOpen"],"element_token":"a:2"}]}));
    let (_, page) = locate(&mut f, "Work").await.unwrap();
    assert_eq!(messages(&page, 1).unwrap(), ["last"]);
    assert_eq!(f.actions.len(), 2);
    assert_eq!(f.actions[0].0, "launch_app");
    assert_eq!(f.actions[1].0, "click");
    assert_eq!(f.actions[1].1["action"], "open");
    assert_eq!(f.actions[1].1["element_token"], "a:2");
}

#[tokio::test]
async fn ambiguity_stale_state_and_a_different_recipient_do_not_type() {
    for case in 0..8 {
        let mut f = fixture();
        match case {
            0 => f.windows[0] = json!({"windows":[window(2,"Work"),window(3,"Work")]}),
            1 => f.windows[2] = json!({"windows":[window(2,"Other")]}),
            2 => f.windows[2] = json!({"windows":[window(4,"Work")]}),
            3 => f.frames[1] = frame("s2", "someone else's draft", "last"),
            4 => f.frames[1] = frame("s2", "", "new message"),
            5 => f.frames[1]["elements"][3]["element_token"] = json!("old:3"),
            6 => f.frames[1]["elements"][3]["role"] = json!("AXSecureTextField"),
            _ => f.frames[1]["window_id"] = json!(88),
        }
        assert!(attempt(&mut f).await.is_err(), "{case}");
        assert!(f.actions.is_empty(), "{case}");
    }
}
#[tokio::test]
async fn an_existing_draft_is_never_overwritten_and_new_text_is_not_forwarded() {
    let mut f = fixture();
    f.frames[0] = frame("s1", "draft", "last");
    f.frames[1] = frame("s2", "draft", "last");
    assert!(attempt(&mut f).await.is_err());
    assert!(f.actions.is_empty());
    for case in 0..4 {
        let mut f = fixture();
        match case {
            0 => f.frames[2] = frame("s3", "changed", "last"),
            1 => f.windows[4] = json!({"windows":[window(2,"Other")]}),
            2 => f.frames[2]["elements"][4]["label"] = json!("Delete"),
            _ => f.frames[2] = frame("s3", "ok", "another message"),
        }
        assert!(attempt(&mut f).await.is_err());
        assert_eq!(f.actions.len(), 1);
        assert_eq!(f.actions[0].0, "type_text");
    }
}
#[tokio::test]
async fn never_replays_an_uncertain_send() {
    for fail in [true, false] {
        let mut f = fixture();
        f.fail_click = fail;
        f.frames[4] = frame("s4", "ok", "last");
        assert_eq!(attempt(&mut f).await, Err(UNKNOWN));
        assert_eq!(f.actions.iter().filter(|(op, _)| *op == "click").count(), 1);
    }
}

#[tokio::test]
async fn a_button_is_not_a_chat_and_unrelated_text_is_not_a_transcript() {
    let mut f = fixture();
    f.windows.push_front(json!({"windows":[window(1,"KakaoTalk")]}));
    f.frames.push_front(json!({"window_id":1,"snapshot_id":"a","elements":[
        {"role":"AXButton","label":"Work","element_token":"a:2"}]}));
    assert!(locate(&mut f, "Work").await.is_err());
    assert!(f.actions.is_empty());
    let mut f = fixture();
    f.frames[0]["elements"][5]["label"] = json!("Contacts");
    assert!(locate(&mut f, "Work").await.is_err());
    assert!(f.actions.is_empty());
}
#[tokio::test]
async fn text_changed_just_before_dispatch_is_left_in_the_editor() {
    let mut f = fixture();
    f.frames[3] = frame("latest", "different", "last");
    assert_eq!(attempt(&mut f).await, Err(DRAFT));
    assert_eq!(f.actions.len(), 1);
}

#[tokio::test]
async fn a_non_openable_room_row_never_uses_a_coordinate_fallback() {
    let mut f = fixture();
    f.windows.push_front(json!({"windows":[window(1,"KakaoTalk")]}));
    f.frames.push_front(json!({"window_id":1,"snapshot_id":"a","elements":[
        {"role":"AXRow","label":"Work","actions":["AXPress"],"element_token":"a:1"}]}));
    assert!(matches!(locate(&mut f, "Work").await, Err(MANUAL)));
    assert!(f.actions.is_empty());
}

#[tokio::test]
async fn reading_does_not_grant_reply_capability_without_a_unique_blank_composer() {
    for case in 0..5 {
        let mut f = fixture();
        match case {
            0 => {
                f.frames[0]["elements"].as_array_mut().unwrap().remove(4);
            }
            1 => {
                f.frames[0]["elements"].as_array_mut().unwrap().remove(3);
            }
            2 => f.frames[0]["truncated"] = json!(true),
            3 => f.frames[0]["elements"][3]["value"] = json!("draft"),
            _ => f.frames[0]["truncation_reason"] = json!("max_elements"),
        }
        let (_, frame) = locate(&mut f, "Work").await.unwrap();
        assert_eq!(messages(&frame, 1).unwrap(), ["last"]);
        assert!(!reply_ready(&frame));
        assert!(f.actions.is_empty());
    }
}
