//! Async bridge between the egui UI thread and forge HTTP / keyring calls.
//!
//! UI code only sends [`Command`] values and drains [`Event`] values; no
//! blocking network or keyring I/O ever happens inside `eframe::App::ui`.

use crate::forge::{
    ForgeError, ForgeRegistry, download_http_client_with_proxy, http_client_with_proxy,
    send_with_retry,
};
use crate::git::LocalRepoInfo;
use crate::model::{
    Account, CheckStatus, CiJob, Comment, CommitDetail, CommitDiffFile, CreateRepoRequest,
    ForgeKind, GlobalSearchHit, Issue, ItemPage, ItemUpdate, Label, LanguageStat, MergeMethod,
    Milestone, OwnerProfile, PullRequest, Reaction, Repo, RepoCommit, RepoFile, RepoFlags,
    RepoOverview, RepoRelease, RepoSettingsUpdate, RepoTag, Review, ReviewCommentInput,
    ReviewEvent, ReviewThread, TimelineEvent, UserOverview, Workspace,
};
use crate::storage::TokenStore;
use crate::updater::{InstalledUpdate, UpdateInfo};
use reqwest::Client;
use sha2::Digest as _;
use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;

/// Optional local git push performed before a pull request is opened.
#[derive(Clone, Debug)]
pub struct LocalPushRequest {
    pub path: String,
    pub remote: String,
}

#[derive(Debug)]
pub enum Command {
    VerifyAccount {
        forge: ForgeKind,
        host: String,
        token: String,
    },
    RecheckAccount {
        account: Account,
    },
    RefreshOAuthToken {
        account: Account,
    },
    LoadWorkspace {
        account: Account,
    },
    LoadCachedWorkspace {
        account_id: String,
    },
    LoadIssues {
        account: Account,
        repo: String,
    },
    LoadIssuesPage {
        account: Account,
        repo: String,
        page: u32,
    },
    LoadPullRequests {
        account: Account,
        repo: String,
    },
    LoadPullRequestsPage {
        account: Account,
        repo: String,
        page: u32,
    },
    LoadComments {
        account: Account,
        repo: String,
        number: u64,
    },
    CreateComment {
        account: Account,
        repo: String,
        number: u64,
        body: String,
    },
    DeleteComment {
        account: Account,
        repo: String,
        number: u64,
        comment_id: String,
    },
    EditComment {
        account: Account,
        repo: String,
        number: u64,
        comment_id: String,
        body: String,
    },
    LoadCommentReactions {
        account: Account,
        repo: String,
        number: u64,
        comment_id: String,
    },
    ToggleCommentReaction {
        account: Account,
        repo: String,
        number: u64,
        comment_id: String,
        content: String,
        active: bool,
    },
    UpdateIssue {
        account: Account,
        repo: String,
        number: u64,
        update: ItemUpdate,
    },
    LoadPullReviewers {
        account: Account,
        repo: String,
        number: u64,
    },
    UpdatePullReviewers {
        account: Account,
        repo: String,
        number: u64,
        add: Vec<String>,
        remove: Vec<String>,
    },
    SetPullDraft {
        account: Account,
        repo: String,
        number: u64,
        draft: bool,
    },
    UpdatePullRequest {
        account: Account,
        repo: String,
        number: u64,
        update: ItemUpdate,
    },
    LoadLabels {
        account: Account,
        repo: String,
    },
    SetLabels {
        account: Account,
        repo: String,
        number: u64,
        labels: Vec<String>,
        is_pull: bool,
    },
    MergePullRequest {
        account: Account,
        repo: String,
        number: u64,
        method: MergeMethod,
    },
    LoadAssignees {
        account: Account,
        repo: String,
    },
    LoadMilestones {
        account: Account,
        repo: String,
    },
    SetAssignees {
        account: Account,
        repo: String,
        number: u64,
        assignees: Vec<String>,
        is_pull: bool,
    },
    SetMilestone {
        account: Account,
        repo: String,
        number: u64,
        milestone: Option<Milestone>,
        is_pull: bool,
    },
    LoadReviews {
        account: Account,
        repo: String,
        number: u64,
    },
    SubmitReview {
        account: Account,
        repo: String,
        number: u64,
        event: ReviewEvent,
        body: String,
        comments: Vec<ReviewCommentInput>,
    },
    CreateIssue {
        account: Account,
        repo: String,
        title: String,
        body: String,
    },
    CreatePullRequest {
        account: Account,
        repo: String,
        title: String,
        body: String,
        head: String,
        base: String,
        draft: bool,
        local: Option<LocalPushRequest>,
    },
    ProbeLocalRepo {
        path: String,
    },
    LoadUserOverview {
        account: Account,
        username: String,
    },
    LoadOwnerProfile {
        account: Account,
        username: String,
    },
    LoadRepoOverview {
        account: Account,
        repo: String,
        branch: String,
        path: String,
    },
    LoadRepoEntryCommits {
        account: Account,
        repo: String,
        branch: String,
        path: String,
        paths: Vec<String>,
    },
    LoadRepoDetails {
        account: Account,
        repo: String,
    },
    LoadReleases {
        account: Account,
        repo: String,
    },
    LoadTags {
        account: Account,
        repo: String,
    },
    LoadCommitChecks {
        account: Account,
        repo: String,
        sha: String,
    },
    DownloadReleaseAsset {
        id: u64,
        account: Account,
        url: String,
        filename: String,
        resume_from: u64,
        partial_path: Option<String>,
        expected_digest: Option<String>,
        speed_limit_bps: u64,
    },
    PauseDownload {
        id: u64,
    },
    CancelDownload {
        id: u64,
        partial_path: Option<String>,
    },
    LoadLatestCommit {
        account: Account,
        repo: String,
        branch: String,
    },
    LoadRepoFile {
        account: Account,
        repo: String,
        branch: String,
        path: String,
    },
    LoadCommitDetail {
        account: Account,
        repo: String,
        sha: String,
    },
    LoadCommits {
        account: Account,
        repo: String,
        branch: String,
        page: u32,
    },
    LoadRepoCommitCount {
        account: Account,
        repo: String,
        branch: String,
    },
    LoadRepoLanguages {
        account: Account,
        repo: String,
    },
    LoadAvatar {
        url: String,
        account: Option<Account>,
    },
    GithubDeviceLogin {
        client_id: String,
        host: String,
    },
    ForgejoPkceLogin {
        client_id: String,
        host: String,
        port: u16,
    },
    MarkNotificationRead {
        account: Account,
        notification_id: String,
    },
    MarkAllNotificationsRead {
        account: Account,
    },
    DeleteAccount {
        account_id: String,
        account: Option<Account>,
    },
    LoadRepoFileRaw {
        account: Account,
        repo: String,
        branch: String,
        path: String,
    },
    LoadFileHistory {
        account: Account,
        repo: String,
        branch: String,
        path: String,
    },
    LoadPullCommits {
        account: Account,
        repo: String,
        number: u64,
    },
    LoadPullFiles {
        account: Account,
        repo: String,
        number: u64,
    },
    LoadTimeline {
        account: Account,
        repo: String,
        number: u64,
    },
    LoadPullChecks {
        account: Account,
        repo: String,
        number: u64,
    },
    LoadReviewThreads {
        account: Account,
        repo: String,
        number: u64,
    },
    ResolveReviewThread {
        account: Account,
        repo: String,
        number: u64,
        thread_id: String,
        resolved: bool,
    },
    ReplyReviewThread {
        account: Account,
        repo: String,
        number: u64,
        thread_id: String,
        body: String,
    },
    EditReviewComment {
        account: Account,
        repo: String,
        number: u64,
        comment_id: String,
        body: String,
    },
    LoadReactions {
        account: Account,
        repo: String,
        number: u64,
    },
    ToggleReaction {
        account: Account,
        repo: String,
        number: u64,
        content: String,
        active: bool,
    },
    LoadSubscription {
        account: Account,
        repo: String,
        number: u64,
    },
    SetSubscription {
        account: Account,
        repo: String,
        number: u64,
        subscribed: bool,
    },
    LoadDownloads,
    SaveDownloads {
        json: String,
    },
    LocalGitInspect {
        path: String,
    },
    LocalGitPull {
        path: String,
    },
    LocalGitCheckout {
        path: String,
        branch: String,
    },
    LocalGitCommit {
        path: String,
        message: String,
    },
    LocalGitPush {
        path: String,
        remote: String,
    },
    LocalGitStatus {
        path: String,
    },
    LocalGitDiff {
        path: String,
        staged: bool,
    },
    LocalGitStage {
        path: String,
        file: Option<String>,
    },
    LocalGitUnstage {
        path: String,
        file: Option<String>,
    },
    LocalGitCreateBranch {
        path: String,
        branch: String,
    },
    LocalGitClone {
        url: String,
        dest: String,
    },
    LocalGitBranches {
        path: String,
    },
    LocalGitLog {
        path: String,
        limit: usize,
    },
    LocalGitDeleteBranch {
        path: String,
        branch: String,
    },
    LocalGitCommitPush {
        path: String,
        message: String,
        remote: String,
    },
    LocalGitMerge {
        path: String,
        branch: String,
    },
    LocalGitRebase {
        path: String,
        branch: String,
    },
    LocalGitMergeAbort {
        path: String,
    },
    LocalGitRebaseAbort {
        path: String,
    },
    LocalGitRebaseContinue {
        path: String,
    },
    LocalGitMergeContinue {
        path: String,
    },
    LocalGitStageHunk {
        path: String,
        file: String,
        hunk_index: usize,
    },
    LocalGitDiscardAll {
        path: String,
    },
    LocalGitShowCommit {
        path: String,
        sha: String,
    },
    LocalGitFetch {
        path: String,
    },
    LocalGitPullMode {
        path: String,
        mode: String,
    },
    LocalGitDiscard {
        path: String,
        file: String,
        untracked: bool,
    },
    UpdateRepoFile {
        account: Account,
        repo: String,
        branch: String,
        path: String,
        content: String,
        message: String,
        sha: Option<String>,
    },
    GlobalSearch {
        accounts: Vec<Account>,
        query: String,
    },
    LoadCheckLogs {
        account: Account,
        repo: String,
        number: u64,
    },
    LoadPullJobs {
        account: Account,
        repo: String,
        number: u64,
    },
    RerunChecks {
        account: Account,
        repo: String,
        number: u64,
    },
    CancelChecks {
        account: Account,
        repo: String,
        number: u64,
    },
    LoadRepoFlags {
        account: Account,
        repo: String,
    },
    SetRepoStarred {
        account: Account,
        repo: String,
        starred: bool,
    },
    SetRepoWatched {
        account: Account,
        repo: String,
        watched: bool,
    },
    ForkRepo {
        account: Account,
        repo: String,
    },
    CreateRepo {
        account: Account,
        request: CreateRepoRequest,
    },
    LoadRepoOwners {
        account: Account,
    },
    UpdateRepoSettings {
        account: Account,
        repo: String,
        update: RepoSettingsUpdate,
    },
    CheckForUpdates,
    InstallUpdate {
        info: UpdateInfo,
    },
    DeleteRepo {
        account: Account,
        repo: String,
    },
    CreateRelease {
        account: Account,
        repo: String,
        tag: String,
        name: String,
        body: String,
        prerelease: bool,
    },
    UpdateRelease {
        account: Account,
        repo: String,
        release_id: String,
        tag: String,
        name: String,
        body: String,
        prerelease: bool,
    },
    DeleteRelease {
        account: Account,
        repo: String,
        release_id: String,
    },
    UploadReleaseAsset {
        account: Account,
        repo: String,
        release_id: String,
        path: String,
    },
}

