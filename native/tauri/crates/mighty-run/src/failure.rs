//! What a run's failure says: C# `CliAuthFailure` (CliLoginRecovery.cs:9-146, the signals a run reads; the recovery itself is W6) and
//! `BedrockSettings.RuntimeFailureGuidance` (BedrockSettings.cs:22-36).

use std::sync::OnceLock;

use regex::Regex;
use serde_json::Value;

use crate::meta;
use crate::strings;

const MAX_BOUNDED_UTF16_UNITS: usize = 16_384;
/// Every Unicode scalar value satisfies `len_utf8() <= 3 * len_utf16()`, so any ASCII substring within the first
/// `MAX_BOUNDED_UTF16_UNITS` UTF-16 code units must appear within the first `MAX_BOUNDED_UTF16_UNITS * 3` UTF-8 bytes.
const MAX_PREFILTER_BYTES: usize = MAX_BOUNDED_UTF16_UNITS * 3;

fn bounded(text: &str) -> String {
    // Every Unicode scalar value has `len_utf8() >= len_utf16()`, so short strings are already within the UTF-16 bound.
    let slice = if text.len() <= MAX_BOUNDED_UTF16_UNITS {
        text
    } else {
        let mut units = 0;
        let mut end = 0;
        for (idx, c) in text.char_indices() {
            units += c.len_utf16();
            if units > MAX_BOUNDED_UTF16_UNITS {
                break;
            }
            end = idx + c.len_utf8();
        }
        &text[..end]
    };
    slice.to_lowercase()
}

/// Zero-allocation ASCII case-insensitive prefilter over the bounded prefix of `text`.
/// Every needle MUST be non-empty lowercase ASCII letters (`b'a'..=b'z'`).
fn may_contain_any_ascii_ci(text: &str, needles: &[&[u8]]) -> bool {
    let haystack = &text.as_bytes()[..text.len().min(MAX_PREFILTER_BYTES)];
    for &needle in needles {
        let nlen = needle.len();
        if nlen == 0 || haystack.len() < nlen {
            continue;
        }
        let first = needle[0];
        let limit = haystack.len() - nlen;
        let mut i = 0;
        while i <= limit {
            if (haystack[i] | 0x20) == first && haystack[i..i + nlen].eq_ignore_ascii_case(needle) {
                return true;
            }
            i += 1;
        }
    }
    false
}

fn external_denial(text: &str) -> bool {
    text.contains("bedrock") || text.contains("service control policy") || text.contains("explicit deny")
}

fn claude_auth_bounded(value: &str) -> bool {
    !external_denial(value)
        && (["please run /login", "oauth token has expired", "oauth token revoked", "oauth session expired", "invalid api key"]
            .iter()
            .any(|phrase| value.contains(phrase))
            || value.contains("401") && value.contains("authentication_error"))
}

/// `CliAuthFailure.Claude(text)`.
pub fn claude_text(text: &str) -> bool {
    claude_auth_bounded(&bounded(text))
}

fn codex_auth_bounded(value: &str) -> bool {
    !external_denial(value)
        && !value.trim_start().starts_with("reconnecting")
        && (value.contains("401") && value.contains("unauthorized")
            || ["not logged in", "please log in", "please login", "log in again", "sign in again", "refresh token"]
                .iter()
                .any(|phrase| value.contains(phrase)))
}

/// `CliAuthFailure.Codex`.
pub fn codex(text: &str) -> bool {
    codex_auth_bounded(&bounded(text))
}

fn antigravity_auth_bounded(value: &str) -> bool {
    [
        "authentication required. run ",
        "print mode: auth error",
        "authentication failed or timed out",
        "please sign in",
        "not signed in",
        "sign in to view",
        "launch the cli without arguments to sign in",
    ]
    .iter()
    .any(|phrase| value.contains(phrase))
}

/// `CliAuthFailure.Antigravity`.
pub fn antigravity(text: &str) -> bool {
    antigravity_auth_bounded(&bounded(text))
}

