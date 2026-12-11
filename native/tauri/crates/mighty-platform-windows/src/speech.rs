//! Windows native speech-recognition port (`MC-292`): continuous dictation via WinRT `Windows.Media.SpeechRecognition`
//! (`SpeechRecognizer` + `SpeechContinuousRecognitionSession`), emitting live partial hypotheses and finalized segments,
//! respecting the configured language, and surfacing clear errors when the Windows speech language pack or privacy consent is missing.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use mighty_platform::{PlatformError, Result, SpeechEvent, SpeechPermission, SpeechRecognizer, SpeechRequest, SpeechSession};
use windows::Foundation::TypedEventHandler;
use windows::Globalization::Language;
use windows::Media::SpeechRecognition::{
    SpeechContinuousRecognitionCompletedEventArgs, SpeechContinuousRecognitionResultGeneratedEventArgs, SpeechContinuousRecognitionSession,
    SpeechRecognitionConfidence, SpeechRecognitionHypothesisGeneratedEventArgs, SpeechRecognitionResultStatus, SpeechRecognitionScenario,
    SpeechRecognitionTopicConstraint, SpeechRecognizer as WinSpeechRecognizer,
};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
use windows::core::{HSTRING, Ref};

/// Windows privacy statement / Online Speech Recognition consent declined (`SPERR_SPEECH_PRIVACY_POLICY_NOT_ACCEPTED`).
const HR_PRIVACY_NOT_ACCEPTED: u32 = 0x8004_5509;
/// Win32 `E_ACCESSDENIED` (microphone access denied by OS privacy settings).
const HR_ACCESS_DENIED: u32 = 0x8007_0005;
/// Speech recognizer / topic language not installed or unavailable (`SPERR_NOT_FOUND`, `SPERR_NO_MORE_ITEMS`, `E_INVALIDARG`).
const HR_SPERR_NOT_FOUND: u32 = 0x8004_503A;
const HR_TOPIC_LANGUAGE_NOT_SUPPORTED: u32 = 0x8004_55A0;
const HR_RECOGNIZER_LANGUAGE_MISSING: u32 = 0x8004_55BC;
const HR_INVALID_ARG: u32 = 0x8007_0057;

pub struct WindowsSpeech;

pub fn speech_recognizer() -> Arc<dyn SpeechRecognizer> {
    Arc::new(WindowsSpeech)
}

struct RoGuard(bool);

impl RoGuard {
    fn init() -> Self {
        // SAFETY: initializes WinRT MTA for this worker thread; S_OK (0) and S_FALSE (1) require balanced RoUninitialize.
        let hr = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
        Self(hr.is_ok())
    }
}

impl Drop for RoGuard {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: paired with a successful `RoInitialize` on this thread.
            unsafe { RoUninitialize() };
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Control {
    Stop,
    Cancel,
    Completed,
}

#[derive(Default)]
struct TranscriptBuffer {
    segments: Vec<String>,
    hypothesis: String,
    finished: bool,
    cancelled: bool,
}

impl TranscriptBuffer {
    fn combined(&self) -> String {
        combine_segments(&self.segments, &self.hypothesis)
    }

    fn finalized(&self) -> String {
        if self.segments.is_empty() { self.hypothesis.trim().to_string() } else { combine_segments(&self.segments, "") }
    }
}

fn combine_segments(segments: &[String], hypothesis: &str) -> String {
    let mut out = String::new();
    for seg in segments {
        let s = seg.trim();
        if s.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(s);
    }
    let hyp = hypothesis.trim();
    if !hyp.is_empty() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(hyp);
    }
    out
}

fn normalize_lang_tag(requested: &str) -> String {
    let trimmed = requested.trim();
    if trimmed.is_empty() {
        return "ko-KR".to_string();
    }
    if trimmed.contains('-') {
        return trimmed.to_string();
    }
    match trimmed.to_ascii_lowercase().as_str() {
        "ko" => "ko-KR".to_string(),
        "en" => "en-US".to_string(),
        "ja" => "ja-JP".to_string(),
        "zh" => "zh-CN".to_string(),
        other => other.to_string(),
    }
}