#[derive(Debug)]
pub enum Event {
    AccountVerified(Result<Account, String>),
    AccountRechecked {
        account_id: String,
        result: Result<Account, String>,
    },
    OAuthTokenRefreshed {
        account_id: String,
        expires_at: Option<chrono::DateTime<chrono::Utc>>,
        result: Result<(), String>,
    },
    WorkspaceLoaded {
        account_id: String,
        result: Result<Workspace, String>,
    },
    WorkspaceCacheLoaded {
        account_id: String,
        workspace: Option<Workspace>,
    },
    IssuesLoaded {
        key: String,
        result: Result<Vec<Issue>, String>,
    },
    IssuesPageLoaded {
        key: String,
        page: u32,
        result: Result<ItemPage<Issue>, String>,
    },
    PullRequestsLoaded {
        key: String,
        result: Result<Vec<PullRequest>, String>,
    },
    PullRequestsPageLoaded {
        key: String,
        page: u32,
        result: Result<ItemPage<PullRequest>, String>,
    },
    CommentsLoaded {
        key: String,
        result: Result<Vec<Comment>, String>,
    },
    CommentCreated {
        key: String,
        result: Result<Comment, String>,
    },
    CommentDeleted {
        key: String,
        comment_id: String,
        result: Result<(), String>,
    },
    CommentUpdated {
        key: String,
        result: Result<Comment, String>,
    },
    CommentReactionsLoaded {
        key: String,
        comment_id: String,
        result: Result<Vec<Reaction>, String>,
    },
    CommentReactionToggled {
        key: String,
        comment_id: String,
        content: String,
        active: bool,
        result: Result<(), String>,
    },
    PullReviewersLoaded {
        key: String,
        result: Result<Vec<String>, String>,
    },
    PullReviewersUpdated {
        key: String,
        add: Vec<String>,
        remove: Vec<String>,
        result: Result<(), String>,
    },
    IssueUpdated {
        key: String,
        number: u64,
        result: Result<Issue, String>,
    },
    PullRequestUpdated {
        key: String,
        number: u64,
        result: Result<PullRequest, String>,
    },
    LabelsLoaded {
        key: String,
        result: Result<Vec<Label>, String>,
    },
    LabelsUpdated {
        key: String,
        number: u64,
        labels: Vec<String>,
        is_pull: bool,
        result: Result<(), String>,
    },
    PullRequestMerged {
        key: String,
        number: u64,
        result: Result<PullRequest, String>,
    },
    AssigneesLoaded {
        key: String,
        result: Result<Vec<String>, String>,
    },
    MilestonesLoaded {
        key: String,
        result: Result<Vec<Milestone>, String>,
    },
    AssigneesUpdated {
        key: String,
        number: u64,
        assignees: Vec<String>,
        is_pull: bool,
        result: Result<(), String>,
    },
    MilestoneUpdated {
        key: String,
        number: u64,
        milestone: Option<Milestone>,
        is_pull: bool,
        result: Result<(), String>,
    },
    ReviewsLoaded {
        key: String,
        result: Result<Vec<Review>, String>,
    },
    ReviewSubmitted {
        key: String,
        number: u64,
        result: Result<(), String>,
    },
    IssueCreated(Result<Issue, String>),
    PullRequestCreated(Result<PullRequest, String>),
    LocalRepoProbed(Result<LocalRepoInfo, String>),
    UserLoaded {
        key: String,
        result: Result<UserOverview, String>,
    },
    OwnerProfileLoaded {
        account_id: String,
        username: String,
        result: Result<OwnerProfile, String>,
    },
    RepoOverviewLoaded {
        key: String,
        branch: String,
        path: String,
        result: Result<RepoOverview, String>,
    },
    RepoEntryCommitsLoaded {
        key: String,
        branch: String,
        path: String,
        result: Result<Vec<(String, Option<crate::model::RepoCommit>)>, String>,
    },
    RepoFileLoaded {
        key: String,
        branch: String,
        path: String,
        result: Result<RepoFile, String>,
    },
    RepoDetailsLoaded {
        account_id: String,
        repo: String,
        result: Result<Repo, String>,
    },
    ReleasesLoaded {
        key: String,
        result: Result<Vec<RepoRelease>, String>,
    },
    TagsLoaded {
        key: String,
        result: Result<Vec<RepoTag>, String>,
    },
    CommitChecksLoaded {
        key: String,
        result: Result<Vec<CheckStatus>, String>,
    },
    ReleaseAssetProgress {
        id: u64,
        downloaded: u64,
        total: Option<u64>,
    },
    ReleaseAssetDownloaded {
        id: u64,
        filename: String,
        result: Result<String, String>,
    },
    DownloadPaused {
        id: u64,
        path: String,
        downloaded: u64,
        total: Option<u64>,
    },
    DownloadCancelled {
        id: u64,
    },
    LatestCommitLoaded {
        account_id: String,
        repo: String,
        result: Result<Option<RepoCommit>, String>,
    },
    CommitDetailLoaded {
        key: String,
        sha: String,
        result: Result<CommitDetail, String>,
    },
    CommitsLoaded {
        key: String,
        branch: String,
        page: u32,
        result: Result<Vec<RepoCommit>, String>,
    },
    RepoLanguagesLoaded {
        key: String,
        result: Result<Vec<LanguageStat>, String>,
    },
    RepoCommitCountLoaded {
        key: String,
        branch: String,
        result: Result<u64, String>,
    },
    AvatarLoaded {
        url: String,
        result: Result<crate::imaging::DecodedImage, String>,
    },
    DeviceCodeReady(crate::oauth::DeviceCodeInfo),
    OAuthUrlReady {
        url: String,
    },
    NotificationMarked {
        account_id: String,
        notification_id: String,
        result: Result<(), String>,
    },
    AllNotificationsMarked {
        account_id: String,
        result: Result<(), String>,
    },
    AccountDeleted {
        account_id: String,
        result: Result<(), String>,
    },
    Noop,
    DownloadsLoaded {
        items: Vec<crate::storage::PersistedDownload>,
    },
    LocalGitDone {
        result: Result<String, String>,
        info: Option<crate::git::LocalRepoInfo>,
    },
    LocalGitStatusLoaded {
        result: Result<Vec<crate::git::LocalChangedFile>, String>,
    },
    LocalGitDiffLoaded {
        staged: bool,
        result: Result<String, String>,
    },
    LocalGitBranchesLoaded {
        path: String,
        result: Result<Vec<crate::git::LocalBranch>, String>,
    },
    LocalGitLogLoaded {
        path: String,
        result: Result<Vec<crate::git::LocalCommit>, String>,
    },
    LocalGitCommitDiffLoaded {
        sha: String,
        result: Result<String, String>,
    },
    RepoFileUpdated {
        key: String,
        path: String,
        result: Result<(), String>,
    },
    GlobalSearchLoaded {
        query: String,
        hits: Vec<GlobalSearchHit>,
        errors: Vec<String>,
    },
    CheckLogsLoaded {
        key: String,
        result: Result<String, String>,
    },
    PullJobsLoaded {
        key: String,
        result: Result<Vec<CiJob>, String>,
    },
    CiActionDone {
        key: String,
        result: Result<(), String>,
    },
    RepoFileRawLoaded {
        key: String,
        branch: String,
        path: String,
        result: Result<crate::imaging::DecodedImage, String>,
    },
    FileHistoryLoaded {
        key: String,
        path: String,
        result: Result<Vec<RepoCommit>, String>,
    },
    PullCommitsLoaded {
        key: String,
        number: u64,
        result: Result<Vec<RepoCommit>, String>,
    },
    PullFilesLoaded {
        key: String,
        number: u64,
        result: Result<Vec<CommitDiffFile>, String>,
    },
    TimelineLoaded {
        key: String,
        number: u64,
        result: Result<Vec<TimelineEvent>, String>,
    },
    PullChecksLoaded {
        key: String,
        number: u64,
        result: Result<Vec<CheckStatus>, String>,
    },
    ReviewThreadsLoaded {
        key: String,
        number: u64,
        result: Result<Vec<ReviewThread>, String>,
    },
    ReviewThreadResolved {
        key: String,
        number: u64,
        thread_id: String,
        resolved: bool,
        result: Result<(), String>,
    },
    ReviewThreadReplied {
        key: String,
        result: Result<(), String>,
    },
    ReviewCommentEdited {
        key: String,
        result: Result<(), String>,
    },
    ReactionsLoaded {
        key: String,
        result: Result<Vec<Reaction>, String>,
    },
    ReactionToggled {
        key: String,
        result: Result<(), String>,
    },
    SubscriptionLoaded {
        key: String,
        result: Result<Option<bool>, String>,
    },
    SubscriptionUpdated {
        key: String,
        subscribed: bool,
        result: Result<(), String>,
    },
    RepoFlagsLoaded {
        key: String,
        result: Result<RepoFlags, String>,
    },
    RepoStarred {
        key: String,
        starred: bool,
        result: Result<(), String>,
    },
    RepoWatched {
        key: String,
        watched: bool,
        result: Result<(), String>,
    },
    RepoForked {
        account_id: String,
        repo: String,
        result: Result<Repo, String>,
    },
    RepoCreated {
        account_id: String,
        result: Result<Repo, String>,
    },
    RepoOwnersLoaded {
        account_id: String,
        result: Result<Vec<String>, String>,
    },
    RepoSettingsUpdated {
        account_id: String,
        repo: String,
        result: Result<Repo, String>,
    },
    UpdateChecked {
        result: Result<UpdateInfo, String>,
    },
    UpdateInstalled {
        result: Result<InstalledUpdate, String>,
    },
    RepoDeleted {
        account_id: String,
        repo: String,
        result: Result<(), String>,
    },
    ReleaseMutated {
        key: String,
        result: Result<String, String>,
    },
}

