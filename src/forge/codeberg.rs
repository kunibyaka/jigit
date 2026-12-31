//! Codeberg / Forgejo REST API v1 adapter.
//!
//! Uses the same normalized domain types as the GitHub adapter while handling
//! Forgejo's distinct authorization header, field names, pagination, and
//! notification status semantics.

use crate::forge::{
    ForgeAdapter, ForgeError, ResponseCache, collect_offset_pages_cached, commit_summary,
    decode_file_content, decode_readme_content, item_update_payload, last_link_page,
    normalize_host, send_mutation_with_retry, send_with_retry, split_repo, with_auth,
};
use crate::intern::{intern, intern_opt_string, intern_string};
use crate::model::{
    Account, ActivityDay, CheckStatus, CiJob, Comment, CommitDetail, CommitDiffFile,
    CreateRepoRequest, ForgeCapabilities, GlobalSearchHit, Issue, ItemPage, ItemState, ItemUpdate,
    Label, LanguageStat, MergeMethod, Milestone, Notification, OwnerProfile, PullRequest, Reaction,
    ReleaseAsset, RemoteUser, Repo, RepoCommit, RepoEntry, RepoFile, RepoOverview, RepoPermissions,
    RepoReadme, RepoRelease, RepoSettingsUpdate, RepoTag, RepoUpstream, Review, ReviewCommentInput,
    ReviewEvent, ReviewThread, ReviewThreadComment, SubjectType, TimelineEvent, UserOverview,
    UserProfile,
};
use async_trait::async_trait;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use chrono::{DateTime, NaiveDate, Utc};
use futures_util::stream::{self, StreamExt};
use reqwest::{Client, Method, header};
use serde::Deserialize;
use serde_json::json;
use std::collections::BTreeMap;

pub struct CodebergAdapter {
    cache: ResponseCache,
    kind: &'static str,
    label: &'static str,
    default_host: &'static str,
}

impl CodebergAdapter {
    pub fn new() -> Self {
        Self {
            cache: ResponseCache::new(),
            kind: "codeberg",
            label: "Codeberg",
            default_host: "codeberg.org",
        }
    }

    pub fn with_cache(cache: ResponseCache) -> Self {
        Self {
            cache,
            ..Self::new()
        }
    }

    /// Generic Gitea instance using the same Gitea/Forgejo REST API family.
    pub fn gitea_with_cache(cache: ResponseCache) -> Self {
        Self {
            cache,
            kind: "gitea",
            label: "Gitea",
            default_host: "gitea.com",
        }
    }

    fn cached_get(
        &self,
        http: &Client,
        url: String,
        token: &str,
        etag: Option<&str>,
    ) -> reqwest::RequestBuilder {
        let request = self.request(http, Method::GET, url, token);
        match etag {
            Some(tag) => request.header(header::IF_NONE_MATCH, tag),
            None => request,
        }
    }

    fn request(
        &self,
        http: &Client,
        method: Method,
        url: String,
        token: &str,
    ) -> reqwest::RequestBuilder {
        with_auth(http.request(method, url), token, self).header(header::ACCEPT, "application/json")
    }

    fn owned_repo_url(&self, account: &Account, full_name: &str) -> Result<String, ForgeError> {
        let (owner, repo) = split_repo(full_name)?;
        Ok(format!(
            "{}/repos/{owner}/{repo}",
            self.api_base(&account.host)
        ))
    }

    async fn resolve_default_branch(
        &self,
        http: &Client,
        token: &str,
        repo_url: &str,
    ) -> Option<String> {
        let response =
            send_with_retry(|| self.request(http, Method::GET, repo_url.to_owned(), token))
                .await
                .ok()?;
        response
            .json::<CbRepoDetails>()
            .await
            .ok()
            .and_then(|info| info.default_branch)
    }

    async fn last_commit_for_path(
        &self,
        http: &Client,
        token: &str,
        repo_url: &str,
        branch: &str,
        path: &str,
    ) -> Option<RepoCommit> {
        let mut url = reqwest::Url::parse(&format!("{repo_url}/commits")).ok()?;
        url.query_pairs_mut()
            .append_pair("path", path)
            .append_pair("sha", branch)
            .append_pair("limit", "1");
        let response = send_with_retry(|| self.request(http, Method::GET, url.to_string(), token))
            .await
            .ok()?;
        let raw: Vec<CbCommitEntry> = response.json().await.ok()?;
        raw.into_iter().next().map(merge_commit)
    }
    async fn pr_head_sha(
        &self,
        http: &Client,
        _account: &Account,
        token: &str,
        repo_url: &str,
        number: u64,
    ) -> Result<Option<String>, ForgeError> {
        let url = format!("{repo_url}/pulls/{number}");
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await?;
        let raw: serde_json::Value = response.json().await?;
        Ok(raw
            .pointer("/head/sha")
            .and_then(|value| value.as_str())
            .filter(|sha| !sha.is_empty())
            .map(str::to_owned))
    }

    async fn action_runs(
        &self,
        http: &Client,
        _account: &Account,
        token: &str,
        repo_url: &str,
        head_sha: &str,
    ) -> Result<Vec<serde_json::Value>, ForgeError> {
        let mut url = reqwest::Url::parse(&format!("{repo_url}/actions/runs"))
            .map_err(|err| ForgeError::Unsupported(format!("invalid actions URL: {err}")))?;
        url.query_pairs_mut()
            .append_pair("head_sha", head_sha)
            .append_pair("limit", "5");
        let response =
            match send_with_retry(|| self.request(http, Method::GET, url.to_string(), token)).await
            {
                Ok(response) => response,
                Err(ForgeError::Api { status: 404, .. }) => return Ok(Vec::new()),
                Err(err) => return Err(err),
            };
        let raw: serde_json::Value = response.json().await.unwrap_or_default();
        if let Some(array) = raw.as_array() {
            Ok(array.clone())
        } else if let Some(array) = raw
            .get("workflow_runs")
            .or_else(|| raw.get("runs"))
            .and_then(|value| value.as_array())
        {
            Ok(array.clone())
        } else {
            Ok(Vec::new())
        }
    }

    async fn action_jobs(
        &self,
        http: &Client,
        _account: &Account,
        token: &str,
        repo_url: &str,
        run_id: u64,
    ) -> Result<Vec<serde_json::Value>, ForgeError> {
        let url = format!("{repo_url}/actions/runs/{run_id}/jobs?limit=100");
        let response =
            match send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await {
                Ok(response) => response,
                Err(ForgeError::Api { status: 404, .. }) => return Ok(Vec::new()),
                Err(err) => return Err(err),
            };
        let raw: serde_json::Value = response.json().await.unwrap_or_default();
        if let Some(array) = raw.as_array() {
            Ok(array.clone())
        } else if let Some(array) = raw
            .get("jobs")
            .or_else(|| raw.get("tasks"))
            .and_then(|value| value.as_array())
        {
            Ok(array.clone())
        } else {
            Ok(Vec::new())
        }
    }
}

impl Default for CodebergAdapter {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl ForgeAdapter for CodebergAdapter {
    fn kind(&self) -> &str {
        self.kind
    }

    fn label(&self) -> &'static str {
        self.label
    }

