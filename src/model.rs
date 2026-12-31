//! Forge-neutral domain types shared by every adapter and view.
//!
//! Nothing in this module knows about GitHub or Codeberg JSON representations.
//! Backend-specific decoding lives in `crate::forge`.

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use std::fmt;

/// Extensible forge identifier.
///
/// This is a string-backed newtype rather than a closed enum so that new
/// backends (generic Forgejo/Gitea, GitLab, Bitbucket, ...) can be registered
/// without changing the domain model, storage format, or UI.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ForgeKind(String);

impl ForgeKind {
    pub const GITHUB: &'static str = "github";
    pub const CODEBERG: &'static str = "codeberg";
    pub const GITEA: &'static str = "gitea";
    pub const GITLAB: &'static str = "gitlab";

    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into().trim().to_ascii_lowercase())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for ForgeKind {
    fn from(value: &str) -> Self {
        Self::new(value)
    }
}

impl From<String> for ForgeKind {
    fn from(value: String) -> Self {
        Self::new(value)
    }
}

impl fmt::Display for ForgeKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl PartialEq<&str> for ForgeKind {
    fn eq(&self, other: &&str) -> bool {
        self.0 == *other
    }
}

impl PartialEq<str> for ForgeKind {
    fn eq(&self, other: &str) -> bool {
        self.0 == other
    }
}

/// Capabilities advertised by an adapter, used by the UI to hide or show
/// actions that a given forge does not support.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ForgeCapabilities {
    pub notifications: bool,
    pub create_issue: bool,
    pub create_pull_request: bool,
    pub oauth_device_flow: bool,
    pub oauth_pkce: bool,
}

/// Identity resolved from a forge after verifying a token.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RemoteUser {
    pub username: String,
    pub display_name: Option<String>,
    pub avatar_url: Option<String>,
    /// OAuth/PAT scopes reported by the forge during verification, when available.
    #[serde(default)]
    pub token_scopes: Vec<String>,
}

/// A single configured login. Multiple accounts may share a forge and host if
/// they belong to different users.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Account {
    pub id: String,
    pub forge: ForgeKind,
    pub host: String,
    pub username: String,
    pub display_name: Option<String>,
    pub avatar_url: Option<String>,
    pub created_at: DateTime<Utc>,
    /// Token scopes reported when the account was verified (empty if unknown).
    #[serde(default)]
    pub token_scopes: Vec<String>,
    /// OAuth app client ID used to obtain the token (required for refresh).
    #[serde(default)]
    pub oauth_client_id: Option<String>,
    /// Expiry of the OAuth access token, when the forge reported one.
    #[serde(default)]
    pub oauth_expires_at: Option<DateTime<Utc>>,
}

impl Account {
    pub fn from_remote(forge: ForgeKind, host: String, user: RemoteUser) -> Self {
        let id = Self::make_id(&forge, &host, &user.username);
        Self {
            id,
            forge,
            host,
            username: user.username,
            display_name: user.display_name,
            avatar_url: user.avatar_url,
            created_at: Utc::now(),
            token_scopes: user.token_scopes,
            oauth_client_id: None,
            oauth_expires_at: None,
        }
    }

    pub fn make_id(forge: &ForgeKind, host: &str, username: &str) -> String {
        format!(
            "{}:{}:{}",
            forge.as_str(),
            host.trim().to_ascii_lowercase(),
            username.trim().to_ascii_lowercase()
        )
    }

    pub fn web_base(&self) -> String {
        let host = self.host.trim_end_matches('/');
        if host.starts_with("http://") || host.starts_with("https://") {
            host.to_owned()
        } else {
            format!("https://{host}")
        }
    }

    pub fn label(&self) -> String {
        self.display_name
            .clone()
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| self.username.clone())
    }

    pub fn initials(&self) -> String {
        let source = self.display_name.as_deref().unwrap_or(&self.username);
        source
            .chars()
            .filter(|c| c.is_alphanumeric())
            .take(2)
            .collect::<String>()
            .to_uppercase()
    }
}