fn language_matches(installed_tag: &str, requested_tag: &str) -> bool {
    if installed_tag.eq_ignore_ascii_case(requested_tag) {
        return true;
    }
    let inst_primary = installed_tag.split('-').next().unwrap_or("");
    let req_primary = requested_tag.split('-').next().unwrap_or("");
    !inst_primary.is_empty() && inst_primary.eq_ignore_ascii_case(req_primary)
}

fn find_matching_language(supported_tags: &[String], requested_tag: &str) -> Option<String> {
    if let Some(exact) = supported_tags.iter().find(|t| t.eq_ignore_ascii_case(requested_tag)) {
        return Some(exact.clone());
    }
    supported_tags.iter().find(|t| language_matches(t, requested_tag)).cloned()
}

fn classify_winrt_hresult(code: u32, lang: &str, detail: &str) -> SpeechEvent {
    match code {
        HR_PRIVACY_NOT_ACCEPTED => SpeechEvent::PermissionDenied { kind: "speech" },
        HR_ACCESS_DENIED => SpeechEvent::PermissionDenied { kind: "microphone" },
        HR_SPERR_NOT_FOUND | HR_TOPIC_LANGUAGE_NOT_SUPPORTED | HR_RECOGNIZER_LANGUAGE_MISSING | HR_INVALID_ARG => {
            SpeechEvent::Error(format!("language-pack-missing:{lang}"))
        }
        _ => SpeechEvent::Error(format!("windows-speech: {detail}")),
    }
}

fn supported_topic_language_tags() -> Vec<String> {
    let Ok(list) = WinSpeechRecognizer::SupportedTopicLanguages() else {
        return Vec::new();
    };
    let Ok(count) = list.Size() else {
        return Vec::new();
    };
    let mut tags = Vec::with_capacity(count as usize);
    for idx in 0..count {
        if let Ok(lang) = list.GetAt(idx)
            && let Ok(tag) = lang.LanguageTag()
        {
            tags.push(tag.to_string_lossy());
        }
    }
    tags
}

fn emit_once_final(state: &Arc<Mutex<TranscriptBuffer>>, on_event: &Arc<dyn Fn(SpeechEvent) + Send + Sync>) {
    let text = {
        let mut guard = state.lock().unwrap_or_else(|p| p.into_inner());
        if guard.finished || guard.cancelled {
            return;
        }
        guard.finished = true;
        guard.finalized()
    };
    on_event(SpeechEvent::Final { text, engine: "windows-speech".into() });
}

fn emit_once_event(state: &Arc<Mutex<TranscriptBuffer>>, on_event: &Arc<dyn Fn(SpeechEvent) + Send + Sync>, event: SpeechEvent) {
    {
        let mut guard = state.lock().unwrap_or_else(|p| p.into_inner());
        if guard.finished || guard.cancelled {
            return;
        }
        guard.finished = true;
    }
    on_event(event);
}

