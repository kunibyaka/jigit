//! OAuth helpers for signing in without pasting a personal access token.
//!
//! GitHub uses the Device Authorization Grant (RFC 8628). Forgejo/Codeberg uses
//! the Authorization Code flow with PKCE (RFC 7636) and a loopback redirect.
//! Both flows are driven from the worker thread; the UI only displays codes and
//! prompts.

use crate::forge::{ForgeError, check_response, normalize_host, send_with_retry};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use rand::RngCore;
use reqwest::Client;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

pub const GITHUB_SCOPES: &str = "repo read:user notifications";
pub const FORGEJO_SCOPES: &str =
    "read:user read:repository read:notification write:issue write:repository";
pub const GITHUB_DEVICE_GRANT: &str = "urn:ietf:params:oauth:grant-type:device_code";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceCodeInfo {
    pub user_code: String,
    pub verification_uri: String,
    pub expires_in: u64,
    pub interval: u64,
}

#[derive(Debug, Deserialize)]
struct DeviceCodeResponse {
    device_code: Option<String>,
    user_code: Option<String>,
    verification_uri: Option<String>,
    expires_in: Option<u64>,
    interval: Option<u64>,
    error: Option<String>,
    error_description: Option<String>,
}

#[derive(Debug, Deserialize)]
struct TokenResponse {
    access_token: Option<String>,
    refresh_token: Option<String>,
    expires_in: Option<u64>,
    error: Option<String>,
    error_description: Option<String>,
}

/// Tokens returned by the Forgejo/Codeberg Authorization Code + PKCE flow.
#[derive(Clone, Debug)]
pub struct ForgejoTokens {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_in: Option<u64>,
}

fn parse_forgejo_tokens(raw: TokenResponse) -> Result<ForgejoTokens, ForgeError> {
    if let Some(error) = raw.error.as_deref() {
        return Err(ForgeError::OAuth(error_detail(
            error,
            raw.error_description.as_deref(),
        )));
    }
    let access_token = raw
        .access_token
        .filter(|token| !token.is_empty())
        .ok_or_else(|| {
            ForgeError::OAuth("token response did not include an access token".into())
        })?;
    Ok(ForgejoTokens {
        access_token,
        refresh_token: raw.refresh_token.filter(|token| !token.is_empty()),
        expires_in: raw.expires_in,
    })
}

fn error_detail(error: &str, description: Option<&str>) -> String {
    match description.filter(|text| !text.is_empty()) {
        Some(description) => format!("{error}: {description}"),
        None => error.to_owned(),
    }
}

fn oauth_base(host: &str, default_host: &str) -> String {
    let host = normalize_host(host, default_host);
    if host.starts_with("127.0.0.1") || host.starts_with("localhost") {
        format!("http://{host}")
    } else {
        format!("https://{host}")
    }
}

/// Request a GitHub device code and return the public prompt together with the
/// private `device_code` used for polling.
pub async fn start_github_device_flow(
    http: &Client,
    host: &str,
    client_id: &str,
) -> Result<(DeviceCodeInfo, String), ForgeError> {
    let client_id = client_id.trim();
    if client_id.is_empty() {
        return Err(ForgeError::OAuth("client ID is empty".into()));
    }
    let url = format!("{}/login/device/code", oauth_base(host, "github.com"));
    let params = [("client_id", client_id), ("scope", GITHUB_SCOPES)];
    let response = http
        .post(&url)
        .header(reqwest::header::ACCEPT, "application/json")
        .form(&params)
        .send()
        .await?;
    let response = check_response(response).await?;
    let raw: DeviceCodeResponse = response.json().await?;
    if let Some(error) = raw.error.as_deref() {
        return Err(ForgeError::OAuth(error_detail(
            error,
            raw.error_description.as_deref(),
        )));
    }
    let device_code = raw
        .device_code
        .ok_or_else(|| ForgeError::OAuth("device code response is missing device_code".into()))?;
    let user_code = raw
        .user_code
        .ok_or_else(|| ForgeError::OAuth("device code response is missing user_code".into()))?;
    let verification_uri = raw.verification_uri.ok_or_else(|| {
        ForgeError::OAuth("device code response is missing verification_uri".into())
    })?;
    let info = DeviceCodeInfo {
        user_code,
        verification_uri,
        expires_in: raw.expires_in.unwrap_or(900),
        interval: raw.interval.unwrap_or(5).max(1),
    };
    Ok((info, device_code))
}