/// Unified state for both issues and pull requests.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ItemState {
    Open,
    Closed,
    Merged,
    Draft,
}

impl ItemState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Closed => "closed",
            Self::Merged => "merged",
            Self::Draft => "draft",
        }
    }

    /// State value accepted by forge update endpoints. Merged and draft are
    /// derived states and cannot be set directly.
    pub fn api_state(self) -> Option<&'static str> {
        match self {
            Self::Open => Some("open"),
            Self::Closed => Some("closed"),
            Self::Merged | Self::Draft => None,
        }
    }
}

/// Requested changes to an issue or pull request. `None` fields are left alone.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ItemUpdate {
    pub title: Option<String>,
    pub body: Option<String>,
    pub state: Option<ItemState>,
}

impl ItemUpdate {
    pub fn is_empty(&self) -> bool {
        self.title.is_none() && self.body.is_none() && self.state.is_none()
    }
}

/// A comment on an issue or pull request (GitHub calls these issue comments).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Comment {
    pub id: String,
    pub author: String,
    #[serde(default)]
    pub avatar_url: Option<std::sync::Arc<str>>,
    pub body: String,
    pub created_at: Option<DateTime<Utc>>,
    pub html_url: Option<String>,
}

/// Normalized CI check / commit status attached to a pull request.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CheckStatus {
    pub name: String,
    /// Normalized state: success, failure, pending, neutral, cancelled.
    pub state: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub url: Option<String>,
}

/// One comment inside a pull request review thread.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReviewThreadComment {
    #[serde(default)]
    pub id: String,
    pub author: String,
    #[serde(default)]
    pub avatar_url: Option<String>,
    pub body: String,
    #[serde(default)]
    pub created_at: Option<DateTime<Utc>>,
}

/// One CI job from a workflow run or pipeline.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CiJob {
    pub id: String,
    pub name: String,
    /// Normalized state: success, failure, pending, neutral, cancelled.
    pub state: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub url: Option<String>,
}

/// One hit from forge-wide search (issue, pull request, user or repository).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GlobalSearchHit {
    pub account_id: String,
    /// Normalized kind: `issue`, `pull`, `user`, `repo`, `code`.
    pub kind: String,
    pub title: String,
    #[serde(default)]
    pub subtitle: String,
    pub html_url: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub repo_full_name: String,
}

/// Aggregated reaction on an issue or pull request.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Reaction {
    pub content: String,
    pub count: u64,
    pub reacted: bool,
}

/// A positional review discussion (inline comment thread) on a pull request.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReviewThread {
    pub id: String,
    pub path: String,
    #[serde(default)]
    pub line: Option<u64>,
    #[serde(default)]
    pub resolved: Option<bool>,
    #[serde(default)]
    pub resolvable: bool,
    pub comments: Vec<ReviewThreadComment>,
}

/// Which personal repository flags are active for the signed-in account.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct RepoFlags {
    pub starred: bool,
    pub watched: bool,
}

/// A normalized activity entry from an issue or pull request timeline.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TimelineEvent {
    pub kind: String,
    pub actor: String,
    #[serde(default)]
    pub avatar_url: Option<String>,
    pub summary: String,
    pub created_at: Option<DateTime<Utc>>,
}

/// Strategy used when merging a pull request.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MergeMethod {
    #[default]
    Merge,
    Squash,
    Rebase,
}

impl MergeMethod {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Merge => "merge",
            Self::Squash => "squash",
            Self::Rebase => "rebase",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Merge => "Merge commit",
            Self::Squash => "Squash",
            Self::Rebase => "Rebase",
        }
    }
}

/// Public profile details for a forge user.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct UserProfile {
    pub login: String,
    pub name: Option<String>,
    pub bio: Option<String>,
    pub avatar_url: Option<String>,
    pub html_url: String,
    pub public_repos: u64,
    pub followers: u64,
    pub following: u64,
    pub created_at: Option<DateTime<Utc>>,
}

