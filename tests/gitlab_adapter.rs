//! Local loopback tests for the GitLab adapter (no external credentials).

use jigit::forge::{
    ForgeAdapter, codeberg::CodebergAdapter, github::GithubAdapter, gitlab::GitlabAdapter,
};
use jigit::model::{Account, CreateRepoRequest, ForgeKind, ItemState, RepoSettingsUpdate};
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

fn json_response(body: &str) -> String {
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

fn account_for(base: &str, forge: &str) -> Account {
    Account {
        id: format!("{forge}:test"),
        forge: ForgeKind::from(forge),
        host: base.trim_start_matches("http://").to_owned(),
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
async fn gitlab_lists_repositories_issues_and_merge_requests() {
    let base = serve(|request| {
        let line = request.lines().next().unwrap_or_default();
        let target = line.split_whitespace().nth(1).unwrap_or_default();
        assert!(
            request.to_ascii_lowercase().contains("bearer test-token"),
            "GitLab request should carry the bearer token"
        );
        if target.starts_with("/api/v4/projects?membership=true") {
            json_response(
                r#"[{"id":7,"path_with_namespace":"group/project","description":"Demo","visibility":"private","default_branch":"main","forks_count":3,"star_count":9,"open_issues_count":2,"last_activity_at":"2026-01-02T03:04:05Z","web_url":"http://gitlab.test/group/project"}]"#,
            )
        } else if target.starts_with("/api/v4/projects/group%2Fproject/issues") {
            json_response(
                r#"[{"id":1,"iid":4,"title":"Broken build","description":"Body","state":"opened","author":{"id":1,"username":"alice","name":"Alice","avatar_url":"https://img.test/a.png"},"labels":["bug"],"assignees":[{"id":2,"username":"bob"}],"milestone":{"id":3,"title":"v1"},"user_notes_count":5,"web_url":"http://gitlab.test/group/project/-/issues/4","created_at":"2026-01-03T00:00:00Z"}]"#,
            )
        } else if target.starts_with("/api/v4/projects/group%2Fproject/merge_requests") {
            json_response(
                r#"[{"iid":5,"title":"Draft: Add tests","description":"PR body","state":"opened","draft":true,"source_branch":"feature","target_branch":"main","author":{"id":1,"username":"alice"},"labels":[],"assignees":[],"web_url":"http://gitlab.test/group/project/-/merge_requests/5","created_at":"2026-01-04T00:00:00Z"}]"#,
            )
        } else {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
        }
    })
    .await;
    let adapter = GitlabAdapter::new();
    let http = reqwest::Client::new();
    let account = account_for(&base, "gitlab");

    let repos = adapter
        .list_repos(&http, &account, "test-token")
        .await
        .unwrap();
    assert_eq!(repos.len(), 1);
    assert_eq!(repos[0].full_name, "group/project");
    assert!(repos[0].private);
    assert_eq!(repos[0].stars, 9);
    assert_eq!(repos[0].default_branch, "main");

    let issues = adapter
        .list_issues(&http, &account, "test-token", "group/project")
        .await
        .unwrap();
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0].number, 4);
    assert_eq!(issues[0].author, "alice");
    assert_eq!(issues[0].labels, vec!["bug"]);
    assert_eq!(issues[0].assignees, vec!["bob"]);
    assert_eq!(issues[0].comments, 5);

    let pulls = adapter
        .list_pull_requests(&http, &account, "test-token", "group/project")
        .await
        .unwrap();
    assert_eq!(pulls.len(), 1);
    assert_eq!(pulls[0].number, 5);
    assert_eq!(pulls[0].state, ItemState::Draft);
    assert!(pulls[0].draft);
    assert_eq!(pulls[0].head, "feature");
    assert_eq!(pulls[0].base, "main");
}

#[tokio::test]
async fn gitlab_reads_files_diffs_and_pipelines() {
    // base64("fn main() {}\n")
    let encoded = "Zm4gbWFpbigpIHt9Cg==";
    let base = serve(move |request| {
        let line = request.lines().next().unwrap_or_default();
        let target = line.split_whitespace().nth(1).unwrap_or_default();
        if target.starts_with("/api/v4/projects/group%2Fproject?") || target == "/api/v4/projects/group%2Fproject" {
            json_response(
                r#"{"id":7,"path_with_namespace":"group/project","description":null,"visibility":"public","default_branch":"main","star_count":0,"forks_count":0,"open_issues_count":0,"web_url":"http://gitlab.test/group/project"}"#,
            )
        } else if target.starts_with("/api/v4/projects/group%2Fproject/repository/files/src%2Fmain.rs?ref=main") {
            json_response(&format!(
                r#"{{"file_path":"src/main.rs","size":13,"content":"{encoded}"}}"#
            ))
        } else if target == "/api/v4/projects/group%2Fproject/merge_requests/5" {
            json_response(
                r#"{"iid":5,"title":"Feature","state":"opened","source_branch":"feature","target_branch":"main","author":{"id":1,"username":"alice"},"labels":[],"assignees":[],"web_url":"http://gitlab.test/group/project/-/merge_requests/5"}"#,
            )
        } else if target.starts_with("/api/v4/projects/group%2Fproject/pipelines?ref=feature") {
            json_response(
                r#"[{"id":12,"status":"success","web_url":"http://gitlab.test/group/project/-/pipelines/12"},{"id":11,"status":"failed","web_url":"http://gitlab.test/group/project/-/pipelines/11"}]"#,
            )
        } else if target == "/api/v4/projects/group%2Fproject/merge_requests/5/changes" {
            json_response(
                r#"{"changes":[{"old_path":"src/main.rs","new_path":"src/main.rs","new_file":false,"renamed_file":false,"deleted_file":false,"diff":"@@ -1 +1,2 @@\n-fn main() {}\n+fn main() {}\n+// ok\n"}]}"#,
            )
        } else {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
        }
    })
    .await;
    let adapter = GitlabAdapter::new();
    let http = reqwest::Client::new();
    let account = account_for(&base, "gitlab");

    let file = adapter
        .repo_file(
            &http,
            &account,
            "test-token",
            "group/project",
            "main",
            "src/main.rs",
        )
        .await
        .unwrap();
    assert_eq!(file.path, "src/main.rs");
    assert_eq!(file.content.as_deref(), Some("fn main() {}\n"));
    assert_eq!(
        file.html_url.as_deref(),
        Some("http://gitlab.test/group/project/-/blob/main/src/main.rs")
    );

    let files = adapter
        .pull_request_files(&http, &account, "test-token", "group/project", 5)
        .await
        .unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].additions, 2);
    assert_eq!(files[0].deletions, 1);
    assert!(files[0].patch.as_deref().unwrap().contains("+// ok"));

    let checks = adapter
        .pull_request_checks(&http, &account, "test-token", "group/project", 5)
        .await
        .unwrap();
    assert_eq!(checks.len(), 2);
    assert_eq!(checks[0].name, "Pipeline #12");
    assert_eq!(checks[0].state, "success");
    assert_eq!(checks[1].state, "failure");
}

#[tokio::test]
async fn github_verify_reports_classic_token_scopes() {
    let base = serve(|_request| {
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nX-OAuth-Scopes: repo, read:user, notifications\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            r#"{"login":"alice","name":"Alice","avatar_url":null}"#.len(),
            r#"{"login":"alice","name":"Alice","avatar_url":null}"#
        )
    })
    .await;
    let adapter = GithubAdapter::new();
    let host = base.trim_start_matches("http://").to_owned();
    let user = adapter
        .verify(&reqwest::Client::new(), &host, "token")
        .await
        .unwrap();
    assert_eq!(user.username, "alice");
    assert_eq!(
        user.token_scopes,
        vec!["repo", "read:user", "notifications"]
    );
}