/// `CliAuthFailure.Pi`.
pub fn pi(text: &str) -> bool {
    let value = bounded(text);
    ["no api key", "no models available", "use /login", "run /login", "please /login"].iter().any(|phrase| value.contains(phrase))
}

/// `CliAuthFailure.Opencode`: OpenCode 2's own sign-in failures, as an ACP error or a failed call's words — its `provider.auth` error
/// (ACP -32000 "provider authentication required", "Authorization failed"), the free models' limit, a provider's 401 or an invalid key,
/// and its hint to run `opencode auth login`. A proxy's "407 Proxy Authentication Required" is not a lost sign-in.
pub fn opencode(text: &str) -> bool {
    let value = bounded(text);
    if value.contains("proxy authentication") {
        return false;
    }
    [
        "provider authentication required",
        "provider.auth",
        "authorization failed",
        "free usage limit reached",
        "connect a provider",
        "providerautherror",
        "authentication required",
        "auth required",
        "api key is missing",
        "invalid api key",
        "invalid x-api-key",
        "incorrect api key",
        "opencode auth login",
        "token has expired",
        "please log in",
        "not logged in",
    ]
    .iter()
    .any(|phrase| value.contains(phrase))
        || value.contains("401") && (value.contains("unauthorized") || value.contains("authentication"))
}

/// `CliAuthFailure.Hermes`: Hermes's own words for a missing or lost model provider, in a failed turn's reply or an ACP error ("provider
/// 'auto' has no endpoint configured", "No LLM provider configured", its hints to run `hermes model` / `hermes setup` / `hermes auth add`,
/// a provider's 401 or an invalid key). A proxy's "407 Proxy Authentication Required" is not a lost sign-in.
pub fn hermes(text: &str) -> bool {
    let value = bounded(text);
    if value.contains("proxy authentication") {
        return false;
    }
    [
        "has no endpoint configured",
        "no endpoint configured",
        "not connected to any ai provider",
        "no llm provider configured",
        "no inference provider",
        "run `hermes model`",
        "run hermes model",
        "run `hermes setup`",
        "run hermes setup",
        "hermes auth add",
        "run `hermes auth`",
        "not logged into",
        "credentials available",
        "configure an api key",
        "api key is missing",
        "invalid api key",
        "invalid x-api-key",
        "incorrect api key",
        "authentication_error",
        "token has expired",
        "needs refresh",
        "please log in",
        "not logged in",
    ]
    .iter()
    .any(|phrase| value.contains(phrase))
        || value.contains("401") && (value.contains("unauthorized") || value.contains("authentication"))
}

/// `CliAuthFailure.AntigravitySucceeded`.
pub fn antigravity_succeeded(line: &str) -> bool {
    if !line.contains("\"result\"") || !line.trim_start().starts_with('{') {
        return false;
    }
    let Ok(root) = serde_json::from_str::<Value>(line) else { return false };
    root.is_object()
        && meta::text(&root, "event") == Some("result")
        && meta::text_of(meta::prop(&root, "result"), "status").map(str::to_uppercase).as_deref() == Some("SUCCESS")
}

/// `CliAuthFailure.Matches`: whether a run's failure text is its provider's lost sign-in.
pub fn matches(provider: &str, text: &str) -> bool {
    match provider {
        "claude" => claude_text(text),
        "codex" => codex(text),
        "gemini" => antigravity(text),
        _ => false,
    }
}

fn is_error_result(value: &Value) -> bool {
    meta::text(value, "type") == Some("result")
        && (meta::flag(value, "is_error") || meta::text(value, "subtype").is_some_and(|s| s.starts_with("error")))
}

fn assistant_texts(value: &Value) -> Vec<String> {
    match meta::prop(value, "message").filter(|m| m.is_object()).and_then(|m| meta::prop(m, "content")) {
        Some(Value::Array(blocks)) => blocks
            .iter()
            .filter(|block| meta::text(block, "type") == Some("text"))
            .map(|block| meta::text(block, "text").unwrap_or("").to_string())
            .collect(),
        _ => vec![],
    }
}

