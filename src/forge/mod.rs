//! Pluggable forge adapters.
//!
//! To add a new backend (GitLab, generic Gitea/Forgejo, Bitbucket, ...):
//! implement [`ForgeAdapter`] in a new module and register it in
//! [`ForgeRegistry::with_defaults`] (or at runtime via [`ForgeRegistry::register`]).
//! No changes to `model.rs`, `storage.rs`, or `ui/` are required.

pub mod codeberg;
pub mod github;
pub mod gitlab;

use crate::model::{
    Account, CheckStatus, CiJob, Comment, CommitDetail, CommitDiffFile, CreateRepoRequest,
    ForgeCapabilities, ForgeKind, GlobalSearchHit, Issue, ItemPage, ItemState, ItemUpdate, Label,
    LanguageStat, MergeMethod, Milestone, Notification, OwnerProfile, PullRequest, Reaction,
    RemoteUser, Repo, RepoCommit, RepoFile, RepoOverview, RepoRelease, RepoSettingsUpdate, RepoTag,
    Review, ReviewCommentInput, ReviewEvent, ReviewThread, TimelineEvent, UserOverview,
};
use async_trait::async_trait;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use reqwest::{Client, header};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use thiserror::Error;

pub const USER_AGENT: &str = concat!("jigit/", env!("CARGO_PKG_VERSION"));
/// Upper bound on pages fetched for a single list request.
pub const MAX_PAGES: usize = 25;
/// Number of retries after a transient HTTP/network failure.
pub const MAX_RETRIES: u32 = 3;
/// Never wait longer than this for a single retry, even if the server asks for more.
pub const MAX_RETRY_DELAY: Duration = Duration::from_secs(30);

#[derive(Debug, Error)]
pub enum ForgeError {
    #[error("unsupported forge: {0}")]
    Unsupported(String),
    #[error("HTTP error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("forge returned {status}: {message}")]
    Api { status: u16, message: String },
    #[error("invalid JSON from forge: {0}")]
    Json(#[from] serde_json::Error),
    #[error("OAuth error: {0}")]
    OAuth(String),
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

    /// Public profile and daily activity for one user.
    async fn user_overview(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        username: &str,
    ) -> Result<UserOverview, ForgeError>;

    /// Load a public user/organization profile with their repositories.
    async fn owner_profile(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        username: &str,
    ) -> Result<OwnerProfile, ForgeError>;

    async fn list_repos(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
    ) -> Result<Vec<Repo>, ForgeError>;

    /// Search repositories on the forge. Supports forge-specific query syntax.
    async fn search_repositories(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        query: &str,
        limit: usize,
    ) -> Result<Vec<Repo>, ForgeError>;

    /// Repository code page data: branches, one directory listing, README,
    /// recent commits, and releases for `branch`.
    #[allow(clippy::too_many_arguments)]
    async fn repo_overview(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        branch: &str,
        path: &str,
    ) -> Result<RepoOverview, ForgeError>;

    /// Start downloading a release asset or source archive. When
    /// `range_start` is set, the request asks for the remaining bytes so an
    /// interrupted download can resume.
    async fn download_release_asset(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        url: &str,
        range_start: Option<u64>,
    ) -> Result<reqwest::Response, ForgeError>;

    /// Fetch metadata for a single repository (used by tracked repositories
    /// that are not part of the account's own repository list).
    async fn repo_details(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
    ) -> Result<Repo, ForgeError>;

    /// Load releases lazily when the Releases tab is opened.
    async fn repo_releases(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
    ) -> Result<Vec<RepoRelease>, ForgeError>;

    /// Load git tags, including tags that do not have a forge release.
    async fn repo_tags(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
    ) -> Result<Vec<RepoTag>, ForgeError>;

    /// Load a single file from a repository for the in-app file reader.
    async fn repo_file(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        branch: &str,
        path: &str,
    ) -> Result<RepoFile, ForgeError>;

    /// Commit updated text contents for a repository file.
    #[allow(clippy::too_many_arguments)]
    async fn update_repo_file(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
        _repo_full_name: &str,
        _branch: &str,
        _path: &str,
        _content: &str,
        _message: &str,
        _sha: Option<&str>,
    ) -> Result<(), ForgeError> {
        Err(ForgeError::Unsupported(
            "editing files is not supported by this forge".into(),
        ))
    }

    /// Load a commit with its changed files and unified diffs.
    async fn repo_commit(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        sha: &str,
    ) -> Result<CommitDetail, ForgeError>;

    /// Load one page of the repository commit history for `branch`.
    #[allow(clippy::too_many_arguments)]
    async fn repo_commits(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        branch: &str,
        page: u32,
        per_page: usize,
    ) -> Result<Vec<RepoCommit>, ForgeError>;

    /// Total number of commits on `branch` for the repository page counter.
    async fn repo_commit_count(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        branch: &str,
    ) -> Result<u64, ForgeError>;

    /// Load byte counts per programming language for a repository.
    async fn repo_languages(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
    ) -> Result<Vec<LanguageStat>, ForgeError>;

    async fn list_notifications(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
    ) -> Result<Vec<Notification>, ForgeError>;

    /// List issues in one repository, excluding pull requests.
    async fn list_issues(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
    ) -> Result<Vec<Issue>, ForgeError>;

    /// Load one page of issues for progressive repository issue lists.
    #[allow(clippy::too_many_arguments)]
    async fn list_issues_page(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        page: u32,
        per_page: u32,
    ) -> Result<ItemPage<Issue>, ForgeError>;

    /// List pull requests in one repository.
    async fn list_pull_requests(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
    ) -> Result<Vec<PullRequest>, ForgeError>;

    /// Load one page of pull requests for progressive repository lists.
    #[allow(clippy::too_many_arguments)]
    async fn list_pull_requests_page(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        page: u32,
        per_page: u32,
    ) -> Result<ItemPage<PullRequest>, ForgeError>;

    /// List conversation comments on an issue or pull request.
    async fn list_comments(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
    ) -> Result<Vec<Comment>, ForgeError>;

    /// Add a conversation comment to an issue or pull request.
    async fn create_comment(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
        body: &str,
    ) -> Result<Comment, ForgeError>;

    /// Edit a conversation comment authored by the current user.
    #[allow(clippy::too_many_arguments)]
    async fn update_comment(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
        _repo_full_name: &str,
        _number: u64,
        _comment_id: &str,
        _body: &str,
    ) -> Result<Comment, ForgeError> {
        Err(ForgeError::Unsupported(
            "editing comments is not supported by this forge".into(),
        ))
    }

    /// Delete a conversation comment (used for the current user's own comments).
    async fn delete_comment(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
        _repo_full_name: &str,
        _number: u64,
        _comment_id: &str,
    ) -> Result<(), ForgeError> {
        Err(ForgeError::Unsupported(
            "deleting comments is not supported by this forge".into(),
        ))
    }

    /// Change title, body, and/or state of an issue.
    async fn update_issue(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
        update: &ItemUpdate,
    ) -> Result<Issue, ForgeError>;

    /// Change title, body, and/or state of a pull request.
    async fn update_pull_request(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
        update: &ItemUpdate,
    ) -> Result<PullRequest, ForgeError>;

    /// List the labels defined on a repository.
    async fn list_labels(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
    ) -> Result<Vec<Label>, ForgeError>;

    /// Replace the labels applied to an issue or pull request.
    async fn set_labels(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
        labels: &[String],
    ) -> Result<(), ForgeError>;

    /// List users who can be assigned to issues and pull requests.
    async fn list_assignees(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
    ) -> Result<Vec<String>, ForgeError>;

    /// List milestones defined on a repository.
    async fn list_milestones(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
    ) -> Result<Vec<Milestone>, ForgeError>;

    /// Replace the assignees of an issue or pull request.
    async fn set_assignees(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
        assignees: &[String],
    ) -> Result<(), ForgeError>;

    /// Set or clear the milestone of an issue or pull request.
    async fn set_milestone(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
        milestone: Option<&Milestone>,
    ) -> Result<(), ForgeError>;

    /// Merge a pull request and return its refreshed merged state.
    async fn merge_pull_request(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
        method: MergeMethod,
    ) -> Result<PullRequest, ForgeError>;

    /// List submitted reviews for a pull request.
    async fn list_reviews(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
        repo_full_name: &str,
        number: u64,
    ) -> Result<Vec<Review>, ForgeError>;

    /// Submit a pull request review with an optional summary and inline comments.
    #[allow(clippy::too_many_arguments)]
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
    ) -> Result<(), ForgeError>;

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

