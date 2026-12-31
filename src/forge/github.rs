//! GitHub REST API v3 adapter.

use crate::forge::{
    ForgeAdapter, ForgeError, ResponseCache, collect_linked_pages_cached, commit_summary,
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

const ACCEPT: &str = "application/vnd.github+json";
const API_VERSION: &str = "2022-11-28";

pub struct GithubAdapter {
    cache: ResponseCache,
}

impl GithubAdapter {
    pub fn new() -> Self {
        Self {
            cache: ResponseCache::new(),
        }
    }

    pub fn with_cache(cache: ResponseCache) -> Self {
        Self { cache }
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
        with_auth(http.request(method, url), token, self)
            .header(header::ACCEPT, ACCEPT)
            .header("X-GitHub-Api-Version", API_VERSION)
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
            .json::<GhRepoDetails>()
            .await
            .ok()
            .and_then(|info| info.default_branch)
    }

    fn graphql_url(&self, host: &str) -> String {
        let host = normalize_host(host, self.default_host());
        if host.starts_with("http://") || host.starts_with("https://") {
            format!("{}/api/graphql", host.trim_end_matches('/'))
        } else if host.starts_with("127.0.0.1") || host.starts_with("localhost") {
            format!("http://{host}/api/graphql")
        } else {
            format!("https://{host}/api/graphql")
        }
    }

    async fn graphql(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        query: &str,
        variables: serde_json::Value,
    ) -> Result<serde_json::Value, ForgeError> {
        let url = self.graphql_url(&account.host);
        let payload = json!({ "query": query, "variables": variables });
        let response = send_mutation_with_retry(|| {
            with_auth(http.post(url.clone()), token, self)
                .header(header::ACCEPT, "application/json")
                .json(&payload)
        })
        .await?;
        let raw: serde_json::Value = response.json().await?;
        if let Some(errors) = raw.get("errors").and_then(|value| value.as_array())
            && !errors.is_empty()
        {
            let message = errors
                .iter()
                .filter_map(|error| error.get("message").and_then(|value| value.as_str()))
                .collect::<Vec<_>>()
                .join("; ");
            return Err(ForgeError::Unsupported(format!(
                "GitHub GraphQL error: {message}"
            )));
        }
        Ok(raw)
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
            .append_pair("per_page", "1");
        let response = send_with_retry(|| self.request(http, Method::GET, url.to_string(), token))
            .await
            .ok()?;
        let raw: Vec<GhCommitEntry> = response.json().await.ok()?;
        raw.into_iter().next().map(merge_commit)
    }
}

impl Default for GithubAdapter {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl ForgeAdapter for GithubAdapter {
    fn kind(&self) -> &str {
        "github"
    }

    fn label(&self) -> &'static str {
        "GitHub"
    }

    fn default_host(&self) -> &'static str {
        "github.com"
    }

    fn capabilities(&self) -> ForgeCapabilities {
        ForgeCapabilities {
            notifications: true,
            create_issue: true,
            create_pull_request: true,
            oauth_device_flow: true,
            oauth_pkce: false,
        }
    }

    fn api_base(&self, host: &str) -> String {
        let host = normalize_host(host, self.default_host());
        if host == "github.com" {
            "https://api.github.com".into()
        } else if host.starts_with("127.0.0.1") || host.starts_with("localhost") {
            format!("http://{host}/api/v3")
        } else {
            format!("https://{host}/api/v3")
        }
    }

    fn auth_header(&self, token: &str) -> String {
        format!("Bearer {token}")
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
        // Classic PATs report scopes in `X-OAuth-Scopes`; fine-grained tokens
        // omit the header (scopes are per-repository and cannot be listed).
        let token_scopes = response
            .headers()
            .get("x-oauth-scopes")
            .and_then(|value| value.to_str().ok())
            .map(|value| {
                value
                    .split(',')
                    .map(|scope| scope.trim().to_owned())
                    .filter(|scope| !scope.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        let user: GhUser = response.json().await?;
        Ok(RemoteUser {
            username: user.login,
            display_name: user.name,
            avatar_url: user.avatar_url,
            token_scopes,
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
        let raw: GhUserProfile = response.json().await?;
        let profile = UserProfile {
            login: raw.login,
            name: raw.name,
            bio: raw.bio,
            avatar_url: raw.avatar_url,
            html_url: raw.html_url,
            public_repos: raw.public_repos.unwrap_or_default(),
            followers: raw.followers.unwrap_or_default(),
            following: raw.following.unwrap_or_default(),
            created_at: raw.created_at,
        };
        let events_url = format!("{base}/users/{username}/events/public?per_page=100");
        let events: Vec<GhEvent> =
            collect_linked_pages_cached(&self.cache, events_url, |url, etag| {
                self.cached_get(http, url, token, etag)
            })
            .await?;
        let mut counts: BTreeMap<NaiveDate, u32> = BTreeMap::new();
        for event in events {
            if let Some(created) = event.created_at {
                *counts.entry(created.date_naive()).or_insert(0) += 1;
            }
        }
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
        let profile_future = async {
            let response =
                send_with_retry(|| self.request(http, Method::GET, profile_url.clone(), token))
                    .await?;
            let raw: GhUserProfile = response.json().await?;
            let is_organization = raw.account_type.as_deref() == Some("Organization");
            Ok::<_, ForgeError>((merge_user_profile(raw), is_organization))
        };
        let repos_url = format!("{base}/users/{username}/repos?per_page=100&sort=updated");
        let repos_future = async {
            let raw: Vec<GhRepo> =
                collect_linked_pages_cached(&self.cache, repos_url, |url, etag| {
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
        let (profile, is_organization) = profile_result?;
        Ok(OwnerProfile {
            profile,
            is_organization,
            repos: repos_result?,
        })
    }

    async fn list_repos(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
    ) -> Result<Vec<Repo>, ForgeError> {
        let url = format!(
            "{}/user/repos?per_page=100&sort=updated&affiliation=owner,collaborator,organization_member",
            self.api_base(&account.host)
        );
        let raw: Vec<GhRepo> = collect_linked_pages_cached(&self.cache, url, |url, etag| {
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
        let url = format!("{}/search/repositories", self.api_base(&account.host));
        let per_page = limit.clamp(1, 100).to_string();
        let response = send_with_retry(|| {
            self.request(http, Method::GET, url.clone(), token)
                .query(&[("q", query), ("per_page", per_page.as_str())])
        })
        .await?;
        let raw: GhSearchResponse = response.json().await?;
        Ok(raw
            .items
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
            && let Ok(info) = response.json::<GhRepoDetails>().await
        {
            default_branch = info.default_branch;
            upstream = info.parent.or(info.source).map(|parent| RepoUpstream {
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

        let branches_url = format!("{repo_url}/branches?per_page=100");
        let mut branches: Vec<String> = match collect_linked_pages_cached::<GhBranchInfo>(
            &self.cache,
            branches_url,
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

        let mut contents_url = reqwest::Url::parse(&format!("{repo_url}/contents"))
            .map_err(|err| ForgeError::Unsupported(format!("invalid contents URL: {err}")))?;
        {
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
                let raw: Vec<GhContentEntry> = response.json().await?;
                raw.into_iter()
                    .map(|entry| RepoEntry {
                        name: entry.name,
                        path: entry.path,
                        is_dir: entry.ty == "dir",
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
            .append_pair("per_page", "20");
        let commits = match send_with_retry(|| {
            self.request(http, Method::GET, commits_url.to_string(), token)
        })
        .await
        {
            Ok(response) => match response.json::<Vec<GhCommitEntry>>().await {
                Ok(raw) => raw.into_iter().take(20).map(merge_commit).collect(),
                Err(_) => Vec::new(),
            },
            Err(_) => Vec::new(),
        };

        let readme = if path.is_empty() {
            let mut readme: Option<RepoReadme> = None;
            for endpoint in [Some("readme"), None] {
                if readme.is_some() {
                    break;
                }
                let url = if endpoint.is_some() {
                    reqwest::Url::parse(&format!("{repo_url}/readme"))
                } else {
                    let Some(name) = entries
                        .iter()
                        .find(|entry| {
                            !entry.is_dir && entry.name.to_ascii_lowercase().starts_with("readme")
                        })
                        .map(|entry| entry.name.clone())
                    else {
                        continue;
                    };
                    let mut url =
                        reqwest::Url::parse(&format!("{repo_url}/contents")).map_err(|err| {
                            ForgeError::Unsupported(format!("invalid readme URL: {err}"))
                        })?;
                    if let Ok(mut segments) = url.path_segments_mut() {
                        segments.push(&name);
                    }
                    Ok(url)
                };
                let Ok(mut url) = url else {
                    continue;
                };
                url.query_pairs_mut().append_pair("ref", branch);
                let response =
                    send_with_retry(|| self.request(http, Method::GET, url.to_string(), token))
                        .await;
                if let Ok(response) = response {
                    let content = if endpoint.is_some() {
                        response.json::<GhReadme>().await.ok().and_then(|raw| {
                            raw.content.and_then(|content| {
                                decode_readme_content(&content, raw.encoding.as_deref()).map(
                                    |text| RepoReadme {
                                        path: raw.path,
                                        content: text,
                                        html_url: raw.html_url,
                                    },
                                )
                            })
                        })
                    } else {
                        response
                            .json::<GhContentEntry>()
                            .await
                            .ok()
                            .and_then(|raw| {
                                raw.content.and_then(|content| {
                                    decode_readme_content(&content, raw.encoding.as_deref()).map(
                                        |text| RepoReadme {
                                            path: raw.path,
                                            content: text,
                                            html_url: raw.html_url,
                                        },
                                    )
                                })
                            })
                    };
                    readme = content;
                }
            }
            readme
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
        releases_url.query_pairs_mut().append_pair("per_page", "10");
        let response =
            send_with_retry(|| self.request(http, Method::GET, releases_url.to_string(), token))
                .await?;
        let raw: Vec<GhRelease> = response.json().await?;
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
        tags_url.query_pairs_mut().append_pair("per_page", "100");
        let response =
            send_with_retry(|| self.request(http, Method::GET, tags_url.to_string(), token))
                .await?;
        let raw: Vec<GhTag> = response.json().await.unwrap_or_default();
        Ok(raw
            .into_iter()
            .map(|tag| RepoTag {
                html_url: Some(format!(
                    "{}/{}/tree/{}",
                    account.web_base(),
                    repo_full_name,
                    crate::forge::encode_uri_component(&tag.name)
                )),
                commit_sha: tag
                    .commit
                    .as_ref()
                    .map(|commit| commit.sha.clone())
                    .filter(|sha| !sha.is_empty()),
                commit_title: None,
                created_at: None,
                zip_url: tag.zipball_url,
                tar_url: tag.tarball_url,
                name: tag.name,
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
            let mut request = with_auth(http.request(Method::GET, url.to_owned()), token, self)
                .header(header::ACCEPT, "application/octet-stream");
            if let Some(start) = range_start.filter(|start| *start > 0) {
                request = request.header(header::RANGE, format!("bytes={start}-"));
            }
            request
        })
        .await?;
        if response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| value.starts_with("application/json"))
        {
            return Err(ForgeError::Unsupported(
                "the forge returned JSON metadata instead of file data".into(),
            ));
        }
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
        let raw: GhRepo = response.json().await?;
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
        let raw: GhContentEntry = response.json().await?;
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
                let raw: GhContentEntry = response.json().await?;
                raw.sha.ok_or_else(|| {
                    ForgeError::Unsupported("the forge did not return a file sha".into())
                })?
            }
        };
        let payload = json!({
            "message": message,
            "content": STANDARD.encode(content.as_bytes()),
            "sha": current_sha,
            "branch": if branch.trim().is_empty() { "main" } else { branch.trim() },
        });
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
        let url = format!("{repo_url}/commits/{sha}");
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await?;
        let raw: GhCommitDetail = response.json().await?;
        let files: Vec<CommitDiffFile> = raw
            .files
            .into_iter()
            .map(|file| CommitDiffFile {
                path: file.filename,
                previous_path: file.previous_filename,
                status: file.status.unwrap_or_else(|| "modified".to_owned()),
                additions: file.additions,
                deletions: file.deletions,
                patch: file.patch.filter(|patch| !patch.trim().is_empty()),
            })
            .collect();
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
            date: raw.commit.author.date,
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
                .append_pair("per_page", &per_page.to_string())
                .append_pair("page", &page.to_string());
        }
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.to_string(), token)).await?;
        let raw: Vec<GhCommitEntry> = response.json().await?;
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
            query.append_pair("per_page", "1").append_pair("page", "1");
        }
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.to_string(), token)).await?;
        let link = response
            .headers()
            .get(header::LINK)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let commits: Vec<GhCommitEntry> = response.json().await.unwrap_or_default();
        if let Some(last) = last_link_page(link.as_deref()) {
            Ok(last)
        } else {
            Ok(if commits.is_empty() { 0 } else { 1 })
        }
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

    async fn search_issues(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        query: &str,
        limit: usize,
    ) -> Result<Vec<GlobalSearchHit>, ForgeError> {
        let mut url =
            reqwest::Url::parse(&format!("{}/search/issues", self.api_base(&account.host)))
                .map_err(|err| ForgeError::Unsupported(format!("invalid search URL: {err}")))?;
        {
            let mut pairs = url.query_pairs_mut();
            pairs.append_pair("q", query.trim());
            pairs.append_pair("per_page", &limit.clamp(1, 50).to_string());
        }
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.to_string(), token)).await?;
        let raw: serde_json::Value = response.json().await?;
        let items = raw
            .get("items")
            .and_then(|value| value.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(items
            .into_iter()
            .filter_map(|item| {
                let html_url = item.get("html_url")?.as_str()?.to_owned();
                let is_pull = item
                    .get("pull_request")
                    .is_some_and(|value| !value.is_null());
                let repo_url = item
                    .get("repository_url")
                    .and_then(|value| value.as_str())
                    .unwrap_or_default();
                let repo = repo_url
                    .rsplit_once("/repos/")
                    .map(|(_, repo)| repo.to_owned())
                    .unwrap_or_default();
                let number = item
                    .get("number")
                    .and_then(|value| value.as_u64())
                    .unwrap_or(0);
                let state = item
                    .get("state")
                    .and_then(|value| value.as_str())
                    .unwrap_or("");
                Some(GlobalSearchHit {
                    account_id: account.id.clone(),
                    kind: if is_pull { "pull" } else { "issue" }.into(),
                    title: item
                        .get("title")
                        .and_then(|value| value.as_str())
                        .unwrap_or_default()
                        .to_owned(),
                    subtitle: format!("#{number} · {repo} · {state}"),
                    html_url,
                    author: item
                        .pointer("/user/login")
                        .and_then(|value| value.as_str())
                        .unwrap_or_default()
                        .to_owned(),
                    repo_full_name: repo,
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
        let query = if text.trim().is_empty() {
            format!("repo:{repo_full_name}")
        } else {
            format!("repo:{repo_full_name} {}", text.trim())
        };
        match self
            .search_issues(http, account, token, &query, limit)
            .await
        {
            Ok(hits) => Ok(hits),
            Err(ForgeError::Api {
                status: 404 | 422, ..
            }) => Err(ForgeError::Unsupported(format!(
                "repository {repo_full_name} was not found or is not accessible on this GitHub host"
            ))),
            Err(err) => Err(err),
        }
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
            reqwest::Url::parse(&format!("{}/search/users", self.api_base(&account.host)))
                .map_err(|err| ForgeError::Unsupported(format!("invalid search URL: {err}")))?;
        {
            let mut pairs = url.query_pairs_mut();
            pairs.append_pair("q", query.trim());
            pairs.append_pair("per_page", &limit.clamp(1, 50).to_string());
        }
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.to_string(), token)).await?;
        let raw: serde_json::Value = response.json().await?;
        let items = raw
            .get("items")
            .and_then(|value| value.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(items
            .into_iter()
            .filter_map(|item| {
                let login = item.get("login")?.as_str()?.to_owned();
                Some(GlobalSearchHit {
                    account_id: account.id.clone(),
                    kind: "user".into(),
                    title: login.clone(),
                    subtitle: "GitHub user".into(),
                    html_url: item
                        .get("html_url")
                        .and_then(|value| value.as_str())
                        .unwrap_or_default()
                        .to_owned(),
                    author: login,
                    repo_full_name: String::new(),
                })
            })
            .collect())
    }

    async fn search_code(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        query: &str,
        limit: usize,
    ) -> Result<Vec<GlobalSearchHit>, ForgeError> {
        let mut url = reqwest::Url::parse(&format!("{}/search/code", self.api_base(&account.host)))
            .map_err(|err| ForgeError::Unsupported(format!("invalid search URL: {err}")))?;
        {
            let mut pairs = url.query_pairs_mut();
            pairs.append_pair("q", query.trim());
            pairs.append_pair("per_page", &limit.clamp(1, 50).to_string());
        }
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.to_string(), token)).await?;
        let raw: serde_json::Value = response.json().await?;
        let items = raw
            .get("items")
            .and_then(|value| value.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(items
            .into_iter()
            .filter_map(|item| {
                let path = item.get("path")?.as_str()?.to_owned();
                let repo = item
                    .pointer("/repository/full_name")
                    .and_then(|value| value.as_str())
                    .unwrap_or_default()
                    .to_owned();
                let html_url = item.get("html_url")?.as_str()?.to_owned();
                Some(GlobalSearchHit {
                    account_id: account.id.clone(),
                    kind: "code".into(),
                    title: path.clone(),
                    subtitle: if repo.is_empty() {
                        path
                    } else {
                        format!("{repo} · {path}")
                    },
                    html_url,
                    author: item
                        .pointer("/repository/owner/login")
                        .and_then(|value| value.as_str())
                        .unwrap_or_default()
                        .to_owned(),
                    repo_full_name: repo,
                })
            })
            .collect())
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
        let url = url.to_string();
        let response = send_with_retry(|| {
            with_auth(http.request(Method::GET, url.clone()), token, self)
                .header(header::ACCEPT, "application/vnd.github.raw+json")
                .header("X-GitHub-Api-Version", API_VERSION)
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
            query.append_pair("per_page", &limit.max(1).to_string());
        }
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.to_string(), token)).await?;
        let raw: Vec<GhCommitEntry> = response.json().await?;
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
        let url = format!("{repo_url}/pulls/{number}/commits?per_page=100");
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await?;
        let raw: Vec<GhCommitEntry> = response.json().await?;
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
        let url = format!("{repo_url}/pulls/{number}/files?per_page=100");
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await?;
        let raw: Vec<GhCommitFile> = response.json().await?;
        Ok(raw
            .into_iter()
            .map(|file| CommitDiffFile {
                path: file.filename,
                previous_path: file.previous_filename,
                status: file.status.unwrap_or_else(|| "modified".to_owned()),
                additions: file.additions,
                deletions: file.deletions,
                patch: file.patch.filter(|patch| !patch.trim().is_empty()),
            })
            .collect())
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
        let url = format!("{repo_url}/issues/{number}/timeline?per_page=100");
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
            "prerelease": prerelease,
            "draft": false,
        });
        let response = send_mutation_with_retry(|| {
            self.request(http, Method::POST, url.clone(), token)
                .json(&payload)
        })
        .await?;
        let raw: GhRelease = response.json().await?;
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
        let raw: GhRelease = response.json().await?;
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
        let (owner, repo) = split_repo(repo_full_name)?;
        let upload_base = if self.api_base(&account.host) == "https://api.github.com" {
            "https://uploads.github.com".to_owned()
        } else if account.host.starts_with("http://") || account.host.starts_with("https://") {
            format!(
                "{}/api/uploads",
                account
                    .host
                    .trim_end_matches('/')
                    .trim_end_matches("/api/v3")
            )
        } else if account.host.starts_with("127.0.0.1") || account.host.starts_with("localhost") {
            format!("http://{}/api/uploads", account.host.trim_end_matches('/'))
        } else {
            format!("https://{}/api/uploads", account.host.trim_end_matches('/'))
        };
        let mut url = reqwest::Url::parse(&format!(
            "{upload_base}/repos/{owner}/{repo}/releases/{release_id}/assets"
        ))
        .map_err(|err| ForgeError::Unsupported(format!("invalid upload URL: {err}")))?;
        url.query_pairs_mut().append_pair("name", asset_name);
        let url = url.to_string();
        send_mutation_with_retry(|| {
            with_auth(http.request(Method::POST, url.clone()), token, self)
                .header(header::ACCEPT, "application/vnd.github+json")
                .header(header::CONTENT_TYPE, "application/octet-stream")
                .header("X-GitHub-Api-Version", API_VERSION)
                .body(bytes.clone())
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
        if watched {
            let payload = json!({ "subscribed": true });
            send_mutation_with_retry(|| {
                self.request(http, Method::PUT, url.clone(), token)
                    .json(&payload)
            })
            .await?;
        } else {
            send_mutation_with_retry(|| self.request(http, Method::DELETE, url.clone(), token))
                .await?;
        }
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
        let response =
            send_mutation_with_retry(|| self.request(http, Method::POST, url.clone(), token))
                .await?;
        let raw: GhRepo = response.json().await?;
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
                object.insert("gitignore_template".into(), json!(gitignore));
            }
            if let Some(license) = request
                .license
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
            {
                object.insert("license_template".into(), json!(license));
            }
        }
        let response = send_mutation_with_retry(|| {
            self.request(http, Method::POST, url.clone(), token)
                .json(&payload)
        })
        .await?;
        let raw: GhRepo = response.json().await?;
        self.cache.clear();
        Ok(merge_repo(raw, account))
    }

    async fn list_repo_owners(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
    ) -> Result<Vec<String>, ForgeError> {
        let url = format!("{}/user/orgs?per_page=100", self.api_base(&account.host));
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await?;
        let raw: Vec<serde_json::Value> = response.json().await.unwrap_or_default();
        Ok(raw
            .into_iter()
            .filter_map(|org| {
                org.get("login")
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
                object.insert("homepage".into(), json!(homepage));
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
        let mut raw: GhRepo = response.json().await?;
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

    async fn reply_review_thread(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        _repo_full_name: &str,
        _number: u64,
        thread_id: &str,
        body: &str,
    ) -> Result<(), ForgeError> {
        let query = r#"mutation($threadId:ID!,$body:String!){
  addPullRequestReviewThreadReply(input:{pullRequestReviewThreadId:$threadId, body:$body}){
    comment{ id }
  }
}"#;
        let raw = self
            .graphql(
                http,
                account,
                token,
                query,
                json!({ "threadId": thread_id, "body": body }),
            )
            .await?;
        if raw
            .pointer("/data/addPullRequestReviewThreadReply/comment/id")
            .is_none()
        {
            return Err(ForgeError::Unsupported(
                "GitHub did not confirm the review reply".into(),
            ));
        }
        self.cache.clear();
        Ok(())
    }

    async fn edit_review_comment(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        _repo_full_name: &str,
        _number: u64,
        comment_id: &str,
        body: &str,
    ) -> Result<(), ForgeError> {
        let query = r#"mutation($commentId:ID!,$body:String!){
  updatePullRequestReviewComment(input:{pullRequestReviewCommentId:$commentId, body:$body}){
    comment{ id }
  }
}"#;
        let raw = self
            .graphql(
                http,
                account,
                token,
                query,
                json!({ "commentId": comment_id, "body": body }),
            )
            .await?;
        if raw
            .pointer("/data/updatePullRequestReviewComment/comment/id")
            .is_none()
        {
            return Err(ForgeError::Unsupported(
                "GitHub did not confirm the review comment edit".into(),
            ));
        }
        self.cache.clear();
        Ok(())
    }

    fn supports_reactions(&self) -> bool {
        true
    }

    fn supports_reviewers(&self) -> bool {
        true
    }

    fn supports_draft_toggle(&self) -> bool {
        true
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

    async fn set_pull_request_draft(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
        draft: bool,
    ) -> Result<PullRequest, ForgeError> {
        let repo_url = self.owned_repo_url(account, repo_full_name)?;
        let pull_url = format!("{repo_url}/pulls/{number}");
        let response =
            send_with_retry(|| self.request(http, Method::GET, pull_url.clone(), token)).await?;
        let raw: serde_json::Value = response.json().await?;
        let node_id = raw
            .get("node_id")
            .and_then(|value| value.as_str())
            .ok_or_else(|| ForgeError::Unsupported("pull request has no node id".into()))?;
        let query = if draft {
            "mutation($id:ID!){convertPullRequestToDraft(input:{pullRequestId:$id}){pullRequest{id isDraft}}}"
        } else {
            "mutation($id:ID!){markPullRequestReadyForReview(input:{pullRequestId:$id}){pullRequest{id isDraft}}}"
        };
        self.graphql(http, account, token, query, json!({ "id": node_id }))
            .await?;
        self.cache.clear();
        let response =
            send_with_retry(|| self.request(http, Method::GET, pull_url.clone(), token)).await?;
        let raw: GhPull = response.json().await?;
        Ok(merge_pull(raw, account.id.clone(), repo_full_name))
    }

    async fn issue_reactions(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
    ) -> Result<Vec<Reaction>, ForgeError> {
        let repo_url = self.owned_repo_url(account, repo_full_name)?;
        let url = format!("{repo_url}/issues/{number}/reactions?per_page=100");
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await?;
        let raw: Vec<GhReaction> = response.json().await?;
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
        let list_url = format!("{repo_url}/issues/{number}/reactions?per_page=100");
        if active {
            let response =
                send_with_retry(|| self.request(http, Method::GET, list_url.clone(), token))
                    .await?;
            let raw: Vec<GhReaction> = response.json().await?;
            let mine = raw.into_iter().find(|reaction| {
                reaction.content == content
                    && reaction
                        .user
                        .as_ref()
                        .is_some_and(|user| user.login.eq_ignore_ascii_case(&account.username))
            });
            if let Some(reaction) = mine {
                let url = format!("{repo_url}/issues/{number}/reactions/{}", reaction.id);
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

    async fn issue_subscription(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
    ) -> Result<Option<bool>, ForgeError> {
        let repo_url = self.owned_repo_url(account, repo_full_name)?;
        let url = format!("{repo_url}/issues/{number}/subscription");
        match send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await {
            Ok(response) => {
                let raw: serde_json::Value = response.json().await.unwrap_or_default();
                Ok(Some(
                    raw.get("subscribed")
                        .and_then(|value| value.as_bool())
                        .unwrap_or(false),
                ))
            }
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
        let url = format!("{repo_url}/issues/{number}/subscription");
        if subscribed {
            let payload = json!({ "subscribed": true, "ignored": false });
            send_mutation_with_retry(|| {
                self.request(http, Method::PUT, url.clone(), token)
                    .json(&payload)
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
        let (owner, repo) = split_repo(repo_full_name)?;
        let query = r#"query($owner:String!,$repo:String!,$number:Int!){
  repository(owner:$owner,name:$repo){
    pullRequest(number:$number){
      reviewThreads(first:100){
        nodes{
          id
          isResolved
          isResolvable
          path
          line
          originalLine
          comments(first:50){
            nodes{
              id
              author{login avatarUrl}
              body
              createdAt
            }
          }
        }
      }
    }
  }
}"#;
        let raw = self
            .graphql(
                http,
                account,
                token,
                query,
                json!({ "owner": owner, "repo": repo, "number": number }),
            )
            .await?;
        let nodes = raw
            .pointer("/data/repository/pullRequest/reviewThreads/nodes")
            .and_then(|value| value.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(nodes
            .into_iter()
            .map(|node| {
                let comments = node
                    .get("comments")
                    .and_then(|comments| comments.get("nodes"))
                    .and_then(|value| value.as_array())
                    .map(|items| {
                        items
                            .iter()
                            .map(|comment| ReviewThreadComment {
                                id: comment
                                    .get("id")
                                    .and_then(|value| value.as_str())
                                    .unwrap_or_default()
                                    .to_owned(),
                                author: comment
                                    .pointer("/author/login")
                                    .and_then(|value| value.as_str())
                                    .unwrap_or("ghost")
                                    .to_owned(),
                                avatar_url: comment
                                    .pointer("/author/avatarUrl")
                                    .and_then(|value| value.as_str())
                                    .map(str::to_owned),
                                body: comment
                                    .get("body")
                                    .and_then(|value| value.as_str())
                                    .unwrap_or_default()
                                    .to_owned(),
                                created_at: comment
                                    .get("createdAt")
                                    .and_then(|value| value.as_str())
                                    .and_then(|value| {
                                        DateTime::parse_from_rfc3339(value)
                                            .ok()
                                            .map(|date| date.with_timezone(&Utc))
                                    }),
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let line = node
                    .get("line")
                    .and_then(|value| value.as_u64())
                    .or_else(|| node.get("originalLine").and_then(|value| value.as_u64()));
                ReviewThread {
                    id: node
                        .get("id")
                        .and_then(|value| value.as_str())
                        .unwrap_or_default()
                        .to_owned(),
                    path: node
                        .get("path")
                        .and_then(|value| value.as_str())
                        .unwrap_or_default()
                        .to_owned(),
                    line,
                    resolved: node.get("isResolved").and_then(|value| value.as_bool()),
                    resolvable: node
                        .get("isResolvable")
                        .and_then(|value| value.as_bool())
                        .unwrap_or(false),
                    comments,
                }
            })
            .collect())
    }

    #[allow(clippy::too_many_arguments)]
    async fn resolve_review_thread(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        _repo_full_name: &str,
        _number: u64,
        thread_id: &str,
        resolved: bool,
    ) -> Result<(), ForgeError> {
        let (mutation, field) = if resolved {
            ("resolveReviewThread", "resolveReviewThread")
        } else {
            ("unresolveReviewThread", "unresolveReviewThread")
        };
        let query = format!(
            "mutation($threadId:ID!){{ {mutation}(input:{{threadId:$threadId}}){{ thread {{ id isResolved }} }} }}"
        );
        let raw = self
            .graphql(
                http,
                account,
                token,
                &query,
                json!({ "threadId": thread_id }),
            )
            .await?;
        if raw.pointer(&format!("/data/{field}/thread/id")).is_none() {
            return Err(ForgeError::Unsupported(format!(
                "GitHub did not confirm {mutation}"
            )));
        }
        self.cache.clear();
        Ok(())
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
        let pr_url = format!("{repo_url}/pulls/{number}");
        let pr_response =
            send_with_retry(|| self.request(http, Method::GET, pr_url.clone(), token)).await?;
        let pr: serde_json::Value = pr_response.json().await?;
        let head_ref = pr
            .pointer("/head/ref")
            .and_then(|value| value.as_str())
            .unwrap_or_default()
            .to_owned();
        if head_ref.is_empty() {
            return Err(ForgeError::Unsupported(
                "the pull request has no head branch".into(),
            ));
        }
        let runs_url = format!("{repo_url}/commits/{head_ref}/check-runs?per_page=100");
        let response =
            send_with_retry(|| self.request(http, Method::GET, runs_url.clone(), token)).await?;
        let raw: serde_json::Value = response.json().await?;
        let mut logs = String::new();
        let mut any = false;
        for run in raw
            .get("check_runs")
            .and_then(|value| value.as_array())
            .into_iter()
            .flatten()
        {
            let name = run
                .get("name")
                .and_then(|value| value.as_str())
                .unwrap_or("check");
            let status = run
                .get("status")
                .and_then(|value| value.as_str())
                .unwrap_or("");
            let conclusion = run
                .get("conclusion")
                .and_then(|value| value.as_str())
                .unwrap_or("");
            let output = run.get("output");
            let title = output
                .and_then(|output| output.get("title"))
                .and_then(|value| value.as_str())
                .unwrap_or("");
            let summary = output
                .and_then(|output| output.get("summary"))
                .and_then(|value| value.as_str())
                .unwrap_or("");
            let text = output
                .and_then(|output| output.get("text"))
                .and_then(|value| value.as_str())
                .unwrap_or("");
            if title.is_empty() && summary.is_empty() && text.is_empty() && conclusion != "failure"
            {
                continue;
            }
            any = true;
            logs.push_str(&format!("== {name} [{status} {conclusion}] ==\n"));
            if !title.is_empty() {
                logs.push_str(title);
                logs.push('\n');
            }
            if !summary.is_empty() {
                logs.push_str(summary);
                logs.push('\n');
            }
            if !text.is_empty() {
                logs.push_str(text);
                logs.push('\n');
            }
            logs.push('\n');
            if logs.len() > 20_000 {
                logs.truncate(20_000);
                logs.push_str("\n… logs truncated");
                break;
            }
        }
        if let Some(head_sha) = pr
            .pointer("/head/sha")
            .and_then(|value| value.as_str())
            .filter(|sha| !sha.is_empty())
        {
            let runs_url = format!("{repo_url}/actions/runs?head_sha={head_sha}&per_page=3");
            if let Ok(response) =
                send_with_retry(|| self.request(http, Method::GET, runs_url.clone(), token)).await
                && let Ok(raw) = response.json::<serde_json::Value>().await
            {
                for run in raw
                    .get("workflow_runs")
                    .and_then(|value| value.as_array())
                    .into_iter()
                    .flatten()
                {
                    let Some(run_id) = run.get("id").and_then(|value| value.as_u64()) else {
                        continue;
                    };
                    let jobs_url = format!("{repo_url}/actions/runs/{run_id}/jobs?per_page=100");
                    let Ok(response) = send_with_retry(|| {
                        self.request(http, Method::GET, jobs_url.clone(), token)
                    })
                    .await
                    else {
                        continue;
                    };
                    let Ok(jobs) = response.json::<serde_json::Value>().await else {
                        continue;
                    };
                    for job in jobs
                        .get("jobs")
                        .and_then(|value| value.as_array())
                        .into_iter()
                        .flatten()
                    {
                        let Some(job_id) = job.get("id").and_then(|value| value.as_u64()) else {
                            continue;
                        };
                        let name = job
                            .get("name")
                            .and_then(|value| value.as_str())
                            .unwrap_or("job");
                        let conclusion = job
                            .get("conclusion")
                            .and_then(|value| value.as_str())
                            .unwrap_or("");
                        if !matches!(
                            conclusion,
                            "failure"
                                | "timed_out"
                                | "action_required"
                                | "cancelled"
                                | "startup_failure"
                        ) {
                            continue;
                        }
                        let log_url = format!("{repo_url}/actions/jobs/{job_id}/logs");
                        let log_text = async {
                            let response = send_with_retry(|| {
                                with_auth(http.request(Method::GET, log_url.clone()), token, self)
                                    .header(header::ACCEPT, "application/vnd.github+json")
                            })
                            .await?;
                            let bytes = response.bytes().await?;
                            if bytes.starts_with(b"PK") {
                                return Ok::<_, ForgeError>(
                                    "(log archive not expanded)".to_owned(),
                                );
                            }
                            Ok(String::from_utf8_lossy(&bytes).into_owned())
                        }
                        .await;
                        any = true;
                        logs.push_str(&format!("== {name} [{conclusion}] ==\n"));
                        match log_text {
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
                    if logs.len() > 20_000 {
                        break;
                    }
                }
            }
        }
        if !any {
            logs.push_str("No check output was provided by GitHub for this pull request.");
        }
        Ok(logs)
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
        let pr_response = send_with_retry(|| {
            self.request(
                http,
                Method::GET,
                format!("{repo_url}/pulls/{number}"),
                token,
            )
        })
        .await?;
        let pr: serde_json::Value = pr_response.json().await?;
        let Some(head_sha) = pr
            .pointer("/head/sha")
            .and_then(|value| value.as_str())
            .filter(|sha| !sha.is_empty())
            .map(str::to_owned)
        else {
            return Ok(Vec::new());
        };
        let runs_url = format!("{repo_url}/actions/runs?head_sha={head_sha}&per_page=5");
        let response =
            send_with_retry(|| self.request(http, Method::GET, runs_url.clone(), token)).await?;
        let runs: serde_json::Value = response.json().await?;
        let mut jobs = Vec::new();
        for run in runs
            .get("workflow_runs")
            .and_then(|value| value.as_array())
            .into_iter()
            .flatten()
            .take(3)
        {
            let Some(run_id) = run.get("id").and_then(|value| value.as_u64()) else {
                continue;
            };
            let workflow = run
                .get("name")
                .and_then(|value| value.as_str())
                .unwrap_or("");
            let jobs_url = format!("{repo_url}/actions/runs/{run_id}/jobs?per_page=100");
            let response =
                send_with_retry(|| self.request(http, Method::GET, jobs_url.clone(), token))
                    .await?;
            let raw: serde_json::Value = response.json().await?;
            for job in raw
                .get("jobs")
                .and_then(|value| value.as_array())
                .into_iter()
                .flatten()
            {
                let status = job
                    .get("status")
                    .and_then(|value| value.as_str())
                    .unwrap_or("queued");
                let conclusion = job
                    .get("conclusion")
                    .and_then(|value| value.as_str())
                    .unwrap_or("");
                let state = if status != "completed" {
                    "pending"
                } else {
                    match conclusion {
                        "success" => "success",
                        "failure" | "timed_out" | "action_required" | "startup_failure" => {
                            "failure"
                        }
                        "cancelled" => "cancelled",
                        "neutral" | "skipped" | "stale" => "neutral",
                        _ => "pending",
                    }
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
                    description: if workflow.is_empty() {
                        conclusion.to_owned()
                    } else {
                        format!("{workflow} · {conclusion}")
                    },
                    url: job
                        .get("html_url")
                        .and_then(|value| value.as_str())
                        .map(str::to_owned),
                });
            }
        }
        Ok(jobs)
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
        let pr_response = send_with_retry(|| {
            self.request(
                http,
                Method::GET,
                format!("{repo_url}/pulls/{number}"),
                token,
            )
        })
        .await?;
        let pr: serde_json::Value = pr_response.json().await?;
        let Some(head_sha) = pr
            .pointer("/head/sha")
            .and_then(|value| value.as_str())
            .filter(|sha| !sha.is_empty())
            .map(str::to_owned)
        else {
            return Ok(());
        };
        let runs_url = format!("{repo_url}/actions/runs?head_sha={head_sha}&per_page=10");
        let response =
            send_with_retry(|| self.request(http, Method::GET, runs_url.clone(), token)).await?;
        let runs: serde_json::Value = response.json().await?;
        let mut any = false;
        for run in runs
            .get("workflow_runs")
            .and_then(|value| value.as_array())
            .into_iter()
            .flatten()
        {
            let conclusion = run
                .get("conclusion")
                .and_then(|value| value.as_str())
                .unwrap_or("");
            if !matches!(
                conclusion,
                "failure" | "timed_out" | "cancelled" | "action_required" | "startup_failure"
            ) {
                continue;
            }
            let Some(run_id) = run.get("id").and_then(|value| value.as_u64()) else {
                continue;
            };
            let url = format!("{repo_url}/actions/runs/{run_id}/rerun-failed-jobs");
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
        self.cache.clear();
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
        let pr_response = send_with_retry(|| {
            self.request(
                http,
                Method::GET,
                format!("{repo_url}/pulls/{number}"),
                token,
            )
        })
        .await?;
        let pr: serde_json::Value = pr_response.json().await?;
        let Some(head_sha) = pr
            .pointer("/head/sha")
            .and_then(|value| value.as_str())
            .filter(|sha| !sha.is_empty())
            .map(str::to_owned)
        else {
            return Ok(());
        };
        let runs_url = format!("{repo_url}/actions/runs?head_sha={head_sha}&per_page=10");
        let response =
            send_with_retry(|| self.request(http, Method::GET, runs_url.clone(), token)).await?;
        let runs: serde_json::Value = response.json().await?;
        let mut any = false;
        for run in runs
            .get("workflow_runs")
            .and_then(|value| value.as_array())
            .into_iter()
            .flatten()
        {
            let status = run
                .get("status")
                .and_then(|value| value.as_str())
                .unwrap_or("");
            if !matches!(
                status,
                "queued" | "in_progress" | "waiting" | "requested" | "pending"
            ) {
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
        self.cache.clear();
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
        fetch_github_checks(self, http, token, &repo_url, &head_ref).await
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
        fetch_github_checks(self, http, token, &repo_url, sha).await
    }

    async fn list_notifications(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
    ) -> Result<Vec<Notification>, ForgeError> {
        let url = format!(
            "{}/notifications?per_page=100",
            self.api_base(&account.host)
        );
        let raw: Vec<GhNotification> =
            collect_linked_pages_cached(&self.cache, url, |url, etag| {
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
                let subject_url = n.subject.as_ref().and_then(|s| s.url.clone());
                let subject_type =
                    SubjectType::parse(n.subject.as_ref().map(|s| s.ty.as_str()).unwrap_or(""));
                let subject_title = n
                    .subject
                    .as_ref()
                    .map(|s| s.title.clone())
                    .unwrap_or_else(|| repo_full_name.clone());
                let html_url =
                    notification_html_url(subject_type, subject_url.as_deref(), &repo_html_url);
                Notification {
                    id: n.id,
                    account_id: intern(&account.id),
                    repo_full_name: intern(&repo_full_name),
                    subject_title,
                    subject_type,
                    reason: n.reason,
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
        // GitHub's /issues endpoint also returns pull requests; drop those.
        let url = format!(
            "{}/issues?state=all&per_page=100&sort=updated",
            self.owned_repo_url(account, repo_full_name)?
        );
        let raw: Vec<GhIssue> = collect_linked_pages_cached(&self.cache, url, |url, etag| {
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
            "{}/issues?state=all&per_page={per_page}&page={page}&sort=updated",
            self.owned_repo_url(account, repo_full_name)?
        );
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await?;
        let raw: Vec<GhIssue> = response.json().await?;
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
            "{}/pulls?state=all&per_page=100&sort=updated",
            self.owned_repo_url(account, repo_full_name)?
        );
        let raw: Vec<GhPull> = collect_linked_pages_cached(&self.cache, url, |url, etag| {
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
            "{}/pulls?state=all&per_page={per_page}&page={page}&sort=updated",
            self.owned_repo_url(account, repo_full_name)?
        );
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await?;
        let raw: Vec<GhPull> = response.json().await?;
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
            "{}/issues/{number}/comments?per_page=100",
            self.owned_repo_url(account, repo_full_name)?
        );
        let raw: Vec<GhComment> = collect_linked_pages_cached(&self.cache, url, |url, etag| {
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
        let raw: GhComment = response.json().await?;
        self.cache.clear();
        Ok(merge_comment(raw))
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
        let raw: GhComment = response.json().await?;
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
            "{}/issues/comments/{comment_id}/reactions?per_page=100",
            self.owned_repo_url(account, repo_full_name)?
        );
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await?;
        let raw: Vec<GhReaction> = response.json().await?;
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
        let list_url = format!("{repo_url}/issues/comments/{comment_id}/reactions?per_page=100");
        if active {
            let response =
                send_with_retry(|| self.request(http, Method::GET, list_url.clone(), token))
                    .await?;
            let raw: Vec<GhReaction> = response.json().await?;
            let mine = raw.into_iter().find(|reaction| {
                reaction.content == content
                    && reaction
                        .user
                        .as_ref()
                        .is_some_and(|user| user.login.eq_ignore_ascii_case(&account.username))
            });
            if let Some(reaction) = mine {
                let url = format!(
                    "{repo_url}/issues/comments/{comment_id}/reactions/{}",
                    reaction.id
                );
                send_mutation_with_retry(|| self.request(http, Method::DELETE, url.clone(), token))
                    .await?;
            }
        } else {
            let url = format!("{repo_url}/issues/comments/{comment_id}/reactions");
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
        let raw: GhIssue = response.json().await?;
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
        let url = format!(
            "{}/pulls/{number}",
            self.owned_repo_url(account, repo_full_name)?
        );
        let payload = item_update_payload(update);
        let response = send_mutation_with_retry(|| {
            self.request(http, Method::PATCH, url.clone(), token)
                .json(&payload)
        })
        .await?;
        let raw: GhPull = response.json().await?;
        self.cache.clear();
        Ok(merge_pull(raw, account.id.clone(), repo_full_name))
    }

    async fn list_labels(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
    ) -> Result<Vec<Label>, ForgeError> {
        let url = format!(
            "{}/labels?per_page=100",
            self.owned_repo_url(account, repo_full_name)?
        );
        let raw: Vec<GhLabel> = collect_linked_pages_cached(&self.cache, url, |url, etag| {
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
        let url = format!(
            "{}/issues/{number}/labels",
            self.owned_repo_url(account, repo_full_name)?
        );
        let payload = json!({ "labels": labels });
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
            "{}/assignees?per_page=100",
            self.owned_repo_url(account, repo_full_name)?
        );
        let raw: Vec<GhUserShort> = collect_linked_pages_cached(&self.cache, url, |url, etag| {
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
            "{}/milestones?state=open&per_page=100",
            self.owned_repo_url(account, repo_full_name)?
        );
        let raw: Vec<GhMilestone> = collect_linked_pages_cached(&self.cache, url, |url, etag| {
            self.cached_get(http, url, token, etag)
        })
        .await?;
        Ok(raw
            .into_iter()
            .map(|milestone| Milestone {
                id: milestone.number.to_string(),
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
        let milestone = match milestone {
            Some(milestone) => {
                let id = milestone.id.parse::<u64>().map_err(|_| {
                    ForgeError::Unsupported(format!(
                        "invalid GitHub milestone id '{}'",
                        milestone.id
                    ))
                })?;
                json!(id)
            }
            None => serde_json::Value::Null,
        };
        let payload = json!({ "milestone": milestone });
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
        let payload = json!({ "merge_method": method.as_str() });
        send_mutation_with_retry(|| {
            self.request(http, Method::PUT, url.clone(), token)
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
        let raw: GhPull = response.json().await?;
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
            "{}/pulls/{number}/reviews?per_page=100",
            self.owned_repo_url(account, repo_full_name)?
        );
        let raw: Vec<GhReview> = collect_linked_pages_cached(&self.cache, url, |url, etag| {
            self.cached_get(http, url, token, etag)
        })
        .await?;
        Ok(raw
            .into_iter()
            .map(|review| Review {
                id: review.id.to_string(),
                author: review.user.login,
                state: review.state,
                body: review.body,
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
        let mut payload = serde_json::Map::new();
        payload.insert("event".into(), json!(event.github_event()));
        if !body.trim().is_empty() {
            payload.insert("body".into(), json!(body));
        }
        if !comments.is_empty() {
            let items: Vec<_> = comments
                .iter()
                .map(|comment| {
                    json!({
                        "path": comment.path,
                        "line": comment.line,
                        "side": "RIGHT",
                        "body": comment.body,
                    })
                })
                .collect();
            payload.insert("comments".into(), json!(items));
        }
        let payload = serde_json::Value::Object(payload);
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
        let raw: GhIssue = response.json().await?;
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
        let raw: GhPull = response.json().await?;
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
            "{}/notifications/threads/{notification_id}",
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
        let url = format!("{}/notifications", self.api_base(&account.host));
        let payload = json!({ "read": true });
        send_with_retry(|| {
            self.request(http, Method::PUT, url.clone(), token)
                .json(&payload)
        })
        .await?;
        self.cache.clear();
        Ok(())
    }
}

/// Map GitHub's API subject URL to a browsable web URL.
pub fn notification_html_url(
    subject_type: SubjectType,
    subject_url: Option<&str>,
    repo_html_url: &str,
) -> String {
    if let Some(url) = subject_url
        && let Some(rest) = url.strip_prefix("https://api.github.com/repos/")
    {
        let parts: Vec<&str> = rest.split('/').collect();
        if parts.len() >= 4 {
            let owner = parts[0];
            let repo = parts[1];
            let kind = parts[2];
            let number = parts[3];
            let suffix = match (subject_type, kind) {
                (SubjectType::PullRequest, _) | (_, "pulls") => format!("pull/{number}"),
                (SubjectType::Issue, _) | (_, "issues") => format!("issues/{number}"),
                _ => return repo_html_url.to_owned(),
            };
            return if repo_html_url.starts_with("https://") {
                format!("{repo_html_url}/{suffix}")
            } else {
                format!("https://github.com/{owner}/{repo}/{suffix}")
            };
        }
    }
    repo_html_url.to_owned()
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

fn merge_commit(raw: GhCommitEntry) -> RepoCommit {
    RepoCommit {
        sha: raw.sha,
        message: commit_summary(&raw.commit.message),
        author: raw.commit.author.name,
        avatar_url: intern_opt_string(raw.author.and_then(|author| author.avatar_url)),
        date: raw.commit.author.date,
        html_url: raw.html_url,
    }
}

fn merge_user_profile(raw: GhUserProfile) -> UserProfile {
    UserProfile {
        login: raw.login,
        name: raw.name,
        bio: raw.bio,
        avatar_url: raw.avatar_url,
        html_url: raw.html_url,
        public_repos: raw.public_repos.unwrap_or_default(),
        followers: raw.followers.unwrap_or_default(),
        following: raw.following.unwrap_or_default(),
        created_at: raw.created_at,
    }
}

async fn fetch_github_checks(
    adapter: &GithubAdapter,
    http: &Client,
    token: &str,
    repo_url: &str,
    reference: &str,
) -> Result<Vec<CheckStatus>, ForgeError> {
    let mut checks = Vec::new();
    let runs_url = format!("{repo_url}/commits/{reference}/check-runs?per_page=100");
    let status_url = format!("{repo_url}/commits/{reference}/status");
    let (runs, statuses) = futures_util::future::join(
        async {
            let response =
                send_with_retry(|| adapter.request(http, Method::GET, runs_url.clone(), token))
                    .await?;
            let raw: serde_json::Value = response.json().await?;
            Ok::<_, ForgeError>(raw)
        },
        async {
            let response =
                send_with_retry(|| adapter.request(http, Method::GET, status_url.clone(), token))
                    .await?;
            let raw: serde_json::Value = response.json().await?;
            Ok::<_, ForgeError>(raw)
        },
    )
    .await;
    if let Ok(raw) = &runs
        && let Some(items) = raw.get("check_runs").and_then(|value| value.as_array())
    {
        for run in items {
            let name = run
                .get("name")
                .and_then(|value| value.as_str())
                .unwrap_or("check")
                .to_owned();
            let status = run
                .get("status")
                .and_then(|value| value.as_str())
                .unwrap_or("queued");
            let conclusion = run
                .get("conclusion")
                .and_then(|value| value.as_str())
                .unwrap_or_default();
            let state = if status != "completed" {
                "pending"
            } else {
                match conclusion {
                    "success" => "success",
                    "failure" | "timed_out" | "action_required" | "startup_failure" => "failure",
                    "cancelled" => "cancelled",
                    "neutral" | "skipped" | "stale" => "neutral",
                    _ => "pending",
                }
            };
            let description = run
                .get("output")
                .and_then(|output| output.get("title").or_else(|| output.get("summary")))
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .chars()
                .take(120)
                .collect::<String>();
            checks.push(CheckStatus {
                name,
                state: state.to_owned(),
                description: if description.is_empty() {
                    conclusion.to_owned()
                } else {
                    description
                },
                url: run
                    .get("html_url")
                    .and_then(|value| value.as_str())
                    .map(str::to_owned),
            });
        }
    }
    if let Ok(raw) = &statuses
        && let Some(items) = raw.get("statuses").and_then(|value| value.as_array())
    {
        for item in items {
            let state = match item
                .get("state")
                .and_then(|value| value.as_str())
                .unwrap_or("")
            {
                "success" => "success",
                "failure" | "error" => "failure",
                "pending" => "pending",
                _ => "neutral",
            };
            checks.push(CheckStatus {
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
                    .map(str::to_owned),
            });
        }
    }
    if runs.is_err() && statuses.is_err() {
        return Err(runs.err().unwrap_or_else(|| statuses.err().unwrap()));
    }
    Ok(checks)
}

fn merge_release(release: GhRelease) -> RepoRelease {
    RepoRelease {
        id: release.id.to_string(),
        name: release.name.unwrap_or_else(|| release.tag_name.clone()),
        tag: release.tag_name,
        body: release.body,
        published_at: release.published_at,
        html_url: release.html_url,
        prerelease: release.prerelease,
        assets: release
            .assets
            .into_iter()
            .map(|asset| ReleaseAsset {
                name: asset.name,
                size: asset.size,
                download_count: asset.download_count,
                download_url: asset.url.unwrap_or(asset.browser_download_url),
                digest: asset.digest.filter(|digest| !digest.trim().is_empty()),
            })
            .collect(),
        source_zip: release.zipball_url,
        source_tar: release.tarball_url,
    }
}

fn normalize_timeline_event(raw: serde_json::Value) -> Option<TimelineEvent> {
    let kind = raw
        .get("event")
        .and_then(|event| event.as_str())
        .unwrap_or("activity")
        .to_owned();
    let actor = raw
        .get("actor")
        .or_else(|| raw.get("user"))
        .and_then(|actor| actor.get("login"))
        .and_then(|login| login.as_str())
        .unwrap_or("ghost")
        .to_owned();
    let avatar_url = raw
        .get("actor")
        .or_else(|| raw.get("user"))
        .and_then(|actor| actor.get("avatar_url"))
        .and_then(|url| url.as_str())
        .map(str::to_owned);
    let summary = match kind.as_str() {
        "commented" => "commented".to_owned(),
        "closed" => "closed this".to_owned(),
        "reopened" => "reopened this".to_owned(),
        "merged" => "merged this".to_owned(),
        "labeled" => match raw
            .get("label")
            .and_then(|label| label.get("name"))
            .and_then(|name| name.as_str())
        {
            Some(name) => format!("added label {name}"),
            None => "added a label".to_owned(),
        },
        "unlabeled" => match raw
            .get("label")
            .and_then(|label| label.get("name"))
            .and_then(|name| name.as_str())
        {
            Some(name) => format!("removed label {name}"),
            None => "removed a label".to_owned(),
        },
        "assigned" => match raw
            .get("assignee")
            .and_then(|user| user.get("login"))
            .and_then(|login| login.as_str())
        {
            Some(login) => format!("assigned @{login}"),
            None => "assigned someone".to_owned(),
        },
        "unassigned" => match raw
            .get("assignee")
            .and_then(|user| user.get("login"))
            .and_then(|login| login.as_str())
        {
            Some(login) => format!("unassigned @{login}"),
            None => "unassigned someone".to_owned(),
        },
        "milestoned" => match raw
            .get("milestone")
            .and_then(|milestone| milestone.get("title"))
            .and_then(|title| title.as_str())
        {
            Some(title) => format!("added milestone {title}"),
            None => "added a milestone".to_owned(),
        },
        "demilestoned" => "removed a milestone".to_owned(),
        "renamed" => "renamed this".to_owned(),
        "referenced" => match raw
            .get("commit_id")
            .and_then(|id| id.as_str())
            .map(|id| id.chars().take(7).collect::<String>())
        {
            Some(short) => format!("referenced commit {short}"),
            None => "referenced a commit".to_owned(),
        },
        "reviewed" => "reviewed changes".to_owned(),
        other => other.replace('_', " "),
    };
    let created_at = raw
        .get("created_at")
        .or_else(|| raw.get("submitted_at"))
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

fn merge_repo(raw: GhRepo, account: &Account) -> Repo {
    let upstream = raw.parent.or(raw.source).map(|parent| RepoUpstream {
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
            .is_some_and(|permissions| permissions.push || permissions.maintain);
    let triage = push
        || raw
            .permissions
            .as_ref()
            .is_some_and(|permissions| permissions.triage);
    let permissions = RepoPermissions {
        push,
        triage,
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
        stars: raw.stargazers_count.unwrap_or_default(),
        forks: raw.forks_count.unwrap_or_default(),
        open_issues: raw.open_issues_count.unwrap_or_default(),
        // GitHub's `updated_at` only reflects repository metadata changes; use
        // `pushed_at` so Last updates shows the most recent actual code push.
        updated_at: raw.pushed_at.or(raw.updated_at),
        html_url: raw.html_url,
        homepage: raw.homepage.filter(|value| !value.trim().is_empty()),
        topics: raw.topics,
        archived: raw.archived,
        permissions,
    }
}

fn merge_issue(raw: GhIssue, account_id: String, repo_full_name: &str) -> Issue {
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

fn merge_milestone(raw: Option<GhMilestone>) -> Option<Milestone> {
    raw.map(|milestone| Milestone {
        id: milestone.number.to_string(),
        title: milestone.title,
    })
}

fn merge_pull(raw: GhPull, account_id: String, repo_full_name: &str) -> PullRequest {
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

fn merge_comment(raw: GhComment) -> Comment {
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
struct GhUser {
    login: String,
    name: Option<String>,
    avatar_url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GhUserProfile {
    login: String,
    name: Option<String>,
    bio: Option<String>,
    avatar_url: Option<String>,
    html_url: String,
    public_repos: Option<u64>,
    followers: Option<u64>,
    following: Option<u64>,
    created_at: Option<DateTime<Utc>>,
    #[serde(rename = "type", default)]
    account_type: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GhEvent {
    created_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Deserialize)]
struct GhRepoDetails {
    #[serde(default)]
    default_branch: Option<String>,
    #[serde(default)]
    parent: Option<GhRepoRef>,
    #[serde(default)]
    source: Option<GhRepoRef>,
}

#[derive(Debug, Deserialize)]
struct GhRepoRef {
    full_name: String,
    html_url: String,
}

#[derive(Debug, Default, Deserialize)]
struct GhRepoPermissions {
    #[serde(default)]
    admin: bool,
    #[serde(default)]
    maintain: bool,
    #[serde(default)]
    push: bool,
    #[serde(default)]
    triage: bool,
}

#[derive(Debug, Deserialize)]
struct GhRepo {
    #[serde(default)]
    permissions: Option<GhRepoPermissions>,
    #[serde(default)]
    homepage: Option<String>,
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
    parent: Option<GhRepoRef>,
    #[serde(default)]
    source: Option<GhRepoRef>,
    default_branch: Option<String>,
    language: Option<String>,
    stargazers_count: Option<u64>,
    forks_count: Option<u64>,
    open_issues_count: Option<u64>,
    updated_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pushed_at: Option<DateTime<Utc>>,
    html_url: String,
}

#[derive(Debug, Deserialize)]
struct GhSearchResponse {
    #[serde(default, deserialize_with = "crate::forge::deserialize_null_default")]
    items: Vec<GhRepo>,
}

#[derive(Debug, Deserialize)]
struct GhSubject {
    title: String,
    #[serde(rename = "type")]
    ty: String,
    url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GhNotificationRepo {
    full_name: String,
    html_url: String,
}

#[derive(Debug, Deserialize)]
struct GhNotification {
    id: String,
    unread: bool,
    reason: String,
    updated_at: Option<DateTime<Utc>>,
    subject: Option<GhSubject>,
    repository: Option<GhNotificationRepo>,
}

#[derive(Debug, Deserialize)]
struct GhLabel {
    name: String,
    #[serde(default)]
    color: Option<String>,
    #[serde(default)]
    description: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GhMilestone {
    number: u64,
    title: String,
}

#[derive(Debug, Deserialize)]
struct GhUserShort {
    login: String,
    #[serde(default)]
    avatar_url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GhIssue {
    number: u64,
    title: String,
    body: Option<String>,
    state: Option<String>,
    user: GhUserShort,
    #[serde(default, deserialize_with = "crate::forge::deserialize_null_default")]
    labels: Vec<GhLabel>,
    #[serde(default, deserialize_with = "crate::forge::deserialize_null_default")]
    assignees: Vec<GhUserShort>,
    #[serde(default)]
    milestone: Option<GhMilestone>,
    comments: Option<u64>,
    html_url: String,
    created_at: Option<DateTime<Utc>>,
    /// Present when the item is actually a pull request.
    #[serde(default)]
    pull_request: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
struct GhReview {
    id: u64,
    user: GhUserShort,
    state: String,
    body: Option<String>,
    submitted_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Deserialize)]
struct GhComment {
    id: u64,
    user: GhUserShort,
    body: Option<String>,
    created_at: Option<DateTime<Utc>>,
    html_url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GhBranch {
    #[serde(rename = "ref")]
    ref_name: String,
}

#[derive(Debug, Deserialize)]
struct GhBranchInfo {
    name: String,
}

#[derive(Debug, Deserialize)]
struct GhContentEntry {
    #[serde(default)]
    sha: Option<String>,
    name: String,
    path: String,
    #[serde(rename = "type")]
    ty: String,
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
struct GhCommitDetail {
    sha: String,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    author: Option<GhCommitUser>,
    commit: GhCommitInner,
    #[serde(default)]
    stats: Option<GhCommitStats>,
    #[serde(default, deserialize_with = "crate::forge::deserialize_null_default")]
    files: Vec<GhCommitFile>,
}

#[derive(Debug, Deserialize)]
struct GhCommitStats {
    #[serde(default)]
    additions: u32,
    #[serde(default)]
    deletions: u32,
}

#[derive(Debug, Deserialize)]
struct GhCommitFile {
    filename: String,
    #[serde(default)]
    previous_filename: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    additions: u32,
    #[serde(default)]
    deletions: u32,
    #[serde(default)]
    patch: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GhCommitEntry {
    sha: String,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    author: Option<GhCommitUser>,
    commit: GhCommitInner,
}

#[derive(Debug, Deserialize)]
struct GhCommitUser {
    #[serde(default)]
    avatar_url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GhCommitInner {
    message: String,
    author: GhCommitAuthor,
}

#[derive(Debug, Deserialize)]
struct GhCommitAuthor {
    name: String,
    date: Option<DateTime<Utc>>,
}

#[derive(Debug, Deserialize)]
struct GhReadme {
    path: String,
    content: Option<String>,
    #[serde(default)]
    encoding: Option<String>,
    #[serde(default)]
    html_url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GhReaction {
    #[serde(default)]
    id: u64,
    content: String,
    #[serde(default)]
    user: Option<GhUserShort>,
}

#[derive(Debug, Deserialize)]
struct GhRelease {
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
    prerelease: bool,
    #[serde(default, deserialize_with = "crate::forge::deserialize_null_default")]
    assets: Vec<GhReleaseAsset>,
    #[serde(default)]
    zipball_url: Option<String>,
    #[serde(default)]
    tarball_url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GhTag {
    name: String,
    #[serde(default)]
    commit: Option<GhTagCommit>,
    #[serde(default)]
    zipball_url: Option<String>,
    #[serde(default)]
    tarball_url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GhTagCommit {
    #[serde(default)]
    sha: String,
}

#[derive(Debug, Deserialize)]
struct GhReleaseAsset {
    name: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    download_count: Option<u64>,
    #[serde(default)]
    url: Option<String>,
    browser_download_url: String,
    #[serde(default)]
    digest: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GhPull {
    number: u64,
    title: String,
    body: Option<String>,
    state: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    merged: bool,
    merged_at: Option<DateTime<Utc>>,
    head: GhBranch,
    base: GhBranch,
    user: GhUserShort,
    #[serde(default, deserialize_with = "crate::forge::deserialize_null_default")]
    labels: Vec<GhLabel>,
    #[serde(default, deserialize_with = "crate::forge::deserialize_null_default")]
    assignees: Vec<GhUserShort>,
    #[serde(default)]
    milestone: Option<GhMilestone>,
    html_url: String,
    created_at: Option<DateTime<Utc>>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn github_notification_link_mapping() {
        assert_eq!(
            notification_html_url(
                SubjectType::Issue,
                Some("https://api.github.com/repos/acme/app/issues/42"),
                "https://github.com/acme/app",
            ),
            "https://github.com/acme/app/issues/42"
        );
        assert_eq!(
            notification_html_url(
                SubjectType::PullRequest,
                Some("https://api.github.com/repos/acme/app/pulls/7"),
                "https://github.com/acme/app",
            ),
            "https://github.com/acme/app/pull/7"
        );
        assert_eq!(
            notification_html_url(SubjectType::Release, None, "https://github.com/acme/app"),
            "https://github.com/acme/app"
        );
    }

    #[test]
    fn github_api_base_and_auth() {
        let adapter = GithubAdapter::new();
        assert_eq!(adapter.api_base("github.com"), "https://api.github.com");
        assert_eq!(
            adapter.api_base("ghe.example.com"),
            "https://ghe.example.com/api/v3"
        );
        assert_eq!(adapter.auth_header("secret"), "Bearer secret");
        let account = Account {
            id: "test".into(),
            forge: crate::model::ForgeKind::GITHUB.into(),
            host: "github.com".into(),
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
            "https://api.github.com/repos/alice/demo"
        );
    }
}