/// Profile and public repositories for a repository owner (user or organization).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OwnerProfile {
    pub profile: UserProfile,
    pub is_organization: bool,
    pub repos: Vec<Repo>,
}

/// Activity total for one calendar day (UTC).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ActivityDay {
    pub date: NaiveDate,
    pub count: u32,
}

/// A user page snapshot: profile plus daily activity for the heatmap.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct UserOverview {
    pub profile: UserProfile,
    pub activity: Vec<ActivityDay>,
}

/// Verdict submitted with a pull request review.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ReviewEvent {
    Approve,
    RequestChanges,
    #[default]
    Comment,
}

impl ReviewEvent {
    pub fn label(self) -> &'static str {
        match self {
            Self::Approve => "Approve",
            Self::RequestChanges => "Request changes",
            Self::Comment => "Comment",
        }
    }

    pub fn github_event(self) -> &'static str {
        match self {
            Self::Approve => "APPROVE",
            Self::RequestChanges => "REQUEST_CHANGES",
            Self::Comment => "COMMENT",
        }
    }

    pub fn forgejo_event(self) -> &'static str {
        match self {
            Self::Approve => "APPROVED",
            Self::RequestChanges => "REQUEST_CHANGES",
            Self::Comment => "COMMENT",
        }
    }
}

/// An inline review comment anchored to a line in the new version of a file.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReviewCommentInput {
    pub path: String,
    pub line: u64,
    pub body: String,
}

/// A submitted pull request review.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Review {
    pub id: String,
    pub author: String,
    pub state: String,
    pub body: Option<String>,
    pub submitted_at: Option<DateTime<Utc>>,
}

/// A milestone that can be attached to issues and pull requests.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Milestone {
    pub id: String,
    pub title: String,
}

/// A label defined on a repository and applied to issues/pull requests by name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Label {
    pub name: String,
    pub color: Option<String>,
    pub description: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoUpstream {
    pub full_name: String,
    pub html_url: String,
}

/// Options for creating a repository on a forge.
#[derive(Clone, Debug)]
pub struct CreateRepoRequest {
    pub name: String,
    pub description: String,
    pub private: bool,
    /// Optional organization/group namespace; `None` or the account's own
    /// username means the personal namespace.
    pub owner: Option<String>,
    pub init_readme: bool,
    pub gitignore: Option<String>,
    pub license: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct RepoPermissions {
    #[serde(default)]
    pub push: bool,
    #[serde(default)]
    pub triage: bool,
    #[serde(default)]
    pub admin: bool,
}

impl RepoPermissions {
    pub const NONE: Self = Self {
        push: false,
        triage: false,
        admin: false,
    };
    pub const OWNER: Self = Self {
        push: true,
        triage: true,
        admin: true,
    };
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Repo {
    pub id: String,
    pub account_id: String,
    pub forge: ForgeKind,
    pub full_name: String,
    pub description: Option<String>,
    pub private: bool,
    pub fork: bool,
    #[serde(default)]
    pub upstream: Option<RepoUpstream>,
    pub default_branch: String,
    pub language: Option<String>,
    pub stars: u64,
    pub forks: u64,
    pub open_issues: u64,
    pub updated_at: Option<DateTime<Utc>>,
    pub html_url: String,
    #[serde(default)]
    pub homepage: Option<String>,
    #[serde(default)]
    pub topics: Vec<String>,
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub permissions: RepoPermissions,
}

/// Editable repository settings. `None` fields are left unchanged.
#[derive(Clone, Debug, Default)]
pub struct RepoSettingsUpdate {
    pub description: Option<String>,
    pub homepage: Option<String>,
    pub topics: Vec<String>,
    pub archived: Option<bool>,
    pub default_branch: Option<String>,
    /// New repository name (rename) when it differs from the current name.
    pub new_name: Option<String>,
    /// New owner namespace (transfer) when it differs from the current owner.
    pub new_owner: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RepoCommit {
    pub sha: String,
    pub message: String,
    pub author: String,
    #[serde(default)]
    pub avatar_url: Option<std::sync::Arc<str>>,
    pub date: Option<DateTime<Utc>>,
    pub html_url: Option<String>,
}

/// One file or directory in a repository tree listing.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RepoEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size: Option<u64>,
    pub html_url: Option<String>,
    #[serde(default)]
    pub last_commit: Option<RepoCommit>,
}

/// A single file loaded from a repository for the in-app reader.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RepoFile {
    pub path: String,
    pub size: Option<u64>,
    /// Decoded UTF-8 text; `None` for binary or oversized files. Shared so
    /// redraws can clone the file record without copying large file contents.
    pub content: Option<std::sync::Arc<str>>,
    pub html_url: Option<String>,
    /// Blob identifier used by GitHub/Forgejo when updating file contents.
    #[serde(default)]
    pub sha: Option<String>,
}

/// One changed file inside a commit diff.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CommitDiffFile {
    pub path: String,
    pub previous_path: Option<String>,
    pub status: String,
    pub additions: u32,
    pub deletions: u32,
    /// Unified-diff hunk lines (`@@`, `+`, `-`, context). `None` when the
    /// forge omitted the patch (binary file or diff too large).
    pub patch: Option<String>,
}

