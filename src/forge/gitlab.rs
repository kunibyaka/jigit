//! GitLab REST API v4 adapter.
//!
//! Supports repository browsing, files, commits, issues, merge requests,
//! releases, reviews and repository actions. GitLab namespaces issues and merge
//! requests separately; the adapter remembers merge request IIDs it has seen so
//! comment/label calls can target the right endpoint.

use crate::forge::{
    ForgeAdapter, ForgeError, ResponseCache, collect_linked_pages_cached, commit_summary,
    normalize_host, send_mutation_with_retry, send_with_retry, with_auth,
};
use crate::intern::{intern, intern_opt_string};
use crate::model::{
    Account, CheckStatus, CiJob, Comment, CommitDetail, CommitDiffFile, CreateRepoRequest,
    ForgeCapabilities, GlobalSearchHit, Issue, ItemPage, ItemState, ItemUpdate, Label,
    LanguageStat, MergeMethod, Milestone, Notification, OwnerProfile, PullRequest, Reaction,
    ReleaseAsset, RemoteUser, Repo, RepoCommit, RepoEntry, RepoFile, RepoOverview, RepoPermissions,
    RepoReadme, RepoRelease, RepoSettingsUpdate, RepoTag, RepoUpstream, Review, ReviewCommentInput,
    ReviewEvent, ReviewThread, ReviewThreadComment, TimelineEvent, UserOverview, UserProfile,
};
use async_trait::async_trait;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use chrono::{DateTime, Utc};
use futures_util::stream::{self, StreamExt};
use reqwest::{Client, Method, header};
use serde::Deserialize;
use serde_json::json;
use std::collections::{BTreeMap, HashSet};
use std::sync::{Arc, Mutex};

const PER_PAGE: usize = 100;

pub struct GitlabAdapter {
    cache: ResponseCache,
    /// Merge request IIDs seen for a project, used to disambiguate endpoints
    /// that share issue/MR numbers in the ForgeAdapter trait.
    mr_iids: Arc<Mutex<HashSet<String>>>,
}

impl GitlabAdapter {
    pub fn new() -> Self {
        Self {
            cache: ResponseCache::new(),
            mr_iids: Arc::new(Mutex::new(HashSet::new())),
        }
    }

    pub fn with_cache(cache: ResponseCache) -> Self {
        Self {
            cache,
            ..Self::new()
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

    fn project_url(&self, account: &Account, repo_full_name: &str) -> Result<String, ForgeError> {
        let full_path = validate_project_path(repo_full_name)?;
        Ok(format!(
            "{}/projects/{}",
            self.api_base(&account.host),
            encode_component(full_path)
        ))
    }

    fn mark_mr(&self, account: &Account, repo_full_name: &str, iid: u64) {
        if let Ok(mut set) = self.mr_iids.lock() {
            set.insert(format!("{}:{repo_full_name}#{iid}", account.id));
        }
    }

    fn is_mr(&self, account: &Account, repo_full_name: &str, iid: u64) -> bool {
        self.mr_iids
            .lock()
            .map(|set| set.contains(&format!("{}:{repo_full_name}#{iid}", account.id)))
            .unwrap_or(false)
    }

    async fn resolve_user_id(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        username: &str,
    ) -> Result<u64, ForgeError> {
        let username = username.trim().trim_start_matches('@');
        let mut url = reqwest::Url::parse(&format!("{}/users", self.api_base(&account.host)))
            .map_err(|err| ForgeError::Unsupported(format!("invalid users URL: {err}")))?;
        url.query_pairs_mut()
            .append_pair("username", username)
            .append_pair("per_page", "5");
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.to_string(), token)).await?;
        let users: Vec<GlUser> = response.json().await.unwrap_or_default();
        users
            .into_iter()
            .find(|user| user.username.eq_ignore_ascii_case(username))
            .map(|user| user.id)
            .ok_or_else(|| ForgeError::Unsupported(format!("GitLab user not found: {username}")))
    }

    async fn get_notes(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        iid: u64,
    ) -> Result<Vec<GlNote>, ForgeError> {
        let base = self.project_url(account, repo_full_name)?;
        let prefer_mr = self.is_mr(account, repo_full_name, iid);
        let (first, second) = if prefer_mr {
            ("merge_requests", "issues")
        } else {
            ("issues", "merge_requests")
        };
        let fetch = |kind: &'static str| {
            let url =
                format!("{base}/{kind}/{iid}/notes?per_page=100&sort=asc&order_by=created_at");
            async move {
                let response =
                    send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await?;
                let notes: Vec<GlNote> = response.json().await?;
                Ok::<_, ForgeError>(notes)
            }
        };
        match fetch(first).await {
            Ok(notes) => Ok(notes),
            Err(ForgeError::Api { status: 404, .. }) => fetch(second).await,
            Err(err) => Err(err),
        }
    }

    async fn post_note(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        iid: u64,
        payload: serde_json::Value,
    ) -> Result<GlNote, ForgeError> {
        let base = self.project_url(account, repo_full_name)?;
        let prefer_mr = self.is_mr(account, repo_full_name, iid);
        let (first, second) = if prefer_mr {
            ("merge_requests", "issues")
        } else {
            ("issues", "merge_requests")
        };
        let post = |kind: &'static str| {
            let url = format!("{base}/{kind}/{iid}/notes");
            let payload = payload.clone();
            async move {
                let response = send_mutation_with_retry(|| {
                    self.request(http, Method::POST, url.clone(), token)
                        .json(&payload)
                })
                .await?;
                let note: GlNote = response.json().await?;
                Ok::<_, ForgeError>(note)
            }
        };
        let note = match post(first).await {
            Ok(note) => note,
            Err(ForgeError::Api { status: 404, .. }) => post(second).await?,
            Err(err) => return Err(err),
        };
        self.cache.clear();
        Ok(note)
    }

    /// PUT a payload to the issue or merge request endpoint.
    async fn put_issue_or_mr(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        iid: u64,
        payload: serde_json::Value,
    ) -> Result<(), ForgeError> {
        let base = self.project_url(account, repo_full_name)?;
        let prefer_mr = self.is_mr(account, repo_full_name, iid);
        let (first, second) = if prefer_mr {
            ("merge_requests", "issues")
        } else {
            ("issues", "merge_requests")
        };
        let put = |kind: &'static str| {
            let url = format!("{base}/{kind}/{iid}");
            let payload = payload.clone();
            async move {
                send_mutation_with_retry(|| {
                    self.request(http, Method::PUT, url.clone(), token)
                        .json(&payload)
                })
                .await
            }
        };
        match put(first).await {
            Ok(_) => {
                self.cache.clear();
                Ok(())
            }
            Err(ForgeError::Api { status: 404, .. }) => {
                put(second).await?;
                self.cache.clear();
                Ok(())
            }
            Err(err) => Err(err),
        }
    }

    async fn member_ids(
        &self,
        http: &Client,
        _account: &Account,
        token: &str,
        base: &str,
    ) -> Result<Vec<GlMember>, ForgeError> {
        let url = format!("{base}/members/all?per_page=100");
        let members: Vec<GlMember> = collect_linked_pages_cached(&self.cache, url, |url, etag| {
            self.cached_get(http, url, token, etag)
        })
        .await?;
        Ok(members)
    }

    async fn user_by_username(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        username: &str,
    ) -> Result<GlUser, ForgeError> {
        let mut url = reqwest::Url::parse(&format!("{}/users", self.api_base(&account.host)))
            .map_err(|err| ForgeError::Unsupported(format!("invalid users URL: {err}")))?;
        url.query_pairs_mut()
            .append_pair("username", username.trim());
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.to_string(), token)).await?;
        let users: Vec<GlUser> = response.json().await?;
        users.into_iter().next().ok_or_else(|| ForgeError::Api {
            status: 404,
            message: format!("user '{username}' not found"),
        })
    }
}

impl Default for GitlabAdapter {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl ForgeAdapter for GitlabAdapter {
    fn kind(&self) -> &str {
        "gitlab"
    }

    fn label(&self) -> &'static str {
        "GitLab"
    }

