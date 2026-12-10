//! Settings › 일반 › 음성 입력 (`MC-292`): voice input toggle, recognition language, engine choice & on-device/server status,
//! hands-free mode, read answers aloud, and app-managed Whisper GGML model downloads with SHA-256 verification.

use std::sync::Arc;

use mighty_core::design_tokens::{Token, metrics};
use mighty_core::locale::Locale;
use mighty_native::kit::{ControlSize, SETTINGS_POPUP_CHIP_INSET, TextStyle};
use mighty_native::ui::{Content, El, Grid, HAlign, Kind, Thickness, Track, Ui};

use crate::host::Host;
use crate::whisper_models::{self, ModelDownloadPhase};

pub const VOICE_LANGUAGES: [(&str, &str); 5] = [
    ("auto", "settings.voice.languageAuto"),
    ("ko-KR", "settings.display.languageKorean"),
    ("en-US", "settings.display.languageEnglish"),
    ("ja-JP", "settings.display.languageJapanese"),
    ("zh-CN", "settings.display.languageChinese"),
];

pub const VOICE_ENGINES: [(&str, &str); 3] =
    [("auto", "settings.voice.engineAuto"), ("whisper", "settings.voice.engineWhisper"), ("native", "settings.voice.engineNative")];

fn picker(ui: &Ui, label: &str, aid: &str, index: i32, items: Vec<Content>) -> El {
    let mut combo = ui.settings_popup(El::combo_box(index, items), false).ha(HAlign::Right).named(label).aid(aid);
    combo.max_width = Some(240.0);
    ui.settings_popup_frame(combo).margin(Thickness::new(0.0, 0.0, -SETTINGS_POPUP_CHIP_INSET, 0.0))
}

/// Human-readable active engine + on-device / server indicator for Settings › 일반 › 음성 입력.
pub fn active_engine_summary(locale: &Locale, engine_pref: &str, whisper_model_pref: Option<&str>) -> String {
    let port = crate::platform::speech_recognizer();
    let cli_installed = whisper_models::find_whisper_cli().is_some();
    let verified_model = whisper_models::resolve_verified_model(whisper_model_pref);
    let wants_whisper = engine_pref == "whisper" || (engine_pref == "auto" && cli_installed && verified_model.is_some());

    if wants_whisper {
        if let Some((model_id, _)) = verified_model
            && cli_installed
        {
            return locale.get_with("settings.voice.activeWhisper", &[("model", &model_id)]);
        }
        if engine_pref == "whisper" {
            return locale.get("settings.voice.activeWhisperMissing");
        }
    }

    if port.available() {
        let engine = port.engine_name();
        let on_device = port.on_device();
        return match engine {
            "windows-speech" => locale.get("settings.voice.activeWindows"),
            "apple-speech" if on_device => locale.get("settings.voice.activeAppleOnDevice"),
            "apple-speech" => locale.get("settings.voice.activeAppleServer"),
            "whisper-cli" => locale.get_with("settings.voice.activeWhisper", &[("model", "local")]),
            _ => locale.get("settings.voice.activeWebServer"),
        };
    }

    locale.get("settings.voice.activeWebServer")
}