pub struct Worker {
    tx: tokio::sync::mpsc::UnboundedSender<Command>,
    rx: Receiver<Event>,
}

impl Worker {
    pub fn spawn(registry: ForgeRegistry) -> Self {
        Self::spawn_with_wake(registry, || {})
    }

    /// Spawn the worker and invoke `wake` after every event is queued so the
    /// GUI can repaint promptly even when it is otherwise idle.
    pub fn spawn_with_wake(
        registry: ForgeRegistry,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        Self::spawn_with_wake_and_proxy(registry, None, wake)
    }

    /// Spawn the worker with an optional HTTP(S) proxy used for all forge
    /// requests and downloads.
    pub fn spawn_with_wake_and_proxy(
        registry: ForgeRegistry,
        proxy: Option<String>,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        let (tx, mut cmd_rx) = tokio::sync::mpsc::unbounded_channel::<Command>();
        let (event_tx, rx) = mpsc::channel::<Event>();
        let wake: std::sync::Arc<dyn Fn() + Send + Sync> = std::sync::Arc::new(wake);

        thread::Builder::new()
            .name("jigit-worker".into())
            .spawn(move || {
                let runtime = match tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    Ok(rt) => rt,
                    Err(err) => {
                        eprintln!("jigit: failed to start async runtime: {err}");
                        return;
                    }
                };
                let tokens = TokenStore::new();
                let proxy = proxy
                    .as_deref()
                    .map(str::trim)
                    .filter(|proxy| !proxy.is_empty());
                let http = match http_client_with_proxy(proxy) {
                    Ok(client) => client,
                    Err(err) => {
                        eprintln!("jigit: failed to build HTTP client: {err}");
                        return;
                    }
                };
                let download_http = match download_http_client_with_proxy(proxy) {
                    Ok(client) => client,
                    Err(err) => {
                        eprintln!("jigit: failed to build download client: {err}");
                        return;
                    }
                };

                runtime.block_on(async move {
                    let download_cancels: Arc<Mutex<HashMap<u64, tokio::sync::watch::Sender<u8>>>> =
                        Arc::new(Mutex::new(HashMap::new()));
                    while let Some(command) = cmd_rx.recv().await {
                        let registry = registry.clone();
                        let tokens = tokens.clone();
                        let http = http.clone();
                        let download_http = download_http.clone();
                        let events = event_tx.clone();
                        let wake = std::sync::Arc::clone(&wake);
                        let cancels = Arc::clone(&download_cancels);
                        let cancels_cleanup = Arc::clone(&download_cancels);
                        let (cancel_rx, download_id) = match &command {
                            Command::DownloadReleaseAsset { id, .. } => {
                                let (tx, rx) = tokio::sync::watch::channel(0u8);
                                cancels.lock().unwrap().insert(*id, tx);
                                (Some(rx), Some(*id))
                            }
                            _ => (None, None),
                        };
                        tokio::spawn(async move {
                            let event = handle_command(
                                command,
                                &registry,
                                &tokens,
                                &http,
                                &download_http,
                                &events,
                                cancel_rx,
                                &cancels,
                            )
                            .await;
                            let _ = events.send(event);
                            wake();
                            if let Some(id) = download_id {
                                cancels_cleanup.lock().unwrap().remove(&id);
                            }
                        });
                    }
                });
                runtime.shutdown_timeout(std::time::Duration::from_millis(500));
            })
            .expect("spawn jigit worker thread");

        Self { tx, rx }
    }

    pub fn send(&self, command: Command) {
        let _ = self.tx.send(command);
    }

    pub fn drain(&self) -> Vec<Event> {
        self.rx.try_iter().collect()
    }
}

/// Stable cache key for per-repository issue/PR lists.
pub fn repo_items_key(account_id: &str, repo: &str) -> String {
    format!("{account_id}:{repo}")
}

fn repo_search_hit(repo: Repo) -> GlobalSearchHit {
    let mut details = Vec::new();
    if let Some(description) = repo
        .description
        .as_deref()
        .map(str::trim)
        .filter(|description| !description.is_empty())
    {
        details.push(description.to_owned());
    }
    if let Some(language) = repo.language.as_deref().filter(|lang| !lang.is_empty()) {
        details.push(language.to_owned());
    }
    details.push(format!("{} stars", repo.stars));
    if repo.forks > 0 {
        details.push(format!("{} forks", repo.forks));
    }
    GlobalSearchHit {
        account_id: repo.account_id.clone(),
        kind: "repo".into(),
        title: repo.full_name.clone(),
        subtitle: details.join(" · "),
        html_url: repo.html_url.clone(),
        author: repo
            .full_name
            .split('/')
            .next()
            .unwrap_or_default()
            .to_owned(),
        repo_full_name: repo.full_name,
    }
}

/// Stable cache key for the comments of one issue or pull request.
pub fn comments_key(account_id: &str, repo: &str, number: u64) -> String {
    format!("{account_id}:{repo}#{number}")
}

/// Stable cache key for the CI checks of one commit.
pub fn commit_checks_key(account_id: &str, repo: &str, sha: &str) -> String {
    format!("{}::checks::{}", repo_items_key(account_id, repo), sha)
}

/// Stable request key for a user profile lookup.
pub fn user_key(account_id: &str, username: &str) -> String {
    format!(
        "{account_id}:{}",
        username.trim().trim_start_matches('@').to_ascii_lowercase()
    )
}

fn oauth_refresh_key(account_id: &str) -> String {
    format!("{account_id}#oauth_refresh")
}

async fn token_for(tokens: &TokenStore, account_id: &str) -> Result<String, ForgeError> {
    let tokens = tokens.clone();
    let account_id = account_id.to_owned();
    let found = tokio::task::spawn_blocking(move || tokens.get(&account_id))
        .await
        .map_err(|err| ForgeError::Unsupported(format!("token lookup failed: {err}")))?;
    found.ok_or_else(|| {
        ForgeError::Unsupported("token not found in keyring for this account".to_owned())
    })
}

async fn store_token(tokens: &TokenStore, account_id: &str, token: &str) -> Result<(), ForgeError> {
    let tokens = tokens.clone();
    let account_id = account_id.to_owned();
    let token = token.to_owned();
    tokio::task::spawn_blocking(move || tokens.set(&account_id, &token))
        .await
        .map_err(|err| ForgeError::Unsupported(format!("token storage failed: {err}")))?
        .map_err(|err| ForgeError::Unsupported(format!("token storage failed: {err}")))
}

fn notification_warning(forge: &ForgeKind, error: &str) -> String {
    let text = error.to_string();
    if forge.as_str() == ForgeKind::GITHUB
        && text.contains("403")
        && (text.contains("Resource not accessible") || text.contains("notifications"))
    {
        "GitHub notifications need a classic personal access token with the `notifications` (or `repo`) scope; fine-grained PATs are not accepted by GitHub's notifications API. Repositories synced normally.".to_owned()
    } else {
        format!("notifications could not be loaded: {text}")
    }
}