/// Poll GitHub's token endpoint until the user approves or denies the device.
pub async fn poll_github_device_token(
    http: &Client,
    host: &str,
    client_id: &str,
    device_code: &str,
    interval: u64,
    expires_in: u64,
) -> Result<String, ForgeError> {
    let url = format!(
        "{}/login/oauth/access_token",
        oauth_base(host, "github.com")
    );
    let params = [
        ("client_id", client_id),
        ("device_code", device_code),
        ("grant_type", GITHUB_DEVICE_GRANT),
    ];
    let started = Instant::now();
    let mut interval = interval.max(1);
    loop {
        if started.elapsed() >= Duration::from_secs(expires_in.max(1)) {
            return Err(ForgeError::OAuth(
                "device authorization expired before it was approved".into(),
            ));
        }
        let response = send_with_retry(|| {
            http.post(&url)
                .header(reqwest::header::ACCEPT, "application/json")
                .form(&params)
        })
        .await?;
        let raw: TokenResponse = response.json().await?;
        if let Some(token) = raw.access_token.filter(|token| !token.is_empty()) {
            return Ok(token);
        }
        match raw.error.as_deref() {
            Some("authorization_pending") => {}
            Some("slow_down") => interval += 5,
            Some("expired_token") => {
                return Err(ForgeError::OAuth("device code expired".into()));
            }
            Some("access_denied") => {
                return Err(ForgeError::OAuth("access was denied".into()));
            }
            Some(other) => {
                return Err(ForgeError::OAuth(error_detail(
                    other,
                    raw.error_description.as_deref(),
                )));
            }
            None => {
                return Err(ForgeError::OAuth(
                    "token response did not include an access token".into(),
                ));
            }
        }
        tokio::time::sleep(Duration::from_secs(interval)).await;
    }
}

/// Generate a PKCE verifier/challenge pair (S256).
pub fn pkce_pair() -> (String, String) {
    let mut bytes = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    let verifier = URL_SAFE_NO_PAD.encode(bytes);
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    (verifier, challenge)
}

/// Random opaque value used as the OAuth `state` parameter.
pub fn random_state() -> String {
    let mut bytes = [0u8; 24];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

/// Build the Forgejo/Codeberg authorization URL for the Authorization Code +
/// PKCE flow.
pub fn forgejo_authorize_url(
    host: &str,
    client_id: &str,
    redirect_uri: &str,
    state: &str,
    code_challenge: &str,
) -> Result<String, ForgeError> {
    let base = format!("{}/login/oauth/authorize", oauth_base(host, "codeberg.org"));
    let mut url = reqwest::Url::parse(&base)
        .map_err(|err| ForgeError::OAuth(format!("invalid authorization URL: {err}")))?;
    url.query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", client_id)
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("scope", FORGEJO_SCOPES)
        .append_pair("state", state)
        .append_pair("code_challenge", code_challenge)
        .append_pair("code_challenge_method", "S256");
    Ok(url.to_string())
}

/// Exchange the authorization code for an access token using PKCE.
pub async fn exchange_forgejo_code(
    http: &Client,
    host: &str,
    client_id: &str,
    code: &str,
    redirect_uri: &str,
    code_verifier: &str,
) -> Result<ForgejoTokens, ForgeError> {
    let url = format!(
        "{}/login/oauth/access_token",
        oauth_base(host, "codeberg.org")
    );
    let params = [
        ("client_id", client_id),
        ("code", code),
        ("grant_type", "authorization_code"),
        ("redirect_uri", redirect_uri),
        ("code_verifier", code_verifier),
    ];
    let response = http
        .post(&url)
        .header(reqwest::header::ACCEPT, "application/json")
        .form(&params)
        .send()
        .await?;
    let response = check_response(response).await?;
    let raw: TokenResponse = response.json().await?;
    parse_forgejo_tokens(raw)
}

/// Use a stored refresh token to obtain a new Forgejo/Codeberg access token.
pub async fn refresh_forgejo_token(
    http: &Client,
    host: &str,
    client_id: &str,
    refresh_token: &str,
) -> Result<ForgejoTokens, ForgeError> {
    let url = format!(
        "{}/login/oauth/access_token",
        oauth_base(host, "codeberg.org")
    );
    let params = [
        ("client_id", client_id),
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh_token),
    ];
    let response = http
        .post(&url)
        .header(reqwest::header::ACCEPT, "application/json")
        .form(&params)
        .send()
        .await?;
    let response = check_response(response).await?;
    let raw: TokenResponse = response.json().await?;
    parse_forgejo_tokens(raw)
}