    fn default_host(&self) -> &'static str {
        self.default_host
    }

    fn capabilities(&self) -> ForgeCapabilities {
        ForgeCapabilities {
            notifications: true,
            create_issue: true,
            create_pull_request: true,
            // Device grant is not in released Forgejo versions; OAuth2 uses
            // Authorization Code + PKCE on a loopback listener.
            oauth_device_flow: false,
            oauth_pkce: true,
        }
    }

    fn api_base(&self, host: &str) -> String {
        let host = normalize_host(host, self.default_host());
        if host.starts_with("127.0.0.1") || host.starts_with("localhost") {
            format!("http://{host}/api/v1")
        } else {
            format!("https://{host}/api/v1")
        }
    }

    fn auth_header(&self, token: &str) -> String {
        format!("token {token}")
    }

    async fn revoke_oauth_token(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
    ) -> Result<(), ForgeError> {
        let client_id = account
            .oauth_client_id
            .as_deref()
            .ok_or_else(|| ForgeError::OAuth("missing OAuth client ID".into()))?;
        let url = format!("{}/login/oauth/revoke", account.web_base());
        send_mutation_with_retry(|| {
            http.post(url.clone())
                .header(header::USER_AGENT, crate::forge::USER_AGENT)
                .form(&[("client_id", client_id), ("token", token)])
        })
        .await?;
        Ok(())
    }

    async fn verify(
        &self,
        http: &Client,
        host: &str,
        token: &str,
    ) -> Result<RemoteUser, ForgeError> {
        let url = format!(
            "{}/user",
            self.api_base(&normalize_host(host, self.default_host()))
        );
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await?;
        let user: CbUser = response.json().await?;
        Ok(RemoteUser {
            username: user.login,
            display_name: user.full_name,
            avatar_url: user.avatar_url,
            token_scopes: Vec::new(),
        })
    }

    async fn user_overview(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        username: &str,
    ) -> Result<UserOverview, ForgeError> {
        let username = username.trim().trim_start_matches('@');
        if username.is_empty() {
            return Err(ForgeError::Unsupported("username is empty".into()));
        }
        let base = self.api_base(&account.host);
        let url = format!("{base}/users/{username}");
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await?;
        let raw: CbUserProfile = response.json().await?;
        let repos_url = format!("{base}/users/{username}/repos?limit=1");
        let public_repos =
            match send_with_retry(|| self.request(http, Method::GET, repos_url.clone(), token))
                .await
            {
                Ok(response) => response
                    .headers()
                    .get("x-total-count")
                    .and_then(|value| value.to_str().ok())
                    .and_then(|value| value.parse::<u64>().ok())
                    .unwrap_or(0),
                Err(_) => 0,
            };
        let heatmap_url = format!("{base}/users/{username}/heatmap");
        let heatmap: Vec<CbHeatmapEntry> =
            send_with_retry(|| self.request(http, Method::GET, heatmap_url.clone(), token))
                .await?
                .json()
                .await?;
        let mut counts: BTreeMap<NaiveDate, u32> = BTreeMap::new();
        for entry in heatmap {
            if let Some(created) = DateTime::<Utc>::from_timestamp(entry.timestamp, 0) {
                let contributions = entry.contributions.max(0) as u32;
                if contributions > 0 {
                    *counts.entry(created.date_naive()).or_insert(0) += contributions;
                }
            }
        }
        let profile = UserProfile {
            login: raw.login,
            name: raw.full_name,
            bio: raw.description,
            avatar_url: raw.avatar_url,
            html_url: raw
                .html_url
                .unwrap_or_else(|| format!("{}/{username}", account.web_base())),
            public_repos,
            followers: raw.followers_count.unwrap_or_default(),
            following: raw.following_count.unwrap_or_default(),
            created_at: raw.created,
        };
        let activity = counts
            .into_iter()
            .map(|(date, count)| ActivityDay { date, count })
            .collect();
        Ok(UserOverview { profile, activity })
    }

    async fn owner_profile(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        username: &str,
    ) -> Result<OwnerProfile, ForgeError> {
        let username = username.trim().trim_start_matches('@');
        if username.is_empty() {
            return Err(ForgeError::Unsupported("username is empty".into()));
        }
        let base = self.api_base(&account.host);
        let profile_url = format!("{base}/users/{username}");
        let org_url = format!("{base}/orgs/{username}");
        let repos_url = format!("{base}/users/{username}/repos");
        let profile_future = async {
            let response =
                send_with_retry(|| self.request(http, Method::GET, profile_url.clone(), token))
                    .await?;
            let raw: CbUserProfile = response.json().await?;
            let is_organization =
                send_with_retry(|| self.request(http, Method::GET, org_url.clone(), token))
                    .await
                    .is_ok();
            Ok::<_, ForgeError>((
                UserProfile {
                    login: raw.login,
                    name: raw.full_name,
                    bio: raw.description,
                    avatar_url: raw.avatar_url,
                    html_url: raw
                        .html_url
                        .unwrap_or_else(|| format!("{}/{username}", account.web_base())),
                    public_repos: 0,
                    followers: raw.followers_count.unwrap_or_default(),
                    following: raw.following_count.unwrap_or_default(),
                    created_at: raw.created,
                },
                is_organization,
            ))
        };
        let repos_future = async {
            let raw: Vec<CbRepo> =
                collect_offset_pages_cached(&self.cache, &repos_url, 50, |url, etag| {
                    self.cached_get(http, url, token, etag)
                })
                .await?;
            Ok::<_, ForgeError>(
                raw.into_iter()
                    .map(|repo| merge_repo(repo, account))
                    .collect::<Vec<_>>(),
            )
        };
        let (profile_result, repos_result) =
            futures_util::future::join(profile_future, repos_future).await;
        let (mut profile, is_organization) = profile_result?;
        let repos = repos_result?;
        profile.public_repos = repos.len() as u64;
        Ok(OwnerProfile {
            profile,
            is_organization,
            repos,
        })
    }

    async fn list_repos(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
    ) -> Result<Vec<Repo>, ForgeError> {
        let url = format!("{}/user/repos", self.api_base(&account.host));
        let raw: Vec<CbRepo> = collect_offset_pages_cached(&self.cache, &url, 50, |url, etag| {
            self.cached_get(http, url, token, etag)
        })
        .await?;
        Ok(raw
            .into_iter()
            .map(|repo| merge_repo(repo, account))
            .collect())
    }

    async fn search_repositories(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        query: &str,
        limit: usize,
    ) -> Result<Vec<Repo>, ForgeError> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let url = format!("{}/repos/search", self.api_base(&account.host));
        let limit = limit.clamp(1, 50).to_string();
        let response = send_with_retry(|| {
            self.request(http, Method::GET, url.clone(), token)
                .query(&[("q", query), ("limit", limit.as_str())])
        })
        .await?;
        let raw: CbSearchResponse = response.json().await?;
        if !raw.ok
            && let Some(error) = raw.error
        {
            return Err(ForgeError::Api {
                status: 200,
                message: error,
            });
        }
        Ok(raw
            .data
            .into_iter()
            .map(|repo| merge_repo(repo, account))
            .collect())
    }

    async fn repo_overview(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        branch: &str,
        path: &str,
    ) -> Result<RepoOverview, ForgeError> {
        let path = path.trim_matches('/');
        let repo_url = self.owned_repo_url(account, repo_full_name)?;
        // Repository list responses do not always include fork metadata, so
        // fetch the repository itself to resolve the default branch and the
        // upstream parent shown on the repository page.
        let mut default_branch = None;
        let mut upstream = None;
        if let Ok(response) =
            send_with_retry(|| self.request(http, Method::GET, repo_url.clone(), token)).await
            && let Ok(info) = response.json::<CbRepoDetails>().await
        {
            default_branch = info.default_branch;
            upstream = info.parent.map(|parent| RepoUpstream {
                full_name: parent.full_name,
                html_url: parent.html_url,
            });
        }
        let branch_owned = if branch.trim().is_empty() {
            default_branch.unwrap_or_else(|| "HEAD".to_owned())
        } else {
            branch.trim().to_owned()
        };
        let branch = branch_owned.as_str();

        let branches_url = format!("{repo_url}/branches");
        let mut branches: Vec<String> = match collect_offset_pages_cached::<CbBranchInfo>(
            &self.cache,
            &branches_url,
            50,
            |url, etag| self.cached_get(http, url, token, etag),
        )
        .await
        {
            Ok(items) => items.into_iter().map(|item| item.name).collect(),
            Err(_) => Vec::new(),
        };
        if branch != "HEAD" && !branches.iter().any(|name| name == branch) {
            branches.insert(0, branch.to_owned());
        }

        let contents_base = if path.is_empty() {
            format!("{repo_url}/contents/")
        } else {
            format!("{repo_url}/contents")
        };
        let mut contents_url = reqwest::Url::parse(&contents_base)
            .map_err(|err| ForgeError::Unsupported(format!("invalid contents URL: {err}")))?;
        if !path.is_empty() {
            let mut segments = contents_url
                .path_segments_mut()
                .map_err(|_| ForgeError::Unsupported("invalid repository contents URL".into()))?;
            for segment in path.split('/').filter(|segment| !segment.is_empty()) {
                segments.push(segment);
            }
        }
        contents_url.query_pairs_mut().append_pair("ref", branch);
        let entries = match send_with_retry(|| {
            self.request(http, Method::GET, contents_url.to_string(), token)
        })
        .await
        {
            Ok(response) => {
                let raw: Vec<CbContentEntry> = response.json().await?;
                raw.into_iter()
                    .map(|entry| RepoEntry {
                        name: entry.name,
                        path: entry.path,
                        is_dir: entry.ty.as_deref() == Some("dir"),
                        size: entry.size,
                        html_url: entry.html_url,
                        last_commit: None,
                    })
                    .collect::<Vec<_>>()
            }
            Err(ForgeError::Api { status: 404, .. }) => Vec::new(),
            Err(err) => return Err(err),
        };

        let mut commits_url = reqwest::Url::parse(&format!("{repo_url}/commits"))
            .map_err(|err| ForgeError::Unsupported(format!("invalid commits URL: {err}")))?;
        commits_url
            .query_pairs_mut()
            .append_pair("sha", branch)
            .append_pair("limit", "20");
        let commits = match send_with_retry(|| {
            self.request(http, Method::GET, commits_url.to_string(), token)
        })
        .await
        {
            Ok(response) => match response.json::<Vec<CbCommitEntry>>().await {
                Ok(raw) => raw.into_iter().take(20).map(merge_commit).collect(),
                Err(_) => Vec::new(),
            },
            Err(_) => Vec::new(),
        };

        let readme = if path.is_empty() {
            let readme_name = entries
                .iter()
                .find(|entry| {
                    !entry.is_dir && entry.name.to_ascii_lowercase().starts_with("readme")
                })
                .map(|entry| entry.name.clone());
            match readme_name {
                Some(readme_name) => {
                    let mut readme_url = reqwest::Url::parse(&format!("{repo_url}/contents"))
                        .map_err(|err| {
                            ForgeError::Unsupported(format!("invalid readme URL: {err}"))
                        })?;
                    if let Ok(mut segments) = readme_url.path_segments_mut() {
                        segments.push(&readme_name);
                    }
                    readme_url.query_pairs_mut().append_pair("ref", branch);
                    match send_with_retry(|| {
                        self.request(http, Method::GET, readme_url.to_string(), token)
                    })
                    .await
                    {
                        Ok(response) => match response.json::<CbContentEntry>().await {
                            Ok(raw) => raw.content.and_then(|content| {
                                decode_readme_content(&content, raw.encoding.as_deref()).map(
                                    |text| RepoReadme {
                                        path: raw.path,
                                        content: text,
                                        html_url: raw.html_url,
                                    },
                                )
                            }),
                            Err(_) => None,
                        },
                        Err(_) => None,
                    }
                }
                None => None,
            }
        } else {
            None
        };

        Ok(RepoOverview {
            branch: branch.to_owned(),
            branches,
            path: path.to_owned(),
            entries,
            readme,
            commits,
            releases: Vec::new(),
            upstream,
        })
    }

    async fn repo_releases(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
    ) -> Result<Vec<RepoRelease>, ForgeError> {
        let repo_url = self.owned_repo_url(account, repo_full_name)?;
        let mut releases_url = reqwest::Url::parse(&format!("{repo_url}/releases"))
            .map_err(|err| ForgeError::Unsupported(format!("invalid releases URL: {err}")))?;
        releases_url.query_pairs_mut().append_pair("limit", "10");
        let response =
            send_with_retry(|| self.request(http, Method::GET, releases_url.to_string(), token))
                .await?;
        let raw: Vec<CbRelease> = response.json().await?;
        Ok(raw.into_iter().take(10).map(merge_release).collect())
    }

    async fn repo_tags(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
    ) -> Result<Vec<RepoTag>, ForgeError> {
        let repo_url = self.owned_repo_url(account, repo_full_name)?;
        let mut tags_url = reqwest::Url::parse(&format!("{repo_url}/tags"))
            .map_err(|err| ForgeError::Unsupported(format!("invalid tags URL: {err}")))?;
        tags_url.query_pairs_mut().append_pair("limit", "100");
        let response =
            send_with_retry(|| self.request(http, Method::GET, tags_url.to_string(), token))
                .await?;
        let raw: Vec<CbTag> = response.json().await.unwrap_or_default();
        Ok(raw
            .into_iter()
            .map(|tag| {
                let commit = tag.commit;
                RepoTag {
                    html_url: Some(format!(
                        "{}/{}/src/tag/{}",
                        account.web_base(),
                        repo_full_name,
                        crate::forge::encode_uri_component(&tag.name)
                    )),
                    commit_sha: commit
                        .as_ref()
                        .map(|commit| commit.sha.clone())
                        .filter(|sha| !sha.is_empty()),
                    commit_title: commit
                        .as_ref()
                        .and_then(|commit| commit.message.as_deref())
                        .and_then(|message| message.lines().next())
                        .map(str::trim)
                        .filter(|line| !line.is_empty())
                        .map(str::to_owned),
                    created_at: commit.and_then(|commit| commit.created_at),
                    zip_url: tag.zipball_url.filter(|url| !url.is_empty()),
                    tar_url: tag.tarball_url.filter(|url| !url.is_empty()),
                    name: tag.name,
                }
            })
            .collect())
    }

    async fn download_release_asset(
        &self,
        http: &Client,
        _account: &Account,
        token: &str,
        url: &str,
        range_start: Option<u64>,
    ) -> Result<reqwest::Response, ForgeError> {
        let response = send_with_retry(|| {
            let mut request = with_auth(http.request(Method::GET, url.to_owned()), token, self);
            if let Some(start) = range_start.filter(|start| *start > 0) {
                request = request.header(header::RANGE, format!("bytes={start}-"));
            }
            request
        })
        .await?;
        if let Some(length) = response.content_length()
            && length > 1024 * 1024 * 1024
        {
            return Err(ForgeError::Unsupported(
                "release asset is larger than 1 GB".into(),
            ));
        }
        Ok(response)
    }

    async fn repo_details(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
    ) -> Result<Repo, ForgeError> {
        let repo_url = self.owned_repo_url(account, repo_full_name)?;
        let response =
            send_with_retry(|| self.request(http, Method::GET, repo_url.clone(), token)).await?;
        let raw: CbRepo = response.json().await?;
        Ok(merge_repo(raw, account))
    }

    async fn repo_file(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        branch: &str,
        path: &str,
    ) -> Result<RepoFile, ForgeError> {
        let path = path.trim_matches('/');
        if path.is_empty() {
            return Err(ForgeError::Unsupported(
                "a file path is required to load a file".into(),
            ));
        }
        let repo_url = self.owned_repo_url(account, repo_full_name)?;
        let branch_owned = if branch.trim().is_empty() {
            self.resolve_default_branch(http, token, &repo_url)
                .await
                .unwrap_or_else(|| "HEAD".to_owned())
        } else {
            branch.trim().to_owned()
        };
        let mut url = reqwest::Url::parse(&format!("{repo_url}/contents"))
            .map_err(|err| ForgeError::Unsupported(format!("invalid file URL: {err}")))?;
        {
            let mut segments = url
                .path_segments_mut()
                .map_err(|_| ForgeError::Unsupported("invalid repository file URL".into()))?;
            for segment in path.split('/').filter(|segment| !segment.is_empty()) {
                segments.push(segment);
            }
        }
        url.query_pairs_mut().append_pair("ref", &branch_owned);
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.to_string(), token)).await?;
        let raw: CbContentEntry = response.json().await?;
        let content =
            decode_file_content(raw.content.as_deref(), raw.encoding.as_deref(), raw.size)
                .map(Into::into);
        Ok(RepoFile {
            path: raw.path,
            size: raw.size,
            content,
            html_url: raw.html_url,
            sha: raw.sha,
        })
    }

    async fn update_repo_file(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        branch: &str,
        path: &str,
        content: &str,
        message: &str,
        sha: Option<&str>,
    ) -> Result<(), ForgeError> {
        let path = path.trim_matches('/');
        let repo_url = self.owned_repo_url(account, repo_full_name)?;
        let mut url = reqwest::Url::parse(&format!("{repo_url}/contents"))
            .map_err(|err| ForgeError::Unsupported(format!("invalid contents URL: {err}")))?;
        {
            let mut segments = url
                .path_segments_mut()
                .map_err(|_| ForgeError::Unsupported("invalid contents URL".into()))?;
            for segment in path.split('/').filter(|segment| !segment.is_empty()) {
                segments.push(segment);
            }
        }
        let file_url = url.to_string();
        let current_sha = match sha.filter(|value| !value.is_empty()) {
            Some(value) => value.to_owned(),
            None => {
                let mut get_url = reqwest::Url::parse(&file_url)
                    .map_err(|err| ForgeError::Unsupported(format!("invalid file URL: {err}")))?;
                if !branch.trim().is_empty() {
                    get_url.query_pairs_mut().append_pair("ref", branch.trim());
                }
                let response =
                    send_with_retry(|| self.request(http, Method::GET, get_url.to_string(), token))
                        .await?;
                let raw: CbContentEntry = response.json().await?;
                raw.sha.ok_or_else(|| {
                    ForgeError::Unsupported("the forge did not return a file sha".into())
                })?
            }
        };
        let mut payload = serde_json::Map::new();
        payload.insert("content".into(), json!(STANDARD.encode(content.as_bytes())));
        payload.insert("message".into(), json!(message));
        payload.insert("sha".into(), json!(current_sha));
        if !branch.trim().is_empty() {
            payload.insert("branch".into(), json!(branch.trim()));
        }
        let payload = serde_json::Value::Object(payload);
        send_mutation_with_retry(|| {
            self.request(http, Method::PUT, file_url.clone(), token)
                .json(&payload)
        })
        .await?;
        self.cache.clear();
        Ok(())
    }

    async fn repo_commit(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        sha: &str,
    ) -> Result<CommitDetail, ForgeError> {
        let repo_url = self.owned_repo_url(account, repo_full_name)?;
        let meta_url = format!("{repo_url}/git/commits/{sha}");
        let diff_url = format!("{repo_url}/git/commits/{sha}.diff");
        let meta = async {
            let response =
                send_with_retry(|| self.request(http, Method::GET, meta_url.clone(), token))
                    .await?;
            let raw: CbSingleCommit = response.json().await?;
            Ok::<_, ForgeError>(raw)
        };
        let diff = async {
            let response =
                send_with_retry(|| self.request(http, Method::GET, diff_url.clone(), token))
                    .await?;
            Ok::<_, ForgeError>(response.text().await?)
        };
        let (meta, diff) = futures_util::future::join(meta, diff).await;
        let raw = meta?;
        let diff_text = diff.unwrap_or_default();
        let status_by_path: BTreeMap<String, String> = raw
            .files
            .iter()
            .filter_map(|file| {
                file.status
                    .as_ref()
                    .map(|status| (file.filename.clone(), normalize_commit_status(status)))
            })
            .collect();
        let mut files = parse_unified_diff(&diff_text);
        for file in &mut files {
            if let Some(status) = status_by_path.get(&file.path).or_else(|| {
                file.previous_path
                    .as_ref()
                    .and_then(|p| status_by_path.get(p))
            }) {
                file.status = status.clone();
            }
        }
        for affected in &raw.files {
            let already_present = files.iter().any(|file| {
                file.path == affected.filename
                    || file.previous_path.as_deref() == Some(&affected.filename)
            });
            if !already_present {
                files.push(CommitDiffFile {
                    path: affected.filename.clone(),
                    previous_path: None,
                    status: affected
                        .status
                        .as_deref()
                        .map(normalize_commit_status)
                        .unwrap_or_else(|| "modified".to_owned()),
                    additions: 0,
                    deletions: 0,
                    patch: None,
                });
            }
        }
        let (additions, deletions) = match raw.stats {
            Some(stats) => (stats.additions, stats.deletions),
            None => (
                files.iter().map(|file| file.additions).sum(),
                files.iter().map(|file| file.deletions).sum(),
            ),
        };
        Ok(CommitDetail {
            sha: raw.sha,
            message: raw.commit.message,
            author: raw.commit.author.name,
            avatar_url: intern_opt_string(raw.author.and_then(|author| author.avatar_url)),
            date: raw.created.or(raw.commit.author.date),
            html_url: raw.html_url,
            additions,
            deletions,
            files,
        })
    }

    async fn repo_commits(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        branch: &str,
        page: u32,
        per_page: usize,
    ) -> Result<Vec<RepoCommit>, ForgeError> {
        let repo_url = self.owned_repo_url(account, repo_full_name)?;
        let mut url = reqwest::Url::parse(&format!("{repo_url}/commits"))
            .map_err(|err| ForgeError::Unsupported(format!("invalid commits URL: {err}")))?;
        {
            let mut query = url.query_pairs_mut();
            if !branch.trim().is_empty() {
                query.append_pair("sha", branch.trim());
            }
            query
                .append_pair("limit", &per_page.to_string())
                .append_pair("page", &page.to_string());
        }
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.to_string(), token)).await?;
        let raw: Vec<CbCommitEntry> = response.json().await?;
        Ok(raw.into_iter().map(merge_commit).collect())
    }

    async fn repo_commit_count(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        branch: &str,
    ) -> Result<u64, ForgeError> {
        let repo_url = self.owned_repo_url(account, repo_full_name)?;
        let mut url = reqwest::Url::parse(&format!("{repo_url}/commits"))
            .map_err(|err| ForgeError::Unsupported(format!("invalid commits URL: {err}")))?;
        {
            let mut query = url.query_pairs_mut();
            if !branch.trim().is_empty() {
                query.append_pair("sha", branch.trim());
            }
            query.append_pair("limit", "1").append_pair("page", "1");
        }
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.to_string(), token)).await?;
        if let Some(total) = response
            .headers()
            .get("x-total-count")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.trim().parse::<u64>().ok())
        {
            return Ok(total);
        }
        let link = response
            .headers()
            .get(header::LINK)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        if let Some(last) = last_link_page(link.as_deref()) {
            return Ok(last);
        }
        Err(ForgeError::Unsupported(
            "the forge did not report a commit count".into(),
        ))
    }

    async fn repo_languages(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
    ) -> Result<Vec<LanguageStat>, ForgeError> {
        let repo_url = self.owned_repo_url(account, repo_full_name)?;
        let url = format!("{repo_url}/languages");
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await?;
        let raw: BTreeMap<String, u64> = response.json().await?;
        let mut languages: Vec<LanguageStat> = raw
            .into_iter()
            .map(|(name, bytes)| LanguageStat { name, bytes })
            .collect();
        languages.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.name.cmp(&b.name)));
        Ok(languages)
    }

    async fn search_users(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        query: &str,
        limit: usize,
    ) -> Result<Vec<GlobalSearchHit>, ForgeError> {
        let mut url =
            reqwest::Url::parse(&format!("{}/users/search", self.api_base(&account.host)))
                .map_err(|err| ForgeError::Unsupported(format!("invalid users URL: {err}")))?;
        {
            let mut pairs = url.query_pairs_mut();
            pairs.append_pair("q", query.trim());
            pairs.append_pair("limit", &limit.clamp(1, 50).to_string());
        }
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.to_string(), token)).await?;
        let raw: serde_json::Value = response.json().await?;
        let items = raw
            .get("data")
            .and_then(|value| value.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(items
            .into_iter()
            .filter_map(|item| {
                let login = item
                    .get("login")
                    .or_else(|| item.get("username"))
                    .and_then(|value| value.as_str())?
                    .to_owned();
                Some(GlobalSearchHit {
                    account_id: account.id.clone(),
                    kind: "user".into(),
                    title: login.clone(),
                    subtitle: item
                        .get("full_name")
                        .and_then(|value| value.as_str())
                        .filter(|name| !name.is_empty())
                        .unwrap_or("Forgejo user")
                        .to_owned(),
                    html_url: item
                        .get("html_url")
                        .and_then(|value| value.as_str())
                        .map(str::to_owned)
                        .unwrap_or_else(|| format!("{}/{login}", account.web_base())),
                    author: login,
                    repo_full_name: String::new(),
                })
            })
            .collect())
    }

    async fn search_repo_items(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        text: &str,
        limit: usize,
    ) -> Result<Vec<GlobalSearchHit>, ForgeError> {
        let repo_url = self.owned_repo_url(account, repo_full_name)?;
        let limit = limit.clamp(1, 50);
        let mut hits = Vec::new();
        for (kind, item_type) in [("issue", "issues"), ("pull", "pulls")] {
            let mut url = reqwest::Url::parse(&format!("{repo_url}/issues"))
                .map_err(|err| ForgeError::Unsupported(format!("invalid issues URL: {err}")))?;
            {
                let mut pairs = url.query_pairs_mut();
                pairs
                    .append_pair("state", "all")
                    .append_pair("type", item_type)
                    .append_pair("limit", &limit.to_string());
                if !text.trim().is_empty() {
                    pairs.append_pair("q", text.trim());
                }
            }
            let response = match send_with_retry(|| {
                self.request(http, Method::GET, url.to_string(), token)
            })
            .await
            {
                Ok(response) => response,
                Err(ForgeError::Api {
                    status: 403 | 404, ..
                }) => {
                    return Err(ForgeError::Unsupported(format!(
                        "repository {repo_full_name} was not found or is not accessible on this Forgejo host"
                    )));
                }
                Err(err) => return Err(err),
            };
            let raw: Vec<CbIssue> = response.json().await.unwrap_or_default();
            for item in raw.into_iter().take(limit) {
                hits.push(GlobalSearchHit {
                    account_id: account.id.clone(),
                    kind: kind.into(),
                    title: item.title,
                    subtitle: format!(
                        "#{} · {} · {}",
                        item.number,
                        repo_full_name,
                        item.state.as_deref().unwrap_or("")
                    ),
                    html_url: item.html_url,
                    author: item.user.login,
                    repo_full_name: repo_full_name.to_owned(),
                });
            }
        }
        Ok(hits)
    }

    async fn repo_entry_commits(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        branch: &str,
        paths: &[String],
    ) -> Result<Vec<(String, Option<RepoCommit>)>, ForgeError> {
        let repo_url = self.owned_repo_url(account, repo_full_name)?;
        let commits = stream::iter(paths.to_vec())
            .map(|path| {
                let repo_url = repo_url.as_str();
                async move {
                    let commit = self
                        .last_commit_for_path(http, token, repo_url, branch, &path)
                        .await;
                    (path, commit)
                }
            })
            .buffered(6)
            .collect()
            .await;
        Ok(commits)
    }

    async fn repo_file_raw(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        branch: &str,
        path: &str,
    ) -> Result<Vec<u8>, ForgeError> {
        let path = path.trim_matches('/');
        if path.is_empty() {
            return Err(ForgeError::Unsupported("a file path is required".into()));
        }
        let repo_url = self.owned_repo_url(account, repo_full_name)?;
        let branch_owned = if branch.trim().is_empty() {
            self.resolve_default_branch(http, token, &repo_url)
                .await
                .unwrap_or_else(|| "HEAD".to_owned())
        } else {
            branch.trim().to_owned()
        };
        let mut url = reqwest::Url::parse(&format!("{repo_url}/raw"))
            .map_err(|err| ForgeError::Unsupported(format!("invalid raw file URL: {err}")))?;
        {
            let mut segments = url
                .path_segments_mut()
                .map_err(|_| ForgeError::Unsupported("invalid raw file URL".into()))?;
            for segment in path.split('/').filter(|segment| !segment.is_empty()) {
                segments.push(segment);
            }
        }
        url.query_pairs_mut().append_pair("ref", &branch_owned);
        let url = url.to_string();
        let response = send_with_retry(|| {
            with_auth(http.request(Method::GET, url.clone()), token, self)
                .header(header::ACCEPT, "*/*")
        })
        .await?;
        let bytes = response.bytes().await?;
        if bytes.len() > 24 * 1024 * 1024 {
            return Err(ForgeError::Unsupported("file is larger than 24 MB".into()));
        }
        Ok(bytes.to_vec())
    }

    async fn repo_file_history(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        branch: &str,
        path: &str,
        limit: usize,
    ) -> Result<Vec<RepoCommit>, ForgeError> {
        let repo_url = self.owned_repo_url(account, repo_full_name)?;
        let mut url = reqwest::Url::parse(&format!("{repo_url}/commits"))
            .map_err(|err| ForgeError::Unsupported(format!("invalid commits URL: {err}")))?;
        {
            let mut query = url.query_pairs_mut();
            query.append_pair("path", path.trim_matches('/'));
            if !branch.trim().is_empty() {
                query.append_pair("sha", branch.trim());
            }
            query.append_pair("limit", &limit.max(1).to_string());
        }
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.to_string(), token)).await?;
        let raw: Vec<CbCommitEntry> = response.json().await?;
        Ok(raw.into_iter().map(merge_commit).collect())
    }

    async fn pull_request_commits(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
    ) -> Result<Vec<RepoCommit>, ForgeError> {
        let repo_url = self.owned_repo_url(account, repo_full_name)?;
        let url = format!("{repo_url}/pulls/{number}/commits?limit=100");
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await?;
        let raw: Vec<CbCommitEntry> = response.json().await?;
        Ok(raw.into_iter().map(merge_commit).collect())
    }

    async fn pull_request_files(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
    ) -> Result<Vec<CommitDiffFile>, ForgeError> {
        let repo_url = self.owned_repo_url(account, repo_full_name)?;
        let files_url = format!("{repo_url}/pulls/{number}/files?limit=100");
        let diff_url = format!("{repo_url}/pulls/{number}.diff");
        let files = async {
            let response =
                send_with_retry(|| self.request(http, Method::GET, files_url.clone(), token))
                    .await?;
            let raw: Vec<serde_json::Value> = response.json().await?;
            Ok::<_, ForgeError>(raw)
        };
        let diff = async {
            let response =
                send_with_retry(|| self.request(http, Method::GET, diff_url.clone(), token))
                    .await?;
            Ok::<_, ForgeError>(response.text().await?)
        };
        let (files, diff) = futures_util::future::join(files, diff).await;
        let raw_files = files.unwrap_or_default();
        let diff_text = diff.unwrap_or_default();
        let mut parsed = parse_unified_diff(&diff_text);
        for value in &raw_files {
            let filename = value
                .get("filename")
                .and_then(|name| name.as_str())
                .unwrap_or_default()
                .to_owned();
            if filename.is_empty() {
                continue;
            }
            let status = value
                .get("status")
                .and_then(|status| status.as_str())
                .map(normalize_commit_status)
                .unwrap_or_else(|| "modified".to_owned());
            let previous = value
                .get("previous_filename")
                .and_then(|name| name.as_str())
                .filter(|name| !name.is_empty() && *name != filename)
                .map(str::to_owned);
            if let Some(existing) = parsed.iter_mut().find(|file| {
                file.path == filename || file.previous_path.as_deref() == Some(filename.as_str())
            }) {
                existing.status = status;
                if existing.previous_path.is_none() {
                    existing.previous_path = previous;
                }
            } else {
                parsed.push(CommitDiffFile {
                    path: filename,
                    previous_path: previous,
                    status,
                    additions: value
                        .get("additions")
                        .and_then(|count| count.as_u64())
                        .unwrap_or_default() as u32,
                    deletions: value
                        .get("deletions")
                        .and_then(|count| count.as_u64())
                        .unwrap_or_default() as u32,
                    patch: None,
                });
            }
        }
        Ok(parsed)
    }

    async fn issue_timeline(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
    ) -> Result<Vec<TimelineEvent>, ForgeError> {
        let repo_url = self.owned_repo_url(account, repo_full_name)?;
        let url = format!("{repo_url}/issues/{number}/timeline");
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await?;
        let raw: Vec<serde_json::Value> = response.json().await?;
        Ok(raw
            .into_iter()
            .filter_map(normalize_timeline_event)
            .collect())
    }

    async fn create_release(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        tag: &str,
        name: &str,
        body: &str,
        prerelease: bool,
    ) -> Result<RepoRelease, ForgeError> {
        let url = format!("{}/releases", self.owned_repo_url(account, repo_full_name)?);
        let payload = json!({
            "tag_name": tag,
            "name": name,
            "body": body,
            "draft": false,
            "prerelease": prerelease,
        });
        let response = send_mutation_with_retry(|| {
            self.request(http, Method::POST, url.clone(), token)
                .json(&payload)
        })
        .await?;
        let raw: CbRelease = response.json().await?;
        self.cache.clear();
        Ok(merge_release(raw))
    }

    async fn update_release(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        release_id: &str,
        tag: &str,
        name: &str,
        body: &str,
        prerelease: bool,
    ) -> Result<RepoRelease, ForgeError> {
        let url = format!(
            "{}/releases/{release_id}",
            self.owned_repo_url(account, repo_full_name)?
        );
        let payload = json!({
            "tag_name": tag,
            "name": name,
            "body": body,
            "prerelease": prerelease,
        });
        let response = send_mutation_with_retry(|| {
            self.request(http, Method::PATCH, url.clone(), token)
                .json(&payload)
        })
        .await?;
        let raw: CbRelease = response.json().await?;
        self.cache.clear();
        Ok(merge_release(raw))
    }

    async fn delete_release(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        release_id: &str,
    ) -> Result<(), ForgeError> {
        let url = format!(
            "{}/releases/{release_id}",
            self.owned_repo_url(account, repo_full_name)?
        );
        send_mutation_with_retry(|| self.request(http, Method::DELETE, url.clone(), token)).await?;
        self.cache.clear();
        Ok(())
    }

    async fn upload_release_asset(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        release_id: &str,
        asset_name: &str,
        bytes: Vec<u8>,
    ) -> Result<(), ForgeError> {
        let mut url = reqwest::Url::parse(&format!(
            "{}/releases/{release_id}/assets",
            self.owned_repo_url(account, repo_full_name)?
        ))
        .map_err(|err| ForgeError::Unsupported(format!("invalid upload URL: {err}")))?;
        url.query_pairs_mut().append_pair("name", asset_name);
        let url = url.to_string();
        send_mutation_with_retry(|| {
            let form = reqwest::multipart::Form::new().part(
                "attachment",
                reqwest::multipart::Part::bytes(bytes.clone()).file_name(asset_name.to_owned()),
            );
            with_auth(http.request(Method::POST, url.clone()), token, self)
                .header(header::ACCEPT, "application/json")
                .multipart(form)
        })
        .await?;
        self.cache.clear();
        Ok(())
    }

    async fn is_repo_starred(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
    ) -> Result<bool, ForgeError> {
        let (owner, repo) = split_repo(repo_full_name)?;
        let url = format!(
            "{}/user/starred/{owner}/{repo}",
            self.api_base(&account.host)
        );
        match send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await {
            Ok(_) => Ok(true),
            Err(ForgeError::Api { status: 404, .. }) => Ok(false),
            Err(err) => Err(err),
        }
    }

    async fn set_repo_starred(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        starred: bool,
    ) -> Result<(), ForgeError> {
        let (owner, repo) = split_repo(repo_full_name)?;
        let url = format!(
            "{}/user/starred/{owner}/{repo}",
            self.api_base(&account.host)
        );
        let method = if starred { Method::PUT } else { Method::DELETE };
        send_mutation_with_retry(|| self.request(http, method.clone(), url.clone(), token)).await?;
        self.cache.clear();
        Ok(())
    }

    async fn is_repo_watched(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
    ) -> Result<bool, ForgeError> {
        let url = format!(
            "{}/subscription",
            self.owned_repo_url(account, repo_full_name)?
        );
        match send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await {
            Ok(response) => {
                let raw: serde_json::Value = response.json().await.unwrap_or_default();
                Ok(raw
                    .get("subscribed")
                    .and_then(|value| value.as_bool())
                    .unwrap_or(true))
            }
            Err(ForgeError::Api { status: 404, .. }) => Ok(false),
            Err(err) => Err(err),
        }
    }

    async fn set_repo_watched(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        watched: bool,
    ) -> Result<(), ForgeError> {
        let url = format!(
            "{}/subscription",
            self.owned_repo_url(account, repo_full_name)?
        );
        let payload = json!({ "subscribed": watched, "ignored": false });
        send_mutation_with_retry(|| {
            self.request(http, Method::PUT, url.clone(), token)
                .json(&payload)
        })
        .await?;
        self.cache.clear();
        Ok(())
    }

    async fn fork_repo(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
    ) -> Result<Repo, ForgeError> {
        let url = format!("{}/forks", self.owned_repo_url(account, repo_full_name)?);
        let response = send_mutation_with_retry(|| {
            self.request(http, Method::POST, url.clone(), token)
                .json(&json!({}))
        })
        .await?;
        let raw: CbRepo = response.json().await?;
        self.cache.clear();
        Ok(merge_repo(raw, account))
    }

    async fn create_repo(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        request: &CreateRepoRequest,
    ) -> Result<Repo, ForgeError> {
        let owner =
            request.owner.as_deref().map(str::trim).filter(|owner| {
                !owner.is_empty() && !owner.eq_ignore_ascii_case(&account.username)
            });
        let url = match owner {
            Some(owner) => format!("{}/orgs/{owner}/repos", self.api_base(&account.host)),
            None => format!("{}/user/repos", self.api_base(&account.host)),
        };
        let mut payload = json!({
            "name": request.name,
            "description": request.description,
            "private": request.private,
            "auto_init": request.init_readme,
        });
        if let Some(object) = payload.as_object_mut() {
            if let Some(gitignore) = request
                .gitignore
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
            {
                object.insert("gitignores".into(), json!(gitignore));
            }
            if let Some(license) = request
                .license
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
            {
                object.insert("license".into(), json!(license));
            }
        }
        let response = send_mutation_with_retry(|| {
            self.request(http, Method::POST, url.clone(), token)
                .json(&payload)
        })
        .await?;
        let raw: CbRepo = response.json().await?;
        self.cache.clear();
        Ok(merge_repo(raw, account))
    }

    async fn list_repo_owners(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
    ) -> Result<Vec<String>, ForgeError> {
        let url = format!("{}/user/orgs?limit=100", self.api_base(&account.host));
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await?;
        let raw: Vec<serde_json::Value> = response.json().await.unwrap_or_default();
        Ok(raw
            .into_iter()
            .filter_map(|org| {
                org.get("username")
                    .or_else(|| org.get("name"))
                    .and_then(|value| value.as_str())
                    .map(str::to_owned)
            })
            .collect())
    }

    async fn update_repo_settings(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        update: &RepoSettingsUpdate,
    ) -> Result<Repo, ForgeError> {
        let (current_owner, current_name) = split_repo(repo_full_name)?;
        let new_name = update
            .new_name
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty() && *name != current_name);
        let new_owner = update
            .new_owner
            .as_deref()
            .map(str::trim)
            .filter(|owner| !owner.is_empty() && !owner.eq_ignore_ascii_case(current_owner));
        let url = self.owned_repo_url(account, repo_full_name)?;
        let mut payload = json!({});
        if let Some(object) = payload.as_object_mut() {
            if let Some(description) = &update.description {
                object.insert("description".into(), json!(description));
            }
            if let Some(homepage) = &update.homepage {
                object.insert("website".into(), json!(homepage));
            }
            object.insert("topics".into(), json!(update.topics));
            if let Some(archived) = update.archived {
                object.insert("archived".into(), json!(archived));
            }
            if let Some(branch) = update
                .default_branch
                .as_deref()
                .map(str::trim)
                .filter(|branch| !branch.is_empty())
            {
                object.insert("default_branch".into(), json!(branch));
            }
            if let Some(name) = new_name {
                object.insert("name".into(), json!(name));
            }
        }
        let response = send_mutation_with_retry(|| {
            self.request(http, Method::PATCH, url.clone(), token)
                .json(&payload)
        })
        .await?;
        let mut raw: CbRepo = response.json().await?;
        if let Some(transfer_owner) = new_owner {
            let renamed = new_name.unwrap_or(current_name);
            let transfer_url = format!(
                "{}/repos/{current_owner}/{renamed}/transfer",
                self.api_base(&account.host)
            );
            let transfer_payload = json!({ "new_owner": transfer_owner });
            send_mutation_with_retry(|| {
                self.request(http, Method::POST, transfer_url.clone(), token)
                    .json(&transfer_payload)
            })
            .await?;
            let final_name = new_name.unwrap_or(current_name);
            let lookup = format!(
                "{}/repos/{transfer_owner}/{final_name}",
                self.api_base(&account.host)
            );
            let fresh =
                send_with_retry(|| self.request(http, Method::GET, lookup.clone(), token)).await?;
            raw = fresh.json().await?;
        }
        self.cache.clear();
        Ok(merge_repo(raw, account))
    }

    async fn delete_repo(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
    ) -> Result<(), ForgeError> {
        let url = self.owned_repo_url(account, repo_full_name)?;
        send_mutation_with_retry(|| self.request(http, Method::DELETE, url.clone(), token)).await?;
        self.cache.clear();
        Ok(())
    }

    async fn issue_subscription(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
    ) -> Result<Option<bool>, ForgeError> {
        let repo_url = self.owned_repo_url(account, repo_full_name)?;
        let url = format!(
            "{repo_url}/issues/{number}/subscriptions/{}",
            account.username
        );
        match send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await {
            Ok(_) => Ok(Some(true)),
            Err(ForgeError::Api { status: 404, .. }) => Ok(Some(false)),
            Err(err) => Err(err),
        }
    }

    async fn set_issue_subscription(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
        subscribed: bool,
    ) -> Result<(), ForgeError> {
        let repo_url = self.owned_repo_url(account, repo_full_name)?;
        let url = format!(
            "{repo_url}/issues/{number}/subscriptions/{}",
            account.username
        );
        if subscribed {
            send_mutation_with_retry(|| {
                self.request(http, Method::PUT, url.clone(), token)
                    .json(&json!({}))
            })
            .await?;
        } else {
            send_mutation_with_retry(|| self.request(http, Method::DELETE, url.clone(), token))
                .await?;
        }
        self.cache.clear();
        Ok(())
    }

    async fn pull_request_review_threads(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
    ) -> Result<Vec<ReviewThread>, ForgeError> {
        let repo_url = self.owned_repo_url(account, repo_full_name)?;
        let reviews_url = format!("{repo_url}/pulls/{number}/reviews?limit=50");
        let response =
            send_with_retry(|| self.request(http, Method::GET, reviews_url.clone(), token)).await?;
        let reviews: Vec<CbReview> = response.json().await.unwrap_or_default();
        let mut threads = Vec::new();
        for review in reviews {
            let comments_url = format!("{repo_url}/pulls/{number}/reviews/{}/comments", review.id);
            let response = match send_with_retry(|| {
                self.request(http, Method::GET, comments_url.clone(), token)
            })
            .await
            {
                Ok(response) => response,
                Err(_) => continue,
            };
            let raw: Vec<serde_json::Value> = response.json().await.unwrap_or_default();
            let mut path = String::new();
            let mut line = None;
            let mut comments = Vec::new();
            for item in raw {
                let body = item
                    .get("body")
                    .and_then(|value| value.as_str())
                    .unwrap_or_default()
                    .trim()
                    .to_owned();
                if body.is_empty() {
                    continue;
                }
                let comment_path = item
                    .get("path")
                    .and_then(|value| value.as_str())
                    .unwrap_or_default()
                    .to_owned();
                if path.is_empty() {
                    path = comment_path;
                }
                if line.is_none() {
                    line = item
                        .get("line")
                        .or_else(|| item.get("position"))
                        .or_else(|| item.get("new_position"))
                        .and_then(|value| value.as_u64());
                }
                comments.push(ReviewThreadComment {
                    id: String::new(),
                    author: item
                        .pointer("/user/login")
                        .or_else(|| item.pointer("/user/username"))
                        .and_then(|value| value.as_str())
                        .unwrap_or_default()
                        .to_owned(),
                    avatar_url: item
                        .pointer("/user/avatar_url")
                        .and_then(|value| value.as_str())
                        .map(str::to_owned),
                    body,
                    created_at: item
                        .get("created_at")
                        .and_then(|value| value.as_str())
                        .and_then(|value| value.parse::<DateTime<Utc>>().ok()),
                });
            }
            if !comments.is_empty() {
                threads.push(ReviewThread {
                    id: review.id.to_string(),
                    path,
                    line,
                    resolved: None,
                    resolvable: false,
                    comments,
                });
            }
        }
        Ok(threads)
    }

    async fn reply_review_thread(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
        thread_id: &str,
        body: &str,
    ) -> Result<(), ForgeError> {
        let repo_url = self.owned_repo_url(account, repo_full_name)?;
        let comments_url = format!("{repo_url}/pulls/{number}/reviews/{thread_id}/comments");
        let response =
            send_with_retry(|| self.request(http, Method::GET, comments_url.clone(), token))
                .await?;
        let raw: Vec<serde_json::Value> = response.json().await.unwrap_or_default();
        let first = raw.first().ok_or_else(|| {
            ForgeError::Unsupported("review thread has no comment position".into())
        })?;
        let path = first
            .get("path")
            .and_then(|value| value.as_str())
            .ok_or_else(|| ForgeError::Unsupported("review comment has no path".into()))?;
        let position = first
            .get("new_position")
            .or_else(|| first.get("position"))
            .or_else(|| first.get("line"))
            .and_then(|value| value.as_u64())
            .unwrap_or(1);
        let url = format!("{repo_url}/pulls/{number}/reviews/{thread_id}/comments");
        let payload = json!({ "body": body, "path": path, "new_position": position });
        send_mutation_with_retry(|| {
            self.request(http, Method::POST, url.clone(), token)
                .json(&payload)
        })
        .await?;
        self.cache.clear();
        Ok(())
    }

    async fn pull_request_jobs(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
    ) -> Result<Vec<CiJob>, ForgeError> {
        let repo_url = self.owned_repo_url(account, repo_full_name)?;
        let Some(sha) = self
            .pr_head_sha(http, account, token, &repo_url, number)
            .await?
        else {
            return Ok(Vec::new());
        };
        let mut jobs = Vec::new();
        for run in self
            .action_runs(http, account, token, &repo_url, &sha)
            .await?
            .into_iter()
            .take(3)
        {
            let Some(run_id) = run.get("id").and_then(|value| value.as_u64()) else {
                continue;
            };
            let workflow = run
                .get("name")
                .or_else(|| run.get("title"))
                .and_then(|value| value.as_str())
                .unwrap_or("workflow");
            for job in self
                .action_jobs(http, account, token, &repo_url, run_id)
                .await?
            {
                let status = job
                    .get("status")
                    .and_then(|value| value.as_str())
                    .unwrap_or("waiting");
                let conclusion = job
                    .get("conclusion")
                    .and_then(|value| value.as_str())
                    .unwrap_or("");
                let state = if matches!(status, "completed" | "success" | "failure") {
                    match conclusion {
                        "success" => "success",
                        "failure" | "cancelled" | "timed_out" => "failure",
                        _ if status == "success" => "success",
                        _ if status == "failure" => "failure",
                        _ => "neutral",
                    }
                } else if matches!(status, "running" | "in_progress" | "queued" | "waiting") {
                    "pending"
                } else {
                    "neutral"
                };
                jobs.push(CiJob {
                    id: job
                        .get("id")
                        .and_then(|value| value.as_u64())
                        .map(|id| id.to_string())
                        .unwrap_or_default(),
                    name: job
                        .get("name")
                        .and_then(|value| value.as_str())
                        .unwrap_or("job")
                        .to_owned(),
                    state: state.to_owned(),
                    description: if conclusion.is_empty() {
                        format!("{workflow} · {status}")
                    } else {
                        format!("{workflow} · {conclusion}")
                    },
                    url: job
                        .get("html_url")
                        .or_else(|| job.get("url"))
                        .and_then(|value| value.as_str())
                        .map(str::to_owned),
                });
            }
        }
        Ok(jobs)
    }

    async fn pull_request_check_logs(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
    ) -> Result<String, ForgeError> {
        let repo_url = self.owned_repo_url(account, repo_full_name)?;
        let Some(sha) = self
            .pr_head_sha(http, account, token, &repo_url, number)
            .await?
        else {
            return Ok("No check output was provided by this forge for this pull request.".into());
        };
        let mut logs = String::new();
        let mut any = false;
        for run in self
            .action_runs(http, account, token, &repo_url, &sha)
            .await?
            .into_iter()
            .take(3)
        {
            let Some(run_id) = run.get("id").and_then(|value| value.as_u64()) else {
                continue;
            };
            for job in self
                .action_jobs(http, account, token, &repo_url, run_id)
                .await?
            {
                let status = job
                    .get("status")
                    .and_then(|value| value.as_str())
                    .unwrap_or("");
                let conclusion = job
                    .get("conclusion")
                    .and_then(|value| value.as_str())
                    .unwrap_or("");
                if !matches!(status, "failure" | "failed")
                    && !matches!(conclusion, "failure" | "cancelled" | "timed_out")
                {
                    continue;
                }
                let Some(job_id) = job.get("id").and_then(|value| value.as_u64()) else {
                    continue;
                };
                let name = job
                    .get("name")
                    .and_then(|value| value.as_str())
                    .unwrap_or("job");
                let url = format!("{repo_url}/actions/jobs/{job_id}/logs");
                let text = async {
                    let response =
                        send_with_retry(|| self.request(http, Method::GET, url.clone(), token))
                            .await?;
                    Ok::<_, ForgeError>(response.text().await?)
                }
                .await;
                any = true;
                logs.push_str(&format!("== {name} [{status} {conclusion}] ==\n"));
                match text {
                    Ok(text) => {
                        let tail_start = text.len().saturating_sub(8000);
                        logs.push_str(&text[tail_start..]);
                    }
                    Err(err) => logs.push_str(&format!("Could not load job log: {err}\n")),
                }
                logs.push('\n');
                if logs.len() > 20_000 {
                    logs.truncate(20_000);
                    logs.push_str("\n… logs truncated");
                    break;
                }
            }
        }
        if !any {
            logs.push_str("No check output was provided by this forge for this pull request.");
        }
        Ok(logs)
    }

    async fn rerun_failed_checks(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
    ) -> Result<(), ForgeError> {
        let repo_url = self.owned_repo_url(account, repo_full_name)?;
        let Some(sha) = self
            .pr_head_sha(http, account, token, &repo_url, number)
            .await?
        else {
            return Err(ForgeError::Unsupported(
                "pull request has no head SHA".into(),
            ));
        };
        let mut any = false;
        for run in self
            .action_runs(http, account, token, &repo_url, &sha)
            .await?
        {
            let conclusion = run
                .get("conclusion")
                .and_then(|value| value.as_str())
                .unwrap_or("");
            if !matches!(conclusion, "failure" | "cancelled" | "timed_out") {
                continue;
            }
            let Some(run_id) = run.get("id").and_then(|value| value.as_u64()) else {
                continue;
            };
            let url = format!("{repo_url}/actions/runs/{run_id}/rerun");
            send_mutation_with_retry(|| {
                self.request(http, Method::POST, url.clone(), token)
                    .json(&json!({}))
            })
            .await?;
            any = true;
        }
        if !any {
            return Err(ForgeError::Unsupported(
                "no failed workflow runs to re-run".into(),
            ));
        }
        Ok(())
    }

    async fn cancel_checks(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
    ) -> Result<(), ForgeError> {
        let repo_url = self.owned_repo_url(account, repo_full_name)?;
        let Some(sha) = self
            .pr_head_sha(http, account, token, &repo_url, number)
            .await?
        else {
            return Err(ForgeError::Unsupported(
                "pull request has no head SHA".into(),
            ));
        };
        let mut any = false;
        for run in self
            .action_runs(http, account, token, &repo_url, &sha)
            .await?
        {
            let status = run
                .get("status")
                .and_then(|value| value.as_str())
                .unwrap_or("");
            if !matches!(status, "running" | "in_progress" | "queued" | "waiting") {
                continue;
            }
            let Some(run_id) = run.get("id").and_then(|value| value.as_u64()) else {
                continue;
            };
            let url = format!("{repo_url}/actions/runs/{run_id}/cancel");
            send_mutation_with_retry(|| {
                self.request(http, Method::POST, url.clone(), token)
                    .json(&json!({}))
            })
            .await?;
            any = true;
        }
        if !any {
            return Err(ForgeError::Unsupported(
                "no running workflow runs to cancel".into(),
            ));
        }
        Ok(())
    }

    async fn pull_request_checks(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
    ) -> Result<Vec<CheckStatus>, ForgeError> {
        let repo_url = self.owned_repo_url(account, repo_full_name)?;
        let pr_url = format!("{repo_url}/pulls/{number}");
        let pr_response =
            send_with_retry(|| self.request(http, Method::GET, pr_url.clone(), token)).await?;
        let pr: serde_json::Value = pr_response.json().await?;
        let head_ref = pr
            .get("head")
            .and_then(|head| head.get("ref"))
            .and_then(|value| value.as_str())
            .unwrap_or_default()
            .to_owned();
        if head_ref.is_empty() {
            return Ok(Vec::new());
        }
        let url = format!("{repo_url}/commits/{head_ref}/status");
        let response =
            match send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await {
                Ok(response) => response,
                Err(ForgeError::Api { status: 404, .. }) => return Ok(Vec::new()),
                Err(err) => return Err(err),
            };
        let raw: serde_json::Value = response.json().await?;
        let items = raw
            .get("statuses")
            .and_then(|value| value.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(items
            .into_iter()
            .map(|item| {
                let state = match item
                    .get("status")
                    .and_then(|value| value.as_str())
                    .unwrap_or("")
                {
                    "success" => "success",
                    "failure" | "error" => "failure",
                    "pending" | "running" => "pending",
                    "cancelled" => "cancelled",
                    "skipped" => "neutral",
                    _ => "neutral",
                };
                CheckStatus {
                    name: item
                        .get("context")
                        .and_then(|value| value.as_str())
                        .unwrap_or("status")
                        .to_owned(),
                    state: state.to_owned(),
                    description: item
                        .get("description")
                        .and_then(|value| value.as_str())
                        .unwrap_or("")
                        .to_owned(),
                    url: item
                        .get("target_url")
                        .and_then(|value| value.as_str())
                        .filter(|url| !url.is_empty())
                        .map(str::to_owned),
                }
            })
            .collect())
    }

    async fn commit_checks(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        sha: &str,
    ) -> Result<Vec<CheckStatus>, ForgeError> {
        let sha = sha.trim();
        if sha.is_empty() {
            return Ok(Vec::new());
        }
        let repo_url = self.owned_repo_url(account, repo_full_name)?;
        let url = format!("{repo_url}/commits/{sha}/status");
        let response =
            match send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await {
                Ok(response) => response,
                Err(ForgeError::Api { status: 404, .. }) => return Ok(Vec::new()),
                Err(err) => return Err(err),
            };
        let raw: serde_json::Value = response.json().await.unwrap_or_default();
        let items = raw
            .get("statuses")
            .and_then(|value| value.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(items
            .into_iter()
            .map(|item| {
                let state = match item
                    .get("status")
                    .and_then(|value| value.as_str())
                    .unwrap_or("")
                {
                    "success" => "success",
                    "failure" | "error" => "failure",
                    "pending" | "running" => "pending",
                    "cancelled" => "cancelled",
                    "skipped" => "neutral",
                    _ => "neutral",
                };
                CheckStatus {
                    name: item
                        .get("context")
                        .and_then(|value| value.as_str())
                        .unwrap_or("status")
                        .to_owned(),
                    state: state.to_owned(),
                    description: item
                        .get("description")
                        .and_then(|value| value.as_str())
                        .unwrap_or("")
                        .to_owned(),
                    url: item
                        .get("target_url")
                        .and_then(|value| value.as_str())
                        .filter(|url| !url.is_empty())
                        .map(str::to_owned),
                }
            })
            .collect())
    }

    async fn list_notifications(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
    ) -> Result<Vec<Notification>, ForgeError> {
        let url = format!("{}/notifications", self.api_base(&account.host));
        let raw: Vec<CbNotification> =
            collect_offset_pages_cached(&self.cache, &url, 50, |url, etag| {
                self.cached_get(http, url, token, etag)
            })
            .await?;
        Ok(raw
            .into_iter()
            .map(|n| {
                let repo_full_name = n
                    .repository
                    .as_ref()
                    .map(|r| r.full_name.clone())
                    .unwrap_or_default();
                let repo_html_url = n
                    .repository
                    .as_ref()
                    .map(|r| r.html_url.clone())
                    .unwrap_or_else(|| account.web_base());
                let subject_type =
                    SubjectType::parse(n.subject.as_ref().map(|s| s.ty.as_str()).unwrap_or(""));
                let subject_title = n
                    .subject
                    .as_ref()
                    .map(|s| s.title.clone())
                    .unwrap_or_else(|| repo_full_name.clone());
                let html_url = n
                    .subject
                    .as_ref()
                    .and_then(|s| {
                        s.html_url
                            .clone()
                            .or_else(|| s.latest_comment_html_url.clone())
                    })
                    .unwrap_or(repo_html_url);
                Notification {
                    id: n.id.to_string(),
                    account_id: intern(&account.id),
                    repo_full_name: intern(&repo_full_name),
                    subject_title,
                    subject_type,
                    reason: n
                        .reason
                        .filter(|reason| !reason.is_empty())
                        .unwrap_or_else(|| subject_type.as_str().to_owned()),
                    unread: n.unread,
                    html_url,
                    updated_at: n.updated_at,
                }
            })
            .collect())
    }

    async fn list_issues(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
    ) -> Result<Vec<Issue>, ForgeError> {
        // Forgejo's issue endpoints can also contain pull requests; drop those.
        let url = format!(
            "{}/issues?state=all",
            self.owned_repo_url(account, repo_full_name)?
        );
        let raw: Vec<CbIssue> = collect_offset_pages_cached(&self.cache, &url, 50, |url, etag| {
            self.cached_get(http, url, token, etag)
        })
        .await?;
        Ok(raw
            .into_iter()
            .filter(|issue| issue.pull_request.is_none())
            .map(|issue| merge_issue(issue, account.id.clone(), repo_full_name))
            .collect())
    }

    async fn list_issues_page(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        page: u32,
        per_page: u32,
    ) -> Result<ItemPage<Issue>, ForgeError> {
        let url = format!(
            "{}/issues?state=all&limit={per_page}&page={page}",
            self.owned_repo_url(account, repo_full_name)?
        );
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await?;
        let raw: Vec<CbIssue> = response.json().await?;
        let has_more = raw.len() >= per_page as usize;
        let items = raw
            .into_iter()
            .filter(|issue| issue.pull_request.is_none())
            .map(|issue| merge_issue(issue, account.id.clone(), repo_full_name))
            .collect();
        Ok(ItemPage { items, has_more })
    }

    async fn list_pull_requests(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
    ) -> Result<Vec<PullRequest>, ForgeError> {
        let url = format!(
            "{}/pulls?state=all",
            self.owned_repo_url(account, repo_full_name)?
        );
        let raw: Vec<CbPull> = collect_offset_pages_cached(&self.cache, &url, 50, |url, etag| {
            self.cached_get(http, url, token, etag)
        })
        .await?;
        Ok(raw
            .into_iter()
            .map(|pull| merge_pull(pull, account.id.clone(), repo_full_name))
            .collect())
    }

    async fn list_pull_requests_page(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        page: u32,
        per_page: u32,
    ) -> Result<ItemPage<PullRequest>, ForgeError> {
        let url = format!(
            "{}/pulls?state=all&limit={per_page}&page={page}",
            self.owned_repo_url(account, repo_full_name)?
        );
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await?;
        let raw: Vec<CbPull> = response.json().await?;
        let has_more = raw.len() >= per_page as usize;
        let items = raw
            .into_iter()
            .map(|pull| merge_pull(pull, account.id.clone(), repo_full_name))
            .collect();
        Ok(ItemPage { items, has_more })
    }

    async fn list_comments(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
    ) -> Result<Vec<Comment>, ForgeError> {
        let url = format!(
            "{}/issues/{number}/comments",
            self.owned_repo_url(account, repo_full_name)?
        );
        let raw: Vec<CbComment> =
            collect_offset_pages_cached(&self.cache, &url, 50, |url, etag| {
                self.cached_get(http, url, token, etag)
            })
            .await?;
        Ok(raw.into_iter().map(merge_comment).collect())
    }

    async fn create_comment(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
        body: &str,
    ) -> Result<Comment, ForgeError> {
        let url = format!(
            "{}/issues/{number}/comments",
            self.owned_repo_url(account, repo_full_name)?
        );
        let payload = json!({ "body": body });
        let response = send_mutation_with_retry(|| {
            self.request(http, Method::POST, url.clone(), token)
                .json(&payload)
        })
        .await?;
        let raw: CbComment = response.json().await?;
        self.cache.clear();
        Ok(merge_comment(raw))
    }

    fn supports_reactions(&self) -> bool {
        true
    }

    fn supports_reviewers(&self) -> bool {
        true
    }

    async fn update_comment(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        _number: u64,
        comment_id: &str,
        body: &str,
    ) -> Result<Comment, ForgeError> {
        let url = format!(
            "{}/issues/comments/{comment_id}",
            self.owned_repo_url(account, repo_full_name)?
        );
        let payload = json!({ "body": body });
        let response = send_mutation_with_retry(|| {
            self.request(http, Method::PATCH, url.clone(), token)
                .json(&payload)
        })
        .await?;
        let raw: CbComment = response.json().await?;
        self.cache.clear();
        Ok(merge_comment(raw))
    }

    async fn delete_comment(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        _number: u64,
        comment_id: &str,
    ) -> Result<(), ForgeError> {
        let url = format!(
            "{}/issues/comments/{comment_id}",
            self.owned_repo_url(account, repo_full_name)?
        );
        send_mutation_with_retry(|| self.request(http, Method::DELETE, url.clone(), token)).await?;
        self.cache.clear();
        Ok(())
    }

    async fn issue_reactions(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
    ) -> Result<Vec<Reaction>, ForgeError> {
        let url = format!(
            "{}/issues/{number}/reactions",
            self.owned_repo_url(account, repo_full_name)?
        );
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await?;
        let raw: Vec<CbReaction> = response.json().await.unwrap_or_default();
        Ok(aggregate_reactions(
            raw.into_iter().map(|reaction| {
                (
                    reaction.content,
                    reaction
                        .user
                        .is_some_and(|user| user.login.eq_ignore_ascii_case(&account.username)),
                )
            }),
            &[],
        ))
    }

    async fn toggle_reaction(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
        content: &str,
        active: bool,
    ) -> Result<(), ForgeError> {
        let repo_url = self.owned_repo_url(account, repo_full_name)?;
        if active {
            let list_url = format!("{repo_url}/issues/{number}/reactions");
            let response =
                send_with_retry(|| self.request(http, Method::GET, list_url.clone(), token))
                    .await?;
            let raw: Vec<CbReaction> = response.json().await.unwrap_or_default();
            if raw.iter().any(|reaction| {
                reaction.content == content
                    && reaction
                        .user
                        .as_ref()
                        .is_some_and(|user| user.login.eq_ignore_ascii_case(&account.username))
            }) {
                let url = format!("{repo_url}/issues/{number}/reactions/{content}");
                send_mutation_with_retry(|| self.request(http, Method::DELETE, url.clone(), token))
                    .await?;
            }
        } else {
            let url = format!("{repo_url}/issues/{number}/reactions");
            let payload = json!({ "content": content });
            send_mutation_with_retry(|| {
                self.request(http, Method::POST, url.clone(), token)
                    .json(&payload)
            })
            .await?;
        }
        self.cache.clear();
        Ok(())
    }

    async fn comment_reactions(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        _number: u64,
        comment_id: &str,
    ) -> Result<Vec<Reaction>, ForgeError> {
        let url = format!(
            "{}/issues/comments/{comment_id}/reactions",
            self.owned_repo_url(account, repo_full_name)?
        );
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await?;
        let raw: Vec<CbReaction> = response.json().await.unwrap_or_default();
        Ok(aggregate_reactions(
            raw.into_iter().map(|reaction| {
                (
                    reaction.content,
                    reaction
                        .user
                        .is_some_and(|user| user.login.eq_ignore_ascii_case(&account.username)),
                )
            }),
            &[],
        ))
    }

    async fn toggle_comment_reaction(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        _number: u64,
        comment_id: &str,
        content: &str,
        active: bool,
    ) -> Result<(), ForgeError> {
        let repo_url = self.owned_repo_url(account, repo_full_name)?;
        let base_url = format!("{repo_url}/issues/comments/{comment_id}/reactions");
        if active {
            let response =
                send_with_retry(|| self.request(http, Method::GET, base_url.clone(), token))
                    .await?;
            let raw: Vec<CbReaction> = response.json().await.unwrap_or_default();
            if raw.iter().any(|reaction| {
                reaction.content == content
                    && reaction
                        .user
                        .as_ref()
                        .is_some_and(|user| user.login.eq_ignore_ascii_case(&account.username))
            }) {
                let url = format!("{base_url}/{content}");
                send_mutation_with_retry(|| self.request(http, Method::DELETE, url.clone(), token))
                    .await?;
            }
        } else {
            let payload = json!({ "content": content });
            send_mutation_with_retry(|| {
                self.request(http, Method::POST, base_url.clone(), token)
                    .json(&payload)
            })
            .await?;
        }
        self.cache.clear();
        Ok(())
    }

    async fn pull_request_reviewers(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
    ) -> Result<Vec<String>, ForgeError> {
        let url = format!(
            "{}/pulls/{number}",
            self.owned_repo_url(account, repo_full_name)?
        );
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await?;
        let raw: serde_json::Value = response.json().await?;
        Ok(raw
            .get("requested_reviewers")
            .and_then(|value| value.as_array())
            .into_iter()
            .flatten()
            .filter_map(|user| {
                user.get("login")
                    .or_else(|| user.get("username"))
                    .and_then(|value| value.as_str())
                    .map(str::to_owned)
            })
            .collect())
    }

    async fn update_pull_request_reviewers(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
        add: &[String],
        remove: &[String],
    ) -> Result<(), ForgeError> {
        let url = format!(
            "{}/pulls/{number}/requested_reviewers",
            self.owned_repo_url(account, repo_full_name)?
        );
        if !add.is_empty() {
            let payload = json!({ "reviewers": add });
            send_mutation_with_retry(|| {
                self.request(http, Method::POST, url.clone(), token)
                    .json(&payload)
            })
            .await?;
        }
        if !remove.is_empty() {
            let payload = json!({ "reviewers": remove });
            send_mutation_with_retry(|| {
                self.request(http, Method::DELETE, url.clone(), token)
                    .json(&payload)
            })
            .await?;
        }
        self.cache.clear();
        Ok(())
    }

    async fn update_issue(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
        update: &ItemUpdate,
    ) -> Result<Issue, ForgeError> {
        let url = format!(
            "{}/issues/{number}",
            self.owned_repo_url(account, repo_full_name)?
        );
        let payload = item_update_payload(update);
        let response = send_mutation_with_retry(|| {
            self.request(http, Method::PATCH, url.clone(), token)
                .json(&payload)
        })
        .await?;
        let raw: CbIssue = response.json().await?;
        self.cache.clear();
        Ok(merge_issue(raw, account.id.clone(), repo_full_name))
    }

    async fn update_pull_request(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
        update: &ItemUpdate,
    ) -> Result<PullRequest, ForgeError> {
        let (owner, repo) = split_repo(repo_full_name)?;
        let base = self.api_base(&account.host);
        let mut metadata = serde_json::Map::new();
        if let Some(title) = &update.title {
            metadata.insert("title".into(), json!(title));
        }
        if let Some(body) = &update.body {
            metadata.insert("body".into(), json!(body));
        }
        let metadata = serde_json::Value::Object(metadata);
        let has_metadata = update.title.is_some() || update.body.is_some();
        if has_metadata {
            let url = format!("{base}/repos/{owner}/{repo}/pulls/{number}");
            send_mutation_with_retry(|| {
                self.request(http, Method::PATCH, url.clone(), token)
                    .json(&metadata)
            })
            .await?;
        }
        // Forgejo changes pull request open/closed state through the issue API.
        if let Some(state) = update.state.and_then(ItemState::api_state) {
            let url = format!("{base}/repos/{owner}/{repo}/issues/{number}");
            let payload = json!({ "state": state });
            send_mutation_with_retry(|| {
                self.request(http, Method::PATCH, url.clone(), token)
                    .json(&payload)
            })
            .await?;
        }
        self.cache.clear();
        let url = format!("{base}/repos/{owner}/{repo}/pulls/{number}");
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await?;
        let raw: CbPull = response.json().await?;
        Ok(merge_pull(raw, account.id.clone(), repo_full_name))
    }

    async fn list_labels(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
    ) -> Result<Vec<Label>, ForgeError> {
        let url = format!("{}/labels", self.owned_repo_url(account, repo_full_name)?);
        let raw: Vec<CbLabel> = collect_offset_pages_cached(&self.cache, &url, 50, |url, etag| {
            self.cached_get(http, url, token, etag)
        })
        .await?;
        Ok(raw
            .into_iter()
            .map(|label| Label {
                name: label.name,
                color: label.color,
                description: label.description,
            })
            .collect())
    }

    async fn set_labels(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
        labels: &[String],
    ) -> Result<(), ForgeError> {
        let labels_url = format!("{}/labels", self.owned_repo_url(account, repo_full_name)?);
        let raw: Vec<CbLabel> =
            collect_offset_pages_cached(&self.cache, &labels_url, 50, |url, etag| {
                self.cached_get(http, url, token, etag)
            })
            .await?;
        let mut ids = Vec::with_capacity(labels.len());
        for name in labels {
            let id = raw
                .iter()
                .find(|label| label.name == *name)
                .and_then(|label| label.id)
                .ok_or_else(|| {
                    ForgeError::Unsupported(format!(
                        "label '{name}' does not exist in the repository"
                    ))
                })?;
            ids.push(id);
        }
        let url = format!(
            "{}/issues/{number}/labels",
            self.owned_repo_url(account, repo_full_name)?
        );
        let payload = json!({ "labels": ids });
        send_with_retry(|| {
            self.request(http, Method::PUT, url.clone(), token)
                .json(&payload)
        })
        .await?;
        self.cache.clear();
        Ok(())
    }

    async fn list_assignees(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
    ) -> Result<Vec<String>, ForgeError> {
        let url = format!(
            "{}/assignees",
            self.owned_repo_url(account, repo_full_name)?
        );
        let raw: Vec<CbUserShort> =
            collect_offset_pages_cached(&self.cache, &url, 50, |url, etag| {
                self.cached_get(http, url, token, etag)
            })
            .await?;
        Ok(raw.into_iter().map(|user| user.login).collect())
    }

    async fn list_milestones(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
    ) -> Result<Vec<Milestone>, ForgeError> {
        let url = format!(
            "{}/milestones?state=open",
            self.owned_repo_url(account, repo_full_name)?
        );
        let raw: Vec<CbMilestone> =
            collect_offset_pages_cached(&self.cache, &url, 50, |url, etag| {
                self.cached_get(http, url, token, etag)
            })
            .await?;
        Ok(raw
            .into_iter()
            .map(|milestone| Milestone {
                id: milestone.id.to_string(),
                title: milestone.title,
            })
            .collect())
    }

    async fn set_assignees(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
        assignees: &[String],
    ) -> Result<(), ForgeError> {
        let url = format!(
            "{}/issues/{number}",
            self.owned_repo_url(account, repo_full_name)?
        );
        let payload = json!({ "assignees": assignees });
        send_with_retry(|| {
            self.request(http, Method::PATCH, url.clone(), token)
                .json(&payload)
        })
        .await?;
        self.cache.clear();
        Ok(())
    }

    async fn set_milestone(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
        milestone: Option<&Milestone>,
    ) -> Result<(), ForgeError> {
        let url = format!(
            "{}/issues/{number}",
            self.owned_repo_url(account, repo_full_name)?
        );
        let milestone_id = match milestone {
            Some(milestone) => milestone.id.parse::<u64>().map_err(|_| {
                ForgeError::Unsupported(format!("invalid Forgejo milestone id '{}'", milestone.id))
            })?,
            None => 0,
        };
        let payload = json!({ "milestone": milestone_id });
        send_with_retry(|| {
            self.request(http, Method::PATCH, url.clone(), token)
                .json(&payload)
        })
        .await?;
        self.cache.clear();
        Ok(())
    }

    async fn merge_pull_request(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
        method: MergeMethod,
    ) -> Result<PullRequest, ForgeError> {
        let url = format!(
            "{}/pulls/{number}/merge",
            self.owned_repo_url(account, repo_full_name)?
        );
        let payload = json!({
            "Do": method.as_str(),
            "delete_branch_after_merge": false,
        });
        send_mutation_with_retry(|| {
            self.request(http, Method::POST, url.clone(), token)
                .json(&payload)
        })
        .await?;
        self.cache.clear();
        let url = format!(
            "{}/pulls/{number}",
            self.owned_repo_url(account, repo_full_name)?
        );
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await?;
        let raw: CbPull = response.json().await?;
        Ok(merge_pull(raw, account.id.clone(), repo_full_name))
    }

    async fn list_reviews(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
    ) -> Result<Vec<Review>, ForgeError> {
        let url = format!(
            "{}/pulls/{number}/reviews",
            self.owned_repo_url(account, repo_full_name)?
        );
        let raw: Vec<CbReview> = collect_offset_pages_cached(&self.cache, &url, 50, |url, etag| {
            self.cached_get(http, url, token, etag)
        })
        .await?;
        Ok(raw
            .into_iter()
            .map(|review| Review {
                id: review.id.to_string(),
                author: review
                    .reviewer
                    .or(review.user)
                    .map(|user| user.login)
                    .unwrap_or_default(),
                state: review.state.unwrap_or_default(),
                body: review.body.filter(|body| !body.is_empty()),
                submitted_at: review.submitted_at,
            })
            .collect())
    }

    async fn submit_review(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
        event: ReviewEvent,
        body: &str,
        comments: &[ReviewCommentInput],
    ) -> Result<(), ForgeError> {
        let url = format!(
            "{}/pulls/{number}/reviews",
            self.owned_repo_url(account, repo_full_name)?
        );
        let items: Vec<_> = comments
            .iter()
            .map(|comment| {
                json!({
                    "path": comment.path,
                    "body": comment.body,
                    "new_position": comment.line,
                })
            })
            .collect();
        let payload = json!({
            "event": event.forgejo_event(),
            "body": body,
            "comments": items,
        });
        send_mutation_with_retry(|| {
            self.request(http, Method::POST, url.clone(), token)
                .json(&payload)
        })
        .await?;
        self.cache.clear();
        Ok(())
    }

    async fn create_issue(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        title: &str,
        body: &str,
    ) -> Result<Issue, ForgeError> {
        let url = format!("{}/issues", self.owned_repo_url(account, repo_full_name)?);
        let payload = json!({ "title": title, "body": body });
        let response = send_mutation_with_retry(|| {
            self.request(http, Method::POST, url.clone(), token)
                .json(&payload)
        })
        .await?;
        let raw: CbIssue = response.json().await?;
        self.cache.clear();
        Ok(merge_issue(raw, account.id.clone(), repo_full_name))
    }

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
    ) -> Result<PullRequest, ForgeError> {
        let url = format!("{}/pulls", self.owned_repo_url(account, repo_full_name)?);
        let payload = json!({
            "title": title,
            "body": body,
            "head": head,
            "base": base,
            "draft": draft,
        });
        let response = send_mutation_with_retry(|| {
            self.request(http, Method::POST, url.clone(), token)
                .json(&payload)
        })
        .await?;
        let raw: CbPull = response.json().await?;
        self.cache.clear();
        Ok(merge_pull(raw, account.id.clone(), repo_full_name))
    }

    async fn mark_notification_read(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        notification_id: &str,
    ) -> Result<(), ForgeError> {
        let url = format!(
            "{}/notifications/threads/{notification_id}?to-status=read",
            self.api_base(&account.host)
        );
        send_with_retry(|| self.request(http, Method::PATCH, url.clone(), token)).await?;
        self.cache.clear();
        Ok(())
    }

    async fn mark_all_notifications_read(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
    ) -> Result<(), ForgeError> {
        let notifications = self.list_notifications(http, account, token).await?;
        for notification in notifications.into_iter().filter(|note| note.unread) {
            self.mark_notification_read(http, account, token, &notification.id)
                .await?;
        }
        Ok(())
    }
}