    /// Best-effort revocation of an OAuth access token when an account is removed.
    async fn revoke_oauth_token(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
    ) -> Result<(), ForgeError> {
        Err(ForgeError::Unsupported(
            "OAuth token revocation is not supported by this forge".into(),
        ))
    }

    /// Mark every unread notification for the account as read. Forges with a
    /// bulk endpoint use one request; others fall back to per-thread updates.
    async fn mark_all_notifications_read(
        &self,
        http: &Client,
        account: &Account,
        token: &str,
    ) -> Result<(), ForgeError>;

    /// Forge-wide issue / pull request search.
    async fn search_issues(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
        _query: &str,
        _limit: usize,
    ) -> Result<Vec<GlobalSearchHit>, ForgeError> {
        Ok(Vec::new())
    }

    /// Search issues and pull requests inside one repository.
    async fn search_repo_items(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
        _repo_full_name: &str,
        _text: &str,
        _limit: usize,
    ) -> Result<Vec<GlobalSearchHit>, ForgeError> {
        Ok(Vec::new())
    }

    /// Forge-wide user search.
    async fn search_users(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
        _query: &str,
        _limit: usize,
    ) -> Result<Vec<GlobalSearchHit>, ForgeError> {
        Ok(Vec::new())
    }

    /// Forge-wide code search (path and repository hits).
    async fn search_code(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
        _query: &str,
        _limit: usize,
    ) -> Result<Vec<GlobalSearchHit>, ForgeError> {
        Ok(Vec::new())
    }

    /// Last commit touching each entry in a repository directory. Loaded after
    /// the base directory listing so slow per-file history does not block it.
    async fn repo_entry_commits(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
        _repo_full_name: &str,
        _branch: &str,
        _paths: &[String],
    ) -> Result<Vec<(String, Option<RepoCommit>)>, ForgeError> {
        Ok(Vec::new())
    }

    /// Raw bytes of a repository file, used for image previews.
    async fn repo_file_raw(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
        _repo_full_name: &str,
        _branch: &str,
        _path: &str,
    ) -> Result<Vec<u8>, ForgeError> {
        Err(ForgeError::Unsupported(
            "raw file previews are not supported by this forge".into(),
        ))
    }

    /// Commit history for a single path.
    #[allow(clippy::too_many_arguments)]
    async fn repo_file_history(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
        _repo_full_name: &str,
        _branch: &str,
        _path: &str,
        _limit: usize,
    ) -> Result<Vec<RepoCommit>, ForgeError> {
        Err(ForgeError::Unsupported(
            "file history is not supported by this forge".into(),
        ))
    }

    /// Commits included in a pull request.
    async fn pull_request_commits(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
        _repo_full_name: &str,
        _number: u64,
    ) -> Result<Vec<RepoCommit>, ForgeError> {
        Err(ForgeError::Unsupported(
            "pull request commits are not supported by this forge".into(),
        ))
    }

    /// Changed files and diffs for a pull request.
    async fn pull_request_files(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
        _repo_full_name: &str,
        _number: u64,
    ) -> Result<Vec<CommitDiffFile>, ForgeError> {
        Err(ForgeError::Unsupported(
            "pull request files are not supported by this forge".into(),
        ))
    }

