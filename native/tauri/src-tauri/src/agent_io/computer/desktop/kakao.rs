//! KakaoTalk is deliberately absent from the generic app list. A chat has its own read and send actions.
use super::inspect::Row;
use super::{Frame, KAKAO, Outcome, Rpc, STALE, UNKNOWN, Value, Window, act, clean, json, observe, safe, select, windows};

// Each stop names the step that failed, so the person knows what to change. None of them carries room names,
// previews or messages. Never fall back to coordinates or paste.
const NO_ROOM: &str = "KakaoTalk has no window titled exactly with this room name, and its room list shows no single row with that name. Have the person open the room in its own window and check that the window title matches the room name exactly.";
const LIST_LIMITED: &str = "The KakaoTalk room list is too long to read safely. Have the person open the room in its own window.";
const NO_SEARCH: &str = "No window of this room is open, and the KakaoTalk room list has no single empty search field. Have the person open the room in its own window.";
const SEARCH_FAILED: &str = "Searching the KakaoTalk room list did not take effect. Have the person open the room in its own window.";
const NOT_OPENABLE: &str = "The matching room row cannot be opened through accessibility. Have the person open the room in its own window.";
const NOT_OPENED: &str =
    "The room did not open in a window titled exactly with the room name. Have the person open it in its own window and check the title.";
const CHANGED: &str = "The room window changed while it was being read. Ask the person to leave it open and request a fresh read.";
const NO_COMPOSER: &str = "This room window has no single message box with a send button. Nothing was sent.";
pub(super) const NO_TRANSCRIPT: &str =
    "The room window is open, but KakaoTalk does not expose its messages as an identifiable chat transcript. Nothing was read or sent.";
const DRAFT: &str = "The draft or recipient changed. Do not send. Ask the person to review the draft in KakaoTalk.";
const SEND: [&str; 6] = ["전송", "보내기", "send", "送信", "发送", "傳送"];
const SEARCH: [&str; 7] = ["검색", "채팅방 검색", "search", "search chats", "検索", "搜索", "搜尋"];

