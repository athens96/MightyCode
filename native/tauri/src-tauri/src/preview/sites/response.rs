//! MC-355. Prevent the browser from opening sockets before a new frame's debugger attaches.
use super::{Cdp, Duration, Instant, Url, Value, json, permits};
use base64::{Engine as _, engine::general_purpose::STANDARD};

// Chromium can keep applying the original parsed policy if only the headers are changed with Fetch.continueResponse.
// Re-issue documents from a bounded stream. This installs the extra CSP before any script in a sandboxed srcdoc can run.
// No CSP rewriting is needed for downloads, redirects or ordinary subresources.
// The encoded document must fit the 64 MiB CDP limit with room for JSON encoding and copies in transit.
const DOCUMENT_LIMIT: usize = 8 * 1024 * 1024;

#[derive(Debug, PartialEq)]
pub(super) enum Pause {
    Block,
    Continue,
    Confirm(String),
    Protect(Value),
}

pub(super) fn paused(site: &Url, event: &Value) -> Pause {
    let request = &event["request"];
    if !permits(site, request["url"].as_str().unwrap_or_default()) {
        return Pause::Block;
    }
    if event.get("responseErrorReason").is_some() {
        return Pause::Continue; // Preserve the network failure without asking twice about a failed POST.
    }
    if event.get("responseStatusCode").is_some() {
        return document(site, event);
    }
    match request["method"].as_str() {
        Some("GET" | "HEAD" | "OPTIONS")
            if request["hasPostData"] != true && request.get("postData").is_none() && request.get("postDataEntries").is_none() =>
        {
            Pause::Continue
        }
        Some(method) if !method.is_empty() => Pause::Confirm(method.to_owned()),
        _ => Pause::Block,
    }
}

fn document(site: &Url, event: &Value) -> Pause {
    let (Some(code), Some(headers)) = (event["responseStatusCode"].as_u64(), event["responseHeaders"].as_array()) else {
        return Pause::Block;
    };
    let named = |h: &Value, key: &str| h["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(key));
    if matches!(code, 204 | 205 | 304)
        || event["request"]["method"] == "HEAD"
        || (matches!(code, 301 | 302 | 303 | 307 | 308) && headers.iter().any(|h| named(h, "location")))
        || headers.iter().any(|h| {
            named(h, "content-disposition")
                && h["value"].as_str().is_some_and(|v| v.split(';').next().unwrap_or("").trim().eq_ignore_ascii_case("attachment"))
        })
    {
        return Pause::Continue;
    }
    // DevTools hands out a decoded body. Keep existing policies and repeated fields (especially Set-Cookie).
    let mut headers: Vec<Value> = headers
        .iter()
        .filter(|h| !["content-encoding", "content-length", "transfer-encoding"].iter().any(|name| named(h, name)))
        .cloned()
        .collect();
    headers.push(json!({"name":"Content-Security-Policy", "value":format!("connect-src {}",site.origin().ascii_serialization())}));
    let mut response = json!({"requestId":event["requestId"],"responseCode":code,"responseHeaders":headers});
    if let Some(phrase) = event["responseStatusText"].as_str().filter(|s| !s.is_empty()) {
        response["responsePhrase"] = json!(phrase);
    }
    Pause::Protect(response)
}

async fn read_document(cdp: &mut Cdp, session: Option<&str>, handle: &str, deadline: Instant) -> Result<Vec<u8>, String> {
    let mut body = Vec::new();
    loop {
        let chunk = cdp.call(session, "IO.read", json!({"handle":handle,"size":262144}), deadline).await?;
        let data = chunk["data"].as_str().ok_or("invalid document chunk")?;
        if data.is_empty() && chunk["eof"] != true {
            return Err("invalid document chunk".into());
        }
        if chunk["base64Encoded"] == true {
            STANDARD.decode_vec(data, &mut body).map_err(|_| "invalid document encoding")?;
        } else {
            body.extend_from_slice(data.as_bytes());
        }
        if body.len() > DOCUMENT_LIMIT {
            return Err("site document too large".into());
        }
        if chunk["eof"] == true {
            return Ok(body);
        }
    }
}

pub(super) async fn protect(cdp: &mut Cdp, session: Option<&str>, mut response: Value, active: &impl Fn() -> bool) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(15);
    let stream = cdp.call(session, "Fetch.takeResponseBodyAsStream", json!({"requestId":response["requestId"]}), deadline).await?;
    let handle = stream["stream"].as_str().ok_or("no document stream")?;
    let body = read_document(cdp, session, handle, deadline).await;
    cdp.send(session, "IO.close", json!({"handle":handle})).await?;
    let body = body?;
    if !active() {
        return Err("inactive workspace".into());
    }
    response["responseHeaders"]
        .as_array_mut()
        .ok_or("no document headers")?
        .push(json!({"name":"Content-Length","value":body.len().to_string()}));
    response["body"] = Value::String(STANDARD.encode(body));
    cdp.call(session, "Fetch.fulfillRequest", response, deadline).await?;
    Ok(())
}
