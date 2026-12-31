//! Integration tests for pagination and transient-failure retries using a
//! tiny loopback HTTP server. No external forge credentials are needed.

use jigit::forge::{ForgeAdapter, collect_linked_pages, collect_offset_pages, send_with_retry};
use jigit::model::{
    Account, ForgeKind, ItemState, ItemUpdate, MergeMethod, Milestone, ReviewCommentInput,
    ReviewEvent,
};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

async fn read_http_request(stream: &mut TcpStream) -> String {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let n = stream.read(&mut chunk).await.unwrap_or(0);
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(pos) = buf.windows(4).position(|window| window == b"\r\n\r\n") {
            let header_end = pos + 4;
            let headers = String::from_utf8_lossy(&buf[..pos]);
            let content_length = headers
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().ok())
                        .flatten()
                })
                .unwrap_or(0);
            if buf.len() >= header_end + content_length {
                break;
            }
        }
        if buf.len() > 1024 * 1024 {
            break;
        }
    }
    String::from_utf8_lossy(&buf).to_string()
}

async fn serve(handler: impl Fn(String) -> String + Send + Sync + 'static) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let handler = Arc::new(handler);
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            let handler = Arc::clone(&handler);
            tokio::spawn(async move {
                let request = read_http_request(&mut stream).await;
                let response = handler(request);
                let _ = stream.write_all(response.as_bytes()).await;
            });
        }
    });
    format!("http://{addr}")
}

fn json_response(body: &str, extra_headers: &str) -> String {
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{extra_headers}\r\n{body}",
        body.len()
    )
}

/// Extract a query parameter from the request line without being fooled by
/// similarly named parameters (for example `page` vs `per_page`).
fn query_param(line: &str, name: &str) -> Option<String> {
    let target = line.split_whitespace().nth(1)?;
    let query = target.split_once('?')?.1;
    query.split('&').find_map(|pair| {
        let (key, value) = pair.split_once('=')?;
        (key == name).then(|| value.to_owned())
    })
}

#[tokio::test]
async fn github_link_pages_are_followed_until_last() {
    let links = Arc::new(Mutex::new(None::<String>));
    let links_for_server = Arc::clone(&links);
    let base = serve(move |line| {
        let page = query_param(&line, "page")
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(1);
        let host = links_for_server.lock().unwrap().clone().unwrap_or_default();
        match page {
            1 => json_response(
                "[1,2]",
                &format!("Link: <{host}/items?page=2>; rel=\"next\"\r\n"),
            ),
            2 => json_response(
                "[3,4]",
                &format!("Link: <{host}/items?page=3>; rel=\"next\"\r\n"),
            ),
            _ => json_response("[5]", ""),
        }
    })
    .await;
    *links.lock().unwrap() = Some(base.clone());

    let http = reqwest::Client::new();
    let items: Vec<i32> =
        collect_linked_pages(format!("{base}/items?per_page=100"), |url| http.get(url))
            .await
            .unwrap();
    assert_eq!(items, vec![1, 2, 3, 4, 5]);
}

#[tokio::test]
async fn forgejo_offset_pages_stop_at_short_page() {
    let base = serve(|line| {
        if line.contains("page=1") {
            json_response("[1,2]", "X-Total-Count: 3\r\n")
        } else {
            json_response("[3]", "X-Total-Count: 3\r\n")
        }
    })
    .await;

    let http = reqwest::Client::new();
    let items: Vec<i32> = collect_offset_pages(&format!("{base}/items"), 2, |url| http.get(url))
        .await
        .unwrap();
    assert_eq!(items, vec![1, 2, 3]);
}

#[tokio::test]
async fn retry_succeeds_after_rate_limit() {
    let attempts = Arc::new(Mutex::new(0u32));
    let attempts_for_handler = Arc::clone(&attempts);
    let base = serve(move |_line| {
        let mut count = attempts_for_handler.lock().unwrap();
        *count += 1;
        if *count < 3 {
            "HTTP/1.1 429 Too Many Requests\r\nRetry-After: 0\r\nContent-Length: 4\r\n\r\nrate"
                .to_string()
        } else {
            json_response("{\"ok\":true}", "")
        }
    })
    .await;

    let http = reqwest::Client::new();
    let url = format!("{base}/items");
    let response = send_with_retry(|| http.get(url.clone())).await.unwrap();
    let body: serde_json::Value = response.json().await.unwrap();
    assert_eq!(body["ok"], true);
    assert_eq!(*attempts.lock().unwrap(), 3);
}

#[tokio::test]
async fn github_adapter_uses_api_host_and_paginates() {
    let links = Arc::new(Mutex::new(None::<String>));
    let links_for_server = Arc::clone(&links);
    let base = serve(move |line| {
        let host = links_for_server.lock().unwrap().clone().unwrap_or_default();
        if line.contains("/user/repos") && line.contains("page=2") {
            json_response("[]", "")
        } else if line.contains("/user/repos") {
            json_response(
                r#"[{"name":"demo","full_name":"alice/demo","private":false,"html_url":"https://example.test/alice/demo","default_branch":"main","stargazers_count":3}]"#,
                &format!("Link: <{host}/user/repos?page=2>; rel=\"next\"\r\n"),
            )
        } else if line.contains("/notifications") && line.contains("page=2") {
            json_response("[]", "")
        } else if line.contains("/notifications") {
            json_response(
                "[]",
                &format!("Link: <{host}/notifications?page=2>; rel=\"next\"\r\n"),
            )
        } else {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_string()
        }
    })
    .await;
    *links.lock().unwrap() = Some(base.clone());

    let host = base.trim_start_matches("http://").to_string();
    let account = Account {
        id: "gh-local".into(),
        forge: ForgeKind::GITHUB.into(),
        host,
        username: "alice".into(),
        display_name: None,
        avatar_url: None,
        created_at: chrono::Utc::now(),
        token_scopes: Vec::new(),
        oauth_client_id: None,
        oauth_expires_at: None,
    };
    let adapter = jigit::forge::github::GithubAdapter::new();
    let http = reqwest::Client::new();
    let repos = adapter.list_repos(&http, &account, "token").await.unwrap();
    assert_eq!(repos.len(), 1);
    assert_eq!(repos[0].full_name, "alice/demo");
    let notifications = adapter
        .list_notifications(&http, &account, "token")
        .await
        .unwrap();
    assert!(notifications.is_empty());
}

#[tokio::test]
async fn forbidden_auth_error_is_not_retried() {
    let attempts = Arc::new(Mutex::new(0u32));
    let attempts_for_handler = Arc::clone(&attempts);
    let base = serve(move |_line| {
        *attempts_for_handler.lock().unwrap() += 1;
        "HTTP/1.1 403 Forbidden\r\nContent-Length: 18\r\n\r\n{\"message\":\"nope\"}".to_string()
    })
    .await;

    let http = reqwest::Client::new();
    let url = format!("{base}/user");
    let err = send_with_retry(|| http.get(url.clone())).await.unwrap_err();
    assert!(matches!(
        err,
        jigit::forge::ForgeError::Api { status: 403, .. }
    ));
    assert_eq!(*attempts.lock().unwrap(), 1);
}

#[tokio::test]
async fn rate_limited_forbidden_is_retried() {
    let attempts = Arc::new(Mutex::new(0u32));
    let attempts_for_handler = Arc::clone(&attempts);
    let base = serve(move |_line| {
        let mut count = attempts_for_handler.lock().unwrap();
        *count += 1;
        if *count == 1 {
            "HTTP/1.1 403 Forbidden\r\nRetry-After: 0\r\nX-RateLimit-Remaining: 0\r\nContent-Length: 4\r\n\r\nslow"
                .to_string()
        } else {
            json_response("{\"ok\":true}", "")
        }
    })
    .await;

    let http = reqwest::Client::new();
    let url = format!("{base}/user");
    let response = send_with_retry(|| http.get(url.clone())).await.unwrap();
    assert_eq!(response.status(), 200);
    assert_eq!(*attempts.lock().unwrap(), 2);
}

#[tokio::test]
async fn mutation_does_not_retry_server_error() {
    let attempts = Arc::new(Mutex::new(0u32));
    let attempts_for_handler = Arc::clone(&attempts);
    let base = serve(move |_line| {
        *attempts_for_handler.lock().unwrap() += 1;
        "HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\n\r\n".to_string()
    })
    .await;

    let http = reqwest::Client::new();
    let url = format!("{base}/issues");
    let err = jigit::forge::send_mutation_with_retry(|| http.post(url.clone()))
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        jigit::forge::ForgeError::Api { status: 502, .. }
    ));
    assert_eq!(*attempts.lock().unwrap(), 1);
}