fn main_window(title: &str) -> bool {
    matches!(title, "KakaoTalk" | "카카오톡" | "カカオトーク")
}
pub(super) fn valid_room(room: &str) -> bool {
    clean(room, 100) && !main_window(room) && !matches!(room, "Login" | "로그인" | "KakaoTalk Login" | "설정" | "Settings")
}
fn single<'a>(rows: impl Iterator<Item = &'a Row>, missing: &'static str) -> Outcome<&'a Row> {
    let mut it = rows;
    let Some(first) = it.next() else { return Err(missing) };
    if it.next().is_some() {
        return Err(missing);
    }
    Ok(first)
}
fn named(r: &Row, labels: &[&str]) -> bool {
    labels.iter().any(|word| r.label.trim().eq_ignore_ascii_case(word))
}
fn room_rows<'a>(frame: &'a Frame, room: &'a str) -> impl Iterator<Item = &'a Row> {
    frame.rows.iter().filter(move |r| {
        if r.hidden || !matches!(r.role.as_str(), "row" | "listitem" | "cell") {
            return false;
        }
        let direct = r.label == room || r.value == room;
        let matching_child = r.index.is_some()
            && r.label.is_empty()
            && r.value.is_empty()
            && frame.rows.iter().any(|c| {
                c.parent == r.index && !c.hidden && matches!(c.role.as_str(), "text" | "statictext") && (c.label == room || c.value == room)
            });
        direct || matching_child
    })
}
fn editor(frame: &Frame) -> Outcome<&Row> {
    single(frame.rows.iter().filter(|r| !r.hidden && r.editor() && r.role != "searchfield" && !named(r, &SEARCH)), NO_COMPOSER)
}
fn button(frame: &Frame) -> Outcome<&Row> {
    single(frame.rows.iter().filter(|r| !r.hidden && r.role == "button" && named(r, &SEND)), NO_COMPOSER)
}
fn ancestors<'a>(frame: &'a Frame, row: &Row) -> impl Iterator<Item = &'a Row> {
    let mut parent = row.parent;
    std::iter::from_fn(move || {
        let id = parent?;
        let ancestor = frame.rows.iter().find(|a| a.index == Some(id))?;
        parent = ancestor.parent;
        Some(ancestor)
    })
    .take(24)
}
fn text_row(row: &Row) -> bool {
    !row.hidden && matches!(row.role.as_str(), "text" | "statictext") && !(row.label.trim().is_empty() && row.value.trim().is_empty())
}
// A room window whose messages sit in one unnamed scrolling list (KakaoTalk for Mac names none of its
// containers) has that list as its transcript, but only when it is the single innermost such list:
// no editor or named list inside, no button, toolbar or editor above it, and visible text in it. Two candidates, a
// named list or none at all are not a transcript, and the room list of the main window is never read.
fn sole_container(frame: &Frame) -> Option<u64> {
    // A list with its own name (members, files, a notice) is not the transcript, nor is anything that holds one.
    let named_list = |r: &Row| matches!(r.role.as_str(), "list" | "table" | "outline") && !r.label.trim().is_empty();
    let blocked = |r: &Row| r.hidden || r.editor() || matches!(r.role.as_str(), "button" | "toolbar" | "menubar");
    let inside = |row: &Row, id: u64| ancestors(frame, row).any(|a| a.index == Some(id));
    let candidates = frame
        .rows
        .iter()
        .filter(|c| !c.hidden && matches!(c.role.as_str(), "list" | "table" | "outline" | "scrollarea") && c.label.trim().is_empty())
        .filter_map(|c| c.index.map(|id| (c, id)))
        .filter(|(c, id)| {
            !ancestors(frame, c).any(blocked)
                && frame.rows.iter().any(|r| text_row(r) && inside(r, *id))
                && !frame.rows.iter().any(|r| (r.editor() || named_list(r)) && inside(r, *id))
        })
        .collect::<Vec<_>>();
    let mut innermost = candidates.iter().filter(|(_, id)| !candidates.iter().any(|(other, _)| inside(other, *id)));
    let (_, id) = innermost.next()?;
    innermost.next().is_none().then_some(*id)
}
// Never use the text of the whole window as a conversation. An accessible chat message
// role or a positively identified transcript container is required for every returned row.
fn in_transcript(frame: &Frame, row: &Row, sole: Option<u64>) -> bool {
    if row.hidden {
        return false;
    }
    let mut identified = matches!(row.role.as_str(), "message" | "chatmessage");
    if !identified && !matches!(row.role.as_str(), "text" | "statictext" | "listitem") {
        return false;
    }
    let mut parent = row.parent;
    for _ in 0..24 {
        let Some(id) = parent else { return identified };
        let Some(ancestor) = frame.rows.iter().find(|a| a.index == Some(id)) else { return false };
        if ancestor.hidden || ancestor.editor() || matches!(ancestor.role.as_str(), "button" | "toolbar" | "menubar") {
            return false;
        }
        if sole.is_some() && ancestor.index == sole {
            identified = true;
        }
        if matches!(ancestor.role.as_str(), "list" | "table" | "scrollarea" | "group" | "pane" | "log" | "chatlog")
            && named(
                ancestor,
                &[
                    "메시지",
                    "채팅 내역",
                    "대화 내용",
                    "대화내용",
                    "채팅 메시지",
                    "채팅 내용",
                    "Messages",
                    "Chat messages",
                    "Chat history",
                    "Conversation",
                    "Chat log",
                    "メッセージ",
                    "聊天记录",
                ],
            )
        {
            identified = true;
        }
        parent = ancestor.parent;
    }
    false
}
fn visible(frame: &Frame) -> impl DoubleEndedIterator<Item = &str> {
    let sole = sole_container(frame);
    frame
        .rows
        .iter()
        .filter(move |row| in_transcript(frame, row, sole))
        .map(|r| if r.value.is_empty() { r.label.as_str() } else { r.value.as_str() })
        .filter(|s| !s.trim().is_empty())
}
pub(super) fn messages(frame: &Frame, limit: usize) -> Outcome<Vec<String>> {
    let mut rows = visible(frame).rev().take(limit).map(|s| safe(s, 600)).collect::<Vec<_>>();
    if rows.is_empty() {
        return Err(NO_TRANSCRIPT);
    }
    rows.reverse();
    Ok(rows)
}

async fn exact(rpc: &mut impl Rpc, room: &str) -> Outcome<Window> {
    select(windows(rpc, KAKAO, false).await?, Some(room))
}

pub(super) fn has_transcript(frame: &Frame) -> bool {
    visible(frame).next().is_some()
}

// Containers that can hold a transcript. Only their roles, nesting and short names are described,
// never the text of message rows, so the person can see why no transcript was identified.
const CONTAINERS: [&str; 10] = ["list", "table", "outline", "scrollarea", "group", "pane", "log", "chatlog", "splitgroup", "webarea"];
pub(super) fn outline(frame: &Frame) -> Value {
    let rows = frame
        .rows
        .iter()
        .filter(|r| !r.hidden)
        .take(120)
        .map(|r| {
            let mut info =
                json!({"index":r.index,"parent":r.parent,"role":r.role,"hasText":!r.label.trim().is_empty()||!r.value.trim().is_empty()});
            if CONTAINERS.contains(&r.role.as_str()) && !r.label.trim().is_empty() {
                info["name"] = json!(safe(&r.label, 40));
            }
            info
        })
        .collect::<Vec<_>>();
    json!({"elements":rows,"limited":frame.truncated||frame.rows.len()>120})
}

