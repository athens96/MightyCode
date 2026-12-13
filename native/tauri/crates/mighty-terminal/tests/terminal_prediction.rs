//! GitHub #96 (MC-358): a shell pane's predictive typing through the pane, against the fake terminal (a loopback that echoes what it
//! is given): the prediction leaves as `predict` messages around the output, never inside it, and only when the setting asks.

mod common;

use base64::Engine;
use common::*;
use mighty_terminal::predict::PredictionMode;
use mighty_terminal::{PaneKind, TerminalMessage};
use serde_json::json;

fn decode(data: &str) -> String {
    String::from_utf8_lossy(&base64::engine::general_purpose::STANDARD.decode(data).unwrap()).into_owned()
}

/// What the terminal was given, in order: `[out:…]` for the shell's output, `[draw:…]` for a prediction.
fn written(window: &Window) -> Vec<String> {
    window
        .posts()
        .iter()
        .filter_map(|message| match message {
            TerminalMessage::Output { data } => Some(format!("[out:{}]", decode(data))),
            TerminalMessage::Predict { data } => Some(format!("[draw:{}]", decode(data))),
            _ => None,
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_shell_panes_typing_is_drawn_ahead_of_its_echo_and_never_joins_the_output() {
    let fixture = Fixture::new("prediction");
    *fixture.window.prediction.lock().unwrap() = PredictionMode::Always;
    let pane = fixture.pane(PaneKind::Shell, Some(fixture.folder.clone()));
    pane.open();
    pane.handle_message(&json!({"type": "ready", "columns": 80, "rows": 24})).await;

    // The first character waits for its echo (the epoch is not confirmed yet).
    pane.handle_message(&json!({"type": "input", "text": "x"})).await;
    until(
        || {
            pane.tick();
            fixture.window.output() == "x"
        },
        5_000,
        "the first echo",
    )
    .await;
    assert_eq!(written(&fixture.window), ["[out:x]"], "nothing drawn before an echo");

    // The next one is drawn at once, before the shell has it, and taken back before its echo is written.
    pane.handle_message(&json!({"type": "input", "text": "l"})).await;
    assert_eq!(written(&fixture.window).last().map(String::as_str), Some("[draw:\u{1b}7\u{1b}[2ml]"));
    until(
        || {
            pane.tick();
            fixture.window.output() == "xl"
        },
        5_000,
        "the second echo",
    )
    .await;
    assert_eq!(written(&fixture.window), ["[out:x]", "[draw:\u{1b}7\u{1b}[2ml]", "[draw:\u{1b}8\u{1b}[1X]", "[out:l]"]);
    assert_eq!(fixture.window.output(), "xl", "the output is the shell's alone");
    pane.dispose().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn off_draws_nothing() {
    let fixture = Fixture::new("prediction-off");
    let pane = fixture.pane(PaneKind::Shell, Some(fixture.folder.clone()));
    pane.open();
    pane.handle_message(&json!({"type": "ready", "columns": 80, "rows": 24})).await;
    for text in ["a", "b", "c"] {
        pane.handle_message(&json!({"type": "input", "text": text})).await;
        until(
            || {
                pane.tick();
                fixture.window.output().ends_with(text)
            },
            5_000,
            "the echo",
        )
        .await;
    }
    assert!(!fixture.window.posts().iter().any(|m| matches!(m, TerminalMessage::Predict { .. })), "the setting is off by default");
    pane.dispose().await;
}
