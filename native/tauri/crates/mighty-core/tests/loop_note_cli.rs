//! v0.7.0 CLI & control protocol tests for `mighty loop note`.

use mighty_core::control::cli::{Invocation, parse};
use mighty_core::control::protocol::{Command, Request, parse_request};

fn args(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_string()).collect()
}

#[test]
fn cli_parses_loop_note_with_optional_sender() {
    let inv = parse(&args(&["loop", "note", "@loopbot", "API schema ready"])).expect("parses without --from");
    match inv {
        Invocation::Run { command: Command::LoopNote { id, text, from }, .. } => {
            assert_eq!(id, "@loopbot");
            assert_eq!(text, "API schema ready");
            assert_eq!(from, None);
        }
        other => panic!("unexpected invocation: {other:?}"),
    }

    let inv_from = parse(&args(&["loop", "note", "loop-1", "Done", "with", "migration", "--from", "@db"]))
        .expect("parses with --from and multi-word message");
    match inv_from {
        Invocation::Run { command: Command::LoopNote { id, text, from }, .. } => {
            assert_eq!(id, "loop-1");
            assert_eq!(text, "Done with migration");
            assert_eq!(from.as_deref(), Some("@db"));
        }
        other => panic!("unexpected invocation: {other:?}"),
    }

    assert!(parse(&args(&["loop", "note", "loop-1"])).is_err(), "missing message text must error");
    assert!(parse(&args(&["loop", "note"])).is_err(), "missing id and text must error");
}

#[test]
fn protocol_round_trips_loop_note_command() {
    let req = Request {
        id: 42,
        token: "tok-test".into(),
        command: Command::LoopNote {
            id: "loop-42".into(),
            text: "Frontend build green".into(),
            from: Some("@frontend".into()),
        },
    };
    assert_eq!(req.command.name(), "loop.note");
    let wire = req.line();
    let parsed = parse_request(wire.as_bytes()).expect("protocol parses loop.note");
    assert_eq!(parsed.id, 42);
    assert_eq!(parsed.token, "tok-test");
    assert_eq!(parsed.command, req.command);
}