fn normalize_commit_status(status: &str) -> String {
    match status.to_ascii_lowercase().as_str() {
        "removed" | "deleted" => "removed".to_owned(),
        "added" => "added".to_owned(),
        "renamed" => "renamed".to_owned(),
        "copied" => "copied".to_owned(),
        "changed" | "modified" => "modified".to_owned(),
        other => other.to_owned(),
    }
}

fn clean_diff_path(raw: &str) -> Option<String> {
    let cleaned = raw.trim_end_matches('\r').trim();
    if cleaned == "/dev/null" || cleaned.is_empty() {
        return None;
    }
    let cleaned = cleaned.trim_matches('"');
    let cleaned = cleaned
        .strip_prefix("a/")
        .or_else(|| cleaned.strip_prefix("b/"))
        .unwrap_or(cleaned);
    (!cleaned.is_empty()).then(|| cleaned.to_owned())
}

/// Turn a unified `git diff` into per-file entries for the commit viewer.
fn parse_unified_diff(diff: &str) -> Vec<CommitDiffFile> {
    struct Block {
        old: Option<String>,
        new: Option<String>,
        status: Option<String>,
        lines: Vec<String>,
    }

    fn flush(block: Block, files: &mut Vec<CommitDiffFile>) {
        let path = block
            .new
            .clone()
            .or_else(|| block.old.clone())
            .unwrap_or_default();
        if path.is_empty() {
            return;
        }
        let had_old = block.old.is_some();
        let had_new = block.new.is_some();
        let previous_path = block.old.filter(|old| old != &path);
        let status = block.status.unwrap_or_else(|| {
            if previous_path.is_some() {
                "renamed".to_owned()
            } else if !had_old && had_new {
                "added".to_owned()
            } else if !had_new && had_old {
                "removed".to_owned()
            } else {
                "modified".to_owned()
            }
        });
        let additions = block
            .lines
            .iter()
            .filter(|line| line.starts_with('+'))
            .count() as u32;
        let deletions = block
            .lines
            .iter()
            .filter(|line| line.starts_with('-'))
            .count() as u32;
        let patch = (!block.lines.is_empty()).then(|| block.lines.join("\n"));
        files.push(CommitDiffFile {
            path,
            previous_path,
            status,
            additions,
            deletions,
            patch,
        });
    }

    let mut files = Vec::new();
    let mut current: Option<Block> = None;
    for line in diff.lines() {
        if let Some(rest) = line.strip_prefix("diff --git ") {
            if let Some(block) = current.take() {
                flush(block, &mut files);
            }
            let (old, new) = if let Some(index) = rest.find(" b/") {
                let old = rest[..index].strip_prefix("a/").unwrap_or(&rest[..index]);
                let new = &rest[index + 1..];
                let new = new.strip_prefix("b/").unwrap_or(new);
                (clean_diff_path(old), clean_diff_path(new))
            } else {
                (None, None)
            };
            current = Some(Block {
                old,
                new,
                status: None,
                lines: Vec::new(),
            });
            continue;
        }
        let Some(block) = current.as_mut() else {
            continue;
        };
        if !block.lines.is_empty() {
            block.lines.push(line.to_owned());
            continue;
        }
        if line.starts_with("@@") {
            block.lines.push(line.to_owned());
        } else if line.starts_with("new file mode ") {
            block.status = Some("added".to_owned());
        } else if line.starts_with("deleted file mode ") {
            block.status = Some("removed".to_owned());
        } else if let Some(rest) = line.strip_prefix("rename from ") {
            block.old = clean_diff_path(rest);
            block.status = Some("renamed".to_owned());
        } else if let Some(rest) = line.strip_prefix("rename to ") {
            block.new = clean_diff_path(rest);
            block.status = Some("renamed".to_owned());
        } else if let Some(rest) = line.strip_prefix("--- ") {
            block.old = clean_diff_path(rest);
            if block.old.is_none() {
                block.status = Some("added".to_owned());
            }
        } else if let Some(rest) = line.strip_prefix("+++ ") {
            block.new = clean_diff_path(rest);
            if block.new.is_none() {
                block.status = Some("removed".to_owned());
            }
        }
    }
    if let Some(block) = current {
        flush(block, &mut files);
    }
    files
}