fn result_texts(value: &Value) -> Vec<String> {
    let mut texts: Vec<String> = match meta::prop(value, "errors") {
        Some(Value::Array(items)) => items.iter().filter_map(Value::as_str).map(str::to_string).collect(),
        _ => vec![],
    };
    if let Some(result) = meta::text(value, "result") {
        texts.push(result.to_string());
    }
    texts
}

/// `CliAuthFailure.Claude(JsonElement)`: a Claude frame that is a lost sign-in (an assistant message the CLI marked, or an error
/// result whose words say so), never an external policy's denial.
pub fn claude(value: &Value) -> bool {
    if meta::text(value, "type") == Some("assistant")
        && let Some(error) = meta::text(value, "error").filter(|e| !e.is_empty())
    {
        let texts = assistant_texts(value);
        return !texts.iter().any(|text| external_denial(&bounded(text)))
            && (error == "authentication_failed" || texts.iter().any(|t| claude_text(t)));
    }
    if !is_error_result(value) {
        return false;
    }
    let errors = result_texts(value);
    !errors.iter().any(|text| external_denial(&bounded(text))) && errors.iter().any(|t| claude_text(t))
}

/// `CliAuthFailure.ClaudeFailureText`: the text of an assistant frame the CLI marked as a lost sign-in.
pub fn claude_failure_text(value: &Value) -> Option<String> {
    (meta::text(value, "type") == Some("assistant") && meta::text(value, "error") == Some("authentication_failed") && claude(value))
        .then(|| assistant_texts(value).join("\n").trim().to_string())
}

/// `CliAuthFailure.Claude(value, repeating)`: an error result repeating the turn's message the CLI marked as a lost sign-in.
pub fn claude_repeating(value: &Value, repeating: Option<&str>) -> bool {
    let Some(repeating) = repeating.filter(|r| !r.is_empty()) else { return false };
    if !is_error_result(value) {
        return false;
    }
    let texts = result_texts(value);
    !texts.iter().any(|text| external_denial(&bounded(text))) && texts.iter().any(|text| text.trim() == repeating)
}

/// MC-426: the run status's `reason` for [`claude_account_switch`]'s stop.
pub const ACCOUNT_SWITCH_REASON: &str = "account_switch";

/// MC-604: the run status's `reason` when an agent that cannot leave a folder's hooks, servers and plugins out was not started, as they
/// were not allowed. Only the person can allow them: trying again, or another agent's turn, is no way on.
pub const REPO_CONFIG_REASON: &str = "repo_config";

/// MC-426: Claude Code's stop before a conversation another sign-in began goes on under this one (2.1.348: a Claude plan's chat about
/// to continue on a Console API key; 2.1.347: another account or organization). The CLI builds its words from parts, but each form
/// ends with the way on, read from the 2.1.352 CLI: "To continue on the current sign-in, add --allow-account-switch (same session)"
/// and "or --fork-session (a copy)". That hint in an error's own text is the signal; nothing else of Claude Code's names the flag.
pub fn claude_account_switch_text(text: &str) -> bool {
    if !may_contain_any_ascii_ci(text, &[b"allow"]) {
        return false;
    }
    let value = bounded(text);
    value.contains("add --allow-account-switch")
}

/// [`claude_account_switch_text`] for a Claude frame: an error result, or an assistant message the CLI marked as an error.
pub fn claude_account_switch(value: &Value) -> bool {
    if meta::text(value, "type") == Some("assistant") && meta::text(value, "error").is_some_and(|e| !e.is_empty()) {
        return assistant_texts(value).iter().any(|text| claude_account_switch_text(text));
    }
    is_error_result(value) && result_texts(value).iter().any(|text| claude_account_switch_text(text))
}

fn api_error_403() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| Regex::new(r"(?i)(?:^|\bAPI Error:\s*)403\s+").expect("pattern"))
}

