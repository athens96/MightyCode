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
    assert_eq!(locate(&mut f, "Work").await.err(), Some(NO_TRANSCRIPT));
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
    assert_eq!(locate(&mut f, "Work").await.err(), Some(NOT_OPENABLE));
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

// KakaoTalk for Mac names none of its containers: the messages sit in one unnamed list.
fn unnamed(snap: &str) -> Value {
    json!({"pid":712,"window_id":2,"snapshot_id":snap,"elements":[
        {"role":"AXScrollArea","index":10},
        {"role":"AXTable","index":11,"parent":10},
        {"role":"AXRow","index":12,"parent":11},
        {"role":"AXStaticText","index":13,"parent":12,"value":"older"},
        {"role":"AXStaticText","index":14,"parent":12,"value":"newest"},
        {"role":"AXScrollArea","index":20},
        {"role":"AXTextArea","index":21,"parent":20,"value":"","element_token":format!("{snap}:21")},
        {"role":"AXButton","index":22,"label":SEND[0],"element_token":format!("{snap}:22")},
        {"role":"AXStaticText","index":30,"value":"title bar text"}
    ]})
}
#[tokio::test]
async fn a_single_unnamed_message_list_is_the_transcript() {
    let mut f = Fixture { windows: vec![rooms(); 4].into(), frames: vec![unnamed("u1")].into(), ..Fixture::default() };
    let (_, frame) = locate(&mut f, "Work").await.unwrap();
    assert_eq!(messages(&frame, 30).unwrap(), ["older", "newest"]);
    assert!(reply_ready(&frame));
    assert!(f.actions.is_empty());
}
#[tokio::test]
async fn two_unnamed_lists_or_a_list_holding_an_editor_are_not_a_transcript() {
    for case in 0..3 {
        let mut page = unnamed("u1");
        let rows = page["elements"].as_array_mut().unwrap();
        match case {
            0 => rows.push(json!({"role":"AXList","index":40})),
            1 => rows[6]["parent"] = json!(11),
            _ => rows[1]["label"] = json!("Members"),
        }
        if case == 0 {
            rows.push(json!({"role":"AXStaticText","index":41,"parent":40,"value":"member"}));
        }
        let mut f = Fixture { windows: vec![rooms(); 4].into(), frames: vec![page].into(), ..Fixture::default() };
        assert_eq!(locate(&mut f, "Work").await.err(), Some(NO_TRANSCRIPT), "{case}");
    }
}
#[tokio::test]
async fn each_failed_step_has_its_own_reason() {
    // No room window and no matching row or search field in the room list.
    let mut f = Fixture { windows: vec![json!({"windows":[window(1,"KakaoTalk")]})].into(), ..Fixture::default() };
    f.frames.push_back(json!({"window_id":1,"snapshot_id":"a","elements":[{"role":"AXRow","label":"Other","element_token":"a:1"}]}));
    assert_eq!(locate(&mut f, "Work").await.err(), Some(NO_SEARCH));
    // Two rows with the room name.
    let mut f = Fixture { windows: vec![json!({"windows":[window(1,"KakaoTalk")]})].into(), ..Fixture::default() };
    f.frames.push_back(json!({"window_id":1,"snapshot_id":"a","elements":[
        {"role":"AXRow","label":"Work","actions":["AXOpen"],"element_token":"a:1"},
        {"role":"AXRow","label":"Work","actions":["AXOpen"],"element_token":"a:2"}]}));
    assert_eq!(locate(&mut f, "Work").await.err(), Some(NO_ROOM));
    // A room list that was cut short.
    let mut f = Fixture { windows: vec![json!({"windows":[window(1,"KakaoTalk")]})].into(), ..Fixture::default() };
    f.frames.push_back(
        json!({"window_id":1,"snapshot_id":"a","truncated":true,"elements":[{"role":"AXRow","label":"Work","element_token":"a:1"}]}),
    );
    assert_eq!(locate(&mut f, "Work").await.err(), Some(LIST_LIMITED));
    assert!(f.actions.is_empty());
}
#[tokio::test]
async fn the_outline_names_containers_but_never_message_text() {
    let mut page = unnamed("u1");
    page["elements"][1]["label"] = json!("Members");
    let mut f = Fixture { windows: vec![rooms(); 4].into(), frames: vec![page].into(), ..Fixture::default() };
    let (_, frame) = find(&mut f, "Work").await.unwrap();
    assert!(!has_transcript(&frame));
    let text = outline(&frame).to_string();
    assert!(text.contains("Members"));
    for secret in ["older", "newest", "title bar text"] {
        assert!(!text.contains(secret), "{secret}");
    }
    assert!(text.contains("\"role\":\"table\"") && text.contains("\"hasText\":true"));
    // MC-417: a group (a message bubble) is described by its role, never its label.
    let mut page = unnamed("u2");
    page["elements"][1]["role"] = json!("AXGroup");
    page["elements"][1]["label"] = json!("see you at 7 tonight");
    let mut f = Fixture { windows: vec![rooms(); 4].into(), frames: vec![page].into(), ..Fixture::default() };
    let (_, frame) = find(&mut f, "Work").await.unwrap();
    let text = outline(&frame).to_string();
    assert!(!text.contains("see you at 7"), "{text}");
}

