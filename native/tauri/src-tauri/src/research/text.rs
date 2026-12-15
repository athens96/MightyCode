use super::{AUTH, LOAD, Result, address};
use crate::automation::web::research::DENIED;
use crate::verify::redact;
use mighty_core::automation::outside::clean;
use serde_json::{Value, json};
use std::collections::HashSet;
use url::Url;

const LIMIT: usize = 12_000;
const BLOCK: usize = 800;
const GAP: &str = "\n…\n";

fn plain(raw: &str) -> String {
    redact(&clean(raw)).split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(crate) fn excerpt(raw: &str, query: Option<&str>) -> (String, bool, bool) {
    let text = redact(&clean(raw));
    let text = text.lines().map(str::trim).filter(|line| !line.is_empty()).collect::<Vec<_>>().join("\n");
    let terms = query.unwrap_or("").split_whitespace().take(10).map(str::to_lowercase).collect::<Vec<_>>();
    let chars = text.chars().count();
    if terms.is_empty() {
        return (text.chars().take(LIMIT).collect(), false, chars > LIMIT);
    }
    // Include both sides when a search term crosses a block boundary.
    let overlap = terms.iter().map(|term| term.chars().count()).max().unwrap_or_default().saturating_sub(1);
    let letters = text.chars().collect::<Vec<_>>();
    let mut ranked = letters
        .chunks(BLOCK)
        .enumerate()
        .map(|(index, chunk)| {
            let from = index * BLOCK;
            let around = &letters[from.saturating_sub(overlap)..(from + chunk.len() + overlap).min(chars)];
            let lowercase = around.iter().collect::<String>().to_lowercase();
            (index, terms.iter().filter(|term| lowercase.contains(*term)).count())
        })
        .collect::<Vec<_>>();
    let matched = ranked.iter().any(|&(_, score)| score > 0);
    if chars <= LIMIT {
        return (text, matched, false);
    }
    ranked.sort_by_key(|&(_, score)| std::cmp::Reverse(score));
    ranked.truncate(LIMIT / (BLOCK + GAP.chars().count()));
    ranked.sort_unstable();
    let mut out = String::new();
    let mut position = 0;
    for (index, _) in ranked {
        let start = index * BLOCK;
        if start != position {
            out.push_str(GAP)
        }
        position = (start + BLOCK).min(chars);
        out.extend(&letters[start..position]);
    }
    (out, matched, true)
}

pub(super) fn answer(raw: &Value, source: &Url, query: Option<&str>, blocked: usize) -> Result<Value> {
    if raw["login"] == true {
        return Err(AUTH);
    }
    let current = address(raw["url"].as_str().ok_or(LOAD)?)?;
    if current.origin() != source.origin() {
        return Err(DENIED);
    }
    // A page may call replaceState. Attribute the passage to the document actually fetched.
    let (text, matched, short) = excerpt(raw["text"].as_str().ok_or(LOAD)?, query);
    if text.is_empty() {
        return Err(LOAD);
    }
    let mut seen = HashSet::new();
    let links = raw["links"]
        .as_array()
        .into_iter()
        .flatten()
        .take(80)
        .filter_map(|link| {
            let title = plain(link["title"].as_str()?);
            let mut url = address(link["url"].as_str()?).ok()?;
            url.set_fragment(None);
            if title.is_empty() || &url == source || !seen.insert(url.clone()) {
                return None;
            }
            Some(json!({"title":title,"url":url.as_str()}))
        })
        .take(24)
        .collect::<Vec<_>>();
    Ok(json!({"url":source.as_str(),"title":plain(raw["title"].as_str().unwrap_or_default()),
        "text":text,"truncated":short||raw["truncated"]==true,"queryMatched":matched,
        "blockedResources":blocked,"links":links,"untrusted":true}))
}
