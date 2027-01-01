//! MC-359: the issue picker uses MightyWork tasks on a fixed MCP endpoint. Ignore repository
//! MCP config, including overrides with the same server name. Only the user's workspace switches
//! can request a write, and a task key must belong to that workspace's configured project.
use std::sync::Arc;

use futures_util::StreamExt;
use mighty_core::model::IssueTrackerConfig;
use mighty_platform::http::HttpsSend;
use serde_json::{Value, json};
use tauri::Manager as _;

use super::{IssueDetail, IssueQuery, IssueState, IssueSummary, IssueTracker, Secret, TrackerError};
use crate::agent_context::{self, StoredMcpOAuthToken};
use crate::host::Host;
use crate::mcp_client::{self, McpError};

const ENDPOINT: &str = "https://mightywork.duckdns.org/mcp";
const SERVER: &str = "mightywork";

fn on_server(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|u| {
        u.scheme() == "https"
            && u.host_str() == Some("mightywork.duckdns.org")
            && u.port().is_none()
            && u.username().is_empty()
            && u.password().is_none()
    })
}

fn trusted_credential(saved: &StoredMcpOAuthToken) -> bool {
    saved.server_name == SERVER
        && saved.server_url.trim_end_matches('/') == ENDPOINT
        && (saved.expires_at_ms.is_none_or(|ms| ms > chrono::Utc::now().timestamp_millis() + 45_000)
            || saved.refresh_token.is_some() && saved.token_endpoint.as_deref().is_some_and(on_server))
}

pub(crate) fn hub_token(host: &Host) -> Option<StoredMcpOAuthToken> {
    trusted_hub_token(&host.data_dir)
}

fn trusted_hub_token(data_dir: &std::path::Path) -> Option<StoredMcpOAuthToken> {
    // Only this fixed tracker historically accepts the slash-suffixed address.
    agent_context::hub_oauth_token(data_dir, SERVER, ENDPOINT)
        .filter(trusted_credential)
        .or_else(|| agent_context::hub_oauth_token(data_dir, SERVER, &format!("{ENDPOINT}/")).filter(trusted_credential))
}

pub(crate) struct MightyWorkTracker {
    https: Arc<dyn HttpsSend>,
    version: String,
    token: Secret,
    project: String,
}

impl MightyWorkTracker {
    pub(crate) async fn new(host: &Arc<Host>, config: &IssueTrackerConfig) -> Result<Self, TrackerError> {
        let project = config.project.as_deref().map(str::trim).filter(|p| !p.is_empty()).ok_or(TrackerError::NotConfigured(SERVER))?;
        let https = host
            .app
            .try_state::<crate::platform::Ports>()
            .map(|p| p.https.clone())
            .ok_or_else(|| TrackerError::Transport("HTTP transport unavailable.".into()))?;
        let token = if let Some(key) = super::load_token(host, config).await {
            key
        } else {
            let saved = hub_token(host).ok_or(TrackerError::AuthRequired)?;
            if saved.expires_at_ms.is_none_or(|ms| ms > chrono::Utc::now().timestamp_millis() + 45_000) {
                Secret::new(&saved.access_token)
            } else if saved.token_endpoint.as_deref().is_some_and(on_server) {
                mcp_client::refreshed(host, https.as_ref(), &saved).await.as_deref().and_then(Secret::new)
            } else {
                None
            }
            .ok_or(TrackerError::AuthRequired)?
        };
        if token.expose().chars().any(char::is_control) {
            return Err(TrackerError::AuthRequired);
        }
        Ok(Self { https, version: host.version.clone(), token, project: project.to_ascii_uppercase() })
    }

    async fn tool(&self, tool: &str, mut args: Value) -> Result<Value, TrackerError> {
        args["project"] = json!(self.project);
        let headers = [("Authorization".into(), format!("Bearer {}", self.token.expose()))];
        // Tool names are fixed here. Skip tools/list (the trigger's check for user-supplied tool names).
        mcp_client::call_http(self.https.clone(), &self.version, ENDPOINT, &headers, tool, &args, true).await.map_err(|error| match error {
            McpError::AuthRequired => TrackerError::AuthRequired,
            McpError::Http(status) => TrackerError::Http(status),
            // The server could echo headers or request contents. Do not forward its errors.
            _ => TrackerError::Api(format!("MightyWork {tool} failed.")),
        })
    }

    pub(crate) async fn check(&self) -> Result<String, TrackerError> {
        let response = self.tool("list_tasks", json!({"limit": 1})).await?;
        tasks(&response)?;
        Ok(self.project.clone())
    }

    async fn task(&self, tool: &str, key: &str, mut args: Value) -> Result<Value, TrackerError> {
        if !belongs(&self.project, key) {
            return Err(TrackerError::BadKey);
        }
        args["task"] = json!(key);
        self.tool(tool, args).await
    }

