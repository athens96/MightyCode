//! MC-416: `mighty_browser_shared_tab`, the agent's read of a browser tab the person shared with the Mighty Code extension. Its spec
//! is checked the same way on the MCP wire, at the provider's approval and again by the host, which also asks the person before every
//! read (docs/computer-use.md "사람이 공유한 탭").
use super::hidden;
use serde::Deserialize;

pub const TOOL: &str = "mighty_browser_shared_tab";
/// The longest search words.
pub const MAX_QUERY: usize = 120;

/// `{tab?, query?}`: which shared tab (its id; the newest when left out) and the words to pick passages by.
#[derive(Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Ask {
    pub tab: Option<String>,
    pub query: Option<String>,
}

impl Ask {
    pub fn parse(spec: &serde_json::Value) -> Option<Ask> {
        let ask: Ask = serde_json::from_value(spec.clone()).ok()?;
        let tab_ok = ask.tab.as_deref().is_none_or(|tab| mighty_core::wire::identifier(tab) && tab.len() <= 64);
        let query_ok = ask
            .query
            .as_deref()
            .is_none_or(|query| !query.is_empty() && query.trim() == query && query.chars().count() <= MAX_QUERY && !hidden(query));
        (tab_ok && query_ok).then_some(ask)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_spec_takes_an_optional_tab_and_query_only() {
        assert_eq!(Ask::parse(&json!({})), Some(Ask::default()));
        assert!(Ask::parse(&json!({"tab": "00000000-0000-4000-8000-000000000001", "query": "release date"})).is_some());
        for bad in [
            json!({"url": "https://example.org/"}),
            json!({"tab": "../etc"}),
            json!({"tab": 3}),
            json!({"query": ""}),
            json!({"query": " padded"}),
            json!({"query": "x".repeat(MAX_QUERY + 1)}),
            json!({"query": "hidden\u{202e}"}),
            json!("tab"),
        ] {
            assert!(Ask::parse(&bad).is_none(), "{bad}");
        }
    }
}