    /// Reply to an inline review thread.
    #[allow(clippy::too_many_arguments)]
    async fn reply_review_thread(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
        _repo_full_name: &str,
        _number: u64,
        _thread_id: &str,
        _body: &str,
    ) -> Result<(), ForgeError> {
        Err(ForgeError::Unsupported(
            "replying to review threads is not supported by this forge".into(),
        ))
    }

    /// Edit an inline review comment.
    #[allow(clippy::too_many_arguments)]
    async fn edit_review_comment(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
        _repo_full_name: &str,
        _number: u64,
        _comment_id: &str,
        _body: &str,
    ) -> Result<(), ForgeError> {
        Err(ForgeError::Unsupported(
            "editing review comments is not supported by this forge".into(),
        ))
    }

    /// Whether the forge supports reactions on issues and pull requests.
    fn supports_reactions(&self) -> bool {
        false
    }

    /// Reaction counts for one conversation comment.
    #[allow(clippy::too_many_arguments)]
    async fn comment_reactions(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
        _repo_full_name: &str,
        _number: u64,
        _comment_id: &str,
    ) -> Result<Vec<Reaction>, ForgeError> {
        Ok(Vec::new())
    }

    /// Add or remove the current user's reaction on one conversation comment.
    #[allow(clippy::too_many_arguments)]
    async fn toggle_comment_reaction(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
        _repo_full_name: &str,
        _number: u64,
        _comment_id: &str,
        _content: &str,
        _active: bool,
    ) -> Result<(), ForgeError> {
        Err(ForgeError::Unsupported(
            "comment reactions are not supported by this forge".into(),
        ))
    }

    /// Reaction counts for an issue or pull request.
    async fn issue_reactions(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
        _repo_full_name: &str,
        _number: u64,
    ) -> Result<Vec<Reaction>, ForgeError> {
        Ok(Vec::new())
    }

    /// Add or remove the current user's reaction with `content`.
    #[allow(clippy::too_many_arguments)]
    async fn toggle_reaction(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
        _repo_full_name: &str,
        _number: u64,
        _content: &str,
        _active: bool,
    ) -> Result<(), ForgeError> {
        Err(ForgeError::Unsupported(
            "reactions are not supported by this forge".into(),
        ))
    }

    /// Current user's subscription state, or `None` when unsupported.
    async fn issue_subscription(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
        _repo_full_name: &str,
        _number: u64,
    ) -> Result<Option<bool>, ForgeError> {
        Ok(None)
    }

    /// Subscribe or unsubscribe from an issue or pull request.
    async fn set_issue_subscription(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
        _repo_full_name: &str,
        _number: u64,
        _subscribed: bool,
    ) -> Result<(), ForgeError> {
        Err(ForgeError::Unsupported(
            "subscriptions are not supported by this forge".into(),
        ))
    }

    /// Whether the forge supports requested reviewers on pull requests.
    fn supports_reviewers(&self) -> bool {
        false
    }

    /// Requested reviewer usernames for a pull request.
    async fn pull_request_reviewers(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
        _repo_full_name: &str,
        _number: u64,
    ) -> Result<Vec<String>, ForgeError> {
        Ok(Vec::new())
    }

    /// Add and/or remove requested reviewers on a pull request.
    #[allow(clippy::too_many_arguments)]
    async fn update_pull_request_reviewers(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
        _repo_full_name: &str,
        _number: u64,
        _add: &[String],
        _remove: &[String],
    ) -> Result<(), ForgeError> {
        Err(ForgeError::Unsupported(
            "requesting reviewers is not supported by this forge".into(),
        ))
    }

    /// Whether the forge supports converting pull requests to/from draft.
    fn supports_draft_toggle(&self) -> bool {
        false
    }

    /// Convert a pull request to draft or mark it ready for review.
    async fn set_pull_request_draft(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
        _repo_full_name: &str,
        _number: u64,
        _draft: bool,
    ) -> Result<PullRequest, ForgeError> {
        Err(ForgeError::Unsupported(
            "draft toggling is not supported by this forge".into(),
        ))
    }

    /// Human-readable logs / output for the checks of a pull request head.
    async fn pull_request_check_logs(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
        _repo_full_name: &str,
        _number: u64,
    ) -> Result<String, ForgeError> {
        Err(ForgeError::Unsupported(
            "CI logs are not supported by this forge".into(),
        ))
    }

    /// CI jobs belonging to the latest workflow run or pipeline of a pull request.
    async fn pull_request_jobs(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
        _repo_full_name: &str,
        _number: u64,
    ) -> Result<Vec<CiJob>, ForgeError> {
        Ok(Vec::new())
    }

    /// Re-run failed CI jobs / workflow runs for a pull request.
    async fn rerun_failed_checks(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
        _repo_full_name: &str,
        _number: u64,
    ) -> Result<(), ForgeError> {
        Err(ForgeError::Unsupported(
            "re-running CI checks is not supported by this forge".into(),
        ))
    }

    /// Cancel running CI work for a pull request.
    async fn cancel_checks(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
        _repo_full_name: &str,
        _number: u64,
    ) -> Result<(), ForgeError> {
        Err(ForgeError::Unsupported(
            "cancelling CI checks is not supported by this forge".into(),
        ))
    }

    /// Inline review comment threads for a pull request.
    async fn pull_request_review_threads(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
        _repo_full_name: &str,
        _number: u64,
    ) -> Result<Vec<ReviewThread>, ForgeError> {
        Ok(Vec::new())
    }

    /// Resolve or unresolve an inline review thread.
    #[allow(clippy::too_many_arguments)]
    async fn resolve_review_thread(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
        _repo_full_name: &str,
        _number: u64,
        _thread_id: &str,
        _resolved: bool,
    ) -> Result<(), ForgeError> {
        Err(ForgeError::Unsupported(
            "resolving review threads is not supported by this forge".into(),
        ))
    }

    /// CI checks / commit statuses for the head of a pull request.
    async fn pull_request_checks(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
        _repo_full_name: &str,
        _number: u64,
    ) -> Result<Vec<CheckStatus>, ForgeError> {
        Ok(Vec::new())
    }