#[cfg(test)]
pub(super) async fn locate(rpc: &mut impl Rpc, room: &str) -> Outcome<(Window, Frame)> {
    let (target, frame) = find(rpc, room).await?;
    // Read-only rooms and clients that do not expose a send button can still have
    // a distinct transcript. Only an actionable, blank composer gets a receipt.
    if !has_transcript(&frame) {
        return Err(NO_TRANSCRIPT);
    }
    Ok((target, frame))
}

pub(super) async fn find(rpc: &mut impl Rpc, room: &str) -> Outcome<(Window, Frame)> {
    let all = windows(rpc, KAKAO, true).await?;
    let target = if all.iter().any(|w| w.title == room) {
        select(all, Some(room))?
    } else {
        // Never disclose the room list or its unread previews. No general fallback to the frontmost window.
        let home = select(all.into_iter().filter(|w| main_window(&w.title)).collect(), None)?;
        let mut list = observe(rpc, &home).await?;
        if list.truncated {
            return Err(LIST_LIMITED);
        }
        if room_rows(&list, room).next().is_none() {
            let search = single(
                list.rows
                    .iter()
                    .filter(|r| r.accepts(true) && r.has_value && r.value.is_empty() && (r.role == "searchfield" || named(r, &SEARCH))),
                NO_SEARCH,
            )?;
            act(rpc, &home, search, "type_text", Some(room)).await?;
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            if exact(rpc, &home.title).await? != home {
                return Err(STALE);
            }
            list = observe(rpc, &home).await?;
            if !list.rows.iter().any(|r| r.editor() && (r.role == "searchfield" || named(r, &SEARCH)) && r.value == room) {
                return Err(SEARCH_FAILED);
            }
        }
        if list.truncated {
            return Err(LIST_LIMITED);
        }
        let row = single(room_rows(&list, room), NO_ROOM)?;
        if !row.openable {
            return Err(NOT_OPENABLE);
        }
        act(rpc, &home, row, "open", None).await?;
        let mut found = None;
        for _ in 0..8 {
            let updated = windows(rpc, KAKAO, false).await?;
            if updated.iter().any(|w| w.title == room) {
                found = Some(select(updated, Some(room))?);
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(180)).await;
        }
        found.ok_or(NOT_OPENED)?
    };
    let frame = observe(rpc, &target).await?;
    if exact(rpc, room).await? != target {
        return Err(CHANGED);
    }
    Ok((target, frame))
}

pub(super) fn reply_ready(frame: &Frame) -> bool {
    !frame.truncated
        && editor(frame).is_ok_and(|r| r.has_value && r.value.is_empty() && r.accepts(true))
        && button(frame).is_ok_and(|r| r.addressable())
}

pub(super) async fn send(rpc: &mut impl Rpc, room: &str, text: &str, window: [u8; 32], state: [u8; 32]) -> Outcome<Value> {
    let target = exact(rpc, room).await?;
    if target.signature() != window {
        return Err(STALE);
    }
    let frame = observe(rpc, &target).await?;
    if frame.signature() != state || frame.truncated {
        return Err(STALE);
    }
    let input = editor(&frame)?;
    if !reply_ready(&frame) {
        return Err(DRAFT);
    }
    let before = visible(&frame).collect::<Vec<_>>();
    if before.last().is_some_and(|s| *s == text) {
        return Err("That text is already the last visible message. Check for a duplicate.");
    }
    if exact(rpc, room).await? != target {
        return Err(STALE);
    }
    act(rpc, &target, input, "type_text", Some(text)).await?;
    if exact(rpc, room).await.map_err(|_| DRAFT)? != target {
        return Err(DRAFT);
    }
    let typed = observe(rpc, &target).await.map_err(|_| DRAFT)?;
    if typed.truncated || editor(&typed).map_err(|_| DRAFT)?.value != text || !visible(&typed).eq(before.iter().copied()) {
        return Err(DRAFT);
    }
    let send = button(&typed).map_err(|_| DRAFT)?;
    if !send.accepts(false) || exact(rpc, room).await.map_err(|_| DRAFT)? != target {
        return Err(DRAFT);
    }
    let latest = observe(rpc, &target).await.map_err(|_| DRAFT)?;
    if latest.signature() != typed.signature() || editor(&latest).map_err(|_| DRAFT)?.value != text {
        return Err(DRAFT);
    }
    let confirmed = button(&latest).map_err(|_| DRAFT)?;
    act(rpc, &target, confirmed, "click", None).await.map_err(|_| UNKNOWN)?;
    if exact(rpc, room).await.map_err(|_| UNKNOWN)? != target {
        return Err(UNKNOWN);
    }
    let after = observe(rpc, &target).await.map_err(|_| UNKNOWN)?;
    let empty = editor(&after).is_ok_and(|r| r.has_value && r.value.is_empty());
    if !empty || after.truncated || visible(&after).last() != Some(text) {
        return Err(UNKNOWN);
    }
    Ok(json!({"room":room,"result":"message_visible_after_send","deliveryConfirmed":false,"retry":false}))
}

#[cfg(test)]
mod tests;