/// Bind the loopback callback listener. Returns the listener and the redirect
/// URI that must be registered with the OAuth application.
pub async fn bind_loopback(port: u16) -> Result<(TcpListener, String), ForgeError> {
    let listener = TcpListener::bind(("127.0.0.1", port))
        .await
        .map_err(|err| ForgeError::OAuth(format!("could not bind 127.0.0.1:{port}: {err}")))?;
    let port = listener
        .local_addr()
        .map_err(|err| ForgeError::OAuth(format!("could not read listener port: {err}")))?
        .port();
    Ok((listener, format!("http://127.0.0.1:{port}/callback")))
}

/// Wait for the browser redirect carrying `code` and verify `state`.
pub async fn wait_for_callback(
    listener: TcpListener,
    expected_state: &str,
    timeout: Duration,
) -> Result<String, ForgeError> {
    tokio::time::timeout(timeout, async {
        loop {
            let (mut stream, _) = listener.accept().await.map_err(|err| {
                ForgeError::OAuth(format!("loopback callback listener failed: {err}"))
            })?;
            let mut buffer = vec![0u8; 4096];
            let read = stream.read(&mut buffer).await.unwrap_or(0);
            let request = String::from_utf8_lossy(&buffer[..read]);
            let target = request
                .lines()
                .next()
                .and_then(|line| line.split_whitespace().nth(1))
                .unwrap_or_default();
            let mut code: Option<String> = None;
            let mut state: Option<String> = None;
            let mut error: Option<String> = None;
            if let Ok(url) = reqwest::Url::parse(&format!("http://localhost{target}")) {
                for (key, value) in url.query_pairs() {
                    match key.as_ref() {
                        "code" => code = Some(value.into_owned()),
                        "state" => state = Some(value.into_owned()),
                        "error" => error = Some(value.into_owned()),
                        _ => {}
                    }
                }
            }
            let failure = if let Some(error) = error {
                Some(format!("authorization failed: {error}"))
            } else if code.is_none() {
                Some("callback did not include a code".to_owned())
            } else if state.as_deref() != Some(expected_state) {
                Some("callback state did not match".to_owned())
            } else {
                None
            };
            let (status_line, body) = match &failure {
                Some(message) => (
                    "HTTP/1.1 400 Bad Request",
                    format!(
                        "<html><body><h1>Jigit login failed</h1><p>{message}</p>\
                         <p>You can close this tab and return to Jigit.</p></body></html>"
                    ),
                ),
                None => (
                    "HTTP/1.1 200 OK",
                    "<html><body><h1>Jigit login complete</h1>\
                     <p>You can close this tab and return to Jigit.</p></body></html>"
                        .to_owned(),
                ),
            };
            let response = format!(
                "{status_line}\r\nContent-Type: text/html; charset=utf-8\r\n\
                 Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes()).await;
            let _ = stream.shutdown().await;
            if let Some(failure) = failure {
                if failure.starts_with("authorization failed") {
                    return Err(ForgeError::OAuth(failure));
                }
                // Ignore unrelated requests (for example a favicon) or a bad state.
                continue;
            }
            if let Some(code) = code {
                return Ok(code);
            }
        }
    })
    .await
    .map_err(|_| ForgeError::OAuth("timed out waiting for browser authorization".into()))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_pair_is_url_safe_and_s256_matches() {
        let (verifier, challenge) = pkce_pair();
        assert!((43..=128).contains(&verifier.len()));
        assert!(
            verifier
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        );
        let expected = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        assert_eq!(challenge, expected);

        let (verifier2, _) = pkce_pair();
        assert_ne!(verifier, verifier2);
        assert_eq!(random_state().len(), 32);
    }

    #[test]
    fn authorize_url_encodes_parameters() {
        let url = forgejo_authorize_url(
            "codeberg.org",
            "client-1",
            "http://127.0.0.1:53682/callback",
            "state-1",
            "challenge-1",
        )
        .unwrap();
        assert!(url.starts_with("https://codeberg.org/login/oauth/authorize?"));
        assert!(url.contains("response_type=code"));
        assert!(url.contains("code_challenge_method=S256"));
        assert!(url.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A53682%2Fcallback"));
    }

    #[test]
    fn oauth_base_switches_to_http_for_loopback() {
        assert_eq!(
            oauth_base("127.0.0.1:8080", "github.com"),
            "http://127.0.0.1:8080"
        );
        assert_eq!(oauth_base("github.com", "github.com"), "https://github.com");
    }
}
