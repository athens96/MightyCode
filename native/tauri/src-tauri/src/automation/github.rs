//! MC-32's GitHub trigger: a local app cannot receive GitHub's webhooks, so it looks through `gh api` (the person's own sign-in), at
//! most every 5 minutes and only for workspaces with a GitHub trigger, sending the last ETag as `If-None-Match` (a 304 costs no rate
//! limit) and backing off while nothing changes or the look fails.
//!
//! - `pr_opened`: `repos/<repo>/pulls?state=open&sort=created&direction=desc&per_page=20`, a pull request not seen before.
//! - `review_requested`: `repos/<repo>/notifications?participating=true`, a notification whose reason is `review_requested`.
//! - `ci_failed`: `repos/<repo>/actions/runs?status=failure&per_page=10`, a failed workflow run not seen before.
//!
//! The first look of a watch only learns what is there. MC-97: each event comes from `github:<repo>`, typed as
//! [`GitHubEvent::kind`] (`github.pr.opened`), about `PR#n`, `issue#n`, `run-<id>` or `release:<tag>`, by its author when known.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use mighty_core::automation::outside::{is_outside_association, mark_outside};
use mighty_core::automation::spec::GitHubEvent;
use mighty_core::automation::watch::TriggerEvent;
use mighty_platform::SpawnRequest;
use serde_json::Value;

use crate::host::Host;

/// What `gh api -i` printed: the status, the headers (lower-case names) and the body.
#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    pub status: u16,
    pub headers: HashMap<String, String>,
    pub body: Value,
}

impl Answer {
    pub fn etag(&self) -> Option<&str> {
        self.headers.get("etag").map(String::as_str)
    }
}

/// `gh api -i`'s output read: the status line, the headers up to the blank line, then the JSON body (none for a 304).
pub fn parse_include(stdout: &[u8]) -> Option<Answer> {
    let text = String::from_utf8_lossy(stdout);
    let text = text.trim_start();
    let (head, body) = match text.find("\r\n\r\n") {
        Some(at) => (&text[..at], &text[at + 4..]),
        None => match text.find("\n\n") {
            Some(at) => (&text[..at], &text[at + 2..]),
            None => (text, ""),
        },
    };
    let mut lines = head.lines();
    let status: u16 = lines.next()?.split_whitespace().nth(1)?.parse().ok()?;
    let headers = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_string()))
        .collect();
    let body = if body.trim().is_empty() { Value::Null } else { serde_json::from_str(body.trim()).unwrap_or(Value::Null) };
    Some(Answer { status, headers, body })
}

/// The endpoint one event is looked for at.
pub fn endpoint(event: GitHubEvent, repo: &str) -> String {
    match event {
        GitHubEvent::PrOpened => format!("repos/{repo}/pulls?state=open&sort=created&direction=desc&per_page=20"),
        GitHubEvent::ReviewRequested => format!("repos/{repo}/notifications?participating=true"),
        GitHubEvent::CiFailed => format!("repos/{repo}/actions/runs?status=failure&per_page=10"),
        // MC-66
        GitHubEvent::ReleasePublished => format!("repos/{repo}/releases?per_page=10"),
        GitHubEvent::PrMerged => format!("repos/{repo}/pulls?state=closed&sort=updated&direction=desc&per_page=20"),
        GitHubEvent::IssueOpened => format!("repos/{repo}/issues?state=open&sort=created&direction=desc&per_page=20"),
    }
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

/// An API address of a pull request or issue as its page (`https://api.github.com/repos/o/r/pulls/5` → `https://github.com/o/r/pull/5`).
fn page_of(api: &str) -> Option<String> {
    let rest = api.strip_prefix("https://api.github.com/repos/")?;
    let parts: Vec<&str> = rest.split('/').collect();
    match parts.as_slice() {
        [owner, repo, "pulls", n] => Some(format!("https://github.com/{owner}/{repo}/pull/{n}")),
        [owner, repo, "issues", n] => Some(format!("https://github.com/{owner}/{repo}/issues/{n}")),
        _ => None,
    }
}

/// MC-66: the named values of an event (for a filter and the prompt's `{{…}}`), the empty ones left out.
fn fields(pairs: &[(&str, String)]) -> BTreeMap<String, String> {
    pairs.iter().filter(|(_, v)| !v.is_empty()).map(|(k, v)| (k.to_string(), v.clone())).collect()
}

fn labels_of(item: &Value) -> String {
    item.get("labels")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|l| text(l, "name"))
        .filter(|n| !n.is_empty())
        .collect::<Vec<_>>()
        .join(",")
}