fn scp_denial() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        Regex::new(r"(?i)\AUser:\s+\S+\s+is not authorized to perform:?\s+bedrock:(?:InvokeModel|InvokeModelWithResponseStream)(?:\s+on resource:\s+\S+)?\s+(?:with|because of) an explicit deny in a service control policy(?::\s+arn:aws:organizations::[0-9]{12}:policy/o-[a-z0-9]{10,32}/service_control_policy/p-[a-z0-9]{8,128})?\.?\z")
            .expect("pattern")
    })
}

/// `BedrockSettings.RuntimeFailureGuidance`: the guidance that replaces a Bedrock 403 an organization's service control policy
/// caused, or None for any other text.
pub fn bedrock_guidance(text: &str) -> Option<String> {
    if text.len() > 65_536 {
        return None;
    }
    // `403\s+(?=\{)`: the regex crate has no look-ahead, so each match is checked for the brace that must follow it.
    let marker = api_error_403().find_iter(text).find(|m| text[m.end()..].starts_with('{'))?;
    let body: Value = serde_json::from_str(&text[marker.end()..]).ok()?;
    let object = body.as_object()?;
    let message = object.get("Message").or_else(|| object.get("message"))?.as_str()?;
    for key in ["__type", "code", "Code"] {
        if let Some(code) = meta::text(&body, key) {
            let last = code.split('#').rfind(|s| !s.is_empty());
            let first = last.and_then(|l| l.split(':').find(|s| !s.is_empty()));
            if first != Some("AccessDeniedException") {
                return None;
            }
        }
    }
    scp_denial().is_match(message.trim()).then(|| strings::get("bedrock.scpDenied"))
}

// ── MC-224: Usage-limit failure detection (distinct from authentication failures and transient 429s) ──────────────────────

/// A usage/quota limit detected on a failed run, with an optional reset hint and Unix epoch seconds.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UsageLimit {
    /// Human-readable reset time sanitized for UI/notice display (at most 80 chars, no control chars).
    pub resets_at: Option<String>,
    /// Unix epoch seconds when the limit resets, when known (e.g. from `rate_limit_event` `resetsAt`, ISO-8601, or relative duration).
    pub resets_at_epoch: Option<i64>,
}

impl UsageLimit {
    /// Fills any missing reset field from `fallback` (e.g. pairing human text with `rate_limit_event` epoch).
    pub fn merge_reset(&mut self, fallback: Option<(Option<String>, Option<i64>)>) {
        let Some((text, epoch)) = fallback else { return };
        if self.resets_at.is_none() {
            self.resets_at = text;
        }
        if self.resets_at_epoch.is_none() {
            self.resets_at_epoch = epoch;
        }
    }
}

fn ansi_csi() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| Regex::new(r"\x1b\[[0-9;?]*[ -/]*[@-~]").expect("ansi pattern"))
}

fn iso_timestamp_re() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| Regex::new(r"\b\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d+)?(?:Z|[+-]\d{2}:\d{2})\b").expect("iso pattern"))
}

fn reset_phrase_re() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        Regex::new(r"(?i)(?:resets?(?:\s+(?:at|in|after))?|try again (?:at|in|after)|available again (?:at|in|after)|quota will reset (?:at|in|after))\s+([^\r\n|·]{2,80})")
            .expect("reset phrase pattern")
    })
}

fn relative_span_re() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        Regex::new(
            r"(?i)(?:^|[^a-z0-9_-])(?:(in|after)\s+)?(\d{1,3}\s*(?:days?|hours?|hrs?|minutes?|mins?|d|h|m)\b(?:[\s,]+(?:and\s+)?\d{1,3}\s*(?:days?|hours?|hrs?|minutes?|mins?|d|h|m)\b){0,2})",
        )
        .expect("relative span pattern")
    })
}

fn duration_part_re() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| Regex::new(r"(?i)(\d{1,3})\s*(days?|hours?|hrs?|minutes?|mins?|d|h|m)\b").expect("duration part pattern"))
}