    /// CI checks / commit statuses attached to one commit SHA.
    async fn commit_checks(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
        _repo_full_name: &str,
        _sha: &str,
    ) -> Result<Vec<CheckStatus>, ForgeError> {
        Ok(Vec::new())
    }

    /// Activity timeline for an issue or pull request.
    async fn issue_timeline(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
        _repo_full_name: &str,
        _number: u64,
    ) -> Result<Vec<TimelineEvent>, ForgeError> {
        Err(ForgeError::Unsupported(
            "issue timelines are not supported by this forge".into(),
        ))
    }

    #[allow(clippy::too_many_arguments)]
    async fn create_release(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
        _repo_full_name: &str,
        _tag: &str,
        _name: &str,
        _body: &str,
        _prerelease: bool,
    ) -> Result<RepoRelease, ForgeError> {
        Err(ForgeError::Unsupported(
            "creating releases is not supported by this forge".into(),
        ))
    }

    #[allow(clippy::too_many_arguments)]
    async fn update_release(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
        _repo_full_name: &str,
        _release_id: &str,
        _tag: &str,
        _name: &str,
        _body: &str,
        _prerelease: bool,
    ) -> Result<RepoRelease, ForgeError> {
        Err(ForgeError::Unsupported(
            "editing releases is not supported by this forge".into(),
        ))
    }

    async fn delete_release(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
        _repo_full_name: &str,
        _release_id: &str,
    ) -> Result<(), ForgeError> {
        Err(ForgeError::Unsupported(
            "deleting releases is not supported by this forge".into(),
        ))
    }

    #[allow(clippy::too_many_arguments)]
    async fn upload_release_asset(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
        _repo_full_name: &str,
        _release_id: &str,
        _asset_name: &str,
        _bytes: Vec<u8>,
    ) -> Result<(), ForgeError> {
        Err(ForgeError::Unsupported(
            "uploading release assets is not supported by this forge".into(),
        ))
    }

    async fn is_repo_starred(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
        _repo_full_name: &str,
    ) -> Result<bool, ForgeError> {
        Ok(false)
    }

    async fn set_repo_starred(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
        _repo_full_name: &str,
        _starred: bool,
    ) -> Result<(), ForgeError> {
        Err(ForgeError::Unsupported(
            "starring repositories is not supported by this forge".into(),
        ))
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
            "watching repositories is not supported by this forge".into(),
        ))
    }

    async fn fork_repo(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
        _repo_full_name: &str,
    ) -> Result<Repo, ForgeError> {
        Err(ForgeError::Unsupported(
            "forking repositories is not supported by this forge".into(),
        ))
    }

    async fn create_repo(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
        _request: &CreateRepoRequest,
    ) -> Result<Repo, ForgeError> {
        Err(ForgeError::Unsupported(
            "creating repositories is not supported by this forge".into(),
        ))
    }

    async fn update_repo_settings(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
        _repo_full_name: &str,
        _update: &RepoSettingsUpdate,
    ) -> Result<Repo, ForgeError> {
        Err(ForgeError::Unsupported(
            "updating repository settings is not supported by this forge".into(),
        ))
    }

    /// Organizations/groups where the signed-in account may create repositories.
    async fn list_repo_owners(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
    ) -> Result<Vec<String>, ForgeError> {
        Ok(Vec::new())
    }

    async fn delete_repo(
        &self,
        _http: &Client,
        _account: &Account,
        _token: &str,
        _repo_full_name: &str,
    ) -> Result<(), ForgeError> {
        Err(ForgeError::Unsupported(
            "deleting repositories is not supported by this forge".into(),
        ))
    }
}

/// Registry of available adapters. Open for extension, closed for modification.
#[derive(Clone)]
pub struct ForgeRegistry {
    adapters: Arc<HashMap<String, Arc<dyn ForgeAdapter>>>,
    cache: ResponseCache,
}

impl Default for ForgeRegistry {
    fn default() -> Self {
        Self {
            adapters: Arc::new(HashMap::new()),
            cache: ResponseCache::new(),
        }
    }
}

impl ForgeRegistry {
    pub fn with_defaults() -> Self {
        Self::with_cache_limits(MAX_CACHE_ENTRIES, MAX_CACHE_BYTES)
    }

    /// Registry whose adapters share a response cache with custom limits.
    pub fn with_cache_limits(max_entries: usize, max_bytes: usize) -> Self {
        let cache = ResponseCache::with_limits(max_entries, max_bytes);
        let mut registry = Self {
            adapters: Arc::new(HashMap::new()),
            cache: cache.clone(),
        };
        registry.register(github::GithubAdapter::with_cache(cache.clone()));
        registry.register(codeberg::CodebergAdapter::with_cache(cache.clone()));
        registry.register(codeberg::CodebergAdapter::gitea_with_cache(cache.clone()));
        registry.register(gitlab::GitlabAdapter::with_cache(cache));
        registry
    }