fn run_session(
    request: SpeechRequest,
    rx: mpsc::Receiver<Control>,
    tx_done: mpsc::Sender<Control>,
    on_event: Arc<dyn Fn(SpeechEvent) + Send + Sync>,
    alive: Arc<AtomicBool>,
) {
    let _ro = RoGuard::init();
    let requested_lang = normalize_lang_tag(&request.language);
    let supported = supported_topic_language_tags();
    let effective_lang = if supported.is_empty() {
        requested_lang.clone()
    } else if let Some(matched) = find_matching_language(&supported, &requested_lang) {
        matched
    } else {
        on_event(SpeechEvent::Error(format!("language-pack-missing:{requested_lang}")));
        return;
    };

    let lang = match Language::CreateLanguage(&HSTRING::from(&effective_lang)) {
        Ok(l) => l,
        Err(err) => {
            on_event(classify_winrt_hresult(err.code().0 as u32, &requested_lang, &err.message()));
            return;
        }
    };

    let recognizer = match WinSpeechRecognizer::Create(&lang) {
        Ok(rec) => rec,
        Err(err) => {
            on_event(classify_winrt_hresult(err.code().0 as u32, &requested_lang, &err.message()));
            return;
        }
    };

    if let Ok(constraint) = SpeechRecognitionTopicConstraint::Create(SpeechRecognitionScenario::Dictation, &HSTRING::from("dictation"))
        && let Ok(constraints) = recognizer.Constraints()
    {
        let _ = constraints.Append(&constraint);
    }

    let compile_result = recognizer.CompileConstraintsAsync().and_then(|op| op.join());
    match compile_result {
        Ok(compiled) => {
            if let Ok(status) = compiled.Status()
                && status != SpeechRecognitionResultStatus::Success
            {
                let event = match status {
                    SpeechRecognitionResultStatus::TopicLanguageNotSupported => {
                        SpeechEvent::Error(format!("language-pack-missing:{requested_lang}"))
                    }
                    SpeechRecognitionResultStatus::MicrophoneUnavailable => SpeechEvent::PermissionDenied { kind: "microphone" },
                    _ => SpeechEvent::Error(format!("windows-speech: compile status {:?}", status)),
                };
                on_event(event);
                return;
            }
        }
        Err(err) => {
            on_event(classify_winrt_hresult(err.code().0 as u32, &requested_lang, &err.message()));
            return;
        }
    }

    let continuous = match recognizer.ContinuousRecognitionSession() {
        Ok(session) => session,
        Err(err) => {
            on_event(classify_winrt_hresult(err.code().0 as u32, &requested_lang, &err.message()));
            return;
        }
    };

    let buffer = Arc::new(Mutex::new(TranscriptBuffer::default()));

    // Subscribe to live interim hypotheses.
    let hyp_buf = buffer.clone();
    let hyp_cb = on_event.clone();
    let hyp_token =
        recognizer.HypothesisGenerated(&TypedEventHandler::<WinSpeechRecognizer, SpeechRecognitionHypothesisGeneratedEventArgs>::new(
            move |_, args: Ref<'_, SpeechRecognitionHypothesisGeneratedEventArgs>| {
                if let Some(args) = args.as_ref()
                    && let Ok(hyp) = args.Hypothesis()
                    && let Ok(text) = hyp.Text()
                {
                    let text_str = text.to_string_lossy();
                    let preview = {
                        let mut guard = hyp_buf.lock().unwrap_or_else(|p| p.into_inner());
                        if guard.cancelled || guard.finished {
                            return Ok(());
                        }
                        guard.hypothesis = text_str;
                        guard.combined()
                    };
                    hyp_cb(SpeechEvent::Level(0.68));
                    if !preview.is_empty() {
                        hyp_cb(SpeechEvent::Partial(preview));
                    }
                }
                Ok(())
            },
        ));

    // Subscribe to finalized continuous dictation segments.
    let res_buf = buffer.clone();
    let res_cb = on_event.clone();
    let res_token =
        continuous.ResultGenerated(&TypedEventHandler::<
            SpeechContinuousRecognitionSession,
            SpeechContinuousRecognitionResultGeneratedEventArgs,
        >::new(move |_, args: Ref<'_, SpeechContinuousRecognitionResultGeneratedEventArgs>| {
            if let Some(args) = args.as_ref()
                && let Ok(result) = args.Result()
            {
                let confidence = result.Confidence().unwrap_or(SpeechRecognitionConfidence::Medium);
                if confidence != SpeechRecognitionConfidence::Rejected
                    && let Ok(text) = result.Text()
                {
                    let segment = text.to_string_lossy().trim().to_string();
                    if !segment.is_empty() {
                        let preview = {
                            let mut guard = res_buf.lock().unwrap_or_else(|p| p.into_inner());
                            if guard.cancelled || guard.finished {
                                return Ok(());
                            }
                            guard.segments.push(segment);
                            guard.hypothesis.clear();
                            guard.combined()
                        };
                        res_cb(SpeechEvent::Level(0.82));
                        res_cb(SpeechEvent::Partial(preview));
                    }
                }
            }
            Ok(())
        }));

    // Subscribe to continuous session completion (normal stop, timeout, or OS error).
    let done_buf = buffer.clone();
    let done_cb = on_event.clone();
    let done_lang = requested_lang.clone();
    let done_tx = tx_done.clone();
    let done_token = continuous.Completed(&TypedEventHandler::<
        SpeechContinuousRecognitionSession,
        SpeechContinuousRecognitionCompletedEventArgs,
    >::new(move |_, args: Ref<'_, SpeechContinuousRecognitionCompletedEventArgs>| {
        let status = args.as_ref().and_then(|a| a.Status().ok()).unwrap_or(SpeechRecognitionResultStatus::Success);
        match status {
            SpeechRecognitionResultStatus::Success
            | SpeechRecognitionResultStatus::UserCanceled
            | SpeechRecognitionResultStatus::TimeoutExceeded
            | SpeechRecognitionResultStatus::PauseLimitExceeded => {
                emit_once_final(&done_buf, &done_cb);
            }
            SpeechRecognitionResultStatus::TopicLanguageNotSupported => {
                emit_once_event(&done_buf, &done_cb, SpeechEvent::Error(format!("language-pack-missing:{done_lang}")));
            }
            SpeechRecognitionResultStatus::MicrophoneUnavailable => {
                emit_once_event(&done_buf, &done_cb, SpeechEvent::PermissionDenied { kind: "microphone" });
            }
            other => {
                let has_text = !done_buf.lock().unwrap_or_else(|p| p.into_inner()).finalized().is_empty();
                if has_text {
                    emit_once_final(&done_buf, &done_cb);
                } else {
                    emit_once_event(&done_buf, &done_cb, SpeechEvent::Error(format!("windows-speech: {:?}", other)));
                }
            }
        }
        let _ = done_tx.send(Control::Completed);
        Ok(())
    }));

    if let Err(err) = continuous.StartAsync().and_then(|op| op.join()) {
        if let Ok(tok) = hyp_token {
            let _ = recognizer.RemoveHypothesisGenerated(tok);
        }
        if let Ok(tok) = res_token {
            let _ = continuous.RemoveResultGenerated(tok);
        }
        if let Ok(tok) = done_token {
            let _ = continuous.RemoveCompleted(tok);
        }
        on_event(classify_winrt_hresult(err.code().0 as u32, &requested_lang, &err.message()));
        return;
    }

    // Wait for stop/cancel/completion while emitting low idle waveform ticks.
    while alive.load(Ordering::Acquire) {
        match rx.recv_timeout(Duration::from_millis(120)) {
            Ok(Control::Stop) => {
                on_event(SpeechEvent::Transcribing);
                let _ = continuous.StopAsync().and_then(|op| op.join());
                emit_once_final(&buffer, &on_event);
                break;
            }
            Ok(Control::Cancel) => {
                {
                    let mut guard = buffer.lock().unwrap_or_else(|p| p.into_inner());
                    guard.cancelled = true;
                    guard.finished = true;
                }
                let _ = continuous.CancelAsync().and_then(|op| op.join());
                on_event(SpeechEvent::Cancelled);
                break;
            }
            Ok(Control::Completed) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                break;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                on_event(SpeechEvent::Level(0.16));
            }
        }
    }

    if let Ok(tok) = hyp_token {
        let _ = recognizer.RemoveHypothesisGenerated(tok);
    }
    if let Ok(tok) = res_token {
        let _ = continuous.RemoveResultGenerated(tok);
    }
    if let Ok(tok) = done_token {
        let _ = continuous.RemoveCompleted(tok);
    }
    let _ = recognizer.Close();
}