    fn default_host(&self) -> &'static str {
        "gitlab.com"
    }

    fn capabilities(&self) -> ForgeCapabilities {
        ForgeCapabilities {
            notifications: false,
            create_issue: true,
            create_pull_request: true,
            oauth_device_flow: false,
            // Merge request approvals map to reviews and discussions to inline review comments.
            oauth_pkce: false,
        }
    }

    fn api_base(&self, host: &str) -> String {
        let host = normalize_host(host, self.default_host());
        if host.starts_with("127.0.0.1") || host.starts_with("localhost") {
            format!("http://{host}/api/v4")
        } else {
            format!("https://{host}/api/v4")
        }
    }

    fn auth_header(&self, token: &str) -> String {
        format!("Bearer {token}")
    }

    async fn revoke_oauth_token(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
    ) -> Result<(), ForgeError> {
        let url = format!("{}/oauth/revoke", account.web_base());
        send_mutation_with_retry(|| {
            http.post(url.clone())
                .header(header::USER_AGENT, crate::forge::USER_AGENT)
                .form(&[("token", token)])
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
        let url = format!("{}/user", self.api_base(host));
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await?;
        let user: GlUser = response.json().await?;
        Ok(RemoteUser {
            username: user.username,
            display_name: user.name,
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
        let user = self
            .user_by_username(http, account, token, username)
            .await?;
        Ok(UserOverview {
            profile: merge_user_profile(user),
            activity: Vec::new(),
        })
    }

    async fn owner_profile(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        username: &str,
    ) -> Result<OwnerProfile, ForgeError> {
        let user = self
            .user_by_username(http, account, token, username)
            .await?;
        let base = self.api_base(&account.host);
        let projects_url = format!("{base}/users/{}/projects?per_page=100", user.id);
        let projects: Vec<GlProject> =
            collect_linked_pages_cached(&self.cache, projects_url, |url, etag| {
                self.cached_get(http, url, token, etag)
            })
            .await?;
        let profile = merge_user_profile(user);
        let mut profile = profile;
        profile.public_repos = projects.len() as u64;
        Ok(OwnerProfile {
            profile,
            is_organization: false,
            repos: projects
                .into_iter()
                .map(|p| merge_repo(p, account))
                .collect(),
        })
    }

    async fn list_repos(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
    ) -> Result<Vec<Repo>, ForgeError> {
        let url = format!(
            "{}/projects?membership=true&per_page={PER_PAGE}&order_by=updated_at&simple=false",
            self.api_base(&account.host)
        );
        let raw: Vec<GlProject> = collect_linked_pages_cached(&self.cache, url, |url, etag| {
            self.cached_get(http, url, token, etag)
        })
        .await?;
        Ok(raw.into_iter().map(|p| merge_repo(p, account)).collect())
    }

    async fn search_repositories(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        query: &str,
        limit: usize,
    ) -> Result<Vec<Repo>, ForgeError> {
        let mut url = reqwest::Url::parse(&format!("{}/projects", self.api_base(&account.host)))
            .map_err(|err| ForgeError::Unsupported(format!("invalid projects URL: {err}")))?;
        {
            let mut pairs = url.query_pairs_mut();
            pairs.append_pair("search", query.trim());
            pairs.append_pair("per_page", &limit.to_string());
            pairs.append_pair("order_by", "star_count");
            pairs.append_pair("simple", "false");
        }
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.to_string(), token)).await?;
        let raw: Vec<GlProject> = response.json().await?;
        Ok(raw.into_iter().map(|p| merge_repo(p, account)).collect())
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
        let base = self.project_url(account, repo_full_name)?;
        let project_url = base.clone();
        let project: GlProject = {
            let response =
                send_with_retry(|| self.request(http, Method::GET, project_url.clone(), token))
                    .await?;
            response.json().await?
        };
        let repo = merge_repo(project.clone(), account);
        let branch = if branch.trim().is_empty() {
            repo.default_branch.clone()
        } else {
            branch.trim().to_owned()
        };
        let path = path.trim_matches('/').to_owned();

        let branches_url = format!("{base}/repository/branches?per_page=100");
        let branches_fut = async {
            let response =
                send_with_retry(|| self.request(http, Method::GET, branches_url.clone(), token))
                    .await?;
            let raw: Vec<GlBranch> = response.json().await?;
            Ok::<_, ForgeError>(raw.into_iter().map(|b| b.name).collect::<Vec<_>>())
        };
        let tree_fut = async {
            let mut url = reqwest::Url::parse(&format!("{base}/repository/tree"))
                .map_err(|err| ForgeError::Unsupported(format!("invalid tree URL: {err}")))?;
            {
                let mut pairs = url.query_pairs_mut();
                pairs.append_pair("ref", &branch);
                pairs.append_pair("per_page", "100");
                if !path.is_empty() {
                    pairs.append_pair("path", &path);
                }
            }
            let response =
                send_with_retry(|| self.request(http, Method::GET, url.to_string(), token)).await?;
            let raw: Vec<GlTreeEntry> = response.json().await?;
            Ok::<_, ForgeError>(raw)
        };
        let commits_fut = self.repo_commits(http, account, token, repo_full_name, &branch, 1, 10);
        let (branches, tree, commits) =
            futures_util::future::join3(branches_fut, tree_fut, commits_fut).await;
        let mut branches = branches?;
        if !branches.iter().any(|name| name == &branch) {
            branches.insert(0, branch.clone());
        }
        let tree = tree?;
        let commits = commits?;
        let web_url = repo.html_url.clone();
        let entries: Vec<RepoEntry> = tree
            .into_iter()
            .map(|entry| {
                let is_dir = entry.ty == "tree";
                RepoEntry {
                    html_url: Some(format!(
                        "{web_url}/-/{}/{branch}/{}",
                        if is_dir { "tree" } else { "blob" },
                        entry.path
                    )),
                    path: entry.path,
                    name: entry.name,
                    is_dir,
                    size: entry.size,
                    last_commit: None,
                }
            })
            .collect();
        let readme = if path.is_empty() {
            let readme_name = entries.iter().find_map(|entry: &RepoEntry| {
                (!entry.is_dir && entry.name.to_ascii_lowercase().starts_with("readme"))
                    .then(|| entry.name.clone())
            });
            match readme_name {
                Some(name) => {
                    let url = format!(
                        "{base}/repository/files/{}/raw?ref={branch}",
                        encode_component(&name)
                    );
                    match send_with_retry(|| self.request(http, Method::GET, url.clone(), token))
                        .await
                    {
                        Ok(response) => response.text().await.ok().map(|content| RepoReadme {
                            html_url: Some(format!("{web_url}/-/blob/{branch}/{name}")),
                            path: name,
                            content,
                        }),
                        Err(_) => None,
                    }
                }
                None => None,
            }
        } else {
            None
        };
        Ok(RepoOverview {
            branch,
            branches,
            path,
            entries,
            readme,
            commits,
            releases: Vec::new(),
            upstream: repo.upstream,
        })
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
                .header(header::ACCEPT, "*/*");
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
        let url = self.project_url(account, repo_full_name)?;
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await?;
        let raw: GlProject = response.json().await?;
        Ok(merge_repo(raw, account))
    }

    async fn repo_releases(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
    ) -> Result<Vec<RepoRelease>, ForgeError> {
        let base = self.project_url(account, repo_full_name)?;
        let url = format!("{base}/releases?per_page=10");
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await?;
        let raw: Vec<GlRelease> = response.json().await?;
        Ok(raw
            .into_iter()
            .take(10)
            .map(|release| merge_release(release, &base, account))
            .collect())
    }

    async fn repo_tags(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
    ) -> Result<Vec<RepoTag>, ForgeError> {
        let base = self.project_url(account, repo_full_name)?;
        let url = format!("{base}/repository/tags?per_page=100");
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await?;
        let raw: Vec<GlTag> = response.json().await.unwrap_or_default();
        let fallback_base = format!(
            "{}/{}",
            account.web_base(),
            repo_full_name.trim_matches('/')
        );
        Ok(raw
            .into_iter()
            .map(|tag| {
                let commit = tag.commit;
                RepoTag {
                    html_url: commit
                        .as_ref()
                        .and_then(|commit| commit.web_url.clone())
                        .or_else(|| {
                            Some(format!(
                                "{fallback_base}/-/tags/{}",
                                crate::forge::encode_uri_component(&tag.name)
                            ))
                        }),
                    commit_sha: commit
                        .as_ref()
                        .map(|commit| commit.id.clone())
                        .filter(|sha| !sha.is_empty())
                        .or(tag.target),
                    commit_title: commit
                        .as_ref()
                        .map(|commit| commit.title.clone())
                        .filter(|title| !title.trim().is_empty())
                        .or(tag.message),
                    created_at: commit.and_then(|commit| commit.created_at),
                    zip_url: Some(format!(
                        "{base}/repository/archive.zip?sha={}",
                        crate::forge::encode_uri_component(&tag.name)
                    )),
                    tar_url: Some(format!(
                        "{base}/repository/archive.tar.gz?sha={}",
                        crate::forge::encode_uri_component(&tag.name)
                    )),
                    name: tag.name,
                }
            })
            .collect())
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
        let base = self.project_url(account, repo_full_name)?;
        let branch = if branch.trim().is_empty() {
            "HEAD".to_owned()
        } else {
            branch.trim().to_owned()
        };
        let url = format!(
            "{base}/repository/files/{}?ref={branch}",
            encode_component(path)
        );
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await?;
        let raw: GlFile = response.json().await?;
        let content = raw.content.as_deref().and_then(|encoded| {
            if raw.size.unwrap_or_default() > 2 * 1024 * 1024 {
                return None;
            }
            STANDARD
                .decode(encoded.trim())
                .ok()
                .and_then(|bytes| String::from_utf8(bytes).ok())
                .map(Into::into)
        });
        let repo = self
            .repo_details(http, account, token, repo_full_name)
            .await?;
        Ok(RepoFile {
            path: raw.file_path.unwrap_or_else(|| path.to_owned()),
            size: raw.size,
            content,
            html_url: Some(format!("{}/-/blob/{branch}/{path}", repo.html_url)),
            sha: None,
        })
    }

    async fn search_issues(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        query: &str,
        limit: usize,
    ) -> Result<Vec<GlobalSearchHit>, ForgeError> {
        let mut hits = Vec::new();
        for (scope, kind) in [("issues", "issue"), ("merge_requests", "pull")] {
            let mut url = reqwest::Url::parse(&format!("{}/search", self.api_base(&account.host)))
                .map_err(|err| ForgeError::Unsupported(format!("invalid search URL: {err}")))?;
            {
                let mut pairs = url.query_pairs_mut();
                pairs.append_pair("scope", scope);
                pairs.append_pair("search", query.trim());
                pairs.append_pair("per_page", &limit.clamp(1, 50).to_string());
            }
            let response =
                send_with_retry(|| self.request(http, Method::GET, url.to_string(), token)).await?;
            let items: Vec<serde_json::Value> = response.json().await.unwrap_or_default();
            for item in items {
                let Some(html_url) = item.get("web_url").and_then(|value| value.as_str()) else {
                    continue;
                };
                let iid = item
                    .get("iid")
                    .and_then(|value| value.as_u64())
                    .unwrap_or(0);
                let state = item
                    .get("state")
                    .and_then(|value| value.as_str())
                    .unwrap_or("");
                let repo_full_name = gitlab_repo_from_url(html_url);
                let project = if repo_full_name.is_empty() {
                    item.get("project_id")
                        .and_then(|value| value.as_u64())
                        .map(|id| format!("project {id}"))
                        .unwrap_or_default()
                } else {
                    repo_full_name.clone()
                };
                hits.push(GlobalSearchHit {
                    account_id: account.id.clone(),
                    kind: kind.into(),
                    title: item
                        .get("title")
                        .and_then(|value| value.as_str())
                        .unwrap_or_default()
                        .to_owned(),
                    subtitle: format!("#{iid} · {project} · {state}"),
                    html_url: html_url.to_owned(),
                    author: item
                        .pointer("/author/username")
                        .and_then(|value| value.as_str())
                        .unwrap_or_default()
                        .to_owned(),
                    repo_full_name,
                });
            }
        }
        Ok(hits)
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
        let base = self.project_url(account, repo_full_name)?;
        let text = text.trim();
        let limit = limit.clamp(1, 50);
        let mut hits = Vec::new();
        for (scope, kind) in [("issues", "issue"), ("merge_requests", "pull")] {
            let url = if text.is_empty() {
                format!("{base}/{scope}?state=all&order_by=updated_at&per_page={limit}")
            } else {
                let mut url = reqwest::Url::parse(&format!("{base}/search"))
                    .map_err(|err| ForgeError::Unsupported(format!("invalid search URL: {err}")))?;
                url.query_pairs_mut()
                    .append_pair("scope", scope)
                    .append_pair("search", text)
                    .append_pair("per_page", &limit.to_string());
                url.to_string()
            };
            let response = match send_with_retry(|| {
                self.request(http, Method::GET, url.clone(), token)
            })
            .await
            {
                Ok(response) => response,
                Err(ForgeError::Api {
                    status: 403 | 404, ..
                }) => {
                    return Err(ForgeError::Unsupported(format!(
                        "repository {repo_full_name} was not found or is not accessible on this GitLab host"
                    )));
                }
                Err(err) => return Err(err),
            };
            let items: Vec<serde_json::Value> = response.json().await.unwrap_or_default();
            for item in items.into_iter().take(limit) {
                let Some(html_url) = item.get("web_url").and_then(|value| value.as_str()) else {
                    continue;
                };
                let iid = item
                    .get("iid")
                    .and_then(|value| value.as_u64())
                    .unwrap_or(0);
                let state = item
                    .get("state")
                    .and_then(|value| value.as_str())
                    .unwrap_or("");
                hits.push(GlobalSearchHit {
                    account_id: account.id.clone(),
                    kind: kind.into(),
                    title: item
                        .get("title")
                        .and_then(|value| value.as_str())
                        .unwrap_or_default()
                        .to_owned(),
                    subtitle: format!("#{iid} · {repo_full_name} · {state}"),
                    html_url: html_url.to_owned(),
                    author: item
                        .pointer("/author/username")
                        .and_then(|value| value.as_str())
                        .unwrap_or_default()
                        .to_owned(),
                    repo_full_name: repo_full_name.to_owned(),
                });
            }
        }
        Ok(hits)
    }

    async fn search_users(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        query: &str,
        limit: usize,
    ) -> Result<Vec<GlobalSearchHit>, ForgeError> {
        let mut url = reqwest::Url::parse(&format!("{}/users", self.api_base(&account.host)))
            .map_err(|err| ForgeError::Unsupported(format!("invalid users URL: {err}")))?;
        {
            let mut pairs = url.query_pairs_mut();
            pairs.append_pair("search", query.trim());
            pairs.append_pair("per_page", &limit.clamp(1, 50).to_string());
        }
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.to_string(), token)).await?;
        let items: Vec<GlUser> = response.json().await.unwrap_or_default();
        Ok(items
            .into_iter()
            .map(|user| GlobalSearchHit {
                account_id: account.id.clone(),
                kind: "user".into(),
                title: user.username.clone(),
                subtitle: user.name.unwrap_or_else(|| "GitLab user".into()),
                html_url: user.web_url.unwrap_or_default(),
                author: user.username,
                repo_full_name: String::new(),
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
        let mut url = reqwest::Url::parse(&format!("{}/search", self.api_base(&account.host)))
            .map_err(|err| ForgeError::Unsupported(format!("invalid search URL: {err}")))?;
        {
            let mut pairs = url.query_pairs_mut();
            pairs.append_pair("scope", "blobs");
            pairs.append_pair("search", query.trim());
            pairs.append_pair("per_page", &limit.clamp(1, 20).to_string());
        }
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.to_string(), token)).await?;
        let items: Vec<serde_json::Value> = response.json().await.unwrap_or_default();
        let mut projects: std::collections::HashMap<u64, (String, String)> =
            std::collections::HashMap::new();
        let mut hits = Vec::new();
        for item in items.into_iter().take(limit.clamp(1, 20)) {
            let Some(project_id) = item.get("project_id").and_then(|value| value.as_u64()) else {
                continue;
            };
            if let std::collections::hash_map::Entry::Vacant(entry) = projects.entry(project_id) {
                let project_url = format!("{}/projects/{project_id}", self.api_base(&account.host));
                let project = async {
                    let response = send_with_retry(|| {
                        self.request(http, Method::GET, project_url.clone(), token)
                    })
                    .await?;
                    let raw: serde_json::Value = response.json().await?;
                    let path = raw
                        .get("path_with_namespace")
                        .and_then(|value| value.as_str())
                        .unwrap_or_default()
                        .to_owned();
                    let web = raw
                        .get("web_url")
                        .and_then(|value| value.as_str())
                        .unwrap_or_default()
                        .to_owned();
                    Ok::<_, ForgeError>((path, web))
                }
                .await
                .unwrap_or_default();
                entry.insert(project);
            }
            let (repo_full_name, web_url) = projects.get(&project_id).cloned().unwrap_or_default();
            let path = item
                .get("path")
                .and_then(|value| value.as_str())
                .unwrap_or_default()
                .to_owned();
            let reference = item
                .get("ref")
                .and_then(|value| value.as_str())
                .unwrap_or_default();
            let html_url =
                gitlab_blob_url(&web_url, reference, &path).unwrap_or_else(|| web_url.clone());
            hits.push(GlobalSearchHit {
                account_id: account.id.clone(),
                kind: "code".into(),
                title: path.clone(),
                subtitle: if repo_full_name.is_empty() {
                    path
                } else {
                    format!("{repo_full_name} · {path}")
                },
                html_url,
                author: String::new(),
                repo_full_name,
            });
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
        let base = self.project_url(account, repo_full_name)?;
        let branch_owned = branch.trim().to_owned();
        let commits = stream::iter(paths.to_vec())
            .map(|path| {
                let base = base.clone();
                let branch = branch_owned.clone();
                async move {
                    let commit = async {
                        let mut url =
                            reqwest::Url::parse(&format!("{base}/repository/commits")).ok()?;
                        {
                            let mut pairs = url.query_pairs_mut();
                            if !branch.is_empty() {
                                pairs.append_pair("ref_name", &branch);
                            }
                            pairs.append_pair("path", path.trim_matches('/'));
                            pairs.append_pair("per_page", "1");
                        }
                        let response = send_with_retry(|| {
                            self.request(http, Method::GET, url.to_string(), token)
                        })
                        .await
                        .ok()?;
                        let raw: Vec<GlCommit> = response.json().await.ok()?;
                        raw.into_iter().next().map(merge_commit)
                    }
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
        let base = self.project_url(account, repo_full_name)?;
        let branch = if branch.trim().is_empty() {
            "HEAD".to_owned()
        } else {
            branch.trim().to_owned()
        };
        let url = format!(
            "{base}/repository/files/{}/raw?ref={branch}",
            encode_component(path.trim_matches('/'))
        );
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
        let base = self.project_url(account, repo_full_name)?;
        let mut url = reqwest::Url::parse(&format!("{base}/repository/commits"))
            .map_err(|err| ForgeError::Unsupported(format!("invalid commits URL: {err}")))?;
        {
            let mut pairs = url.query_pairs_mut();
            if !branch.trim().is_empty() {
                pairs.append_pair("ref_name", branch.trim());
            }
            pairs.append_pair("path", path.trim_matches('/'));
            pairs.append_pair("per_page", &limit.max(1).to_string());
        }
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.to_string(), token)).await?;
        let raw: Vec<GlCommit> = response.json().await?;
        Ok(raw.into_iter().map(merge_commit).collect())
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
        _sha: Option<&str>,
    ) -> Result<(), ForgeError> {
        let base = self.project_url(account, repo_full_name)?;
        let url = format!(
            "{base}/repository/files/{}",
            encode_component(path.trim_matches('/'))
        );
        let payload = json!({
            "branch": branch.trim(),
            "content": content,
            "commit_message": message,
        });
        send_mutation_with_retry(|| {
            self.request(http, Method::PUT, url.clone(), token)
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
        let base = self.project_url(account, repo_full_name)?;
        let commit_url = format!("{base}/repository/commits/{sha}");
        let diff_url = format!("{base}/repository/commits/{sha}/diff");
        let commit_fut = async {
            let response =
                send_with_retry(|| self.request(http, Method::GET, commit_url.clone(), token))
                    .await?;
            let raw: GlCommitDetail = response.json().await?;
            Ok::<_, ForgeError>(raw)
        };
        let diff_fut = async {
            let response =
                send_with_retry(|| self.request(http, Method::GET, diff_url.clone(), token))
                    .await?;
            let raw: Vec<GlDiff> = response.json().await?;
            Ok::<_, ForgeError>(raw)
        };
        let (commit, diff) = futures_util::future::join(commit_fut, diff_fut).await;
        let raw = commit?;
        let diff = diff.unwrap_or_default();
        let files: Vec<CommitDiffFile> = diff
            .into_iter()
            .map(|file| {
                let patch = (!file.diff.trim().is_empty()).then_some(file.diff);
                let (additions, deletions) =
                    patch.as_deref().map(count_patch_lines).unwrap_or((0, 0));
                let status = if file.new_file {
                    "added"
                } else if file.deleted_file {
                    "removed"
                } else if file.renamed_file {
                    "renamed"
                } else {
                    "modified"
                };
                CommitDiffFile {
                    previous_path: (file.old_path != file.new_path).then_some(file.old_path),
                    path: file.new_path,
                    status: status.to_owned(),
                    additions,
                    deletions,
                    patch,
                }
            })
            .collect();
        let additions = raw
            .stats
            .as_ref()
            .map(|stats| stats.additions)
            .unwrap_or_else(|| files.iter().map(|file| file.additions).sum());
        let deletions = raw
            .stats
            .as_ref()
            .map(|stats| stats.deletions)
            .unwrap_or_else(|| files.iter().map(|file| file.deletions).sum());
        Ok(CommitDetail {
            sha: raw.id,
            message: raw.message,
            author: raw.author_name.unwrap_or_default(),
            avatar_url: None,
            date: raw.created_at,
            html_url: raw.web_url,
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
        let base = self.project_url(account, repo_full_name)?;
        let mut url = reqwest::Url::parse(&format!("{base}/repository/commits"))
            .map_err(|err| ForgeError::Unsupported(format!("invalid commits URL: {err}")))?;
        {
            let mut pairs = url.query_pairs_mut();
            if !branch.trim().is_empty() {
                pairs.append_pair("ref_name", branch.trim());
            }
            pairs
                .append_pair("per_page", &per_page.to_string())
                .append_pair("page", &page.to_string());
        }
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.to_string(), token)).await?;
        let raw: Vec<GlCommit> = response.json().await?;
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
        let base = self.project_url(account, repo_full_name)?;
        let mut url = reqwest::Url::parse(&format!("{base}/repository/commits"))
            .map_err(|err| ForgeError::Unsupported(format!("invalid commits URL: {err}")))?;
        {
            let mut pairs = url.query_pairs_mut();
            if !branch.trim().is_empty() {
                pairs.append_pair("ref_name", branch.trim());
            }
            pairs.append_pair("per_page", "1").append_pair("page", "1");
        }
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.to_string(), token)).await?;
        if let Some(total) = response
            .headers()
            .get("x-total")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.trim().parse::<u64>().ok())
        {
            return Ok(total);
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
        let base = self.project_url(account, repo_full_name)?;
        let url = format!("{base}/languages");
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await?;
        let raw: BTreeMap<String, f64> = response.json().await?;
        let mut languages: Vec<LanguageStat> = raw
            .into_iter()
            .map(|(name, percent)| LanguageStat {
                name,
                bytes: (percent.max(0.0) * 1000.0).round() as u64,
            })
            .collect();
        languages.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.name.cmp(&b.name)));
        Ok(languages)
    }

    async fn list_notifications(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
    ) -> Result<Vec<Notification>, ForgeError> {
        Ok(Vec::new())
    }

    async fn list_issues(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
    ) -> Result<Vec<Issue>, ForgeError> {
        let base = self.project_url(account, repo_full_name)?;
        let url =
            format!("{base}/issues?scope=all&state=all&per_page={PER_PAGE}&order_by=updated_at");
        let raw: Vec<GlIssue> = collect_linked_pages_cached(&self.cache, url, |url, etag| {
            self.cached_get(http, url, token, etag)
        })
        .await?;
        Ok(raw
            .into_iter()
            .map(|issue| merge_issue(issue, account.id.as_str(), repo_full_name))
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
        let base = self.project_url(account, repo_full_name)?;
        let url = format!(
            "{base}/issues?scope=all&state=all&per_page={per_page}&page={page}&order_by=updated_at"
        );
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await?;
        let raw: Vec<GlIssue> = response.json().await?;
        let has_more = raw.len() >= per_page as usize;
        let items = raw
            .into_iter()
            .map(|issue| merge_issue(issue, account.id.as_str(), repo_full_name))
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
        let base = self.project_url(account, repo_full_name)?;
        let url = format!(
            "{base}/merge_requests?scope=all&state=all&per_page={PER_PAGE}&order_by=updated_at"
        );
        let raw: Vec<GlMergeRequest> =
            collect_linked_pages_cached(&self.cache, url, |url, etag| {
                self.cached_get(http, url, token, etag)
            })
            .await?;
        for mr in &raw {
            self.mark_mr(account, repo_full_name, mr.iid);
        }
        Ok(raw
            .into_iter()
            .map(|mr| merge_mr(mr, account.id.as_str(), repo_full_name))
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
        let base = self.project_url(account, repo_full_name)?;
        let url = format!(
            "{base}/merge_requests?scope=all&state=all&per_page={per_page}&page={page}&order_by=updated_at"
        );
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await?;
        let raw: Vec<GlMergeRequest> = response.json().await?;
        let has_more = raw.len() >= per_page as usize;
        for mr in &raw {
            self.mark_mr(account, repo_full_name, mr.iid);
        }
        let items = raw
            .into_iter()
            .map(|mr| merge_mr(mr, account.id.as_str(), repo_full_name))
            .collect();
        Ok(ItemPage { items, has_more })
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
        self.mark_mr(account, repo_full_name, number);
        let base = self.project_url(account, repo_full_name)?;
        let url = format!("{base}/merge_requests/{number}/discussions/{thread_id}/notes");
        send_mutation_with_retry(|| {
            self.request(http, Method::POST, url.clone(), token)
                .json(&json!({ "body": body }))
        })
        .await?;
        self.cache.clear();
        Ok(())
    }

    async fn edit_review_comment(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
        comment_id: &str,
        body: &str,
    ) -> Result<(), ForgeError> {
        self.mark_mr(account, repo_full_name, number);
        let base = self.project_url(account, repo_full_name)?;
        let url = format!("{base}/merge_requests/{number}/notes/{comment_id}");
        send_mutation_with_retry(|| {
            self.request(http, Method::PUT, url.clone(), token)
                .json(&json!({ "body": body }))
        })
        .await?;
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
        self.mark_mr(account, repo_full_name, number);
        let base = self.project_url(account, repo_full_name)?;
        let url = format!("{base}/merge_requests/{number}");
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await?;
        let raw: serde_json::Value = response.json().await?;
        Ok(raw
            .get("reviewers")
            .and_then(|value| value.as_array())
            .into_iter()
            .flatten()
            .filter_map(|user| {
                user.get("username")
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
        self.mark_mr(account, repo_full_name, number);
        let base = self.project_url(account, repo_full_name)?;
        let mr_url = format!("{base}/merge_requests/{number}");
        let response =
            send_with_retry(|| self.request(http, Method::GET, mr_url.clone(), token)).await?;
        let raw: serde_json::Value = response.json().await?;
        let mut ids: Vec<u64> = raw
            .get("reviewers")
            .and_then(|value| value.as_array())
            .into_iter()
            .flatten()
            .filter_map(|user| user.get("id").and_then(|value| value.as_u64()))
            .collect();
        for username in add {
            let id = self.resolve_user_id(http, account, token, username).await?;
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        for username in remove {
            if let Ok(id) = self.resolve_user_id(http, account, token, username).await {
                ids.retain(|existing| *existing != id);
            }
        }
        let payload = json!({ "reviewer_ids": ids });
        send_mutation_with_retry(|| {
            self.request(http, Method::PUT, mr_url.clone(), token)
                .json(&payload)
        })
        .await?;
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
        self.mark_mr(account, repo_full_name, number);
        let base = self.project_url(account, repo_full_name)?;
        let mr_url = format!("{base}/merge_requests/{number}");
        let response =
            send_with_retry(|| self.request(http, Method::GET, mr_url.clone(), token)).await?;
        let raw: serde_json::Value = response.json().await?;
        let title = raw
            .get("title")
            .and_then(|value| value.as_str())
            .unwrap_or_default();
        let new_title = if draft {
            if title.to_ascii_lowercase().starts_with("draft:")
                || title.to_ascii_lowercase().starts_with("wip:")
            {
                title.to_owned()
            } else {
                format!("Draft: {title}")
            }
        } else {
            let lower = title.to_ascii_lowercase();
            if lower.starts_with("draft:") || lower.starts_with("draft ") {
                title[6..].trim_start().to_owned()
            } else if lower.starts_with("wip:") {
                title[4..].trim_start().to_owned()
            } else {
                title.to_owned()
            }
        };
        let payload = json!({ "title": new_title });
        let response = send_mutation_with_retry(|| {
            self.request(http, Method::PUT, mr_url.clone(), token)
                .json(&payload)
        })
        .await?;
        let raw: GlMergeRequest = response.json().await?;
        self.cache.clear();
        Ok(merge_mr(raw, account.id.as_str(), repo_full_name))
    }

    async fn issue_reactions(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
    ) -> Result<Vec<Reaction>, ForgeError> {
        let base = self.project_url(account, repo_full_name)?;
        let kind = if self.is_mr(account, repo_full_name, number) {
            "merge_requests"
        } else {
            "issues"
        };
        let url = format!("{base}/{kind}/{number}/award_emoji?per_page=100");
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await?;
        let raw: Vec<GlAward> = response.json().await?;
        let collected: Vec<(String, bool)> = raw
            .into_iter()
            .map(|award| {
                (
                    award.content().to_owned(),
                    award.user.username.eq_ignore_ascii_case(&account.username),
                )
            })
            .collect();
        Ok(aggregate_reactions(collected.into_iter(), REACTION_ORDER))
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
        let base = self.project_url(account, repo_full_name)?;
        let kind = if self.is_mr(account, repo_full_name, number) {
            "merge_requests"
        } else {
            "issues"
        };
        let emoji = gitlab_emoji_name(content).unwrap_or(content);
        if active {
            let url = format!("{base}/{kind}/{number}/award_emoji?per_page=100");
            let response =
                send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await?;
            let raw: Vec<GlAward> = response.json().await?;
            if let Some(mine) = raw.into_iter().find(|award| {
                award.name == emoji && award.user.username.eq_ignore_ascii_case(&account.username)
            }) {
                let delete_url = format!("{base}/{kind}/{number}/award_emoji/{}", mine.id);
                send_mutation_with_retry(|| {
                    self.request(http, Method::DELETE, delete_url.clone(), token)
                })
                .await?;
            }
        } else {
            let mut url = reqwest::Url::parse(&format!("{base}/{kind}/{number}/award_emoji"))
                .map_err(|err| ForgeError::Unsupported(format!("invalid award URL: {err}")))?;
            url.query_pairs_mut().append_pair("name", emoji);
            let url = url.to_string();
            send_mutation_with_retry(|| {
                self.request(http, Method::POST, url.clone(), token)
                    .json(&json!({}))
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
        let base = self.project_url(account, repo_full_name)?;
        let kind = if self.is_mr(account, repo_full_name, number) {
            "merge_requests"
        } else {
            "issues"
        };
        let url = format!("{base}/{kind}/{number}");
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await?;
        let raw: serde_json::Value = response.json().await.unwrap_or_default();
        Ok(Some(
            raw.get("subscribed")
                .and_then(|value| value.as_bool())
                .unwrap_or(false),
        ))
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
        let base = self.project_url(account, repo_full_name)?;
        let kind = if self.is_mr(account, repo_full_name, number) {
            "merge_requests"
        } else {
            "issues"
        };
        let action = if subscribed {
            "subscribe"
        } else {
            "unsubscribe"
        };
        let url = format!("{base}/{kind}/{number}/{action}");
        send_mutation_with_retry(|| {
            self.request(http, Method::POST, url.clone(), token)
                .json(&json!({}))
        })
        .await?;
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
        self.mark_mr(account, repo_full_name, number);
        let base = self.project_url(account, repo_full_name)?;
        let url = format!("{base}/merge_requests/{number}/discussions?per_page=100");
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await?;
        let discussions: Vec<GlDiscussion> = response.json().await?;
        Ok(discussions
            .into_iter()
            .filter_map(|discussion| {
                let position = discussion
                    .notes
                    .iter()
                    .find_map(|note| note.position.as_ref());
                let resolvable = discussion.notes.iter().any(|note| note.resolvable);
                if !resolvable && position.is_none() {
                    return None;
                }
                let comments: Vec<ReviewThreadComment> = discussion
                    .notes
                    .iter()
                    .filter(|note| !note.system.unwrap_or(false))
                    .map(|note| ReviewThreadComment {
                        id: note.id.to_string(),
                        author: note.author.username.clone(),
                        avatar_url: note.author.avatar_url.clone(),
                        body: note.body.clone(),
                        created_at: note.created_at,
                    })
                    .collect();
                let resolved = discussion.notes.iter().find_map(|note| note.resolved);
                let path = position
                    .and_then(|position| {
                        position
                            .new_path
                            .clone()
                            .or_else(|| position.old_path.clone())
                    })
                    .unwrap_or_default();
                let line = position.and_then(|position| position.new_line.or(position.old_line));
                Some(ReviewThread {
                    id: discussion.id,
                    path,
                    line,
                    resolved,
                    resolvable,
                    comments,
                })
            })
            .collect())
    }

    #[allow(clippy::too_many_arguments)]
    async fn resolve_review_thread(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
        thread_id: &str,
        resolved: bool,
    ) -> Result<(), ForgeError> {
        self.mark_mr(account, repo_full_name, number);
        let base = self.project_url(account, repo_full_name)?;
        let mut url = reqwest::Url::parse(&format!(
            "{base}/merge_requests/{number}/discussions/{thread_id}"
        ))
        .map_err(|err| ForgeError::Unsupported(format!("invalid discussion URL: {err}")))?;
        url.query_pairs_mut()
            .append_pair("resolved", if resolved { "true" } else { "false" });
        let url = url.to_string();
        send_mutation_with_retry(|| {
            self.request(http, Method::PUT, url.clone(), token)
                .json(&json!({}))
        })
        .await?;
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
        let base = self.project_url(account, repo_full_name)?;
        let mr_url = format!("{base}/merge_requests/{number}");
        let mr_response =
            send_with_retry(|| self.request(http, Method::GET, mr_url.clone(), token)).await?;
        let mr: serde_json::Value = mr_response.json().await?;
        let source_branch = mr
            .get("source_branch")
            .and_then(|value| value.as_str())
            .unwrap_or_default()
            .to_owned();
        if source_branch.is_empty() {
            return Err(ForgeError::Unsupported(
                "the merge request has no source branch".into(),
            ));
        }
        let mut url = reqwest::Url::parse(&format!("{base}/pipelines"))
            .map_err(|err| ForgeError::Unsupported(format!("invalid pipelines URL: {err}")))?;
        url.query_pairs_mut()
            .append_pair("ref", &source_branch)
            .append_pair("per_page", "1");
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.to_string(), token)).await?;
        let pipelines: Vec<serde_json::Value> = response.json().await?;
        let Some(pipeline_id) = pipelines
            .first()
            .and_then(|pipeline| pipeline.get("id"))
            .and_then(|value| value.as_u64())
        else {
            return Ok("No pipeline runs found for this merge request.".into());
        };
        let jobs_url = format!("{base}/pipelines/{pipeline_id}/jobs?per_page=100&scope[]=failed");
        let response =
            send_with_retry(|| self.request(http, Method::GET, jobs_url.clone(), token)).await?;
        let jobs: Vec<serde_json::Value> = response.json().await.unwrap_or_default();
        if jobs.is_empty() {
            return Ok(format!(
                "Pipeline #{pipeline_id} has no failed jobs. Open the pipeline on GitLab for full job traces."
            ));
        }
        let mut logs = String::new();
        for job in jobs {
            let Some(job_id) = job.get("id").and_then(|value| value.as_u64()) else {
                continue;
            };
            let job_name = job
                .get("name")
                .and_then(|value| value.as_str())
                .unwrap_or("job");
            let trace_url = format!("{base}/jobs/{job_id}/trace");
            let trace = async {
                let response = send_with_retry(|| {
                    with_auth(http.request(Method::GET, trace_url.clone()), token, self)
                })
                .await?;
                Ok::<_, ForgeError>(response.text().await?)
            }
            .await;
            logs.push_str(&format!("== {job_name} (#{job_id}) ==\n"));
            match trace {
                Ok(text) => {
                    let tail_start = text.len().saturating_sub(8000);
                    logs.push_str(&text[tail_start..]);
                }
                Err(err) => logs.push_str(&format!("Could not load trace: {err}\n")),
            }
            logs.push('\n');
            if logs.len() > 20_000 {
                logs.truncate(20_000);
                logs.push_str("\n… logs truncated");
                break;
            }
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
        let base = self.project_url(account, repo_full_name)?;
        let mr_url = format!("{base}/merge_requests/{number}");
        let mr_response =
            send_with_retry(|| self.request(http, Method::GET, mr_url.clone(), token)).await?;
        let mr: serde_json::Value = mr_response.json().await?;
        let source_branch = mr
            .get("source_branch")
            .and_then(|value| value.as_str())
            .unwrap_or_default()
            .to_owned();
        if source_branch.is_empty() {
            return Ok(Vec::new());
        }
        let mut url = reqwest::Url::parse(&format!("{base}/pipelines"))
            .map_err(|err| ForgeError::Unsupported(format!("invalid pipelines URL: {err}")))?;
        url.query_pairs_mut()
            .append_pair("ref", &source_branch)
            .append_pair("per_page", "1");
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.to_string(), token)).await?;
        let pipelines: Vec<serde_json::Value> = response.json().await.unwrap_or_default();
        let Some(pipeline_id) = pipelines
            .first()
            .and_then(|pipeline| pipeline.get("id"))
            .and_then(|value| value.as_u64())
        else {
            return Ok(Vec::new());
        };
        let jobs_url = format!("{base}/pipelines/{pipeline_id}/jobs?per_page=100");
        let response =
            send_with_retry(|| self.request(http, Method::GET, jobs_url.clone(), token)).await?;
        let raw: Vec<serde_json::Value> = response.json().await.unwrap_or_default();
        Ok(raw
            .into_iter()
            .map(|job| {
                let status = job
                    .get("status")
                    .and_then(|value| value.as_str())
                    .unwrap_or("unknown");
                let state = match status {
                    "success" => "success",
                    "failed" => "failure",
                    "canceled" => "cancelled",
                    "skipped" | "manual" => "neutral",
                    "running"
                    | "pending"
                    | "created"
                    | "waiting_for_resource"
                    | "preparing"
                    | "scheduled" => "pending",
                    _ => "neutral",
                };
                CiJob {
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
                    description: status.to_owned(),
                    url: job
                        .get("web_url")
                        .and_then(|value| value.as_str())
                        .map(str::to_owned),
                }
            })
            .collect())
    }

    async fn rerun_failed_checks(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
    ) -> Result<(), ForgeError> {
        let jobs = self
            .pull_request_jobs(http, account, token, repo_full_name, number)
            .await?;
        let base = self.project_url(account, repo_full_name)?;
        let mut any = false;
        for job in jobs.iter().filter(|job| job.state == "failure") {
            if job.id.is_empty() {
                continue;
            }
            let url = format!("{base}/jobs/{}/retry", job.id);
            send_mutation_with_retry(|| {
                self.request(http, Method::POST, url.clone(), token)
                    .json(&json!({}))
            })
            .await?;
            any = true;
        }
        if !any {
            return Err(ForgeError::Unsupported("no failed jobs to retry".into()));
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
        let base = self.project_url(account, repo_full_name)?;
        let mr_url = format!("{base}/merge_requests/{number}");
        let mr_response =
            send_with_retry(|| self.request(http, Method::GET, mr_url.clone(), token)).await?;
        let mr: serde_json::Value = mr_response.json().await?;
        let source_branch = mr
            .get("source_branch")
            .and_then(|value| value.as_str())
            .unwrap_or_default()
            .to_owned();
        if source_branch.is_empty() {
            return Ok(());
        }
        let mut url = reqwest::Url::parse(&format!("{base}/pipelines"))
            .map_err(|err| ForgeError::Unsupported(format!("invalid pipelines URL: {err}")))?;
        url.query_pairs_mut()
            .append_pair("ref", &source_branch)
            .append_pair("per_page", "5");
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.to_string(), token)).await?;
        let pipelines: Vec<serde_json::Value> = response.json().await.unwrap_or_default();
        let mut any = false;
        for pipeline in pipelines {
            let status = pipeline
                .get("status")
                .and_then(|value| value.as_str())
                .unwrap_or("");
            if !matches!(
                status,
                "running" | "pending" | "created" | "waiting_for_resource" | "preparing"
            ) {
                continue;
            }
            let Some(pipeline_id) = pipeline.get("id").and_then(|value| value.as_u64()) else {
                continue;
            };
            let cancel_url = format!("{base}/pipelines/{pipeline_id}/cancel");
            send_mutation_with_retry(|| {
                self.request(http, Method::POST, cancel_url.clone(), token)
                    .json(&json!({}))
            })
            .await?;
            any = true;
        }
        if !any {
            return Err(ForgeError::Unsupported(
                "no running pipelines to cancel".into(),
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
        let base = self.project_url(account, repo_full_name)?;
        let mr_url = format!("{base}/merge_requests/{number}");
        let mr_response =
            send_with_retry(|| self.request(http, Method::GET, mr_url.clone(), token)).await?;
        let mr: serde_json::Value = mr_response.json().await?;
        let source_branch = mr
            .get("source_branch")
            .and_then(|value| value.as_str())
            .unwrap_or_default()
            .to_owned();
        if source_branch.is_empty() {
            return Ok(Vec::new());
        }
        let mut url = reqwest::Url::parse(&format!("{base}/pipelines"))
            .map_err(|err| ForgeError::Unsupported(format!("invalid pipelines URL: {err}")))?;
        url.query_pairs_mut()
            .append_pair("ref", &source_branch)
            .append_pair("per_page", "10");
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.to_string(), token)).await?;
        let pipelines: Vec<serde_json::Value> = response.json().await?;
        Ok(pipelines
            .into_iter()
            .map(|pipeline| {
                let id = pipeline
                    .get("id")
                    .and_then(|value| value.as_u64())
                    .unwrap_or(0);
                let status = pipeline
                    .get("status")
                    .and_then(|value| value.as_str())
                    .unwrap_or("unknown")
                    .to_owned();
                let state = match status.as_str() {
                    "success" => "success",
                    "failed" => "failure",
                    "canceled" => "cancelled",
                    "skipped" | "manual" => "neutral",
                    "running"
                    | "pending"
                    | "created"
                    | "waiting_for_resource"
                    | "preparing"
                    | "scheduled" => "pending",
                    _ => "neutral",
                };
                CheckStatus {
                    name: format!("Pipeline #{id}"),
                    state: state.to_owned(),
                    description: status,
                    url: pipeline
                        .get("web_url")
                        .and_then(|value| value.as_str())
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
        let base = self.project_url(account, repo_full_name)?;
        let url = format!(
            "{base}/repository/commits/{}/statuses?per_page=20",
            encode_component(sha)
        );
        let response =
            match send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await {
                Ok(response) => response,
                Err(ForgeError::Api { status: 404, .. }) => return Ok(Vec::new()),
                Err(err) => return Err(err),
            };
        let raw: Vec<serde_json::Value> = response.json().await.unwrap_or_default();
        Ok(raw
            .into_iter()
            .map(|item| {
                let status = item
                    .get("status")
                    .and_then(|value| value.as_str())
                    .unwrap_or("unknown");
                let state = match status {
                    "success" => "success",
                    "failed" | "failure" => "failure",
                    "canceled" | "cancelled" => "cancelled",
                    "skipped" | "manual" => "neutral",
                    "pending"
                    | "running"
                    | "created"
                    | "waiting_for_resource"
                    | "preparing"
                    | "scheduled" => "pending",
                    _ => "neutral",
                };
                CheckStatus {
                    name: item
                        .get("name")
                        .or_else(|| item.get("context"))
                        .and_then(|value| value.as_str())
                        .unwrap_or("status")
                        .to_owned(),
                    state: state.to_owned(),
                    description: item
                        .get("description")
                        .and_then(|value| value.as_str())
                        .map(str::to_owned)
                        .filter(|text| !text.is_empty())
                        .unwrap_or_else(|| status.to_owned()),
                    url: item
                        .get("target_url")
                        .or_else(|| item.get("web_url"))
                        .and_then(|value| value.as_str())
                        .map(str::to_owned),
                }
            })
            .collect())
    }

    async fn list_comments(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
    ) -> Result<Vec<Comment>, ForgeError> {
        let notes = self
            .get_notes(http, account, token, repo_full_name, number)
            .await?;
        Ok(notes
            .into_iter()
            .filter(|note| !note.system.unwrap_or(false))
            .map(merge_note)
            .collect())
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
        let note = self
            .post_note(
                http,
                account,
                token,
                repo_full_name,
                number,
                json!({ "body": body }),
            )
            .await?;
        Ok(merge_note(note))
    }

    async fn update_comment(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
        comment_id: &str,
        body: &str,
    ) -> Result<Comment, ForgeError> {
        let base = self.project_url(account, repo_full_name)?;
        let prefer_mr = self.is_mr(account, repo_full_name, number);
        let (first, second) = if prefer_mr {
            ("merge_requests", "issues")
        } else {
            ("issues", "merge_requests")
        };
        let put = |kind: &'static str| {
            let url = format!("{base}/{kind}/{number}/notes/{comment_id}");
            let payload = json!({ "body": body });
            async move {
                let response = send_mutation_with_retry(|| {
                    self.request(http, Method::PUT, url.clone(), token)
                        .json(&payload)
                })
                .await?;
                let note: GlNote = response.json().await?;
                Ok::<_, ForgeError>(note)
            }
        };
        let note = match put(first).await {
            Ok(note) => note,
            Err(ForgeError::Api { status: 404, .. }) => put(second).await?,
            Err(err) => return Err(err),
        };
        self.cache.clear();
        Ok(merge_note(note))
    }

    async fn delete_comment(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
        comment_id: &str,
    ) -> Result<(), ForgeError> {
        let base = self.project_url(account, repo_full_name)?;
        let prefer_mr = self.is_mr(account, repo_full_name, number);
        let (first, second) = if prefer_mr {
            ("merge_requests", "issues")
        } else {
            ("issues", "merge_requests")
        };
        let delete = |kind: &'static str| {
            let url = format!("{base}/{kind}/{number}/notes/{comment_id}");
            async move {
                send_mutation_with_retry(|| self.request(http, Method::DELETE, url.clone(), token))
                    .await
            }
        };
        match delete(first).await {
            Ok(_) => {}
            Err(ForgeError::Api { status: 404, .. }) => {
                delete(second).await?;
            }
            Err(err) => return Err(err),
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
        number: u64,
        comment_id: &str,
    ) -> Result<Vec<Reaction>, ForgeError> {
        let base = self.project_url(account, repo_full_name)?;
        let kind = if self.is_mr(account, repo_full_name, number) {
            "merge_requests"
        } else {
            "issues"
        };
        let url = format!("{base}/{kind}/{number}/notes/{comment_id}/award_emoji?per_page=100");
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await?;
        let raw: Vec<GlAward> = response.json().await?;
        let collected: Vec<(String, bool)> = raw
            .into_iter()
            .map(|award| {
                (
                    award.content().to_owned(),
                    award.user.username.eq_ignore_ascii_case(&account.username),
                )
            })
            .collect();
        Ok(aggregate_reactions(collected.into_iter(), REACTION_ORDER))
    }

    async fn toggle_comment_reaction(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
        comment_id: &str,
        content: &str,
        active: bool,
    ) -> Result<(), ForgeError> {
        let base = self.project_url(account, repo_full_name)?;
        let kind = if self.is_mr(account, repo_full_name, number) {
            "merge_requests"
        } else {
            "issues"
        };
        let emoji = gitlab_emoji_name(content).unwrap_or(content);
        if active {
            let url = format!("{base}/{kind}/{number}/notes/{comment_id}/award_emoji?per_page=100");
            let response =
                send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await?;
            let raw: Vec<GlAward> = response.json().await?;
            if let Some(mine) = raw.into_iter().find(|award| {
                award.name == emoji && award.user.username.eq_ignore_ascii_case(&account.username)
            }) {
                let delete_url = format!(
                    "{base}/{kind}/{number}/notes/{comment_id}/award_emoji/{}",
                    mine.id
                );
                send_mutation_with_retry(|| {
                    self.request(http, Method::DELETE, delete_url.clone(), token)
                })
                .await?;
            }
        } else {
            let mut url = reqwest::Url::parse(&format!(
                "{base}/{kind}/{number}/notes/{comment_id}/award_emoji"
            ))
            .map_err(|err| ForgeError::Unsupported(format!("invalid award URL: {err}")))?;
            url.query_pairs_mut().append_pair("name", emoji);
            let url = url.to_string();
            send_mutation_with_retry(|| {
                self.request(http, Method::POST, url.clone(), token)
                    .json(&json!({}))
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
        let base = self.project_url(account, repo_full_name)?;
        let url = format!("{base}/issues/{number}");
        let mut payload = serde_json::Map::new();
        if let Some(title) = &update.title {
            payload.insert("title".into(), json!(title));
        }
        if let Some(body) = &update.body {
            payload.insert("description".into(), json!(body));
        }
        if let Some(state) = update.state {
            payload.insert(
                "state_event".into(),
                json!(match state {
                    ItemState::Closed => "close",
                    _ => "reopen",
                }),
            );
        }
        let payload = serde_json::Value::Object(payload);
        let response = send_mutation_with_retry(|| {
            self.request(http, Method::PUT, url.clone(), token)
                .json(&payload)
        })
        .await?;
        let raw: GlIssue = response.json().await?;
        self.cache.clear();
        Ok(merge_issue(raw, account.id.as_str(), repo_full_name))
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
        self.mark_mr(account, repo_full_name, number);
        let base = self.project_url(account, repo_full_name)?;
        let url = format!("{base}/merge_requests/{number}");
        let mut payload = serde_json::Map::new();
        if let Some(title) = &update.title {
            payload.insert("title".into(), json!(title));
        }
        if let Some(body) = &update.body {
            payload.insert("description".into(), json!(body));
        }
        if let Some(state) = update.state {
            payload.insert(
                "state_event".into(),
                json!(match state {
                    ItemState::Closed => "close",
                    _ => "reopen",
                }),
            );
        }
        let payload = serde_json::Value::Object(payload);
        let response = send_mutation_with_retry(|| {
            self.request(http, Method::PUT, url.clone(), token)
                .json(&payload)
        })
        .await?;
        let raw: GlMergeRequest = response.json().await?;
        self.cache.clear();
        Ok(merge_mr(raw, account.id.as_str(), repo_full_name))
    }

    async fn list_labels(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
    ) -> Result<Vec<Label>, ForgeError> {
        let base = self.project_url(account, repo_full_name)?;
        let url = format!("{base}/labels?per_page=100");
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await?;
        let raw: Vec<GlLabel> = response.json().await?;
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
        self.put_issue_or_mr(
            http,
            account,
            token,
            repo_full_name,
            number,
            json!({ "labels": labels.join(",") }),
        )
        .await
    }

    async fn list_assignees(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
    ) -> Result<Vec<String>, ForgeError> {
        let base = self.project_url(account, repo_full_name)?;
        Ok(self
            .member_ids(http, account, token, &base)
            .await?
            .into_iter()
            .map(|member| member.username)
            .collect())
    }

    async fn list_milestones(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
    ) -> Result<Vec<Milestone>, ForgeError> {
        let base = self.project_url(account, repo_full_name)?;
        let url = format!("{base}/milestones?per_page=100");
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await?;
        let raw: Vec<GlMilestone> = response.json().await?;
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
        let base = self.project_url(account, repo_full_name)?;
        let members = self.member_ids(http, account, token, &base).await?;
        let ids: Vec<u64> = members
            .into_iter()
            .filter(|member| assignees.iter().any(|name| name == &member.username))
            .map(|member| member.id)
            .collect();
        self.put_issue_or_mr(
            http,
            account,
            token,
            repo_full_name,
            number,
            json!({ "assignee_ids": ids }),
        )
        .await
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
        let id: u64 = milestone
            .and_then(|milestone| milestone.id.parse().ok())
            .unwrap_or(0);
        self.put_issue_or_mr(
            http,
            account,
            token,
            repo_full_name,
            number,
            json!({ "milestone_id": id }),
        )
        .await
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
        self.mark_mr(account, repo_full_name, number);
        let base = self.project_url(account, repo_full_name)?;
        let url = format!("{base}/merge_requests/{number}/merge");
        let payload = json!({
            "squash": method == MergeMethod::Squash,
            "should_remove_source_branch": false,
        });
        send_mutation_with_retry(|| {
            self.request(http, Method::PUT, url.clone(), token)
                .json(&payload)
        })
        .await?;
        let mr_url = format!("{base}/merge_requests/{number}");
        let response =
            send_with_retry(|| self.request(http, Method::GET, mr_url.clone(), token)).await?;
        let raw: GlMergeRequest = response.json().await?;
        self.cache.clear();
        Ok(merge_mr(raw, account.id.as_str(), repo_full_name))
    }

    async fn list_reviews(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
    ) -> Result<Vec<Review>, ForgeError> {
        let base = self.project_url(account, repo_full_name)?;
        let url = format!("{base}/merge_requests/{number}/approvals");
        match send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await {
            Ok(response) => {
                let approvals: GlApprovals = response.json().await.unwrap_or_default();
                Ok(approvals
                    .approved_by
                    .into_iter()
                    .map(|approval| Review {
                        id: approval.user.id.to_string(),
                        author: approval.user.username,
                        state: "APPROVED".into(),
                        body: None,
                        submitted_at: None,
                    })
                    .collect())
            }
            Err(ForgeError::Api {
                status: 403 | 404, ..
            }) => Ok(Vec::new()),
            Err(err) => Err(err),
        }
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
        self.mark_mr(account, repo_full_name, number);
        let base = self.project_url(account, repo_full_name)?;
        if event == ReviewEvent::Approve {
            let url = format!("{base}/merge_requests/{number}/approve");
            send_mutation_with_retry(|| {
                self.request(http, Method::POST, url.clone(), token)
                    .json(&json!({}))
            })
            .await?;
        }
        let note_body = match event {
            ReviewEvent::Comment => body.trim().to_owned(),
            ReviewEvent::Approve if !body.trim().is_empty() => body.trim().to_owned(),
            ReviewEvent::RequestChanges => {
                if body.trim().is_empty() {
                    "Requested changes".to_owned()
                } else {
                    format!("Requested changes:\n\n{}", body.trim())
                }
            }
            _ => String::new(),
        };
        if !note_body.is_empty() {
            self.post_note(
                http,
                account,
                token,
                repo_full_name,
                number,
                json!({ "body": note_body }),
            )
            .await?;
        }
        if !comments.is_empty() {
            let mr_url = format!("{base}/merge_requests/{number}");
            let response =
                send_with_retry(|| self.request(http, Method::GET, mr_url.clone(), token)).await?;
            let mr: GlMergeRequest = response.json().await?;
            if let Some(refs) = mr.diff_refs {
                for comment in comments {
                    let url = format!("{base}/merge_requests/{number}/discussions");
                    let payload = json!({
                        "body": comment.body,
                        "position": {
                            "position_type": "text",
                            "base_sha": refs.base_sha,
                            "start_sha": refs.start_sha,
                            "head_sha": refs.head_sha,
                            "new_path": comment.path,
                            "new_line": comment.line,
                        }
                    });
                    send_mutation_with_retry(|| {
                        self.request(http, Method::POST, url.clone(), token)
                            .json(&payload)
                    })
                    .await?;
                }
            }
        }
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
        let base = self.project_url(account, repo_full_name)?;
        let url = format!("{base}/issues");
        let payload = json!({ "title": title, "description": body });
        let response = send_mutation_with_retry(|| {
            self.request(http, Method::POST, url.clone(), token)
                .json(&payload)
        })
        .await?;
        let raw: GlIssue = response.json().await?;
        self.cache.clear();
        Ok(merge_issue(raw, account.id.as_str(), repo_full_name))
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
        let project = self.project_url(account, repo_full_name)?;
        let url = format!("{project}/merge_requests");
        let title = if draft {
            format!("Draft: {title}")
        } else {
            title.to_owned()
        };
        let payload = json!({
            "source_branch": head,
            "target_branch": base,
            "title": title,
            "description": body,
        });
        let response = send_mutation_with_retry(|| {
            self.request(http, Method::POST, url.clone(), token)
                .json(&payload)
        })
        .await?;
        let raw: GlMergeRequest = response.json().await?;
        self.mark_mr(account, repo_full_name, raw.iid);
        self.cache.clear();
        Ok(merge_mr(raw, account.id.as_str(), repo_full_name))
    }

    async fn mark_notification_read(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
        _notification_id: &str,
    ) -> Result<(), ForgeError> {
        Ok(())
    }

    async fn mark_all_notifications_read(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
    ) -> Result<(), ForgeError> {
        Ok(())
    }

    async fn pull_request_commits(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
    ) -> Result<Vec<RepoCommit>, ForgeError> {
        self.mark_mr(account, repo_full_name, number);
        let base = self.project_url(account, repo_full_name)?;
        let url = format!("{base}/merge_requests/{number}/commits");
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await?;
        let raw: Vec<GlCommit> = response.json().await?;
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
        self.mark_mr(account, repo_full_name, number);
        let base = self.project_url(account, repo_full_name)?;
        let url = format!("{base}/merge_requests/{number}/changes");
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await?;
        let raw: GlMrChanges = response.json().await?;
        Ok(raw
            .changes
            .into_iter()
            .map(|file| {
                let patch = (!file.diff.trim().is_empty()).then_some(file.diff);
                let (additions, deletions) =
                    patch.as_deref().map(count_patch_lines).unwrap_or((0, 0));
                let status = if file.new_file {
                    "added"
                } else if file.deleted_file {
                    "removed"
                } else if file.renamed_file {
                    "renamed"
                } else {
                    "modified"
                };
                CommitDiffFile {
                    previous_path: (file.old_path != file.new_path).then_some(file.old_path),
                    path: file.new_path,
                    status: status.to_owned(),
                    additions,
                    deletions,
                    patch,
                }
            })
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
        _prerelease: bool,
    ) -> Result<RepoRelease, ForgeError> {
        let base = self.project_url(account, repo_full_name)?;
        let url = format!("{base}/releases");
        let payload = json!({
            "tag_name": tag,
            "name": name,
            "description": body,
        });
        let response = send_mutation_with_retry(|| {
            self.request(http, Method::POST, url.clone(), token)
                .json(&payload)
        })
        .await?;
        let raw: GlRelease = response.json().await?;
        self.cache.clear();
        Ok(merge_release(raw, &base, account))
    }

    async fn update_release(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        release_id: &str,
        _tag: &str,
        name: &str,
        body: &str,
        prerelease: bool,
    ) -> Result<RepoRelease, ForgeError> {
        let base = self.project_url(account, repo_full_name)?;
        let url = format!("{base}/releases/{}", encode_component(release_id));
        let payload = json!({ "name": name, "description": body });
        let response = send_mutation_with_retry(|| {
            self.request(http, Method::PUT, url.clone(), token)
                .json(&payload)
        })
        .await?;
        let raw: GlRelease = response.json().await?;
        self.cache.clear();
        // GitLab releases have no separate pre-release flag; keep the field in
        // the normalized model for callers that persist it.
        let _ = prerelease;
        Ok(merge_release(raw, &base, account))
    }

    async fn delete_release(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        release_id: &str,
    ) -> Result<(), ForgeError> {
        let base = self.project_url(account, repo_full_name)?;
        let url = format!("{base}/releases/{}", encode_component(release_id));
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
        let base = self.project_url(account, repo_full_name)?;
        let upload_url = format!("{base}/uploads");
        let response = send_mutation_with_retry(|| {
            let form = reqwest::multipart::Form::new().part(
                "file",
                reqwest::multipart::Part::bytes(bytes.clone()).file_name(asset_name.to_owned()),
            );
            self.request(http, Method::POST, upload_url.clone(), token)
                .multipart(form)
        })
        .await?;
        let upload: GlUpload = response.json().await?;
        let asset_url = format!("{}{}", account.web_base(), upload.full_path);
        let release_url = format!("{base}/releases/{}", encode_component(release_id));
        let existing_response =
            send_with_retry(|| self.request(http, Method::GET, release_url.clone(), token)).await?;
        let existing: GlRelease = existing_response.json().await?;
        let mut links: Vec<serde_json::Value> = existing
            .assets
            .map(|assets| assets.links)
            .unwrap_or_default()
            .into_iter()
            .map(|link| {
                json!({
                    "name": link.name,
                    "url": link.url,
                    "link_type": link.link_type.unwrap_or_else(|| "other".to_owned()),
                })
            })
            .collect();
        links.push(json!({
            "name": asset_name,
            "url": asset_url,
            "link_type": "package",
        }));
        let payload = json!({ "assets": { "links": links } });
        send_mutation_with_retry(|| {
            self.request(http, Method::PUT, release_url.clone(), token)
                .json(&payload)
        })
        .await?;
        self.cache.clear();
        Ok(())
    }

    async fn is_repo_starred(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
        _repo_full_name: &str,
    ) -> Result<bool, ForgeError> {
        // GitLab has no cheap starred-status endpoint.
        Ok(false)
    }

    async fn set_repo_starred(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        starred: bool,
    ) -> Result<(), ForgeError> {
        let base = self.project_url(account, repo_full_name)?;
        let action = if starred { "star" } else { "unstar" };
        let url = format!("{base}/{action}");
        send_mutation_with_retry(|| {
            self.request(http, Method::POST, url.clone(), token)
                .json(&json!({}))
        })
        .await?;
        self.cache.clear();
        Ok(())
    }

    async fn is_repo_watched(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
        _repo_full_name: &str,
    ) -> Result<bool, ForgeError> {
        Ok(false)
    }

    async fn set_repo_watched(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
        _repo_full_name: &str,
        _watched: bool,
    ) -> Result<(), ForgeError> {
        Err(ForgeError::Unsupported(
            "GitLab notification subscriptions are not supported yet".into(),
        ))
    }

    async fn fork_repo(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
    ) -> Result<Repo, ForgeError> {
        let base = self.project_url(account, repo_full_name)?;
        let url = format!("{base}/fork");
        let response = send_mutation_with_retry(|| {
            self.request(http, Method::POST, url.clone(), token)
                .json(&json!({}))
        })
        .await?;
        let raw: GlProject = response.json().await?;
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
        let api_base = self.api_base(&account.host);
        let mut payload = json!({
            "name": request.name,
            "description": request.description,
            "visibility": if request.private { "private" } else { "public" },
            "initialize_with_readme": request.init_readme,
        });
        let owner =
            request.owner.as_deref().map(str::trim).filter(|owner| {
                !owner.is_empty() && !owner.eq_ignore_ascii_case(&account.username)
            });
        if let Some(owner) = owner {
            let mut url = reqwest::Url::parse(&format!("{api_base}/namespaces"))
                .map_err(|err| ForgeError::Unsupported(format!("invalid namespaces URL: {err}")))?;
            url.query_pairs_mut()
                .append_pair("search", owner)
                .append_pair("per_page", "100");
            let response =
                send_with_retry(|| self.request(http, Method::GET, url.to_string(), token)).await?;
            let raw: Vec<serde_json::Value> = response.json().await.unwrap_or_default();
            let namespace_id = raw
                .iter()
                .find(|namespace| {
                    namespace
                        .get("full_path")
                        .and_then(|value| value.as_str())
                        .is_some_and(|path| path.eq_ignore_ascii_case(owner))
                })
                .and_then(|namespace| namespace.get("id").and_then(|value| value.as_u64()));
            let Some(namespace_id) = namespace_id else {
                return Err(ForgeError::Unsupported(format!(
                    "GitLab namespace not found: {owner}"
                )));
            };
            if let Some(object) = payload.as_object_mut() {
                object.insert("namespace_id".into(), json!(namespace_id));
            }
        }
        let url = format!("{api_base}/projects");
        let response = send_mutation_with_retry(|| {
            self.request(http, Method::POST, url.clone(), token)
                .json(&payload)
        })
        .await?;
        let raw: GlProject = response.json().await?;
        self.cache.clear();
        Ok(merge_repo(raw, account))
    }

    async fn list_repo_owners(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
    ) -> Result<Vec<String>, ForgeError> {
        let url = format!(
            "{}/groups?min_access_level=30&per_page=100",
            self.api_base(&account.host)
        );
        let response =
            send_with_retry(|| self.request(http, Method::GET, url.clone(), token)).await?;
        let raw: Vec<serde_json::Value> = response.json().await.unwrap_or_default();
        Ok(raw
            .into_iter()
            .filter_map(|group| {
                group
                    .get("full_path")
                    .or_else(|| group.get("path"))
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
        let (current_owner, current_name) = split_project_path(repo_full_name)?;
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
        let url = self.project_url(account, repo_full_name)?;
        let mut payload = json!({});
        if let Some(object) = payload.as_object_mut() {
            if let Some(description) = &update.description {
                object.insert("description".into(), json!(description));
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
                let slug = slugify_project_path(name);
                if !slug.is_empty() {
                    object.insert("path".into(), json!(slug));
                }
            }
        }
        if let Some(owner) = new_owner {
            let mut namespaces_url =
                reqwest::Url::parse(&format!("{}/namespaces", self.api_base(&account.host)))
                    .map_err(|err| {
                        ForgeError::Unsupported(format!("invalid namespaces URL: {err}"))
                    })?;
            namespaces_url
                .query_pairs_mut()
                .append_pair("search", owner)
                .append_pair("per_page", "100");
            let response = send_with_retry(|| {
                self.request(http, Method::GET, namespaces_url.to_string(), token)
            })
            .await?;
            let raw: Vec<serde_json::Value> = response.json().await.unwrap_or_default();
            let namespace_id = raw
                .iter()
                .find(|namespace| {
                    namespace
                        .get("full_path")
                        .and_then(|value| value.as_str())
                        .is_some_and(|path| path.eq_ignore_ascii_case(owner))
                })
                .and_then(|namespace| namespace.get("id").and_then(|value| value.as_u64()));
            let Some(namespace_id) = namespace_id else {
                return Err(ForgeError::Unsupported(format!(
                    "GitLab namespace not found: {owner}"
                )));
            };
            if let Some(object) = payload.as_object_mut() {
                object.insert("namespace_id".into(), json!(namespace_id));
            }
        }
        let response = send_mutation_with_retry(|| {
            self.request(http, Method::PUT, url.clone(), token)
                .json(&payload)
        })
        .await?;
        let raw: GlProject = response.json().await?;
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
        let url = self.project_url(account, repo_full_name)?;
        send_mutation_with_retry(|| self.request(http, Method::DELETE, url.clone(), token)).await?;
        self.cache.clear();
        Ok(())
    }

    async fn issue_timeline(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
    ) -> Result<Vec<TimelineEvent>, ForgeError> {
        let notes = self
            .get_notes(http, account, token, repo_full_name, number)
            .await?;
        Ok(notes
            .into_iter()
            .filter_map(|note| {
                let summary = note.body.trim().to_owned();
                if summary.is_empty() {
                    return None;
                }
                let system = note.system.unwrap_or(false);
                Some(TimelineEvent {
                    kind: if system {
                        "system".to_owned()
                    } else {
                        "comment".to_owned()
                    },
                    actor: note.author.username,
                    avatar_url: note.author.avatar_url,
                    summary: if system {
                        summary
                    } else {
                        "commented".to_owned()
                    },
                    created_at: note.created_at,
                })
            })
            .collect())
    }
}

fn encode_component(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

fn count_patch_lines(patch: &str) -> (u32, u32) {
    let mut additions = 0u32;
    let mut deletions = 0u32;
    for line in patch.lines() {
        if line.starts_with("+++") || line.starts_with("---") {
            continue;
        }
        if line.starts_with('+') {
            additions += 1;
        } else if line.starts_with('-') {
            deletions += 1;
        }
    }
    (additions, deletions)
}

fn merge_user_profile(user: GlUser) -> UserProfile {
    let web_url = user.web_url.unwrap_or_default();
    UserProfile {
        login: user.username,
        name: user.name,
        bio: user.bio,
        avatar_url: user.avatar_url,
        html_url: web_url,
        public_repos: 0,
        followers: 0,
        following: 0,
        created_at: user.created_at,
    }
}

fn merge_repo(raw: GlProject, account: &Account) -> Repo {
    let upstream = raw.forked_from_project.map(|parent| RepoUpstream {
        full_name: parent.path_with_namespace,
        html_url: parent.web_url,
    });
    let owner_is_me = raw
        .path_with_namespace
        .split('/')
        .next()
        .is_some_and(|owner| owner.eq_ignore_ascii_case(&account.username));
    let access_level = raw.permissions.as_ref().and_then(|permissions| {
        [
            permissions
                .project_access
                .as_ref()
                .and_then(|access| access.access_level),
            permissions
                .group_access
                .as_ref()
                .and_then(|access| access.access_level),
        ]
        .into_iter()
        .flatten()
        .max()
    });
    let admin = owner_is_me || access_level.is_some_and(|level| level >= 50);
    let push = admin || access_level.is_some_and(|level| level >= 30);
    let permissions = RepoPermissions {
        push,
        triage: push,
        admin,
    };
    Repo {
        id: format!("{}:{}", account.id, raw.path_with_namespace),
        account_id: account.id.clone(),
        forge: account.forge.clone(),
        full_name: raw.path_with_namespace,
        description: raw.description,
        private: raw.visibility.as_deref() == Some("private"),
        fork: upstream.is_some(),
        upstream,
        default_branch: raw
            .default_branch
            .filter(|branch| !branch.is_empty())
            .unwrap_or_else(|| "main".into()),
        language: None,
        stars: raw.star_count.unwrap_or_default(),
        forks: raw.forks_count.unwrap_or_default(),
        open_issues: raw.open_issues_count.unwrap_or_default(),
        updated_at: raw.last_activity_at,
        html_url: raw.web_url,
        homepage: None,
        topics: raw.topics,
        archived: raw.archived,
        permissions,
    }
}

fn merge_commit(raw: GlCommit) -> RepoCommit {
    RepoCommit {
        sha: raw.id,
        message: commit_summary(&raw.message),
        author: raw.author_name.unwrap_or_default(),
        avatar_url: None,
        date: raw.created_at,
        html_url: raw.web_url,
    }
}

fn merge_note(raw: GlNote) -> Comment {
    Comment {
        id: raw.id.to_string(),
        author: raw.author.username,
        avatar_url: intern_opt_string(raw.author.avatar_url),
        body: raw.body,
        created_at: raw.created_at,
        html_url: None,
    }
}

fn merge_issue(raw: GlIssue, account_id: &str, repo_full_name: &str) -> Issue {
    Issue {
        id: raw.web_url.clone(),
        account_id: intern(account_id),
        repo_full_name: intern(repo_full_name),
        number: raw.iid,
        title: raw.title,
        body: raw.description,
        state: if raw.state == "closed" {
            ItemState::Closed
        } else {
            ItemState::Open
        },
        author: raw.author.username,
        avatar_url: intern_opt_string(raw.author.avatar_url),
        labels: raw.labels,
        assignees: raw
            .assignees
            .into_iter()
            .map(|user| user.username)
            .collect(),
        milestone: raw.milestone.map(|milestone| Milestone {
            id: milestone.id.to_string(),
            title: milestone.title,
        }),
        comments: raw.user_notes_count.unwrap_or_default(),
        html_url: raw.web_url,
        created_at: raw.created_at,
    }
}

fn merge_mr(raw: GlMergeRequest, account_id: &str, repo_full_name: &str) -> PullRequest {
    let draft = raw.draft.unwrap_or(false)
        || raw
            .title
            .get(..6)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("draft:"));
    let state = if raw.state == "merged" || raw.merged_at.is_some() {
        ItemState::Merged
    } else if raw.state == "closed" {
        ItemState::Closed
    } else if draft {
        ItemState::Draft
    } else {
        ItemState::Open
    };
    PullRequest {
        id: raw.web_url.clone(),
        account_id: intern(account_id),
        repo_full_name: intern(repo_full_name),
        number: raw.iid,
        title: raw.title,
        body: raw.description,
        state,
        draft,
        head: raw.source_branch,
        base: raw.target_branch,
        author: raw.author.username,
        avatar_url: intern_opt_string(raw.author.avatar_url),
        labels: raw.labels,
        assignees: raw
            .assignees
            .into_iter()
            .map(|user| user.username)
            .collect(),
        milestone: raw.milestone.map(|milestone| Milestone {
            id: milestone.id.to_string(),
            title: milestone.title,
        }),
        html_url: raw.web_url,
        created_at: raw.created_at,
    }
}

fn merge_release(release: GlRelease, project_base: &str, account: &Account) -> RepoRelease {
    let tag = release.tag_name.clone();
    let project_path = project_base.rsplit('/').next().unwrap_or_default();
    let _ = project_path;
    let assets = release
        .assets
        .map(|assets| {
            assets
                .links
                .into_iter()
                .filter(|link| {
                    link.link_type.as_deref() != Some("other")
                        && !link.name.is_empty()
                        && !link.url.is_empty()
                })
                .map(|link| ReleaseAsset {
                    name: link.name,
                    size: 0,
                    download_count: None,
                    download_url: link.direct_asset_url.unwrap_or(link.url),
                    digest: None,
                })
                .collect()
        })
        .unwrap_or_default();
    let _ = account;
    RepoRelease {
        id: tag.clone(),
        tag: tag.clone(),
        name: release.name.unwrap_or_else(|| tag.clone()),
        body: release.description,
        published_at: release.released_at,
        html_url: release
            ._links
            .and_then(|links| links.self_link)
            .or(release.web_url),
        prerelease: false,
        assets,
        source_zip: Some(format!("{project_base}/repository/archive.zip?sha={tag}")),
        source_tar: Some(format!(
            "{project_base}/repository/archive.tar.gz?sha={tag}"
        )),
    }
}

const REACTION_ORDER: &[&str] = &[
    "+1", "-1", "laugh", "hooray", "confused", "heart", "rocket", "eyes",
];

fn gitlab_emoji_name(content: &str) -> Option<&'static str> {
    Some(match content {
        "+1" => "thumbsup",
        "-1" => "thumbsdown",
        "laugh" => "laughing",
        "hooray" => "tada",
        "confused" => "confused",
        "heart" => "heart",
        "rocket" => "rocket",
        "eyes" => "eyes",
        _ => return None,
    })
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
    let mut result = Vec::new();
    for content in order {
        if let Some((count, reacted)) = counts.remove(*content) {
            result.push(Reaction {
                content: (*content).to_owned(),
                count,
                reacted,
            });
        }
    }
    for (content, (count, reacted)) in counts {
        result.push(Reaction {
            content,
            count,
            reacted,
        });
    }
    result
}

#[derive(Debug, Deserialize)]
struct GlAward {
    id: u64,
    name: String,
    user: GlUser,
}

impl GlAward {
    fn content(&self) -> &str {
        match self.name.as_str() {
            "thumbsup" => "+1",
            "thumbsdown" => "-1",
            "laughing" => "laugh",
            "tada" => "hooray",
            other => other,
        }
    }
}

#[derive(Debug, Deserialize)]
struct GlUpload {
    full_path: String,
}

fn gitlab_repo_from_url(url: &str) -> String {
    let Ok(parsed) = reqwest::Url::parse(url) else {
        return String::new();
    };
    let path = parsed.path().trim_matches('/');
    let repo = if let Some((before, _)) = path.split_once("/-/") {
        before
    } else if let Some(index) = path.find("/issues/") {
        &path[..index]
    } else if let Some(index) = path.find("/merge_requests/") {
        &path[..index]
    } else {
        ""
    };
    let repo = repo.trim_matches('/');
    if repo.matches('/').count() >= 1 {
        repo.to_owned()
    } else {
        String::new()
    }
}

fn gitlab_blob_url(web_url: &str, reference: &str, path: &str) -> Option<String> {
    if web_url.is_empty() || reference.is_empty() || path.is_empty() {
        return None;
    }
    let mut url = reqwest::Url::parse(web_url).ok()?;
    {
        let mut segments = url.path_segments_mut().ok()?;
        segments.push("-").push("blob").push(reference);
        for segment in path.trim_matches('/').split('/') {
            segments.push(segment);
        }
    }
    Some(url.to_string())
}

#[derive(Debug, Deserialize)]
struct GlUser {
    id: u64,
    username: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    avatar_url: Option<String>,
    #[serde(default)]
    web_url: Option<String>,
    #[serde(default)]
    bio: Option<String>,
    #[serde(default)]
    created_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Deserialize)]
struct GlNamespace {
    #[serde(default)]
    #[allow(dead_code)]
    full_path: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct GlForkParent {
    path_with_namespace: String,
    web_url: String,
}

#[derive(Debug, Clone, Deserialize)]
struct GlAccessLevel {
    #[serde(default)]
    access_level: Option<u64>,
}

#[derive(Debug, Clone, Deserialize)]
struct GlProjectPermissions {
    #[serde(default)]
    project_access: Option<GlAccessLevel>,
    #[serde(default)]
    group_access: Option<GlAccessLevel>,
}

#[derive(Debug, Clone, Deserialize)]
struct GlProject {
    #[serde(default)]
    permissions: Option<GlProjectPermissions>,
    #[serde(default)]
    topics: Vec<String>,
    #[serde(default)]
    archived: bool,
    #[serde(default)]
    #[allow(dead_code)]
    id: u64,
    path_with_namespace: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    visibility: Option<String>,
    #[serde(default)]
    default_branch: Option<String>,
    #[serde(default)]
    forked_from_project: Option<GlForkParent>,
    #[serde(default)]
    star_count: Option<u64>,
    #[serde(default)]
    forks_count: Option<u64>,
    #[serde(default)]
    open_issues_count: Option<u64>,
    #[serde(default)]
    last_activity_at: Option<DateTime<Utc>>,
    web_url: String,
    #[serde(default)]
    #[allow(dead_code)]
    namespace: Option<GlNamespace>,
}

#[derive(Debug, Deserialize)]
struct GlBranch {
    name: String,
}

#[derive(Debug, Deserialize)]
struct GlTreeEntry {
    name: String,
    path: String,
    #[serde(rename = "type")]
    ty: String,
    #[serde(default)]
    size: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct GlFile {
    #[serde(default)]
    file_path: Option<String>,
    #[serde(default)]
    size: Option<u64>,
    #[serde(default)]
    content: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GlCommit {
    id: String,
    message: String,
    #[serde(default)]
    author_name: Option<String>,
    #[serde(default)]
    created_at: Option<DateTime<Utc>>,
    #[serde(default)]
    web_url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GlCommitStats {
    additions: u32,
    deletions: u32,
}

#[derive(Debug, Deserialize)]
struct GlCommitDetail {
    id: String,
    message: String,
    #[serde(default)]
    author_name: Option<String>,
    #[serde(default)]
    created_at: Option<DateTime<Utc>>,
    #[serde(default)]
    web_url: Option<String>,
    #[serde(default)]
    stats: Option<GlCommitStats>,
}

#[derive(Debug, Deserialize)]
struct GlDiff {
    old_path: String,
    new_path: String,
    #[serde(default)]
    new_file: bool,
    #[serde(default)]
    renamed_file: bool,
    #[serde(default)]
    deleted_file: bool,
    #[serde(default)]
    diff: String,
}

#[derive(Debug, Deserialize)]
struct GlMrChanges {
    changes: Vec<GlDiff>,
}

#[derive(Debug, Deserialize)]
struct GlMilestone {
    #[serde(default)]
    id: u64,
    title: String,
}

#[derive(Debug, Deserialize)]
struct GlIssue {
    #[serde(default)]
    #[allow(dead_code)]
    id: u64,
    iid: u64,
    title: String,
    #[serde(default)]
    description: Option<String>,
    state: String,
    author: GlUser,
    #[serde(default)]
    labels: Vec<String>,
    #[serde(default)]
    assignees: Vec<GlUser>,
    #[serde(default)]
    milestone: Option<GlMilestone>,
    #[serde(default)]
    user_notes_count: Option<u64>,
    web_url: String,
    #[serde(default)]
    created_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Deserialize)]
struct GlDiffRefs {
    base_sha: String,
    start_sha: String,
    head_sha: String,
}

#[derive(Debug, Deserialize)]
struct GlMergeRequest {
    iid: u64,
    title: String,
    #[serde(default)]
    description: Option<String>,
    state: String,
    #[serde(default)]
    draft: Option<bool>,
    #[serde(default)]
    merged_at: Option<DateTime<Utc>>,
    source_branch: String,
    target_branch: String,
    author: GlUser,
    #[serde(default)]
    labels: Vec<String>,
    #[serde(default)]
    assignees: Vec<GlUser>,
    #[serde(default)]
    milestone: Option<GlMilestone>,
    web_url: String,
    #[serde(default)]
    created_at: Option<DateTime<Utc>>,
    #[serde(default)]
    diff_refs: Option<GlDiffRefs>,
}

#[derive(Debug, Deserialize)]
struct GlNote {
    id: u64,
    body: String,
    author: GlUser,
    #[serde(default)]
    created_at: Option<DateTime<Utc>>,
    #[serde(default)]
    system: Option<bool>,
    #[serde(default)]
    resolvable: bool,
    #[serde(default)]
    resolved: Option<bool>,
    #[serde(default)]
    position: Option<GlPosition>,
}

#[derive(Debug, Deserialize)]
struct GlDiscussion {
    id: String,
    #[serde(default)]
    notes: Vec<GlNote>,
}

#[derive(Debug, Deserialize)]
struct GlPosition {
    #[serde(default)]
    new_path: Option<String>,
    #[serde(default)]
    old_path: Option<String>,
    #[serde(default)]
    new_line: Option<u64>,
    #[serde(default)]
    old_line: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct GlLabel {
    name: String,
    #[serde(default)]
    color: Option<String>,
    #[serde(default)]
    description: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GlMember {
    id: u64,
    username: String,
}

#[derive(Debug, Deserialize)]
struct GlApproval {
    user: GlUser,
}

#[derive(Debug, Default, Deserialize)]
struct GlApprovals {
    #[serde(default)]
    approved_by: Vec<GlApproval>,
}

#[derive(Debug, Deserialize)]
struct GlReleaseLink {
    name: String,
    url: String,
    #[serde(default)]
    direct_asset_url: Option<String>,
    #[serde(default)]
    link_type: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct GlReleaseAssets {
    #[serde(default)]
    links: Vec<GlReleaseLink>,
}

#[derive(Debug, Deserialize)]
struct GlReleaseLinks {
    #[serde(default, rename = "self")]
    self_link: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GlTag {
    name: String,
    #[serde(default)]
    target: Option<String>,
    #[serde(default)]
    message: Option<String>,
    #[serde(default)]
    commit: Option<GlTagCommit>,
}

#[derive(Debug, Deserialize)]
struct GlTagCommit {
    #[serde(default)]
    id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    created_at: Option<DateTime<Utc>>,
    #[serde(default)]
    web_url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GlRelease {
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    released_at: Option<DateTime<Utc>>,
    #[serde(default)]
    assets: Option<GlReleaseAssets>,
    #[serde(default)]
    _links: Option<GlReleaseLinks>,
    #[serde(default)]
    web_url: Option<String>,
}

/// Validate and return a normalized GitLab project path (`group[/subgroup]/repo`).
fn validate_project_path(full_name: &str) -> Result<&str, ForgeError> {
    let full_name = full_name.trim().trim_matches('/');
    let segments: Vec<&str> = full_name.split('/').collect();
    if segments.len() < 2 || segments.iter().any(|segment| segment.is_empty()) {
        return Err(ForgeError::Api {
            status: 400,
            message: format!("invalid repository name '{full_name}', expected group/project"),
        });
    }
    Ok(full_name)
}

/// Split a GitLab project path at the final slash; the namespace may be nested.
fn split_project_path(full_name: &str) -> Result<(&str, &str), ForgeError> {
    let full_path = validate_project_path(full_name)?;
    let (namespace, project) = full_path.rsplit_once('/').ok_or_else(|| ForgeError::Api {
        status: 400,
        message: format!("invalid repository name '{full_path}', expected group/project"),
    })?;
    Ok((namespace, project))
}

fn slugify_project_path(name: &str) -> String {
    let mut slug = String::new();
    let mut last_separator = false;
    for ch in name.trim().to_lowercase().chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.') {
            slug.push(ch);
            last_separator = false;
        } else if !last_separator && !slug.is_empty() {
            slug.push('-');
            last_separator = true;
        }
    }
    slug.trim_matches('-').to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supports_nested_group_project_paths() {
        assert_eq!(
            validate_project_path("group/sub/project").unwrap(),
            "group/sub/project"
        );
        assert_eq!(
            split_project_path("group/sub/project").unwrap(),
            ("group/sub", "project")
        );
        assert!(validate_project_path("only-one").is_err());
        assert!(validate_project_path("group//project").is_err());
    }

    #[test]
    fn encodes_project_and_file_paths() {
        assert_eq!(encode_component("group/project"), "group%2Fproject");
        assert_eq!(encode_component("src/lib.rs"), "src%2Flib.rs");
    }

    #[test]
    fn counts_patch_lines() {
        let patch = "@@ -1 +1 @@\n-old\n+new\n+extra\n context";
        assert_eq!(count_patch_lines(patch), (2, 1));
    }
}