/// A pull request's values as `pr.*`, with the filter's `author`, `base` and `labels`.
fn pr_fields(pr: &Value, number: u64) -> BTreeMap<String, String> {
    let author = pr.get("user").map(|u| text(u, "login")).unwrap_or("").to_string();
    let base = pr.get("base").map(|b| text(b, "ref")).unwrap_or("").to_string();
    let branch = pr.get("head").map(|h| text(h, "ref")).unwrap_or("").to_string();
    let labels = labels_of(pr);
    fields(&[
        ("pr.number", number.to_string()),
        ("pr.title", text(pr, "title").to_string()),
        ("pr.url", text(pr, "html_url").to_string()),
        ("pr.author", author.clone()),
        ("pr.base", base.clone()),
        ("pr.branch", branch),
        ("author", author),
        ("base", base),
        ("labels", labels),
    ])
}

/// The number at the end of a pull request's page or API address (`…/pull/9`, `…/pulls/9`).
fn pr_number_of(url: &str) -> Option<u64> {
    let (head, number) = url.trim_end_matches('/').rsplit_once('/')?;
    (head.ends_with("/pull") || head.ends_with("/pulls")).then(|| number.parse().ok()).flatten()
}

/// The events an answer of `repo` holds, newest first as GitHub lists them.
/// MC-445: whether a 2xx answer for `event` is a list GitHub gives (`workflow_runs` for CI runs, the list itself for the others).
/// An empty or broken body (read as null) or any other shape is no answer: the look could not see, never "nothing new".
pub fn readable(event: GitHubEvent, body: &Value) -> bool {
    match event {
        GitHubEvent::CiFailed => body.get("workflow_runs").is_some_and(Value::is_array),
        _ => body.is_array(),
    }
}

pub fn events_of(event: GitHubEvent, repo: &str, body: &Value) -> Vec<TriggerEvent> {
    let source = format!("github:{repo}");
    events_in(event, body)
        .into_iter()
        .map(|(found, subject)| {
            // A merge's actor is who merged it, which the list does not say.
            let actor = (event != GitHubEvent::PrMerged).then(|| found.fields.get("author").cloned()).flatten();
            found.with_envelope(&source, event.kind(), &subject, actor.as_deref())
        })
        .collect()
}

/// MC-144: whether the pull request or issue `item` was opened by someone outside its repository.
fn outside_author(item: &Value) -> bool {
    is_outside_association(text(item, "author_association"))
}

/// MC-149: a review request does not say who opened its pull request: what the pull request's own answer says, and outside when it
/// could not be read or says nothing.
pub fn review_is_outside(pr: Option<&Value>) -> bool {
    pr.is_none_or(|pr| text(pr, "author_association").is_empty() || outside_author(pr))
}

/// MC-144: whether a workflow run is of a fork's code (a fork deleted since leaves no head repository).
fn of_a_fork(run: &Value) -> bool {
    let name = |key: &str| run.get(key).map(|r| text(r, "full_name")).unwrap_or("");
    let (head, own) = (name("head_repository"), name("repository"));
    !own.is_empty() && !head.eq_ignore_ascii_case(own)
}

/// MC-144: whether a GitHub webhook's body is by someone outside: the author of its pull request, issue, discussion, comment or
/// review, or a fork's workflow run.
pub fn body_is_outside(body: &Value) -> bool {
    ["pull_request", "issue", "discussion", "comment", "review"].iter().filter_map(|key| body.get(*key)).any(outside_author)
        || body.get("workflow_run").is_some_and(of_a_fork)
}

/// `event` marked as made from outside when `outside`.
fn marked(mut event: TriggerEvent, outside: bool) -> TriggerEvent {
    if outside {
        mark_outside(&mut event);
    }
    event
}