// The tree KakaoTalk for Mac returned for a room window (roles and nesting as cua-driver reported them): each message
// is a read-only text area in a cell directly under the window, the message box and send button sit beside the cells,
// and the walk stops at 250 nodes inside the menu bar that follows the window.
fn kakao_mac(snap: &str, draft: &str, last: &str) -> Value {
    json!({"pid":712,"window_id":2,"snapshot_id":snap,"truncated":true,"elements":[
        {"role":"AXWindow","index":0,"label":"Work"},
        {"role":"AXCell","index":1,"parent":0},
        {"role":"AXTextArea","index":2,"parent":1,"value":"older"},
        {"role":"AXLink","index":3,"parent":2,"label":"older"},
        {"role":"AXCell","index":4,"parent":0},
        {"role":"AXCell","index":5,"parent":0},
        {"role":"AXTextArea","index":6,"parent":5,"value":last},
        {"role":"AXLink","index":7,"parent":6,"label":last},
        {"role":"AXButton","index":8,"parent":0},
        {"role":"AXSlider","index":9,"parent":0,"value":"1"},
        {"role":"AXTextArea","index":10,"parent":0,"value":draft},
        {"role":"AXButton","index":11,"parent":0,"label":SEND[0]},
        {"role":"AXMenuBar","index":12,"label":"menu"},
        {"role":"AXMenuBarItem","index":13,"parent":12,"label":"File"}
    ]})
}
#[tokio::test]
async fn kakao_for_mac_messages_are_text_areas_in_cells() {
    let mut f = Fixture { windows: vec![rooms(); 4].into(), frames: vec![kakao_mac("k1", "", "newest")].into(), ..Fixture::default() };
    let (_, frame) = locate(&mut f, "Work").await.unwrap();
    assert_eq!(messages(&frame, 30).unwrap(), ["older", "newest"]);
    // The message box is the one text area outside the cells, and the window was read in full before the menu bar.
    assert_eq!(editor(&frame).unwrap().index, Some(10));
    assert!(complete(&frame));
    assert_eq!(reply_issue(&frame), None);
    assert!(f.actions.is_empty());
}
#[tokio::test]
async fn kakao_for_mac_sends_once_through_the_box_outside_the_cells() {
    let mut f = Fixture {
        windows: vec![rooms(); 12].into(),
        frames: vec![
            kakao_mac("k1", "", "last"),
            kakao_mac("k2", "", "last"),
            kakao_mac("k3", "ok", "last"),
            kakao_mac("kf", "ok", "last"),
            kakao_mac("k4", "", "ok"),
        ]
        .into(),
        ..Fixture::default()
    };
    let result = attempt(&mut f).await.unwrap();
    assert_eq!(result["deliveryConfirmed"], false);
    assert_eq!(f.actions.len(), 2);
    assert_eq!(f.actions[0].1["element_token"], "k2:10");
    assert_eq!(f.actions[1].1["element_token"], "kf:11");
}
#[tokio::test]
async fn a_cut_window_or_a_second_box_gives_no_reply_or_no_transcript() {
    // Cut inside the window: no root row after it, so another box could be missing. Reading is allowed, replying is not.
    let mut page = kakao_mac("k1", "", "newest");
    page["elements"].as_array_mut().unwrap().truncate(12);
    let mut f = Fixture { windows: vec![rooms(); 4].into(), frames: vec![page].into(), ..Fixture::default() };
    let (_, frame) = locate(&mut f, "Work").await.unwrap();
    assert_eq!(messages(&frame, 30).unwrap(), ["older", "newest"]);
    assert_eq!(reply_issue(&frame), Some(LIMITED));
    assert!(outline(&frame).to_string().contains("\"blank\":true"));
    // A long room cut before the message box: its cells are still read, as limited, and nothing can be sent.
    let mut page = kakao_mac("k1", "", "newest");
    page["elements"].as_array_mut().unwrap().truncate(8);
    let mut f = Fixture { windows: vec![rooms(); 4].into(), frames: vec![page].into(), ..Fixture::default() };
    let (_, frame) = locate(&mut f, "Work").await.unwrap();
    assert_eq!(messages(&frame, 30).unwrap(), ["older", "newest"]);
    assert!(!complete(&frame));
    assert_eq!(reply_issue(&frame), Some(LIMITED));
    // The same tree read in full has no message box, so it is not a room and nothing is read.
    let mut page = kakao_mac("k1", "", "newest");
    page["elements"].as_array_mut().unwrap().truncate(8);
    page["truncated"] = json!(false);
    let mut f = Fixture { windows: vec![rooms(); 4].into(), frames: vec![page].into(), ..Fixture::default() };
    assert_eq!(locate(&mut f, "Work").await.err(), Some(NO_TRANSCRIPT));
    // A second text area outside the cells: the window is not a recognisable room, so nothing is read.
    let mut page = kakao_mac("k1", "", "newest");
    page["elements"].as_array_mut().unwrap().push(json!({"role":"AXTextArea","index":14,"parent":0,"value":""}));
    let mut f = Fixture { windows: vec![rooms(); 4].into(), frames: vec![page].into(), ..Fixture::default() };
    assert_eq!(locate(&mut f, "Work").await.err(), Some(NO_TRANSCRIPT));
    // A box that already holds text is never used.
    let mut f = Fixture { windows: vec![rooms(); 4].into(), frames: vec![kakao_mac("k1", "draft", "newest")].into(), ..Fixture::default() };
    let (_, frame) = locate(&mut f, "Work").await.unwrap();
    assert_eq!(reply_issue(&frame), Some(NOT_BLANK));
}