struct WindowsSpeechSession {
    tx: Mutex<mpsc::Sender<Control>>,
    alive: Arc<AtomicBool>,
}

impl SpeechSession for WindowsSpeechSession {
    fn stop(&self) {
        if let Ok(tx) = self.tx.lock() {
            let _ = tx.send(Control::Stop);
        }
    }

    fn cancel(&self) {
        self.alive.store(false, Ordering::Release);
        if let Ok(tx) = self.tx.lock() {
            let _ = tx.send(Control::Cancel);
        }
    }
}

impl Drop for WindowsSpeechSession {
    fn drop(&mut self) {
        self.alive.store(false, Ordering::Release);
    }
}

impl SpeechRecognizer for WindowsSpeech {
    fn available(&self) -> bool {
        true
    }

    fn engine_name(&self) -> &'static str {
        "windows-speech"
    }

    fn on_device(&self) -> bool {
        true
    }

    fn permission(&self) -> SpeechPermission {
        SpeechPermission::NotDetermined
    }

    fn start(&self, request: SpeechRequest, on_event: Arc<dyn Fn(SpeechEvent) + Send + Sync>) -> Result<Box<dyn SpeechSession>> {
        let (tx, rx) = mpsc::channel();
        let tx_done = tx.clone();
        let alive = Arc::new(AtomicBool::new(true));
        let alive_worker = alive.clone();
        std::thread::Builder::new()
            .name("mighty-win-speech".into())
            .spawn(move || run_session(request, rx, tx_done, on_event, alive_worker))
            .map_err(|err| PlatformError::Refused(format!("failed to start Windows speech thread: {err}")))?;
        Ok(Box::new(WindowsSpeechSession { tx: Mutex::new(tx), alive }))
    }

    fn open_permission_settings(&self) -> Result<()> {
        crate::open_settings_page("ms-settings:privacy-microphone").map_err(PlatformError::Refused)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_matching_prefers_exact_then_primary_subtag() {
        let installed = vec!["en-US".to_string(), "ko-KR".to_string(), "ja-JP".to_string()];
        assert_eq!(find_matching_language(&installed, "ko-KR").as_deref(), Some("ko-KR"));
        assert_eq!(find_matching_language(&installed, "en-GB").as_deref(), Some("en-US"));
        assert_eq!(find_matching_language(&installed, "zh-CN"), None);
    }

    #[test]
    fn winrt_error_classification_surfaces_privacy_and_missing_language_pack() {
        assert_eq!(classify_winrt_hresult(HR_PRIVACY_NOT_ACCEPTED, "ko-KR", "declined"), SpeechEvent::PermissionDenied { kind: "speech" });
        assert_eq!(classify_winrt_hresult(HR_ACCESS_DENIED, "ko-KR", "denied"), SpeechEvent::PermissionDenied { kind: "microphone" });
        assert_eq!(
            classify_winrt_hresult(HR_TOPIC_LANGUAGE_NOT_SUPPORTED, "ko-KR", "unsupported"),
            SpeechEvent::Error("language-pack-missing:ko-KR".into())
        );
        assert_eq!(
            classify_winrt_hresult(HR_SPERR_NOT_FOUND, "ja-JP", "not found"),
            SpeechEvent::Error("language-pack-missing:ja-JP".into())
        );
    }

    #[test]
    fn transcript_buffer_combines_finalized_segments_and_live_hypothesis() {
        let mut buf = TranscriptBuffer::default();
        buf.segments.push("hello world".into());
        buf.hypothesis = "testing".into();
        assert_eq!(buf.combined(), "hello world testing");
        assert_eq!(buf.finalized(), "hello world");
    }
}