#[allow(clippy::too_many_arguments)]
async fn handle_command(
    command: Command,
    registry: &ForgeRegistry,
    tokens: &TokenStore,
    http: &Client,
    download_http: &Client,
    events: &Sender<Event>,
    mut cancel_rx: Option<tokio::sync::watch::Receiver<u8>>,
    download_cancels: &Arc<Mutex<HashMap<u64, tokio::sync::watch::Sender<u8>>>>,
) -> Event {
    match command {
        Command::GithubDeviceLogin { client_id, host } => {
            let client_id = client_id.trim().to_owned();
            let result = async {
                let host = crate::forge::normalize_host(&host, "github.com");
                let kind = ForgeKind::from(ForgeKind::GITHUB);
                let adapter = registry.adapter_for(&kind)?;
                let (info, device_code) =
                    crate::oauth::start_github_device_flow(http, &host, &client_id).await?;
                let interval = info.interval;
                let expires_in = info.expires_in;
                let _ = events.send(Event::DeviceCodeReady(info));
                let token = crate::oauth::poll_github_device_token(
                    http,
                    &host,
                    &client_id,
                    &device_code,
                    interval,
                    expires_in,
                )
                .await?;
                let user = adapter.verify(http, &host, &token).await?;
                let account = Account::from_remote(kind, host, user);
                store_token(tokens, &account.id, &token).await?;
                Ok::<_, ForgeError>(account)
            }
            .await;
            Event::AccountVerified(result.map_err(|e| e.to_string()))
        }
        Command::ForgejoPkceLogin {
            client_id,
            host,
            port,
        } => {
            let client_id = client_id.trim().to_owned();
            let result = async {
                let host = crate::forge::normalize_host(&host, "codeberg.org");
                let kind = ForgeKind::from(ForgeKind::CODEBERG);
                let adapter = registry.adapter_for(&kind)?;
                let (verifier, challenge) = crate::oauth::pkce_pair();
                let state = crate::oauth::random_state();
                let (listener, redirect_uri) = crate::oauth::bind_loopback(port).await?;
                let url = crate::oauth::forgejo_authorize_url(
                    &host,
                    &client_id,
                    &redirect_uri,
                    &state,
                    &challenge,
                )?;
                let _ = events.send(Event::OAuthUrlReady { url });
                let code = crate::oauth::wait_for_callback(
                    listener,
                    &state,
                    std::time::Duration::from_secs(300),
                )
                .await?;
                let oauth_tokens = crate::oauth::exchange_forgejo_code(
                    http,
                    &host,
                    &client_id,
                    &code,
                    &redirect_uri,
                    &verifier,
                )
                .await?;
                let user = adapter
                    .verify(http, &host, &oauth_tokens.access_token)
                    .await?;
                let mut account = Account::from_remote(kind, host, user);
                account.oauth_client_id = Some(client_id.clone());
                account.oauth_expires_at = oauth_tokens
                    .expires_in
                    .map(|seconds| chrono::Utc::now() + chrono::Duration::seconds(seconds as i64));
                store_token(tokens, &account.id, &oauth_tokens.access_token).await?;
                if let Some(refresh) = &oauth_tokens.refresh_token {
                    store_token(tokens, &oauth_refresh_key(&account.id), refresh).await?;
                }
                Ok::<_, ForgeError>(account)
            }
            .await;
            Event::AccountVerified(result.map_err(|e| e.to_string()))
        }
        Command::RefreshOAuthToken { account } => {
            let result = async {
                let client_id = account
                    .oauth_client_id
                    .clone()
                    .ok_or_else(|| ForgeError::OAuth("missing OAuth client ID".into()))?;
                let tokens_store = tokens.clone();
                let refresh_key = oauth_refresh_key(&account.id);
                let refresh_token =
                    tokio::task::spawn_blocking(move || tokens_store.get(&refresh_key))
                        .await
                        .map_err(|err| ForgeError::OAuth(format!("token lookup failed: {err}")))?
                        .ok_or_else(|| ForgeError::OAuth("refresh token is not stored".into()))?;
                let refreshed = crate::oauth::refresh_forgejo_token(
                    http,
                    &account.host,
                    &client_id,
                    &refresh_token,
                )
                .await?;
                store_token(tokens, &account.id, &refreshed.access_token).await?;
                if let Some(refresh) = &refreshed.refresh_token {
                    store_token(tokens, &oauth_refresh_key(&account.id), refresh).await?;
                }
                Ok::<_, ForgeError>(
                    refreshed.expires_in.map(|seconds| {
                        chrono::Utc::now() + chrono::Duration::seconds(seconds as i64)
                    }),
                )
            }
            .await;
            match result {
                Ok(expires_at) => Event::OAuthTokenRefreshed {
                    account_id: account.id,
                    expires_at,
                    result: Ok(()),
                },
                Err(err) => Event::OAuthTokenRefreshed {
                    account_id: account.id,
                    expires_at: None,
                    result: Err(err.to_string()),
                },
            }
        }
        Command::VerifyAccount { forge, host, token } => {
            let result = async {
                let adapter = registry.adapter_for(&forge)?;
                let user = adapter.verify(http, &host, &token).await?;
                let account = Account::from_remote(forge, host, user);
                store_token(tokens, &account.id, &token).await?;
                Ok::<_, ForgeError>(account)
            }
            .await;
            Event::AccountVerified(result.map_err(|e| e.to_string()))
        }
        Command::RecheckAccount { account } => {
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                let user = adapter.verify(http, &account.host, &token).await?;
                let mut updated = account.clone();
                updated.username = user.username;
                updated.display_name = user.display_name;
                updated.avatar_url = user.avatar_url;
                updated.token_scopes = user.token_scopes;
                Ok::<_, ForgeError>(updated)
            }
            .await;
            Event::AccountRechecked {
                account_id: account.id,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::LoadWorkspace { account } => {
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                let repos = adapter.list_repos(http, &account, &token).await?;
                let mut warnings = Vec::new();
                let notifications = if adapter.capabilities().notifications {
                    match adapter.list_notifications(http, &account, &token).await {
                        Ok(notifications) => notifications,
                        Err(err) => {
                            warnings.push(notification_warning(&account.forge, &err.to_string()));
                            Vec::new()
                        }
                    }
                } else {
                    Vec::new()
                };
                Ok::<_, ForgeError>(Workspace {
                    repos,
                    notifications,
                    warnings,
                })
            }
            .await;
            if let Ok(workspace) = &result
                && let Ok(json) = serde_json::to_string(workspace)
            {
                let account_id = account.id.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    let _ = crate::storage::save_workspace_cache_json(&account_id, &json);
                })
                .await;
            }
            Event::WorkspaceLoaded {
                account_id: account.id,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::LoadCachedWorkspace { account_id } => {
            let id = account_id.clone();
            let workspace =
                tokio::task::spawn_blocking(move || crate::storage::load_workspace_cache(&id))
                    .await
                    .unwrap_or(None);
            Event::WorkspaceCacheLoaded {
                account_id,
                workspace,
            }
        }
        Command::LoadIssuesPage {
            account,
            repo,
            page,
        } => {
            let key = repo_items_key(&account.id, &repo);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .list_issues_page(
                        http,
                        &account,
                        &token,
                        &repo,
                        page,
                        crate::model::ITEMS_PAGE_SIZE as u32,
                    )
                    .await
            }
            .await;
            Event::IssuesPageLoaded {
                key,
                page,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::LoadPullRequestsPage {
            account,
            repo,
            page,
        } => {
            let key = repo_items_key(&account.id, &repo);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .list_pull_requests_page(
                        http,
                        &account,
                        &token,
                        &repo,
                        page,
                        crate::model::ITEMS_PAGE_SIZE as u32,
                    )
                    .await
            }
            .await;
            Event::PullRequestsPageLoaded {
                key,
                page,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::LoadIssues { account, repo } => {
            let key = repo_items_key(&account.id, &repo);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter.list_issues(http, &account, &token, &repo).await
            }
            .await;
            Event::IssuesLoaded {
                key,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::LoadPullRequests { account, repo } => {
            let key = repo_items_key(&account.id, &repo);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .list_pull_requests(http, &account, &token, &repo)
                    .await
            }
            .await;
            Event::PullRequestsLoaded {
                key,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::LoadComments {
            account,
            repo,
            number,
        } => {
            let key = comments_key(&account.id, &repo, number);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .list_comments(http, &account, &token, &repo, number)
                    .await
            }
            .await;
            Event::CommentsLoaded {
                key,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::CreateComment {
            account,
            repo,
            number,
            body,
        } => {
            let key = comments_key(&account.id, &repo, number);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .create_comment(http, &account, &token, &repo, number, &body)
                    .await
            }
            .await;
            Event::CommentCreated {
                key,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::DeleteComment {
            account,
            repo,
            number,
            comment_id,
        } => {
            let key = comments_key(&account.id, &repo, number);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .delete_comment(http, &account, &token, &repo, number, &comment_id)
                    .await
            }
            .await;
            Event::CommentDeleted {
                key,
                comment_id,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::EditComment {
            account,
            repo,
            number,
            comment_id,
            body,
        } => {
            let key = comments_key(&account.id, &repo, number);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .update_comment(http, &account, &token, &repo, number, &comment_id, &body)
                    .await
            }
            .await;
            Event::CommentUpdated {
                key,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::LoadCommentReactions {
            account,
            repo,
            number,
            comment_id,
        } => {
            let key = comments_key(&account.id, &repo, number);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .comment_reactions(http, &account, &token, &repo, number, &comment_id)
                    .await
            }
            .await;
            Event::CommentReactionsLoaded {
                key,
                comment_id,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::ToggleCommentReaction {
            account,
            repo,
            number,
            comment_id,
            content,
            active,
        } => {
            let key = comments_key(&account.id, &repo, number);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .toggle_comment_reaction(
                        http,
                        &account,
                        &token,
                        &repo,
                        number,
                        &comment_id,
                        &content,
                        active,
                    )
                    .await
            }
            .await;
            Event::CommentReactionToggled {
                key,
                comment_id,
                content,
                active,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::LoadPullReviewers {
            account,
            repo,
            number,
        } => {
            let key = comments_key(&account.id, &repo, number);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .pull_request_reviewers(http, &account, &token, &repo, number)
                    .await
            }
            .await;
            Event::PullReviewersLoaded {
                key,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::UpdatePullReviewers {
            account,
            repo,
            number,
            add,
            remove,
        } => {
            let key = comments_key(&account.id, &repo, number);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .update_pull_request_reviewers(
                        http, &account, &token, &repo, number, &add, &remove,
                    )
                    .await
            }
            .await;
            Event::PullReviewersUpdated {
                key,
                add,
                remove,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::SetPullDraft {
            account,
            repo,
            number,
            draft,
        } => {
            let key = repo_items_key(&account.id, &repo);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .set_pull_request_draft(http, &account, &token, &repo, number, draft)
                    .await
            }
            .await;
            Event::PullRequestUpdated {
                key,
                number,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::UpdateIssue {
            account,
            repo,
            number,
            update,
        } => {
            let key = repo_items_key(&account.id, &repo);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .update_issue(http, &account, &token, &repo, number, &update)
                    .await
            }
            .await;
            Event::IssueUpdated {
                key,
                number,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::UpdatePullRequest {
            account,
            repo,
            number,
            update,
        } => {
            let key = repo_items_key(&account.id, &repo);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .update_pull_request(http, &account, &token, &repo, number, &update)
                    .await
            }
            .await;
            Event::PullRequestUpdated {
                key,
                number,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::LoadLabels { account, repo } => {
            let key = repo_items_key(&account.id, &repo);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter.list_labels(http, &account, &token, &repo).await
            }
            .await;
            Event::LabelsLoaded {
                key,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::SetLabels {
            account,
            repo,
            number,
            labels,
            is_pull,
        } => {
            let key = repo_items_key(&account.id, &repo);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .set_labels(http, &account, &token, &repo, number, &labels)
                    .await
            }
            .await;
            Event::LabelsUpdated {
                key,
                number,
                labels,
                is_pull,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::MergePullRequest {
            account,
            repo,
            number,
            method,
        } => {
            let key = repo_items_key(&account.id, &repo);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .merge_pull_request(http, &account, &token, &repo, number, method)
                    .await
            }
            .await;
            Event::PullRequestMerged {
                key,
                number,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::LoadAssignees { account, repo } => {
            let key = repo_items_key(&account.id, &repo);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter.list_assignees(http, &account, &token, &repo).await
            }
            .await;
            Event::AssigneesLoaded {
                key,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::LoadMilestones { account, repo } => {
            let key = repo_items_key(&account.id, &repo);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter.list_milestones(http, &account, &token, &repo).await
            }
            .await;
            Event::MilestonesLoaded {
                key,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::SetAssignees {
            account,
            repo,
            number,
            assignees,
            is_pull,
        } => {
            let key = repo_items_key(&account.id, &repo);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .set_assignees(http, &account, &token, &repo, number, &assignees)
                    .await
            }
            .await;
            Event::AssigneesUpdated {
                key,
                number,
                assignees,
                is_pull,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::SetMilestone {
            account,
            repo,
            number,
            milestone,
            is_pull,
        } => {
            let key = repo_items_key(&account.id, &repo);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .set_milestone(http, &account, &token, &repo, number, milestone.as_ref())
                    .await
            }
            .await;
            Event::MilestoneUpdated {
                key,
                number,
                milestone,
                is_pull,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::LoadReviews {
            account,
            repo,
            number,
        } => {
            let key = comments_key(&account.id, &repo, number);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .list_reviews(http, &account, &token, &repo, number)
                    .await
            }
            .await;
            Event::ReviewsLoaded {
                key,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::SubmitReview {
            account,
            repo,
            number,
            event,
            body,
            comments,
        } => {
            let key = comments_key(&account.id, &repo, number);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .submit_review(
                        http, &account, &token, &repo, number, event, &body, &comments,
                    )
                    .await
            }
            .await;
            Event::ReviewSubmitted {
                key,
                number,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::CreateIssue {
            account,
            repo,
            title,
            body,
        } => {
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .create_issue(http, &account, &token, &repo, &title, &body)
                    .await
            }
            .await;
            Event::IssueCreated(result.map_err(|e| e.to_string()))
        }
        Command::CreatePullRequest {
            account,
            repo,
            title,
            body,
            head,
            base,
            draft,
            local,
        } => {
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                let head = if let Some(local) = local {
                    let expected = (!head.trim().is_empty()).then_some(head.as_str());
                    let pushed = crate::git::push_branch(&local.path, &local.remote, expected)
                        .await
                        .map_err(|e| ForgeError::Unsupported(e.to_string()))?;
                    if head.trim().is_empty() { pushed } else { head }
                } else {
                    head
                };
                adapter
                    .create_pull_request(
                        http, &account, &token, &repo, &title, &body, &head, &base, draft,
                    )
                    .await
            }
            .await;
            Event::PullRequestCreated(result.map_err(|e| e.to_string()))
        }
        Command::ProbeLocalRepo { path } => {
            Event::LocalRepoProbed(crate::git::probe(&path).await.map_err(|e| e.to_string()))
        }
        Command::LoadOwnerProfile { account, username } => {
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .owner_profile(http, &account, &token, &username)
                    .await
            }
            .await;
            Event::OwnerProfileLoaded {
                account_id: account.id,
                username,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::LoadUserOverview { account, username } => {
            let key = user_key(&account.id, &username);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .user_overview(http, &account, &token, &username)
                    .await
            }
            .await;
            Event::UserLoaded {
                key,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::LoadRepoOverview {
            account,
            repo,
            branch,
            path,
        } => {
            let key = repo_items_key(&account.id, &repo);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .repo_overview(http, &account, &token, &repo, &branch, &path)
                    .await
            }
            .await;
            Event::RepoOverviewLoaded {
                key,
                branch,
                path,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::PauseDownload { id } => {
            let sender = download_cancels.lock().unwrap().get(&id).cloned();
            if let Some(sender) = sender {
                let _ = sender.send(1);
            }
            Event::Noop
        }
        Command::CancelDownload { id, partial_path } => {
            let sender = download_cancels.lock().unwrap().get(&id).cloned();
            if let Some(sender) = sender {
                let _ = sender.send(2);
            }
            if let Some(path) = partial_path {
                let _ = tokio::fs::remove_file(path).await;
            }
            Event::DownloadCancelled { id }
        }
        Command::DownloadReleaseAsset {
            id,
            account,
            url,
            filename,
            resume_from,
            partial_path,
            expected_digest,
            speed_limit_bps,
        } => {
            let outcome = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                let mut response = adapter
                    .download_release_asset(
                        download_http,
                        &account,
                        &token,
                        &url,
                        (resume_from > 0).then_some(resume_from),
                    )
                    .await?;
                let safe_name = safe_filename(&filename);
                let dir = dirs::download_dir()
                    .or_else(|| dirs::home_dir().map(|home| home.join("Downloads")))
                    .unwrap_or_else(|| std::path::PathBuf::from("."));
                tokio::fs::create_dir_all(&dir).await.map_err(|err| {
                    ForgeError::Unsupported(format!("could not create download directory: {err}"))
                })?;
                let part_path = match partial_path.as_deref().filter(|path| !path.is_empty()) {
                    Some(path) => std::path::PathBuf::from(path),
                    None => {
                        let final_guess = unique_download_path(&dir, &safe_name);
                        let mut part = final_guess.into_os_string();
                        part.push(".part");
                        std::path::PathBuf::from(part)
                    }
                };
                let resumed =
                    resume_from > 0 && response.status() == reqwest::StatusCode::PARTIAL_CONTENT;
                let total = if resumed {
                    content_range_total(response.headers())
                        .or_else(|| response.content_length().map(|len| resume_from + len))
                } else {
                    response.content_length()
                };
                let mut downloaded = if resumed { resume_from } else { 0 };
                let check_digest = expected_digest
                    .as_deref()
                    .map(str::trim)
                    .filter(|digest| !digest.is_empty());
                let mut hasher = check_digest.map(|_| sha2::Sha256::new());
                if resumed && let Some(hasher) = hasher.as_mut() {
                    let mut existing = tokio::fs::File::open(&part_path).await.map_err(|err| {
                        ForgeError::Unsupported(format!("could not hash partial download: {err}"))
                    })?;
                    let mut buffer = vec![0u8; 64 * 1024];
                    use tokio::io::AsyncReadExt as _;
                    loop {
                        let read = existing.read(&mut buffer).await.map_err(|err| {
                            ForgeError::Unsupported(format!(
                                "could not hash partial download: {err}"
                            ))
                        })?;
                        if read == 0 {
                            break;
                        }
                        hasher.update(&buffer[..read]);
                    }
                }
                let mut file = if resumed {
                    tokio::fs::OpenOptions::new()
                        .append(true)
                        .open(&part_path)
                        .await
                        .map_err(|err| {
                            ForgeError::Unsupported(format!(
                                "could not resume partial download: {err}"
                            ))
                        })?
                } else {
                    tokio::fs::File::create(&part_path).await.map_err(|err| {
                        ForgeError::Unsupported(format!("could not create {safe_name}: {err}"))
                    })?
                };
                let mut last_report = Instant::now();
                let throttle_start = Instant::now();
                let session_start_bytes = downloaded;
                let mut paused = false;
                let mut cancelled = false;
                let _ = events.send(Event::ReleaseAssetProgress {
                    id,
                    downloaded,
                    total,
                });
                loop {
                    let chunk = if let Some(rx) = cancel_rx.as_mut() {
                        tokio::select! {
                            changed = rx.changed() => {
                                match changed {
                                    Ok(()) => {
                                        let signal = *rx.borrow();
                                        if signal == 2 {
                                            cancelled = true;
                                        } else {
                                            paused = true;
                                        }
                                        break;
                                    }
                                    Err(_) => response.chunk().await,
                                }
                            }
                            chunk = response.chunk() => chunk,
                        }
                    } else {
                        response.chunk().await
                    };
                    match chunk {
                        Ok(Some(chunk)) => {
                            if let Err(err) = file.write_all(&chunk).await {
                                drop(file);
                                let _ = tokio::fs::remove_file(&part_path).await;
                                return Err(ForgeError::Unsupported(format!(
                                    "could not write download: {err}"
                                )));
                            }
                            if let Some(hasher) = hasher.as_mut() {
                                hasher.update(&chunk);
                            }
                            downloaded += chunk.len() as u64;
                            if last_report.elapsed() >= Duration::from_millis(120) {
                                let _ = events.send(Event::ReleaseAssetProgress {
                                    id,
                                    downloaded,
                                    total,
                                });
                                last_report = Instant::now();
                            }
                            if speed_limit_bps > 0 {
                                let session_bytes = downloaded.saturating_sub(session_start_bytes);
                                let expected = Duration::from_secs_f64(
                                    session_bytes as f64 / speed_limit_bps as f64,
                                );
                                let elapsed = throttle_start.elapsed();
                                if expected > elapsed {
                                    let wait = expected - elapsed;
                                    let mut signal = None;
                                    if let Some(rx) = cancel_rx.as_mut() {
                                        tokio::select! {
                                            changed = rx.changed() => {
                                                if changed.is_ok() {
                                                    signal = Some(*rx.borrow());
                                                }
                                            }
                                            _ = tokio::time::sleep(wait) => {}
                                        }
                                    } else {
                                        tokio::time::sleep(wait).await;
                                    }
                                    if let Some(signal) = signal {
                                        if signal == 2 {
                                            cancelled = true;
                                        } else {
                                            paused = true;
                                        }
                                        break;
                                    }
                                }
                            }
                        }
                        Err(err) => {
                            drop(file);
                            let _ = tokio::fs::remove_file(&part_path).await;
                            return Err(ForgeError::Unsupported(format!(
                                "download interrupted: {err}"
                            )));
                        }
                        Ok(None) => break,
                    }
                }
                if cancelled {
                    drop(file);
                    let _ = tokio::fs::remove_file(&part_path).await;
                    return Ok(DownloadTaskOutcome::Cancelled);
                }
                if paused {
                    file.flush().await.map_err(|err| {
                        ForgeError::Unsupported(format!("could not pause download: {err}"))
                    })?;
                    drop(file);
                    return Ok(DownloadTaskOutcome::Paused {
                        path: part_path.display().to_string(),
                        downloaded,
                        total,
                    });
                }
                file.flush().await.map_err(|err| {
                    ForgeError::Unsupported(format!("could not finish download: {err}"))
                })?;
                drop(file);
                if let (Some(hasher), Some(expected)) = (hasher, check_digest) {
                    let actual = format!("sha256:{:x}", hasher.finalize());
                    let expected_normalized = expected.to_ascii_lowercase();
                    let matches = expected_normalized == actual
                        || expected_normalized
                            .strip_prefix("sha256:")
                            .is_some_and(|hex| actual.strip_prefix("sha256:") == Some(hex));
                    if !matches {
                        let _ = tokio::fs::remove_file(&part_path).await;
                        return Err(ForgeError::Unsupported(format!(
                            "SHA-256 mismatch: expected {expected}, got {actual}"
                        )));
                    }
                }
                let final_path = unique_download_path(&dir, &safe_name);
                tokio::fs::rename(&part_path, &final_path)
                    .await
                    .map_err(|err| {
                        ForgeError::Unsupported(format!("could not finalize download: {err}"))
                    })?;
                let _ = events.send(Event::ReleaseAssetProgress {
                    id,
                    downloaded,
                    total,
                });
                Ok::<_, ForgeError>(DownloadTaskOutcome::Done(final_path.display().to_string()))
            }
            .await;
            match outcome {
                Ok(DownloadTaskOutcome::Done(path)) => Event::ReleaseAssetDownloaded {
                    id,
                    filename,
                    result: Ok(path),
                },
                Ok(DownloadTaskOutcome::Paused {
                    path,
                    downloaded,
                    total,
                }) => Event::DownloadPaused {
                    id,
                    path,
                    downloaded,
                    total,
                },
                Ok(DownloadTaskOutcome::Cancelled) => Event::DownloadCancelled { id },
                Err(err) => Event::ReleaseAssetDownloaded {
                    id,
                    filename,
                    result: Err(err.to_string()),
                },
            }
        }
        Command::LoadLatestCommit {
            account,
            repo,
            branch,
        } => {
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .repo_commits(http, &account, &token, &repo, &branch, 1, 1)
                    .await
                    .map(|commits| commits.into_iter().next())
            }
            .await;
            Event::LatestCommitLoaded {
                account_id: account.id,
                repo,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::LoadReleases { account, repo } => {
            let key = repo_items_key(&account.id, &repo);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter.repo_releases(http, &account, &token, &repo).await
            }
            .await;
            Event::ReleasesLoaded {
                key,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::LoadTags { account, repo } => {
            let key = repo_items_key(&account.id, &repo);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter.repo_tags(http, &account, &token, &repo).await
            }
            .await;
            Event::TagsLoaded {
                key,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::LoadCommitChecks { account, repo, sha } => {
            let key = commit_checks_key(&account.id, &repo, &sha);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .commit_checks(http, &account, &token, &repo, &sha)
                    .await
            }
            .await;
            Event::CommitChecksLoaded {
                key,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::LoadRepoEntryCommits {
            account,
            repo,
            branch,
            path,
            paths,
        } => {
            let key = repo_items_key(&account.id, &repo);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .repo_entry_commits(http, &account, &token, &repo, &branch, &paths)
                    .await
            }
            .await;
            Event::RepoEntryCommitsLoaded {
                key,
                branch,
                path,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::LoadRepoDetails { account, repo } => {
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter.repo_details(http, &account, &token, &repo).await
            }
            .await;
            Event::RepoDetailsLoaded {
                account_id: account.id,
                repo,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::LoadRepoFile {
            account,
            repo,
            branch,
            path,
        } => {
            let key = repo_items_key(&account.id, &repo);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .repo_file(http, &account, &token, &repo, &branch, &path)
                    .await
            }
            .await;
            Event::RepoFileLoaded {
                key,
                branch,
                path,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::LoadCommitDetail { account, repo, sha } => {
            let key = repo_items_key(&account.id, &repo);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .repo_commit(http, &account, &token, &repo, &sha)
                    .await
            }
            .await;
            Event::CommitDetailLoaded {
                key,
                sha,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::LoadCommits {
            account,
            repo,
            branch,
            page,
        } => {
            let key = repo_items_key(&account.id, &repo);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .repo_commits(
                        http,
                        &account,
                        &token,
                        &repo,
                        &branch,
                        page,
                        crate::model::COMMITS_PER_PAGE,
                    )
                    .await
            }
            .await;
            Event::CommitsLoaded {
                key,
                branch,
                page,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::LoadRepoCommitCount {
            account,
            repo,
            branch,
        } => {
            let key = repo_items_key(&account.id, &repo);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .repo_commit_count(http, &account, &token, &repo, &branch)
                    .await
            }
            .await;
            Event::RepoCommitCountLoaded {
                key,
                branch,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::LoadRepoLanguages { account, repo } => {
            let key = repo_items_key(&account.id, &repo);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter.repo_languages(http, &account, &token, &repo).await
            }
            .await;
            Event::RepoLanguagesLoaded {
                key,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::LoadAvatar { url, account } => {
            let result = async {
                let response = if let Some(account) = account.as_ref() {
                    let token = token_for(tokens, &account.id).await?;
                    let adapter = registry.adapter_for(&account.forge)?;
                    send_with_retry(|| {
                        crate::forge::with_auth(http.get(url.clone()), &token, adapter.as_ref())
                    })
                    .await?
                } else {
                    send_with_retry(|| http.get(url.clone())).await?
                };
                let bytes = response.bytes().await?;
                if bytes.len() > 4 * 1024 * 1024 {
                    return Err(ForgeError::Unsupported(
                        "avatar image is larger than 4 MB".into(),
                    ));
                }
                let bytes = bytes.to_vec();
                let decoded =
                    tokio::task::spawn_blocking(move || crate::imaging::decode_image(&bytes))
                        .await
                        .map_err(|err| {
                            ForgeError::Unsupported(format!("image decode failed: {err}"))
                        })?;
                decoded
                    .ok_or_else(|| ForgeError::Unsupported("unsupported or oversized image".into()))
            }
            .await;
            Event::AvatarLoaded {
                url,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::MarkNotificationRead {
            account,
            notification_id,
        } => {
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .mark_notification_read(http, &account, &token, &notification_id)
                    .await
            }
            .await;
            Event::NotificationMarked {
                account_id: account.id,
                notification_id,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::MarkAllNotificationsRead { account } => {
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .mark_all_notifications_read(http, &account, &token)
                    .await
            }
            .await;
            Event::AllNotificationsMarked {
                account_id: account.id,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::LoadRepoFileRaw {
            account,
            repo,
            branch,
            path,
        } => {
            let key = repo_items_key(&account.id, &repo);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                let bytes = adapter
                    .repo_file_raw(http, &account, &token, &repo, &branch, &path)
                    .await?;
                let decoded =
                    tokio::task::spawn_blocking(move || crate::imaging::decode_image(&bytes))
                        .await
                        .map_err(|err| {
                            ForgeError::Unsupported(format!("image decode failed: {err}"))
                        })?;
                decoded
                    .ok_or_else(|| ForgeError::Unsupported("unsupported or oversized image".into()))
            }
            .await;
            Event::RepoFileRawLoaded {
                key,
                branch,
                path,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::LoadFileHistory {
            account,
            repo,
            branch,
            path,
        } => {
            let key = repo_items_key(&account.id, &repo);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .repo_file_history(http, &account, &token, &repo, &branch, &path, 12)
                    .await
            }
            .await;
            Event::FileHistoryLoaded {
                key,
                path,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::LoadPullCommits {
            account,
            repo,
            number,
        } => {
            let key = comments_key(&account.id, &repo, number);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .pull_request_commits(http, &account, &token, &repo, number)
                    .await
            }
            .await;
            Event::PullCommitsLoaded {
                key,
                number,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::LoadPullFiles {
            account,
            repo,
            number,
        } => {
            let key = comments_key(&account.id, &repo, number);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .pull_request_files(http, &account, &token, &repo, number)
                    .await
            }
            .await;
            Event::PullFilesLoaded {
                key,
                number,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::LoadTimeline {
            account,
            repo,
            number,
        } => {
            let key = comments_key(&account.id, &repo, number);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .issue_timeline(http, &account, &token, &repo, number)
                    .await
            }
            .await;
            Event::TimelineLoaded {
                key,
                number,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::LoadDownloads => {
            let items = tokio::task::spawn_blocking(crate::storage::load_download_queue)
                .await
                .unwrap_or_default();
            Event::DownloadsLoaded { items }
        }
        Command::SaveDownloads { json } => {
            let _ = tokio::task::spawn_blocking(move || {
                let _ = crate::storage::save_download_queue_json(&json);
            })
            .await;
            Event::Noop
        }
        Command::LocalGitStatus { path } => {
            let result = crate::git::changed_files(&path).await;
            Event::LocalGitStatusLoaded {
                result: result.map_err(|err| err.to_string()),
            }
        }
        Command::LocalGitBranches { path } => {
            let result = crate::git::branches(&path).await;
            Event::LocalGitBranchesLoaded {
                path,
                result: result.map_err(|err| err.to_string()),
            }
        }
        Command::LocalGitLog { path, limit } => {
            let result = crate::git::log(&path, limit.clamp(1, 500)).await;
            Event::LocalGitLogLoaded {
                path,
                result: result.map_err(|err| err.to_string()),
            }
        }
        Command::LocalGitDeleteBranch { path, branch } => {
            let result = crate::git::delete_branch(&path, &branch).await;
            let info = if result.is_ok() {
                crate::git::probe(&path).await.ok()
            } else {
                None
            };
            Event::LocalGitDone {
                result: result.map_err(|err| err.to_string()),
                info,
            }
        }
        Command::LocalGitCommitPush {
            path,
            message,
            remote,
        } => {
            let result = crate::git::commit_and_push(&path, &message, &remote).await;
            let info = if result.is_ok() {
                crate::git::probe(&path).await.ok()
            } else {
                None
            };
            Event::LocalGitDone {
                result: result.map_err(|err| err.to_string()),
                info,
            }
        }
        Command::LocalGitDiscardAll { path } => {
            let result = crate::git::discard_all(&path).await;
            let info = if result.is_ok() {
                crate::git::probe(&path).await.ok()
            } else {
                None
            };
            Event::LocalGitDone {
                result: result.map_err(|err| err.to_string()),
                info,
            }
        }
        Command::LocalGitMerge { path, branch } => {
            let result = crate::git::merge_branch(&path, &branch).await;
            let info = crate::git::probe(&path).await.ok();
            Event::LocalGitDone {
                result: result.map_err(|err| err.to_string()),
                info,
            }
        }
        Command::LocalGitRebase { path, branch } => {
            let result = crate::git::rebase_branch(&path, &branch).await;
            let info = crate::git::probe(&path).await.ok();
            Event::LocalGitDone {
                result: result.map_err(|err| err.to_string()),
                info,
            }
        }
        Command::LocalGitMergeAbort { path } => {
            let result = crate::git::merge_abort(&path).await;
            let info = crate::git::probe(&path).await.ok();
            Event::LocalGitDone {
                result: result.map_err(|err| err.to_string()),
                info,
            }
        }
        Command::LocalGitRebaseAbort { path } => {
            let result = crate::git::rebase_abort(&path).await;
            let info = crate::git::probe(&path).await.ok();
            Event::LocalGitDone {
                result: result.map_err(|err| err.to_string()),
                info,
            }
        }
        Command::LocalGitRebaseContinue { path } => {
            let result = crate::git::rebase_continue(&path).await;
            let info = crate::git::probe(&path).await.ok();
            Event::LocalGitDone {
                result: result.map_err(|err| err.to_string()),
                info,
            }
        }
        Command::LocalGitMergeContinue { path } => {
            let result = crate::git::merge_continue(&path).await;
            let info = crate::git::probe(&path).await.ok();
            Event::LocalGitDone {
                result: result.map_err(|err| err.to_string()),
                info,
            }
        }
        Command::LocalGitStageHunk {
            path,
            file,
            hunk_index,
        } => {
            let result = crate::git::stage_hunk(&path, &file, hunk_index).await;
            let info = if result.is_ok() {
                crate::git::probe(&path).await.ok()
            } else {
                None
            };
            Event::LocalGitDone {
                result: result.map_err(|err| err.to_string()),
                info,
            }
        }
        Command::LocalGitShowCommit { path, sha } => {
            let result = crate::git::show_commit(&path, &sha).await;
            Event::LocalGitCommitDiffLoaded {
                sha,
                result: result.map_err(|err| err.to_string()),
            }
        }
        Command::LocalGitFetch { path } => {
            let result = crate::git::fetch(&path).await;
            let info = if result.is_ok() {
                crate::git::probe(&path).await.ok()
            } else {
                None
            };
            Event::LocalGitDone {
                result: result.map_err(|err| err.to_string()),
                info,
            }
        }
        Command::LocalGitPullMode { path, mode } => {
            let result =
                crate::git::pull_with_mode(&path, crate::git::PullMode::from_key(&mode)).await;
            let info = if result.is_ok() {
                crate::git::probe(&path).await.ok()
            } else {
                None
            };
            Event::LocalGitDone {
                result: result.map_err(|err| err.to_string()),
                info,
            }
        }
        Command::LocalGitDiscard {
            path,
            file,
            untracked,
        } => {
            let result = crate::git::discard(&path, &file, untracked).await;
            let info = if result.is_ok() {
                crate::git::probe(&path).await.ok()
            } else {
                None
            };
            Event::LocalGitDone {
                result: result.map_err(|err| err.to_string()),
                info,
            }
        }
        Command::LocalGitDiff { path, staged } => {
            let result = crate::git::diff(&path, staged).await;
            Event::LocalGitDiffLoaded {
                staged,
                result: result.map_err(|err| err.to_string()),
            }
        }
        Command::LocalGitStage { path, file } => {
            let result = crate::git::stage(&path, file.as_deref()).await;
            let info = if result.is_ok() {
                crate::git::probe(&path).await.ok()
            } else {
                None
            };
            Event::LocalGitDone {
                result: result.map_err(|err| err.to_string()),
                info,
            }
        }
        Command::LocalGitUnstage { path, file } => {
            let result = crate::git::unstage(&path, file.as_deref()).await;
            let info = if result.is_ok() {
                crate::git::probe(&path).await.ok()
            } else {
                None
            };
            Event::LocalGitDone {
                result: result.map_err(|err| err.to_string()),
                info,
            }
        }
        Command::LocalGitCreateBranch { path, branch } => {
            let result = crate::git::create_branch(&path, &branch).await;
            let info = if result.is_ok() {
                crate::git::probe(&path).await.ok()
            } else {
                None
            };
            Event::LocalGitDone {
                result: result.map_err(|err| err.to_string()),
                info,
            }
        }
        Command::LocalGitClone { url, dest } => {
            let result = crate::git::clone(&url, &dest).await;
            let info = if result.is_ok() {
                crate::git::probe(&dest).await.ok()
            } else {
                None
            };
            Event::LocalGitDone {
                result: result.map_err(|err| err.to_string()),
                info,
            }
        }
        Command::LocalGitInspect { path } => {
            let result = crate::git::probe(&path).await;
            match result {
                Ok(info) => Event::LocalGitDone {
                    result: Ok(format!(
                        "On branch {} · {} uncommitted change(s) · remotes: {}",
                        info.branch,
                        info.changed_files,
                        if info.remotes.is_empty() {
                            "none".to_owned()
                        } else {
                            info.remotes.join(", ")
                        }
                    )),
                    info: Some(info),
                },
                Err(err) => Event::LocalGitDone {
                    result: Err(err.to_string()),
                    info: None,
                },
            }
        }
        Command::LocalGitPull { path } => {
            let result = crate::git::pull(&path).await;
            let info = if result.is_ok() {
                crate::git::probe(&path).await.ok()
            } else {
                None
            };
            Event::LocalGitDone {
                result: result.map_err(|err| err.to_string()),
                info,
            }
        }
        Command::LocalGitCheckout { path, branch } => {
            let result = crate::git::checkout(&path, &branch).await;
            let info = if result.is_ok() {
                crate::git::probe(&path).await.ok()
            } else {
                None
            };
            Event::LocalGitDone {
                result: result.map_err(|err| err.to_string()),
                info,
            }
        }
        Command::LocalGitCommit { path, message } => {
            let result = crate::git::commit(&path, &message).await;
            let info = if result.is_ok() {
                crate::git::probe(&path).await.ok()
            } else {
                None
            };
            Event::LocalGitDone {
                result: result.map_err(|err| err.to_string()),
                info,
            }
        }
        Command::LocalGitPush { path, remote } => {
            let result = crate::git::push(&path, &remote).await;
            let info = if result.is_ok() {
                crate::git::probe(&path).await.ok()
            } else {
                None
            };
            Event::LocalGitDone {
                result: result.map_err(|err| err.to_string()),
                info,
            }
        }
        Command::UpdateRepoFile {
            account,
            repo,
            branch,
            path,
            content,
            message,
            sha,
        } => {
            let key = repo_items_key(&account.id, &repo);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .update_repo_file(
                        http,
                        &account,
                        &token,
                        &repo,
                        &branch,
                        &path,
                        &content,
                        &message,
                        sha.as_deref(),
                    )
                    .await
            }
            .await;
            Event::RepoFileUpdated {
                key,
                path,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::GlobalSearch { accounts, query } => {
            let parsed = crate::search_query::parse(&query);
            let text = parsed.text.trim().to_owned();
            let search_users =
                !parsed.is_pull && !parsed.is_issue && parsed.repo.is_none() && !text.is_empty();
            let search_code =
                !parsed.is_pull && !parsed.is_issue && !text.is_empty() && parsed.author.is_none();
            let search_repos = search_code && parsed.repo.is_none();
            let mut hits = Vec::new();
            let mut errors = Vec::new();
            for account in accounts {
                let token = match token_for(tokens, &account.id).await {
                    Ok(token) => token,
                    Err(err) => {
                        errors.push(format!("{}: {err}", account.label()));
                        continue;
                    }
                };
                let adapter = match registry.adapter_for(&account.forge) {
                    Ok(adapter) => adapter,
                    Err(err) => {
                        errors.push(format!("{}: {err}", account.label()));
                        continue;
                    }
                };
                let issue_query = if !text.is_empty() {
                    text.clone()
                } else if let Some(author) = &parsed.author {
                    format!("author:{author}")
                } else {
                    String::new()
                };
                let user_query = if !text.is_empty() {
                    text.clone()
                } else {
                    parsed.author.clone().unwrap_or_default()
                };
                let (issues, repos, users, code) = tokio::join!(
                    async {
                        if let Some(repo) = &parsed.repo {
                            adapter
                                .search_repo_items(http, &account, &token, repo, &text, 20)
                                .await
                        } else if issue_query.is_empty() {
                            Ok(Vec::new())
                        } else {
                            adapter
                                .search_issues(http, &account, &token, &issue_query, 20)
                                .await
                        }
                    },
                    async {
                        if search_repos {
                            adapter
                                .search_repositories(http, &account, &token, &text, 10)
                                .await
                        } else {
                            Ok(Vec::new())
                        }
                    },
                    async {
                        if search_users && !user_query.is_empty() {
                            adapter
                                .search_users(http, &account, &token, &user_query, 10)
                                .await
                        } else {
                            Ok(Vec::new())
                        }
                    },
                    async {
                        if search_code {
                            adapter.search_code(http, &account, &token, &text, 10).await
                        } else {
                            Ok(Vec::new())
                        }
                    },
                );
                match issues {
                    Ok(mut found) => hits.append(&mut found),
                    Err(err) => errors.push(format!("{}: {err}", account.label())),
                }
                match repos {
                    Ok(found) => hits.extend(found.into_iter().map(repo_search_hit)),
                    Err(err) => errors.push(format!("{}: {err}", account.label())),
                }
                match users {
                    Ok(mut found) => hits.append(&mut found),
                    Err(err) => errors.push(format!("{}: {err}", account.label())),
                }
                match code {
                    Ok(mut found) => hits.append(&mut found),
                    Err(err) => errors.push(format!("{}: {err}", account.label())),
                }
            }
            Event::GlobalSearchLoaded {
                query,
                hits,
                errors,
            }
        }
        Command::LoadPullChecks {
            account,
            repo,
            number,
        } => {
            let key = comments_key(&account.id, &repo, number);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .pull_request_checks(http, &account, &token, &repo, number)
                    .await
            }
            .await;
            Event::PullChecksLoaded {
                key,
                number,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::LoadReviewThreads {
            account,
            repo,
            number,
        } => {
            let key = comments_key(&account.id, &repo, number);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .pull_request_review_threads(http, &account, &token, &repo, number)
                    .await
            }
            .await;
            Event::ReviewThreadsLoaded {
                key,
                number,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::ResolveReviewThread {
            account,
            repo,
            number,
            thread_id,
            resolved,
        } => {
            let key = comments_key(&account.id, &repo, number);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .resolve_review_thread(
                        http, &account, &token, &repo, number, &thread_id, resolved,
                    )
                    .await
            }
            .await;
            Event::ReviewThreadResolved {
                key,
                number,
                thread_id,
                resolved,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::ReplyReviewThread {
            account,
            repo,
            number,
            thread_id,
            body,
        } => {
            let key = comments_key(&account.id, &repo, number);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .reply_review_thread(http, &account, &token, &repo, number, &thread_id, &body)
                    .await
            }
            .await;
            Event::ReviewThreadReplied {
                key,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::EditReviewComment {
            account,
            repo,
            number,
            comment_id,
            body,
        } => {
            let key = comments_key(&account.id, &repo, number);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .edit_review_comment(http, &account, &token, &repo, number, &comment_id, &body)
                    .await
            }
            .await;
            Event::ReviewCommentEdited {
                key,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::LoadReactions {
            account,
            repo,
            number,
        } => {
            let key = comments_key(&account.id, &repo, number);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .issue_reactions(http, &account, &token, &repo, number)
                    .await
            }
            .await;
            Event::ReactionsLoaded {
                key,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::ToggleReaction {
            account,
            repo,
            number,
            content,
            active,
        } => {
            let key = comments_key(&account.id, &repo, number);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .toggle_reaction(http, &account, &token, &repo, number, &content, active)
                    .await
            }
            .await;
            Event::ReactionToggled {
                key,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::LoadSubscription {
            account,
            repo,
            number,
        } => {
            let key = comments_key(&account.id, &repo, number);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .issue_subscription(http, &account, &token, &repo, number)
                    .await
            }
            .await;
            Event::SubscriptionLoaded {
                key,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::SetSubscription {
            account,
            repo,
            number,
            subscribed,
        } => {
            let key = comments_key(&account.id, &repo, number);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .set_issue_subscription(http, &account, &token, &repo, number, subscribed)
                    .await
            }
            .await;
            Event::SubscriptionUpdated {
                key,
                subscribed,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::LoadCheckLogs {
            account,
            repo,
            number,
        } => {
            let key = comments_key(&account.id, &repo, number);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .pull_request_check_logs(http, &account, &token, &repo, number)
                    .await
            }
            .await;
            Event::CheckLogsLoaded {
                key,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::LoadPullJobs {
            account,
            repo,
            number,
        } => {
            let key = comments_key(&account.id, &repo, number);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .pull_request_jobs(http, &account, &token, &repo, number)
                    .await
            }
            .await;
            Event::PullJobsLoaded {
                key,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::RerunChecks {
            account,
            repo,
            number,
        } => {
            let key = comments_key(&account.id, &repo, number);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .rerun_failed_checks(http, &account, &token, &repo, number)
                    .await
            }
            .await;
            Event::CiActionDone {
                key,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::CancelChecks {
            account,
            repo,
            number,
        } => {
            let key = comments_key(&account.id, &repo, number);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .cancel_checks(http, &account, &token, &repo, number)
                    .await
            }
            .await;
            Event::CiActionDone {
                key,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::LoadRepoFlags { account, repo } => {
            let key = repo_items_key(&account.id, &repo);
            let result = async {
                let token = token_for(tokens, &account.id)
                    .await
                    .map_err(|e| e.to_string())?;
                let adapter = registry
                    .adapter_for(&account.forge)
                    .map_err(|e| e.to_string())?;
                let (starred, watched) = tokio::join!(
                    adapter.is_repo_starred(http, &account, &token, &repo),
                    adapter.is_repo_watched(http, &account, &token, &repo)
                );
                Ok::<_, String>(RepoFlags {
                    starred: starred.unwrap_or(false),
                    watched: watched.unwrap_or(false),
                })
            }
            .await;
            Event::RepoFlagsLoaded { key, result }
        }
        Command::SetRepoStarred {
            account,
            repo,
            starred,
        } => {
            let key = repo_items_key(&account.id, &repo);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .set_repo_starred(http, &account, &token, &repo, starred)
                    .await
            }
            .await;
            Event::RepoStarred {
                key,
                starred,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::SetRepoWatched {
            account,
            repo,
            watched,
        } => {
            let key = repo_items_key(&account.id, &repo);
            let result = async {
                let token = token_for(tokens, &account.id).await?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .set_repo_watched(http, &account, &token, &repo, watched)
                    .await
            }
            .await;
            Event::RepoWatched {
                key,
                watched,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::ForkRepo { account, repo } => {
            let result = async {
                let token = token_for(tokens, &account.id)
                    .await
                    .map_err(|e| e.to_string())?;
                let adapter = registry
                    .adapter_for(&account.forge)
                    .map_err(|e| e.to_string())?;
                adapter
                    .fork_repo(http, &account, &token, &repo)
                    .await
                    .map_err(|e| e.to_string())
            }
            .await;
            Event::RepoForked {
                account_id: account.id,
                repo,
                result,
            }
        }
        Command::CreateRepo { account, request } => {
            let result = async {
                let token = token_for(tokens, &account.id)
                    .await
                    .map_err(|e| e.to_string())?;
                let adapter = registry
                    .adapter_for(&account.forge)
                    .map_err(|e| e.to_string())?;
                adapter
                    .create_repo(http, &account, &token, &request)
                    .await
                    .map_err(|e| e.to_string())
            }
            .await;
            Event::RepoCreated {
                account_id: account.id,
                result,
            }
        }
        Command::LoadRepoOwners { account } => {
            let result = async {
                let token = token_for(tokens, &account.id)
                    .await
                    .map_err(|e| e.to_string())?;
                let adapter = registry
                    .adapter_for(&account.forge)
                    .map_err(|e| e.to_string())?;
                adapter
                    .list_repo_owners(http, &account, &token)
                    .await
                    .map_err(|e| e.to_string())
            }
            .await;
            Event::RepoOwnersLoaded {
                account_id: account.id,
                result,
            }
        }
        Command::CheckForUpdates => {
            let result = crate::updater::check_for_update(
                http,
                crate::updater::DEFAULT_RELEASE_API,
                crate::updater::current_version(),
                crate::updater::appimage_path(),
            )
            .await;
            Event::UpdateChecked { result }
        }
        Command::InstallUpdate { info } => {
            let result = crate::updater::install_update(download_http, &info).await;
            Event::UpdateInstalled { result }
        }
        Command::UpdateRepoSettings {
            account,
            repo,
            update,
        } => {
            let result = async {
                let token = token_for(tokens, &account.id)
                    .await
                    .map_err(|e| e.to_string())?;
                let adapter = registry
                    .adapter_for(&account.forge)
                    .map_err(|e| e.to_string())?;
                adapter
                    .update_repo_settings(http, &account, &token, &repo, &update)
                    .await
                    .map_err(|e| e.to_string())
            }
            .await;
            Event::RepoSettingsUpdated {
                account_id: account.id,
                repo,
                result,
            }
        }
        Command::DeleteRepo { account, repo } => {
            let result = async {
                let token = token_for(tokens, &account.id)
                    .await
                    .map_err(|e| e.to_string())?;
                let adapter = registry
                    .adapter_for(&account.forge)
                    .map_err(|e| e.to_string())?;
                adapter
                    .delete_repo(http, &account, &token, &repo)
                    .await
                    .map_err(|e| e.to_string())
            }
            .await;
            Event::RepoDeleted {
                account_id: account.id,
                repo,
                result,
            }
        }
        Command::CreateRelease {
            account,
            repo,
            tag,
            name,
            body,
            prerelease,
        } => {
            let key = repo_items_key(&account.id, &repo);
            let result = async {
                let token = token_for(tokens, &account.id)
                    .await
                    .map_err(|e| e.to_string())?;
                let adapter = registry
                    .adapter_for(&account.forge)
                    .map_err(|e| e.to_string())?;
                adapter
                    .create_release(
                        http, &account, &token, &repo, &tag, &name, &body, prerelease,
                    )
                    .await
                    .map(|_| format!("Release {tag} published."))
                    .map_err(|e| e.to_string())
            }
            .await;
            Event::ReleaseMutated { key, result }
        }
        Command::UpdateRelease {
            account,
            repo,
            release_id,
            tag,
            name,
            body,
            prerelease,
        } => {
            let key = repo_items_key(&account.id, &repo);
            let result = async {
                let token = token_for(tokens, &account.id)
                    .await
                    .map_err(|e| e.to_string())?;
                let adapter = registry
                    .adapter_for(&account.forge)
                    .map_err(|e| e.to_string())?;
                adapter
                    .update_release(
                        http,
                        &account,
                        &token,
                        &repo,
                        &release_id,
                        &tag,
                        &name,
                        &body,
                        prerelease,
                    )
                    .await
                    .map(|_| format!("Release {tag} updated."))
                    .map_err(|e| e.to_string())
            }
            .await;
            Event::ReleaseMutated { key, result }
        }
        Command::DeleteRelease {
            account,
            repo,
            release_id,
        } => {
            let key = repo_items_key(&account.id, &repo);
            let result = async {
                let token = token_for(tokens, &account.id)
                    .await
                    .map_err(|e| e.to_string())?;
                let adapter = registry
                    .adapter_for(&account.forge)
                    .map_err(|e| e.to_string())?;
                adapter
                    .delete_release(http, &account, &token, &repo, &release_id)
                    .await
                    .map(|_| "Release deleted.".to_owned())
                    .map_err(|e| e.to_string())
            }
            .await;
            Event::ReleaseMutated { key, result }
        }
        Command::UploadReleaseAsset {
            account,
            repo,
            release_id,
            path,
        } => {
            let key = repo_items_key(&account.id, &repo);
            let result = async {
                let bytes = tokio::fs::read(&path)
                    .await
                    .map_err(|err| format!("could not read {path}: {err}"))?;
                if bytes.len() > 64 * 1024 * 1024 {
                    return Err("release asset is larger than 64 MB".to_owned());
                }
                let asset_name = std::path::Path::new(&path)
                    .file_name()
                    .and_then(|name| name.to_str())
                    .filter(|name| !name.trim().is_empty())
                    .ok_or_else(|| "the file path has no name".to_owned())?
                    .to_owned();
                let token = token_for(tokens, &account.id)
                    .await
                    .map_err(|e| e.to_string())?;
                let adapter = registry
                    .adapter_for(&account.forge)
                    .map_err(|e| e.to_string())?;
                adapter
                    .upload_release_asset(
                        http,
                        &account,
                        &token,
                        &repo,
                        &release_id,
                        &asset_name,
                        bytes,
                    )
                    .await
                    .map_err(|e| e.to_string())?;
                Ok(format!("Uploaded {asset_name}."))
            }
            .await;
            Event::ReleaseMutated { key, result }
        }
        Command::DeleteAccount {
            account_id,
            account,
        } => {
            if let Some(account) = account
                && account.oauth_client_id.is_some()
                && let Ok(token) = token_for(tokens, &account.id).await
                && let Ok(adapter) = registry.adapter_for(&account.forge)
            {
                let _ = adapter.revoke_oauth_token(http, &account, &token).await;
            }
            let tokens = tokens.clone();
            let id = account_id.clone();
            let cache_id = account_id.clone();
            let refresh_key = oauth_refresh_key(&account_id);
            let result = tokio::task::spawn_blocking(move || {
                let _ = crate::storage::remove_workspace_cache(&cache_id);
                let _ = tokens.delete(&refresh_key);
                tokens.delete(&id)
            })
            .await
            .map_err(|err| format!("token deletion failed: {err}"))
            .and_then(|result| result.map_err(|err| err.to_string()));
            Event::AccountDeleted { account_id, result }
        }
    }
}

enum DownloadTaskOutcome {
    Done(String),
    Paused {
        path: String,
        downloaded: u64,
        total: Option<u64>,
    },
    Cancelled,
}

fn content_range_total(headers: &reqwest::header::HeaderMap) -> Option<u64> {
    let value = headers.get(reqwest::header::CONTENT_RANGE)?.to_str().ok()?;
    let (_, total) = value.rsplit_once('/')?;
    total.trim().parse::<u64>().ok()
}

fn safe_filename(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name).trim();
    let cleaned: String = base
        .chars()
        .filter(|ch| !ch.is_control() && *ch != '/' && *ch != '\\')
        .collect();
    if cleaned.is_empty() {
        "release-asset".to_owned()
    } else {
        cleaned
    }
}

fn unique_download_path(dir: &std::path::Path, filename: &str) -> std::path::PathBuf {
    let candidate = dir.join(filename);
    if !candidate.exists() {
        return candidate;
    }
    let path = std::path::Path::new(filename);
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("release-asset");
    let extension = path.extension().and_then(|ext| ext.to_str());
    for index in 1..10_000 {
        let name = match extension {
            Some(ext) => format!("{stem}-{index}.{ext}"),
            None => format!("{stem}-{index}"),
        };
        let candidate = dir.join(name);
        if !candidate.exists() {
            return candidate;
        }
    }
    dir.join(format!("{stem}-copy"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fine_grained_github_notification_error_gets_a_clear_hint() {
        let error =
            r#"forge returned 403: {"message":"Resource not accessible by personal access token"}"#;
        let github = ForgeKind::from(ForgeKind::GITHUB);
        let message = notification_warning(&github, error);
        assert!(message.contains("classic personal access token"));
        assert!(message.contains("fine-grained"));
        assert!(!message.contains("Resource not accessible"));

        let codeberg = ForgeKind::from(ForgeKind::CODEBERG);
        let message = notification_warning(&codeberg, "forge returned 500: boom");
        assert!(message.contains("notifications could not be loaded"));
    }
}