/// The events an answer holds, each with its subject.
fn events_in(event: GitHubEvent, body: &Value) -> Vec<(TriggerEvent, String)> {
    let items = || body.as_array().into_iter().flatten();
    let url = |v: &Value| Some(text(v, "html_url").to_string()).filter(|u| !u.is_empty());
    match event {
        GitHubEvent::PrOpened => items()
            .filter_map(|pr| {
                let number = pr.get("number")?.as_u64()?;
                let author = pr.get("user").map(|u| text(u, "login")).unwrap_or("");
                let event = TriggerEvent {
                    id: format!("pr:{number}"),
                    title: format!("PR #{number}: {} ({author})", text(pr, "title")),
                    url: url(pr),
                    fields: pr_fields(pr, number),
                    ..TriggerEvent::default()
                };
                Some((marked(event, outside_author(pr)), format!("PR#{number}")))
            })
            .collect(),
        GitHubEvent::ReviewRequested => items()
            .filter(|n| text(n, "reason") == "review_requested")
            .filter_map(|n| {
                let subject = n.get("subject")?;
                let page = page_of(text(subject, "url"));
                let number = pr_number_of(text(subject, "url"));
                let event = TriggerEvent {
                    id: format!("rr:{}:{}", text(n, "id"), text(n, "updated_at")),
                    title: format!("Review requested: {}", text(subject, "title")),
                    url: page.clone(),
                    fields: fields(&[
                        ("pr.number", number.map(|n| n.to_string()).unwrap_or_default()),
                        ("pr.title", text(subject, "title").to_string()),
                        ("pr.url", page.unwrap_or_default()),
                    ]),
                    ..TriggerEvent::default()
                };
                Some((event, number.map_or_else(|| format!("notification:{}", text(n, "id")), |n| format!("PR#{n}"))))
            })
            .collect(),
        GitHubEvent::CiFailed => body
            .get("workflow_runs")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|run| {
                let id = run.get("id")?.as_u64()?;
                let actor = run.get("actor").map(|a| text(a, "login")).unwrap_or("").to_string();
                let event = TriggerEvent {
                    id: format!("ci:{id}"),
                    title: format!("CI failed: {} on {} ({})", text(run, "name"), text(run, "head_branch"), text(run, "display_title")),
                    url: url(run),
                    fields: fields(&[
                        ("ci.name", text(run, "name").to_string()),
                        ("ci.branch", text(run, "head_branch").to_string()),
                        ("ci.title", text(run, "display_title").to_string()),
                        ("ci.url", text(run, "html_url").to_string()),
                        ("author", actor),
                        ("base", text(run, "head_branch").to_string()),
                    ]),
                    ..TriggerEvent::default()
                };
                Some((marked(event, of_a_fork(run)), format!("run-{id}")))
            })
            .collect(),
        GitHubEvent::ReleasePublished => items()
            .filter(|r| !r.get("draft").and_then(Value::as_bool).unwrap_or(false))
            .filter_map(|r| {
                let id = r.get("id")?.as_u64()?;
                let tag = text(r, "tag_name");
                let author = r.get("author").map(|a| text(a, "login")).unwrap_or("").to_string();
                let event = TriggerEvent {
                    id: format!("rel:{id}"),
                    title: format!("Release {tag}: {}", text(r, "name")),
                    url: url(r),
                    fields: fields(&[
                        ("release.tag", tag.to_string()),
                        ("release.name", text(r, "name").to_string()),
                        ("release.url", text(r, "html_url").to_string()),
                        ("author", author),
                        ("base", text(r, "target_commitish").to_string()),
                    ]),
                    ..TriggerEvent::default()
                };
                Some((event, format!("release:{tag}")))
            })
            .collect(),
        GitHubEvent::PrMerged => items()
            .filter(|pr| pr.get("merged_at").is_some_and(|m| !m.is_null()))
            .filter_map(|pr| {
                let number = pr.get("number")?.as_u64()?;
                let event = TriggerEvent {
                    id: format!("merged:{number}"),
                    title: format!("PR #{number} merged: {}", text(pr, "title")),
                    url: url(pr),
                    fields: pr_fields(pr, number),
                    ..TriggerEvent::default()
                };
                Some((event, format!("PR#{number}")))
            })
            .collect(),
        GitHubEvent::IssueOpened => items()
            // The issues list carries pull requests too.
            .filter(|i| i.get("pull_request").is_none())
            .filter_map(|issue| {
                let number = issue.get("number")?.as_u64()?;
                let author = issue.get("user").map(|u| text(u, "login")).unwrap_or("").to_string();
                let event = TriggerEvent {
                    id: format!("issue:{number}"),
                    title: format!("Issue #{number}: {} ({author})", text(issue, "title")),
                    url: url(issue),
                    fields: fields(&[
                        ("issue.number", number.to_string()),
                        ("issue.title", text(issue, "title").to_string()),
                        ("issue.url", text(issue, "html_url").to_string()),
                        ("issue.author", author.clone()),
                        ("author", author),
                        ("labels", labels_of(issue)),
                    ]),
                    ..TriggerEvent::default()
                };
                Some((marked(event, outside_author(issue)), format!("issue#{number}")))
            })
            .collect(),
    }
}