fn merge_commit(raw: CbCommitEntry) -> RepoCommit {
    RepoCommit {
        sha: raw.sha,
        message: commit_summary(&raw.commit.message),
        author: raw.commit.author.name,
        avatar_url: intern_opt_string(raw.author.and_then(|author| author.avatar_url)),
        date: raw.commit.author.date,
        html_url: raw.html_url,
    }
}

fn merge_release(release: CbRelease) -> RepoRelease {
    RepoRelease {
        id: release.id.to_string(),
        name: release.name.unwrap_or_else(|| release.tag_name.clone()),
        tag: release.tag_name,
        body: release.body,
        published_at: release.published_at,
        html_url: release.html_url,
        prerelease: release.prerelease.unwrap_or(false),
        assets: release
            .assets
            .into_iter()
            .map(|asset| ReleaseAsset {
                name: asset.name,
                size: asset.size,
                download_count: asset.download_count,
                download_url: asset.browser_download_url,
                digest: None,
            })
            .collect(),
        source_zip: release.zipball_url,
        source_tar: release.tarball_url,
    }
}

fn normalize_timeline_event(raw: serde_json::Value) -> Option<TimelineEvent> {
    let kind = raw
        .get("type")
        .or_else(|| raw.get("event"))
        .and_then(|value| value.as_str())
        .unwrap_or("activity")
        .to_owned();
    let actor = raw
        .get("user")
        .or_else(|| raw.get("actor"))
        .and_then(|actor| actor.get("login").or_else(|| actor.get("username")))
        .and_then(|login| login.as_str())
        .unwrap_or("ghost")
        .to_owned();
    let avatar_url = raw
        .get("user")
        .or_else(|| raw.get("actor"))
        .and_then(|actor| actor.get("avatar_url"))
        .and_then(|url| url.as_str())
        .map(str::to_owned);
    let label_name = raw
        .get("label")
        .and_then(|label| label.get("name"))
        .and_then(|name| name.as_str());
    let assignee = raw
        .get("assignee")
        .and_then(|user| user.get("login").or_else(|| user.get("username")))
        .and_then(|login| login.as_str());
    let summary = match kind.as_str() {
        "comment" => "commented".to_owned(),
        "close" => "closed this".to_owned(),
        "reopen" => "reopened this".to_owned(),
        "label" => label_name
            .map(|name| format!("added label {name}"))
            .unwrap_or_else(|| "added a label".to_owned()),
        "unlabel" => label_name
            .map(|name| format!("removed label {name}"))
            .unwrap_or_else(|| "removed a label".to_owned()),
        "milestone" => "updated the milestone".to_owned(),
        "assignee" => assignee
            .map(|login| format!("assigned @{login}"))
            .unwrap_or_else(|| "changed assignees".to_owned()),
        "pull_push" => "pushed commits".to_owned(),
        "pull_ref" => "referenced this".to_owned(),
        "review" => "reviewed changes".to_owned(),
        other => other.replace('_', " "),
    };
    let created_at = raw
        .get("created_at")
        .and_then(|value| value.as_str())
        .and_then(|value| value.parse::<DateTime<Utc>>().ok());
    Some(TimelineEvent {
        kind,
        actor,
        avatar_url,
        summary,
        created_at,
    })
}

