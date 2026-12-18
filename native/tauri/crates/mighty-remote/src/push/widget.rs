//! MC-433: the home-screen widget's summary, sealed inside the alerts and live updates a phone already receives, so its widget
//! follows with the app closed. The app builds the summary from what `GET /m1/glance` gives the phone (the same workspace scope and
//! the same limit sharing) and adds the counts of running and waiting tasks; the hub only places it in the plaintext. The relay never
//! sees it: it is sealed with the rest of the message.

use std::sync::Arc;

use crate::push::seal::MAXIMUM_PLAINTEXT;

/// The summary's encodings, most complete first (each a JSON object). Empty: nothing to add (no app, or nothing shared).
pub type WidgetSummary = Arc<dyn Fn() -> Vec<String> + Send + Sync>;

/// `encoded` (a message's plaintext, whose last field is `"at"`) with the first of `widgets` that still fits in
/// [`MAXIMUM_PLAINTEXT`] as its `"widget"` field before `"at"`; `encoded` unchanged when none fits. The message's own text always
/// comes first: the summary only takes room the message leaves.
pub fn with_widget(encoded: Vec<u8>, widgets: &[String]) -> Vec<u8> {
    const AT: &[u8] = b",\"at\":\"";
    // A quote inside a string value is escaped, so the last `,"at":"` is the field itself.
    let Some(split) = encoded.windows(AT.len()).rposition(|window| window == AT) else { return encoded };
    for widget in widgets {
        if !widget.starts_with('{') || !widget.ends_with('}') {
            continue;
        }
        let size = encoded.len() + ",\"widget\":".len() + widget.len();
        if size <= MAXIMUM_PLAINTEXT {
            let mut out = Vec::with_capacity(size);
            out.extend_from_slice(&encoded[..split]);
            out.extend_from_slice(b",\"widget\":");
            out.extend_from_slice(widget.as_bytes());
            out.extend_from_slice(&encoded[split..]);
            return out;
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_summary_goes_before_at_and_only_where_it_fits() {
        let message = br#"{"v":1,"id":"x","title":"says ,\"at\":\" inside","at":"2026-12-18T00:00:00Z"}"#.to_vec();
        let out = with_widget(message.clone(), &["{\"tasks\":1}".into()]);
        let value: serde_json::Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(value["widget"]["tasks"], 1);
        assert_eq!(value["at"], "2026-12-18T00:00:00Z");
        assert_eq!(value["title"], "says ,\"at\":\" inside");
        // Too large: the next, smaller encoding; none fits: the message as it was.
        let big = format!("{{\"pad\":\"{}\"}}", "x".repeat(MAXIMUM_PLAINTEXT));
        let out = with_widget(message.clone(), &[big.clone(), "{\"tasks\":2}".into()]);
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&out).unwrap()["widget"]["tasks"], 2);
        assert_eq!(with_widget(message.clone(), &[big]), message);
        assert_eq!(with_widget(message.clone(), &["not json".into()]), message);
    }
}