#[tokio::test]
async fn conditional_requests_reuse_cache_until_a_write_clears_it() {
    let requests = Arc::new(Mutex::new(Vec::<String>::new()));
    let requests_for_handler = Arc::clone(&requests);
    let base = serve(move |request| {
        requests_for_handler.lock().unwrap().push(request.clone());
        let lower = request.to_ascii_lowercase();
        if lower.starts_with("patch ") {
            return "HTTP/1.1 204 No Content\r\nContent-Length: 0\r\n\r\n".to_string();
        }
        if lower.contains("if-none-match: \"v1\"") {
            return "HTTP/1.1 304 Not Modified\r\nContent-Length: 0\r\n\r\n".to_string();
        }
        json_response(
            r#"[{"name":"demo","full_name":"alice/demo","private":false,"html_url":"https://example.test/alice/demo","default_branch":"main","stargazers_count":3}]"#,
            "ETag: \"v1\"\r\n",
        )
    })
    .await;

    let host = base.trim_start_matches("http://").to_string();
    let account = Account {
        id: "gh-cache".into(),
        forge: ForgeKind::GITHUB.into(),
        host,
        username: "alice".into(),
        display_name: None,
        avatar_url: None,
        created_at: chrono::Utc::now(),
        token_scopes: Vec::new(),
        oauth_client_id: None,
        oauth_expires_at: None,
    };
    let adapter = jigit::forge::github::GithubAdapter::new();
    let http = reqwest::Client::new();

    let first = adapter.list_repos(&http, &account, "token").await.unwrap();
    let second = adapter.list_repos(&http, &account, "token").await.unwrap();
    assert_eq!(first.len(), 1);
    assert_eq!(second.len(), 1);
    assert_eq!(second[0].full_name, "alice/demo");

    adapter
        .mark_notification_read(&http, &account, "token", "42")
        .await
        .unwrap();
    let third = adapter.list_repos(&http, &account, "token").await.unwrap();
    assert_eq!(third.len(), 1);

    let requests = requests.lock().unwrap();
    let conditional = requests
        .iter()
        .filter(|r| r.to_ascii_lowercase().contains("if-none-match: \"v1\""))
        .count();
    assert_eq!(
        conditional, 1,
        "cache should be revalidated once, then cleared"
    );
    let gets = requests.iter().filter(|r| r.starts_with("GET ")).count();
    assert_eq!(gets, 3);
}

#[tokio::test]
async fn github_lists_issues_and_pull_requests() {
    let base = serve(|request| {
        if request.starts_with("GET /api/v3/repos/alice/demo/issues") {
            json_response(
                r#"[
                  {"number":1,"title":"Bug","body":null,"state":"open","user":{"login":"alice"},
                   "labels":[{"name":"bug"}],"assignees":[{"login":"bob"}],
                   "milestone":{"number":3,"title":"v1.0"},"comments":2,
                   "html_url":"https://github.com/alice/demo/issues/1",
                   "created_at":"2026-01-01T00:00:00Z"},
                  {"number":2,"title":"PR masquerading as issue","state":"open",
                   "user":{"login":"alice"},"html_url":"https://github.com/alice/demo/pull/2",
                   "pull_request":{}}
                ]"#,
                "",
            )
        } else if request.starts_with("GET /api/v3/repos/alice/demo/pulls") {
            json_response(
                r#"[
                  {"number":3,"title":"Merged PR","state":"closed","merged_at":"2026-01-02T00:00:00Z",
                   "head":{"ref":"feat"},"base":{"ref":"main"},"user":{"login":"bob"},
                   "html_url":"https://github.com/alice/demo/pull/3"},
                  {"number":4,"title":"Draft PR","state":"open","draft":true,
                   "head":{"ref":"wip"},"base":{"ref":"main"},"user":{"login":"alice"},
                   "html_url":"https://github.com/alice/demo/pull/4"}
                ]"#,
                "",
            )
        } else {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_string()
        }
    })
    .await;

    let account = local_account(ForgeKind::GITHUB, &base, "gh-items");
    let adapter = jigit::forge::github::GithubAdapter::new();
    let http = reqwest::Client::new();

    let issues = adapter
        .list_issues(&http, &account, "token", "alice/demo")
        .await
        .unwrap();
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0].number, 1);
    assert_eq!(issues[0].labels, vec!["bug".to_string()]);
    assert_eq!(issues[0].assignees, vec!["bob".to_string()]);
    let milestone = issues[0].milestone.as_ref().unwrap();
    assert_eq!(milestone.id, "3");
    assert_eq!(milestone.title, "v1.0");
    assert!(issues[0].body.is_none());

    let pulls = adapter
        .list_pull_requests(&http, &account, "token", "alice/demo")
        .await
        .unwrap();
    assert_eq!(pulls.len(), 2);
    assert_eq!(pulls[0].state, ItemState::Merged);
    assert_eq!(pulls[0].head, "feat");
    assert_eq!(pulls[1].state, ItemState::Draft);
}

#[tokio::test]
async fn forgejo_lists_issues_and_pull_requests() {
    let base = serve(|request| {
        if request.starts_with("GET /api/v1/repos/alice/demo/issues") {
            json_response(
                r#"[
                  {"number":5,"title":"Issue","state":"open","user":{"login":"alice"},
                   "labels":[],"comments":1,"html_url":"https://codeberg.org/alice/demo/issues/5"},
                  {"number":6,"title":"PR","state":"open","user":{"login":"alice"},
                   "html_url":"https://codeberg.org/alice/demo/pulls/6","pull_request":{}}
                ]"#,
                "",
            )
        } else if request.starts_with("GET /api/v1/repos/alice/demo/pulls") {
            json_response(
                r#"[
                  {"number":7,"title":"Merged","state":"closed","merged":true,
                   "head":{"ref":"topic"},"base":{"ref":"main"},"user":{"login":"bob"},
                   "html_url":"https://codeberg.org/alice/demo/pulls/7"}
                ]"#,
                "",
            )
        } else {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_string()
        }
    })
    .await;

    let account = local_account(ForgeKind::CODEBERG, &base, "cb-items");
    let adapter = jigit::forge::codeberg::CodebergAdapter::new();
    let http = reqwest::Client::new();

    let issues = adapter
        .list_issues(&http, &account, "token", "alice/demo")
        .await
        .unwrap();
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0].number, 5);

    let pulls = adapter
        .list_pull_requests(&http, &account, "token", "alice/demo")
        .await
        .unwrap();
    assert_eq!(pulls.len(), 1);
    assert_eq!(pulls[0].state, ItemState::Merged);
    assert_eq!(pulls[0].base, "main");
}

fn local_account(forge: &str, base: &str, id: &str) -> Account {
    Account {
        id: id.into(),
        forge: ForgeKind::from(forge),
        host: base.trim_start_matches("http://").to_string(),
        username: "alice".into(),
        display_name: None,
        avatar_url: None,
        created_at: chrono::Utc::now(),
        token_scopes: Vec::new(),
        oauth_client_id: None,
        oauth_expires_at: None,
    }
}

