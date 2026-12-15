//! The same small, declarative plan is checked on the wire, at provider approval and again by the host.
//! The host also checks the workspace port and the live turn before opening any browser.
use super::hidden;
use serde::{Deserialize, Serialize};
use url::Url;

pub const TOOL: &str = "mighty_web_test";
pub const MAX_STEPS: usize = 12;
pub const MAX_TEXT: usize = 160;
pub const ROLES: [&str; 5] = ["button", "link", "checkbox", "tab", "radio"];

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub url: String,
    pub steps: Vec<Step>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub enum Step {
    Inspect {},
    Fill { label: String, value: String },
    Click { role: String, name: String },
    ExpectText { text: String },
}

// Format characters the runner also refuses (its \p{Cf} and default-ignorable classes), so a plan is refused before approval.
fn format(c: char) -> bool {
    matches!(
        u32::from(c),
        0x0600..=0x0605
            | 0x06DD
            | 0x070F
            | 0x0890..=0x0891
            | 0x08E2
            | 0xFFF0..=0xFFF8
            | 0x110BD
            | 0x110CD
            | 0x13430..=0x1343F
            | 0x1BCA0..=0x1BCA3
            | 0x1D173..=0x1D17A
    )
}

fn visible(s: &str, max: usize) -> bool {
    !s.is_empty() && s.trim() == s && s.chars().count() <= max && !hidden(s) && !s.chars().any(format)
}

fn secret(query: &str) -> bool {
    url::form_urlencoded::parse(query.as_bytes()).any(|(key, _)| {
        matches!(
            key.to_ascii_lowercase().as_str(),
            "token"
                | "access_token"
                | "refresh_token"
                | "id_token"
                | "password"
                | "api_key"
                | "apikey"
                | "authorization"
                | "key"
                | "secret"
                | "session"
        )
    })
}

/// Reject aliases like 127.1 before the URL parser can quietly rewrite them.
pub fn address(raw: &str) -> Option<Url> {
    if !visible(raw, 2048) || raw.contains('\\') || raw.contains(char::is_whitespace) {
        return None;
    }
    let url = Url::parse(raw).ok()?;
    let host = url.host_str()?;
    let authority = raw.split_once("://")?.1.split(['/', '?', '#']).next()?;
    let literal = authority.get(..host.len())?;
    let port = authority.get(host.len()..)?;
    let fragment = url.fragment().unwrap_or_default();
    if !matches!(url.scheme(), "http" | "https")
        || !matches!(host, "localhost" | "127.0.0.1" | "[::1]")
        || !literal.eq_ignore_ascii_case(host)
        || !(port.is_empty() || port.strip_prefix(':').is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())))
        || url.port_or_known_default()? == 0
        || url.as_str().len() > 2048
        || url.query().is_some_and(secret)
        || secret(fragment.split_once('?').map_or(fragment, |(_, q)| q))
    {
        return None;
    }
    Some(url)
}

impl Plan {
    pub fn parse(value: &serde_json::Value) -> Option<Self> {
        let mut plan = Self::deserialize(value).ok()?;
        if !(1..=MAX_STEPS).contains(&plan.steps.len()) || !plan.steps.iter().all(Step::valid) {
            return None;
        }
        plan.url = address(&plan.url)?.into();
        Some(plan)
    }
}

impl Step {
    fn valid(&self) -> bool {
        match self {
            Self::Inspect {} => true,
            Self::Fill { label, value } => visible(label, MAX_TEXT) && visible(value, MAX_TEXT),
            Self::Click { role, name } => ROLES.contains(&role.as_str()) && visible(name, MAX_TEXT),
            Self::ExpectText { text } => visible(text, MAX_TEXT),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literal_loopback_urls_can_include_routes_but_never_credentials() {
        for url in
            ["http://localhost:3000/search?q=test#results", "https://[::1]:5173/#/tasks", "http://127.0.0.1/", "http://LOCALHOST:80/검색"]
        {
            assert!(address(url).is_some(), "{url}");
        }
        for url in [
            "http://localhost@localhost:3030",
            "http://localhost:80@localhost",
            "http://localhost:/",
            "http://[::1]:0",
            "http://localhost:65536",
            "http://%6cocalhost/",
            "http://127.000.0.1",
            "http://localhost:3000/?%74oken=end",
            "https://localhost/#/x?API_key=test",
            "http://localhost:3000/#access_token=1",
            "file://localhost:30/",
            "http://localhost:3000/\\example.com",
        ] {
            assert!(address(url).is_none(), "{url}");
        }
    }

    /// MC-417: format characters the runner refuses are refused here too, before the plan reaches approval.
    #[test]
    fn a_step_with_a_format_character_is_refused_before_approval() {
        assert!(Step::ExpectText { text: "Saved".into() }.valid());
        for text in ["Sa\u{0600}ved", "Sa\u{FFF9}ved", "Sa\u{1D173}ved", "Sa\u{13430}ved", "Sa\u{200B}ved"] {
            assert!(!Step::ExpectText { text: text.into() }.valid(), "{text:?}");
        }
    }
}