/// One page of a gradually loaded repository item list.
#[derive(Clone, Debug)]
pub struct ItemPage<T> {
    pub items: Vec<T>,
    pub has_more: bool,
}

/// Number of issues / pull requests requested per progressive page.
pub const ITEMS_PAGE_SIZE: usize = 30;

/// Bytes of code attributed to one language in a repository.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LanguageStat {
    pub name: String,
    pub bytes: u64,
}

/// Number of commits requested per page in the repository commit history.
pub const COMMITS_PER_PAGE: usize = 50;

/// Full commit metadata and per-file diffs for the in-app commit viewer.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CommitDetail {
    pub sha: String,
    pub message: String,
    pub author: String,
    pub avatar_url: Option<std::sync::Arc<str>>,
    pub date: Option<DateTime<Utc>>,
    pub html_url: Option<String>,
    pub additions: u32,
    pub deletions: u32,
    pub files: Vec<CommitDiffFile>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RepoReadme {
    pub path: String,
    pub content: String,
    pub html_url: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReleaseAsset {
    pub name: String,
    pub size: u64,
    #[serde(default)]
    pub download_count: Option<u64>,
    pub download_url: String,
    /// Optional forge-provided checksum (for example GitHub `sha256:...`).
    #[serde(default)]
    pub digest: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RepoRelease {
    #[serde(default)]
    pub id: String,
    pub tag: String,
    pub name: String,
    pub body: Option<String>,
    pub published_at: Option<DateTime<Utc>>,
    pub html_url: Option<String>,
    pub prerelease: bool,
    #[serde(default)]
    pub assets: Vec<ReleaseAsset>,
    #[serde(default)]
    pub source_zip: Option<String>,
    #[serde(default)]
    pub source_tar: Option<String>,
}

/// A git tag in a repository (shown even when it has no forge release).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RepoTag {
    pub name: String,
    #[serde(default)]
    pub commit_sha: Option<String>,
    #[serde(default)]
    pub commit_title: Option<String>,
    #[serde(default)]
    pub created_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub html_url: Option<String>,
    #[serde(default)]
    pub zip_url: Option<String>,
    #[serde(default)]
    pub tar_url: Option<String>,
}

/// Everything needed to render a Codeberg-style repository code page.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RepoOverview {
    pub branch: String,
    pub branches: Vec<String>,
    pub path: String,
    pub entries: Vec<RepoEntry>,
    pub readme: Option<RepoReadme>,
    pub commits: Vec<RepoCommit>,
    pub releases: Vec<RepoRelease>,
    #[serde(default)]
    pub upstream: Option<RepoUpstream>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Issue {
    pub id: String,
    pub account_id: std::sync::Arc<str>,
    pub repo_full_name: std::sync::Arc<str>,
    pub number: u64,
    pub title: String,
    pub body: Option<String>,
    pub state: ItemState,
    pub author: String,
    #[serde(default)]
    pub avatar_url: Option<std::sync::Arc<str>>,
    pub labels: Vec<String>,
    #[serde(default)]
    pub assignees: Vec<String>,
    #[serde(default)]
    pub milestone: Option<Milestone>,
    pub comments: u64,
    pub html_url: String,
    pub created_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PullRequest {
    pub id: String,
    pub account_id: std::sync::Arc<str>,
    pub repo_full_name: std::sync::Arc<str>,
    pub number: u64,
    pub title: String,
    pub body: Option<String>,
    pub state: ItemState,
    #[serde(default)]
    pub draft: bool,
    pub head: String,
    pub base: String,
    pub author: String,
    #[serde(default)]
    pub avatar_url: Option<std::sync::Arc<str>>,
    #[serde(default)]
    pub labels: Vec<String>,
    #[serde(default)]
    pub assignees: Vec<String>,
    #[serde(default)]
    pub milestone: Option<Milestone>,
    pub html_url: String,
    pub created_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SubjectType {
    Issue,
    PullRequest,
    Release,
    Repository,
    Commit,
    Other,
}

impl SubjectType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Issue => "issue",
            Self::PullRequest => "pull",
            Self::Release => "release",
            Self::Repository => "repository",
            Self::Commit => "commit",
            Self::Other => "other",
        }
    }

    /// Parse the subject type strings used by both GitHub and Forgejo.
    pub fn parse(raw: &str) -> Self {
        match raw.to_ascii_lowercase().as_str() {
            "issue" | "issues" => Self::Issue,
            "pull" | "pullrequest" | "pull_request" | "pulls" => Self::PullRequest,
            "release" | "releases" => Self::Release,
            "repository" | "repo" => Self::Repository,
            "commit" | "commits" => Self::Commit,
            _ => Self::Other,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Notification {
    pub id: String,
    pub account_id: std::sync::Arc<str>,
    pub repo_full_name: std::sync::Arc<str>,
    pub subject_title: String,
    pub subject_type: SubjectType,
    pub reason: String,
    pub unread: bool,
    pub html_url: String,
    pub updated_at: Option<DateTime<Utc>>,
}

/// A normalized snapshot of everything Jigit displays for one account.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Workspace {
    pub repos: Vec<Repo>,
    pub notifications: Vec<Notification>,
    /// Non-fatal problems from the last sync, such as a notifications request
    /// failing while the repository list succeeded.
    #[serde(default)]
    pub warnings: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forge_kind_is_extensible_and_case_insensitive() {
        assert_eq!(ForgeKind::new("GitHub"), ForgeKind::GITHUB);
        assert_eq!(ForgeKind::new("Codeberg"), ForgeKind::CODEBERG);
        let custom = ForgeKind::new("GitLab");
        assert_eq!(custom.as_str(), "gitlab");
        assert_ne!(custom, ForgeKind::GITHUB);
    }

    #[test]
    fn account_id_is_stable_and_unique_per_login() {
        let user = RemoteUser {
            username: "alice".into(),
            display_name: None,
            avatar_url: None,
            token_scopes: Vec::new(),
        };
        let gh = Account::from_remote(ForgeKind::GITHUB.into(), "github.com".into(), user.clone());
        let cb = Account::from_remote(ForgeKind::CODEBERG.into(), "codeberg.org".into(), user);
        assert_ne!(gh.id, cb.id);
        assert_eq!(gh.id, "github:github.com:alice");
        assert_eq!(gh.web_base(), "https://github.com");
        assert_eq!(gh.initials(), "AL");
    }

    #[test]
    fn subject_type_parses_both_forge_vocabularies() {
        assert_eq!(SubjectType::parse("Issue"), SubjectType::Issue);
        assert_eq!(SubjectType::parse("Pull"), SubjectType::PullRequest);
        assert_eq!(SubjectType::parse("pull_request"), SubjectType::PullRequest);
        assert_eq!(SubjectType::parse("Release"), SubjectType::Release);
    }
}