pub fn section(host: &Arc<Host>, ui: &mut Ui) -> El {
    let locale = ui.locale();
    let (enabled, lang_pref, engine_pref, model_pref, hands_free, read_aloud) = {
        let view = host.view();
        let s = &view.snapshot;
        (
            s.voice_enabled_on(),
            s.voice_language.clone().unwrap_or_else(|| "auto".into()),
            s.voice_engine.clone().unwrap_or_else(|| "auto".into()),
            s.voice_whisper_model.clone(),
            s.voice_hands_free_on(),
            s.voice_read_aloud_on(),
        )
    };

    let mut rows = ui.settings_rows();

    // 1. Voice input on/off switch.
    let label = locale.get("settings.voice.enabledToggle");
    let to = host.clone();
    let switch = ui.settings_switch(&label, enabled, Some("settings-voice-enabled"), move |on| {
        crate::native::act(&to, {
            let to = to.clone();
            async move { to.view().update(|state| state.voice_enabled = Some(on)) }
        });
    });
    let words = ui.settings_titled(&label, locale.get("settings.voice.enabledDescription"));
    rows.add(ui.settings_labeled(words, switch, true));

    // 2. Recognition language picker.
    let lang_label = locale.get("settings.voice.languageLabel");
    let lang_values: Vec<String> = VOICE_LANGUAGES.iter().map(|(v, _)| (*v).to_string()).collect();
    let lang_items: Vec<Content> = VOICE_LANGUAGES.iter().map(|(_, k)| Content::from(locale.get(k))).collect();
    let lang_idx = VOICE_LANGUAGES.iter().position(|(v, _)| *v == lang_pref).unwrap_or(0) as i32;
    let to = host.clone();
    let lang_combo = picker(ui, &lang_label, "settings-voice-language", lang_idx, lang_items).on_select(move |at| {
        if let Some(value) = lang_values.get(at as usize).cloned() {
            crate::native::act(&to, {
                let to = to.clone();
                async move { to.view().update(|state| state.voice_language = Some(value)) }
            });
        }
    });
    rows.add(ui.settings_labeled(ui.settings_text(&lang_label, TextStyle::default()), lang_combo, false));

    // 3. Recognition engine picker + live active engine indicator (on-device / server / whisper / Windows).
    let engine_label = locale.get("settings.voice.engineLabel");
    let engine_values: Vec<String> = VOICE_ENGINES.iter().map(|(v, _)| (*v).to_string()).collect();
    let engine_items: Vec<Content> = VOICE_ENGINES.iter().map(|(_, k)| Content::from(locale.get(k))).collect();
    let engine_idx = VOICE_ENGINES.iter().position(|(v, _)| *v == engine_pref).unwrap_or(0) as i32;
    let to = host.clone();
    let engine_combo = picker(ui, &engine_label, "settings-voice-engine", engine_idx, engine_items).on_select(move |at| {
        if let Some(value) = engine_values.get(at as usize).cloned() {
            crate::native::act(&to, {
                let to = to.clone();
                async move { to.view().update(|state| state.voice_engine = Some(value)) }
            });
        }
    });
    let summary = active_engine_summary(&locale, &engine_pref, model_pref.as_deref());
    let engine_words = ui.settings_titled(&engine_label, summary);
    rows.add(ui.settings_labeled(engine_words, engine_combo, true));

    // 4. Hands-free mode switch (off by default).
    let hf_label = locale.get("settings.voice.handsFreeToggle");
    let to = host.clone();
    let hf_switch = ui.settings_switch(&hf_label, hands_free, Some("settings-voice-hands-free"), move |on| {
        crate::native::act(&to, {
            let to = to.clone();
            async move { to.view().update(|state| state.voice_hands_free = Some(on)) }
        });
    });
    let hf_words = ui.settings_titled(&hf_label, locale.get("settings.voice.handsFreeDescription"));
    rows.add(ui.settings_labeled(hf_words, hf_switch, true));

    // 5. Read answers aloud switch (off by default).
    let tts_label = locale.get("settings.voice.readAloudToggle");
    let to = host.clone();
    let tts_switch = ui.settings_switch(&tts_label, read_aloud, Some("settings-voice-read-aloud"), move |on| {
        crate::native::act(&to, {
            let to = to.clone();
            async move { to.view().update(|state| state.voice_read_aloud = Some(on)) }
        });
    });
    let tts_words = ui.settings_titled(&tts_label, locale.get("settings.voice.readAloudDescription"));
    rows.add(ui.settings_labeled(tts_words, tts_switch, true));

    // 6. Local Whisper CLI & managed GGML models section.
    rows.add(super::sub_heading(ui, locale.get("settings.voice.whisperTitle")));
    let cli_note = match whisper_models::find_whisper_cli() {
        Some(path) => locale.get_with("settings.voice.whisperCliInstalled", &[("path", &path.to_string_lossy())]),
        None => locale.get("settings.voice.whisperCliMissing"),
    };
    rows.add(super::caption(ui, cli_note));
    rows.add(super::caption(ui, locale.get("settings.voice.whisperKoreanNote")));

    let may_write = host.may_change_machine();
    let resolved_active = whisper_models::resolve_verified_model(model_pref.as_deref()).map(|(id, _)| id);

    for st in whisper_models::list_statuses() {
        let spec = st.spec;
        let is_selected = st.verified && resolved_active.as_deref() == Some(spec.id);
        let title = if spec.korean_recommended {
            locale.get_with("settings.voice.modelNameRecommended", &[("name", spec.id), ("size", spec.size_label)])
        } else {
            format!("{} ({})", spec.id, spec.size_label)
        };
        let detail = match &st.phase {
            ModelDownloadPhase::Downloading { downloaded, total } => {
                let pct = if *total > 0 { ((*downloaded as f64 / *total as f64) * 100.0).min(100.0).round() as u64 } else { 0 };
                locale.get_with("settings.voice.modelDownloading", &[("percent", &pct.to_string())])
            }
            ModelDownloadPhase::Verifying => locale.get("settings.voice.modelVerifying"),
            ModelDownloadPhase::Failed(err) => locale.get_with("settings.voice.modelFailed", &[("error", err)]),
            ModelDownloadPhase::Idle if st.verified && is_selected => locale.get("settings.voice.modelActive"),
            ModelDownloadPhase::Idle if st.verified => locale.get("settings.voice.modelInstalled"),
            ModelDownloadPhase::Idle if st.installed => locale.get("settings.voice.modelCorrupt"),
            ModelDownloadPhase::Idle => locale.get("settings.voice.modelNotInstalled"),
        };

        let left = match &st.phase {
            ModelDownloadPhase::Downloading { downloaded, total } => {
                let frac = if *total > 0 { (*downloaded as f64 / *total as f64).clamp(0.0, 1.0) } else { 0.0 };
                let bar = El::new(Kind::ProgressBar { value: frac, max: 1.0, indeterminate: false }).width(140.0);
                El::stack(false, metrics::SPACING_XS, vec![ui.settings_titled(&title, detail), bar])
            }
            ModelDownloadPhase::Verifying => {
                let bar = El::new(Kind::ProgressBar { value: 0.0, max: 1.0, indeterminate: true }).width(140.0);
                El::stack(false, metrics::SPACING_XS, vec![ui.settings_titled(&title, detail), bar])
            }
            ModelDownloadPhase::Failed(_) => El::stack(
                false,
                metrics::SPACING_XS,
                vec![ui.settings_text(&title, TextStyle::default()), ui.settings_text(detail, TextStyle::size(11.0).ink(Token::WaitText))],
            ),
            ModelDownloadPhase::Idle => ui.settings_titled(&title, detail),
        };

        let right = match &st.phase {
            ModelDownloadPhase::Downloading { .. } | ModelDownloadPhase::Verifying => {
                let to = host.clone();
                let id = spec.id.to_string();
                let btn = El::button(Content::Text(locale.get("composer.voice.cancel")))
                    .named(locale.get("composer.voice.cancel"))
                    .aid(format!("settings-whisper-cancel-{}", spec.id))
                    .on_click(move || whisper_models::cancel_download(&to, &id));
                ui.settings_push(btn, ControlSize::Regular, false, false)
            }
            _ if st.verified => {
                let mut cells = Vec::new();
                if !is_selected {
                    let to = host.clone();
                    let id = spec.id.to_string();
                    let use_label = locale.get("settings.voice.modelUse");
                    let use_btn = El::button(Content::Text(use_label.clone()))
                        .named(use_label)
                        .aid(format!("settings-whisper-use-{}", spec.id))
                        .on_click(move || {
                            let id = id.clone();
                            crate::native::act(&to, {
                                let to = to.clone();
                                async move { to.view().update(|state| state.voice_whisper_model = Some(id)) }
                            });
                        });
                    cells.push(ui.settings_push(use_btn, ControlSize::Regular, false, false).cell(0, 0));
                }
                let to = host.clone();
                let id = spec.id.to_string();
                let remove_label = locale.get("settings.voice.modelRemove");
                let remove_btn = El::button(Content::Text(remove_label.clone()))
                    .named(remove_label)
                    .enabled(may_write)
                    .aid(format!("settings-whisper-remove-{}", spec.id))
                    .on_click(move || {
                        let _ = whisper_models::remove_model(&to, &id);
                    });
                let col = cells.len() as i64;
                cells.push(ui.settings_push(remove_btn, ControlSize::Regular, false, false).cell(0, col));
                El::grid(Grid {
                    children: cells,
                    cols: (0..=col).map(|_| Track::Auto).collect(),
                    col_spacing: metrics::SPACING_XS,
                    ..Grid::default()
                })
            }
            _ if st.installed => {
                let to_verify = host.clone();
                let verify_id = spec.id.to_string();
                let verify_label = locale.get("settings.voice.modelVerify");
                let verify_btn = El::button(Content::Text(verify_label.clone()))
                    .named(verify_label)
                    .enabled(may_write)
                    .aid(format!("settings-whisper-verify-{}", spec.id))
                    .on_click(move || {
                        let _ = whisper_models::start_verify(&to_verify, &verify_id);
                    });
                let to_dl = host.clone();
                let dl_id = spec.id.to_string();
                let dl_label = locale.get("settings.voice.modelDownload");
                let dl_btn = El::button(Content::Text(dl_label.clone()))
                    .named(dl_label)
                    .enabled(may_write)
                    .aid(format!("settings-whisper-download-{}", spec.id))
                    .on_click(move || {
                        let _ = whisper_models::start_download(&to_dl, &dl_id);
                    });
                El::grid(Grid {
                    children: vec![
                        ui.settings_push(verify_btn, ControlSize::Regular, false, false).cell(0, 0),
                        ui.settings_push(dl_btn, ControlSize::Regular, false, false).cell(0, 1),
                    ],
                    cols: vec![Track::Auto, Track::Auto],
                    col_spacing: metrics::SPACING_XS,
                    ..Grid::default()
                })
            }
            _ => {
                let to = host.clone();
                let id = spec.id.to_string();
                let dl_label = locale.get("settings.voice.modelDownload");
                let dl_btn = El::button(Content::Text(dl_label.clone()))
                    .named(dl_label)
                    .enabled(may_write)
                    .aid(format!("settings-whisper-download-{}", spec.id))
                    .on_click(move || {
                        let _ = whisper_models::start_download(&to, &id);
                    });
                ui.settings_push(dl_btn, ControlSize::Regular, false, false)
            }
        };

        rows.add(ui.settings_labeled(left, right, true));
    }

    rows.finish()
}
