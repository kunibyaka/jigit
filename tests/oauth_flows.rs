//! OAuth helper tests against a tiny loopback HTTP server.

use jigit::forge::ForgeAdapter;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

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
                let mut buf = vec![0u8; 8192];
                let n = stream.read(&mut buf).await.unwrap_or(0);
                let request = String::from_utf8_lossy(&buf[..n]).to_string();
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

#[tokio::test]
async fn github_device_flow_polls_until_approved_then_verifies() {
    let token_calls = Arc::new(AtomicU32::new(0));
    let token_calls_handler = Arc::clone(&token_calls);
    let base = serve(move |request| {
        let lower = request.to_ascii_lowercase();
        if request.starts_with("POST /login/device/code") {
            assert!(lower.contains("client_id=client-123"));
            json_response(
                r#"{"device_code":"dev-123","user_code":"ABCD-1234","verification_uri":"https://github.com/login/device","expires_in":60,"interval":0}"#,
            )
        } else if request.starts_with("POST /login/oauth/access_token") {
            assert!(lower.contains("device_code=dev-123"));
            let call = token_calls_handler.fetch_add(1, Ordering::SeqCst);
            if call == 0 {
                json_response(r#"{"error":"authorization_pending"}"#)
            } else {
                json_response(r#"{"access_token":"gh-token","token_type":"bearer"}"#)
            }
        } else if request.starts_with("GET /api/v3/user") {
            assert!(lower.contains("authorization: bearer gh-token"));
            json_response(r#"{"login":"alice","name":"Alice","avatar_url":null}"#)
        } else {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
        }
    })
    .await;
    let host = base.trim_start_matches("http://").to_owned();
    let http = reqwest::Client::new();

    let (info, device_code) = jigit::oauth::start_github_device_flow(&http, &host, "client-123")
        .await
        .unwrap();
    assert_eq!(info.user_code, "ABCD-1234");
    assert_eq!(info.verification_uri, "https://github.com/login/device");
    assert_eq!(device_code, "dev-123");

    let token = jigit::oauth::poll_github_device_token(
        &http,
        &host,
        "client-123",
        &device_code,
        info.interval,
        info.expires_in,
    )
    .await
    .unwrap();
    assert_eq!(token, "gh-token");
    assert_eq!(token_calls.load(Ordering::SeqCst), 2);

    let adapter = jigit::forge::github::GithubAdapter::new();
    let user = adapter.verify(&http, &host, &token).await.unwrap();
    assert_eq!(user.username, "alice");
    assert_eq!(user.display_name.as_deref(), Some("Alice"));
}

#[tokio::test]
async fn github_device_flow_reports_denied_and_expired() {
    let base = serve(|request| {
        if request.starts_with("POST /login/oauth/access_token") {
            json_response(r#"{"error":"access_denied","error_description":"user said no"}"#)
        } else {
            json_response(r#"{"error":"bad_client","error_description":"wrong client id"}"#)
        }
    })
    .await;
    let host = base.trim_start_matches("http://").to_owned();
    let http = reqwest::Client::new();

    let err = jigit::oauth::poll_github_device_token(&http, &host, "id", "dev", 1, 60)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("access was denied"));

    let start_err = jigit::oauth::start_github_device_flow(&http, &host, "id")
        .await
        .unwrap_err();
    assert!(start_err.to_string().contains("bad_client"));
}

#[tokio::test]
async fn forgejo_token_exchange_and_loopback_callback() {
    let base = serve(|request| {
        if request.starts_with("POST /login/oauth/access_token") {
            let lower = request.to_ascii_lowercase();
            assert!(lower.contains("code=auth-code"));
            assert!(lower.contains("code_verifier=verifier-123"));
            assert!(lower.contains("redirect_uri=http%3a%2f%2f127.0.0.1"));
            json_response(
                r#"{"access_token":"forge-token","refresh_token":"refresh-1","expires_in":3600,"token_type":"bearer"}"#,
            )
        } else {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
        }
    })
    .await;
    let host = base.trim_start_matches("http://").to_owned();
    let http = reqwest::Client::new();

    let token = jigit::oauth::exchange_forgejo_code(
        &http,
        &host,
        "client-9",
        "auth-code",
        "http://127.0.0.1:53682/callback",
        "verifier-123",
    )
    .await
    .unwrap();
    assert_eq!(token.access_token, "forge-token");
    assert_eq!(token.refresh_token.as_deref(), Some("refresh-1"));
    assert_eq!(token.expires_in, Some(3600));

    let (listener, redirect_uri) = jigit::oauth::bind_loopback(0).await.unwrap();
    let waiter = tokio::spawn(async move {
        jigit::oauth::wait_for_callback(listener, "state-ok", Duration::from_secs(5)).await
    });
    tokio::time::sleep(Duration::from_millis(50)).await;

    let wrong_state = reqwest::get(format!("{redirect_uri}?code=auth-code&state=wrong"))
        .await
        .unwrap();
    assert_eq!(wrong_state.status(), 400);

    let ok = reqwest::get(format!("{redirect_uri}?code=auth-code&state=state-ok"))
        .await
        .unwrap();
    assert_eq!(ok.status(), 200);
    assert_eq!(waiter.await.unwrap().unwrap(), "auth-code");
}

#[tokio::test]
async fn forgejo_loopback_reports_provider_error() {
    let (listener, redirect_uri) = jigit::oauth::bind_loopback(0).await.unwrap();
    let waiter = tokio::spawn(async move {
        jigit::oauth::wait_for_callback(listener, "state-ok", Duration::from_secs(5)).await
    });
    tokio::time::sleep(Duration::from_millis(50)).await;

    let response = reqwest::get(format!("{redirect_uri}?error=access_denied&state=state-ok"))
        .await
        .unwrap();
    assert_eq!(response.status(), 400);
    let err = waiter.await.unwrap().unwrap_err();
    assert!(err.to_string().contains("access_denied"));
}

#[tokio::test]
async fn forgejo_refresh_token_flow_posts_refresh_grant() {
    let base = serve(|request| {
        if request.starts_with("POST /login/oauth/access_token") {
            let lower = request.to_ascii_lowercase();
            assert!(lower.contains("grant_type=refresh_token"));
            assert!(lower.contains("refresh_token=refresh-1"));
            assert!(lower.contains("client_id=client-9"));
            json_response(
                r#"{"access_token":"new-access","refresh_token":"refresh-2","expires_in":7200,"token_type":"bearer"}"#,
            )
        } else {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
        }
    })
    .await;
    let host = base.trim_start_matches("http://").to_owned();
    let http = reqwest::Client::new();
    let tokens = jigit::oauth::refresh_forgejo_token(&http, &host, "client-9", "refresh-1")
        .await
        .unwrap();
    assert_eq!(tokens.access_token, "new-access");
    assert_eq!(tokens.refresh_token.as_deref(), Some("refresh-2"));
    assert_eq!(tokens.expires_in, Some(7200));
}