    /// Resize the shared HTTP response cache at runtime.
    pub fn set_cache_limits(&self, max_entries: usize, max_bytes: usize) {
        self.cache.set_limits(max_entries, max_bytes);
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
    http_client_with_proxy(None)
}

/// HTTP client with an optional proxy applied to every request.
pub fn http_client_with_proxy(proxy: Option<&str>) -> Result<Client, ForgeError> {
    let mut builder = Client::builder()
        .user_agent(USER_AGENT)
        .timeout(std::time::Duration::from_secs(25));
    if let Some(proxy) = proxy.map(str::trim).filter(|proxy| !proxy.is_empty()) {
        builder = builder.proxy(reqwest::Proxy::all(proxy)?);
    }
    builder.build().map_err(ForgeError::Http)
}

/// Client for large streaming downloads: no total-request timeout (only a
/// connect timeout), so slow multi-hundred-MB assets are not aborted.
pub fn download_http_client() -> Result<Client, ForgeError> {
    download_http_client_with_proxy(None)
}

/// Download client with an optional proxy applied to every request.
pub fn download_http_client_with_proxy(proxy: Option<&str>) -> Result<Client, ForgeError> {
    let mut builder = Client::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(std::time::Duration::from_secs(20));
    if let Some(proxy) = proxy.map(str::trim).filter(|proxy| !proxy.is_empty()) {
        builder = builder.proxy(reqwest::Proxy::all(proxy)?);
    }
    builder.build().map_err(ForgeError::Http)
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

/// Compute how long to wait before retrying a transient failure.
///
/// Honors `Retry-After` (seconds) and GitHub's `X-RateLimit-Reset` (Unix epoch)
/// when present, falling back to exponential backoff. Always capped at
/// [`MAX_RETRY_DELAY`].
pub fn retry_delay(headers: &header::HeaderMap, attempt: u32) -> Duration {
    if let Some(raw) = headers
        .get(header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        && let Ok(seconds) = raw.trim().parse::<u64>()
    {
        return Duration::from_secs(seconds).min(MAX_RETRY_DELAY);
    }
    if let Some(raw) = headers
        .get("x-ratelimit-reset")
        .and_then(|v| v.to_str().ok())
        && let Ok(reset_epoch) = raw.trim().parse::<u64>()
        && let Ok(now) = SystemTime::now().duration_since(UNIX_EPOCH)
        && reset_epoch > now.as_secs()
    {
        return Duration::from_secs(reset_epoch - now.as_secs()).min(MAX_RETRY_DELAY);
    }
    Duration::from_millis(500 * 2u64.saturating_pow(attempt)).min(MAX_RETRY_DELAY)
}

/// True when a 403 response is a forgery-side rate limit rather than an
/// authorization failure. Plain 403s (bad token, missing scope) must not be
/// retried.
fn is_rate_limit_forbidden(headers: &header::HeaderMap) -> bool {
    if headers.contains_key(header::RETRY_AFTER) {
        return true;
    }
    headers
        .get("x-ratelimit-remaining")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|remaining| remaining.trim() == "0")
}

fn response_is_retryable(
    status: reqwest::StatusCode,
    headers: &header::HeaderMap,
    retry_server_errors: bool,
) -> bool {
    status == reqwest::StatusCode::TOO_MANY_REQUESTS
        || (status == reqwest::StatusCode::FORBIDDEN && is_rate_limit_forbidden(headers))
        || (retry_server_errors && status.is_server_error())
}

/// Send a request built fresh for each attempt, retrying transient failures.
///
/// Safe to use for reads and idempotent writes. Server errors on non-idempotent
/// POST requests are only retried via [`send_mutation_with_retry`].
pub async fn send_with_retry(
    build: impl Fn() -> reqwest::RequestBuilder,
) -> Result<reqwest::Response, ForgeError> {
    let response = send_raw_with_retry(build, true).await?;
    check_response(response).await
}

/// Like [`send_with_retry`], but never retries a 5xx response for a
/// non-idempotent write (creating an issue or pull request). It still retries
/// rate limits, which the server rejects before doing any work, and failures
/// that happen while establishing a connection.
pub async fn send_mutation_with_retry(
    build: impl Fn() -> reqwest::RequestBuilder,
) -> Result<reqwest::Response, ForgeError> {
    let response = send_raw_with_retry(build, false).await?;
    check_response(response).await
}

/// Retry loop shared by all request helpers. Returns the final response
/// whatever its status, leaving status handling to the caller.
async fn send_raw_with_retry(
    build: impl Fn() -> reqwest::RequestBuilder,
    retry_server_errors: bool,
) -> Result<reqwest::Response, ForgeError> {
    let mut attempt = 0;
    loop {
        match build().send().await {
            Ok(response) => {
                let status = response.status();
                let retryable =
                    response_is_retryable(status, response.headers(), retry_server_errors);
                if status.is_success() || !retryable || attempt >= MAX_RETRIES {
                    return Ok(response);
                }
                let delay = retry_delay(response.headers(), attempt);
                drop(response);
                tokio::time::sleep(delay).await;
            }
            Err(err) => {
                let transient = if retry_server_errors {
                    err.is_connect() || err.is_timeout() || err.is_request()
                } else {
                    err.is_connect()
                };
                if !transient || attempt >= MAX_RETRIES {
                    return Err(ForgeError::Http(err));
                }
                tokio::time::sleep(retry_delay(&header::HeaderMap::new(), attempt)).await;
            }
        }
        attempt += 1;
    }
}

#[derive(Clone)]
struct CachedPage {
    etag: String,
    body: Vec<u8>,
    link: Option<String>,
    total: Option<usize>,
}

/// Maximum number of pages kept in the shared HTTP response cache.
pub const MAX_CACHE_ENTRIES: usize = 256;
/// Maximum total response body bytes kept in the shared HTTP response cache.
pub const MAX_CACHE_BYTES: usize = 6 * 1024 * 1024;

struct CacheInner {
    entries: HashMap<String, CachedPage>,
    order: VecDeque<String>,
    total_bytes: usize,
    max_entries: usize,
    max_bytes: usize,
}

impl Default for CacheInner {
    fn default() -> Self {
        Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
            total_bytes: 0,
            max_entries: MAX_CACHE_ENTRIES,
            max_bytes: MAX_CACHE_BYTES,
        }
    }
}

/// In-memory conditional-GET cache keyed by full request URL.
///
/// The default registry shares one instance between adapters so all forges
/// stay inside a single memory budget. A cached page is revalidated with
/// `If-None-Match`; a `304 Not Modified` answer reuses the stored body and
/// pagination headers instead of consuming the rate limit. The cache is
/// bounded by entry count and total body bytes, evicting the oldest pages.
/// Any successful write clears the cache.
#[derive(Clone)]
pub struct ResponseCache {
    inner: Arc<Mutex<CacheInner>>,
}

impl Default for ResponseCache {
    fn default() -> Self {
        Self::new()
    }
}

impl ResponseCache {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(CacheInner::default())),
        }
    }

    /// Create a cache with explicit caps (0 entries disables caching).
    pub fn with_limits(max_entries: usize, max_bytes: usize) -> Self {
        Self {
            inner: Arc::new(Mutex::new(CacheInner {
                max_entries,
                max_bytes,
                ..CacheInner::default()
            })),
        }
    }

    fn with_inner<R>(&self, f: impl FnOnce(&mut CacheInner) -> R) -> R {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        f(&mut inner)
    }

    fn lookup(&self, url: &str) -> Option<CachedPage> {
        self.with_inner(|inner| inner.entries.get(url).cloned())
    }

    fn store(&self, url: &str, page: CachedPage) {
        let bytes = page.body.len();
        self.with_inner(|inner| {
            if let Some(previous) = inner.entries.insert(url.to_owned(), page) {
                inner.total_bytes = inner.total_bytes.saturating_sub(previous.body.len());
            } else {
                inner.order.push_back(url.to_owned());
            }
            inner.total_bytes += bytes;
            if inner.max_entries == 0 || inner.max_bytes == 0 {
                inner.entries.clear();
                inner.order.clear();
                inner.total_bytes = 0;
                return;
            }
            while inner.entries.len() > inner.max_entries || inner.total_bytes > inner.max_bytes {
                let Some(oldest) = inner.order.pop_front() else {
                    break;
                };
                if let Some(removed) = inner.entries.remove(&oldest) {
                    inner.total_bytes = inner.total_bytes.saturating_sub(removed.body.len());
                }
            }
        });
    }

    /// Resize the cache at runtime. Lowering the limits evicts the oldest
    /// pages immediately; zero disables caching and clears all entries.
    pub fn set_limits(&self, max_entries: usize, max_bytes: usize) {
        self.with_inner(|inner| {
            inner.max_entries = max_entries;
            inner.max_bytes = max_bytes;
            if inner.max_entries == 0 || inner.max_bytes == 0 {
                inner.entries.clear();
                inner.order.clear();
                inner.total_bytes = 0;
                return;
            }
            while inner.entries.len() > inner.max_entries || inner.total_bytes > inner.max_bytes {
                let Some(oldest) = inner.order.pop_front() else {
                    break;
                };
                if let Some(removed) = inner.entries.remove(&oldest) {
                    inner.total_bytes = inner.total_bytes.saturating_sub(removed.body.len());
                }
            }
        });
    }

    /// Drop every cached page. Called after any write so stale lists are not
    /// served on the next refresh.
    pub fn clear(&self) {
        self.with_inner(|inner| {
            inner.entries.clear();
            inner.order.clear();
            inner.total_bytes = 0;
        });
    }

    /// Number of cached pages; used by tests.
    pub fn len(&self) -> usize {
        self.with_inner(|inner| inner.entries.len())
    }

    /// Total cached response body bytes; used by tests.
    pub fn bytes(&self) -> usize {
        self.with_inner(|inner| inner.total_bytes)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

fn header_str(headers: &header::HeaderMap, name: impl header::AsHeaderName) -> Option<String> {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned)
}

