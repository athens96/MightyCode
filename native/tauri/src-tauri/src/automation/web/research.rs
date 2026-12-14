//! MC-376. A public origin resolved once, with no cookies, auth, browser headers or automatic redirects.
use super::{IpPolicy, connect_validated, resolve_and_validate};
use http_body_util::{BodyExt as _, Empty};
use hyper::{Request, StatusCode, body::Bytes, header};
use hyper_util::rt::TokioIo;
use mighty_core::automation::web_watch::validate_url;
use std::net::SocketAddr;
use url::{Origin, Url};

pub(crate) const DENIED: &str = "Only public HTTPS pages on the approved origin can be read.";
pub(crate) const TOO_LARGE: &str = "The site exceeded the research limit.";
const FAILED: &str = "The public page could not be loaded securely.";
const UNSUPPORTED: &str = "This resource is not a readable public page.";

pub(crate) fn address(raw: &str) -> Result<Url, &'static str> {
    let url = validate_url(raw).map_err(|_| DENIED)?;
    if url.scheme() != "https" || url.port().is_some() || !url.domain().is_some_and(|name| name.trim_end_matches('.').contains('.')) {
        return Err(DENIED);
    }
    // Never follow or return a signed URL or an OAuth callback as a public reference.
    let sensitive = |name: &str| {
        matches!(
            name.to_ascii_lowercase().replace(['-', '_'], "").as_str(),
            "token"
                | "accesstoken"
                | "idtoken"
                | "refreshtoken"
                | "auth"
                | "authorization"
                | "password"
                | "passwd"
                | "session"
                | "sessionid"
                | "apikey"
                | "clientsecret"
                | "signature"
                | "xamzsignature"
                | "xgoogsignature"
        )
    };
    if url.query_pairs().any(|(name, _)| sensitive(&name))
        || url.fragment().is_some_and(|s| url::form_urlencoded::parse(s.as_bytes()).any(|(name, _)| sensitive(&name)))
        || crate::verify::redact(url.as_str()) != url.as_str()
    {
        return Err(DENIED);
    }
    Ok(url)
}

pub(crate) struct Site {
    origin: Origin,
    addresses: Vec<SocketAddr>,
}

pub(crate) struct Resource {
    pub status: StatusCode,
    pub headers: hyper::HeaderMap,
    pub data: Vec<u8>,
}

struct Cancel(tokio::task::JoinHandle<()>);
impl Drop for Cancel {
    fn drop(&mut self) {
        self.0.abort()
    }
}

impl Site {
    pub async fn new(url: &Url) -> Result<Self, &'static str> {
        let url = address(url.as_str())?;
        let addresses = resolve_and_validate(&url, IpPolicy::PublicOnly).await.map_err(|_| DENIED)?;
        Ok(Self { origin: url.origin(), addresses })
    }

    pub async fn get(&self, url: &Url, limit: usize) -> Result<Resource, &'static str> {
        let url = address(url.as_str())?;
        if url.origin() != self.origin {
            return Err(DENIED);
        }
        let stream = connect_validated(&url, &self.addresses).await.map_err(|_| FAILED)?;
        request(stream, &url, limit).await
    }
}

async fn request(stream: impl super::Io + 'static, url: &Url, limit: usize) -> Result<Resource, &'static str> {
    let (mut sender, conn) = hyper::client::conn::http1::handshake(TokioIo::new(stream)).await.map_err(|_| FAILED)?;
    let _cancel = Cancel(tokio::spawn(async move {
        let _ = conn.await;
    }));
    let request = Request::get(&url[url::Position::BeforePath..url::Position::AfterQuery])
        .header(header::HOST, url.domain().ok_or(DENIED)?)
        .header(header::USER_AGENT, "MightyCode-Research/1.0")
        .header(header::ACCEPT, "*/*")
        .header(header::ACCEPT_ENCODING, "identity")
        .header(header::CONNECTION, "close")
        .body(Empty::<Bytes>::new())
        .map_err(|_| FAILED)?;
    let response = sender.send_request(request).await.map_err(|_| FAILED)?;
    let (meta, mut body) = response.into_parts();
    if meta.status.is_success()
        && (meta.headers.contains_key(header::CONTENT_DISPOSITION)
            || meta.headers.get(header::CONTENT_ENCODING).is_some_and(|encoding| encoding != "identity"))
    {
        return Err(UNSUPPORTED);
    }
    let mut data = Vec::new();
    if meta.status.is_success() {
        while let Some(frame) = body.frame().await {
            if let Ok(bytes) = frame.map_err(|_| FAILED)?.into_data() {
                if bytes.len() > limit.saturating_sub(data.len()) {
                    return Err(TOO_LARGE);
                }
                data.extend_from_slice(&bytes);
            }
        }
    }
    Ok(Resource { status: meta.status, headers: meta.headers, data })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_plain_public_https_names() {
        for raw in [
            "file:///tmp/notes",
            "https://name:pw@public.example",
            "https://127.0.0.1/",
            "https://localhost/",
            "https://machine.local/",
            "https://public.example:9999/",
            "https://intranet/",
            "https://[::1]/",
            "https://single./",
            "http://public.example/",
            "https://public.example/?a=4&access%5Ftoken=abc",
            "https://public.example/file?X-Amz-Signature=secret",
            "https://public.example/#id_token=abc",
        ] {
            assert_eq!(address(raw), Err(DENIED), "{raw}");
        }
        assert!(address("https://news.example:443/latest?lang=ko").is_ok());
    }
    #[tokio::test]
    async fn another_origin_cannot_use_pinned_addresses() {
        let site = Site { origin: Url::parse("https://site.example").unwrap().origin(), addresses: Vec::new() };
        assert!(matches!(site.get(&Url::parse("https://other.example/").unwrap(), 100).await, Err(DENIED)));
    }

    // The actual HTTP transport, entirely in memory. No DNS or TLS test bypass in Site.
    async fn exchange(extra: &str, limit: usize) -> Result<Resource, &'static str> {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
        let url = address("https://news.example/story?language=ko#anchor").unwrap();
        let (client, server) = tokio::io::duplex(4096);
        let respond = async {
            let mut server = BufReader::new(server);
            let mut head = String::new();
            while !head.ends_with("\r\n\r\n") {
                assert!(server.read_line(&mut head).await.unwrap() > 0);
            }
            let head = head.to_lowercase();
            assert!(head.starts_with("get /story?language=ko http/1.1\r\n") && head.contains("host: news.example\r\n"));
            for key in ["cookie:", "authorization:", "referer:", "#anchor"] {
                assert!(!head.contains(key));
            }
            let response = format!("HTTP/1.1 200 OK\r\nContent-Length: 4\r\n{extra}\r\ntext");
            server.write_all(response.as_bytes()).await.unwrap();
        };
        let (result, ()) = tokio::join!(request(client, &url, limit), respond);
        result
    }

    #[tokio::test]
    async fn sends_get_without_credentials_and_blocks_downloads_and_oversize_bodies() {
        assert_eq!(exchange("", 4).await.unwrap().data, b"text");
        assert!(matches!(exchange("", 3).await, Err(TOO_LARGE)));
        assert!(matches!(exchange("Content-Disposition: attachment\r\n", 4).await, Err(UNSUPPORTED)));
        assert!(matches!(exchange("Content-Encoding: gzip\r\n", 4).await, Err(UNSUPPORTED)));
    }
}
