//! MC-185: 보안·건강 진단, under 예약과 트리거: the last check's findings (bot_doctor.rs; the same as `mighty bot doctor`), each with a
//! small round dot of its tone and its words, 진단하기 and 안전한 항목 고치기 (hidden characters only). Built from the last report in
//! memory only; a check runs on a task.

use std::sync::Arc;

use mighty_core::bot_doctor::Severity;
use mighty_core::design_tokens::{Token, metrics};
use mighty_native::kit::{ControlSize, TextStyle};
use mighty_native::ui::{Border, El, Kind, Thickness, Ui};

use super::caption;
use crate::host::Host;

/// The most findings the box lists (the CLI lists them all).
const SHOWN: usize = 30;

fn redraw(host: &Host) {
    crate::native::touch(host, crate::settings::SURFACE);
}

/// A small round dot in a tone (the page's `.tone-dot`): never a stripe along the card's edge.
fn dot(ui: &Ui, tone: Token) -> El {
    El::border(Border { background: Some(ui.brush(tone)), corner_radius: 4.0, ..Border::default() })
        .width(8.0)
        .height(8.0)
        .margin(Thickness::new(0.0, 4.0, 0.0, 0.0))
}

fn tone(severity: Severity) -> Token {
    match severity {
        Severity::High => Token::ErrText,
        Severity::Warn => Token::WaitText,
        Severity::Info => Token::Ink3,
    }
}

fn start(host: &Arc<Host>, fix: bool) {
    let Some(token) = crate::bot_doctor::begin_run() else { return };
    let worker = host.clone();
    crate::native::act(host, async move {
        crate::bot_doctor::run_with_token(&worker, fix, token).await;
        redraw(&worker);
        Ok(())
    });
    redraw(host);
}

pub fn doctor(host: &Arc<Host>, ui: &mut Ui) -> El {
    let locale = ui.locale();
    let mut rows = ui.settings_rows();
    rows.add(caption(ui, locale.get("botDoctor.settings.description")));
    let report = crate::bot_doctor::last();
    let running = crate::bot_doctor::running();
    match &report {
        None => {
            rows.add(caption(ui, locale.get("botDoctor.settings.notYet")).aid("settings-doctor-empty"));
        }
        Some(report) if report.findings.is_empty() => {
            let line = El::stack(
                true,
                metrics::SPACING_SM,
                vec![dot(ui, Token::DoneText), ui.settings_text(locale.get("botDoctor.settings.clean"), TextStyle::size(12.0))],
            );
            rows.add(line.aid("settings-doctor-clean"));
        }
        Some(report) => {
            for (index, finding) in report.findings.iter().take(SHOWN).enumerate() {
                let words = crate::bot_doctor::message(&locale, finding);
                let severity = locale.get(&format!("botDoctor.severity.{}", finding.severity.name()));
                let text = El::vstack(vec![
                    ui.settings_text(words, TextStyle::size(12.0).selectable()),
                    ui.settings_text(
                        if finding.fixable { format!("{severity} · {}", locale.get("botDoctor.settings.fixable")) } else { severity },
                        TextStyle::size(11.0).ink(Token::Ink2),
                    ),
                ]);
                let line = El::stack(true, metrics::SPACING_SM, vec![dot(ui, tone(finding.severity)), text]);
                rows.add(line.aid(format!("settings-doctor-finding-{index}")));
            }
            if report.findings.len() > SHOWN {
                rows.add(caption(
                    ui,
                    locale.get_with("botDoctor.settings.more", &[("count", &(report.findings.len() - SHOWN).to_string())]),
                ));
            }
        }
    }
    if let Some(report) = &report {
        if !report.fixed.is_empty() {
            rows.add(caption(ui, locale.get_with("botDoctor.settings.fixed", &[("count", &report.fixed.len().to_string())])));
        }
        rows.add(caption(ui, locale.get_with("botDoctor.settings.checkedAt", &[("time", &report.at)])));
    }
    let fixable = report.as_ref().map_or(0, |r| r.findings.iter().filter(|f| f.fixable).count());
    let to = host.clone();
    let check = ui
        .settings_push(
            ui.button(locale.get(if running { "botDoctor.settings.running" } else { "botDoctor.settings.run" }), move || start(&to, false)),
            ControlSize::Small,
            false,
            false,
        )
        .aid("settings-doctor-run")
        .enabled(!running);
    let to = host.clone();
    let fix = ui
        .settings_push(
            ui.button(locale.get_with("botDoctor.settings.fix", &[("count", &fixable.to_string())]), move || start(&to, true)),
            ControlSize::Small,
            false,
            false,
        )
        .aid("settings-doctor-fix")
        .enabled(!running && fixable > 0);
    rows.add(El::new(Kind::Panel { children: vec![check, fix] }));
    rows.add(caption(ui, locale.get("botDoctor.settings.cli")));
    rows.finish()
}