    async fn list_stage(&self, query: &IssueQuery, stage: Option<&str>) -> Result<(Vec<IssueSummary>, bool), TrackerError> {
        let mut args = json!({"limit": 200});
        if query.filter == "mine" {
            args["mine"] = json!(true);
        }
        if let Some(stage) = stage {
            args["stage"] = json!(stage);
        }
        let response = self.tool("list_tasks", args).await?;
        let rows = tasks(&response)?;
        let truncated = response["total"].as_u64().is_some_and(|n| n > rows.len() as u64);
        Ok((rows.iter().filter_map(|row| summary(&self.project, row)).collect(), truncated))
    }
}

impl IssueTracker for MightyWorkTracker {
    fn id(&self) -> &'static str {
        SERVER
    }

    async fn list(&self, query: &IssueQuery) -> Result<Vec<IssueSummary>, TrackerError> {
        let (mut rows, truncated) = self.list_stage(query, None).await?;
        if !truncated {
            rows.retain(|item| matches_query(item, query));
            return Ok(rows);
        }
        // list_tasks caps the response at 200, with no offset. A project with many completed
        // tasks would hide newer work. Fetch by stage when truncated, retaining the mine filter.
        let mut pages = Vec::new();
        for stage in ["backlog", "todo", "in_progress", "review", "qa", "done"] {
            if stage != "done" || query.filter != "open" {
                pages.push(self.list_stage(query, Some(stage)));
            }
        }
        let mut pages = futures_util::stream::iter(pages).buffered(3);
        let mut seen = std::collections::HashSet::new();
        let mut more = false;
        rows.clear();
        while let Some(page) = pages.next().await {
            let (items, truncated) = page?;
            more |= truncated;
            rows.extend(items.into_iter().filter(|s| seen.insert(s.key.clone()) && matches_query(s, query)));
        }
        // A single stage can also exceed the limit. Use the search index for supplemental
        // candidates, then request task metadata (tags, version and state) before filtering.
        // Search does not support mine, so never mix its results into an assignee filter.
        if more
            && query.filter != "mine"
            && let Some(term) = query.text.split_whitespace().next()
        {
            let found = match self.tool("search", json!({"query":term})).await {
                Ok(found) => found,
                Err(_) if !rows.is_empty() => return Ok(rows),
                Err(error) => return Err(error),
            };
            let mut details = Vec::new();
            for hit in found.as_array().into_iter().flatten().filter(|v| v["kind"] == "task") {
                if let Some(key) = hit["ref"].as_str()
                    && belongs(&self.project, key)
                    && seen.insert(key.to_owned())
                {
                    details.push(self.get(key));
                    if details.len() == 10 {
                        break;
                    }
                }
            }
            let mut details = futures_util::stream::iter(details).buffered(3);
            let mut failure = None;
            while let Some(detail) = details.next().await {
                match detail {
                    Ok(item) if matches_query(&item.summary, query) => rows.push(item.summary),
                    Ok(_) => {}
                    Err(error) => failure = Some(error),
                }
            }
            if rows.is_empty()
                && let Some(error) = failure
            {
                return Err(error);
            }
        }
        Ok(rows)
    }

    async fn get(&self, key: &str) -> Result<IssueDetail, TrackerError> {
        let task = self.task("get_task", key, json!({})).await?;
        let summary = summary(&self.project, &task).filter(|s| s.key == key).ok_or(TrackerError::BadKey)?;
        let checklist = task["checklist"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|c| Some((c["text"].as_str()?.to_string(), c["done"].as_bool().unwrap_or(false))))
            .collect();
        Ok(IssueDetail {
            summary,
            body: task["description"].as_str().unwrap_or_default().to_string(),
            assignee: task["assignee"].as_str().map(str::to_string),
            checklist,
        })
    }

    async fn set_state(&self, key: &str, state: IssueState) -> Result<(), TrackerError> {
        let stage = match state {
            IssueState::InProgress => "in_progress",
            IssueState::InReview => "review",
            IssueState::Done => "done",
        };
        self.task("update_task", key, json!({"stage":stage})).await.map(|_| ())
    }

    async fn comment(&self, key: &str, body: &str) -> Result<(), TrackerError> {
        self.task("add_comment", key, json!({"body":body})).await.map(|_| ())
    }
}

