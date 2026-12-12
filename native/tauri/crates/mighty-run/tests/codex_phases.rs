//! MC-326: Codex's message phases (`codex exec --json` 0.176.0 `agent_message.phase`) as the parser reads them.

use std::sync::{Arc, Mutex};

use mighty_core::model::MessagePhase;
use mighty_run::parser::{OutputParser, ParserHooks};
use serde_json::{Value, json};

type Heard = Arc<Mutex<Vec<(String, Option<MessagePhase>)>>>;
type Logs = Arc<Mutex<Vec<(String, String)>>>;

fn message(id: &str, text: &str, phase: Option<Value>) -> String {
    let mut item = json!({"id": id, "type": "agent_message", "text": text});
    if let Some(phase) = phase {
        item["phase"] = phase;
    }
    json!({"type": "item.completed", "item": item}).to_string()
}

fn phased_parser() -> (OutputParser, Heard, Logs) {
    let heard: Heard = Arc::default();
    let logs: Logs = Arc::default();
    let (sink, log_sink) = (heard.clone(), logs.clone());
    let hooks = ParserHooks {
        log: Some(Arc::new(move |kind, text| log_sink.lock().unwrap().push((kind.into(), text.into())))),
        assistant: Some(Arc::new(move |text, phase| sink.lock().unwrap().push((text.into(), phase)))),
        ..ParserHooks::default()
    };
    (OutputParser::new("codex", "run", hooks), heard, logs)
}

#[test]
fn each_phase_is_read_and_a_missing_or_unknown_one_is_none() {
    let (parser, heard, logs) = phased_parser();
    parser.parse(&message("1", "Looking around.", Some(json!("commentary"))));
    parser.parse(&message("2", "Half of it.", Some(json!("partial_answer"))));
    parser.parse(&message("3", "Done.", Some(json!("final_answer"))));
    parser.parse(&message("4", "No phase.", None));
    parser.parse(&message("5", "A new one.", Some(json!("thinking_aloud"))));
    parser.parse(&message("6", "Null phase.", Some(Value::Null)));
    assert_eq!(
        *heard.lock().unwrap(),
        [
            ("Looking around.".to_string(), Some(MessagePhase::Commentary)),
            ("Half of it.".to_string(), Some(MessagePhase::PartialAnswer)),
            ("Done.".to_string(), Some(MessagePhase::FinalAnswer)),
            ("No phase.".to_string(), None),
            ("A new one.".to_string(), None),
            ("Null phase.".to_string(), None),
        ]
    );
    assert!(logs.lock().unwrap().iter().all(|(kind, _)| kind != "assistant"), "the assistant hook hears the answers instead of log");
}

#[test]
fn without_the_assistant_hook_the_log_hears_every_answer_as_before() {
    let logs: Logs = Arc::default();
    let sink = logs.clone();
    let hooks = ParserHooks {
        log: Some(Arc::new(move |kind, text| sink.lock().unwrap().push((kind.into(), text.into())))),
        ..ParserHooks::default()
    };
    let parser = OutputParser::new("codex", "run", hooks);
    parser.parse(&message("1", "Looking around.", Some(json!("commentary"))));
    parser.parse(&message("2", "Done.", None));
    assert_eq!(
        *logs.lock().unwrap(),
        [("assistant".to_string(), "Looking around.".to_string()), ("assistant".to_string(), "Done.".to_string())]
    );
}

#[test]
fn a_message_still_streaming_is_no_answer_yet() {
    let (parser, heard, _) = phased_parser();
    parser.parse(r#"{"type":"item.started","item":{"id":"1","type":"agent_message","text":"streaming","phase":"final_answer"}}"#);
    assert!(heard.lock().unwrap().is_empty(), "only a completed message is an answer");
}

#[test]
fn another_agents_answer_has_no_phase() {
    let heard: Heard = Arc::default();
    let sink = heard.clone();
    let hooks = ParserHooks {
        assistant: Some(Arc::new(move |text, phase| sink.lock().unwrap().push((text.into(), phase)))),
        ..ParserHooks::default()
    };
    let parser = OutputParser::new("claude", "run", hooks);
    parser.parse(r#"{"type":"assistant","message":{"id":"m","content":[{"type":"text","text":"Hello."}]}}"#);
    assert_eq!(*heard.lock().unwrap(), [("Hello.".to_string(), None)]);
}

#[test]
fn a_question_only_message_does_not_vanish_from_exec_history() {
    let (parser, heard, _) = phased_parser();
    let frame = json!({"type":"item.completed","item":{"id":"q","type":"agent_message","text":"","phase":"commentary","questions":[{"title":"Ship?","options":["Preview","Wait"]}]}});
    parser.parse(&frame.to_string());
    parser.parse(&frame.to_string());
    assert_eq!(*heard.lock().unwrap(), [("Ship?\n- Preview\n- Wait".to_owned(), Some(MessagePhase::Commentary))]);
}