fn merge_repo(raw: CbRepo, account: &Account) -> Repo {
    let upstream = raw.parent.map(|parent| RepoUpstream {
        full_name: parent.full_name,
        html_url: parent.html_url,
    });
    let owner_is_me = raw
        .full_name
        .split('/')
        .next()
        .is_some_and(|owner| owner.eq_ignore_ascii_case(&account.username));
    let admin = owner_is_me
        || raw
            .permissions
            .as_ref()
            .is_some_and(|permissions| permissions.admin);
    let push = admin
        || raw
            .permissions
            .as_ref()
            .is_some_and(|permissions| permissions.push);
    let permissions = RepoPermissions {
        push,
        triage: push,
        admin,
    };
    Repo {
        id: format!("{}:{}", account.id, raw.full_name),
        account_id: account.id.clone(),
        forge: account.forge.clone(),
        full_name: raw.full_name,
        description: raw.description,
        private: raw.private,
        fork: raw.fork,
        upstream,
        default_branch: raw.default_branch.unwrap_or_else(|| "main".into()),
        language: raw.language,
        stars: raw.stars_count.unwrap_or_default(),
        forks: raw.forks_count.unwrap_or_default(),
        open_issues: raw.open_issues_count.unwrap_or_default(),
        updated_at: raw.updated_at,
        html_url: raw.html_url,
        homepage: raw.website.filter(|value| !value.trim().is_empty()),
        topics: raw.topics,
        archived: raw.archived,
        permissions,
    }
}