/// Fetch one JSON page through the conditional-GET cache.
///
/// `build` receives the stored `ETag` (if any) so it can attach
/// `If-None-Match`. Returns the raw body along with the `Link` and
/// `X-Total-Count` headers that pagination needs.
async fn fetch_page_cached(
    cache: &ResponseCache,
    url: &str,
    build: impl Fn(Option<&str>) -> reqwest::RequestBuilder,
) -> Result<CachedPage, ForgeError> {
    let cached = cache.lookup(url);
    let etag = cached.as_ref().map(|page| page.etag.clone());
    let response = send_raw_with_retry(|| build(etag.as_deref()), true).await?;
    if response.status() == reqwest::StatusCode::NOT_MODIFIED {
        return cached.ok_or_else(|| ForgeError::Api {
            status: 304,
            message: "server returned 304 Not Modified without a cached copy".to_owned(),
        });
    }
    let response = check_response(response).await?;
    let headers = response.headers().clone();
    let body = response.bytes().await?.to_vec();
    let page = CachedPage {
        etag: header_str(&headers, header::ETAG).unwrap_or_default(),
        body,
        link: header_str(&headers, header::LINK),
        total: header_str(&headers, "x-total-count").and_then(|raw| raw.parse::<usize>().ok()),
    };
    if !page.etag.is_empty() {
        cache.store(url, page.clone());
    }
    Ok(page)
}

/// Walk GitHub's `Link: rel="next"` chain with conditional requests.
pub async fn collect_linked_pages_cached<T: DeserializeOwned>(
    cache: &ResponseCache,
    first_url: String,
    build: impl Fn(String, Option<&str>) -> reqwest::RequestBuilder,
) -> Result<Vec<T>, ForgeError> {
    let mut all = Vec::new();
    let mut url = Some(first_url);
    for _ in 0..MAX_PAGES {
        let Some(current) = url.take() else {
            break;
        };
        let page = fetch_page_cached(cache, &current, |etag| build(current.clone(), etag)).await?;
        let chunk: Vec<T> = serde_json::from_slice(&page.body)?;
        all.extend(chunk);
        url = next_link(page.link.as_deref());
    }
    Ok(all)
}

/// Walk Forgejo/Gitea's numbered `page`/`limit` endpoints with conditional requests.
pub async fn collect_offset_pages_cached<T: DeserializeOwned>(
    cache: &ResponseCache,
    base_url: &str,
    limit: usize,
    build: impl Fn(String, Option<&str>) -> reqwest::RequestBuilder,
) -> Result<Vec<T>, ForgeError> {
    let mut all = Vec::new();
    for page in 1..=MAX_PAGES {
        let url = page_url(base_url, page, limit);
        let fetched = fetch_page_cached(cache, &url, |etag| build(url.clone(), etag)).await?;
        let chunk: Vec<T> = serde_json::from_slice(&fetched.body)?;
        let count = chunk.len();
        all.extend(chunk);
        if count < limit || fetched.total.is_some_and(|total| all.len() >= total) {
            break;
        }
    }
    Ok(all)
}