fn sanitize_reset_display(raw: &str) -> Option<String> {
    let stripped = ansi_csi().replace_all(raw, "");
    let mut cleaned = String::new();
    let mut prev_space = false;
    for ch in stripped.chars() {
        if ch.is_control() || matches!(ch, '\u{200E}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}') {
            continue;
        }
        if ch.is_whitespace() {
            if !prev_space && !cleaned.is_empty() {
                cleaned.push(' ');
                prev_space = true;
            }
            continue;
        }
        prev_space = false;
        cleaned.push(ch);
        if cleaned.chars().count() >= 80 {
            break;
        }
    }
    let trimmed = cleaned.trim().trim_end_matches(['.', ',', ';', ':']).trim();
    if trimmed.is_empty() { None } else { Some(trimmed.to_string()) }
}

/// Parses an ISO-8601 timestamp or human reset hint from `raw` (bounded to 4,096 chars).
/// Returns `(display_string, optional_epoch_seconds)`.
pub fn extract_reset_time(raw: &str) -> (Option<String>, Option<i64>) {
    let slice: String = raw.chars().take(4_096).collect();
    let cleaned_src = ansi_csi().replace_all(&slice, "");
    let mut epoch = None;
    let mut display = None;

    if let Some(m) = iso_timestamp_re().find(&cleaned_src)
        && let Ok(dt) = chrono::DateTime::parse_from_rfc3339(m.as_str())
    {
        epoch = Some(dt.timestamp());
        display = sanitize_reset_display(m.as_str());
    }

    if let Some(caps) = reset_phrase_re().captures(&cleaned_src)
        && let Some(m) = caps.get(1)
    {
        let raw_hint = m.as_str().split(". ").next().unwrap_or(m.as_str());
        if let Some(hint) = sanitize_reset_display(raw_hint) {
            // Prefer the phrase's human form (e.g. "3:10pm (Asia/Seoul)") when no ISO timestamp matched, or when richer.
            if display.is_none() || epoch.is_none() {
                display = Some(hint.clone());
            }
            if epoch.is_none() {
                epoch = parse_relative_epoch(&hint, false);
            }
        }
    } else if epoch.is_none() {
        epoch = parse_relative_epoch(&cleaned_src, true);
    }

    (display, epoch)
}

fn parse_relative_epoch(text: &str, require_preposition: bool) -> Option<i64> {
    for caps in relative_span_re().captures_iter(text) {
        if require_preposition && caps.get(1).is_none() {
            continue;
        }
        let Some(span) = caps.get(2).map(|m| m.as_str()) else {
            continue;
        };
        let mut total_secs: i64 = 0;
        for part in duration_part_re().captures_iter(span) {
            let value: i64 = part.get(1).and_then(|m| m.as_str().parse().ok()).unwrap_or(0);
            let unit = part.get(2).map(|m| m.as_str().to_ascii_lowercase()).unwrap_or_default();
            let unit_secs = if unit.starts_with('d') {
                86_400
            } else if unit.starts_with('h') {
                3_600
            } else {
                60
            };
            total_secs = total_secs.saturating_add(value.saturating_mul(unit_secs));
        }
        // Only treat durations of at least 1 minute and at most 30 days as a real usage-limit reset window.
        if (60..=30 * 86_400).contains(&total_secs) {
            return Some(chrono::Utc::now().timestamp().saturating_add(total_secs));
        }
    }
    None
}

/// A wait told in seconds ("reset after 3s", "try again in 1.2s"): the CLI's own retry, not a limit to leave the agent for.
fn brief_wait_re() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| Regex::new(r"\b(?:after|in)\s+\d+(?:\.\d+)?\s*(?:ms|s|secs?|seconds?)\b").expect("brief wait pattern"))
}

fn has_transient_rate_marker(value: &str) -> bool {
    [
        "requests per minute",
        "tokens per minute",
        "rpm limit",
        "tpm limit",
        "overloaded",
        "temporarily overloaded",
        "service unavailable",
        "try again in a few seconds",
        "try again in a moment",
        "retry in a few seconds",
        "concurrent request",
        "concurrency limit",
        "reconnecting",
        "not your usage limit",
        "temporarily limiting",
        "temporary capacity",
        "per-minute",
    ]
    .iter()
    .any(|p| value.contains(p))
        || brief_wait_re().is_match(value)
}