fn belongs(project: &str, key: &str) -> bool {
    key.rsplit_once('-').is_some_and(|(p, n)| p == project && !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

fn tasks(value: &Value) -> Result<&[Value], TrackerError> {
    value["tasks"].as_array().map(Vec::as_slice).ok_or_else(|| TrackerError::Api("Invalid MightyWork task list.".into()))
}

fn summary(project: &str, task: &Value) -> Option<IssueSummary> {
    let key = task["key"].as_str()?;
    if !belongs(project, key) {
        return None;
    }
    let mut labels: Vec<_> = task["tags"].as_array().into_iter().flatten().filter_map(|t| t.as_str().map(str::to_string)).collect();
    if let Some(version) = task["version"].as_str()
        && !labels.iter().any(|l| l == version)
    {
        labels.push(version.to_owned());
    }
    Some(IssueSummary {
        key: key.into(),
        title: task["title"].as_str()?.into(),
        labels,
        state: task["stage"].as_str().map(str::to_string),
        priority: task["priority"].as_str().map(str::to_string),
        updated_at: task["updated_at"].as_str().map(str::to_string),
        url: task["url"].as_str().filter(|u| on_server(u)).map(str::to_string),
    })
}

fn matches_query(item: &IssueSummary, query: &IssueQuery) -> bool {
    if query.filter == "open" && item.state.as_deref() == Some("done") {
        return false;
    }
    let fields = [&item.key, &item.title].into_iter().chain(&item.state).chain(&item.labels).map(|s| s.to_lowercase()).collect::<Vec<_>>();
    query.text.split_whitespace().all(|term| fields.iter().any(|field| field.contains(term)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trackers::{WorkEvent, config_from_args, default_filter, secret_id, write_back_plan};
    use mighty_platform::http::{HttpsRequest, HttpsResponse};
    use mighty_platform::{BoxFuture, Result as HttpResult};
    use std::sync::Mutex;

    #[derive(Default)]
    struct TestServer {
        calls: Mutex<Vec<Value>>,
        truncated: bool,
    }

    impl HttpsSend for TestServer {
        fn get(&self, _: HttpsRequest, _: usize) -> BoxFuture<'_, HttpResult<HttpsResponse>> {
            unreachable!()
        }
        fn post_json(&self, request: HttpsRequest, body: Vec<u8>, _: usize) -> BoxFuture<'_, HttpResult<(HttpsResponse, Option<String>)>> {
            assert_eq!(request.url, ENDPOINT);
            assert!(request.headers.contains(&("Authorization".into(), "Bearer test-secret".into())));
            let rpc: Value = serde_json::from_slice(&body).unwrap();
            let mut result = json!({});
            if rpc["method"] == "tools/call" {
                assert!(request.headers.contains(&("Mcp-Session-Id".into(), "session".into())));
                let params = &rpc["params"];
                self.calls.lock().unwrap().push(params.clone());
                let args = &params["arguments"];
                assert_eq!(args["project"], "MC");
                let data = match params["name"].as_str().unwrap() {
                    "list_tasks" if self.truncated => json!({"total":201,"tasks":[{"key":"MC-1","title":"One","stage":"done"}]}),
                    "search" => json!([{"kind":"wiki","ref":"MC-4"},{"kind":"task","ref":"MC-2"}]),
                    "list_tasks" => json!({"tasks":[
                        {"key":"MC-1","title":"One","stage":"done"},
                        {"key":"MC-2","title":"Two","stage":"qa","tags":["label"],"version":"v1"},
                        {"key":"XX-3","title":"Other project","stage":"todo"}]}),
                    "get_task" => {
                        json!({"key":"MC-2","title":"Two","stage":"review","tags":["desktop"],"description":"notes","checklist":[{"text":"verify","done":true}]})
                    }
                    "update_task" | "add_comment" => json!({"key":"MC-2"}),
                    _ => panic!("unexpected tool"),
                };
                result = json!({"content":[{"type":"text","text":data.to_string()}]});
            }
            let response = HttpsResponse {
                status: 200,
                body: json!({"jsonrpc":"2.0","id":rpc["id"],"result":result}).to_string(),
                ..Default::default()
            };
            Box::pin(async move { Ok((response, Some("session".into()))) })
        }
    }

    #[tokio::test]
    async fn task_routes_stay_on_the_configured_project() {
        let server = Arc::new(TestServer::default());
        let tracker = MightyWorkTracker {
            https: server.clone(),
            version: "0.8".into(),
            token: Secret::new("test-secret").unwrap(),
            project: "MC".into(),
        };
        assert_eq!(tracker.check().await.unwrap(), "MC");
        let open = tracker.list(&IssueQuery { filter: "open".into(), text: String::new() }).await.unwrap();
        assert_eq!(open.len(), 1);
        assert_eq!(open[0].key, "MC-2");
        for text in ["mc-2", "two", "label", "v1"] {
            assert_eq!(tracker.list(&IssueQuery { filter: "mine".into(), text: text.into() }).await.unwrap(), open);
        }
        let item = tracker.get("MC-2").await.unwrap();
        assert_eq!(item.body, "notes");
        assert_eq!(item.checklist, vec![("verify".into(), true)]);
        assert_eq!(tracker.get("MC-1").await, Err(TrackerError::BadKey));
        assert_eq!(tracker.comment("XX-3", "bad").await, Err(TrackerError::BadKey));
        for state in [IssueState::InProgress, IssueState::InReview, IssueState::Done] {
            tracker.set_state("MC-2", state).await.unwrap();
        }
        tracker.comment("MC-2", "PR").await.unwrap();
        let calls = server.calls.lock().unwrap();
        assert_eq!(calls[2]["arguments"]["mine"], true);
        assert_eq!(calls.len(), 12);
        for (i, stage) in ["in_progress", "review", "done"].into_iter().enumerate() {
            assert_eq!(calls[8 + i]["arguments"], json!({"project":"MC","task":"MC-2","stage":stage}));
        }
        assert_eq!(calls[11]["arguments"], json!({"project":"MC","task":"MC-2","body":"PR"}));
    }

    #[tokio::test]
    async fn search_recovers_metadata_beyond_one_page_but_never_widens_mine() {
        let server = Arc::new(TestServer { truncated: true, ..Default::default() });
        let tracker = MightyWorkTracker {
            https: server.clone(),
            version: "0.8".into(),
            token: Secret::new("test-secret").unwrap(),
            project: "MC".into(),
        };
        let mut query = IssueQuery { filter: "mine".into(), text: "mc-2 desk review".into() };
        assert!(tracker.list(&query).await.unwrap().is_empty());
        assert!(server.calls.lock().unwrap().iter().all(|c| c["name"] == "list_tasks" && c["arguments"]["mine"] == true));
        query.filter = "all".into();
        let found = tracker.list(&query).await.unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].key, "MC-2");
        assert_eq!(found[0].labels, ["desktop"]);
    }

    #[test]
    fn terms_match_across_fields() {
        let item = summary("MC", &json!({"key":"MC-42","title":"Capture","stage":"qa","tags":["desktop"],"version":"v1"})).unwrap();
        assert!(matches_query(&item, &IssueQuery { filter: "open".into(), text: "mc-42 cap desk qa v1".into() }));
        assert!(!matches_query(&item, &IssueQuery { filter: "open".into(), text: "mc-42 missing".into() }));
    }

    #[test]
    fn only_the_fixed_tracker_accepts_its_trusted_slash_alias() {
        let dir = std::env::temp_dir().join(format!("mc626-tracker-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let mut saved = StoredMcpOAuthToken {
            server_name: SERVER.into(),
            server_url: format!("{ENDPOINT}/"),
            access_token: "synthetic".into(),
            ..Default::default()
        };
        agent_context::save_mcp_oauth_token(&dir, saved.clone()).unwrap();
        assert!(agent_context::hub_oauth_token(&dir, SERVER, ENDPOINT).is_none());
        assert!(trusted_hub_token(&dir).is_some());
        saved.expires_at_ms = Some(0);
        agent_context::save_mcp_oauth_token(&dir, saved.clone()).unwrap();
        assert!(trusted_hub_token(&dir).is_none());
        saved.expires_at_ms = None;
        saved.server_url = format!("{ENDPOINT}?project=other");
        agent_context::save_mcp_oauth_token(&dir, saved).unwrap();
        assert!(trusted_hub_token(&dir).is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn settings_are_opt_in_and_do_not_redirect_credentials() {
        assert!(config_from_args(SERVER, None, &json!({"enabled":true})).is_err());
        let config = config_from_args(SERVER, None, &json!({"enabled":true,"site":"https://other.invalid","project":" mc "})).unwrap();
        assert_eq!(config.site, None);
        assert_eq!(config.project.as_deref(), Some("MC"));
        assert_eq!(secret_id(&config), "issue-tracker.mightywork");
        assert_eq!(default_filter(&config), "open");
        for event in [WorkEvent::Started, WorkEvent::PullRequest(Some("url".into())), WorkEvent::Merged] {
            assert_eq!(write_back_plan(&config, &event), (None, None));
        }
        let mut saved = StoredMcpOAuthToken { server_name: SERVER.into(), server_url: ENDPOINT.into(), ..Default::default() };
        assert!(trusted_credential(&saved));
        saved.server_url = "https://other.invalid/mcp".into();
        assert!(!trusted_credential(&saved));
        saved.server_url = ENDPOINT.into();
        saved.expires_at_ms = Some(0);
        saved.refresh_token = Some("secret".into());
        saved.token_endpoint = Some("https://mightywork.duckdns.org.other.invalid/token".into());
        assert!(!trusted_credential(&saved));
        saved.token_endpoint = Some("https://mightywork.duckdns.org/token".into());
        assert!(trusted_credential(&saved));
        saved.server_name = "other".into();
        assert!(!trusted_credential(&saved));
    }
}