// MC-419: a message that mentions a password or a one-time code is what someone wrote, not a sign-in prompt.
#[tokio::test]
async fn a_message_about_a_password_is_read_but_a_sign_in_window_is_not() {
    use super::super::PRIVATE;
    let read = |page: Value, room: &str| {
        let title = room.to_string();
        async move {
            let mut f = Fixture {
                windows: vec![json!({"windows":[window(1,"KakaoTalk"),window(2,&title)]}); 4].into(),
                frames: vec![page].into(),
                ..Fixture::default()
            };
            let result = locate(&mut f, &title).await.map(|(_, frame)| messages(&frame, 30).unwrap());
            assert!(f.actions.is_empty());
            result
        }
    };
    // The words sit in the text area of a cell and in the link inside it: the room is read and that message redacted.
    let words = kakao_mac("k1", "", "비밀번호 바꿨어, OTP 는 문자로 와");
    assert_eq!(read(words, "Work").await.unwrap(), ["older", "[redacted]"]);
    let mut english = kakao_mac("k1", "", "what is the wifi password?");
    english["elements"][1]["label"] = json!("Your verification code is below");
    assert_eq!(read(english, "Work").await.unwrap(), ["older", "[redacted]"]);

    // A secure text field refuses the window wherever it sits, also inside a cell.
    let mut secure = kakao_mac("k1", "", "newest");
    secure["elements"][10]["role"] = json!("AXSecureTextField");
    assert_eq!(read(secure, "Work").await.err(), Some(PRIVATE));
    let mut secure = kakao_mac("k1", "", "newest");
    secure["elements"].as_array_mut().unwrap().push(json!({"role":"AXTextField","subrole":"AXSecureTextField","index":14,"parent":4}));
    assert_eq!(read(secure, "Work").await.err(), Some(PRIVATE));
    // A sign-in prompt outside the cells, or a code field inside one, still refuses it.
    let mut prompt = kakao_mac("k1", "", "newest");
    prompt["elements"].as_array_mut().unwrap().push(json!({"role":"AXStaticText","index":14,"parent":0,"label":"비밀번호"}));
    assert_eq!(read(prompt, "Work").await.err(), Some(PRIVATE));
    let mut code = kakao_mac("k1", "", "newest");
    code["elements"].as_array_mut().unwrap().push(json!({"role":"AXTextField","index":14,"parent":4,"label":"인증번호"}));
    assert_eq!(read(code, "Work").await.err(), Some(PRIVATE));
    // A window whose title is a sign-in prompt is refused before anything in it is looked at.
    let mut titled = kakao_mac("k1", "", "newest");
    titled["elements"][0]["label"] = json!("Enter your password");
    assert_eq!(read(titled, "Enter your password").await.err(), Some(PRIVATE));
}