fn has_claude_usage_limit_phrase(value: &str) -> bool {
    [
        "hit your limit",
        "hit your 5-hour limit",
        "hit your weekly limit",
        "hit your session limit",
        "hit your usage limit",
        "reached your limit",
        "reached your usage limit",
        "usage limit reached",
        "session limit reached",
        "out of extra usage",
        "extra usage limit",
        "credit balance is too low",
        "spending cap",
        "plan usage limit",
        "rate limit reached",
    ]
    .iter()
    .any(|p| value.contains(p))
}

fn has_codex_usage_limit_phrase(value: &str) -> bool {
    [
        "hit your usage limit",
        "reached your usage limit",
        "usage limit has been reached",
        "usage_limit_reached",
        "usage_limit_exceeded",
        "insufficient_quota",
        "quota exceeded",
        "exceeded your current quota",
        "out of credits",
        "purchase more credits",
        "plus usage limit",
        "pro usage limit",
        "chatgpt usage limit",
    ]
    .iter()
    .any(|p| value.contains(p))
}

fn has_antigravity_usage_limit_phrase(value: &str) -> bool {
    [
        "quota exceeded",
        "exhausted your quota",
        "exhausted your capacity",
        "daily quota",
        "usage quota",
        "model quota",
        "quota will reset",
        "terminalquotaerror",
    ]
    .iter()
    .any(|p| value.contains(p))
        || (value.contains("resource_exhausted") && (value.contains("quota") || value.contains("capacity") || value.contains("reset")))
}

/// Detects a Claude usage/subscription limit in plain error text (excludes auth failures, Bedrock denials, and transient 429 bursts).
pub fn claude_usage_limit_text(text: &str) -> Option<UsageLimit> {
    if !may_contain_any_ascii_ci(text, &[b"limit", b"usage", b"credit", b"cap"]) {
        return None;
    }
    let value = bounded(text);
    if !has_claude_usage_limit_phrase(&value) || external_denial(&value) || claude_auth_bounded(&value) || has_transient_rate_marker(&value)
    {
        return None;
    }
    let (resets_at, resets_at_epoch) = extract_reset_time(text);
    Some(UsageLimit { resets_at, resets_at_epoch })
}

/// Detects a Codex usage/quota limit in plain error text (excludes reconnecting notices, auth failures, and transient 429 bursts).
pub fn codex_usage_limit_text(text: &str) -> Option<UsageLimit> {
    if !may_contain_any_ascii_ci(text, &[b"limit", b"quota", b"credit"]) {
        return None;
    }
    let value = bounded(text);
    if !has_codex_usage_limit_phrase(&value)
        || external_denial(&value)
        || codex_auth_bounded(&value)
        || value.trim_start().starts_with("reconnecting")
        || has_transient_rate_marker(&value)
    {
        return None;
    }
    let (resets_at, resets_at_epoch) = extract_reset_time(text);
    Some(UsageLimit { resets_at, resets_at_epoch })
}

/// Detects an Antigravity (`gemini`) quota exhaustion in plain error text (excludes auth failures and transient 429 bursts).
pub fn antigravity_usage_limit_text(text: &str) -> Option<UsageLimit> {
    if !may_contain_any_ascii_ci(text, &[b"quota", b"exhausted"]) {
        return None;
    }
    let value = bounded(text);
    if !has_antigravity_usage_limit_phrase(&value)
        || external_denial(&value)
        || antigravity_auth_bounded(&value)
        || has_transient_rate_marker(&value)
    {
        return None;
    }
    let (resets_at, resets_at_epoch) = extract_reset_time(text);
    Some(UsageLimit { resets_at, resets_at_epoch })
}

/// Provider-dispatched usage-limit detector for Claude, Codex, and Antigravity (`gemini`).
pub fn usage_limit_text(provider: &str, text: &str) -> Option<UsageLimit> {
    match provider {
        "claude" => claude_usage_limit_text(text),
        "codex" => codex_usage_limit_text(text),
        "gemini" => antigravity_usage_limit_text(text),
        _ => None,
    }
}