fn merge_issue(raw: CbIssue, account_id: String, repo_full_name: &str) -> Issue {
    Issue {
        id: raw.html_url.clone(),
        account_id: intern_string(account_id),
        repo_full_name: intern(repo_full_name),
        number: raw.number,
        title: raw.title,
        body: raw.body,
        state: if raw.state.as_deref() == Some("closed") {
            ItemState::Closed
        } else {
            ItemState::Open
        },
        author: raw.user.login,
        avatar_url: intern_opt_string(raw.user.avatar_url),
        labels: raw.labels.into_iter().map(|l| l.name).collect(),
        assignees: raw.assignees.into_iter().map(|user| user.login).collect(),
        milestone: merge_milestone(raw.milestone),
        comments: raw.comments.unwrap_or_default(),
        html_url: raw.html_url,
        created_at: raw.created_at,
    }
}

fn merge_milestone(raw: Option<CbMilestone>) -> Option<Milestone> {
    raw.map(|milestone| Milestone {
        id: milestone.id.to_string(),
        title: milestone.title,
    })
}

fn merge_pull(raw: CbPull, account_id: String, repo_full_name: &str) -> PullRequest {
    let state = if raw.draft {
        ItemState::Draft
    } else if raw.merged || raw.merged_at.is_some() {
        ItemState::Merged
    } else if raw.state.as_deref() == Some("closed") {
        ItemState::Closed
    } else {
        ItemState::Open
    };
    PullRequest {
        id: raw.html_url.clone(),
        account_id: intern_string(account_id),
        repo_full_name: intern(repo_full_name),
        number: raw.number,
        title: raw.title,
        body: raw.body,
        state,
        draft: raw.draft,
        head: raw.head.ref_name,
        base: raw.base.ref_name,
        author: raw.user.login,
        avatar_url: intern_opt_string(raw.user.avatar_url),
        labels: raw.labels.into_iter().map(|label| label.name).collect(),
        assignees: raw.assignees.into_iter().map(|user| user.login).collect(),
        milestone: merge_milestone(raw.milestone),
        html_url: raw.html_url,
        created_at: raw.created_at,
    }
}

