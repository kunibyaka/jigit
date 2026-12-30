//! Pluggable forge adapters.
//!
//! To add a new backend (GitLab, generic Gitea/Forgejo, Bitbucket, ...):
//! implement [`ForgeAdapter`] in a new module and register it in
//! [`ForgeRegistry::with_defaults`] (or at runtime via [`ForgeRegistry::register`]).
//! No changes to `model.rs`, `storage.rs`, or `ui/` are required.

pub mod codeberg;
pub mod github;

use crate::model::{
    Account, ForgeCapabilities, ForgeKind, Issue, Notification, PullRequest, RemoteUser, Repo,
};
use async_trait::async_trait;
use reqwest::{Client, header};
use std::collections::HashMap;
use std::sync::Arc;
use thiserror::Error;

pub const USER_AGENT: &str = concat!("jigit/", env!("CARGO_PKG_VERSION"));

#[derive(Debug, Error)]
pub enum ForgeError {
    #[error("unsupported forge: {0}")]
    Unsupported(String),
    #[error("HTTP error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("forge returned {status}: {message}")]
    Api { status: u16, message: String },
}

/// The contract every backend fulfills. Adapters translate between their
/// forge's REST API and Jigit's normalized domain types.
#[async_trait]
pub trait ForgeAdapter: Send + Sync {
    fn kind(&self) -> &str;
    fn label(&self) -> &'static str;
    fn default_host(&self) -> &'static str;
    fn capabilities(&self) -> ForgeCapabilities;

    /// Normalized REST API root for a host.
    fn api_base(&self, host: &str) -> String;

    /// Normalized Authorization header value for personal access tokens.
    fn auth_header(&self, token: &str) -> String;

    async fn verify(
        &self,
        http: &Client,
        host: &str,
        token: &str,
    ) -> Result<RemoteUser, ForgeError>;

    async fn list_repos(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
    ) -> Result<Vec<Repo>, ForgeError>;

    async fn list_notifications(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
    ) -> Result<Vec<Notification>, ForgeError>;

    async fn create_issue(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        title: &str,
        body: &str,
    ) -> Result<Issue, ForgeError>;

    #[allow(clippy::too_many_arguments)]
    async fn create_pull_request(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        title: &str,
        body: &str,
        head: &str,
        base: &str,
        draft: bool,
    ) -> Result<PullRequest, ForgeError>;

    async fn mark_notification_read(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        notification_id: &str,
    ) -> Result<(), ForgeError>;
}

/// Registry of available adapters. Open for extension, closed for modification.
#[derive(Clone, Default)]
pub struct ForgeRegistry {
    adapters: Arc<HashMap<String, Arc<dyn ForgeAdapter>>>,
}

impl ForgeRegistry {
    pub fn with_defaults() -> Self {
        let mut registry = Self::default();
        registry.register(github::GithubAdapter::new());
        registry.register(codeberg::CodebergAdapter::new());
        registry
    }

    pub fn register<A: ForgeAdapter + 'static>(&mut self, adapter: A) {
        let map = Arc::make_mut(&mut self.adapters);
        map.insert(adapter.kind().to_owned(), Arc::new(adapter));
    }

    pub fn get(&self, kind: &ForgeKind) -> Option<Arc<dyn ForgeAdapter>> {
        self.adapters.get(kind.as_str()).cloned()
    }

    pub fn kinds(&self) -> Vec<String> {
        let mut kinds: Vec<String> = self.adapters.keys().cloned().collect();
        kinds.sort();
        kinds
    }

    pub fn adapter_for(&self, kind: &ForgeKind) -> Result<Arc<dyn ForgeAdapter>, ForgeError> {
        self.get(kind)
            .ok_or_else(|| ForgeError::Unsupported(kind.to_string()))
    }
}

/// Build the shared HTTP client used by all adapters.
pub fn http_client() -> Result<Client, ForgeError> {
    Client::builder()
        .user_agent(USER_AGENT)
        .timeout(std::time::Duration::from_secs(25))
        .build()
        .map_err(ForgeError::Http)
}

/// Apply an adapter's auth header to a request builder.
pub fn with_auth(
    builder: reqwest::RequestBuilder,
    token: &str,
    adapter: &dyn ForgeAdapter,
) -> reqwest::RequestBuilder {
    builder
        .header(header::AUTHORIZATION, adapter.auth_header(token))
        .header(header::USER_AGENT, USER_AGENT)
}

/// Check a response and turn non-success statuses into readable errors.
pub async fn check_response(response: reqwest::Response) -> Result<reqwest::Response, ForgeError> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    let message = response
        .text()
        .await
        .unwrap_or_default()
        .chars()
        .take(300)
        .collect();
    Err(ForgeError::Api {
        status: status.as_u16(),
        message,
    })
}

/// Normalize a host entered by the user (strip scheme and trailing slash).
pub fn normalize_host(host: &str, default_host: &str) -> String {
    let trimmed = host.trim().trim_end_matches('/');
    let without_scheme = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .unwrap_or(trimmed);
    if without_scheme.is_empty() {
        default_host.to_owned()
    } else {
        without_scheme.to_ascii_lowercase()
    }
}

/// Split `owner/repo` into its two parts, returning an API error if malformed.
pub fn split_repo(full_name: &str) -> Result<(&str, &str), ForgeError> {
    let mut parts = full_name.trim().split('/');
    let owner = parts.next().unwrap_or_default();
    let repo = parts.next().unwrap_or_default();
    if owner.is_empty() || repo.is_empty() || parts.next().is_some() {
        return Err(ForgeError::Api {
            status: 400,
            message: format!("invalid repository name '{full_name}', expected owner/repo"),
        });
    }
    Ok((owner, repo))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_has_github_and_codeberg() {
        let registry = ForgeRegistry::with_defaults();
        assert_eq!(registry.kinds(), vec!["codeberg", "github"]);
        assert!(registry.get(&ForgeKind::GITHUB.into()).is_some());
        assert!(registry.get(&ForgeKind::CODEBERG.into()).is_some());
        assert!(registry.get(&"gitlab".into()).is_none());
    }

    #[test]
    fn host_and_repo_normalization() {
        assert_eq!(
            normalize_host("https://GitHub.com/", "github.com"),
            "github.com"
        );
        assert_eq!(normalize_host("  ", "codeberg.org"), "codeberg.org");
        assert_eq!(split_repo("owner/repo").unwrap(), ("owner", "repo"));
        assert!(split_repo("no-slash").is_err());
        assert!(split_repo("a/b/c").is_err());
    }
}