/// Extract the `rel="next"` URL from an RFC 5988 `Link` header.
pub fn next_link(header_value: Option<&str>) -> Option<String> {
    let value = header_value?;
    for part in value.split(',') {
        let (Some(left), Some(right)) = (part.find('<'), part.find('>')) else {
            continue;
        };
        if left >= right {
            continue;
        }
        let url = part.get(left + 1..right)?.trim();
        let params = &part[right + 1..];
        let is_next = params.split(';').any(|param| {
            let param = param.trim();
            param == "rel=next"
                || param == "rel=\"next\""
                || param.starts_with("rel=\"next ")
                || param.starts_with("rel=\"next\t")
        });
        if is_next {
            return Some(url.to_owned());
        }
    }
    None
}

/// Extract the page number advertised by `Link: rel="last"`.
pub fn last_link_page(header_value: Option<&str>) -> Option<u64> {
    let value = header_value?;
    for part in value.split(',') {
        let (Some(left), Some(right)) = (part.find('<'), part.find('>')) else {
            continue;
        };
        if left >= right {
            continue;
        }
        let params = &part[right + 1..];
        let is_last = params.split(';').any(|param| {
            let param = param.trim();
            param == "rel=last"
                || param == "rel=\"last\""
                || param.starts_with("rel=\"last ")
                || param.starts_with("rel=\"last\t")
        });
        if !is_last {
            continue;
        }
        let url = reqwest::Url::parse(part[left + 1..right].trim()).ok()?;
        for (key, value) in url.query_pairs() {
            if key == "page" {
                return value.parse::<u64>().ok();
            }
        }
    }
    None
}

/// Append `page` and `limit` query parameters to a URL that may already have a query string.
pub fn page_url(base: &str, page: usize, limit: usize) -> String {
    let sep = if base.contains('?') { '&' } else { '?' };
    format!("{base}{sep}page={page}&limit={limit}")
}

/// Walk GitHub's `Link: rel="next"` chain, collecting every page of JSON arrays.
pub async fn collect_linked_pages<T: DeserializeOwned>(
    first_url: String,
    build: impl Fn(String) -> reqwest::RequestBuilder,
) -> Result<Vec<T>, ForgeError> {
    let mut all = Vec::new();
    let mut url = Some(first_url);
    for _ in 0..MAX_PAGES {
        let Some(current) = url.take() else {
            break;
        };
        let response = send_with_retry(|| build(current.clone())).await?;
        let next = next_link(
            response
                .headers()
                .get(header::LINK)
                .and_then(|v| v.to_str().ok()),
        );
        let chunk: Vec<T> = response.json().await?;
        all.extend(chunk);
        url = next;
    }
    Ok(all)
}

/// Walk Forgejo/Gitea's numbered `page`/`limit` endpoints until exhaustion.
pub async fn collect_offset_pages<T: DeserializeOwned>(
    base_url: &str,
    limit: usize,
    build: impl Fn(String) -> reqwest::RequestBuilder,
) -> Result<Vec<T>, ForgeError> {
    let mut all = Vec::new();
    for page in 1..=MAX_PAGES {
        let url = page_url(base_url, page, limit);
        let response = send_with_retry(|| build(url.clone())).await?;
        let total = response
            .headers()
            .get("x-total-count")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<usize>().ok());
        let chunk: Vec<T> = response.json().await?;
        let count = chunk.len();
        all.extend(chunk);
        if count < limit || total.is_some_and(|total| all.len() >= total) {
            break;
        }
    }
    Ok(all)
}

/// Deserialize a sequence field that a forge may send as `null`.
///
/// `#[serde(default)]` only covers missing fields; some GitHub and Forgejo
/// responses explicitly return `null` for `labels` or `assignees`.
pub(crate) fn deserialize_null_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

/// Decode a README body returned as base64 (both GitHub and Forgejo).
pub(crate) fn decode_readme_content(content: &str, encoding: Option<&str>) -> Option<String> {
    if encoding.is_none_or(|value| value.eq_ignore_ascii_case("base64")) {
        let cleaned: String = content.chars().filter(|ch| !ch.is_whitespace()).collect();
        STANDARD
            .decode(cleaned.as_bytes())
            .ok()
            .and_then(|bytes| String::from_utf8(bytes).ok())
    } else {
        Some(content.to_owned())
    }
}

/// Decode a repository file response into displayable text.
///
/// Returns `None` for binary data, oversized files whose content the forge
/// omitted, and any other non-UTF-8 payload.
pub(crate) fn decode_file_content(
    content: Option<&str>,
    encoding: Option<&str>,
    size: Option<u64>,
) -> Option<String> {
    if encoding.is_some_and(|value| value.eq_ignore_ascii_case("none")) {
        return None;
    }
    let content = content?;
    if content.is_empty() && size.unwrap_or_default() > 0 {
        return None;
    }
    decode_readme_content(content, encoding).filter(|text| !text.contains('\0'))
}

/// First line of a commit message, trimmed.
pub(crate) fn commit_summary(message: &str) -> String {
    message.lines().next().unwrap_or_default().trim().to_owned()
}