fn aggregate_reactions(
    reactions: impl Iterator<Item = (String, bool)>,
    order: &[&str],
) -> Vec<Reaction> {
    let mut counts: std::collections::BTreeMap<String, (u64, bool)> =
        std::collections::BTreeMap::new();
    for (content, mine) in reactions {
        let entry = counts.entry(content).or_insert((0, false));
        entry.0 += 1;
        entry.1 |= mine;
    }
    let mut result: Vec<Reaction> = order
        .iter()
        .filter_map(|content| {
            counts.remove(*content).map(|(count, reacted)| Reaction {
                content: (*content).to_owned(),
                count,
                reacted,
            })
        })
        .collect();
    for (content, (count, reacted)) in counts {
        result.push(Reaction {
            content,
            count,
            reacted,
        });
    }
    result
}

fn merge_comment(raw: CbComment) -> Comment {
    Comment {
        id: raw.id.to_string(),
        author: raw.user.login,
        avatar_url: intern_opt_string(raw.user.avatar_url),
        body: raw.body.unwrap_or_default(),
        created_at: raw.created_at,
        html_url: raw.html_url,
    }
}

#[derive(Debug, Deserialize)]
struct CbUser {
    login: String,
    full_name: Option<String>,
    avatar_url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CbUserProfile {
    login: String,
    #[serde(default)]
    full_name: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    avatar_url: Option<String>,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    followers_count: Option<u64>,
    #[serde(default)]
    following_count: Option<u64>,
    #[serde(default)]
    created: Option<DateTime<Utc>>,
}

#[derive(Debug, Deserialize)]
struct CbHeatmapEntry {
    #[serde(default)]
    timestamp: i64,
    #[serde(default)]
    contributions: i64,
}

#[derive(Debug, Deserialize)]
struct CbSearchResponse {
    #[serde(default)]
    ok: bool,
    #[serde(default, deserialize_with = "crate::forge::deserialize_null_default")]
    data: Vec<CbRepo>,
    #[serde(default)]
    error: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CbRepoDetails {
    #[serde(default)]
    default_branch: Option<String>,
    #[serde(default)]
    parent: Option<CbRepoRef>,
}

#[derive(Debug, Deserialize)]
struct CbRepoRef {
    full_name: String,
    html_url: String,
}

#[derive(Debug, Default, Deserialize)]
struct CbPermissions {
    #[serde(default)]
    admin: bool,
    #[serde(default)]
    push: bool,
}

#[derive(Debug, Deserialize)]
struct CbRepo {
    #[serde(default)]
    permissions: Option<CbPermissions>,
    #[serde(default)]
    website: Option<String>,
    #[serde(default, deserialize_with = "crate::forge::deserialize_null_default")]
    topics: Vec<String>,
    #[serde(default)]
    archived: bool,
    full_name: String,
    description: Option<String>,
    #[serde(default)]
    private: bool,
    #[serde(default)]
    fork: bool,
    #[serde(default)]
    parent: Option<CbRepoRef>,
    default_branch: Option<String>,
    language: Option<String>,
    #[serde(default, alias = "stargazers_count")]
    stars_count: Option<u64>,
    #[serde(default)]
    forks_count: Option<u64>,
    #[serde(default)]
    open_issues_count: Option<u64>,
    updated_at: Option<DateTime<Utc>>,
    html_url: String,
}

#[derive(Debug, Deserialize)]
struct CbSubject {
    title: String,
    #[serde(rename = "type")]
    ty: String,
    html_url: Option<String>,
    latest_comment_html_url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CbNotificationRepo {
    full_name: String,
    html_url: String,
}

#[derive(Debug, Deserialize)]
struct CbNotification {
    id: u64,
    unread: bool,
    #[serde(default)]
    reason: Option<String>,
    updated_at: Option<DateTime<Utc>>,
    subject: Option<CbSubject>,
    repository: Option<CbNotificationRepo>,
}

#[derive(Debug, Deserialize)]
struct CbMilestone {
    id: u64,
    title: String,
}

#[derive(Debug, Deserialize)]
struct CbUserShort {
    login: String,
    #[serde(default)]
    avatar_url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CbLabel {
    #[serde(default)]
    id: Option<u64>,
    name: String,
    #[serde(default)]
    color: Option<String>,
    #[serde(default)]
    description: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CbIssue {
    number: u64,
    title: String,
    body: Option<String>,
    state: Option<String>,
    user: CbUserShort,
    #[serde(default, deserialize_with = "crate::forge::deserialize_null_default")]
    labels: Vec<CbLabel>,
    #[serde(default, deserialize_with = "crate::forge::deserialize_null_default")]
    assignees: Vec<CbUserShort>,
    #[serde(default)]
    milestone: Option<CbMilestone>,
    comments: Option<u64>,
    html_url: String,
    created_at: Option<DateTime<Utc>>,
    /// Present when the item is actually a pull request.
    #[serde(default)]
    pull_request: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
struct CbReview {
    id: u64,
    #[serde(default)]
    reviewer: Option<CbUserShort>,
    #[serde(default)]
    user: Option<CbUserShort>,
    #[serde(default)]
    state: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    submitted_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Deserialize)]
struct CbReaction {
    content: String,
    #[serde(default)]
    user: Option<CbUserShort>,
}

#[derive(Debug, Deserialize)]
struct CbComment {
    id: u64,
    user: CbUserShort,
    body: Option<String>,
    created_at: Option<DateTime<Utc>>,
    html_url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CbBranch {
    #[serde(rename = "ref")]
    ref_name: String,
}

#[derive(Debug, Deserialize)]
struct CbBranchInfo {
    name: String,
}

#[derive(Debug, Deserialize)]
struct CbContentEntry {
    #[serde(default)]
    sha: Option<String>,
    name: String,
    path: String,
    #[serde(rename = "type", default)]
    ty: Option<String>,
    #[serde(default)]
    size: Option<u64>,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    content: Option<String>,
    #[serde(default)]
    encoding: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CbSingleCommit {
    sha: String,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    author: Option<CbCommitUser>,
    #[serde(default)]
    created: Option<DateTime<Utc>>,
    commit: CbCommitInner,
    #[serde(default)]
    stats: Option<CbCommitStats>,
    #[serde(default, deserialize_with = "crate::forge::deserialize_null_default")]
    files: Vec<CbAffectedFile>,
}

#[derive(Debug, Deserialize)]
struct CbCommitStats {
    #[serde(default)]
    additions: u32,
    #[serde(default)]
    deletions: u32,
}

#[derive(Debug, Deserialize)]
struct CbAffectedFile {
    filename: String,
    #[serde(default)]
    status: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CbCommitEntry {
    sha: String,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    author: Option<CbCommitUser>,
    commit: CbCommitInner,
}

#[derive(Debug, Deserialize)]
struct CbCommitUser {
    #[serde(default)]
    avatar_url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CbCommitInner {
    message: String,
    author: CbCommitAuthor,
}

#[derive(Debug, Deserialize)]
struct CbCommitAuthor {
    name: String,
    date: Option<DateTime<Utc>>,
}

#[derive(Debug, Deserialize)]
struct CbTag {
    name: String,
    #[serde(default)]
    commit: Option<CbTagCommit>,
    #[serde(default)]
    zipball_url: Option<String>,
    #[serde(default)]
    tarball_url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CbTagCommit {
    #[serde(default)]
    sha: String,
    #[serde(default)]
    message: Option<String>,
    #[serde(default)]
    created_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Deserialize)]
struct CbRelease {
    #[serde(default)]
    id: u64,
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    published_at: Option<DateTime<Utc>>,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    prerelease: Option<bool>,
    #[serde(default, deserialize_with = "crate::forge::deserialize_null_default")]
    assets: Vec<CbReleaseAsset>,
    #[serde(default)]
    zipball_url: Option<String>,
    #[serde(default)]
    tarball_url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CbReleaseAsset {
    name: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    download_count: Option<u64>,
    browser_download_url: String,
}

#[derive(Debug, Deserialize)]
struct CbPull {
    number: u64,
    title: String,
    body: Option<String>,
    state: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    merged: bool,
    merged_at: Option<DateTime<Utc>>,
    head: CbBranch,
    base: CbBranch,
    user: CbUserShort,
    #[serde(default, deserialize_with = "crate::forge::deserialize_null_default")]
    labels: Vec<CbLabel>,
    #[serde(default, deserialize_with = "crate::forge::deserialize_null_default")]
    assignees: Vec<CbUserShort>,
    #[serde(default)]
    milestone: Option<CbMilestone>,
    html_url: String,
    created_at: Option<DateTime<Utc>>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codeberg_api_base_and_token_header() {
        let adapter = CodebergAdapter::new();
        assert_eq!(
            adapter.api_base("codeberg.org"),
            "https://codeberg.org/api/v1"
        );
        assert_eq!(adapter.auth_header("secret"), "token secret");
        assert!(!adapter.capabilities().oauth_device_flow);
        assert!(adapter.capabilities().oauth_pkce);
        let account = Account {
            id: "test".into(),
            forge: crate::model::ForgeKind::CODEBERG.into(),
            host: "codeberg.org".into(),
            username: "alice".into(),
            display_name: None,
            avatar_url: None,
            created_at: Utc::now(),
            token_scopes: Vec::new(),
            oauth_client_id: None,
            oauth_expires_at: None,
        };
        assert_eq!(
            adapter.owned_repo_url(&account, "alice/demo").unwrap(),
            "https://codeberg.org/api/v1/repos/alice/demo"
        );
    }

    #[test]
    fn decodes_forgejo_repo_with_aliased_stars() {
        let json = r#"{
            "full_name": "acme/app", "private": false, "fork": false,
            "default_branch": "main", "stars_count": 12, "html_url": "https://codeberg.org/acme/app"
        }"#;
        let repo: CbRepo = serde_json::from_str(json).unwrap();
        assert_eq!(repo.stars_count, Some(12));
        assert_eq!(repo.full_name, "acme/app");
    }
}