/// Detects a usage limit from a Claude stream-json frame (`assistant` with `error: "rate_limit"` or error `result`).
pub fn claude_usage_limit_frame(value: &Value) -> Option<UsageLimit> {
    if meta::text(value, "type") == Some("assistant")
        && let Some(error) = meta::text(value, "error").filter(|e| !e.is_empty())
    {
        let texts = assistant_texts(value);
        let joined = texts.join("\n");
        let lower = bounded(&joined);
        if external_denial(&lower) || error == "authentication_failed" || texts.iter().any(|t| claude_text(t)) {
            return None;
        }
        if error == "rate_limit" {
            // Reject explicit transient RPM/TPM burst messages even when tagged `rate_limit`.
            if has_transient_rate_marker(&lower) {
                return None;
            }
            let (resets_at, resets_at_epoch) = extract_reset_time(&joined);
            return Some(UsageLimit { resets_at, resets_at_epoch });
        }
        return claude_usage_limit_text(&joined);
    }
    if !is_error_result(value) {
        return None;
    }
    let errors = result_texts(value);
    if errors.iter().any(|t| external_denial(&bounded(t)) || claude_text(t)) {
        return None;
    }
    errors.iter().find_map(|t| claude_usage_limit_text(t))
}

/// The assistant text of a Claude frame explicitly marked `error: "rate_limit"` (and accepted as a usage limit).
pub fn claude_usage_limit_failure_text(value: &Value) -> Option<String> {
    (meta::text(value, "type") == Some("assistant")
        && meta::text(value, "error") == Some("rate_limit")
        && claude_usage_limit_frame(value).is_some())
    .then(|| assistant_texts(value).join("\n").trim().to_string())
    .filter(|t| !t.is_empty())
}

/// Matches a Claude error `result` repeating the marked `rate_limit` assistant text.
pub fn claude_usage_limit_repeating(value: &Value, repeating: Option<&str>) -> Option<UsageLimit> {
    let repeating = repeating.filter(|r| !r.is_empty())?;
    if !is_error_result(value) {
        return None;
    }
    let texts = result_texts(value);
    if texts.iter().any(|t| external_denial(&bounded(t)) || claude_text(t)) {
        return None;
    }
    if texts.iter().any(|t| t.trim() == repeating) {
        let (resets_at, resets_at_epoch) = extract_reset_time(repeating);
        return Some(UsageLimit { resets_at, resets_at_epoch });
    }
    None
}

/// Extracts `(iso_utc_string, epoch_seconds)` from a Claude `rate_limit_event` when rejected or exhausted.
pub fn claude_rate_limit_event_reset(value: &Value) -> Option<(Option<String>, Option<i64>)> {
    if meta::text(value, "type") != Some("rate_limit_event") {
        return None;
    }
    let info = meta::prop(value, "rate_limit_info")?;
    let rejected = meta::text(info, "status").is_some_and(|s| s.eq_ignore_ascii_case("rejected"));
    let mut best_epoch: Option<i64> = None;
    let take_epoch = |row: &Value, allow: bool, best: &mut Option<i64>| {
        let exhausted = allow || meta::number(row, "utilization").is_some_and(|u| u >= 1.0);
        if !exhausted {
            return;
        }
        if let Some(secs) = meta::number(row, "resetsAt").filter(|s| *s > 0.0 && *s < 4_102_444_800.0) {
            let secs = secs as i64;
            *best = Some(best.map_or(secs, |prev| prev.max(secs)));
        }
    };
    if let Some(Value::Object(unified)) = meta::prop(info, "unifiedWindows") {
        for row in unified.values().take(16) {
            take_epoch(row, rejected, &mut best_epoch);
        }
    }
    take_epoch(info, rejected, &mut best_epoch);
    best_epoch.map(|epoch| {
        let iso = chrono::DateTime::from_timestamp(epoch, 0).map(|t| t.format("%Y-%m-%dT%H:%M:%SZ").to_string());
        (iso, Some(epoch))
    })
}