#[tokio::test]
async fn gitlab_uploads_release_asset_as_release_link() {
    let put_body = Arc::new(Mutex::new(String::new()));
    let put_body_server = Arc::clone(&put_body);
    let base = serve(move |request| {
        if request.starts_with("POST /api/v4/projects/group%2Fproject/uploads") {
            assert!(request.contains("name=\"file\""));
            assert!(request.contains("filename=\"tool.bin\""));
            json_response(r#"{"alt":"tool.bin","url":"/uploads/abc/tool.bin","full_path":"/group/project/uploads/abc/tool.bin","markdown":"[tool.bin](/uploads/abc/tool.bin)"}"#)
        } else if request.starts_with("GET /api/v4/projects/group%2Fproject/releases/v1.0") {
            json_response(
                r#"{"tag_name":"v1.0","name":"v1.0","description":"notes","assets":{"links":[{"name":"old.bin","url":"http://gitlab.test/group/project/uploads/old/old.bin","link_type":"package"}]}}"#,
            )
        } else if request.starts_with("PUT /api/v4/projects/group%2Fproject/releases/v1.0") {
            *put_body_server.lock().unwrap() = request.clone();
            json_response(
                r#"{"tag_name":"v1.0","name":"v1.0","description":"notes","assets":{"links":[{"name":"tool.bin","url":"http://gitlab.test/group/project/uploads/abc/tool.bin","link_type":"package"}]}}"#,
            )
        } else {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
        }
    })
    .await;
    let adapter = GitlabAdapter::new();
    let http = reqwest::Client::new();
    let account = account_for(&base, "gitlab");
    adapter
        .upload_release_asset(
            &http,
            &account,
            "test-token",
            "group/project",
            "v1.0",
            "tool.bin",
            b"binary-data".to_vec(),
        )
        .await
        .unwrap();
    let body = put_body.lock().unwrap().clone();
    assert!(
        body.contains("old.bin"),
        "existing release links must be preserved"
    );
    assert!(body.contains("tool.bin"));
    assert!(body.contains("/group/project/uploads/abc/tool.bin"));
}

#[tokio::test]
async fn gitlab_loads_and_resolves_review_threads() {
    let resolved_query = Arc::new(Mutex::new(String::new()));
    let resolved_query_server = Arc::clone(&resolved_query);
    let base = serve(move |request| {
        let line = request.lines().next().unwrap_or_default();
        let target = line.split_whitespace().nth(1).unwrap_or_default();
        if target.starts_with("/api/v4/projects/group%2Fproject/merge_requests/5/discussions?per_page=100")
            && request.starts_with("GET ")
        {
            json_response(
                r#"[{"id":"disc1","notes":[{"id":1,"body":"Fix this","author":{"id":2,"username":"bob"},"created_at":"2026-01-02T00:00:00Z","system":false,"resolvable":true,"resolved":false,"position":{"new_path":"src/main.rs","old_path":"src/main.rs","new_line":12,"old_line":10}},{"id":2,"body":"Done","author":{"id":1,"username":"alice"},"system":false,"resolvable":true,"resolved":false}]},{"id":"disc2","notes":[{"id":3,"body":"General note","author":{"id":1,"username":"alice"},"system":false}]}]"#,
            )
        } else if request.starts_with("PUT ")
            && target.starts_with("/api/v4/projects/group%2Fproject/merge_requests/5/discussions/disc1?resolved=true")
        {
            *resolved_query_server.lock().unwrap() = target.to_owned();
            json_response(r#"{"id":"disc1"}"#)
        } else {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
        }
    })
    .await;
    let adapter = GitlabAdapter::new();
    let http = reqwest::Client::new();
    let account = account_for(&base, "gitlab");
    let threads = adapter
        .pull_request_review_threads(&http, &account, "test-token", "group/project", 5)
        .await
        .unwrap();
    assert_eq!(threads.len(), 1);
    assert_eq!(threads[0].id, "disc1");
    assert_eq!(threads[0].path, "src/main.rs");
    assert_eq!(threads[0].line, Some(12));
    assert_eq!(threads[0].resolved, Some(false));
    assert!(threads[0].resolvable);
    assert_eq!(threads[0].comments.len(), 2);
    assert_eq!(threads[0].comments[0].author, "bob");

    adapter
        .resolve_review_thread(
            &http,
            &account,
            "test-token",
            "group/project",
            5,
            "disc1",
            true,
        )
        .await
        .unwrap();
    assert!(resolved_query.lock().unwrap().contains("resolved=true"));
}

#[tokio::test]
async fn github_loads_and_resolves_review_threads_via_graphql() {
    let base = serve(|request| {
        if request.starts_with("POST /api/graphql") {
            if request.contains("reviewThreads") {
                json_response(
                    r#"{"data":{"repository":{"pullRequest":{"reviewThreads":{"nodes":[{"id":"PRRT_1","isResolved":false,"isResolvable":true,"path":"src/lib.rs","line":7,"originalLine":7,"comments":{"nodes":[{"author":{"login":"bob","avatarUrl":"https://img.test/bob.png"},"body":"Please rename","createdAt":"2026-01-02T03:04:05Z"}]}}]}}}}}"#,
                )
            } else if request.contains("resolveReviewThread") {
                assert!(request.contains("PRRT_1"));
                json_response(
                    r#"{"data":{"resolveReviewThread":{"thread":{"id":"PRRT_1","isResolved":true}}}}"#,
                )
            } else {
                json_response(r#"{"errors":[{"message":"unexpected query"}]}"#)
            }
        } else {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
        }
    })
    .await;
    let adapter = GithubAdapter::new();
    let http = reqwest::Client::new();
    let account = account_for(&base, "github");
    let threads = adapter
        .pull_request_review_threads(&http, &account, "test-token", "acme/demo", 3)
        .await
        .unwrap();
    assert_eq!(threads.len(), 1);
    assert_eq!(threads[0].id, "PRRT_1");
    assert_eq!(threads[0].path, "src/lib.rs");
    assert_eq!(threads[0].line, Some(7));
    assert_eq!(threads[0].comments[0].author, "bob");
    assert_eq!(
        threads[0].comments[0].avatar_url.as_deref(),
        Some("https://img.test/bob.png")
    );
    adapter
        .resolve_review_thread(
            &http,
            &account,
            "test-token",
            "acme/demo",
            3,
            "PRRT_1",
            true,
        )
        .await
        .unwrap();
}

fn plain_response(body: &str) -> String {
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

#[tokio::test]
async fn gitlab_global_search_ci_jobs_logs_and_actions() {
    let requests = Arc::new(Mutex::new(Vec::<String>::new()));
    let seen = Arc::clone(&requests);
    let base = serve(move |request| {
        let first = request.lines().next().unwrap_or_default().to_owned();
        let method = first.split_whitespace().next().unwrap_or_default();
        let target = first.split_whitespace().nth(1).unwrap_or_default().to_owned();
        seen.lock().unwrap().push(first.clone());
        if method == "POST" && target.contains("/jobs/1001/retry") {
            return json_response(r#"{"id":1001}"#);
        }
        if method == "POST" && target.contains("/pipelines/88/cancel") {
            return json_response(r#"{"id":88,"status":"canceled"}"#);
        }
        if target.starts_with("/api/v4/search?") && target.contains("scope=blobs") {
            return json_response(
                r#"[{"project_id":7,"path":"src/lib.rs","filename":"lib.rs","ref":"main"}]"#,
            );
        }
        if target == "/api/v4/projects/7" {
            return json_response(
                r#"{"path_with_namespace":"group/project","web_url":"http://gitlab.test/group/project"}"#,
            );
        }
        if target.starts_with("/api/v4/search?") && target.contains("scope=issues") {
            return json_response(
                r#"[{"id":1,"iid":4,"title":"Broken build","state":"opened","project_id":7,"web_url":"http://gitlab.test/group/project/-/issues/4"}]"#,
            );
        }
        if target.starts_with("/api/v4/search?") && target.contains("scope=merge_requests") {
            return json_response(
                r#"[{"id":2,"iid":5,"title":"Add tests","state":"opened","project_id":7,"web_url":"http://gitlab.test/group/project/-/merge_requests/5"}]"#,
            );
        }
        if target.starts_with("/api/v4/users?search=") {
            return json_response(
                r#"[{"id":1,"username":"alice","name":"Alice","web_url":"http://gitlab.test/alice"}]"#,
            );
        }
        if target.starts_with("/api/v4/projects/group%2Fproject/merge_requests/5") {
            return json_response(r#"{"iid":5,"source_branch":"feature"}"#);
        }
        if target.starts_with("/api/v4/projects/group%2Fproject/pipelines?")
            && target.contains("per_page=5")
        {
            return json_response(r#"[{"id":88,"status":"running"}]"#);
        }
        if target.starts_with("/api/v4/projects/group%2Fproject/pipelines?") {
            return json_response(r#"[{"id":77,"status":"failed"}]"#);
        }
        if target.contains("/pipelines/77/jobs") && target.contains("scope%5B%5D=failed") {
            return json_response(
                r#"[{"id":1001,"name":"test","status":"failed","web_url":"http://gitlab.test/job/1001"}]"#,
            );
        }
        if target.starts_with("/api/v4/projects/group%2Fproject/pipelines/77/jobs") {
            return json_response(
                r#"[{"id":1001,"name":"test","status":"failed","web_url":"http://gitlab.test/job/1001"},{"id":1002,"name":"build","status":"success","web_url":"http://gitlab.test/job/1002"}]"#,
            );
        }
        if target.ends_with("/jobs/1001/trace") {
            return plain_response("line one\nfailure detail\n");
        }
        "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
    })
    .await;
    let adapter = GitlabAdapter::new();
    let http = reqwest::Client::new();
    let account = account_for(&base, "gitlab");

    let issues = adapter
        .search_issues(&http, &account, "test-token", "broken", 20)
        .await
        .unwrap();
    assert_eq!(issues.len(), 2);
    assert_eq!(issues[0].kind, "issue");
    assert_eq!(issues[0].title, "Broken build");
    assert_eq!(issues[1].kind, "pull");
    let users = adapter
        .search_users(&http, &account, "test-token", "ali", 10)
        .await
        .unwrap();
    assert_eq!(users.len(), 1);
    assert_eq!(users[0].title, "alice");
    assert_eq!(users[0].subtitle, "Alice");
    let code = adapter
        .search_code(&http, &account, "test-token", "broken", 10)
        .await
        .unwrap();
    assert_eq!(code.len(), 1);
    assert_eq!(code[0].kind, "code");
    assert_eq!(code[0].title, "src/lib.rs");
    assert_eq!(code[0].repo_full_name, "group/project");
    assert!(code[0].html_url.ends_with("/-/blob/main/src/lib.rs"));

    let jobs = adapter
        .pull_request_jobs(&http, &account, "test-token", "group/project", 5)
        .await
        .unwrap();
    assert_eq!(jobs.len(), 2);
    assert_eq!(jobs[0].id, "1001");
    assert_eq!(jobs[0].state, "failure");
    assert_eq!(jobs[1].state, "success");

    let logs = adapter
        .pull_request_check_logs(&http, &account, "test-token", "group/project", 5)
        .await
        .unwrap();
    assert!(logs.contains("== test (#1001) =="));
    assert!(logs.contains("line one"));

    adapter
        .rerun_failed_checks(&http, &account, "test-token", "group/project", 5)
        .await
        .unwrap();
    adapter
        .cancel_checks(&http, &account, "test-token", "group/project", 5)
        .await
        .unwrap();
    let requests = requests.lock().unwrap();
    assert!(
        requests
            .iter()
            .any(|line| line.starts_with("POST /api/v4/projects/group%2Fproject/jobs/1001/retry"))
    );
    assert!(
        requests
            .iter()
            .any(|line| line
                .starts_with("POST /api/v4/projects/group%2Fproject/pipelines/88/cancel"))
    );
}

#[tokio::test]
async fn github_global_search_ci_jobs_logs_and_actions() {
    let requests = Arc::new(Mutex::new(Vec::<String>::new()));
    let seen = Arc::clone(&requests);
    let base = serve(move |request| {
        let first = request.lines().next().unwrap_or_default().to_owned();
        let method = first.split_whitespace().next().unwrap_or_default();
        let target = first.split_whitespace().nth(1).unwrap_or_default().to_owned();
        seen.lock().unwrap().push(first.clone());
        if method == "POST" && target.contains("/actions/runs/500/rerun-failed-jobs") {
            return json_response("{}");
        }
        if method == "POST" && target.contains("/actions/runs/501/cancel") {
            return json_response("{}");
        }
        if target.starts_with("/api/v3/search/code?") {
            return json_response(
                r#"{"items":[{"path":"src/lib.rs","html_url":"https://github.com/acme/demo/blob/main/src/lib.rs","repository":{"full_name":"acme/demo","owner":{"login":"alice"}}}]}"#,
            );
        }
        if target.starts_with("/api/v3/search/issues?") {
            return json_response(
                r#"{"items":[{"html_url":"https://github.com/acme/demo/issues/1","number":1,"title":"Bug report","state":"open","repository_url":"https://api.github.com/repos/acme/demo"},{"html_url":"https://github.com/acme/demo/pull/2","number":2,"title":"Fix bug","state":"open","pull_request":{},"repository_url":"https://api.github.com/repos/acme/demo"}]}"#,
            );
        }
        if target.starts_with("/api/v3/search/users?") {
            return json_response(
                r#"{"items":[{"login":"alice","html_url":"https://github.com/alice"}]}"#,
            );
        }
        if target.ends_with("/api/v3/repos/acme/demo/pulls/3") {
            return json_response(r#"{"head":{"sha":"abc123","ref":"feature"}}"#);
        }
        if target.starts_with("/api/v3/repos/acme/demo/commits/feature/check-runs") {
            return json_response(
                r#"{"check_runs":[{"name":"lint","status":"completed","conclusion":"failure","output":{"title":"Clippy failed","summary":"one warning","text":"warning: unused"}}]}"#,
            );
        }
        if target.starts_with("/api/v3/repos/acme/demo/commits/feature/status") {
            return json_response(r#"{"statuses":[]}"#);
        }
        if target.starts_with("/api/v3/repos/acme/demo/actions/runs?")
            && target.contains("per_page=10")
            && target.contains("head_sha=abc123")
        {
            return json_response(
                r#"{"workflow_runs":[{"id":500,"name":"CI","status":"completed","conclusion":"failure"},{"id":501,"name":"Deploy","status":"in_progress","conclusion":null}]}"#,
            );
        }
        if target.starts_with("/api/v3/repos/acme/demo/actions/runs?") {
            return json_response(
                r#"{"workflow_runs":[{"id":500,"name":"CI","status":"completed","conclusion":"failure"}]}"#,
            );
        }
        if target.starts_with("/api/v3/repos/acme/demo/actions/runs/500/jobs") {
            return json_response(
                r#"{"jobs":[{"id":9001,"name":"test","status":"completed","conclusion":"failure","html_url":"https://github.com/acme/demo/actions/runs/500/job/9001"},{"id":9002,"name":"build","status":"completed","conclusion":"success","html_url":"https://github.com/acme/demo/actions/runs/500/job/9002"}]}"#,
            );
        }
        if target.ends_with("/api/v3/repos/acme/demo/actions/jobs/9001/logs") {
            return plain_response("job output\npanic: boom\n");
        }
        "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
    })
    .await;
    let adapter = GithubAdapter::new();
    let http = reqwest::Client::new();
    let account = account_for(&base, "github");

    let hits = adapter
        .search_issues(&http, &account, "test-token", "bug", 20)
        .await
        .unwrap();
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].kind, "issue");
    assert_eq!(hits[1].kind, "pull");
    assert_eq!(hits[1].subtitle, "#2 · acme/demo · open");
    let users = adapter
        .search_users(&http, &account, "test-token", "ali", 10)
        .await
        .unwrap();
    assert_eq!(users.len(), 1);
    assert_eq!(users[0].title, "alice");
    let code = adapter
        .search_code(&http, &account, "test-token", "bug", 10)
        .await
        .unwrap();
    assert_eq!(code.len(), 1);
    assert_eq!(code[0].kind, "code");
    assert_eq!(code[0].repo_full_name, "acme/demo");
    assert_eq!(code[0].author, "alice");

    let jobs = adapter
        .pull_request_jobs(&http, &account, "test-token", "acme/demo", 3)
        .await
        .unwrap();
    assert_eq!(jobs.len(), 2);
    assert_eq!(jobs[0].id, "9001");
    assert_eq!(jobs[0].state, "failure");
    assert_eq!(jobs[1].state, "success");
    assert!(jobs[0].description.contains("CI"));

    let logs = adapter
        .pull_request_check_logs(&http, &account, "test-token", "acme/demo", 3)
        .await
        .unwrap();
    assert!(logs.contains("== lint [completed failure] =="));
    assert!(logs.contains("Clippy failed"));
    assert!(logs.contains("== test [failure] =="));
    assert!(logs.contains("panic: boom"));

    adapter
        .rerun_failed_checks(&http, &account, "test-token", "acme/demo", 3)
        .await
        .unwrap();
    adapter
        .cancel_checks(&http, &account, "test-token", "acme/demo", 3)
        .await
        .unwrap();
    let requests = requests.lock().unwrap();
    assert!(requests.iter().any(|line| {
        line.starts_with("POST /api/v3/repos/acme/demo/actions/runs/500/rerun-failed-jobs")
    }));
    assert!(
        requests
            .iter()
            .any(|line| line.starts_with("POST /api/v3/repos/acme/demo/actions/runs/501/cancel"))
    );
}

#[tokio::test]
async fn gitlab_comment_delete_reactions_reviewers_and_draft() {
    let requests = Arc::new(Mutex::new(Vec::<String>::new()));
    let seen = Arc::clone(&requests);
    let base = serve(move |request| {
        let first = request.lines().next().unwrap_or_default().to_owned();
        let method = first.split_whitespace().next().unwrap_or_default();
        let target = first.split_whitespace().nth(1).unwrap_or_default().to_owned();
        seen.lock().unwrap().push(request.clone());
        if method == "DELETE" && target.contains("/notes/77") {
            return "HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into();
        }
        if method == "DELETE" && target.contains("/award_emoji/1") {
            return "HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into();
        }
        if target.contains("/award_emoji") && method == "GET" {
            return json_response(
                r#"[{"id":1,"name":"thumbsup","user":{"id":1,"username":"alice"}},{"id":2,"name":"heart","user":{"id":2,"username":"bob"}}]"#,
            );
        }
        if target.contains("/award_emoji") && method == "POST" {
            return json_response(r#"{"id":3,"name":"thumbsup","user":{"id":1,"username":"alice"}}"#);
        }
        if target.starts_with("/api/v4/users?username=") {
            return json_response(r#"[{"id":3,"username":"carol"}]"#);
        }
        if target.contains("/merge_requests/5") && method == "PUT" {
            return json_response(
                r#"{"iid":5,"title":"Draft: Add tests","draft":true,"state":"opened","source_branch":"feature","target_branch":"main","author":{"id":1,"username":"alice"},"labels":[],"assignees":[],"web_url":"http://gitlab.test/group/project/-/merge_requests/5","created_at":"2026-01-04T00:00:00Z"}"#,
            );
        }
        if target.contains("/merge_requests/5") {
            return json_response(
                r#"{"iid":5,"title":"Add tests","draft":false,"state":"opened","source_branch":"feature","target_branch":"main","author":{"id":1,"username":"alice"},"labels":[],"assignees":[],"reviewers":[{"id":2,"username":"bob"}],"web_url":"http://gitlab.test/group/project/-/merge_requests/5","created_at":"2026-01-04T00:00:00Z"}"#,
            );
        }
        "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
    })
    .await;
    let adapter = GitlabAdapter::new();
    let http = reqwest::Client::new();
    let account = account_for(&base, "gitlab");

    adapter
        .delete_comment(&http, &account, "test-token", "group/project", 4, "77")
        .await
        .unwrap();
    let reactions = adapter
        .comment_reactions(&http, &account, "test-token", "group/project", 4, "77")
        .await
        .unwrap();
    let thumbs = reactions
        .iter()
        .find(|reaction| reaction.content == "+1")
        .unwrap();
    assert_eq!(thumbs.count, 1);
    assert!(thumbs.reacted);
    adapter
        .toggle_comment_reaction(
            &http,
            &account,
            "test-token",
            "group/project",
            4,
            "77",
            "+1",
            true,
        )
        .await
        .unwrap();
    adapter
        .toggle_comment_reaction(
            &http,
            &account,
            "test-token",
            "group/project",
            4,
            "77",
            "+1",
            false,
        )
        .await
        .unwrap();

    let reviewers = adapter
        .pull_request_reviewers(&http, &account, "test-token", "group/project", 5)
        .await
        .unwrap();
    assert_eq!(reviewers, vec!["bob"]);
    adapter
        .update_pull_request_reviewers(
            &http,
            &account,
            "test-token",
            "group/project",
            5,
            &["carol".into()],
            &[],
        )
        .await
        .unwrap();
    let updated = adapter
        .set_pull_request_draft(&http, &account, "test-token", "group/project", 5, true)
        .await
        .unwrap();
    assert!(updated.draft);

    let requests = requests.lock().unwrap();
    assert!(requests.iter().any(|request| {
        request.starts_with("DELETE /api/v4/projects/group%2Fproject/issues/4/notes/77")
    }));
    assert!(requests.iter().any(|request| {
        request.starts_with(
            "POST /api/v4/projects/group%2Fproject/issues/4/notes/77/award_emoji?name=thumbsup",
        )
    }));
    assert!(requests.iter().any(|request| {
        request.starts_with("PUT /api/v4/projects/group%2Fproject/merge_requests/5")
            && request.contains("\"title\":\"Draft: Add tests\"")
    }));
}

#[tokio::test]
async fn github_comment_reactions_reviewers_and_draft() {
    let requests = Arc::new(Mutex::new(Vec::<String>::new()));
    let seen = Arc::clone(&requests);
    let base = serve(move |request| {
        let first = request.lines().next().unwrap_or_default().to_owned();
        let method = first.split_whitespace().next().unwrap_or_default();
        let target = first.split_whitespace().nth(1).unwrap_or_default().to_owned();
        seen.lock().unwrap().push(request.clone());
        if method == "DELETE" && target.contains("/issues/comments/77/reactions/5") {
            return "HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into();
        }
        if method == "DELETE" && target.contains("/issues/comments/77") {
            return "HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into();
        }
        if target.contains("/issues/comments/77/reactions") && method == "GET" {
            return json_response(
                r#"[{"id":5,"content":"+1","user":{"login":"alice"}},{"id":6,"content":"heart","user":{"login":"bob"}}]"#,
            );
        }
        if target.contains("/issues/comments/77/reactions") && method == "POST" {
            return json_response(r#"{"id":7,"content":"rocket","user":{"login":"alice"}}"#);
        }
        if target.contains("/requested_reviewers") {
            return json_response(r#"{}"#);
        }
        if target.ends_with("/api/graphql") && request.contains("convertPullRequestToDraft") {
            return json_response(
                r#"{"data":{"convertPullRequestToDraft":{"pullRequest":{"id":"PR_1","isDraft":true}}}}"#,
            );
        }
        if target.ends_with("/pulls/3") {
            return json_response(
                r#"{"number":3,"node_id":"PR_1","title":"Add tests","body":"Body","state":"open","draft":true,"head":{"ref":"feature","sha":"abc"},"base":{"ref":"main"},"user":{"login":"alice"},"labels":[],"assignees":[],"html_url":"https://github.com/acme/demo/pull/3","created_at":"2026-01-04T00:00:00Z"}"#,
            );
        }
        "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
    })
    .await;
    let adapter = GithubAdapter::new();
    let http = reqwest::Client::new();
    let account = account_for(&base, "github");

    adapter
        .delete_comment(&http, &account, "test-token", "acme/demo", 3, "77")
        .await
        .unwrap();
    let reactions = adapter
        .comment_reactions(&http, &account, "test-token", "acme/demo", 3, "77")
        .await
        .unwrap();
    let heart = reactions
        .iter()
        .find(|reaction| reaction.content == "heart")
        .unwrap();
    assert_eq!(heart.count, 1);
    assert!(!heart.reacted);
    adapter
        .toggle_comment_reaction(
            &http,
            &account,
            "test-token",
            "acme/demo",
            3,
            "77",
            "+1",
            true,
        )
        .await
        .unwrap();
    adapter
        .toggle_comment_reaction(
            &http,
            &account,
            "test-token",
            "acme/demo",
            3,
            "77",
            "rocket",
            false,
        )
        .await
        .unwrap();

    let reviewers = adapter
        .pull_request_reviewers(&http, &account, "test-token", "acme/demo", 3)
        .await
        .unwrap();
    assert!(reviewers.is_empty());
    adapter
        .update_pull_request_reviewers(
            &http,
            &account,
            "test-token",
            "acme/demo",
            3,
            &["carol".into()],
            &[],
        )
        .await
        .unwrap();
    let updated = adapter
        .set_pull_request_draft(&http, &account, "test-token", "acme/demo", 3, true)
        .await
        .unwrap();
    assert!(updated.draft);

    let requests = requests.lock().unwrap();
    assert!(requests.iter().any(|request| {
        request.starts_with("DELETE /api/v3/repos/acme/demo/issues/comments/77/reactions/5")
    }));
    assert!(requests.iter().any(|request| {
        request.starts_with("POST /api/v3/repos/acme/demo/issues/comments/77/reactions")
            && request.contains("\"content\":\"rocket\"")
    }));
    assert!(requests.iter().any(|request| {
        request.starts_with("POST /api/v3/repos/acme/demo/pulls/3/requested_reviewers")
            && request.contains("\"reviewers\":[\"carol\"]")
    }));
    assert!(
        requests
            .iter()
            .any(|request| request.starts_with("POST /api/graphql")
                && request.contains("convertPullRequestToDraft"))
    );
}

#[tokio::test]
async fn github_and_gitlab_create_repositories() {
    let requests = Arc::new(Mutex::new(Vec::<String>::new()));
    let seen = Arc::clone(&requests);
    let base = serve(move |request| {
        let first = request.lines().next().unwrap_or_default().to_owned();
        seen.lock().unwrap().push(request.clone());
        if first.starts_with("POST /api/v3/orgs/acme/repos") {
            json_response(
                r#"{"full_name":"acme/new-repo","description":"Demo","private":true,"fork":false,"default_branch":"main","html_url":"https://github.com/acme/new-repo"}"#,
            )
        } else if first.starts_with("GET /api/v4/namespaces") {
            json_response(r#"[{"id":42,"full_path":"acme"}]"#)
        } else if first.starts_with("POST /api/v4/projects") {
            json_response(
                r#"{"id":9,"path_with_namespace":"acme/new-repo","description":"Demo","visibility":"private","default_branch":"main","web_url":"http://gitlab.test/acme/new-repo"}"#,
            )
        } else {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".into()
        }
    })
    .await;
    let http = reqwest::Client::new();
    let github = GithubAdapter::new();
    let gh_account = account_for(&base, "github");
    let request = CreateRepoRequest {
        name: "new-repo".into(),
        description: "Demo".into(),
        private: true,
        owner: Some("acme".into()),
        init_readme: true,
        gitignore: Some("Rust".into()),
        license: Some("MIT".into()),
    };
    let gh_repo = github
        .create_repo(&http, &gh_account, "test-token", &request)
        .await
        .unwrap();
    assert_eq!(gh_repo.full_name, "acme/new-repo");
    assert!(gh_repo.private);

    let gitlab = GitlabAdapter::new();
    let gl_account = account_for(&base, "gitlab");
    let gl_repo = gitlab
        .create_repo(&http, &gl_account, "test-token", &request)
        .await
        .unwrap();
    assert_eq!(gl_repo.full_name, "acme/new-repo");
    assert!(gl_repo.private);

    let requests = requests.lock().unwrap();
    assert!(requests.iter().any(|request| {
        request.starts_with("POST /api/v3/orgs/acme/repos")
            && request.contains("\"name\":\"new-repo\"")
            && request.contains("\"private\":true")
            && request.contains("\"auto_init\":true")
            && request.contains("\"gitignore_template\":\"Rust\"")
            && request.contains("\"license_template\":\"MIT\"")
    }));
    assert!(requests.iter().any(|request| {
        request.starts_with("POST /api/v4/projects")
            && request.contains("\"name\":\"new-repo\"")
            && request.contains("\"visibility\":\"private\"")
            && request.contains("\"initialize_with_readme\":true")
            && request.contains("\"namespace_id\":42")
    }));
}

#[tokio::test]
async fn adapters_edit_comments_and_repo_settings() {
    let requests = Arc::new(Mutex::new(Vec::<String>::new()));
    let seen = Arc::clone(&requests);
    let base = serve(move |request| {
        let first = request.lines().next().unwrap_or_default().to_owned();
        let method = first.split_whitespace().next().unwrap_or_default();
        let target = first.split_whitespace().nth(1).unwrap_or_default().to_owned();
        seen.lock().unwrap().push(request.clone());
        match (method, target.as_str()) {
            ("PATCH", "/api/v3/repos/acme/demo/issues/comments/77") => json_response(
                r#"{"id":77,"body":"Edited body","user":{"login":"alice"},"created_at":"2026-01-01T00:00:00Z"}"#,
            ),
            ("PUT", "/api/v4/projects/group%2Fproject/issues/4/notes/9") => json_response(
                r#"{"id":9,"body":"Edited body","author":{"id":1,"username":"alice"},"created_at":"2026-01-01T00:00:00Z"}"#,
            ),
            ("PATCH", "/api/v1/repos/acme/demo/issues/comments/5") => json_response(
                r#"{"id":5,"body":"Edited body","user":{"login":"alice"},"created_at":"2026-01-01T00:00:00Z"}"#,
            ),
            ("PATCH", "/api/v3/repos/acme/demo") => json_response(
                r#"{"full_name":"acme/demo","description":"New description","private":false,"fork":false,"default_branch":"trunk","html_url":"https://github.com/acme/demo","homepage":"https://example.org","topics":["rust","cli"],"archived":true}"#,
            ),
            ("PUT", "/api/v4/projects/group%2Fproject") => json_response(
                r#"{"id":7,"path_with_namespace":"group/project","description":"New description","topics":["rust","cli"],"archived":true,"web_url":"http://gitlab.test/group/project"}"#,
            ),
            ("PATCH", "/api/v1/repos/acme/demo") => json_response(
                r#"{"full_name":"acme/demo","description":"New description","private":false,"fork":false,"default_branch":"main","website":"https://example.org","topics":["rust","cli"],"archived":true,"html_url":"https://codeberg.org/acme/demo"}"#,
            ),
            _ => "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into(),
        }
    })
    .await;
    let http = reqwest::Client::new();
    let update = RepoSettingsUpdate {
        description: Some("New description".into()),
        homepage: Some("https://example.org".into()),
        topics: vec!["rust".into(), "cli".into()],
        archived: Some(true),
        default_branch: Some("trunk".into()),
        new_name: None,
        new_owner: None,
    };

    let github = GithubAdapter::new();
    let gh_account = account_for(&base, "github");
    let gh_comment = github
        .update_comment(
            &http,
            &gh_account,
            "test-token",
            "acme/demo",
            4,
            "77",
            "Edited body",
        )
        .await
        .unwrap();
    assert_eq!(gh_comment.body, "Edited body");
    let gh_repo = github
        .update_repo_settings(&http, &gh_account, "test-token", "acme/demo", &update)
        .await
        .unwrap();
    assert_eq!(gh_repo.description.as_deref(), Some("New description"));
    assert_eq!(gh_repo.homepage.as_deref(), Some("https://example.org"));
    assert_eq!(gh_repo.topics, vec!["rust", "cli"]);
    assert!(gh_repo.archived);
    assert_eq!(gh_repo.default_branch, "trunk");

    let gitlab = GitlabAdapter::new();
    let gl_account = account_for(&base, "gitlab");
    let gl_comment = gitlab
        .update_comment(
            &http,
            &gl_account,
            "test-token",
            "group/project",
            4,
            "9",
            "Edited body",
        )
        .await
        .unwrap();
    assert_eq!(gl_comment.body, "Edited body");
    let gl_repo = gitlab
        .update_repo_settings(&http, &gl_account, "test-token", "group/project", &update)
        .await
        .unwrap();
    assert_eq!(gl_repo.description.as_deref(), Some("New description"));
    assert_eq!(gl_repo.topics, vec!["rust", "cli"]);
    assert!(gl_repo.archived);

    let codeberg = CodebergAdapter::new();
    let cb_account = account_for(&base, "codeberg");
    let cb_comment = codeberg
        .update_comment(
            &http,
            &cb_account,
            "test-token",
            "acme/demo",
            4,
            "5",
            "Edited body",
        )
        .await
        .unwrap();
    assert_eq!(cb_comment.body, "Edited body");
    let cb_repo = codeberg
        .update_repo_settings(&http, &cb_account, "test-token", "acme/demo", &update)
        .await
        .unwrap();
    assert_eq!(cb_repo.description.as_deref(), Some("New description"));
    assert_eq!(cb_repo.homepage.as_deref(), Some("https://example.org"));
    assert_eq!(cb_repo.topics, vec!["rust", "cli"]);
    assert!(cb_repo.archived);

    let requests = requests.lock().unwrap();
    assert!(requests.iter().any(|request| {
        request.starts_with("PATCH /api/v3/repos/acme/demo/issues/comments/77")
            && request.contains("\"body\":\"Edited body\"")
    }));
    assert!(requests.iter().any(|request| {
        request.starts_with("PUT /api/v4/projects/group%2Fproject/issues/4/notes/9")
            && request.contains("\"body\":\"Edited body\"")
    }));
    assert!(requests.iter().any(|request| {
        request.starts_with("PATCH /api/v1/repos/acme/demo/issues/comments/5")
            && request.contains("\"body\":\"Edited body\"")
    }));
    assert!(requests.iter().any(|request| {
        request.starts_with("PATCH /api/v3/repos/acme/demo")
            && request.contains("\"homepage\":\"https://example.org\"")
            && request.contains("\"topics\":[\"rust\",\"cli\"]")
            && request.contains("\"archived\":true")
            && request.contains("\"default_branch\":\"trunk\"")
    }));
    assert!(requests.iter().any(|request| {
        request.starts_with("PUT /api/v4/projects/group%2Fproject")
            && request.contains("\"description\":\"New description\"")
            && request.contains("\"topics\":[\"rust\",\"cli\"]")
            && request.contains("\"archived\":true")
    }));
    assert!(requests.iter().any(|request| {
        request.starts_with("PATCH /api/v1/repos/acme/demo")
            && request.contains("\"website\":\"https://example.org\"")
            && request.contains("\"topics\":[\"rust\",\"cli\"]")
            && request.contains("\"archived\":true")
    }));
}

#[tokio::test]
async fn gitlab_subscriptions_and_codeberg_threads_subscriptions_and_actions() {
    let requests = Arc::new(Mutex::new(Vec::<String>::new()));
    let seen = Arc::clone(&requests);
    let base = serve(move |request| {
        let first = request.lines().next().unwrap_or_default().to_owned();
        let method = first.split_whitespace().next().unwrap_or_default();
        let target = first.split_whitespace().nth(1).unwrap_or_default().to_owned();
        seen.lock().unwrap().push(request.clone());
        match (method, target.as_str()) {
            ("GET", "/api/v4/projects/group%2Fproject/issues/4") => {
                json_response(r#"{"iid":4,"subscribed":true}"#)
            }
            ("POST", "/api/v4/projects/group%2Fproject/issues/4/unsubscribe") => {
                json_response(r#"{}"#)
            }
            ("GET", target)
                if target.starts_with("/api/v4/projects/group%2Fproject/merge_requests?") =>
            {
                json_response(
                    r#"[{"iid":5,"title":"MR","state":"opened","source_branch":"feature","target_branch":"main","author":{"id":1,"username":"alice"},"web_url":"http://gitlab.test/group/project/-/merge_requests/5"}]"#,
                )
            }
            ("GET", "/api/v4/projects/group%2Fproject/merge_requests/5") => {
                json_response(r#"{"iid":5,"subscribed":false}"#)
            }
            ("POST", "/api/v4/projects/group%2Fproject/merge_requests/5/subscribe") => {
                json_response(r#"{}"#)
            }
            ("GET", "/api/v1/repos/acme/demo/issues/4/subscriptions/alice") => {
                json_response(r#"{}"#)
            }
            ("PUT", "/api/v1/repos/acme/demo/issues/4/subscriptions/alice") => {
                json_response(r#"{}"#)
            }
            ("DELETE", "/api/v1/repos/acme/demo/issues/4/subscriptions/alice") => {
                "HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into()
            }
            ("GET", "/api/v1/repos/acme/demo/pulls/3") => {
                json_response(r#"{"head":{"sha":"abc123"}}"#)
            }
            ("GET", target) if target.starts_with("/api/v1/repos/acme/demo/actions/runs?") => {
                json_response(
                    r#"{"workflow_runs":[{"id":100,"name":"CI","status":"completed","conclusion":"failure"},{"id":101,"name":"Lint","status":"running","conclusion":null}]}"#,
                )
            }
            ("GET", "/api/v1/repos/acme/demo/actions/runs/100/jobs?limit=100") => {
                json_response(
                    r#"{"jobs":[{"id":1001,"name":"test","status":"completed","conclusion":"failure","html_url":"https://codeberg.org/acme/demo/actions/100/1001"}]}"#,
                )
            }
            ("GET", "/api/v1/repos/acme/demo/actions/runs/101/jobs?limit=100") => {
                json_response(
                    r#"{"jobs":[{"id":1011,"name":"lint","status":"running","conclusion":null}]}"#,
                )
            }
            ("GET", "/api/v1/repos/acme/demo/actions/jobs/1001/logs") => {
                plain_response("test failed\n")
            }
            ("POST", "/api/v1/repos/acme/demo/actions/runs/100/rerun") => {
                json_response(r#"{}"#)
            }
            ("POST", "/api/v1/repos/acme/demo/actions/runs/101/cancel") => {
                json_response(r#"{}"#)
            }
            ("GET", "/api/v1/repos/acme/demo/pulls/3/reviews?limit=50") => json_response(
                r#"[{"id":11,"user":{"login":"bob"},"state":"COMMENTED","body":"","submitted_at":"2026-01-02T00:00:00Z"}]"#,
            ),
            ("GET", "/api/v1/repos/acme/demo/pulls/3/reviews/11/comments") => json_response(
                r#"[{"id":22,"body":"Fix this","path":"src/main.rs","line":10,"user":{"login":"bob"},"created_at":"2026-01-02T00:00:00Z"}]"#,
            ),
            ("POST", "/api/v1/repos/acme/demo/pulls/3/reviews/11/comments") => {
                json_response(r#"{"id":23,"body":"Done","user":{"login":"alice"}}"#)
            }
            _ => "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into(),
        }
    })
    .await;
    let http = reqwest::Client::new();

    let gitlab = GitlabAdapter::new();
    let gl_account = account_for(&base, "gitlab");
    assert_eq!(
        gitlab
            .issue_subscription(&http, &gl_account, "test-token", "group/project", 4)
            .await
            .unwrap(),
        Some(true)
    );
    gitlab
        .set_issue_subscription(&http, &gl_account, "test-token", "group/project", 4, false)
        .await
        .unwrap();
    let _ = gitlab
        .list_pull_requests(&http, &gl_account, "test-token", "group/project")
        .await
        .unwrap();
    assert_eq!(
        gitlab
            .issue_subscription(&http, &gl_account, "test-token", "group/project", 5)
            .await
            .unwrap(),
        Some(false)
    );
    gitlab
        .set_issue_subscription(&http, &gl_account, "test-token", "group/project", 5, true)
        .await
        .unwrap();

    let codeberg = CodebergAdapter::new();
    let cb_account = account_for(&base, "codeberg");
    assert_eq!(
        codeberg
            .issue_subscription(&http, &cb_account, "test-token", "acme/demo", 4)
            .await
            .unwrap(),
        Some(true)
    );
    codeberg
        .set_issue_subscription(&http, &cb_account, "test-token", "acme/demo", 4, true)
        .await
        .unwrap();
    codeberg
        .set_issue_subscription(&http, &cb_account, "test-token", "acme/demo", 4, false)
        .await
        .unwrap();

    let threads = codeberg
        .pull_request_review_threads(&http, &cb_account, "test-token", "acme/demo", 3)
        .await
        .unwrap();
    assert_eq!(threads.len(), 1);
    assert_eq!(threads[0].id, "11");
    assert_eq!(threads[0].path, "src/main.rs");
    assert_eq!(threads[0].line, Some(10));
    assert!(!threads[0].resolvable);
    assert_eq!(threads[0].resolved, None);
    assert_eq!(threads[0].comments.len(), 1);
    assert_eq!(threads[0].comments[0].author, "bob");
    assert_eq!(threads[0].comments[0].body, "Fix this");
    assert!(threads[0].comments[0].id.is_empty());
    codeberg
        .reply_review_thread(
            &http,
            &cb_account,
            "test-token",
            "acme/demo",
            3,
            "11",
            "Done",
        )
        .await
        .unwrap();

    let jobs = codeberg
        .pull_request_jobs(&http, &cb_account, "test-token", "acme/demo", 3)
        .await
        .unwrap();
    assert_eq!(jobs.len(), 2);
    assert_eq!(jobs[0].name, "test");
    assert_eq!(jobs[0].state, "failure");
    assert_eq!(jobs[0].description, "CI · failure");
    assert_eq!(jobs[1].name, "lint");
    assert_eq!(jobs[1].state, "pending");
    assert_eq!(jobs[1].description, "Lint · running");

    let logs = codeberg
        .pull_request_check_logs(&http, &cb_account, "test-token", "acme/demo", 3)
        .await
        .unwrap();
    assert!(logs.contains("== test [completed failure] =="));
    assert!(logs.contains("test failed"));
    codeberg
        .rerun_failed_checks(&http, &cb_account, "test-token", "acme/demo", 3)
        .await
        .unwrap();
    codeberg
        .cancel_checks(&http, &cb_account, "test-token", "acme/demo", 3)
        .await
        .unwrap();

    let requests = requests.lock().unwrap();
    assert!(requests.iter().any(|request| {
        request.starts_with("POST /api/v4/projects/group%2Fproject/issues/4/unsubscribe")
    }));
    assert!(requests.iter().any(|request| {
        request.starts_with("POST /api/v4/projects/group%2Fproject/merge_requests/5/subscribe")
    }));
    assert!(requests.iter().any(|request| {
        request.starts_with("PUT /api/v1/repos/acme/demo/issues/4/subscriptions/alice")
    }));
    assert!(requests.iter().any(|request| {
        request.starts_with("DELETE /api/v1/repos/acme/demo/issues/4/subscriptions/alice")
    }));
    assert!(requests.iter().any(|request| {
        request.starts_with("POST /api/v1/repos/acme/demo/pulls/3/reviews/11/comments")
            && request.contains("\"body\":\"Done\"")
            && request.contains("\"path\":\"src/main.rs\"")
            && request.contains("\"new_position\":10")
    }));
    assert!(requests.iter().any(|request| {
        request.starts_with("POST /api/v1/repos/acme/demo/actions/runs/100/rerun")
    }));
    assert!(requests.iter().any(|request| {
        request.starts_with("POST /api/v1/repos/acme/demo/actions/runs/101/cancel")
    }));
}

#[tokio::test]
async fn adapters_rename_and_transfer_repositories() {
    let requests = Arc::new(Mutex::new(Vec::<String>::new()));
    let seen = Arc::clone(&requests);
    let base = serve(move |request| {
        let first = request.lines().next().unwrap_or_default().to_owned();
        let method = first.split_whitespace().next().unwrap_or_default();
        let target = first.split_whitespace().nth(1).unwrap_or_default().to_owned();
        seen.lock().unwrap().push(request.clone());
        match (method, target.as_str()) {
            ("PATCH", "/api/v3/repos/acme/demo") => json_response(
                r#"{"full_name":"acme/renamed","description":"Updated","private":false,"fork":false,"default_branch":"main","html_url":"https://github.com/acme/renamed"}"#,
            ),
            ("POST", "/api/v3/repos/acme/renamed/transfer") => {
                "HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into()
            }
            ("GET", "/api/v3/repos/neworg/renamed") => json_response(
                r#"{"full_name":"neworg/renamed","description":"Updated","private":false,"fork":false,"default_branch":"main","html_url":"https://github.com/neworg/renamed"}"#,
            ),
            ("PUT", "/api/v4/projects/group%2Fproject") => json_response(
                r#"{"id":7,"path_with_namespace":"neworg/renamed","description":"Updated","topics":[],"archived":false,"web_url":"http://gitlab.test/neworg/renamed"}"#,
            ),
            ("GET", target)
                if target.starts_with("/api/v4/namespaces?search=neworg") =>
            {
                json_response(r#"[{"id":55,"full_path":"neworg"}]"#)
            }
            ("PATCH", "/api/v1/repos/acme/demo") => json_response(
                r#"{"full_name":"acme/renamed","description":"Updated","private":false,"fork":false,"default_branch":"main","html_url":"https://codeberg.org/acme/renamed"}"#,
            ),
            ("POST", "/api/v1/repos/acme/renamed/transfer") => {
                "HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into()
            }
            ("GET", "/api/v1/repos/neworg/renamed") => json_response(
                r#"{"full_name":"neworg/renamed","description":"Updated","private":false,"fork":false,"default_branch":"main","html_url":"https://codeberg.org/neworg/renamed"}"#,
            ),
            _ => "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into(),
        }
    })
    .await;
    let http = reqwest::Client::new();
    let update = RepoSettingsUpdate {
        description: Some("Updated".into()),
        homepage: Some(String::new()),
        topics: Vec::new(),
        archived: Some(false),
        default_branch: Some("main".into()),
        new_name: Some("renamed".into()),
        new_owner: Some("neworg".into()),
    };

    let github = GithubAdapter::new();
    let gh_account = account_for(&base, "github");
    let gh_repo = github
        .update_repo_settings(&http, &gh_account, "test-token", "acme/demo", &update)
        .await
        .unwrap();
    assert_eq!(gh_repo.full_name, "neworg/renamed");

    let gitlab = GitlabAdapter::new();
    let gl_account = account_for(&base, "gitlab");
    let gl_repo = gitlab
        .update_repo_settings(&http, &gl_account, "test-token", "group/project", &update)
        .await
        .unwrap();
    assert_eq!(gl_repo.full_name, "neworg/renamed");

    let codeberg = CodebergAdapter::new();
    let cb_account = account_for(&base, "codeberg");
    let cb_repo = codeberg
        .update_repo_settings(&http, &cb_account, "test-token", "acme/demo", &update)
        .await
        .unwrap();
    assert_eq!(cb_repo.full_name, "neworg/renamed");

    let requests = requests.lock().unwrap();
    assert!(requests.iter().any(|request| {
        request.starts_with("PATCH /api/v3/repos/acme/demo")
            && request.contains("\"name\":\"renamed\"")
    }));
    assert!(requests.iter().any(|request| {
        request.starts_with("POST /api/v3/repos/acme/renamed/transfer")
            && request.contains("\"new_owner\":\"neworg\"")
    }));
    assert!(requests.iter().any(|request| {
        request.starts_with("PUT /api/v4/projects/group%2Fproject")
            && request.contains("\"name\":\"renamed\"")
            && request.contains("\"path\":\"renamed\"")
            && request.contains("\"namespace_id\":55")
    }));
    assert!(requests.iter().any(|request| {
        request.starts_with("PATCH /api/v1/repos/acme/demo")
            && request.contains("\"name\":\"renamed\"")
    }));
    assert!(requests.iter().any(|request| {
        request.starts_with("POST /api/v1/repos/acme/renamed/transfer")
            && request.contains("\"new_owner\":\"neworg\"")
    }));
}

#[tokio::test]
async fn gitlab_nested_groups_encode_full_project_path() {
    let requests = Arc::new(Mutex::new(Vec::<String>::new()));
    let seen = Arc::clone(&requests);
    let base = serve(move |request| {
        let first = request.lines().next().unwrap_or_default().to_owned();
        let method = first.split_whitespace().next().unwrap_or_default();
        let target = first.split_whitespace().nth(1).unwrap_or_default().to_owned();
        seen.lock().unwrap().push(request.clone());
        if method == "GET"
            && target.starts_with("/api/v4/projects/group%2Fsubgroup%2Fproject/issues")
        {
            json_response(
                r#"[{"id":1,"iid":2,"title":"Nested issue","state":"opened","author":{"id":1,"username":"alice"},"web_url":"http://gitlab.test/group/subgroup/project/-/issues/2"}]"#,
            )
        } else if method == "PUT"
            && target == "/api/v4/projects/group%2Fsubgroup%2Fproject"
        {
            json_response(
                r#"{"id":8,"path_with_namespace":"group/subgroup/project","description":"Nested","topics":[],"archived":false,"web_url":"http://gitlab.test/group/subgroup/project"}"#,
            )
        } else {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into()
        }
    })
    .await;
    let http = reqwest::Client::new();
    let account = account_for(&base, "gitlab");
    let adapter = GitlabAdapter::new();

    let issues = adapter
        .list_issues(&http, &account, "test-token", "group/subgroup/project")
        .await
        .unwrap();
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0].repo_full_name.as_ref(), "group/subgroup/project");

    let update = RepoSettingsUpdate {
        description: Some("Nested".into()),
        homepage: None,
        topics: Vec::new(),
        archived: Some(false),
        default_branch: None,
        new_name: None,
        new_owner: None,
    };
    let repo = adapter
        .update_repo_settings(
            &http,
            &account,
            "test-token",
            "group/subgroup/project",
            &update,
        )
        .await
        .unwrap();
    assert_eq!(repo.full_name, "group/subgroup/project");

    let requests = requests.lock().unwrap();
    assert!(requests.iter().any(|request| {
        request.starts_with("GET /api/v4/projects/group%2Fsubgroup%2Fproject/issues")
    }));
    assert!(
        requests.iter().any(|request| {
            request.starts_with("PUT /api/v4/projects/group%2Fsubgroup%2Fproject")
        })
    );
}

#[tokio::test]
async fn adapters_load_git_tags_even_without_releases() {
    let base = serve(|request| {
        let first = request.lines().next().unwrap_or_default().to_owned();
        let target = first.split_whitespace().nth(1).unwrap_or_default().to_owned();
        if target.starts_with("/api/v3/repos/acme/demo/tags") {
            json_response(
                r#"[{"name":"v1.0.0","commit":{"sha":"abc123"},"zipball_url":"https://example.test/zip","tarball_url":"https://example.test/tar"}]"#,
            )
        } else if target.starts_with("/api/v4/projects/group%2Fproject/repository/tags") {
            json_response(
                r#"[{"name":"v1.0.0","target":"abc123","message":"Release note","commit":{"id":"abc123","title":"Initial","created_at":"2026-01-02T00:00:00Z","web_url":"http://gitlab.test/group/project/-/commit/abc123"}}]"#,
            )
        } else if target.starts_with("/api/v1/repos/acme/demo/tags") {
            json_response(
                r#"[{"name":"v1.0.0","commit":{"sha":"abc123","message":"Initial\n\nbody","created_at":"2026-01-02T00:00:00Z"},"zipball_url":"https://codeberg.org/zip","tarball_url":"https://codeberg.org/tar"}]"#,
            )
        } else {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into()
        }
    })
    .await;
    let http = reqwest::Client::new();

    let github = GithubAdapter::new();
    let gh_account = account_for(&base, "github");
    let gh_tags = github
        .repo_tags(&http, &gh_account, "test-token", "acme/demo")
        .await
        .unwrap();
    assert_eq!(gh_tags.len(), 1);
    assert_eq!(gh_tags[0].name, "v1.0.0");
    assert_eq!(gh_tags[0].commit_sha.as_deref(), Some("abc123"));
    assert!(
        gh_tags[0]
            .html_url
            .as_deref()
            .is_some_and(|url| url.ends_with("/acme/demo/tree/v1.0.0"))
    );
    assert_eq!(
        gh_tags[0].zip_url.as_deref(),
        Some("https://example.test/zip")
    );

    let gitlab = GitlabAdapter::new();
    let gl_account = account_for(&base, "gitlab");
    let gl_tags = gitlab
        .repo_tags(&http, &gl_account, "test-token", "group/project")
        .await
        .unwrap();
    assert_eq!(gl_tags.len(), 1);
    assert_eq!(gl_tags[0].name, "v1.0.0");
    assert_eq!(gl_tags[0].commit_sha.as_deref(), Some("abc123"));
    assert_eq!(gl_tags[0].commit_title.as_deref(), Some("Initial"));
    assert_eq!(
        gl_tags[0].html_url.as_deref(),
        Some("http://gitlab.test/group/project/-/commit/abc123")
    );
    assert!(gl_tags[0].created_at.is_some());
    assert!(
        gl_tags[0]
            .zip_url
            .as_deref()
            .is_some_and(|url| url.contains("archive.zip?sha=v1.0.0"))
    );

    let codeberg = CodebergAdapter::new();
    let cb_account = account_for(&base, "codeberg");
    let cb_tags = codeberg
        .repo_tags(&http, &cb_account, "test-token", "acme/demo")
        .await
        .unwrap();
    assert_eq!(cb_tags.len(), 1);
    assert_eq!(cb_tags[0].name, "v1.0.0");
    assert_eq!(cb_tags[0].commit_sha.as_deref(), Some("abc123"));
    assert_eq!(cb_tags[0].commit_title.as_deref(), Some("Initial"));
    assert!(
        cb_tags[0]
            .html_url
            .as_deref()
            .is_some_and(|url| url.ends_with("/acme/demo/src/tag/v1.0.0"))
    );
}

#[tokio::test]
async fn adapters_load_per_commit_ci_checks() {
    let base = serve(|request| {
        let first = request.lines().next().unwrap_or_default().to_owned();
        let target = first.split_whitespace().nth(1).unwrap_or_default().to_owned();
        if target.starts_with("/api/v3/repos/acme/demo/commits/abc123/check-runs") {
            json_response(
                r#"{"check_runs":[{"name":"test","status":"completed","conclusion":"failure","output":{"title":"Tests failed"},"html_url":"https://github.com/acme/demo/runs/1"}]}"#,
            )
        } else if target.starts_with("/api/v3/repos/acme/demo/commits/abc123/status") {
            json_response(
                r#"{"statuses":[{"context":"deploy","state":"pending","description":"waiting","target_url":"https://example.test/deploy"}]}"#,
            )
        } else if target.starts_with(
            "/api/v4/projects/group%2Fproject/repository/commits/abc123/statuses",
        ) {
            json_response(
                r#"[{"name":"test","status":"failed","description":"job failed","target_url":"http://gitlab.test/job/1"},{"name":"lint","status":"success","target_url":null}]"#,
            )
        } else if target == "/api/v1/repos/acme/demo/commits/abc123/status" {
            json_response(
                r#"{"statuses":[{"context":"ci/build","status":"success","description":"built","target_url":"https://codeberg.org/actions/1"}]}"#,
            )
        } else {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into()
        }
    })
    .await;
    let http = reqwest::Client::new();

    let github = GithubAdapter::new();
    let gh_account = account_for(&base, "github");
    let gh_checks = github
        .commit_checks(&http, &gh_account, "test-token", "acme/demo", "abc123")
        .await
        .unwrap();
    assert_eq!(gh_checks.len(), 2);
    assert_eq!(gh_checks[0].name, "test");
    assert_eq!(gh_checks[0].state, "failure");
    assert_eq!(gh_checks[0].description, "Tests failed");
    assert_eq!(gh_checks[1].name, "deploy");
    assert_eq!(gh_checks[1].state, "pending");

    let gitlab = GitlabAdapter::new();
    let gl_account = account_for(&base, "gitlab");
    let gl_checks = gitlab
        .commit_checks(&http, &gl_account, "test-token", "group/project", "abc123")
        .await
        .unwrap();
    assert_eq!(gl_checks.len(), 2);
    assert_eq!(gl_checks[0].name, "test");
    assert_eq!(gl_checks[0].state, "failure");
    assert_eq!(gl_checks[1].state, "success");

    let codeberg = CodebergAdapter::new();
    let cb_account = account_for(&base, "codeberg");
    let cb_checks = codeberg
        .commit_checks(&http, &cb_account, "test-token", "acme/demo", "abc123")
        .await
        .unwrap();
    assert_eq!(cb_checks.len(), 1);
    assert_eq!(cb_checks[0].name, "ci/build");
    assert_eq!(cb_checks[0].state, "success");
}

#[tokio::test]
async fn adapters_search_issues_inside_one_repository() {
    let requests = Arc::new(Mutex::new(Vec::<String>::new()));
    let seen = Arc::clone(&requests);
    let base = serve(move |request| {
        let first = request.lines().next().unwrap_or_default().to_owned();
        let target = first.split_whitespace().nth(1).unwrap_or_default().to_owned();
        seen.lock().unwrap().push(request.clone());
        if target.starts_with("/api/v3/search/issues") && target.contains("repo%3Aacme%2Fdemo") {
            json_response(
                r#"{"items":[{"html_url":"https://github.com/acme/demo/issues/7","number":7,"title":"Repo issue","state":"open","repository_url":"https://api.github.com/repos/acme/demo","user":{"login":"alice"}}]}"#,
            )
        } else if target.starts_with("/api/v4/projects/group%2Fproject/search")
            && target.contains("scope=issues")
        {
            json_response(
                r#"[{"iid":3,"title":"GitLab issue","state":"opened","web_url":"http://gitlab.test/group/project/-/issues/3","author":{"username":"bob"}}]"#,
            )
        } else if target.starts_with("/api/v4/projects/group%2Fproject/search") {
            json_response("[]")
        } else if target.starts_with("/api/v1/repos/acme/demo/issues")
            && target.contains("type=issues")
        {
            json_response(
                r#"[{"number":4,"title":"Forgejo issue","body":null,"state":"open","user":{"login":"carol"},"html_url":"https://codeberg.org/acme/demo/issues/4"}]"#,
            )
        } else if target.starts_with("/api/v1/repos/acme/demo/issues") {
            json_response("[]")
        } else {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into()
        }
    })
    .await;
    let http = reqwest::Client::new();

    let github = GithubAdapter::new();
    let gh_account = account_for(&base, "github");
    let gh_hits = github
        .search_repo_items(&http, &gh_account, "test-token", "acme/demo", "bug", 5)
        .await
        .unwrap();
    assert_eq!(gh_hits.len(), 1);
    assert_eq!(gh_hits[0].title, "Repo issue");
    assert_eq!(gh_hits[0].repo_full_name, "acme/demo");
    assert_eq!(gh_hits[0].author, "alice");

    let gitlab = GitlabAdapter::new();
    let gl_account = account_for(&base, "gitlab");
    let gl_hits = gitlab
        .search_repo_items(&http, &gl_account, "test-token", "group/project", "bug", 5)
        .await
        .unwrap();
    assert_eq!(gl_hits.len(), 1);
    assert_eq!(gl_hits[0].title, "GitLab issue");
    assert_eq!(gl_hits[0].kind, "issue");
    assert_eq!(gl_hits[0].author, "bob");

    let codeberg = CodebergAdapter::new();
    let cb_account = account_for(&base, "codeberg");
    let cb_hits = codeberg
        .search_repo_items(&http, &cb_account, "test-token", "acme/demo", "bug", 5)
        .await
        .unwrap();
    assert_eq!(cb_hits.len(), 1);
    assert_eq!(cb_hits[0].title, "Forgejo issue");
    assert_eq!(cb_hits[0].author, "carol");

    let requests = requests.lock().unwrap();
    assert!(requests.iter().any(|request| {
        request.starts_with("GET /api/v3/search/issues")
            && request.contains("repo%3Aacme%2Fdemo")
            && request.contains("bug")
    }));
    assert!(requests.iter().any(|request| {
        request.starts_with("GET /api/v1/repos/acme/demo/issues")
            && request.contains("type=pulls")
            && request.contains("q=bug")
    }));
}

#[tokio::test]
async fn adapters_report_missing_repo_in_scoped_search() {
    let base = serve(|request| {
        let first = request.lines().next().unwrap_or_default().to_owned();
        let target = first.split_whitespace().nth(1).unwrap_or_default().to_owned();
        if target.starts_with("/api/v3/search/issues") {
            "HTTP/1.1 422 Unprocessable Entity\r\nContent-Type: application/json\r\nContent-Length: 80\r\nConnection: close\r\n\r\n{\"message\":\"Validation Failed\",\"errors\":[{\"resource\":\"Search\",\"field\":\"q\",\"code\":\"invalid\"}]}".into()
        } else if target.starts_with("/api/v4/projects/group%2Fproject") {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into()
        } else {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into()
        }
    })
    .await;
    let http = reqwest::Client::new();

    let github = GithubAdapter::new();
    let gh_account = account_for(&base, "github");
    let gh_err = github
        .search_repo_items(&http, &gh_account, "test-token", "acme/relay", "", 5)
        .await
        .unwrap_err();
    assert!(
        gh_err
            .to_string()
            .contains("not found or is not accessible")
    );
    assert!(!gh_err.to_string().contains("Validation Failed"));

    let gitlab = GitlabAdapter::new();
    let gl_account = account_for(&base, "gitlab");
    let gl_err = gitlab
        .search_repo_items(&http, &gl_account, "test-token", "group/project", "", 5)
        .await
        .unwrap_err();
    assert!(
        gl_err
            .to_string()
            .contains("not found or is not accessible")
    );

    let codeberg = CodebergAdapter::new();
    let cb_account = account_for(&base, "codeberg");
    let cb_err = codeberg
        .search_repo_items(&http, &cb_account, "test-token", "acme/relay", "", 5)
        .await
        .unwrap_err();
    assert!(
        cb_err
            .to_string()
            .contains("not found or is not accessible")
    );
}