/// `gh`, the folder it runs in and the repository, for a workspace.
pub struct Gh {
    pub gh: PathBuf,
    pub cwd: PathBuf,
    pub repo: String,
}

impl Gh {
    pub async fn for_workspace(host: &Arc<Host>, workspace: &mighty_core::model::Workspace) -> Result<Gh, String> {
        let tracker = crate::trackers::github::GitHubTracker::for_workspace(host, workspace).await.map_err(|e| e.to_string())?;
        let gh = crate::integrations::gh_executable(host).ok_or("GitHub CLI (gh) is not installed.")?;
        let cwd = if workspace.path().is_empty() { std::env::temp_dir() } else { PathBuf::from(workspace.path()) };
        Ok(Gh { gh, cwd, repo: tracker.repo().to_string() })
    }

    /// MC-64: for a named repository (`owner/name`): `gh` only, run in the temporary folder.
    pub fn for_repo(host: &Arc<Host>, repo: &str) -> Result<Gh, String> {
        let gh = crate::integrations::gh_executable(host).ok_or("GitHub CLI (gh) is not installed.")?;
        Ok(Gh { gh, cwd: std::env::temp_dir(), repo: repo.to_string() })
    }

    /// One look at `endpoint`, with the last ETag.
    pub async fn look(&self, host: &Host, endpoint: &str, etag: Option<&str>) -> Result<Answer, String> {
        let mut args: Vec<String> = vec!["api".into(), "-i".into(), "-H".into(), "Accept: application/vnd.github+json".into()];
        if let Some(etag) = etag {
            args.push("-H".into());
            args.push(format!("If-None-Match: {etag}"));
        }
        args.push(endpoint.to_string());
        let request = SpawnRequest::new(self.gh.clone(), args, self.cwd.clone()).env("GH_PROMPT_DISABLED", "1").env("NO_COLOR", "1");
        let captured = mighty_platform::process::capture(host.processes.as_ref(), request, None, Duration::from_secs(20), 2_000_000)
            .await
            .map_err(|e| e.to_string())?;
        // `gh api` exits 1 for a 304 and for errors alike: the printed status decides.
        match parse_include(&captured.stdout) {
            Some(answer) if answer.status == 304 || (200..300).contains(&answer.status) => Ok(answer),
            Some(answer) => Err(format!("HTTP {}", answer.status)),
            None => Err(String::from_utf8_lossy(&captured.stderr).trim().chars().take(300).collect()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gh_include_output_is_read_with_its_etag_and_a_304_has_no_body() {
        let ok = b"HTTP/2.0 200 OK\r\nEtag: W/\"abc\"\r\nX-Ratelimit-Remaining: 4999\r\n\r\n[{\"number\":7,\"title\":\"Add login\",\"html_url\":\"https://github.com/a/b/pull/7\",\"user\":{\"login\":\"kim\"}}]";
        let answer = parse_include(ok).unwrap();
        assert_eq!((answer.status, answer.etag()), (200, Some("W/\"abc\"")));
        let events = events_of(GitHubEvent::PrOpened, "a/b", &answer.body);
        assert_eq!(events[0].id, "pr:7");
        assert_eq!(events[0].title, "PR #7: Add login (kim)");
        assert_eq!(events[0].url.as_deref(), Some("https://github.com/a/b/pull/7"));
        let not_modified = parse_include(b"HTTP/2.0 304 Not Modified\r\nEtag: W/\"abc\"\r\n\r\n").unwrap();
        assert_eq!((not_modified.status, not_modified.body.clone()), (304, Value::Null));
        assert!(parse_include(b"gh: not logged in").is_none());
    }

    #[test]
    fn review_requests_and_failed_runs_are_read_from_their_answers() {
        let notifications = serde_json::json!([
            {"id": "11", "reason": "review_requested", "updated_at": "2026-11-23T01:00:00Z",
             "subject": {"title": "Fix cache", "url": "https://api.github.com/repos/a/b/pulls/9"}},
            {"id": "12", "reason": "mention", "updated_at": "2026-11-23T01:00:00Z", "subject": {"title": "x", "url": ""}}
        ]);
        let by = |a: &str| serde_json::json!({ "author_association": a });
        assert!(!review_is_outside(Some(&by("MEMBER"))) && review_is_outside(Some(&by("NONE"))));
        assert!(review_is_outside(Some(&Value::Null)) && review_is_outside(None), "not known: outside");
        let events = events_of(GitHubEvent::ReviewRequested, "a/b", &notifications);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].id, "rr:11:2026-11-23T01:00:00Z");
        assert_eq!(events[0].url.as_deref(), Some("https://github.com/a/b/pull/9"));
        let runs = serde_json::json!({"total_count": 1, "workflow_runs": [
            {"id": 555, "name": "CI", "head_branch": "main", "display_title": "Bump deps", "html_url": "https://github.com/a/b/actions/runs/555"}
        ]});
        let events = events_of(GitHubEvent::CiFailed, "a/b", &runs);
        assert_eq!((events[0].id.as_str(), events[0].title.as_str()), ("ci:555", "CI failed: CI on main (Bump deps)"));
        assert!(events_of(GitHubEvent::CiFailed, "a/b", &Value::Null).is_empty());
        assert_eq!(endpoint(GitHubEvent::CiFailed, "a/b"), "repos/a/b/actions/runs?status=failure&per_page=10");
    }

    /// MC-66: a release, a merged pull request and an opened issue, with the fields filters and prompts read.
    #[test]
    fn releases_merges_and_issues_are_read_with_their_fields() {
        let releases = serde_json::json!([
            {"id": 9, "tag_name": "v0.6.3", "name": "0.6.3", "html_url": "https://github.com/a/b/releases/tag/v0.6.3", "draft": false, "author": {"login": "kim"}},
            {"id": 10, "tag_name": "v0.7.0", "name": "draft", "draft": true}
        ]);
        let events = events_of(GitHubEvent::ReleasePublished, "a/b", &releases);
        assert_eq!(events.len(), 1, "a draft is not published");
        assert_eq!(events[0].id, "rel:9");
        assert_eq!(events[0].fields.get("release.tag").map(String::as_str), Some("v0.6.3"));
        let pulls = serde_json::json!([
            {"number": 5, "title": "Fix", "merged_at": "2026-11-25T01:00:00Z", "html_url": "u", "user": {"login": "kim"},
             "base": {"ref": "main"}, "head": {"ref": "fix"}, "labels": [{"name": "bot"}]},
            {"number": 6, "title": "Closed", "merged_at": null}
        ]);
        let merged = events_of(GitHubEvent::PrMerged, "a/b", &pulls);
        assert_eq!(merged.len(), 1, "closed without merging is not merged");
        assert_eq!(merged[0].id, "merged:5");
        let field = |name: &str| merged[0].fields.get(name).map(String::as_str);
        assert_eq!(
            (field("pr.author"), field("base"), field("labels"), field("pr.branch")),
            (Some("kim"), Some("main"), Some("bot"), Some("fix"))
        );
        let issues = serde_json::json!([
            {"number": 7, "title": "Crash", "html_url": "i", "user": {"login": "lee"}, "labels": []},
            {"number": 8, "title": "A PR", "pull_request": {}}
        ]);
        let opened = events_of(GitHubEvent::IssueOpened, "a/b", &issues);
        assert_eq!(opened.len(), 1, "pull requests in the issues list are not issues");
        assert_eq!(opened[0].fields.get("issue.title").map(String::as_str), Some("Crash"));
        assert_eq!(endpoint(GitHubEvent::PrMerged, "a/b"), "repos/a/b/pulls?state=closed&sort=updated&direction=desc&per_page=20");
    }

    /// MC-144: a pull request or an issue by someone outside the repository, and a fork's CI run, say so.
    #[test]
    fn events_from_outside_the_repository_are_marked() {
        let outside = |event: GitHubEvent, body: Value| mighty_core::automation::outside::is_outsider(&events_of(event, "o/r", &body)[0]);
        let pr =
            |word: &str| serde_json::json!([{"number": 1, "title": "t", "author_association": word, "merged_at": "2026-11-25T01:00:00Z"}]);
        assert!(outside(GitHubEvent::PrOpened, pr("NONE")) && outside(GitHubEvent::IssueOpened, pr("CONTRIBUTOR")));
        assert!(!outside(GitHubEvent::PrOpened, pr("MEMBER")));
        assert!(!outside(GitHubEvent::PrMerged, pr("NONE")), "someone of the repository merged it");
        let run = |head: &str| serde_json::json!({"workflow_runs": [{"id": 1, "head_branch": "main", "repository": {"full_name": "o/r"}, "head_repository": {"full_name": head}}]});
        assert!(outside(GitHubEvent::CiFailed, run("evil/r")), "a fork's main branch is not ours");
        assert!(!outside(GitHubEvent::CiFailed, run("O/R")));
    }

    /// MC-144: a fork deleted after its run leaves no `head_repository`: still not this repository's code.
    #[test]
    fn a_run_whose_fork_is_gone_is_from_outside() {
        for head in [serde_json::json!(null), serde_json::json!({})] {
            let run = serde_json::json!({"id": 1, "head_branch": "main", "repository": {"full_name": "o/r"}, "head_repository": head});
            let event = &events_of(GitHubEvent::CiFailed, "o/r", &serde_json::json!({ "workflow_runs": [run] }))[0];
            assert!(mighty_core::automation::outside::is_outsider(event), "{head}");
            assert!(body_is_outside(&serde_json::json!({ "workflow_run": run })), "{head}");
        }
        assert!(body_is_outside(&serde_json::json!({"discussion": {"author_association": "NONE"}})), "a discussion has an author too");
    }

    /// MC-97: each GitHub event's envelope: from `github:<repo>`, its type, its subject and its author.
    #[test]
    fn each_github_event_carries_its_envelope() {
        let envelope = |event: GitHubEvent, body: Value| {
            let found = events_of(event, "o/r", &body);
            let e = &found[0];
            assert_eq!(e.source, "github:o/r");
            assert_eq!(e.fields.get("event.type").map(String::as_str), Some(e.kind.as_str()));
            (e.kind.clone(), e.subject.clone(), e.actor.clone())
        };
        let pr = serde_json::json!([{"number": 412, "title": "t", "user": {"login": "kim"}, "merged_at": "2026-11-25T01:00:00Z"}]);
        assert_eq!(envelope(GitHubEvent::PrOpened, pr.clone()), ("github.pr.opened".into(), "PR#412".into(), Some("kim".into())));
        assert_eq!(envelope(GitHubEvent::PrMerged, pr), ("github.pr.merged".into(), "PR#412".into(), None));
        let review = serde_json::json!([{"id": "3", "reason": "review_requested", "subject": {"title": "t", "url": "https://api.github.com/repos/o/r/pulls/9"}}]);
        assert_eq!(envelope(GitHubEvent::ReviewRequested, review), ("github.pr.review_requested".into(), "PR#9".into(), None));
        let runs = serde_json::json!({"workflow_runs": [{"id": 123, "name": "CI", "actor": {"login": "lee"}}]});
        assert_eq!(envelope(GitHubEvent::CiFailed, runs), ("github.ci.failed".into(), "run-123".into(), Some("lee".into())));
        let releases = serde_json::json!([{"id": 1, "tag_name": "v1.0.0", "author": {"login": "kim"}}]);
        assert_eq!(
            envelope(GitHubEvent::ReleasePublished, releases),
            ("github.release.published".into(), "release:v1.0.0".into(), Some("kim".into()))
        );
        let issues = serde_json::json!([{"number": 7, "title": "t", "user": {"login": "park"}}]);
        assert_eq!(envelope(GitHubEvent::IssueOpened, issues), ("github.issue.opened".into(), "issue#7".into(), Some("park".into())));
    }
}

#[cfg(test)]
mod readable_tests {
    use super::*;

    /// MC-445: an empty or broken 2xx answer (read as null) or one of another shape is no answer, so the look is noted as one that
    /// could not see, never as nothing new; an empty list GitHub gives is a real answer with nothing in it.
    #[test]
    fn an_empty_or_broken_answer_is_not_nothing_new() {
        let broken = parse_include(b"HTTP/2.0 200 OK\r\nEtag: \"x\"\r\n\r\n{not json").unwrap();
        let empty = parse_include(b"HTTP/2.0 200 OK\r\nEtag: \"x\"\r\n\r\n").unwrap();
        for event in [GitHubEvent::PrOpened, GitHubEvent::CiFailed, GitHubEvent::ReviewRequested] {
            assert!(!readable(event, &broken.body));
            assert!(!readable(event, &empty.body));
        }
        assert!(readable(GitHubEvent::PrOpened, &serde_json::json!([])));
        assert!(!readable(GitHubEvent::PrOpened, &serde_json::json!({"message": "Not Found"})));
        assert!(readable(GitHubEvent::CiFailed, &serde_json::json!({"total_count": 0, "workflow_runs": []})));
        assert!(!readable(GitHubEvent::CiFailed, &serde_json::json!([])));
    }
}
