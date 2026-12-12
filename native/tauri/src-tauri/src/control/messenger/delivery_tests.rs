use super::{Config, Job, ToolPermissionRequest};
use mighty_platform::{fake::RecordingHttps, http::HttpsResponse};

#[tokio::test]
async fn desktop_notice_retries_while_pending_and_stops_after_success() {
    let http = RecordingHttps::default();
    http.answer(HttpsResponse { status: 503, ..Default::default() });
    http.answer(HttpsResponse { status: 200, body: r#"{"ok":true,"result":{}}"#.into(), ..Default::default() });
    let cfg = Config { token: String::new(), user: 41, gateway: None, targets: Default::default() };
    let mut job = Job {
        pane: "pane".into(),
        prompt: "review".into(),
        alias: "bot".into(),
        status: "blocked".into(),
        card: None,
        desktop_only: None,
        locale: mighty_core::locale::Locale::new("en"),
    };
    let request = ToolPermissionRequest::new("id", "run", "tool", "Read", "{}", "Review /private/file");
    for _ in 0..3 {
        job.notify_pending(Some(request.clone()), &cfg, &http).await;
    }
    let posts = http.posts();
    assert_eq!(posts.len(), 2);
    for (_, body) in posts {
        let message: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(message["text"], "Review this request on the desktop.");
        assert!(message.get("reply_markup").is_none());
    }
}