#[tokio::test]
async fn github_comments_and_updates() {
    let base = serve(|request| {
        if request.starts_with("GET /api/v3/repos/alice/demo/issues/1/comments") {
            json_response(
                r#"[{"id":10,"user":{"login":"bob"},"body":"First!","created_at":"2026-01-01T00:00:00Z","html_url":"https://github.com/alice/demo/issues/1#issuecomment-10"}]"#,
                "",
            )
        } else if request.starts_with("POST /api/v3/repos/alice/demo/issues/1/comments") {
            json_response(
                r#"{"id":11,"user":{"login":"alice"},"body":"Thanks","created_at":"2026-01-01T01:00:00Z","html_url":"https://github.com/alice/demo/issues/1#issuecomment-11"}"#,
                "",
            )
        } else if request.starts_with("PATCH /api/v3/repos/alice/demo/issues/1") {
            json_response(
                r#"{"number":1,"title":"Edited issue","body":"New body","state":"closed","user":{"login":"alice"},"labels":[],"comments":2,"html_url":"https://github.com/alice/demo/issues/1"}"#,
                "",
            )
        } else if request.starts_with("PATCH /api/v3/repos/alice/demo/pulls/2") {
            json_response(
                r#"{"number":2,"title":"Edited PR","body":"PR body","state":"closed","head":{"ref":"feat"},"base":{"ref":"main"},"user":{"login":"alice"},"html_url":"https://github.com/alice/demo/pull/2"}"#,
                "",
            )
        } else {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_string()
        }
    })
    .await;
    let account = local_account(ForgeKind::GITHUB, &base, "gh-actions");
    let adapter = jigit::forge::github::GithubAdapter::new();
    let http = reqwest::Client::new();

    let comments = adapter
        .list_comments(&http, &account, "token", "alice/demo", 1)
        .await
        .unwrap();
    assert_eq!(comments.len(), 1);
    assert_eq!(comments[0].author, "bob");
    assert_eq!(comments[0].body, "First!");

    let created = adapter
        .create_comment(&http, &account, "token", "alice/demo", 1, "Thanks")
        .await
        .unwrap();
    assert_eq!(created.id, "11");

    let issue = adapter
        .update_issue(
            &http,
            &account,
            "token",
            "alice/demo",
            1,
            &ItemUpdate {
                title: Some("Edited issue".into()),
                body: Some("New body".into()),
                state: Some(ItemState::Closed),
            },
        )
        .await
        .unwrap();
    assert_eq!(issue.state, ItemState::Closed);
    assert_eq!(issue.title, "Edited issue");

    let pull = adapter
        .update_pull_request(
            &http,
            &account,
            "token",
            "alice/demo",
            2,
            &ItemUpdate {
                title: Some("Edited PR".into()),
                state: Some(ItemState::Closed),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(pull.state, ItemState::Closed);
    assert_eq!(pull.title, "Edited PR");
}

#[tokio::test]
async fn forgejo_comments_and_updates() {
    let base = serve(|request| {
        if request.starts_with("GET /api/v1/repos/alice/demo/issues/1/comments") {
            json_response(
                r#"[{"id":20,"user":{"login":"bob"},"body":"Hello","created_at":"2026-01-01T00:00:00Z"}]"#,
                "",
            )
        } else if request.starts_with("POST /api/v1/repos/alice/demo/issues/1/comments") {
            json_response(
                r#"{"id":21,"user":{"login":"alice"},"body":"Reply"}"#,
                "",
            )
        } else if request.starts_with("PATCH /api/v1/repos/alice/demo/issues/1") {
            json_response(
                r#"{"number":1,"title":"Closed issue","state":"closed","user":{"login":"alice"},"html_url":"https://codeberg.org/alice/demo/issues/1"}"#,
                "",
            )
        } else if request.starts_with("PATCH /api/v1/repos/alice/demo/pulls/2") {
            "HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n".to_string()
        } else if request.starts_with("PATCH /api/v1/repos/alice/demo/issues/2") {
            json_response(
                r#"{"number":2,"title":"Edited PR","state":"closed","user":{"login":"alice"},"html_url":"https://codeberg.org/alice/demo/pulls/2"}"#,
                "",
            )
        } else if request.starts_with("GET /api/v1/repos/alice/demo/pulls/2") {
            json_response(
                r#"{"number":2,"title":"Edited PR","state":"closed","head":{"ref":"feat"},"base":{"ref":"main"},"user":{"login":"alice"},"html_url":"https://codeberg.org/alice/demo/pulls/2"}"#,
                "",
            )
        } else {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_string()
        }
    })
    .await;
    let account = local_account(ForgeKind::CODEBERG, &base, "cb-actions");
    let adapter = jigit::forge::codeberg::CodebergAdapter::new();
    let http = reqwest::Client::new();

    let comments = adapter
        .list_comments(&http, &account, "token", "alice/demo", 1)
        .await
        .unwrap();
    assert_eq!(comments.len(), 1);
    assert_eq!(comments[0].body, "Hello");

    let created = adapter
        .create_comment(&http, &account, "token", "alice/demo", 1, "Reply")
        .await
        .unwrap();
    assert_eq!(created.id, "21");

    let issue = adapter
        .update_issue(
            &http,
            &account,
            "token",
            "alice/demo",
            1,
            &ItemUpdate {
                title: Some("Closed issue".into()),
                state: Some(ItemState::Closed),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(issue.state, ItemState::Closed);

    let pull = adapter
        .update_pull_request(
            &http,
            &account,
            "token",
            "alice/demo",
            2,
            &ItemUpdate {
                title: Some("Edited PR".into()),
                state: Some(ItemState::Closed),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(pull.title, "Edited PR");
    assert_eq!(pull.state, ItemState::Closed);
}

#[tokio::test]
async fn github_lists_and_sets_labels() {
    let base = serve(|request| {
        if request.starts_with("GET /api/v3/repos/alice/demo/labels") {
            json_response(
                r#"[{"id":1,"name":"bug","color":"d73a4a","description":"Something is broken"}]"#,
                "",
            )
        } else if request.starts_with("PUT /api/v3/repos/alice/demo/issues/1/labels") {
            json_response(r#"[{"id":1,"name":"bug"}]"#, "")
        } else {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_string()
        }
    })
    .await;
    let account = local_account(ForgeKind::GITHUB, &base, "gh-labels");
    let adapter = jigit::forge::github::GithubAdapter::new();
    let http = reqwest::Client::new();

    let labels = adapter
        .list_labels(&http, &account, "token", "alice/demo")
        .await
        .unwrap();
    assert_eq!(labels.len(), 1);
    assert_eq!(labels[0].name, "bug");
    assert_eq!(labels[0].color.as_deref(), Some("d73a4a"));

    adapter
        .set_labels(
            &http,
            &account,
            "token",
            "alice/demo",
            1,
            &["bug".to_string()],
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn forgejo_lists_and_sets_labels_by_id() {
    let base = serve(|request| {
        if request.starts_with("GET /api/v1/repos/alice/demo/labels") {
            json_response(
                r##"[{"id":5,"name":"bug","color":"#d73a4a","description":null}]"##,
                "",
            )
        } else if request.starts_with("PUT /api/v1/repos/alice/demo/issues/1/labels") {
            json_response("[]", "")
        } else {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_string()
        }
    })
    .await;
    let account = local_account(ForgeKind::CODEBERG, &base, "cb-labels");
    let adapter = jigit::forge::codeberg::CodebergAdapter::new();
    let http = reqwest::Client::new();

    let labels = adapter
        .list_labels(&http, &account, "token", "alice/demo")
        .await
        .unwrap();
    assert_eq!(labels.len(), 1);
    assert_eq!(labels[0].name, "bug");

    adapter
        .set_labels(
            &http,
            &account,
            "token",
            "alice/demo",
            1,
            &["bug".to_string()],
        )
        .await
        .unwrap();

    let err = adapter
        .set_labels(
            &http,
            &account,
            "token",
            "alice/demo",
            1,
            &["missing".to_string()],
        )
        .await
        .unwrap_err();
    assert!(err.to_string().contains("missing"));
}

#[tokio::test]
async fn github_merges_pull_request_and_refreshes_state() {
    let base = serve(|request| {
        if request.starts_with("PUT /api/v3/repos/alice/demo/pulls/2/merge") {
            json_response(
                r#"{"sha":"abc123","merged":true,"message":"Pull Request merged"}"#,
                "",
            )
        } else if request.starts_with("GET /api/v3/repos/alice/demo/pulls/2") {
            json_response(
                r#"{"number":2,"title":"Feature","state":"closed","merged":true,"merged_at":"2026-01-03T00:00:00Z","head":{"ref":"feature"},"base":{"ref":"main"},"user":{"login":"alice"},"labels":[],"html_url":"https://github.com/alice/demo/pull/2"}"#,
                "",
            )
        } else {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_string()
        }
    })
    .await;
    let account = local_account(ForgeKind::GITHUB, &base, "gh-merge");
    let adapter = jigit::forge::github::GithubAdapter::new();
    let http = reqwest::Client::new();

    let pull = adapter
        .merge_pull_request(
            &http,
            &account,
            "token",
            "alice/demo",
            2,
            MergeMethod::Squash,
        )
        .await
        .unwrap();
    assert_eq!(pull.state, ItemState::Merged);
    assert_eq!(pull.number, 2);
}

#[tokio::test]
async fn forgejo_merges_pull_request_and_refreshes_state() {
    let base = serve(|request| {
        if request.starts_with("POST /api/v1/repos/alice/demo/pulls/2/merge") {
            json_response("{}", "")
        } else if request.starts_with("GET /api/v1/repos/alice/demo/pulls/2") {
            json_response(
                r#"{"number":2,"title":"Feature","state":"closed","merged":true,"head":{"ref":"feature"},"base":{"ref":"main"},"user":{"login":"alice"},"labels":[],"html_url":"https://codeberg.org/alice/demo/pulls/2"}"#,
                "",
            )
        } else {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_string()
        }
    })
    .await;
    let account = local_account(ForgeKind::CODEBERG, &base, "cb-merge");
    let adapter = jigit::forge::codeberg::CodebergAdapter::new();
    let http = reqwest::Client::new();

    let pull = adapter
        .merge_pull_request(
            &http,
            &account,
            "token",
            "alice/demo",
            2,
            MergeMethod::Rebase,
        )
        .await
        .unwrap();
    assert_eq!(pull.state, ItemState::Merged);
}

#[tokio::test]
async fn github_marks_all_notifications_read_in_one_request() {
    let calls = Arc::new(Mutex::new(Vec::<String>::new()));
    let calls_for_handler = Arc::clone(&calls);
    let base = serve(move |request| {
        calls_for_handler.lock().unwrap().push(request);
        "HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\n\r\n".to_string()
    })
    .await;
    let account = local_account(ForgeKind::GITHUB, &base, "gh-bulk");
    let adapter = jigit::forge::github::GithubAdapter::new();
    let http = reqwest::Client::new();

    adapter
        .mark_all_notifications_read(&http, &account, "token")
        .await
        .unwrap();
    let calls = calls.lock().unwrap();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].starts_with("PUT /api/v3/notifications"));
}

#[tokio::test]
async fn forgejo_marks_only_unread_notifications() {
    let patches = Arc::new(AtomicU32::new(0));
    let patches_for_handler = Arc::clone(&patches);
    let base = serve(move |request| {
        if request.starts_with("GET /api/v1/notifications") {
            json_response(
                r#"[{"id":1,"unread":true,"updated_at":null,"subject":null,"repository":null},{"id":2,"unread":false,"updated_at":null,"subject":null,"repository":null}]"#,
                "",
            )
        } else if request.starts_with("PATCH /api/v1/notifications/threads/1") {
            patches_for_handler.fetch_add(1, Ordering::SeqCst);
            "HTTP/1.1 204 No Content\r\nContent-Length: 0\r\n\r\n".to_string()
        } else {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_string()
        }
    })
    .await;
    let account = local_account(ForgeKind::CODEBERG, &base, "cb-bulk");
    let adapter = jigit::forge::codeberg::CodebergAdapter::new();
    let http = reqwest::Client::new();

    adapter
        .mark_all_notifications_read(&http, &account, "token")
        .await
        .unwrap();
    assert_eq!(patches.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn github_lists_and_sets_assignees_and_milestones() {
    let base = serve(|request| {
        if request.starts_with("GET /api/v3/repos/alice/demo/assignees") {
            json_response(r#"[{"login":"alice"},{"login":"bob"}]"#, "")
        } else if request.starts_with("GET /api/v3/repos/alice/demo/milestones") {
            json_response(r#"[{"number":3,"title":"v1.0"}]"#, "")
        } else if request.starts_with("PATCH /api/v3/repos/alice/demo/issues/1") {
            json_response("{}", "")
        } else {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_string()
        }
    })
    .await;
    let account = local_account(ForgeKind::GITHUB, &base, "gh-meta");
    let adapter = jigit::forge::github::GithubAdapter::new();
    let http = reqwest::Client::new();

    let assignees = adapter
        .list_assignees(&http, &account, "token", "alice/demo")
        .await
        .unwrap();
    assert_eq!(assignees, vec!["alice".to_string(), "bob".to_string()]);
    let milestones = adapter
        .list_milestones(&http, &account, "token", "alice/demo")
        .await
        .unwrap();
    assert_eq!(
        milestones,
        vec![Milestone {
            id: "3".into(),
            title: "v1.0".into()
        }]
    );

    adapter
        .set_assignees(
            &http,
            &account,
            "token",
            "alice/demo",
            1,
            &["alice".to_string()],
        )
        .await
        .unwrap();
    adapter
        .set_milestone(
            &http,
            &account,
            "token",
            "alice/demo",
            1,
            Some(&milestones[0]),
        )
        .await
        .unwrap();
    adapter
        .set_milestone(&http, &account, "token", "alice/demo", 1, None)
        .await
        .unwrap();
}

#[tokio::test]
async fn forgejo_lists_and_sets_assignees_and_milestones() {
    let base = serve(|request| {
        if request.starts_with("GET /api/v1/repos/alice/demo/assignees") {
            json_response(r#"[{"login":"alice"}]"#, "")
        } else if request.starts_with("GET /api/v1/repos/alice/demo/milestones") {
            json_response(r#"[{"id":7,"title":"v2"}]"#, "")
        } else if request.starts_with("PATCH /api/v1/repos/alice/demo/issues/1") {
            json_response("{}", "")
        } else {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_string()
        }
    })
    .await;
    let account = local_account(ForgeKind::CODEBERG, &base, "cb-meta");
    let adapter = jigit::forge::codeberg::CodebergAdapter::new();
    let http = reqwest::Client::new();

    let assignees = adapter
        .list_assignees(&http, &account, "token", "alice/demo")
        .await
        .unwrap();
    assert_eq!(assignees, vec!["alice".to_string()]);
    let milestones = adapter
        .list_milestones(&http, &account, "token", "alice/demo")
        .await
        .unwrap();
    assert_eq!(
        milestones,
        vec![Milestone {
            id: "7".into(),
            title: "v2".into()
        }]
    );

    adapter
        .set_assignees(
            &http,
            &account,
            "token",
            "alice/demo",
            1,
            &["alice".to_string()],
        )
        .await
        .unwrap();
    adapter
        .set_milestone(
            &http,
            &account,
            "token",
            "alice/demo",
            1,
            Some(&milestones[0]),
        )
        .await
        .unwrap();
    adapter
        .set_milestone(&http, &account, "token", "alice/demo", 1, None)
        .await
        .unwrap();
}

#[tokio::test]
async fn github_lists_and_submits_reviews_with_inline_comments() {
    let base = serve(|request| {
        if request.starts_with("GET /api/v3/repos/alice/demo/pulls/2/reviews") {
            json_response(
                r#"[{"id":1,"user":{"login":"bob"},"state":"APPROVED","body":"Looks good","submitted_at":"2026-01-02T00:00:00Z"}]"#,
                "",
            )
        } else if request.starts_with("POST /api/v3/repos/alice/demo/pulls/2/reviews") {
            assert!(request.contains(r#""event":"COMMENT""#));
            assert!(request.contains(r#""path":"src/main.rs""#));
            assert!(request.contains(r#""line":42"#));
            assert!(request.contains(r#""side":"RIGHT""#));
            assert!(request.contains(r#""body":"Please rename""#));
            json_response(r#"{"id":2,"user":{"login":"alice"},"state":"COMMENTED"}"#, "")
        } else {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_string()
        }
    })
    .await;
    let account = local_account(ForgeKind::GITHUB, &base, "gh-reviews");
    let adapter = jigit::forge::github::GithubAdapter::new();
    let http = reqwest::Client::new();

    let reviews = adapter
        .list_reviews(&http, &account, "token", "alice/demo", 2)
        .await
        .unwrap();
    assert_eq!(reviews.len(), 1);
    assert_eq!(reviews[0].author, "bob");
    assert_eq!(reviews[0].state, "APPROVED");
    assert_eq!(reviews[0].body.as_deref(), Some("Looks good"));

    adapter
        .submit_review(
            &http,
            &account,
            "token",
            "alice/demo",
            2,
            ReviewEvent::Comment,
            "Summary",
            &[ReviewCommentInput {
                path: "src/main.rs".into(),
                line: 42,
                body: "Please rename".into(),
            }],
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn forgejo_lists_and_submits_reviews_with_inline_comments() {
    let base = serve(|request| {
        if request.starts_with("GET /api/v1/repos/alice/demo/pulls/2/reviews") {
            json_response(
                r#"[{"id":5,"reviewer":{"login":"bob"},"state":"REQUEST_CHANGES","body":"Needs work","submitted_at":"2026-01-02T00:00:00Z"}]"#,
                "",
            )
        } else if request.starts_with("POST /api/v1/repos/alice/demo/pulls/2/reviews") {
            assert!(request.contains(r#""event":"APPROVED""#));
            assert!(request.contains(r#""path":"src/lib.rs""#));
            assert!(request.contains(r#""new_position":7"#));
            json_response(r#"{"id":6,"state":"APPROVED"}"#, "")
        } else {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_string()
        }
    })
    .await;
    let account = local_account(ForgeKind::CODEBERG, &base, "cb-reviews");
    let adapter = jigit::forge::codeberg::CodebergAdapter::new();
    let http = reqwest::Client::new();

    let reviews = adapter
        .list_reviews(&http, &account, "token", "alice/demo", 2)
        .await
        .unwrap();
    assert_eq!(reviews.len(), 1);
    assert_eq!(reviews[0].author, "bob");
    assert_eq!(reviews[0].state, "REQUEST_CHANGES");
    assert_eq!(reviews[0].body.as_deref(), Some("Needs work"));

    adapter
        .submit_review(
            &http,
            &account,
            "token",
            "alice/demo",
            2,
            ReviewEvent::Approve,
            "",
            &[ReviewCommentInput {
                path: "src/lib.rs".into(),
                line: 7,
                body: "Nice".into(),
            }],
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn github_issues_tolerate_null_labels_and_assignees() {
    let base = serve(|request| {
        if request.starts_with("GET /api/v3/repos/alice/demo/issues") {
            json_response(
                r#"[{"number":1,"title":"Null lists","state":"open","user":{"login":"alice"},
                     "labels":null,"assignees":null,"milestone":null,
                     "html_url":"https://github.com/alice/demo/issues/1"}]"#,
                "",
            )
        } else {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_string()
        }
    })
    .await;
    let account = local_account(ForgeKind::GITHUB, &base, "gh-null-lists");
    let adapter = jigit::forge::github::GithubAdapter::new();
    let http = reqwest::Client::new();

    let issues = adapter
        .list_issues(&http, &account, "token", "alice/demo")
        .await
        .unwrap();
    assert_eq!(issues.len(), 1);
    assert!(issues[0].labels.is_empty());
    assert!(issues[0].assignees.is_empty());
    assert!(issues[0].milestone.is_none());
}

#[tokio::test]
async fn forgejo_issues_tolerate_null_labels_and_assignees() {
    let base = serve(|request| {
        if request.starts_with("GET /api/v1/repos/alice/demo/issues") {
            json_response(
                r#"[{"number":1,"title":"Null lists","state":"open","user":{"login":"alice"},
                     "labels":null,"assignees":null,"milestone":null,
                     "html_url":"https://codeberg.org/alice/demo/issues/1"}]"#,
                "",
            )
        } else {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_string()
        }
    })
    .await;
    let account = local_account(ForgeKind::CODEBERG, &base, "cb-null-lists");
    let adapter = jigit::forge::codeberg::CodebergAdapter::new();
    let http = reqwest::Client::new();

    let issues = adapter
        .list_issues(&http, &account, "token", "alice/demo")
        .await
        .unwrap();
    assert_eq!(issues.len(), 1);
    assert!(issues[0].labels.is_empty());
    assert!(issues[0].assignees.is_empty());
    assert!(issues[0].milestone.is_none());
}

#[tokio::test]
async fn github_user_overview_and_activity() {
    let base = serve(|request| {
        if request.starts_with("GET /api/v3/users/alice/events/public") {
            json_response(
                r#"[{"created_at":"2026-01-01T10:00:00Z"},{"created_at":"2026-01-01T12:00:00Z"},{"created_at":"2026-01-02T09:00:00Z"}]"#,
                "",
            )
        } else if request.starts_with("GET /api/v3/users/alice") {
            json_response(
                r#"{"login":"alice","name":"Alice","bio":"Builder","avatar_url":null,"html_url":"https://github.com/alice","public_repos":12,"followers":5,"following":3,"created_at":"2020-05-01T00:00:00Z"}"#,
                "",
            )
        } else {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_string()
        }
    })
    .await;
    let account = local_account(ForgeKind::GITHUB, &base, "gh-user");
    let adapter = jigit::forge::github::GithubAdapter::new();
    let http = reqwest::Client::new();

    let overview = adapter
        .user_overview(&http, &account, "token", "alice")
        .await
        .unwrap();
    assert_eq!(overview.profile.login, "alice");
    assert_eq!(overview.profile.name.as_deref(), Some("Alice"));
    assert_eq!(overview.profile.bio.as_deref(), Some("Builder"));
    assert_eq!(overview.profile.public_repos, 12);
    assert_eq!(overview.profile.followers, 5);
    let day1 = chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
    let day2 = chrono::NaiveDate::from_ymd_opt(2026, 1, 2).unwrap();
    assert_eq!(overview.activity.len(), 2);
    assert_eq!(
        (overview.activity[0].date, overview.activity[0].count),
        (day1, 2)
    );
    assert_eq!(
        (overview.activity[1].date, overview.activity[1].count),
        (day2, 1)
    );
}

#[tokio::test]
async fn forgejo_user_overview_and_heatmap() {
    let t1 = chrono::NaiveDate::from_ymd_opt(2026, 1, 1)
        .unwrap()
        .and_hms_opt(10, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp();
    let t2 = chrono::NaiveDate::from_ymd_opt(2026, 1, 2)
        .unwrap()
        .and_hms_opt(8, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp();
    let heatmap = format!(
        r#"[{{"timestamp":{t1},"contributions":2}},{{"timestamp":{},"contributions":1}},{{"timestamp":{t2},"contributions":4}}]"#,
        t1 + 3600
    );
    let base = serve(move |request| {
        if request.starts_with("GET /api/v1/users/alice/repos") {
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nX-Total-Count: 7\r\nContent-Length: 2\r\n\r\n[]"
                .to_string()
        } else if request.starts_with("GET /api/v1/users/alice/heatmap") {
            json_response(&heatmap, "")
        } else if request.starts_with("GET /api/v1/users/alice") {
            json_response(
                r#"{"login":"alice","full_name":"Alice","description":"Builder","avatar_url":null,"html_url":"https://codeberg.org/alice","followers_count":4,"following_count":2,"created":"2020-05-01T00:00:00Z"}"#,
                "",
            )
        } else {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_string()
        }
    })
    .await;
    let account = local_account(ForgeKind::CODEBERG, &base, "cb-user");
    let adapter = jigit::forge::codeberg::CodebergAdapter::new();
    let http = reqwest::Client::new();

    let overview = adapter
        .user_overview(&http, &account, "token", "alice")
        .await
        .unwrap();
    assert_eq!(overview.profile.login, "alice");
    assert_eq!(overview.profile.bio.as_deref(), Some("Builder"));
    assert_eq!(overview.profile.public_repos, 7);
    assert_eq!(overview.profile.followers, 4);
    let day1 = chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
    let day2 = chrono::NaiveDate::from_ymd_opt(2026, 1, 2).unwrap();
    assert_eq!(overview.activity.len(), 2);
    assert_eq!(
        (overview.activity[0].date, overview.activity[0].count),
        (day1, 3)
    );
    assert_eq!(
        (overview.activity[1].date, overview.activity[1].count),
        (day2, 4)
    );
}

#[tokio::test]
async fn github_searches_public_repositories() {
    let base = serve(|request| {
        if request.starts_with("GET /api/v3/search/repositories") {
            assert!(request.contains("q=project"));
            json_response(
                r#"{"total_count":1,"incomplete_results":false,"items":[{"full_name":"other/project","description":"Found repo","private":false,"fork":true,"parent":{"full_name":"upstream/project","html_url":"https://github.com/upstream/project"},"default_branch":"main","language":"Rust","stargazers_count":42,"forks_count":3,"open_issues_count":1,"html_url":"https://github.com/other/project"}]}"#,
                "",
            )
        } else {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_string()
        }
    })
    .await;
    let account = local_account(ForgeKind::GITHUB, &base, "gh-search");
    let adapter = jigit::forge::github::GithubAdapter::new();
    let http = reqwest::Client::new();

    let repos = adapter
        .search_repositories(&http, &account, "token", "project", 10)
        .await
        .unwrap();
    assert_eq!(repos.len(), 1);
    assert_eq!(repos[0].full_name, "other/project");
    assert_eq!(repos[0].description.as_deref(), Some("Found repo"));
    assert_eq!(repos[0].stars, 42);
    assert_eq!(repos[0].account_id, "gh-search");
    let upstream = repos[0].upstream.as_ref().unwrap();
    assert_eq!(upstream.full_name, "upstream/project");
    assert_eq!(upstream.html_url, "https://github.com/upstream/project");
}

#[tokio::test]
async fn forgejo_searches_public_repositories() {
    let base = serve(|request| {
        if request.starts_with("GET /api/v1/repos/search") {
            assert!(request.contains("q=project"));
            json_response(
                r#"{"ok":true,"data":[{"full_name":"other/project","description":"Found repo","private":false,"fork":true,"parent":{"full_name":"upstream/project","html_url":"https://codeberg.org/upstream/project"},"default_branch":"main","language":"Rust","stars_count":17,"forks_count":2,"open_issues_count":4,"html_url":"https://codeberg.org/other/project"}]}"#,
                "",
            )
        } else {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_string()
        }
    })
    .await;
    let account = local_account(ForgeKind::CODEBERG, &base, "cb-search");
    let adapter = jigit::forge::codeberg::CodebergAdapter::new();
    let http = reqwest::Client::new();

    let repos = adapter
        .search_repositories(&http, &account, "token", "project", 10)
        .await
        .unwrap();
    assert_eq!(repos.len(), 1);
    assert_eq!(repos[0].full_name, "other/project");
    assert_eq!(repos[0].stars, 17);
    assert_eq!(repos[0].open_issues, 4);
    assert_eq!(
        repos[0].upstream.as_ref().unwrap().full_name,
        "upstream/project"
    );
}

#[tokio::test]
async fn github_repo_overview_loads_code_page_data() {
    let base = serve(|request| {
        if request.starts_with("GET /api/v3/repos/alice/demo/branches") {
            json_response(r#"[{"name":"main"},{"name":"dev"}]"#, "")
        } else if request.starts_with("GET /api/v3/repos/alice/demo/contents/src") {
            json_response(
                r#"[{"name":"lib.rs","path":"src/lib.rs","type":"file","size":10,"html_url":"https://github.com/alice/demo/blob/main/src/lib.rs"}]"#,
                "",
            )
        } else if request.starts_with("GET /api/v3/repos/alice/demo/contents") {
            json_response(
                r#"[{"name":"src","path":"src","type":"dir","html_url":"https://github.com/alice/demo/tree/main/src"},{"name":"README.md","path":"README.md","type":"file","size":42,"html_url":"https://github.com/alice/demo/blob/main/README.md"}]"#,
                "",
            )
        } else if request.starts_with("GET /api/v3/repos/alice/demo/commits") {
            json_response(
                r#"[{"sha":"abcdef1234567890","html_url":"https://github.com/alice/demo/commit/abcdef","author":{"avatar_url":"https://avatars.githubusercontent.com/u/1?v=4"},"commit":{"message":"Initial commit\n\nDetails","author":{"name":"Alice","date":"2026-01-01T00:00:00Z"}}}]"#,
                "",
            )
        } else if request.starts_with("GET /api/v3/repos/alice/demo/readme") {
            json_response(
                r#"{"path":"README.md","content":"IyBIZWxsbw==","encoding":"base64","html_url":"https://github.com/alice/demo#readme"}"#,
                "",
            )
        } else if request.starts_with("GET /api/v3/repos/alice/demo/releases") {
            json_response(
                r#"[{"tag_name":"v1.0","name":"Version 1","body":"Notes","published_at":"2026-01-02T00:00:00Z","html_url":"https://github.com/alice/demo/releases/v1.0","prerelease":false,"assets":[{"name":"app.tar.gz","size":123,"browser_download_url":"https://github.com/alice/demo/releases/download/v1.0/app.tar.gz","download_count":5}],"zipball_url":"https://api.github.com/repos/alice/demo/zipball/v1.0","tarball_url":"https://api.github.com/repos/alice/demo/tarball/v1.0"}]"#,
                "",
            )
        } else if request.starts_with("GET /api/v3/repos/alice/demo ") {
            json_response(
                r#"{"full_name":"alice/demo","fork":true,"default_branch":"main","parent":{"full_name":"upstream/demo","html_url":"https://github.com/upstream/demo"}}"#,
                "",
            )
        } else {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_string()
        }
    })
    .await;
    let account = local_account(ForgeKind::GITHUB, &base, "gh-code");
    let adapter = jigit::forge::github::GithubAdapter::new();
    let http = reqwest::Client::new();

    let overview = adapter
        .repo_overview(&http, &account, "token", "alice/demo", "main", "")
        .await
        .unwrap();
    assert_eq!(overview.branch, "main");
    assert_eq!(
        overview.branches,
        vec!["main".to_string(), "dev".to_string()]
    );
    assert_eq!(overview.entries.len(), 2);
    assert!(overview.entries[0].is_dir);
    assert_eq!(overview.readme.as_ref().unwrap().content, "# Hello");
    assert_eq!(overview.commits[0].message, "Initial commit");
    assert_eq!(overview.commits[0].author, "Alice");
    assert_eq!(
        overview.commits[0].avatar_url.as_deref(),
        Some("https://avatars.githubusercontent.com/u/1?v=4")
    );
    assert!(overview.entries[0].last_commit.is_none());
    let commits = adapter
        .repo_entry_commits(
            &http,
            &account,
            "token",
            "alice/demo",
            "main",
            &["src".into()],
        )
        .await
        .unwrap();
    let entry_commit = commits[0].1.as_ref().expect("GitHub entry last commit");
    assert_eq!(entry_commit.sha, "abcdef1234567890");
    assert_eq!(entry_commit.message, "Initial commit");
    let releases = adapter
        .repo_releases(&http, &account, "token", "alice/demo")
        .await
        .unwrap();
    assert!(overview.releases.is_empty());
    assert_eq!(releases[0].tag, "v1.0");
    assert_eq!(releases[0].name, "Version 1");
    assert_eq!(releases[0].assets[0].name, "app.tar.gz");
    assert_eq!(releases[0].assets[0].size, 123);
    assert_eq!(releases[0].assets[0].download_count, Some(5));
    assert!(releases[0].source_zip.is_some());
    assert!(releases[0].source_tar.is_some());
    let upstream = overview.upstream.as_ref().expect("GitHub fork upstream");
    assert_eq!(upstream.full_name, "upstream/demo");
    assert_eq!(upstream.html_url, "https://github.com/upstream/demo");

    let sub = adapter
        .repo_overview(&http, &account, "token", "alice/demo", "main", "src")
        .await
        .unwrap();
    assert_eq!(sub.entries.len(), 1);
    assert_eq!(sub.entries[0].path, "src/lib.rs");
    assert!(sub.readme.is_none());
}

#[tokio::test]
async fn forgejo_repo_overview_loads_code_page_data() {
    let base = serve(|request| {
        if request.starts_with("GET /api/v1/repos/alice/demo/branches") {
            json_response(r#"[{"name":"main"}]"#, "")
        } else if request.starts_with("GET /api/v1/repos/alice/demo/contents/README.md") {
            json_response(
                r#"{"name":"README.md","path":"README.md","type":"file","size":6,"encoding":"base64","content":"IyBIZWxsbw==","html_url":"https://codeberg.org/alice/demo/src/branch/main/README.md"}"#,
                "",
            )
        } else if request.starts_with("GET /api/v1/repos/alice/demo/contents") {
            json_response(
                r#"[{"name":"src","path":"src","type":"dir","html_url":"https://codeberg.org/alice/demo/src/branch/main/src"},{"name":"README.md","path":"README.md","type":"file","size":42,"html_url":"https://codeberg.org/alice/demo/src/branch/main/README.md"}]"#,
                "",
            )
        } else if request.starts_with("GET /api/v1/repos/alice/demo/commits") {
            json_response(
                r#"[{"sha":"abcdef1234567890","html_url":"https://codeberg.org/alice/demo/commit/abcdef","author":{"avatar_url":"https://codeberg.org/avatars/1"},"commit":{"message":"Initial commit","author":{"name":"Alice","date":"2026-01-01T00:00:00Z"}}}]"#,
                "",
            )
        } else if request.starts_with("GET /api/v1/repos/alice/demo/readme") {
            json_response(
                r#"{"path":"README.md","content":"IyBIZWxsbw==","encoding":"base64","html_url":"https://codeberg.org/alice/demo/src/branch/main/README.md"}"#,
                "",
            )
        } else if request.starts_with("GET /api/v1/repos/alice/demo/releases") {
            json_response(
                r#"[{"tag_name":"v2.0","name":null,"body":"Notes","published_at":"2026-01-02T00:00:00Z","html_url":"https://codeberg.org/alice/demo/releases/tag/v2.0","prerelease":true,"assets":[{"name":"app.zip","size":456,"browser_download_url":"https://codeberg.org/alice/demo/releases/download/v2.0/app.zip","download_count":3}],"zipball_url":"https://codeberg.org/alice/demo/archive/v2.0.zip","tarball_url":"https://codeberg.org/alice/demo/archive/v2.0.tar.gz"}]"#,
                "",
            )
        } else if request.starts_with("GET /api/v1/repos/alice/demo ") {
            json_response(
                r#"{"full_name":"alice/demo","fork":true,"default_branch":"main","parent":{"full_name":"upstream/demo","html_url":"https://codeberg.org/upstream/demo"}}"#,
                "",
            )
        } else {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_string()
        }
    })
    .await;
    let account = local_account(ForgeKind::CODEBERG, &base, "cb-code");
    let adapter = jigit::forge::codeberg::CodebergAdapter::new();
    let http = reqwest::Client::new();

    let overview = adapter
        .repo_overview(&http, &account, "token", "alice/demo", "main", "")
        .await
        .unwrap();
    assert_eq!(overview.branch, "main");
    assert_eq!(overview.entries.len(), 2);
    assert!(overview.entries[0].is_dir);
    assert_eq!(overview.readme.as_ref().unwrap().content, "# Hello");
    assert_eq!(overview.commits[0].author, "Alice");
    assert_eq!(
        overview.commits[0].avatar_url.as_deref(),
        Some("https://codeberg.org/avatars/1")
    );
    assert!(overview.entries[0].last_commit.is_none());
    let commits = adapter
        .repo_entry_commits(
            &http,
            &account,
            "token",
            "alice/demo",
            "main",
            &["src".into()],
        )
        .await
        .unwrap();
    let entry_commit = commits[0].1.as_ref().expect("Forgejo entry last commit");
    assert_eq!(entry_commit.sha, "abcdef1234567890");
    assert_eq!(entry_commit.message, "Initial commit");
    let releases = adapter
        .repo_releases(&http, &account, "token", "alice/demo")
        .await
        .unwrap();
    assert!(overview.releases.is_empty());
    assert_eq!(releases[0].tag, "v2.0");
    assert_eq!(releases[0].name, "v2.0");
    assert!(releases[0].prerelease);
    assert_eq!(releases[0].assets[0].name, "app.zip");
    assert_eq!(releases[0].assets[0].size, 456);
    assert!(releases[0].source_zip.is_some());
    let upstream = overview.upstream.as_ref().expect("Forgejo fork upstream");
    assert_eq!(upstream.full_name, "upstream/demo");
    assert_eq!(upstream.html_url, "https://codeberg.org/upstream/demo");
}

#[tokio::test]
async fn github_repo_file_loads_text_and_marks_binary() {
    let base = serve(|request| {
        if request.starts_with("GET /api/v3/repos/alice/demo/contents/src/lib.rs") {
            assert!(request.contains("ref=main"));
            json_response(
                r#"{"name":"lib.rs","path":"src/lib.rs","type":"file","size":12,"encoding":"base64","content":"Zm4gbWFpbigpIHt9Cg==","html_url":"https://github.com/alice/demo/blob/main/src/lib.rs"}"#,
                "",
            )
        } else if request.starts_with("GET /api/v3/repos/alice/demo/contents/logo.png") {
            json_response(
                r#"{"name":"logo.png","path":"logo.png","type":"file","size":3,"encoding":"base64","content":"iVBORw==","html_url":"https://github.com/alice/demo/blob/main/logo.png"}"#,
                "",
            )
        } else if request.starts_with("GET /api/v3/repos/alice/demo/contents/big.txt") {
            json_response(
                r#"{"name":"big.txt","path":"big.txt","type":"file","size":2000000,"encoding":"none","content":"","html_url":"https://github.com/alice/demo/blob/main/big.txt"}"#,
                "",
            )
        } else {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_string()
        }
    })
    .await;
    let account = local_account(ForgeKind::GITHUB, &base, "gh-file");
    let adapter = jigit::forge::github::GithubAdapter::new();
    let http = reqwest::Client::new();

    let file = adapter
        .repo_file(&http, &account, "token", "alice/demo", "main", "src/lib.rs")
        .await
        .unwrap();
    assert_eq!(file.path, "src/lib.rs");
    assert_eq!(file.content.as_deref(), Some("fn main() {}\n"));
    assert_eq!(file.size, Some(12));

    // Invalid UTF-8 bytes and omitted oversized content both stay unreadable.
    let binary = adapter
        .repo_file(&http, &account, "token", "alice/demo", "main", "logo.png")
        .await
        .unwrap();
    assert!(binary.content.is_none());
    let big = adapter
        .repo_file(&http, &account, "token", "alice/demo", "main", "big.txt")
        .await
        .unwrap();
    assert!(big.content.is_none());
}

#[tokio::test]
async fn forgejo_repo_file_loads_text_and_marks_binary() {
    let base = serve(|request| {
        if request.starts_with("GET /api/v1/repos/alice/demo/contents/src/lib.rs") {
            assert!(request.contains("ref=main"));
            json_response(
                r#"{"name":"lib.rs","path":"src/lib.rs","type":"file","size":12,"encoding":"base64","content":"Zm4gbWFpbigpIHt9Cg==","html_url":"https://codeberg.org/alice/demo/src/branch/main/src/lib.rs"}"#,
                "",
            )
        } else if request.starts_with("GET /api/v1/repos/alice/demo/contents/logo.png") {
            json_response(
                r#"{"name":"logo.png","path":"logo.png","type":"file","size":3,"encoding":"base64","content":"iVBORw==","html_url":"https://codeberg.org/alice/demo/src/branch/main/logo.png"}"#,
                "",
            )
        } else {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_string()
        }
    })
    .await;
    let account = local_account(ForgeKind::CODEBERG, &base, "cb-file");
    let adapter = jigit::forge::codeberg::CodebergAdapter::new();
    let http = reqwest::Client::new();

    let file = adapter
        .repo_file(&http, &account, "token", "alice/demo", "main", "src/lib.rs")
        .await
        .unwrap();
    assert_eq!(file.path, "src/lib.rs");
    assert_eq!(file.content.as_deref(), Some("fn main() {}\n"));
    assert_eq!(file.size, Some(12));

    let binary = adapter
        .repo_file(&http, &account, "token", "alice/demo", "main", "logo.png")
        .await
        .unwrap();
    assert!(binary.content.is_none());
}

#[tokio::test]
async fn github_commit_detail_history_and_languages() {
    let base = serve(|request| {
        if request.starts_with("GET /api/v3/repos/alice/demo/commits/deadbeef") {
            json_response(
                r#"{"sha":"deadbeef","html_url":"https://github.com/alice/demo/commit/deadbeef","author":{"avatar_url":"https://avatars.githubusercontent.com/u/1?v=4"},"commit":{"message":"Fix thing\n\nDetails","author":{"name":"Alice","date":"2026-01-01T00:00:00Z"}},"stats":{"additions":5,"deletions":2},"files":[{"filename":"src/lib.rs","status":"modified","additions":5,"deletions":2,"patch":"@@ -1,2 +1,3 @@\n-old\n+new\n+more"},{"filename":"logo.png","status":"added","additions":0,"deletions":0}]}"#,
                "",
            )
        } else if request.starts_with("GET /api/v3/repos/alice/demo/commits?") {
            let page = query_param(&request, "page").unwrap_or_else(|| "1".into());
            let per_page = query_param(&request, "per_page").unwrap_or_default();
            assert_eq!(query_param(&request, "sha").as_deref(), Some("main"));
            assert_eq!(per_page, "50");
            if page == "2" {
                json_response("[]", "")
            } else {
                json_response(
                    r#"[{"sha":"deadbeef","html_url":"https://github.com/alice/demo/commit/deadbeef","author":{"avatar_url":"https://avatars.githubusercontent.com/u/1?v=4"},"commit":{"message":"Fix thing","author":{"name":"Alice","date":"2026-01-01T00:00:00Z"}}}]"#,
                    "",
                )
            }
        } else if request.starts_with("GET /api/v3/repos/alice/demo/languages") {
            json_response(r#"{"Rust":120,"Markdown":30}"#, "")
        } else {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_string()
        }
    })
    .await;
    let account = local_account(ForgeKind::GITHUB, &base, "gh-commit");
    let adapter = jigit::forge::github::GithubAdapter::new();
    let http = reqwest::Client::new();

    let detail = adapter
        .repo_commit(&http, &account, "token", "alice/demo", "deadbeef")
        .await
        .unwrap();
    assert_eq!(detail.sha, "deadbeef");
    assert_eq!(detail.message, "Fix thing\n\nDetails");
    assert_eq!(detail.author, "Alice");
    assert_eq!(
        detail.avatar_url.as_deref(),
        Some("https://avatars.githubusercontent.com/u/1?v=4")
    );
    assert_eq!((detail.additions, detail.deletions), (5, 2));
    assert_eq!(detail.files.len(), 2);
    assert_eq!(detail.files[0].status, "modified");
    assert!(detail.files[0].patch.as_deref().unwrap().starts_with("@@"));
    assert!(detail.files[1].patch.is_none());

    let commits = adapter
        .repo_commits(&http, &account, "token", "alice/demo", "main", 1, 50)
        .await
        .unwrap();
    assert_eq!(commits.len(), 1);
    assert_eq!(commits[0].sha, "deadbeef");
    assert_eq!(
        commits[0].avatar_url.as_deref(),
        Some("https://avatars.githubusercontent.com/u/1?v=4")
    );
    let next = adapter
        .repo_commits(&http, &account, "token", "alice/demo", "main", 2, 50)
        .await
        .unwrap();
    assert!(next.is_empty());

    let languages = adapter
        .repo_languages(&http, &account, "token", "alice/demo")
        .await
        .unwrap();
    assert_eq!(languages[0].name, "Rust");
    assert_eq!(languages[0].bytes, 120);
    assert_eq!(languages[1].name, "Markdown");
    assert_eq!(languages[1].bytes, 30);
}

#[tokio::test]
async fn forgejo_commit_detail_parses_diff_history_and_languages() {
    const DIFF: &str = "diff --git a/src/lib.rs b/src/lib.rs\nindex 111..222 100644\n--- a/src/lib.rs\n+++ b/src/lib.rs\n@@ -1,2 +1,2 @@\n-old line\n+new line\n+added line\ndiff --git a/new.txt b/new.txt\nnew file mode 100644\n--- /dev/null\n+++ b/new.txt\n@@ -0,0 +1,2 @@\n+hello\n+world\ndiff --git a/logo.png b/logo.png\nnew file mode 100644\nindex 000..333\nBinary files /dev/null and b/logo.png differ\n";
    let base = serve(move |request| {
        if request.starts_with("GET /api/v1/repos/alice/demo/git/commits/deadbeef.diff") {
            format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\n\r\n{DIFF}",
                DIFF.len()
            )
        } else if request.starts_with("GET /api/v1/repos/alice/demo/git/commits/deadbeef") {
            json_response(
                r#"{"sha":"deadbeef","html_url":"https://codeberg.org/alice/demo/commit/deadbeef","author":{"avatar_url":"https://codeberg.org/avatars/1"},"created":"2026-01-02T00:00:00Z","commit":{"message":"Fix thing\n\nDetails","author":{"name":"Alice","date":"2026-01-01T00:00:00Z"}},"stats":{"additions":5,"deletions":2},"files":[{"filename":"src/lib.rs","status":"modified"},{"filename":"new.txt","status":"added"},{"filename":"logo.png","status":"added"}]}"#,
                "",
            )
        } else if request.starts_with("GET /api/v1/repos/alice/demo/commits?") {
            let page = query_param(&request, "page").unwrap_or_else(|| "1".into());
            assert_eq!(query_param(&request, "sha").as_deref(), Some("main"));
            assert_eq!(query_param(&request, "limit").as_deref(), Some("50"));
            if page == "2" {
                json_response("[]", "")
            } else {
                json_response(
                    r#"[{"sha":"deadbeef","html_url":"https://codeberg.org/alice/demo/commit/deadbeef","author":{"avatar_url":"https://codeberg.org/avatars/1"},"commit":{"message":"Fix thing","author":{"name":"Alice","date":"2026-01-01T00:00:00Z"}}}]"#,
                    "",
                )
            }
        } else if request.starts_with("GET /api/v1/repos/alice/demo/languages") {
            json_response(r#"{"Rust":120,"Shell":30}"#, "")
        } else {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_string()
        }
    })
    .await;
    let account = local_account(ForgeKind::CODEBERG, &base, "cb-commit");
    let adapter = jigit::forge::codeberg::CodebergAdapter::new();
    let http = reqwest::Client::new();

    let detail = adapter
        .repo_commit(&http, &account, "token", "alice/demo", "deadbeef")
        .await
        .unwrap();
    assert_eq!(detail.sha, "deadbeef");
    assert_eq!(detail.author, "Alice");
    assert_eq!(
        detail.avatar_url.as_deref(),
        Some("https://codeberg.org/avatars/1")
    );
    assert_eq!((detail.additions, detail.deletions), (5, 2));
    assert_eq!(detail.files.len(), 3);
    let lib = &detail.files[0];
    assert_eq!(lib.path, "src/lib.rs");
    assert_eq!(lib.status, "modified");
    assert_eq!((lib.additions, lib.deletions), (2, 1));
    assert!(lib.patch.as_deref().unwrap().contains("+new line"));
    let new_file = &detail.files[1];
    assert_eq!(new_file.path, "new.txt");
    assert_eq!(new_file.status, "added");
    assert_eq!((new_file.additions, new_file.deletions), (2, 0));
    let binary = &detail.files[2];
    assert_eq!(binary.path, "logo.png");
    assert_eq!(binary.status, "added");
    assert!(binary.patch.is_none());

    let commits = adapter
        .repo_commits(&http, &account, "token", "alice/demo", "main", 1, 50)
        .await
        .unwrap();
    assert_eq!(commits.len(), 1);
    assert_eq!(commits[0].message, "Fix thing");
    assert!(
        adapter
            .repo_commits(&http, &account, "token", "alice/demo", "main", 2, 50)
            .await
            .unwrap()
            .is_empty()
    );

    let languages = adapter
        .repo_languages(&http, &account, "token", "alice/demo")
        .await
        .unwrap();
    assert_eq!(languages[0].name, "Rust");
    assert_eq!(languages[1].name, "Shell");
    assert_eq!(languages[1].bytes, 30);
}

#[tokio::test]
async fn github_and_forgejo_repo_details_load_standalone_repository() {
    let base = serve(|request| {
        if request.starts_with("GET /api/v3/repos/other/project") {
            json_response(
                r#"{"full_name":"other/project","description":"External repo","private":true,"fork":false,"default_branch":"main","language":"Rust","stargazers_count":9,"forks_count":2,"open_issues_count":1,"updated_at":"2026-01-01T00:00:00Z","pushed_at":"2026-01-02T00:00:00Z","html_url":"https://github.com/other/project"}"#,
                "",
            )
        } else if request.starts_with("GET /api/v1/repos/other/project") {
            json_response(
                r#"{"full_name":"other/project","description":"External repo","private":true,"fork":false,"default_branch":"main","language":"Rust","stars_count":9,"forks_count":2,"open_issues_count":1,"updated_at":"2026-01-01T00:00:00Z","html_url":"https://codeberg.org/other/project"}"#,
                "",
            )
        } else {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_string()
        }
    })
    .await;
    let http = reqwest::Client::new();
    let gh_account = local_account(ForgeKind::GITHUB, &base, "gh-details");
    let gh = jigit::forge::github::GithubAdapter::new();
    let repo = gh
        .repo_details(&http, &gh_account, "token", "other/project")
        .await
        .unwrap();
    assert_eq!(repo.full_name, "other/project");
    assert!(repo.private);
    assert_eq!(repo.stars, 9);
    assert_eq!(repo.account_id, "gh-details");
    assert_eq!(
        repo.updated_at,
        Some(
            "2026-01-02T00:00:00Z"
                .parse::<chrono::DateTime<chrono::Utc>>()
                .unwrap()
        )
    );

    let cb_account = local_account(ForgeKind::CODEBERG, &base, "cb-details");
    let cb = jigit::forge::codeberg::CodebergAdapter::new();
    let repo = cb
        .repo_details(&http, &cb_account, "token", "other/project")
        .await
        .unwrap();
    assert_eq!(repo.full_name, "other/project");
    assert!(repo.private);
    assert_eq!(repo.stars, 9);
    assert_eq!(repo.account_id, "cb-details");
}

#[tokio::test]
async fn github_and_forgejo_repo_commit_count() {
    let base = serve(|request| {
        if request.starts_with("GET /api/v3/repos/alice/demo/commits?") {
            assert!(request.contains("sha=main"));
            assert!(request.contains("per_page=1"));
            assert!(request.contains("page=1"));
            json_response(
                "[]",
                "Link: <https://api.github.com/repos/alice/demo/commits?per_page=1&page=2>; rel=\"next\", <https://api.github.com/repos/alice/demo/commits?per_page=1&page=681>; rel=\"last\"\r\n",
            )
        } else if request.starts_with("GET /api/v1/repos/alice/demo/commits?") {
            assert!(request.contains("sha=main"));
            assert!(request.contains("limit=1"));
            assert!(request.contains("page=1"));
            json_response("[]", "X-Total-Count: 77\r\n")
        } else {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_string()
        }
    })
    .await;
    let http = reqwest::Client::new();

    let gh_account = local_account(ForgeKind::GITHUB, &base, "gh-count");
    let gh = jigit::forge::github::GithubAdapter::new();
    assert_eq!(
        gh.repo_commit_count(&http, &gh_account, "token", "alice/demo", "main")
            .await
            .unwrap(),
        681
    );

    let cb_account = local_account(ForgeKind::CODEBERG, &base, "cb-count");
    let cb = jigit::forge::codeberg::CodebergAdapter::new();
    assert_eq!(
        cb.repo_commit_count(&http, &cb_account, "token", "alice/demo", "main")
            .await
            .unwrap(),
        77
    );
}

#[tokio::test]
async fn github_and_forgejo_owner_profiles_include_organizations_and_repos() {
    let base = serve(|request| {
        if request.starts_with("GET /api/v3/users/acme/repos") {
            json_response(
                r#"[{"full_name":"acme/relay","description":"Org repo","private":false,"fork":false,"default_branch":"main","language":"Rust","stargazers_count":7,"forks_count":1,"open_issues_count":2,"updated_at":"2026-01-01T00:00:00Z","pushed_at":"2026-01-02T00:00:00Z","html_url":"https://github.com/acme/relay"}]"#,
                "",
            )
        } else if request.starts_with("GET /api/v3/users/acme") {
            json_response(
                r#"{"login":"acme","name":"Acme Org","bio":"Org bio","avatar_url":"https://avatars.example/acme","html_url":"https://github.com/acme","public_repos":1,"followers":5,"following":0,"created_at":"2020-01-01T00:00:00Z","type":"Organization"}"#,
                "",
            )
        } else if request.starts_with("GET /api/v1/users/acme/repos") {
            json_response(
                r#"[{"full_name":"acme/relay","description":"Org repo","private":false,"fork":false,"default_branch":"main","language":"Rust","stars_count":7,"forks_count":1,"open_issues_count":2,"updated_at":"2026-01-01T00:00:00Z","html_url":"https://codeberg.org/acme/relay"}]"#,
                "",
            )
        } else if request.starts_with("GET /api/v1/orgs/acme") {
            json_response(r#"{"id":1,"name":"acme"}"#, "")
        } else if request.starts_with("GET /api/v1/users/acme") {
            json_response(
                r#"{"login":"acme","full_name":"Acme Org","description":"Org bio","avatar_url":"https://codeberg.org/avatars/acme","html_url":"https://codeberg.org/acme","followers_count":5,"following_count":0,"created":"2020-01-01T00:00:00Z"}"#,
                "",
            )
        } else {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_string()
        }
    })
    .await;
    let http = reqwest::Client::new();

    let gh_account = local_account(ForgeKind::GITHUB, &base, "gh-owner");
    let gh = jigit::forge::github::GithubAdapter::new();
    let owner = gh
        .owner_profile(&http, &gh_account, "token", "acme")
        .await
        .unwrap();
    assert!(owner.is_organization);
    assert_eq!(owner.profile.login, "acme");
    assert_eq!(owner.profile.name.as_deref(), Some("Acme Org"));
    assert_eq!(owner.repos.len(), 1);
    assert_eq!(owner.repos[0].full_name, "acme/relay");
    assert_eq!(owner.repos[0].account_id, "gh-owner");
    assert_eq!(owner.repos[0].stars, 7);

    let cb_account = local_account(ForgeKind::CODEBERG, &base, "cb-owner");
    let cb = jigit::forge::codeberg::CodebergAdapter::new();
    let owner = cb
        .owner_profile(&http, &cb_account, "token", "acme")
        .await
        .unwrap();
    assert!(owner.is_organization);
    assert_eq!(owner.profile.login, "acme");
    assert_eq!(owner.profile.public_repos, 1);
    assert_eq!(owner.repos.len(), 1);
    assert_eq!(owner.repos[0].full_name, "acme/relay");
}

#[tokio::test]
async fn github_and_forgejo_paged_issue_and_pull_lists() {
    let issue = r#"[{"number":1,"title":"Bug","body":"Body","state":"open","user":{"login":"alice","avatar_url":"https://avatars.example/alice"},"labels":[],"assignees":[],"comments":1,"html_url":"https://example.test/alice/demo/issues/1","created_at":"2026-01-01T00:00:00Z"}]"#;
    let base = serve(move |request| {
        if request.starts_with("GET /api/v3/repos/alice/demo/issues") {
            assert!(request.contains("per_page=2"));
            assert!(request.contains("page=1"));
            json_response(
                r#"[{"number":1,"title":"Bug","body":"Body","state":"open","user":{"login":"alice","avatar_url":"https://avatars.example/alice"},"labels":[],"assignees":[],"comments":1,"html_url":"https://github.com/alice/demo/issues/1","created_at":"2026-01-01T00:00:00Z"},{"number":2,"title":"PR","body":"","state":"open","user":{"login":"alice"},"labels":[],"assignees":[],"html_url":"https://github.com/alice/demo/pull/2","pull_request":{}}]"#,
                "",
            )
        } else if request.starts_with("GET /api/v3/repos/alice/demo/pulls") {
            assert!(request.contains("per_page=2"));
            json_response(
                r#"[{"number":2,"title":"PR","body":"","state":"open","draft":false,"merged":false,"head":{"ref":"feature"},"base":{"ref":"main"},"user":{"login":"alice","avatar_url":"https://avatars.example/alice"},"labels":[],"assignees":[],"html_url":"https://github.com/alice/demo/pull/2","created_at":"2026-01-01T00:00:00Z"}]"#,
                "",
            )
        } else if request.starts_with("GET /api/v1/repos/alice/demo/issues") {
            assert!(request.contains("limit=2"));
            assert!(request.contains("page=1"));
            json_response(
                r#"[{"number":1,"title":"Bug","body":"Body","state":"open","user":{"login":"alice","avatar_url":"https://codeberg.org/avatars/alice"},"labels":[],"assignees":[],"comments":1,"html_url":"https://codeberg.org/alice/demo/issues/1","created_at":"2026-01-01T00:00:00Z"}]"#,
                "",
            )
        } else if request.starts_with("GET /api/v1/repos/alice/demo/pulls") {
            assert!(request.contains("limit=2"));
            json_response(
                r#"[{"number":2,"title":"PR","body":"","state":"open","draft":false,"merged":false,"head":{"ref":"feature"},"base":{"ref":"main"},"user":{"login":"alice"},"labels":[],"assignees":[],"html_url":"https://codeberg.org/alice/demo/pull/2","created_at":"2026-01-01T00:00:00Z"}]"#,
                "",
            )
        } else {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_string()
        }
    })
    .await;
    let _ = issue;
    let http = reqwest::Client::new();

    let gh_account = local_account(ForgeKind::GITHUB, &base, "gh-paged");
    let gh = jigit::forge::github::GithubAdapter::new();
    let issues = gh
        .list_issues_page(&http, &gh_account, "token", "alice/demo", 1, 2)
        .await
        .unwrap();
    assert_eq!(issues.items.len(), 1);
    assert!(issues.has_more);
    assert_eq!(
        issues.items[0].avatar_url.as_deref(),
        Some("https://avatars.example/alice")
    );
    let pulls = gh
        .list_pull_requests_page(&http, &gh_account, "token", "alice/demo", 1, 2)
        .await
        .unwrap();
    assert_eq!(pulls.items.len(), 1);
    assert!(!pulls.has_more);

    let cb_account = local_account(ForgeKind::CODEBERG, &base, "cb-paged");
    let cb = jigit::forge::codeberg::CodebergAdapter::new();
    let issues = cb
        .list_issues_page(&http, &cb_account, "token", "alice/demo", 1, 2)
        .await
        .unwrap();
    assert_eq!(issues.items.len(), 1);
    assert!(!issues.has_more);
    assert_eq!(
        issues.items[0].avatar_url.as_deref(),
        Some("https://codeberg.org/avatars/alice")
    );
    let pulls = cb
        .list_pull_requests_page(&http, &cb_account, "token", "alice/demo", 1, 2)
        .await
        .unwrap();
    assert_eq!(pulls.items.len(), 1);
    assert!(!pulls.has_more);
}