/// Build the JSON body for issue/pull-request edit requests. Both GitHub and
/// Forgejo accept `title`, `body`, and `state` with the same spelling.
pub(crate) fn item_update_payload(update: &ItemUpdate) -> serde_json::Value {
    let mut payload = serde_json::Map::new();
    if let Some(title) = &update.title {
        payload.insert("title".into(), serde_json::json!(title));
    }
    if let Some(body) = &update.body {
        payload.insert("body".into(), serde_json::json!(body));
    }
    if let Some(state) = update.state.and_then(ItemState::api_state) {
        payload.insert("state".into(), serde_json::json!(state));
    }
    serde_json::Value::Object(payload)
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
/// Percent-encode one URI path segment (used for tag links).
pub fn encode_uri_component(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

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
        assert_eq!(
            registry.kinds(),
            vec!["codeberg", "gitea", "github", "gitlab"]
        );
        assert!(registry.get(&ForgeKind::GITHUB.into()).is_some());
        assert!(registry.get(&ForgeKind::CODEBERG.into()).is_some());
        assert!(registry.get(&ForgeKind::GITEA.into()).is_some());
        assert!(registry.get(&ForgeKind::GITLAB.into()).is_some());
        let limited = ForgeRegistry::with_cache_limits(0, 0);
        assert!(limited.get(&ForgeKind::GITHUB.into()).is_some());
    }

    #[test]
    fn response_cache_can_be_resized_at_runtime() {
        let cache = ResponseCache::with_limits(8, 1024);
        let page = |body: &str| CachedPage {
            etag: "etag".into(),
            body: body.as_bytes().to_vec(),
            link: None,
            total: None,
        };
        for index in 0..5 {
            cache.store(&format!("k{index}"), page("12345678"));
        }
        assert_eq!(cache.len(), 5);
        cache.set_limits(2, 1024);
        assert_eq!(cache.len(), 2);
        assert!(cache.lookup("k4").is_some());
        cache.set_limits(0, 1024);
        assert!(cache.is_empty());
    }

    #[test]
    fn response_cache_respects_custom_limits() {
        let cache = ResponseCache::with_limits(2, 1024);
        let page = |body: &str| CachedPage {
            etag: "etag".into(),
            body: body.as_bytes().to_vec(),
            link: None,
            total: None,
        };
        cache.store("a", page("aaaa"));
        cache.store("b", page("bbbb"));
        cache.store("c", page("cccc"));
        assert_eq!(cache.len(), 2);
        assert!(cache.lookup("a").is_none());
        assert!(cache.lookup("c").is_some());

        let disabled = ResponseCache::with_limits(0, 0);
        disabled.store("a", page("aaaa"));
        assert!(disabled.is_empty());

        let tiny = ResponseCache::with_limits(10, 4);
        tiny.store("big", page("123456789"));
        assert!(tiny.is_empty());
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

    #[test]
    fn parses_github_link_next() {
        let header = "<https://api.github.com/user/repos?page=3>; rel=\"next\", \
                      <https://api.github.com/user/repos?page=9>; rel=\"last\"";
        assert_eq!(
            next_link(Some(header)),
            Some("https://api.github.com/user/repos?page=3".into())
        );
        assert_eq!(
            next_link(Some("<https://example.test/?p=2>; rel=\"last\"")),
            None
        );
        assert_eq!(next_link(None), None);
        assert_eq!(next_link(Some("garbage")), None);
    }

    #[test]
    fn retry_delay_honors_headers_and_caps_wait() {
        let mut headers = header::HeaderMap::new();
        headers.insert(header::RETRY_AFTER, header::HeaderValue::from_static("7"));
        assert_eq!(retry_delay(&headers, 0), Duration::from_secs(7));

        headers.insert(
            header::RETRY_AFTER,
            header::HeaderValue::from_static("9999"),
        );
        assert_eq!(retry_delay(&headers, 0), MAX_RETRY_DELAY);

        let mut reset = header::HeaderMap::new();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        reset.insert(
            "x-ratelimit-reset",
            header::HeaderValue::from_str(&(now + 7).to_string()).unwrap(),
        );
        assert!(retry_delay(&reset, 0) >= Duration::from_secs(6));
        reset.insert(
            "x-ratelimit-reset",
            header::HeaderValue::from_str(&(now + 45).to_string()).unwrap(),
        );
        assert_eq!(retry_delay(&reset, 0), MAX_RETRY_DELAY);

        assert_eq!(
            retry_delay(&header::HeaderMap::new(), 0),
            Duration::from_millis(500)
        );
        assert_eq!(
            retry_delay(&header::HeaderMap::new(), 2),
            Duration::from_millis(2000)
        );
    }

    #[test]
    fn page_url_handles_existing_query() {
        assert_eq!(
            page_url("https://forge/api/v1/user/repos", 2, 50),
            "https://forge/api/v1/user/repos?page=2&limit=50"
        );
        assert_eq!(
            page_url("https://forge/api/v1/user/repos?sort=updated", 2, 50),
            "https://forge/api/v1/user/repos?sort=updated&page=2&limit=50"
        );
    }

    #[test]
    fn item_update_payload_omits_absent_fields() {
        let update = ItemUpdate {
            title: None,
            body: Some("new body".into()),
            state: Some(ItemState::Closed),
        };
        assert_eq!(
            item_update_payload(&update),
            serde_json::json!({ "body": "new body", "state": "closed" })
        );
        let merged = ItemUpdate {
            state: Some(ItemState::Merged),
            ..Default::default()
        };
        assert_eq!(item_update_payload(&merged), serde_json::json!({}));
    }

    #[test]
    fn response_cache_evicts_by_entries_and_bytes() {
        let cache = ResponseCache::new();
        for index in 0..(MAX_CACHE_ENTRIES + 5) {
            cache.store(
                &format!("https://forge/page/{index}"),
                CachedPage {
                    etag: "e".into(),
                    body: vec![1; 16],
                    link: None,
                    total: None,
                },
            );
        }
        assert_eq!(cache.len(), MAX_CACHE_ENTRIES);
        assert_eq!(cache.bytes(), MAX_CACHE_ENTRIES * 16);
        assert!(cache.lookup("https://forge/page/0").is_none());
        assert!(
            cache
                .lookup(&format!("https://forge/page/{}", MAX_CACHE_ENTRIES + 4))
                .is_some()
        );

        cache.clear();
        assert!(cache.is_empty());
        assert_eq!(cache.bytes(), 0);

        cache.store(
            "https://forge/huge",
            CachedPage {
                etag: "e".into(),
                body: vec![0; MAX_CACHE_BYTES + 1],
                link: None,
                total: None,
            },
        );
        assert!(cache.is_empty());
        assert_eq!(cache.bytes(), 0);
    }
}
