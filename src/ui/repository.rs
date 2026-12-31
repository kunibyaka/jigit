//! Repository detail: browse issues and pull requests with an inline preview.

use super::JigitApp;
use super::icons;
use super::widgets::{
    badge, card, clickable_name, clickable_name_colored, clickable_name_sized, forge_dot,
    full_row_button, link_button, section_title, state_badge, status_line,
};
use crate::demo;
use crate::i18n::tr;
use crate::model::{
    COMMITS_PER_PAGE, CheckStatus, CiJob, Comment, CommitDetail, CommitDiffFile, ForgeKind, Issue,
    ItemState, ItemUpdate, Label, LanguageStat, MergeMethod, Milestone, PullRequest, Reaction,
    RepoCommit, RepoFile, RepoFlags, RepoOverview, RepoRelease, RepoTag, Review,
    ReviewCommentInput, ReviewEvent, ReviewThread, ReviewThreadComment, TimelineEvent,
};
use crate::theme::{Palette, primary_button, subtle_button};
use crate::tr_fmt;
use crate::worker::{Command, comments_key, commit_checks_key, repo_items_key};
use chrono::Utc;
use egui::RichText;
use std::collections::HashMap;
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct RepositorySelection {
    pub account_id: String,
    pub full_name: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RepositoryTab {
    #[default]
    Issues,
    PullRequests,
}

impl RepositoryTab {
    fn slot(self, key: &str) -> String {
        match self {
            Self::Issues => tr_fmt!("{}:issues", key),
            Self::PullRequests => tr_fmt!("{}:pulls", key),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ItemStatusFilter {
    #[default]
    All,
    Open,
    Closed,
    Merged,
    Draft,
}

impl ItemStatusFilter {
    fn label(self) -> &'static str {
        match self {
            Self::All => tr("All statuses"),
            Self::Open => tr("Open"),
            Self::Closed => tr("Closed"),
            Self::Merged => tr("Merged"),
            Self::Draft => tr("Draft"),
        }
    }

    fn matches(self, state: ItemState) -> bool {
        match self {
            Self::All => true,
            Self::Open => state == ItemState::Open,
            Self::Closed => state == ItemState::Closed,
            Self::Merged => state == ItemState::Merged,
            Self::Draft => state == ItemState::Draft,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ItemSort {
    #[default]
    Newest,
    Oldest,
    Title,
}

impl ItemSort {
    fn label(self) -> &'static str {
        match self {
            Self::Newest => tr("Newest first"),
            Self::Oldest => tr("Oldest first"),
            Self::Title => tr("Title (A-Z)"),
        }
    }
}

#[derive(Clone, Default)]
pub struct ItemFilters {
    pub search: String,
    pub status: ItemStatusFilter,
    pub label: Option<String>,
    pub sort: ItemSort,
}

impl ItemFilters {
    fn is_active(&self) -> bool {
        !self.search.trim().is_empty()
            || self.status != ItemStatusFilter::All
            || self.label.is_some()
            || self.sort != ItemSort::Newest
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RepoPageTab {
    #[default]
    Code,
    Issues,
    PullRequests,
    Releases,
    Activity,
}

impl RepoPageTab {
    pub fn label(self) -> &'static str {
        match self {
            Self::Code => tr("Code"),
            Self::Issues => tr("Issues"),
            Self::PullRequests => tr("Pull requests"),
            Self::Releases => tr("Releases"),
            Self::Activity => tr("Commits"),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PullDetailTab {
    #[default]
    Overview,
    Files,
    Commits,
}

#[derive(Clone, Default)]
pub struct FileEditForm {
    pub content: String,
    pub message: String,
    pub saving: bool,
}

#[derive(Clone, Default)]
pub struct InlineReviewForm {
    pub path: String,
    pub line: String,
    pub body: String,
}

#[derive(Clone, Default)]
pub struct ReleaseForm {
    pub editing_id: Option<String>,
    pub tag: String,
    pub name: String,
    pub body: String,
    pub prerelease: bool,
}

#[derive(Default)]
pub struct RepoBrowserState {
    pub repo_key: Option<String>,
    pub branch: String,
    pub path: String,
    pub loading: bool,
    pub overview: Option<std::sync::Arc<RepoOverview>>,
    pub error: Option<String>,
    pub file_path: Option<String>,
    pub file: Option<RepoFile>,
    pub file_loading: bool,
    pub file_error: Option<String>,
    pub file_raw_loading: bool,
    pub file_raw_error: Option<String>,
    pub file_history: Option<Vec<RepoCommit>>,
    pub file_history_loading: bool,
    pub file_history_error: Option<String>,
    pub show_file_history: bool,
    pub entry_commits_loading: bool,
    pub entry_commits_error: Option<String>,
    pub entry_commits_key: Option<String>,
}

impl RepoBrowserState {
    fn clear_entry_commits(&mut self) {
        self.entry_commits_loading = false;
        self.entry_commits_error = None;
        self.entry_commits_key = None;
    }
}

#[derive(Default)]
pub struct CommitDetailState {
    pub sha: String,
    pub loading: bool,
    pub detail: Option<CommitDetail>,
    pub error: Option<String>,
}

#[derive(Clone, Default)]
pub struct CommitListState {
    pub key: String,
    pub branch: String,
    pub commits: Vec<RepoCommit>,
    pub page: u32,
    pub loading: bool,
    pub loading_more: bool,
    pub has_more: bool,
    pub error: Option<String>,
}

#[derive(Default)]
pub struct RepositoryState {
    pub selection: Option<RepositorySelection>,
    pub page_tab: RepoPageTab,
    pub browser: RepoBrowserState,
    pub commit_detail: Option<CommitDetailState>,
    pub commit_list: Option<CommitListState>,
    pub languages: HashMap<String, Vec<LanguageStat>>,
    pub language_loading: Vec<String>,
    pub language_errors: HashMap<String, String>,
    pub commit_counts: HashMap<String, u64>,
    pub commit_count_loading: Vec<String>,
    pub commit_count_errors: HashMap<String, String>,
    pub issue_has_more: HashMap<String, bool>,
    pub pull_has_more: HashMap<String, bool>,
    pub issue_next_page: HashMap<String, u32>,
    pub pull_next_page: HashMap<String, u32>,
    pub issue_loading_more: Vec<String>,
    pub pull_loading_more: Vec<String>,
    pub issue_more_errors: HashMap<String, String>,
    pub pull_more_errors: HashMap<String, String>,
    pub issue_filters: ItemFilters,
    pub pull_filters: ItemFilters,
    pub commit_details: HashMap<String, CommitDetail>,
    pub commit_detail_loading: Vec<String>,
    pub commit_detail_errors: HashMap<String, String>,
    pub commit_checks: HashMap<String, Vec<CheckStatus>>,
    pub commit_checks_loading: Vec<String>,
    pub commit_checks_errors: HashMap<String, String>,
    pub releases: HashMap<String, Vec<RepoRelease>>,
    pub release_loading: Vec<String>,
    pub release_errors: HashMap<String, String>,
    pub tags: HashMap<String, Vec<RepoTag>>,
    pub tag_loading: Vec<String>,
    pub tag_errors: HashMap<String, String>,
    pub selected_tag: Option<RepoTag>,
    pub return_view: Option<super::View>,
    pub tab: RepositoryTab,
    pub issues: HashMap<String, Vec<Issue>>,
    pub pulls: HashMap<String, Vec<PullRequest>>,
    pub loading: Vec<String>,
    pub errors: HashMap<String, String>,
    pub selected_item: Option<String>,
    pub comments: HashMap<String, Vec<Comment>>,
    pub comment_loading: Vec<String>,
    pub comment_errors: HashMap<String, String>,
    pub comment_draft: String,
    pub comment_pending: bool,
    pub comment_delete_confirm: Option<String>,
    pub comment_delete_busy: bool,
    pub comment_editing: Option<(String, String)>,
    pub comment_edit_busy: bool,
    pub comment_preview: bool,
    pub comment_draft_key: String,
    pub comment_reactions: HashMap<String, Vec<Reaction>>,
    pub comment_reactions_loading: Vec<String>,
    pub comment_reactions_errors: HashMap<String, String>,
    pub comment_reaction_busy: bool,
    pub pull_reviewers: HashMap<String, Vec<String>>,
    pub pull_reviewers_loading: Vec<String>,
    pub pull_reviewers_errors: HashMap<String, String>,
    pub pull_reviewers_busy: bool,
    pub reviewer_draft: String,
    pub editing: bool,
    pub edit_title: String,
    pub edit_body: String,
    pub action_busy: bool,
    pub labels: HashMap<String, Vec<Label>>,
    pub label_loading: Vec<String>,
    pub label_errors: HashMap<String, String>,
    pub editing_labels: bool,
    pub label_draft: Vec<String>,
    pub labels_busy: bool,
    pub assignees: HashMap<String, Vec<String>>,
    pub assignee_loading: Vec<String>,
    pub assignee_errors: HashMap<String, String>,
    pub editing_assignees: bool,
    pub assignee_draft: Vec<String>,
    pub milestones: HashMap<String, Vec<Milestone>>,
    pub milestone_loading: Vec<String>,
    pub milestone_errors: HashMap<String, String>,
    pub editing_milestone: bool,
    pub milestone_draft: Option<String>,
    pub meta_busy: bool,
    pub merge_open: bool,
    pub merge_method: MergeMethod,
    pub reviews: HashMap<String, Vec<Review>>,
    pub review_loading: Vec<String>,
    pub review_errors: HashMap<String, String>,
    pub review_open: bool,
    pub review_event: ReviewEvent,
    pub review_body: String,
    pub review_path: String,
    pub review_line: String,
    pub review_comment_body: String,
    pub review_comments: Vec<ReviewCommentInput>,
    pub review_busy: bool,
    pub recent_repos: Vec<String>,
    pub file_image: Option<egui::TextureHandle>,
    pub pull_detail_tab: PullDetailTab,
    pub timelines: HashMap<String, Vec<TimelineEvent>>,
    pub timeline_loading: Vec<String>,
    pub timeline_errors: HashMap<String, String>,
    pub pull_commits: HashMap<String, Vec<RepoCommit>>,
    pub pull_commits_loading: Vec<String>,
    pub pull_commits_errors: HashMap<String, String>,
    pub pull_files: HashMap<String, Vec<CommitDiffFile>>,
    pub pull_files_loading: Vec<String>,
    pub pull_files_errors: HashMap<String, String>,
    pub pull_checks: HashMap<String, Vec<CheckStatus>>,
    pub pull_checks_loading: Vec<String>,
    pub pull_checks_errors: HashMap<String, String>,
    pub check_logs: HashMap<String, String>,
    pub check_logs_loading: Vec<String>,
    pub check_logs_errors: HashMap<String, String>,
    pub pull_jobs: HashMap<String, Vec<CiJob>>,
    pub pull_jobs_loading: Vec<String>,
    pub pull_jobs_errors: HashMap<String, String>,
    pub ci_action_busy: bool,
    pub check_refresh_at: HashMap<String, Instant>,
    pub check_previous: HashMap<String, Vec<(String, String)>>,
    pub review_threads: HashMap<String, Vec<ReviewThread>>,
    pub review_threads_loading: Vec<String>,
    pub review_threads_errors: HashMap<String, String>,
    pub review_thread_busy: bool,
    pub thread_reply_form: Option<(String, String)>,
    pub thread_comment_edit: Option<(String, String)>,
    pub thread_action_busy: bool,
    pub reactions: HashMap<String, Vec<Reaction>>,
    pub reactions_loading: Vec<String>,
    pub reactions_unavailable: std::collections::HashSet<String>,
    pub reactions_errors: HashMap<String, String>,
    pub reaction_busy: bool,
    pub subscription: HashMap<String, Option<bool>>,
    pub subscription_loading: Vec<String>,
    pub inline_review_form: Option<InlineReviewForm>,
    pub file_edit: Option<FileEditForm>,
    pub repo_flags: HashMap<String, RepoFlags>,
    pub repo_flags_loading: Vec<String>,
    pub repo_flags_busy: bool,
    pub repo_settings_open: bool,
    pub settings_description: String,
    pub settings_homepage: String,
    pub settings_topics: String,
    pub settings_default_branch: String,
    pub settings_new_name: String,
    pub settings_new_owner: String,
    pub settings_owners: Vec<String>,
    pub settings_owners_loading: bool,
    pub settings_owners_error: Option<String>,
    pub settings_owners_account: String,
    pub settings_archived: bool,
    pub settings_busy: bool,
    pub release_form: Option<ReleaseForm>,
    pub release_delete_confirm: Option<String>,
    pub release_asset_target: Option<String>,
    pub release_asset_path: String,
    pub release_busy: bool,
    pub delete_repo_confirm: bool,
}

impl RepositoryState {
    pub fn clear_caches(&mut self) {
        self.issues.clear();
        self.pulls.clear();
        self.loading.clear();
        self.errors.clear();
        self.comments.clear();
        self.comment_loading.clear();
        self.comment_errors.clear();
        self.comment_delete_confirm = None;
        self.comment_delete_busy = false;
        self.comment_editing = None;
        self.comment_edit_busy = false;
        self.comment_preview = false;
        self.comment_draft_key.clear();
        self.comment_reactions.clear();
        self.comment_reactions_loading.clear();
        self.comment_reactions_errors.clear();
        self.comment_reaction_busy = false;
        self.pull_reviewers.clear();
        self.pull_reviewers_loading.clear();
        self.pull_reviewers_errors.clear();
        self.pull_reviewers_busy = false;
        self.reviewer_draft.clear();
        self.labels.clear();
        self.label_loading.clear();
        self.label_errors.clear();
        self.assignees.clear();
        self.assignee_loading.clear();
        self.assignee_errors.clear();
        self.milestones.clear();
        self.milestone_loading.clear();
        self.milestone_errors.clear();
        self.reviews.clear();
        self.review_loading.clear();
        self.review_errors.clear();
        self.recent_repos.clear();
        self.commit_detail = None;
        self.commit_list = None;
        self.languages.clear();
        self.language_loading.clear();
        self.language_errors.clear();
        self.commit_counts.clear();
        self.commit_count_loading.clear();
        self.commit_count_errors.clear();
        self.issue_has_more.clear();
        self.pull_has_more.clear();
        self.issue_next_page.clear();
        self.pull_next_page.clear();
        self.issue_loading_more.clear();
        self.pull_loading_more.clear();
        self.issue_more_errors.clear();
        self.pull_more_errors.clear();
        self.issue_filters = ItemFilters::default();
        self.pull_filters = ItemFilters::default();
        self.commit_details.clear();
        self.commit_detail_loading.clear();
        self.commit_detail_errors.clear();
        self.commit_checks.clear();
        self.commit_checks_loading.clear();
        self.commit_checks_errors.clear();
        self.releases.clear();
        self.release_loading.clear();
        self.release_errors.clear();
        self.tags.clear();
        self.tag_loading.clear();
        self.tag_errors.clear();
        self.selected_tag = None;
        self.comment_draft.clear();
        self.comment_pending = false;
        self.labels_busy = false;
        self.meta_busy = false;
        self.review_busy = false;
        self.reset_item_forms();
        self.browser = RepoBrowserState::default();
        self.selected_item = None;
        self.file_image = None;
        self.timelines.clear();
        self.timeline_loading.clear();
        self.timeline_errors.clear();
        self.pull_commits.clear();
        self.pull_commits_loading.clear();
        self.pull_commits_errors.clear();
        self.pull_files.clear();
        self.pull_files_loading.clear();
        self.pull_files_errors.clear();
        self.pull_checks.clear();
        self.pull_checks_loading.clear();
        self.pull_checks_errors.clear();
        self.check_logs.clear();
        self.check_logs_loading.clear();
        self.check_logs_errors.clear();
        self.pull_jobs.clear();
        self.pull_jobs_loading.clear();
        self.pull_jobs_errors.clear();
        self.ci_action_busy = false;
        self.check_refresh_at.clear();
        self.check_previous.clear();
        self.review_threads.clear();
        self.review_threads_loading.clear();
        self.review_threads_errors.clear();
        self.review_thread_busy = false;
        self.thread_reply_form = None;
        self.thread_comment_edit = None;
        self.thread_action_busy = false;
        self.reactions.clear();
        self.reactions_loading.clear();
        self.reactions_unavailable.clear();
        self.reactions_errors.clear();
        self.reaction_busy = false;
        self.subscription.clear();
        self.subscription_loading.clear();
        self.inline_review_form = None;
        self.repo_flags.clear();
        self.repo_flags_loading.clear();
        self.repo_flags_busy = false;
        self.repo_settings_open = false;
        self.settings_description.clear();
        self.settings_homepage.clear();
        self.settings_topics.clear();
        self.settings_default_branch.clear();
        self.settings_new_name.clear();
        self.settings_new_owner.clear();
        self.settings_owners.clear();
        self.settings_owners_loading = false;
        self.settings_owners_error = None;
        self.settings_owners_account.clear();
        self.settings_archived = false;
        self.settings_busy = false;
        self.release_form = None;
        self.release_delete_confirm = None;
        self.release_asset_target = None;
        self.release_asset_path.clear();
        self.release_busy = false;
        self.file_edit = None;
        self.delete_repo_confirm = false;
    }

    fn evict_repo(&mut self, key: &str) {
        self.issues.remove(key);
        self.pulls.remove(key);
        self.labels.remove(key);
        self.assignees.remove(key);
        self.milestones.remove(key);
        let item_prefix = tr_fmt!("{}#", key);
        self.comments
            .retain(|entry, _| !entry.starts_with(&item_prefix));
        self.comment_loading
            .retain(|entry| !entry.starts_with(&item_prefix));
        self.comment_errors
            .retain(|entry, _| !entry.starts_with(&item_prefix));
        self.reviews
            .retain(|entry, _| !entry.starts_with(&item_prefix));
        self.review_loading
            .retain(|entry| !entry.starts_with(&item_prefix));
        self.review_errors
            .retain(|entry, _| !entry.starts_with(&item_prefix));
        let slot_prefix = tr_fmt!("{}:", key);
        self.loading
            .retain(|entry| !entry.starts_with(&slot_prefix));
        self.errors
            .retain(|entry, _| !entry.starts_with(&slot_prefix));
        self.label_loading.retain(|entry| entry != key);
        self.label_errors.remove(key);
        self.assignee_loading.retain(|entry| entry != key);
        self.assignee_errors.remove(key);
        self.milestone_loading.retain(|entry| entry != key);
        self.milestone_errors.remove(key);
        self.languages.remove(key);
        self.language_loading.retain(|entry| entry != key);
        self.language_errors.remove(key);
        let count_prefix = tr_fmt!("{}::count::", key);
        self.commit_counts
            .retain(|entry, _| !entry.starts_with(&count_prefix));
        self.commit_count_loading
            .retain(|entry| !entry.starts_with(&count_prefix));
        self.commit_count_errors
            .retain(|entry, _| !entry.starts_with(&count_prefix));
        self.issue_has_more.remove(key);
        self.pull_has_more.remove(key);
        self.issue_next_page.remove(key);
        self.pull_next_page.remove(key);
        self.issue_loading_more.retain(|entry| entry != key);
        self.pull_loading_more.retain(|entry| entry != key);
        self.issue_more_errors.remove(key);
        self.pull_more_errors.remove(key);
        let detail_prefix = tr_fmt!("{}::detail::", key);
        self.commit_details
            .retain(|entry, _| !entry.starts_with(&detail_prefix));
        self.commit_detail_loading
            .retain(|entry| !entry.starts_with(&detail_prefix));
        self.commit_detail_errors
            .retain(|entry, _| !entry.starts_with(&detail_prefix));
        let checks_prefix = tr_fmt!("{}::checks::", key);
        self.commit_checks
            .retain(|entry, _| !entry.starts_with(&checks_prefix));
        self.commit_checks_loading
            .retain(|entry| !entry.starts_with(&checks_prefix));
        self.commit_checks_errors
            .retain(|entry, _| !entry.starts_with(&checks_prefix));
        self.releases.remove(key);
        self.release_loading.retain(|entry| entry != key);
        self.release_errors.remove(key);
        self.tags.remove(key);
        self.tag_loading.retain(|entry| entry != key);
        self.tag_errors.remove(key);
        if self
            .commit_list
            .as_ref()
            .is_some_and(|list| list.key == key)
        {
            self.commit_list = None;
        }
    }

    pub fn reset_item_forms(&mut self) {
        self.editing = false;
        self.edit_title.clear();
        self.edit_body.clear();
        self.comment_draft.clear();
        self.comment_delete_confirm = None;
        self.reviewer_draft.clear();
        self.editing_labels = false;
        self.label_draft.clear();
        self.editing_assignees = false;
        self.assignee_draft.clear();
        self.editing_milestone = false;
        self.milestone_draft = None;
        self.merge_open = false;
        self.pull_detail_tab = PullDetailTab::Overview;
        self.inline_review_form = None;
        self.thread_reply_form = None;
        self.thread_comment_edit = None;
        self.reset_review_composer();
    }

    pub fn reset_review_composer(&mut self) {
        self.review_open = false;
        self.review_event = ReviewEvent::default();
        self.review_body.clear();
        self.review_path.clear();
        self.review_line.clear();
        self.review_comment_body.clear();
        self.review_comments.clear();
    }
}

impl JigitApp {
    pub fn open_repository(&mut self, account_id: &str, full_name: &str) {
        self.open_repository_at(account_id, full_name, RepositoryTab::Issues, None);
        self.repository_view.page_tab = RepoPageTab::Code;
    }

    pub fn open_repository_at(
        &mut self,
        account_id: &str,
        full_name: &str,
        tab: RepositoryTab,
        item_id: Option<String>,
    ) {
        let same_repo = self
            .repository_view
            .selection
            .as_ref()
            .is_some_and(|selection| {
                selection.account_id == account_id && selection.full_name == full_name
            });
        self.repository_view.selection = Some(RepositorySelection {
            account_id: account_id.to_owned(),
            full_name: full_name.to_owned(),
        });
        self.repository_view.tab = tab;
        self.repository_view.page_tab = match tab {
            RepositoryTab::Issues => RepoPageTab::Issues,
            RepositoryTab::PullRequests => RepoPageTab::PullRequests,
        };
        if self.view != super::View::Repository {
            self.repository_view.return_view = Some(self.view);
        }
        self.repository_view.selected_item = item_id;
        self.repository_view.selected_tag = None;
        self.repository_view.reset_item_forms();
        self.repository_view.commit_detail = None;
        if !same_repo {
            self.repository_view.browser = RepoBrowserState::default();
            self.repository_view.commit_list = None;
            self.repository_view.issue_filters = ItemFilters::default();
            self.repository_view.pull_filters = ItemFilters::default();
        }
        self.set_view(super::View::Repository);
    }

    pub fn retry_repository_load(&mut self) {
        self.ensure_repo_items(true);
    }

    /// Remember a repository as recently viewed and evict old untracked
    /// repository caches beyond the small recency budget.
    pub fn touch_repo_cache(&mut self, key: &str) {
        const MAX_RECENT_REPOS: usize = 6;
        let mut order = std::mem::take(&mut self.repository_view.recent_repos);
        order.retain(|entry| entry != key);
        order.push(key.to_owned());
        let selected_key = self
            .repository_view
            .selection
            .as_ref()
            .map(|selection| repo_items_key(&selection.account_id, &selection.full_name));
        while order.len() > MAX_RECENT_REPOS {
            let tracked_keys: Vec<String> = self
                .config
                .ui
                .tracked_repos
                .iter()
                .map(|tracked| repo_items_key(&tracked.account_id, &tracked.full_name))
                .collect();
            let victim = order.iter().position(|candidate| {
                Some(candidate) != selected_key.as_ref() && !tracked_keys.contains(candidate)
            });
            let Some(index) = victim else {
                break;
            };
            let old = order.remove(index);
            self.repository_view.evict_repo(&old);
        }
        self.repository_view.recent_repos = order;
    }

    pub fn retry_repo_browser(&mut self) {
        self.repository_view.browser.error = None;
        self.repository_view.browser.overview = None;
        self.repository_view.browser.clear_entry_commits();
        self.repository_view.browser.loading = false;
    }

    fn set_repo_branch(&mut self, branch: String) {
        if self.repository_view.browser.branch == branch
            && self.repository_view.browser.path.is_empty()
            && self.repository_view.browser.file_path.is_none()
        {
            return;
        }
        self.repository_view.browser.branch = branch;
        self.repository_view.browser.path.clear();
        self.repository_view.browser.overview = None;
        self.repository_view.browser.clear_entry_commits();
        self.repository_view.browser.error = None;
        self.repository_view.browser.loading = false;
        self.clear_repo_file();
    }

    fn open_repo_path(&mut self, path: String) {
        if self.repository_view.browser.path == path
            && self.repository_view.browser.file_path.is_none()
        {
            return;
        }
        self.repository_view.browser.path = path;
        self.repository_view.browser.overview = None;
        self.repository_view.browser.clear_entry_commits();
        self.repository_view.browser.error = None;
        self.repository_view.browser.loading = false;
        self.clear_repo_file();
    }

    /// Contextual Back action inside a repository: close commit diffs and
    /// files, walk up directories/tabs, and leave the repository last.
    /// Returns false when already at the Code root (caller should go to the
    /// repository list).
    pub fn go_back_in_repository(&mut self) -> bool {
        if self.repository_view.commit_detail.is_some() {
            self.close_commit_detail();
            return true;
        }
        if self.repository_view.selected_tag.is_some() {
            self.repository_view.selected_tag = None;
            return true;
        }
        if self.repository_view.browser.file_path.is_some() {
            self.clear_repo_file();
            return true;
        }
        if self.repository_view.selected_item.is_some() {
            self.repository_view.selected_item = None;
            self.repository_view.reset_item_forms();
            return true;
        }
        if !self.repository_view.browser.path.is_empty() {
            let path = self.repository_view.browser.path.clone();
            let parent = path
                .rsplit_once('/')
                .map(|(parent, _)| parent.to_owned())
                .unwrap_or_default();
            self.open_repo_path(parent);
            return true;
        }
        if self.repository_view.page_tab != RepoPageTab::Code {
            self.repository_view.page_tab = RepoPageTab::Code;
            return true;
        }
        false
    }

    fn clear_repo_file(&mut self) {
        let browser = &mut self.repository_view.browser;
        browser.file_path = None;
        browser.file = None;
        browser.file_loading = false;
        browser.file_error = None;
        browser.file_raw_loading = false;
        browser.file_raw_error = None;
        browser.file_history = None;
        browser.file_history_loading = false;
        browser.file_history_error = None;
        browser.show_file_history = false;
        self.repository_view.file_image = None;
        self.repository_view.file_edit = None;
    }

    pub fn close_repo_file(&mut self) {
        self.clear_repo_file();
    }

    pub fn open_repo_file(&mut self, path: String) {
        if self.repository_view.browser.file_path.as_deref() == Some(path.as_str())
            && (self.repository_view.browser.file.is_some()
                || self.repository_view.browser.file_loading)
        {
            return;
        }
        let browser = &mut self.repository_view.browser;
        browser.file_path = Some(path);
        browser.file = None;
        browser.file_loading = false;
        browser.file_error = None;
        browser.file_raw_loading = false;
        browser.file_raw_error = None;
        browser.file_history = None;
        browser.file_history_loading = false;
        browser.file_history_error = None;
        browser.show_file_history = false;
        self.repository_view.file_image = None;
        self.repository_view.file_edit = None;
    }

    /// Open a link from rendered Markdown that points at a file or directory in
    /// the current repository.
    pub fn open_markdown_repo_link(
        &mut self,
        branch: &str,
        path: &str,
        kind: super::markdown::RepoLinkKind,
    ) {
        let path = path.trim_matches('/');
        let branch = branch.trim();
        let branch_changed = !branch.is_empty() && self.repository_view.browser.branch != branch;
        if branch_changed {
            self.repository_view.browser.branch = branch.to_owned();
            self.repository_view.browser.path.clear();
            self.repository_view.browser.overview = None;
            self.repository_view.browser.clear_entry_commits();
            self.repository_view.browser.error = None;
            self.repository_view.browser.loading = false;
            self.clear_repo_file();
        }
        self.repository_view.commit_detail = None;
        self.repository_view.page_tab = RepoPageTab::Code;
        let is_directory = match kind {
            super::markdown::RepoLinkKind::Directory => true,
            super::markdown::RepoLinkKind::File => false,
            super::markdown::RepoLinkKind::Auto => path.is_empty() || !looks_like_file_path(path),
        };
        if is_directory {
            self.open_repo_path(path.to_owned());
            return;
        }
        let parent = path
            .rsplit_once('/')
            .map(|(parent, _)| parent)
            .unwrap_or("");
        if self.repository_view.browser.path != parent || branch_changed {
            self.repository_view.browser.path = parent.to_owned();
            self.repository_view.browser.overview = None;
            self.repository_view.browser.clear_entry_commits();
            self.repository_view.browser.error = None;
            self.repository_view.browser.loading = false;
        }
        let browser = &mut self.repository_view.browser;
        browser.file_path = Some(path.to_owned());
        browser.file = None;
        browser.file_loading = false;
        browser.file_error = None;
        browser.file_raw_loading = false;
        browser.file_raw_error = None;
        browser.file_history = None;
        browser.file_history_loading = false;
        browser.file_history_error = None;
        browser.show_file_history = false;
        self.repository_view.file_image = None;
        self.repository_view.file_edit = None;
    }

    fn markdown_link_context(&self, base_dir: &str) -> Option<super::markdown::RepoLinkContext> {
        let selection = self.repository_view.selection.as_ref()?;
        let account = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == selection.account_id)?;
        let branch = if !self.repository_view.browser.branch.is_empty() {
            self.repository_view.browser.branch.clone()
        } else {
            self.find_repo(&selection.account_id, &selection.full_name)
                .map(|repo| repo.default_branch)
                .unwrap_or_default()
        };
        Some(super::markdown::RepoLinkContext {
            account_id: account.id.clone(),
            full_name: selection.full_name.clone(),
            branch,
            web_base: account.web_base(),
            forge: account.forge.clone(),
            base_dir: base_dir.to_owned(),
        })
    }

    fn ensure_repo_file(&mut self) {
        let Some(selection) = self.repository_view.selection.clone() else {
            return;
        };
        let Some(path) = self.repository_view.browser.file_path.clone() else {
            return;
        };
        let browser = &self.repository_view.browser;
        if browser.file_loading || browser.file.is_some() || browser.file_error.is_some() {
            return;
        }
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == selection.account_id)
        else {
            return;
        };
        let branch = browser.branch.clone();
        if self.is_demo(&account.id) {
            self.repository_view.browser.file = Some(demo::repo_file(
                &account,
                &selection.full_name,
                &branch,
                &path,
            ));
            return;
        }
        self.repository_view.browser.file_loading = true;
        self.worker.send(Command::LoadRepoFile {
            account,
            repo: selection.full_name,
            branch,
            path,
        });
    }

    pub fn retry_repo_file(&mut self) {
        self.repository_view.browser.file_error = None;
        self.repository_view.browser.file_loading = false;
    }

    pub fn apply_repo_file(
        &mut self,
        key: String,
        branch: String,
        path: String,
        result: Result<RepoFile, String>,
    ) {
        let Some(selection) = self.repository_view.selection.clone() else {
            return;
        };
        if repo_items_key(&selection.account_id, &selection.full_name) != key {
            return;
        }
        let browser = &mut self.repository_view.browser;
        let branch_matches = branch.is_empty() || browser.branch == branch;
        if !branch_matches || browser.file_path.as_deref() != Some(path.as_str()) {
            return;
        }
        browser.file_loading = false;
        match result {
            Ok(file) => {
                browser.file_error = None;
                browser.file = Some(file);
            }
            Err(err) => {
                browser.file = None;
                browser.file_error = Some(err);
            }
        }
    }

    pub fn apply_repo_file_updated(
        &mut self,
        key: String,
        path: String,
        result: Result<(), String>,
    ) {
        let Some(selection) = self.repository_view.selection.clone() else {
            return;
        };
        if repo_items_key(&selection.account_id, &selection.full_name) != key {
            return;
        }
        match result {
            Ok(()) => {
                {
                    let browser = &mut self.repository_view.browser;
                    if browser.file_path.as_deref() == Some(path.as_str()) {
                        browser.file = None;
                        browser.file_loading = false;
                        browser.file_error = None;
                        browser.file_raw_loading = false;
                        browser.file_raw_error = None;
                        browser.file_history = None;
                        browser.file_history_loading = false;
                        browser.file_history_error = None;
                    }
                    browser.overview = None;
                    browser.clear_entry_commits();
                    browser.loading = false;
                }
                self.repository_view.file_edit = None;
                self.repository_view.commit_list = None;
                self.repository_view.commit_details.clear();
                self.repository_view.commit_detail_loading.clear();
                self.repository_view.commit_detail_errors.clear();
                self.set_status(format!("Committed change to {path}."), false);
            }
            Err(err) => {
                if let Some(form) = self.repository_view.file_edit.as_mut() {
                    form.saving = false;
                }
                self.set_status(format!("Could not save file: {err}"), true);
            }
        }
    }

    pub fn save_repo_file_edit(&mut self) {
        let Some(mut form) = self.repository_view.file_edit.clone() else {
            return;
        };
        if form.message.trim().is_empty() {
            self.set_status(tr("Enter a commit message first."), true);
            return;
        }
        let Some(selection) = self.repository_view.selection.clone() else {
            return;
        };
        let Some(file_path) = self.repository_view.browser.file_path.clone() else {
            return;
        };
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == selection.account_id)
        else {
            return;
        };
        if self.is_demo(&account.id) {
            if let Some(file) = self.repository_view.browser.file.as_mut() {
                file.content = Some(form.content.clone().into());
                file.size = Some(form.content.len() as u64);
            }
            self.repository_view.file_edit = None;
            self.set_status("Demo: file updated locally.", false);
            return;
        }
        let branch = self.repository_view.browser.branch.clone();
        let sha = self
            .repository_view
            .browser
            .file
            .as_ref()
            .and_then(|file| file.sha.clone());
        form.saving = true;
        self.repository_view.file_edit = Some(form.clone());
        self.worker.send(Command::UpdateRepoFile {
            account,
            repo: selection.full_name,
            branch,
            path: file_path,
            content: form.content,
            message: form.message.trim().to_owned(),
            sha,
        });
        self.set_status(tr("Committing change..."), false);
    }

    fn ensure_repo_file_image(&mut self) {
        let Some(selection) = self.repository_view.selection.clone() else {
            return;
        };
        let Some(path) = self.repository_view.browser.file_path.clone() else {
            return;
        };
        if !is_image_path(&path) {
            return;
        }
        let browser = &self.repository_view.browser;
        if browser.file_raw_loading
            || browser.file_raw_error.is_some()
            || self.repository_view.file_image.is_some()
        {
            return;
        }
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == selection.account_id)
        else {
            return;
        };
        if self.is_demo(&account.id) {
            self.repository_view.browser.file_raw_error =
                Some("Image previews require a live forge connection.".into());
            return;
        }
        let branch = self.repository_view.browser.branch.clone();
        self.repository_view.browser.file_raw_loading = true;
        self.worker.send(Command::LoadRepoFileRaw {
            account,
            repo: selection.full_name,
            branch,
            path,
        });
    }

    pub fn apply_repo_file_raw(
        &mut self,
        ctx: &egui::Context,
        key: String,
        branch: String,
        path: String,
        result: Result<crate::imaging::DecodedImage, String>,
    ) {
        let Some(selection) = self.repository_view.selection.clone() else {
            return;
        };
        if repo_items_key(&selection.account_id, &selection.full_name) != key {
            return;
        }
        let browser = &mut self.repository_view.browser;
        let branch_matches = branch.is_empty() || browser.branch == branch;
        if !branch_matches || browser.file_path.as_deref() != Some(path.as_str()) {
            return;
        }
        browser.file_raw_loading = false;
        match result {
            Ok(decoded) => {
                let color_image = egui::ColorImage::from_rgba_unmultiplied(
                    [decoded.width, decoded.height],
                    &decoded.rgba,
                );
                let texture = ctx.load_texture(
                    tr_fmt!("repo-file:{}:{}", key, path),
                    color_image,
                    egui::TextureOptions::LINEAR,
                );
                self.repository_view.file_image = Some(texture);
                self.repository_view.browser.file_raw_error = None;
            }
            Err(err) => {
                self.repository_view.browser.file_raw_error = Some(err);
            }
        }
    }

    fn ensure_file_history(&mut self) {
        let Some(selection) = self.repository_view.selection.clone() else {
            return;
        };
        let Some(path) = self.repository_view.browser.file_path.clone() else {
            return;
        };
        if !self.repository_view.browser.show_file_history {
            return;
        }
        let browser = &self.repository_view.browser;
        if browser.file_history.is_some()
            || browser.file_history_loading
            || browser.file_history_error.is_some()
        {
            return;
        }
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == selection.account_id)
        else {
            return;
        };
        if self.is_demo(&account.id) {
            self.repository_view.browser.file_history = Some(Vec::new());
            return;
        }
        let branch = self.repository_view.browser.branch.clone();
        self.repository_view.browser.file_history_loading = true;
        self.worker.send(Command::LoadFileHistory {
            account,
            repo: selection.full_name,
            branch,
            path,
        });
    }

    pub fn apply_file_history(
        &mut self,
        key: String,
        path: String,
        result: Result<Vec<RepoCommit>, String>,
    ) {
        let Some(selection) = self.repository_view.selection.clone() else {
            return;
        };
        if repo_items_key(&selection.account_id, &selection.full_name) != key {
            return;
        }
        let browser = &mut self.repository_view.browser;
        if browser.file_path.as_deref() != Some(path.as_str()) {
            return;
        }
        browser.file_history_loading = false;
        match result {
            Ok(commits) => {
                browser.file_history_error = None;
                browser.file_history = Some(commits);
            }
            Err(err) => {
                browser.file_history_error = Some(err);
            }
        }
    }

    fn ensure_timeline(&mut self, account_id: &str, repo: &str, number: u64) {
        let key = comments_key(account_id, repo, number);
        if self.repository_view.timelines.contains_key(&key)
            || self.repository_view.timeline_loading.contains(&key)
            || self.repository_view.timeline_errors.contains_key(&key)
        {
            return;
        }
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == account_id)
        else {
            return;
        };
        if self.is_demo(&account.id) {
            self.repository_view.timelines.insert(key, Vec::new());
            return;
        }
        self.repository_view.timeline_loading.push(key);
        self.worker.send(Command::LoadTimeline {
            account,
            repo: repo.to_owned(),
            number,
        });
    }

    pub fn apply_timeline(
        &mut self,
        key: String,
        _number: u64,
        result: Result<Vec<TimelineEvent>, String>,
    ) {
        self.repository_view
            .timeline_loading
            .retain(|id| id != &key);
        match result {
            Ok(events) => {
                self.repository_view.timeline_errors.remove(&key);
                self.repository_view.timelines.insert(key, events);
            }
            Err(err) => {
                self.repository_view.timeline_errors.insert(key, err);
            }
        }
    }

    fn ensure_pull_files(&mut self, account_id: &str, repo: &str, number: u64) {
        let key = comments_key(account_id, repo, number);
        if self.repository_view.pull_files.contains_key(&key)
            || self.repository_view.pull_files_loading.contains(&key)
            || self.repository_view.pull_files_errors.contains_key(&key)
        {
            return;
        }
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == account_id)
        else {
            return;
        };
        if self.is_demo(&account.id) {
            self.repository_view.pull_files.insert(key, Vec::new());
            return;
        }
        self.repository_view.pull_files_loading.push(key);
        self.worker.send(Command::LoadPullFiles {
            account,
            repo: repo.to_owned(),
            number,
        });
    }

    pub fn apply_pull_files(
        &mut self,
        key: String,
        _number: u64,
        result: Result<Vec<CommitDiffFile>, String>,
    ) {
        self.repository_view
            .pull_files_loading
            .retain(|id| id != &key);
        match result {
            Ok(files) => {
                self.repository_view.pull_files_errors.remove(&key);
                self.repository_view.pull_files.insert(key, files);
            }
            Err(err) => {
                self.repository_view.pull_files_errors.insert(key, err);
            }
        }
    }

    fn ensure_pull_commits(&mut self, account_id: &str, repo: &str, number: u64) {
        let key = comments_key(account_id, repo, number);
        if self.repository_view.pull_commits.contains_key(&key)
            || self.repository_view.pull_commits_loading.contains(&key)
            || self.repository_view.pull_commits_errors.contains_key(&key)
        {
            return;
        }
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == account_id)
        else {
            return;
        };
        if self.is_demo(&account.id) {
            self.repository_view.pull_commits.insert(key, Vec::new());
            return;
        }
        self.repository_view.pull_commits_loading.push(key);
        self.worker.send(Command::LoadPullCommits {
            account,
            repo: repo.to_owned(),
            number,
        });
    }

    pub fn apply_pull_commits(
        &mut self,
        key: String,
        _number: u64,
        result: Result<Vec<RepoCommit>, String>,
    ) {
        self.repository_view
            .pull_commits_loading
            .retain(|id| id != &key);
        match result {
            Ok(commits) => {
                self.repository_view.pull_commits_errors.remove(&key);
                self.repository_view.pull_commits.insert(key, commits);
            }
            Err(err) => {
                self.repository_view.pull_commits_errors.insert(key, err);
            }
        }
    }

    fn ensure_pull_checks(&mut self, account_id: &str, repo: &str, number: u64) {
        let key = comments_key(account_id, repo, number);
        if self.repository_view.pull_checks.contains_key(&key)
            || self.repository_view.pull_checks_loading.contains(&key)
            || self.repository_view.pull_checks_errors.contains_key(&key)
        {
            return;
        }
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == account_id)
        else {
            return;
        };
        if self.is_demo(&account.id) {
            self.repository_view.pull_checks.insert(
                key,
                vec![
                    CheckStatus {
                        name: "build".into(),
                        state: "success".into(),
                        description: "All jobs passed".into(),
                        url: None,
                    },
                    CheckStatus {
                        name: "lint".into(),
                        state: "pending".into(),
                        description: "Running clippy".into(),
                        url: None,
                    },
                ],
            );
            return;
        }
        self.repository_view.pull_checks_loading.push(key);
        self.worker.send(Command::LoadPullChecks {
            account,
            repo: repo.to_owned(),
            number,
        });
    }

    pub fn apply_pull_checks(
        &mut self,
        key: String,
        number: u64,
        result: Result<Vec<CheckStatus>, String>,
    ) {
        self.repository_view
            .pull_checks_loading
            .retain(|id| id != &key);
        let previous = self.repository_view.check_previous.remove(&key);
        match result {
            Ok(checks) => {
                self.repository_view.pull_checks_errors.remove(&key);
                let had_pending = previous
                    .as_ref()
                    .is_some_and(|prev| prev.iter().any(|(_, state)| state == "pending"));
                let still_pending = checks.iter().any(|check| check.state == "pending");
                let passed = checks
                    .iter()
                    .filter(|check| check.state == "success")
                    .count();
                let failed = checks
                    .iter()
                    .filter(|check| check.state == "failure")
                    .count();
                if had_pending && !still_pending && !checks.is_empty() {
                    let message = if failed > 0 {
                        tr_fmt!(
                            "Checks finished for #{}: {} passed, {} failed.",
                            number,
                            passed,
                            failed
                        )
                    } else {
                        tr_fmt!("Checks passed for #{}: {} passed.", number, passed)
                    };
                    if self.config.desktop_notifications {
                        super::notify_desktop(&message);
                    }
                    self.set_status(message, failed > 0);
                }
                self.repository_view
                    .check_refresh_at
                    .insert(key.clone(), Instant::now());
                self.repository_view.pull_checks.insert(key, checks);
            }
            Err(err) => {
                self.repository_view.pull_checks_errors.insert(key, err);
            }
        }
    }

    /// Manually or automatically reload checks and jobs for a pull request.
    pub fn refresh_pull_checks(&mut self, account_id: &str, repo: &str, number: u64) {
        let key = comments_key(account_id, repo, number);
        if self.is_demo(account_id) {
            if let Some(checks) = self.repository_view.pull_checks.get_mut(&key) {
                for check in checks {
                    if check.state == "pending" {
                        check.state = "success".into();
                        check.description = "Completed".into();
                    }
                }
            }
            if let Some(jobs) = self.repository_view.pull_jobs.get_mut(&key) {
                for job in jobs {
                    if job.state == "pending" {
                        job.state = "success".into();
                        job.description = "completed · success".into();
                    }
                }
            }
            self.repository_view
                .check_refresh_at
                .insert(key, Instant::now());
            self.set_status(tr("Demo: checks refreshed locally."), false);
            return;
        }
        let previous = self
            .repository_view
            .pull_checks
            .get(&key)
            .map(|checks| {
                checks
                    .iter()
                    .map(|check| (check.name.clone(), check.state.clone()))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        self.repository_view
            .check_previous
            .insert(key.clone(), previous);
        self.repository_view.pull_checks.remove(&key);
        self.repository_view.pull_checks_errors.remove(&key);
        self.repository_view
            .pull_checks_loading
            .retain(|id| id != &key);
        self.repository_view.pull_jobs.remove(&key);
        self.repository_view.pull_jobs_errors.remove(&key);
        self.repository_view
            .pull_jobs_loading
            .retain(|id| id != &key);
        self.repository_view.check_logs.remove(&key);
        self.repository_view.check_logs_errors.remove(&key);
        self.repository_view
            .check_refresh_at
            .insert(key, Instant::now());
        self.ensure_pull_checks(account_id, repo, number);
        self.ensure_pull_jobs(account_id, repo, number);
    }

    /// Refresh pending checks periodically while the pull request is open.
    pub fn auto_refresh_pull_checks(&mut self, account_id: &str, repo: &str, number: u64) {
        if self.is_demo(account_id) {
            return;
        }
        let key = comments_key(account_id, repo, number);
        if self.repository_view.pull_checks_loading.contains(&key)
            || self.repository_view.pull_jobs_loading.contains(&key)
        {
            return;
        }
        let checks_pending = self
            .repository_view
            .pull_checks
            .get(&key)
            .is_some_and(|checks| checks.iter().any(|check| check.state == "pending"));
        let jobs_pending = self
            .repository_view
            .pull_jobs
            .get(&key)
            .is_some_and(|jobs| jobs.iter().any(|job| job.state == "pending"));
        if !checks_pending && !jobs_pending {
            return;
        }
        let due = self
            .repository_view
            .check_refresh_at
            .get(&key)
            .is_none_or(|last| last.elapsed() >= Duration::from_secs(30));
        if due {
            self.refresh_pull_checks(account_id, repo, number);
        }
    }

    fn ensure_issue_meta(&mut self, account_id: &str, repo: &str, number: u64) {
        let key = comments_key(account_id, repo, number);
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == account_id)
        else {
            return;
        };
        let demo = self.is_demo(&account.id);
        let reactions_loaded = self.repository_view.reactions.contains_key(&key)
            || self.repository_view.reactions_loading.contains(&key)
            || self.repository_view.reactions_unavailable.contains(&key)
            || self.repository_view.reactions_errors.contains_key(&key);
        if !reactions_loaded {
            if demo {
                self.repository_view.reactions.insert(
                    key.clone(),
                    vec![
                        Reaction {
                            content: "+1".into(),
                            count: 2,
                            reacted: false,
                        },
                        Reaction {
                            content: "heart".into(),
                            count: 1,
                            reacted: false,
                        },
                    ],
                );
            } else {
                let supported = self
                    .registry
                    .get(&account.forge)
                    .is_some_and(|adapter| adapter.supports_reactions());
                if supported {
                    self.repository_view.reactions_loading.push(key.clone());
                    self.worker.send(Command::LoadReactions {
                        account: account.clone(),
                        repo: repo.to_owned(),
                        number,
                    });
                } else {
                    self.repository_view
                        .reactions_unavailable
                        .insert(key.clone());
                }
            }
        }
        if !self.repository_view.subscription.contains_key(&key)
            && !self.repository_view.subscription_loading.contains(&key)
        {
            if demo {
                self.repository_view.subscription.insert(key, Some(false));
            } else {
                self.repository_view.subscription_loading.push(key);
                self.worker.send(Command::LoadSubscription {
                    account,
                    repo: repo.to_owned(),
                    number,
                });
            }
        }
    }

    pub fn apply_reactions_loaded(&mut self, key: String, result: Result<Vec<Reaction>, String>) {
        self.repository_view
            .reactions_loading
            .retain(|id| id != &key);
        match result {
            Ok(reactions) => {
                self.repository_view.reactions_errors.remove(&key);
                self.repository_view.reactions.insert(key, reactions);
            }
            Err(err) => {
                self.repository_view.reactions_errors.insert(key, err);
            }
        }
    }

    pub fn apply_reaction_toggled(&mut self, key: String, result: Result<(), String>) {
        self.repository_view.reaction_busy = false;
        match result {
            Ok(()) => {
                self.repository_view.reactions.remove(&key);
                self.repository_view.reactions_errors.remove(&key);
                self.repository_view
                    .reactions_loading
                    .retain(|id| id != &key);
            }
            Err(err) => self.set_status(format!("Could not update reaction: {err}"), true),
        }
    }

    pub fn apply_subscription_loaded(&mut self, key: String, result: Result<Option<bool>, String>) {
        self.repository_view
            .subscription_loading
            .retain(|id| id != &key);
        let value = result.unwrap_or(None);
        self.repository_view.subscription.insert(key, value);
    }

    pub fn apply_subscription_updated(
        &mut self,
        key: String,
        subscribed: bool,
        result: Result<(), String>,
    ) {
        self.repository_view.reaction_busy = false;
        match result {
            Ok(()) => {
                self.repository_view
                    .subscription
                    .insert(key, Some(subscribed));
                self.set_status(
                    if subscribed {
                        "Subscribed to this conversation."
                    } else {
                        "Unsubscribed from this conversation."
                    },
                    false,
                );
            }
            Err(err) => self.set_status(format!("Could not update subscription: {err}"), true),
        }
    }

    pub fn toggle_reaction(
        &mut self,
        account_id: &str,
        repo: &str,
        number: u64,
        content: &str,
        active: bool,
    ) {
        let key = comments_key(account_id, repo, number);
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == account_id)
        else {
            return;
        };
        if self.is_demo(&account.id) {
            if let Some(reactions) = self.repository_view.reactions.get_mut(&key)
                && let Some(reaction) = reactions.iter_mut().find(|r| r.content == content)
            {
                reaction.reacted = active;
                reaction.count = if active {
                    reaction.count.saturating_add(1)
                } else {
                    reaction.count.saturating_sub(1)
                };
            }
            return;
        }
        self.repository_view.reaction_busy = true;
        self.worker.send(Command::ToggleReaction {
            account,
            repo: repo.to_owned(),
            number,
            content: content.to_owned(),
            active,
        });
    }

    pub fn toggle_subscription(
        &mut self,
        account_id: &str,
        repo: &str,
        number: u64,
        subscribed: bool,
    ) {
        let key = comments_key(account_id, repo, number);
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == account_id)
        else {
            return;
        };
        if self.is_demo(&account.id) {
            self.repository_view
                .subscription
                .insert(key, Some(subscribed));
            self.set_status(
                if subscribed {
                    "Demo: subscribed locally."
                } else {
                    "Demo: unsubscribed locally."
                },
                false,
            );
            return;
        }
        self.repository_view.reaction_busy = true;
        self.worker.send(Command::SetSubscription {
            account,
            repo: repo.to_owned(),
            number,
            subscribed,
        });
    }

    pub fn submit_thread_reply(&mut self, account_id: &str, repo: &str, number: u64) {
        let Some((thread_id, form_body)) = self.repository_view.thread_reply_form.clone() else {
            return;
        };
        let body = form_body.trim().to_owned();
        if body.is_empty() {
            self.set_status(tr("Write a reply first."), true);
            return;
        }
        let key = comments_key(account_id, repo, number);
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == account_id)
        else {
            return;
        };
        if self.is_demo(&account.id) {
            if let Some(threads) = self.repository_view.review_threads.get_mut(&key)
                && let Some(thread) = threads.iter_mut().find(|thread| thread.id == thread_id)
            {
                thread.comments.push(ReviewThreadComment {
                    id: format!(
                        "demo-comment:{}",
                        Utc::now().timestamp_nanos_opt().unwrap_or_default()
                    ),
                    author: account.username.clone(),
                    avatar_url: None,
                    body,
                    created_at: Some(Utc::now()),
                });
            }
            self.repository_view.thread_reply_form = None;
            self.set_status("Demo: reply added locally.", false);
            return;
        }
        self.repository_view.thread_action_busy = true;
        self.worker.send(Command::ReplyReviewThread {
            account,
            repo: repo.to_owned(),
            number,
            thread_id,
            body,
        });
    }

    pub fn submit_thread_comment_edit(&mut self, account_id: &str, repo: &str, number: u64) {
        let Some((comment_id, form_body)) = self.repository_view.thread_comment_edit.clone() else {
            return;
        };
        let body = form_body.trim().to_owned();
        if body.is_empty() {
            self.set_status(tr("Comment text cannot be empty."), true);
            return;
        }
        let key = comments_key(account_id, repo, number);
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == account_id)
        else {
            return;
        };
        if self.is_demo(&account.id) {
            if let Some(threads) = self.repository_view.review_threads.get_mut(&key) {
                for thread in threads.iter_mut() {
                    for comment in thread.comments.iter_mut() {
                        if comment.id == comment_id {
                            comment.body = body.clone();
                        }
                    }
                }
            }
            self.repository_view.thread_comment_edit = None;
            self.set_status("Demo: comment updated locally.", false);
            return;
        }
        self.repository_view.thread_action_busy = true;
        self.worker.send(Command::EditReviewComment {
            account,
            repo: repo.to_owned(),
            number,
            comment_id,
            body,
        });
    }

    pub fn apply_thread_reply(&mut self, key: String, result: Result<(), String>) {
        self.repository_view.thread_action_busy = false;
        match result {
            Ok(()) => {
                self.repository_view.thread_reply_form = None;
                self.repository_view.review_threads.remove(&key);
                self.repository_view.review_threads_errors.remove(&key);
                self.set_status("Reply posted.", false);
            }
            Err(err) => self.set_status(format!("Could not reply: {err}"), true),
        }
    }

    pub fn apply_thread_comment_edit(&mut self, key: String, result: Result<(), String>) {
        self.repository_view.thread_action_busy = false;
        match result {
            Ok(()) => {
                self.repository_view.thread_comment_edit = None;
                self.repository_view.review_threads.remove(&key);
                self.repository_view.review_threads_errors.remove(&key);
                self.set_status("Comment updated.", false);
            }
            Err(err) => self.set_status(format!("Could not edit comment: {err}"), true),
        }
    }

    pub fn load_check_logs(&mut self, account_id: &str, repo: &str, number: u64) {
        let key = comments_key(account_id, repo, number);
        if self.repository_view.check_logs_loading.contains(&key) {
            return;
        }
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == account_id)
        else {
            return;
        };
        if self.is_demo(&account.id) {
            self.repository_view.check_logs.insert(
                key,
                "== build ==\n[ok] all checks passed\n== lint ==\n[ok] clippy clean\n".into(),
            );
            return;
        }
        self.repository_view.check_logs_errors.remove(&key);
        self.repository_view.check_logs_loading.push(key);
        self.worker.send(Command::LoadCheckLogs {
            account,
            repo: repo.to_owned(),
            number,
        });
    }

    fn ensure_pull_jobs(&mut self, account_id: &str, repo: &str, number: u64) {
        let key = comments_key(account_id, repo, number);
        if self.repository_view.pull_jobs.contains_key(&key)
            || self.repository_view.pull_jobs_loading.contains(&key)
            || self.repository_view.pull_jobs_errors.contains_key(&key)
        {
            return;
        }
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == account_id)
        else {
            return;
        };
        if self.is_demo(&account.id) {
            self.repository_view.pull_jobs.insert(
                key,
                vec![
                    CiJob {
                        id: "demo-build".into(),
                        name: "build".into(),
                        state: "success".into(),
                        description: "completed · success".into(),
                        url: None,
                    },
                    CiJob {
                        id: "demo-lint".into(),
                        name: "lint".into(),
                        state: "pending".into(),
                        description: "in_progress".into(),
                        url: None,
                    },
                ],
            );
            return;
        }
        self.repository_view.pull_jobs_loading.push(key);
        self.worker.send(Command::LoadPullJobs {
            account,
            repo: repo.to_owned(),
            number,
        });
    }

    pub fn apply_pull_jobs(&mut self, key: String, result: Result<Vec<CiJob>, String>) {
        self.repository_view
            .pull_jobs_loading
            .retain(|id| id != &key);
        match result {
            Ok(jobs) => {
                self.repository_view.pull_jobs_errors.remove(&key);
                self.repository_view.pull_jobs.insert(key, jobs);
            }
            Err(err) => {
                self.repository_view.pull_jobs_errors.insert(key, err);
            }
        }
    }

    pub fn rerun_checks(&mut self, account_id: &str, repo: &str, number: u64) {
        let key = comments_key(account_id, repo, number);
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == account_id)
        else {
            return;
        };
        if self.is_demo(&account.id) {
            if let Some(jobs) = self.repository_view.pull_jobs.get_mut(&key) {
                for job in jobs {
                    if job.state == "failure" {
                        job.state = "pending".into();
                    }
                }
            }
            self.set_status("Demo: failed jobs re-run locally.", false);
            return;
        }
        self.repository_view.ci_action_busy = true;
        self.worker.send(Command::RerunChecks {
            account,
            repo: repo.to_owned(),
            number,
        });
        self.set_status(tr("Re-running failed checks..."), false);
    }

    pub fn cancel_checks(&mut self, account_id: &str, repo: &str, number: u64) {
        let key = comments_key(account_id, repo, number);
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == account_id)
        else {
            return;
        };
        if self.is_demo(&account.id) {
            if let Some(jobs) = self.repository_view.pull_jobs.get_mut(&key) {
                for job in jobs {
                    if job.state == "pending" {
                        job.state = "cancelled".into();
                    }
                }
            }
            self.set_status("Demo: running jobs cancelled locally.", false);
            return;
        }
        self.repository_view.ci_action_busy = true;
        self.worker.send(Command::CancelChecks {
            account,
            repo: repo.to_owned(),
            number,
        });
        self.set_status(tr("Cancelling running checks..."), false);
    }

    pub fn apply_ci_action(&mut self, key: String, result: Result<(), String>) {
        self.repository_view.ci_action_busy = false;
        match result {
            Ok(()) => {
                self.repository_view.pull_checks.remove(&key);
                self.repository_view.pull_checks_errors.remove(&key);
                self.repository_view
                    .pull_checks_loading
                    .retain(|id| id != &key);
                self.repository_view.pull_jobs.remove(&key);
                self.repository_view.pull_jobs_errors.remove(&key);
                self.repository_view
                    .pull_jobs_loading
                    .retain(|id| id != &key);
                self.repository_view.check_logs.remove(&key);
                self.repository_view.check_logs_errors.remove(&key);
                self.set_status(tr("CI action triggered."), false);
            }
            Err(err) => self.set_status(format!("CI action failed: {err}"), true),
        }
    }

    pub fn apply_check_logs(&mut self, key: String, result: Result<String, String>) {
        self.repository_view
            .check_logs_loading
            .retain(|id| id != &key);
        match result {
            Ok(logs) => {
                self.repository_view.check_logs_errors.remove(&key);
                self.repository_view.check_logs.insert(key, logs);
            }
            Err(err) => {
                self.repository_view.check_logs_errors.insert(key, err);
            }
        }
    }

    fn ensure_review_threads(&mut self, account_id: &str, repo: &str, number: u64) {
        let key = comments_key(account_id, repo, number);
        if self.repository_view.review_threads.contains_key(&key)
            || self.repository_view.review_threads_loading.contains(&key)
            || self
                .repository_view
                .review_threads_errors
                .contains_key(&key)
        {
            return;
        }
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == account_id)
        else {
            return;
        };
        if self.is_demo(&account.id) {
            self.repository_view.review_threads.insert(
                key,
                vec![ReviewThread {
                    id: "demo-thread-1".into(),
                    path: "src/main.rs".into(),
                    line: Some(12),
                    resolved: Some(false),
                    resolvable: true,
                    comments: vec![ReviewThreadComment {
                        id: "demo-comment-1".into(),
                        author: "devon".into(),
                        avatar_url: None,
                        body: "Should this case handle errors too?".into(),
                        created_at: Some(Utc::now() - chrono::Duration::hours(2)),
                    }],
                }],
            );
            return;
        }
        self.repository_view.review_threads_loading.push(key);
        self.worker.send(Command::LoadReviewThreads {
            account,
            repo: repo.to_owned(),
            number,
        });
    }

    pub fn apply_review_threads(
        &mut self,
        key: String,
        _number: u64,
        result: Result<Vec<ReviewThread>, String>,
    ) {
        self.repository_view
            .review_threads_loading
            .retain(|id| id != &key);
        match result {
            Ok(threads) => {
                self.repository_view.review_threads_errors.remove(&key);
                self.repository_view.review_threads.insert(key, threads);
            }
            Err(err) => {
                self.repository_view.review_threads_errors.insert(key, err);
            }
        }
    }

    pub fn apply_review_thread_resolved(
        &mut self,
        key: String,
        thread_id: String,
        resolved: bool,
        result: Result<(), String>,
    ) {
        self.repository_view.review_thread_busy = false;
        match result {
            Ok(()) => {
                if let Some(threads) = self.repository_view.review_threads.get_mut(&key)
                    && let Some(thread) = threads.iter_mut().find(|thread| thread.id == thread_id)
                {
                    thread.resolved = Some(resolved);
                }
                self.set_status(
                    if resolved {
                        "Review thread resolved."
                    } else {
                        "Review thread reopened."
                    },
                    false,
                );
            }
            Err(err) => self.set_status(tr_fmt!("Could not update review thread: {}", err), true),
        }
    }

    pub fn toggle_review_thread(
        &mut self,
        account_id: &str,
        repo: &str,
        number: u64,
        thread_id: &str,
        resolved: bool,
    ) {
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == account_id)
        else {
            return;
        };
        let key = comments_key(account_id, repo, number);
        if self.is_demo(&account.id) {
            if let Some(threads) = self.repository_view.review_threads.get_mut(&key)
                && let Some(thread) = threads.iter_mut().find(|thread| thread.id == thread_id)
            {
                thread.resolved = Some(resolved);
            }
            self.set_status(
                if resolved {
                    "Demo: thread resolved locally."
                } else {
                    "Demo: thread reopened locally."
                },
                false,
            );
            return;
        }
        self.repository_view.review_thread_busy = true;
        self.worker.send(Command::ResolveReviewThread {
            account,
            repo: repo.to_owned(),
            number,
            thread_id: thread_id.to_owned(),
            resolved,
        });
        self.set_status(tr("Updating review thread..."), false);
    }

    fn ensure_repo_flags(&mut self, key: &str) {
        if self.repository_view.repo_flags.contains_key(key)
            || self
                .repository_view
                .repo_flags_loading
                .iter()
                .any(|k| k == key)
        {
            return;
        }
        let Some(selection) = self.repository_view.selection.clone() else {
            return;
        };
        if repo_items_key(&selection.account_id, &selection.full_name) != key {
            return;
        }
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == selection.account_id)
        else {
            return;
        };
        if self.is_demo(&account.id) {
            self.repository_view
                .repo_flags
                .insert(key.to_owned(), RepoFlags::default());
            return;
        }
        self.repository_view.repo_flags_loading.push(key.to_owned());
        self.worker.send(Command::LoadRepoFlags {
            account,
            repo: selection.full_name,
        });
    }

    pub fn apply_repo_flags(&mut self, key: String, result: Result<RepoFlags, String>) {
        self.repository_view
            .repo_flags_loading
            .retain(|id| id != &key);
        let flags = result.unwrap_or_default();
        self.repository_view.repo_flags.insert(key, flags);
    }

    pub fn toggle_star(&mut self, key: &str) {
        let Some(flags) = self.repository_view.repo_flags.get(key).copied() else {
            return;
        };
        let target = !flags.starred;
        let Some(selection) = self.repository_view.selection.clone() else {
            return;
        };
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == selection.account_id)
        else {
            return;
        };
        if self.is_demo(&account.id) {
            self.repository_view.repo_flags.insert(
                key.to_owned(),
                RepoFlags {
                    starred: target,
                    ..flags
                },
            );
            if let Some(repo) = self.workspaces.get_mut(&account.id).and_then(|ws| {
                ws.repos
                    .iter_mut()
                    .find(|r| r.full_name == selection.full_name)
            }) {
                repo.stars = if target {
                    repo.stars.saturating_add(1)
                } else {
                    repo.stars.saturating_sub(1)
                };
            }
            self.invalidate_combined_cache();
            self.set_status(
                if target {
                    "Demo: starred locally."
                } else {
                    "Demo: unstarred locally."
                },
                false,
            );
            return;
        }
        self.repository_view.repo_flags_busy = true;
        self.worker.send(Command::SetRepoStarred {
            account,
            repo: selection.full_name,
            starred: target,
        });
        self.set_status(tr("Updating star..."), false);
    }

    pub fn apply_repo_starred(&mut self, key: String, starred: bool, result: Result<(), String>) {
        self.repository_view.repo_flags_busy = false;
        match result {
            Ok(()) => {
                let mut flags = self
                    .repository_view
                    .repo_flags
                    .get(&key)
                    .copied()
                    .unwrap_or_default();
                let changed = flags.starred != starred;
                flags.starred = starred;
                self.repository_view.repo_flags.insert(key, flags);
                if changed
                    && let Some(selection) = self.repository_view.selection.clone()
                    && let Some(repo) =
                        self.workspaces
                            .get_mut(&selection.account_id)
                            .and_then(|ws| {
                                ws.repos
                                    .iter_mut()
                                    .find(|r| r.full_name == selection.full_name)
                            })
                {
                    repo.stars = if starred {
                        repo.stars.saturating_add(1)
                    } else {
                        repo.stars.saturating_sub(1)
                    };
                }
                self.invalidate_combined_cache();
                self.set_status(
                    if starred {
                        "Repository starred."
                    } else {
                        "Star removed."
                    },
                    false,
                );
            }
            Err(err) => self.set_status(tr_fmt!("Could not update star: {}", err), true),
        }
    }

    pub fn toggle_watch(&mut self, key: &str) {
        let Some(flags) = self.repository_view.repo_flags.get(key).copied() else {
            return;
        };
        let target = !flags.watched;
        let Some(selection) = self.repository_view.selection.clone() else {
            return;
        };
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == selection.account_id)
        else {
            return;
        };
        if self.is_demo(&account.id) {
            self.repository_view.repo_flags.insert(
                key.to_owned(),
                RepoFlags {
                    watched: target,
                    ..flags
                },
            );
            self.set_status(
                if target {
                    "Demo: watching locally."
                } else {
                    "Demo: stopped watching locally."
                },
                false,
            );
            return;
        }
        self.repository_view.repo_flags_busy = true;
        self.worker.send(Command::SetRepoWatched {
            account,
            repo: selection.full_name,
            watched: target,
        });
        self.set_status(tr("Updating watch..."), false);
    }

    pub fn apply_repo_watched(&mut self, key: String, watched: bool, result: Result<(), String>) {
        self.repository_view.repo_flags_busy = false;
        match result {
            Ok(()) => {
                let mut flags = self
                    .repository_view
                    .repo_flags
                    .get(&key)
                    .copied()
                    .unwrap_or_default();
                flags.watched = watched;
                self.repository_view.repo_flags.insert(key, flags);
                self.set_status(
                    if watched {
                        "Watching repository."
                    } else {
                        "Stopped watching repository."
                    },
                    false,
                );
            }
            Err(err) => self.set_status(tr_fmt!("Could not update watch: {}", err), true),
        }
    }

    pub(super) fn mention_candidates(
        &mut self,
        account_id: &str,
        repo: &str,
        number: Option<u64>,
    ) -> Vec<String> {
        self.ensure_assignees(account_id, repo);
        let repo_key = repo_items_key(account_id, repo);
        let mut names = Vec::new();
        if let Some(assignees) = self.repository_view.assignees.get(&repo_key) {
            for name in assignees {
                add_mention(&mut names, name);
            }
        }
        if let Some(number) = number {
            let item_key = comments_key(account_id, repo, number);
            if let Some(issue) = self
                .repository_view
                .issues
                .get(&repo_key)
                .and_then(|items| items.iter().find(|item| item.number == number))
            {
                add_mention(&mut names, &issue.author);
                for name in &issue.assignees {
                    add_mention(&mut names, name);
                }
            }
            if let Some(pull) = self
                .repository_view
                .pulls
                .get(&repo_key)
                .and_then(|items| items.iter().find(|item| item.number == number))
            {
                add_mention(&mut names, &pull.author);
                for name in &pull.assignees {
                    add_mention(&mut names, name);
                }
            }
            if let Some(comments) = self.repository_view.comments.get(&item_key) {
                for comment in comments {
                    add_mention(&mut names, &comment.author);
                }
            }
            if let Some(events) = self.repository_view.timelines.get(&item_key) {
                for event in events {
                    add_mention(&mut names, &event.actor);
                }
            }
            if let Some(reviewers) = self.repository_view.pull_reviewers.get(&item_key) {
                for name in reviewers {
                    add_mention(&mut names, name);
                }
            }
        }
        names.sort_by_key(|name| name.to_ascii_lowercase());
        names.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        names
    }

    pub fn open_repo_settings(&mut self) {
        let Some(selection) = self.repository_view.selection.clone() else {
            return;
        };
        let Some(repo) = self.find_repo(&selection.account_id, &selection.full_name) else {
            return;
        };
        self.repository_view.settings_description = repo.description.clone().unwrap_or_default();
        self.repository_view.settings_homepage = repo.homepage.clone().unwrap_or_default();
        self.repository_view.settings_topics = repo.topics.join(", ");
        self.repository_view.settings_default_branch = repo.default_branch.clone();
        self.repository_view.settings_new_name = selection
            .full_name
            .rsplit('/')
            .next()
            .unwrap_or(selection.full_name.as_str())
            .to_owned();
        self.repository_view.settings_new_owner.clear();
        self.repository_view.settings_archived = repo.archived;
        self.repository_view.repo_settings_open = true;
        self.repository_view.settings_owners.clear();
        self.repository_view.settings_owners_error = None;
        self.repository_view.settings_owners_account = selection.account_id.clone();
        self.repository_view.settings_owners_loading = false;
        if !self.is_demo(&selection.account_id)
            && let Some(account) = self
                .all_accounts()
                .into_iter()
                .find(|account| account.id == selection.account_id)
        {
            self.repository_view.settings_owners_loading = true;
            self.worker.send(Command::LoadRepoOwners { account });
        }
    }

    fn retry_repo_settings_owners(&mut self, account_id: &str) {
        self.repository_view.settings_owners_error = None;
        if self.is_demo(account_id) {
            self.repository_view.settings_owners_loading = false;
            return;
        }
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == account_id)
        else {
            return;
        };
        self.repository_view.settings_owners_account = account_id.to_owned();
        self.repository_view.settings_owners_loading = true;
        self.worker.send(Command::LoadRepoOwners { account });
    }

    pub fn save_repo_settings(&mut self, account_id: &str, repo_name: &str) {
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == account_id)
        else {
            return;
        };
        let topics: Vec<String> = self
            .repository_view
            .settings_topics
            .split(|ch: char| ch == ',' || ch.is_whitespace())
            .map(str::trim)
            .filter(|topic| !topic.is_empty())
            .map(|topic| topic.trim_start_matches('#').to_lowercase())
            .collect();
        let current_name = repo_name.rsplit('/').next().unwrap_or(repo_name);
        let current_owner = repo_name
            .rsplit_once('/')
            .map(|(owner, _)| owner)
            .unwrap_or_default();
        let requested_name = self.repository_view.settings_new_name.trim().to_owned();
        let requested_owner = self.repository_view.settings_new_owner.trim().to_owned();
        let update = crate::model::RepoSettingsUpdate {
            description: Some(self.repository_view.settings_description.trim().to_owned()),
            homepage: Some(self.repository_view.settings_homepage.trim().to_owned()),
            topics,
            archived: Some(self.repository_view.settings_archived),
            default_branch: Some(
                self.repository_view
                    .settings_default_branch
                    .trim()
                    .to_owned(),
            ),
            new_name: (!requested_name.is_empty() && requested_name != current_name)
                .then_some(requested_name),
            new_owner: (!requested_owner.is_empty()
                && !requested_owner.eq_ignore_ascii_case(current_owner))
            .then_some(requested_owner),
        };
        if self.is_demo(&account.id) {
            let mut renamed_to = None;
            if let Some(workspace) = self.workspaces.get_mut(account_id)
                && let Some(repo) = workspace
                    .repos
                    .iter_mut()
                    .find(|r| r.full_name == repo_name)
            {
                repo.description = update.description.clone().filter(|value| !value.is_empty());
                repo.homepage = update.homepage.clone().filter(|value| !value.is_empty());
                repo.topics = update.topics.clone();
                repo.archived = update.archived.unwrap_or(false);
                if let Some(branch) = update.default_branch.clone().filter(|b| !b.is_empty()) {
                    repo.default_branch = branch;
                }
                if let Some(name) = update.new_name.clone() {
                    let owner = update
                        .new_owner
                        .clone()
                        .unwrap_or_else(|| current_owner.to_owned());
                    repo.full_name = format!("{owner}/{name}");
                    renamed_to = Some(repo.full_name.clone());
                } else if let Some(owner) = update.new_owner.clone() {
                    repo.full_name = format!("{owner}/{current_name}");
                    renamed_to = Some(repo.full_name.clone());
                }
            }
            if let Some(new_name) = renamed_to {
                self.apply_repo_rename_state(account_id, repo_name, &new_name);
            }
            self.invalidate_combined_cache();
            self.repository_view.repo_settings_open = false;
            self.set_status(tr("Demo: repository settings updated locally."), false);
            return;
        }
        self.repository_view.settings_busy = true;
        self.worker.send(Command::UpdateRepoSettings {
            account,
            repo: repo_name.to_owned(),
            update,
        });
        self.set_status(tr("Saving repository settings..."), false);
    }

    fn apply_repo_rename_state(&mut self, account_id: &str, old_name: &str, new_name: &str) {
        if let Some(selection) = self.repository_view.selection.as_mut()
            && selection.account_id == account_id
            && selection.full_name == old_name
        {
            selection.full_name = new_name.to_owned();
        }
        let old_key = repo_items_key(account_id, old_name);
        let new_key = repo_items_key(account_id, new_name);
        if let Some(repo) = self.tracked_repo_cache.remove(&old_key) {
            self.tracked_repo_cache.insert(new_key, repo);
        }
        for tracked in &mut self.config.ui.tracked_repos {
            if tracked.account_id == account_id && tracked.full_name == old_name {
                tracked.full_name = new_name.to_owned();
            }
        }
        for link in &mut self.config.ui.local_repo_links {
            if link.account_id == account_id && link.full_name == old_name {
                link.full_name = new_name.to_owned();
            }
        }
        self.save_config();
    }

    pub fn apply_repo_settings_updated(
        &mut self,
        account_id: String,
        repo_name: String,
        result: Result<crate::model::Repo, String>,
    ) {
        self.repository_view.settings_busy = false;
        match result {
            Ok(updated) => {
                if let Some(workspace) = self.workspaces.get_mut(&account_id)
                    && let Some(repo) = workspace
                        .repos
                        .iter_mut()
                        .find(|repo| repo.full_name == repo_name)
                {
                    *repo = updated.clone();
                }
                let old_key = repo_items_key(&account_id, &repo_name);
                let was_tracked = self.tracked_repo_cache.contains_key(&old_key);
                if updated.full_name != repo_name {
                    self.apply_repo_rename_state(&account_id, &repo_name, &updated.full_name);
                }
                let new_key = repo_items_key(&account_id, &updated.full_name);
                if was_tracked {
                    self.tracked_repo_cache.insert(new_key, updated.clone());
                }
                self.invalidate_combined_cache();
                self.repository_view.repo_settings_open = false;
                self.set_status(tr("Repository settings saved."), false);
            }
            Err(err) => {
                self.set_status(tr_fmt!("Failed to save repository settings: {}", err), true)
            }
        }
    }

    pub fn fork_repository(&mut self, key: &str) {
        let Some(selection) = self.repository_view.selection.clone() else {
            return;
        };
        if repo_items_key(&selection.account_id, &selection.full_name) != key {
            return;
        }
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == selection.account_id)
        else {
            return;
        };
        if self.is_demo(&account.id) {
            self.set_status(tr("Demo: forking is unavailable offline."), false);
            return;
        }
        self.repository_view.repo_flags_busy = true;
        self.worker.send(Command::ForkRepo {
            account,
            repo: selection.full_name,
        });
        self.set_status(tr("Forking repository..."), false);
    }

    pub fn apply_repo_forked(
        &mut self,
        account_id: String,
        repo: String,
        result: Result<crate::model::Repo, String>,
    ) {
        self.repository_view.repo_flags_busy = false;
        match result {
            Ok(fork) => {
                if let Some(workspace) = self.workspaces.get_mut(&account_id)
                    && !workspace
                        .repos
                        .iter()
                        .any(|r| r.full_name == fork.full_name)
                {
                    workspace.repos.push(fork.clone());
                }
                self.invalidate_combined_cache();
                self.set_status(tr_fmt!("Forked {} to {}.", repo, fork.full_name), false);
                self.open_repository(&account_id, &fork.full_name);
            }
            Err(err) => self.set_status(tr_fmt!("Could not fork repository: {}", err), true),
        }
    }

    pub fn delete_repository(&mut self, key: &str) {
        let Some(selection) = self.repository_view.selection.clone() else {
            return;
        };
        if repo_items_key(&selection.account_id, &selection.full_name) != key {
            return;
        }
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == selection.account_id)
        else {
            return;
        };
        if self.is_demo(&account.id) {
            if let Some(workspace) = self.workspaces.get_mut(&account.id) {
                workspace
                    .repos
                    .retain(|repo| repo.full_name != selection.full_name);
            }
            self.config
                .ui
                .tracked_repos
                .retain(|t| !(t.account_id == account.id && t.full_name == selection.full_name));
            self.invalidate_combined_cache();
            self.repository_view.delete_repo_confirm = false;
            self.set_status(tr("Demo: repository removed locally."), false);
            self.go_back();
            return;
        }
        self.repository_view.repo_flags_busy = true;
        self.worker.send(Command::DeleteRepo {
            account,
            repo: selection.full_name,
        });
        self.set_status(tr("Deleting repository..."), true);
    }

    pub fn apply_repo_deleted_event(
        &mut self,
        account_id: String,
        repo: String,
        result: Result<(), String>,
    ) {
        self.repository_view.repo_flags_busy = false;
        match result {
            Ok(()) => {
                if let Some(workspace) = self.workspaces.get_mut(&account_id) {
                    workspace.repos.retain(|r| r.full_name != repo);
                }
                self.config.ui.tracked_repos.retain(|tracked| {
                    !(tracked.account_id == account_id && tracked.full_name == repo)
                });
                self.save_config();
                self.invalidate_combined_cache();
                self.repository_view.delete_repo_confirm = false;
                let is_current = self
                    .repository_view
                    .selection
                    .as_ref()
                    .is_some_and(|s| s.account_id == account_id && s.full_name == repo);
                if is_current {
                    self.repository_view.selection = None;
                    self.go_back();
                }
                self.set_status(tr_fmt!("Repository {} deleted.", repo), false);
            }
            Err(err) => self.set_status(tr_fmt!("Could not delete repository: {}", err), true),
        }
    }

    pub fn open_release_form(&mut self, release: Option<&RepoRelease>) {
        self.repository_view.release_form = Some(match release {
            Some(release) => ReleaseForm {
                editing_id: Some(release.id.clone()),
                tag: release.tag.clone(),
                name: release.name.clone(),
                body: release.body.clone().unwrap_or_default(),
                prerelease: release.prerelease,
            },
            None => ReleaseForm::default(),
        });
        self.repository_view.release_delete_confirm = None;
        self.repository_view.release_asset_target = None;
    }

    pub fn submit_release_form(&mut self, key: &str) {
        let Some(form) = self.repository_view.release_form.clone() else {
            return;
        };
        let tag = form.tag.trim().to_owned();
        if tag.is_empty() {
            self.set_status(tr("Enter a release tag (for example v1.0.0)."), true);
            return;
        }
        let name = if form.name.trim().is_empty() {
            tag.clone()
        } else {
            form.name.trim().to_owned()
        };
        let body = form.body.trim().to_owned();
        let Some(selection) = self.repository_view.selection.clone() else {
            return;
        };
        if repo_items_key(&selection.account_id, &selection.full_name) != key {
            return;
        }
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == selection.account_id)
        else {
            return;
        };
        if self.is_demo(&account.id) {
            let releases = self
                .repository_view
                .releases
                .entry(key.to_owned())
                .or_default();
            if let Some(editing_id) = &form.editing_id
                && let Some(existing) = releases.iter_mut().find(|r| &r.id == editing_id)
            {
                existing.tag = tag;
                existing.name = name;
                existing.body = (!body.is_empty()).then_some(body);
                existing.prerelease = form.prerelease;
            } else {
                let id = tr_fmt!(
                    "demo-release:{}",
                    Utc::now().timestamp_nanos_opt().unwrap_or_default()
                );
                releases.insert(
                    0,
                    RepoRelease {
                        id,
                        html_url: Some(tr_fmt!(
                            "{}/{}/releases",
                            account.web_base(),
                            selection.full_name
                        )),
                        tag,
                        name,
                        body: (!body.is_empty()).then_some(body),
                        published_at: Some(Utc::now()),
                        prerelease: form.prerelease,
                        assets: Vec::new(),
                        source_zip: None,
                        source_tar: None,
                    },
                );
            }
            self.repository_view.release_form = None;
            self.set_status(tr("Demo: release saved locally."), false);
            return;
        }
        self.repository_view.release_busy = true;
        if let Some(editing_id) = form.editing_id.clone() {
            self.worker.send(Command::UpdateRelease {
                account,
                repo: selection.full_name,
                release_id: editing_id,
                tag,
                name,
                body,
                prerelease: form.prerelease,
            });
            self.set_status(tr("Saving release..."), false);
        } else {
            self.worker.send(Command::CreateRelease {
                account,
                repo: selection.full_name,
                tag,
                name,
                body,
                prerelease: form.prerelease,
            });
            self.set_status(tr("Publishing release..."), false);
        }
    }

    pub fn delete_release(&mut self, key: &str, release_id: &str) {
        let Some(selection) = self.repository_view.selection.clone() else {
            return;
        };
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == selection.account_id)
        else {
            return;
        };
        if self.is_demo(&account.id) {
            if let Some(releases) = self.repository_view.releases.get_mut(key) {
                releases.retain(|release| release.id != release_id);
            }
            self.repository_view.release_delete_confirm = None;
            self.set_status(tr("Demo: release removed locally."), false);
            return;
        }
        self.repository_view.release_busy = true;
        self.repository_view.release_delete_confirm = None;
        self.worker.send(Command::DeleteRelease {
            account,
            repo: selection.full_name,
            release_id: release_id.to_owned(),
        });
        self.set_status(tr("Deleting release..."), true);
    }

    pub fn upload_release_asset(&mut self, key: &str, release_id: &str) {
        let path = self.repository_view.release_asset_path.trim().to_owned();
        if path.is_empty() {
            self.set_status(tr("Enter the path of the file to attach."), true);
            return;
        }
        let Some(selection) = self.repository_view.selection.clone() else {
            return;
        };
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == selection.account_id)
        else {
            return;
        };
        if self.is_demo(&account.id) {
            let asset_name = std::path::Path::new(&path)
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("asset.bin")
                .to_owned();
            if let Some(releases) = self.repository_view.releases.get_mut(key)
                && let Some(release) = releases.iter_mut().find(|r| r.id == release_id)
            {
                release.assets.push(crate::model::ReleaseAsset {
                    name: asset_name,
                    size: 0,
                    download_count: None,
                    download_url: String::new(),
                    digest: None,
                });
            }
            self.repository_view.release_asset_target = None;
            self.repository_view.release_asset_path.clear();
            self.set_status(tr("Demo: asset attached locally (no upload)."), false);
            return;
        }
        self.repository_view.release_busy = true;
        self.worker.send(Command::UploadReleaseAsset {
            account,
            repo: selection.full_name,
            release_id: release_id.to_owned(),
            path,
        });
        self.set_status(tr("Uploading release asset..."), false);
    }

    pub fn apply_release_mutated(&mut self, key: String, result: Result<String, String>) {
        self.repository_view.release_busy = false;
        match result {
            Ok(message) => {
                self.repository_view.release_form = None;
                self.repository_view.release_delete_confirm = None;
                self.repository_view.release_asset_target = None;
                self.repository_view.release_asset_path.clear();
                self.repository_view.releases.remove(&key);
                self.repository_view.release_errors.remove(&key);
                self.repository_view
                    .release_loading
                    .retain(|entry| entry != &key);
                self.set_status(message, false);
            }
            Err(err) => self.set_status(tr_fmt!("Release action failed: {}", err), true),
        }
    }

    fn ensure_repo_browser(&mut self) {
        let Some(selection) = self.repository_view.selection.clone() else {
            return;
        };
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == selection.account_id)
        else {
            return;
        };
        let repo_key = repo_items_key(&selection.account_id, &selection.full_name);
        self.touch_repo_cache(&repo_key);
        if self.repository_view.browser.repo_key.as_deref() != Some(repo_key.as_str()) {
            let default_branch = self
                .find_repo(&selection.account_id, &selection.full_name)
                .map(|repo| repo.default_branch)
                .unwrap_or_default();
            self.repository_view.browser.branch = default_branch;
            self.repository_view.browser.path.clear();
            self.repository_view.browser.overview = None;
            self.repository_view.browser.clear_entry_commits();
            self.repository_view.browser.error = None;
            self.repository_view.browser.loading = false;
            self.repository_view.browser.file_path = None;
            self.repository_view.browser.file = None;
            self.repository_view.browser.file_loading = false;
            self.repository_view.browser.file_error = None;
            self.repository_view.browser.file_raw_loading = false;
            self.repository_view.browser.file_raw_error = None;
            self.repository_view.browser.file_history = None;
            self.repository_view.browser.file_history_loading = false;
            self.repository_view.browser.file_history_error = None;
            self.repository_view.browser.show_file_history = false;
            self.repository_view.file_image = None;
            self.repository_view.file_edit = None;
            self.repository_view.browser.repo_key = Some(repo_key.clone());
        }
        let browser = &self.repository_view.browser;
        let needs_load = browser.overview.is_none() && !browser.loading && browser.error.is_none();
        if !needs_load {
            return;
        }
        let branch = browser.branch.clone();
        let path = browser.path.clone();
        self.repository_view.browser.repo_key = Some(repo_key);
        self.repository_view.browser.error = None;
        if self.is_demo(&account.id) {
            self.repository_view.browser.loading = false;
            self.repository_view.browser.clear_entry_commits();
            self.repository_view.browser.overview = Some(std::sync::Arc::new(demo::repo_overview(
                &account,
                &selection.full_name,
                &branch,
                &path,
            )));
        } else {
            self.repository_view.browser.loading = true;
            self.worker.send(Command::LoadRepoOverview {
                account,
                repo: selection.full_name.clone(),
                branch,
                path,
            });
        }
    }

    pub fn apply_repo_overview(
        &mut self,
        key: String,
        branch: String,
        path: String,
        result: Result<RepoOverview, String>,
    ) {
        let Some(selection) = self.repository_view.selection.clone() else {
            return;
        };
        if repo_items_key(&selection.account_id, &selection.full_name) != key {
            return;
        }
        let browser = &mut self.repository_view.browser;
        let branch_matches = browser.branch.is_empty() || browser.branch == branch;
        if !branch_matches || browser.path != path {
            return;
        }
        browser.loading = false;
        match result {
            Ok(overview) => {
                browser.branch = overview.branch.clone();
                browser.error = None;
                let upstream = overview.upstream.clone();
                browser.entry_commits_loading = false;
                browser.entry_commits_error = None;
                browser.entry_commits_key = None;
                browser.overview = Some(std::sync::Arc::new(overview));
                let mut changed = false;
                if let Some(workspace) = self.workspaces.get_mut(&selection.account_id)
                    && let Some(repo) = workspace
                        .repos
                        .iter_mut()
                        .find(|repo| repo.full_name == selection.full_name)
                    && repo.upstream != upstream
                {
                    repo.upstream = upstream;
                    changed = true;
                }
                if changed {
                    self.invalidate_combined_cache();
                }
            }
            Err(err) => {
                browser.error = Some(err);
                browser.overview = None;
                browser.clear_entry_commits();
            }
        }
    }

    fn ensure_repo_entry_commits(&mut self) {
        let Some(selection) = self.repository_view.selection.clone() else {
            return;
        };
        let Some(overview) = self.repository_view.browser.overview.clone() else {
            return;
        };
        if overview.entries.is_empty() || self.repository_view.browser.entry_commits_loading {
            return;
        }
        let repo_key = repo_items_key(&selection.account_id, &selection.full_name);
        let branch = self.repository_view.browser.branch.clone();
        let path = self.repository_view.browser.path.clone();
        let request_key = format!("{repo_key}|{branch}|{path}");
        if self.repository_view.browser.entry_commits_key.as_deref() == Some(request_key.as_str()) {
            return;
        }
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == selection.account_id)
        else {
            return;
        };
        if self.is_demo(&account.id) {
            self.repository_view.browser.entry_commits_key = Some(request_key);
            return;
        }
        let paths: Vec<String> = overview
            .entries
            .iter()
            .map(|entry| entry.path.clone())
            .collect();
        self.repository_view.browser.entry_commits_loading = true;
        self.repository_view.browser.entry_commits_error = None;
        self.repository_view.browser.entry_commits_key = Some(request_key);
        self.worker.send(Command::LoadRepoEntryCommits {
            account,
            repo: selection.full_name,
            branch,
            path,
            paths,
        });
    }

    pub fn apply_repo_entry_commits(
        &mut self,
        key: String,
        branch: String,
        path: String,
        result: Result<Vec<(String, Option<RepoCommit>)>, String>,
    ) {
        let Some(selection) = self.repository_view.selection.clone() else {
            return;
        };
        if repo_items_key(&selection.account_id, &selection.full_name) != key {
            return;
        }
        let browser = &mut self.repository_view.browser;
        if browser.path != path || (!browser.branch.is_empty() && browser.branch != branch) {
            return;
        }
        browser.entry_commits_loading = false;
        match result {
            Ok(commits) => {
                browser.entry_commits_error = None;
                if let Some(overview) = browser.overview.as_mut() {
                    let overview = std::sync::Arc::make_mut(overview);
                    for (entry_path, commit) in commits {
                        if let Some(entry) = overview
                            .entries
                            .iter_mut()
                            .find(|entry| entry.path == entry_path)
                        {
                            entry.last_commit = commit;
                        }
                    }
                }
            }
            Err(err) => {
                browser.entry_commits_error = Some(err);
            }
        }
    }

    pub fn ensure_repo_releases(&mut self) {
        let Some(selection) = self.repository_view.selection.clone() else {
            return;
        };
        let key = repo_items_key(&selection.account_id, &selection.full_name);
        if self.repository_view.releases.contains_key(&key)
            || self.repository_view.release_loading.contains(&key)
            || self.repository_view.release_errors.contains_key(&key)
        {
            return;
        }
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == selection.account_id)
        else {
            return;
        };
        if self.is_demo(&account.id) {
            let branch = self
                .find_repo(&selection.account_id, &selection.full_name)
                .map(|repo| repo.default_branch)
                .unwrap_or_else(|| "main".into());
            let releases =
                demo::repo_overview(&account, &selection.full_name, &branch, "").releases;
            self.repository_view.releases.insert(key, releases);
            return;
        }
        self.repository_view.release_loading.push(key);
        self.worker.send(Command::LoadReleases {
            account,
            repo: selection.full_name,
        });
    }

    pub fn apply_repo_releases(&mut self, key: String, result: Result<Vec<RepoRelease>, String>) {
        self.repository_view
            .release_loading
            .retain(|entry| entry != &key);
        match result {
            Ok(releases) => {
                self.repository_view.release_errors.remove(&key);
                self.repository_view.releases.insert(key, releases);
            }
            Err(err) => {
                self.repository_view.release_errors.insert(key, err);
            }
        }
    }

    pub fn ensure_repo_tags(&mut self) {
        let Some(selection) = self.repository_view.selection.clone() else {
            return;
        };
        let key = repo_items_key(&selection.account_id, &selection.full_name);
        if self.repository_view.tags.contains_key(&key)
            || self.repository_view.tag_loading.contains(&key)
            || self.repository_view.tag_errors.contains_key(&key)
        {
            return;
        }
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == selection.account_id)
        else {
            return;
        };
        if self.is_demo(&account.id) {
            let branch = self
                .find_repo(&selection.account_id, &selection.full_name)
                .map(|repo| repo.default_branch)
                .unwrap_or_else(|| "main".into());
            let releases =
                demo::repo_overview(&account, &selection.full_name, &branch, "").releases;
            let tags = releases
                .into_iter()
                .map(|release| RepoTag {
                    name: release.tag,
                    commit_sha: None,
                    commit_title: None,
                    created_at: release.published_at,
                    html_url: release.html_url,
                    zip_url: release.source_zip,
                    tar_url: release.source_tar,
                })
                .collect();
            self.repository_view.tags.insert(key, tags);
            return;
        }
        self.repository_view.tag_loading.push(key);
        self.worker.send(Command::LoadTags {
            account,
            repo: selection.full_name,
        });
    }

    pub fn apply_repo_tags(&mut self, key: String, result: Result<Vec<RepoTag>, String>) {
        self.repository_view
            .tag_loading
            .retain(|entry| entry != &key);
        match result {
            Ok(tags) => {
                self.repository_view.tag_errors.remove(&key);
                self.repository_view.tags.insert(key, tags);
            }
            Err(err) => {
                self.repository_view.tag_errors.insert(key, err);
            }
        }
    }

    pub fn ensure_commit_checks(&mut self, sha: &str) {
        let sha = sha.trim();
        if sha.is_empty() {
            return;
        }
        let Some(selection) = self.repository_view.selection.clone() else {
            return;
        };
        let key = commit_checks_key(&selection.account_id, &selection.full_name, sha);
        if self.repository_view.commit_checks.contains_key(&key)
            || self.repository_view.commit_checks_loading.contains(&key)
            || self.repository_view.commit_checks_errors.contains_key(&key)
        {
            return;
        }
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == selection.account_id)
        else {
            return;
        };
        if self.is_demo(&account.id) {
            let state = if sha.ends_with('0') {
                "failure"
            } else {
                "success"
            };
            self.repository_view.commit_checks.insert(
                key,
                vec![CheckStatus {
                    name: "CI".into(),
                    state: state.into(),
                    description: if state == "success" {
                        "Demo workflow passed".into()
                    } else {
                        "Demo workflow failed".into()
                    },
                    url: None,
                }],
            );
            return;
        }
        self.repository_view.commit_checks_loading.push(key);
        self.worker.send(Command::LoadCommitChecks {
            account,
            repo: selection.full_name,
            sha: sha.to_owned(),
        });
    }

    pub fn apply_commit_checks(&mut self, key: String, result: Result<Vec<CheckStatus>, String>) {
        self.repository_view
            .commit_checks_loading
            .retain(|entry| entry != &key);
        match result {
            Ok(checks) => {
                self.repository_view.commit_checks_errors.remove(&key);
                self.repository_view.commit_checks.insert(key, checks);
            }
            Err(err) => {
                self.repository_view.commit_checks_errors.insert(key, err);
            }
        }
    }

    pub fn open_tag_page(&mut self, tag: RepoTag) {
        self.repository_view.selected_tag = Some(tag);
        self.repository_view.commit_detail = None;
        self.repository_view.selected_item = None;
        self.repository_view.reset_item_forms();
    }

    pub fn browse_tag_files(&mut self) {
        let Some(tag) = self.repository_view.selected_tag.clone() else {
            return;
        };
        self.repository_view.selected_tag = None;
        self.repository_view.commit_detail = None;
        self.repository_view.browser.branch = tag.name;
        self.repository_view.browser.path.clear();
        self.repository_view.browser.overview = None;
        self.repository_view.browser.clear_entry_commits();
        self.repository_view.browser.error = None;
        self.repository_view.browser.loading = false;
        self.clear_repo_file();
        self.repository_view.page_tab = RepoPageTab::Code;
    }

    pub fn open_commit_detail(&mut self, sha: String) {
        self.repository_view.commit_detail = Some(CommitDetailState {
            sha,
            loading: false,
            detail: None,
            error: None,
        });
    }

    pub fn close_commit_detail(&mut self) {
        self.repository_view.commit_detail = None;
    }

    pub fn retry_commit_detail(&mut self) {
        if let Some(state) = self.repository_view.commit_detail.as_mut() {
            state.error = None;
            state.loading = false;
            state.detail = None;
        }
    }

    fn ensure_commit_detail(&mut self) {
        let Some(selection) = self.repository_view.selection.clone() else {
            return;
        };
        let Some(state) = self.repository_view.commit_detail.as_ref() else {
            return;
        };
        if state.loading || state.detail.is_some() || state.error.is_some() {
            return;
        }
        let sha = state.sha.clone();
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == selection.account_id)
        else {
            return;
        };
        if self.is_demo(&account.id) {
            let detail = demo::commit_detail(&account, &selection.full_name, &sha);
            if let Some(state) = self.repository_view.commit_detail.as_mut() {
                state.detail = Some(detail);
            }
            return;
        }
        if let Some(state) = self.repository_view.commit_detail.as_mut() {
            state.loading = true;
        }
        self.worker.send(Command::LoadCommitDetail {
            account,
            repo: selection.full_name,
            sha,
        });
    }

    pub fn apply_commit_detail(
        &mut self,
        key: String,
        sha: String,
        result: Result<CommitDetail, String>,
    ) {
        let Some(selection) = self.repository_view.selection.clone() else {
            return;
        };
        if repo_items_key(&selection.account_id, &selection.full_name) != key {
            return;
        }
        let cache_key = commit_detail_cache_key(&key, &sha);
        self.repository_view
            .commit_detail_loading
            .retain(|entry| entry != &cache_key);
        match &result {
            Ok(detail) => {
                self.repository_view.commit_detail_errors.remove(&cache_key);
                self.repository_view
                    .commit_details
                    .insert(cache_key, detail.clone());
            }
            Err(err) => {
                self.repository_view
                    .commit_detail_errors
                    .insert(cache_key, err.clone());
            }
        }
        let Some(state) = self.repository_view.commit_detail.as_mut() else {
            return;
        };
        if state.sha != sha {
            return;
        }
        state.loading = false;
        match result {
            Ok(detail) => {
                state.error = None;
                state.detail = Some(detail);
            }
            Err(err) => {
                state.detail = None;
                state.error = Some(err);
            }
        }
    }

    pub fn ensure_commit_list_details(&mut self) {
        let Some(selection) = self.repository_view.selection.clone() else {
            return;
        };
        let commit_shas: Vec<String> = self
            .repository_view
            .commit_list
            .as_ref()
            .map(|list| {
                list.commits
                    .iter()
                    .map(|commit| commit.sha.clone())
                    .collect()
            })
            .unwrap_or_default();
        if commit_shas.is_empty() {
            return;
        }
        let repo_key = repo_items_key(&selection.account_id, &selection.full_name);
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == selection.account_id)
        else {
            return;
        };
        if self.is_demo(&account.id) {
            for sha in &commit_shas {
                let cache_key = commit_detail_cache_key(&repo_key, sha);
                if let std::collections::hash_map::Entry::Vacant(slot) =
                    self.repository_view.commit_details.entry(cache_key)
                {
                    let detail = demo::commit_detail(&account, &selection.full_name, sha);
                    slot.insert(detail);
                }
            }
            return;
        }
        for sha in &commit_shas {
            let cache_key = commit_detail_cache_key(&repo_key, sha);
            if self.repository_view.commit_details.contains_key(&cache_key)
                || self
                    .repository_view
                    .commit_detail_loading
                    .contains(&cache_key)
                || self
                    .repository_view
                    .commit_detail_errors
                    .contains_key(&cache_key)
            {
                continue;
            }
            self.repository_view.commit_detail_loading.push(cache_key);
            self.worker.send(Command::LoadCommitDetail {
                account: account.clone(),
                repo: selection.full_name.clone(),
                sha: sha.clone(),
            });
        }
    }

    pub fn ensure_commit_list(&mut self, branch: &str) {
        let Some(selection) = self.repository_view.selection.clone() else {
            return;
        };
        let key = repo_items_key(&selection.account_id, &selection.full_name);
        let branch = branch.trim().to_owned();
        let needs_new = self
            .repository_view
            .commit_list
            .as_ref()
            .is_none_or(|list| list.key != key || list.branch != branch);
        if !needs_new {
            return;
        }
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == selection.account_id)
        else {
            return;
        };
        let mut list = CommitListState {
            key,
            branch: branch.clone(),
            loading: true,
            has_more: false,
            ..Default::default()
        };
        if self.is_demo(&account.id) {
            let commits =
                demo::repo_commits(&account, &selection.full_name, &branch, 1, COMMITS_PER_PAGE);
            list.loading = false;
            list.has_more = commits.len() >= COMMITS_PER_PAGE;
            list.page = 1;
            list.commits = commits;
        } else {
            self.worker.send(Command::LoadCommits {
                account,
                repo: selection.full_name,
                branch,
                page: 1,
            });
        }
        self.repository_view.commit_list = Some(list);
    }

    pub fn load_more_commits(&mut self) {
        let Some(selection) = self.repository_view.selection.clone() else {
            return;
        };
        let Some(list) = self.repository_view.commit_list.as_ref() else {
            return;
        };
        if list.loading || list.loading_more || !list.has_more {
            return;
        }
        let page = list.page + 1;
        let branch = list.branch.clone();
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == selection.account_id)
        else {
            return;
        };
        if let Some(list) = self.repository_view.commit_list.as_mut() {
            list.loading_more = true;
            list.error = None;
        }
        if self.is_demo(&account.id) {
            if let Some(list) = self.repository_view.commit_list.as_mut() {
                list.loading_more = false;
                list.has_more = false;
            }
            return;
        }
        self.worker.send(Command::LoadCommits {
            account,
            repo: selection.full_name,
            branch,
            page,
        });
    }

    pub fn retry_commit_list(&mut self) {
        self.repository_view.commit_list = None;
    }

    pub fn apply_commits_loaded(
        &mut self,
        key: String,
        branch: String,
        page: u32,
        result: Result<Vec<RepoCommit>, String>,
    ) {
        let Some(selection) = self.repository_view.selection.clone() else {
            return;
        };
        if repo_items_key(&selection.account_id, &selection.full_name) != key {
            return;
        }
        let Some(list) = self.repository_view.commit_list.as_mut() else {
            return;
        };
        if list.key != key || list.branch != branch {
            return;
        }
        list.loading = false;
        list.loading_more = false;
        match result {
            Ok(commits) => {
                list.error = None;
                let has_more = commits.len() >= COMMITS_PER_PAGE;
                if page <= 1 {
                    list.commits = commits;
                    list.page = 1;
                } else {
                    list.commits.extend(commits);
                    list.page = page;
                }
                list.has_more = has_more;
            }
            Err(err) => {
                list.error = Some(err);
            }
        }
    }

    pub fn ensure_repo_languages(&mut self) {
        let Some(selection) = self.repository_view.selection.clone() else {
            return;
        };
        let key = repo_items_key(&selection.account_id, &selection.full_name);
        if self.repository_view.languages.contains_key(&key)
            || self.repository_view.language_loading.contains(&key)
            || self.repository_view.language_errors.contains_key(&key)
        {
            return;
        }
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == selection.account_id)
        else {
            return;
        };
        if self.is_demo(&account.id) {
            let languages = demo::repo_languages(&selection.full_name);
            self.repository_view.languages.insert(key, languages);
            return;
        }
        self.repository_view.language_loading.push(key);
        self.worker.send(Command::LoadRepoLanguages {
            account,
            repo: selection.full_name,
        });
    }

    pub fn apply_repo_languages(&mut self, key: String, result: Result<Vec<LanguageStat>, String>) {
        self.repository_view
            .language_loading
            .retain(|entry| entry != &key);
        match result {
            Ok(languages) => {
                self.repository_view.language_errors.remove(&key);
                self.repository_view.languages.insert(key, languages);
            }
            Err(err) => {
                self.repository_view.language_errors.insert(key, err);
            }
        }
    }

    pub fn ensure_repo_commit_count(&mut self, branch: &str) {
        let Some(selection) = self.repository_view.selection.clone() else {
            return;
        };
        let branch = branch.trim();
        if branch.is_empty() {
            return;
        }
        let repo_key = repo_items_key(&selection.account_id, &selection.full_name);
        let cache_key = commit_count_cache_key(&repo_key, branch);
        if self.repository_view.commit_counts.contains_key(&cache_key)
            || self
                .repository_view
                .commit_count_loading
                .contains(&cache_key)
            || self
                .repository_view
                .commit_count_errors
                .contains_key(&cache_key)
        {
            return;
        }
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == selection.account_id)
        else {
            return;
        };
        if self.is_demo(&account.id) {
            let count =
                demo::repo_commits(&account, &selection.full_name, branch, 1, 10_000).len() as u64;
            self.repository_view.commit_counts.insert(cache_key, count);
            return;
        }
        self.repository_view.commit_count_loading.push(cache_key);
        self.worker.send(Command::LoadRepoCommitCount {
            account,
            repo: selection.full_name,
            branch: branch.to_owned(),
        });
    }

    pub fn apply_repo_commit_count(
        &mut self,
        key: String,
        branch: String,
        result: Result<u64, String>,
    ) {
        let Some(selection) = self.repository_view.selection.clone() else {
            return;
        };
        if repo_items_key(&selection.account_id, &selection.full_name) != key {
            return;
        }
        let cache_key = commit_count_cache_key(&key, &branch);
        self.repository_view
            .commit_count_loading
            .retain(|entry| entry != &cache_key);
        match result {
            Ok(count) => {
                self.repository_view.commit_count_errors.remove(&cache_key);
                self.repository_view.commit_counts.insert(cache_key, count);
            }
            Err(err) => {
                self.repository_view
                    .commit_count_errors
                    .insert(cache_key, err);
            }
        }
    }

    fn ensure_comments(&mut self, account_id: &str, repo: &str, number: u64) {
        let key = comments_key(account_id, repo, number);
        if self.repository_view.comment_draft_key != key {
            let old_key = std::mem::take(&mut self.repository_view.comment_draft_key);
            if !old_key.is_empty() {
                if self.repository_view.comment_draft.trim().is_empty() {
                    self.config.ui.comment_drafts.remove(&old_key);
                } else {
                    self.config
                        .ui
                        .comment_drafts
                        .insert(old_key, self.repository_view.comment_draft.clone());
                }
            }
            self.repository_view.comment_draft = self
                .config
                .ui
                .comment_drafts
                .get(&key)
                .cloned()
                .unwrap_or_default();
            self.repository_view.comment_preview = false;
            self.repository_view.comment_editing = None;
            self.repository_view.comment_edit_busy = false;
            self.repository_view.comment_draft_key = key.clone();
            self.save_config();
        }
        let Some(account) = self.all_accounts().into_iter().find(|a| a.id == account_id) else {
            return;
        };
        if self.is_demo(&account.id) {
            self.repository_view
                .comments
                .entry(key)
                .or_insert_with(|| demo::comments_for(&account, repo, number));
            return;
        }
        if self.repository_view.comments.contains_key(&key)
            || self.repository_view.comment_loading.contains(&key)
            || self.repository_view.comment_errors.contains_key(&key)
        {
            return;
        }
        self.repository_view.comment_loading.push(key);
        self.worker.send(Command::LoadComments {
            account,
            repo: repo.to_owned(),
            number,
        });
    }

    pub fn retry_comments(&mut self, account_id: &str, repo: &str, number: u64) {
        let key = comments_key(account_id, repo, number);
        self.repository_view.comment_errors.remove(&key);
        self.ensure_comments(account_id, repo, number);
    }

    fn ensure_labels(&mut self, account_id: &str, repo: &str) {
        let key = repo_items_key(account_id, repo);
        let Some(account) = self.all_accounts().into_iter().find(|a| a.id == account_id) else {
            return;
        };
        if self.is_demo(&account.id) {
            self.repository_view
                .labels
                .entry(key)
                .or_insert_with(demo::labels_for);
            return;
        }
        if self.repository_view.labels.contains_key(&key)
            || self.repository_view.label_loading.contains(&key)
            || self.repository_view.label_errors.contains_key(&key)
        {
            return;
        }
        self.repository_view.label_loading.push(key);
        self.worker.send(Command::LoadLabels {
            account,
            repo: repo.to_owned(),
        });
    }

    pub fn retry_labels(&mut self, account_id: &str, repo: &str) {
        let key = repo_items_key(account_id, repo);
        self.repository_view.label_errors.remove(&key);
        self.ensure_labels(account_id, repo);
    }

    fn toggle_label_editor(&mut self, account_id: &str, repo: &str, current: &[String]) {
        if self.repository_view.editing_labels {
            self.repository_view.editing_labels = false;
            return;
        }
        self.repository_view.editing_assignees = false;
        self.repository_view.editing_milestone = false;
        self.repository_view.editing_labels = true;
        self.repository_view.label_draft = current.to_vec();
        self.ensure_labels(account_id, repo);
    }

    fn submit_labels(&mut self, account_id: &str, repo: &str, number: u64, is_pull: bool) {
        let labels = self.repository_view.label_draft.clone();
        if self.is_demo(account_id) {
            let key = repo_items_key(account_id, repo);
            if is_pull {
                if let Some(items) = self.repository_view.pulls.get_mut(&key)
                    && let Some(item) = items.iter_mut().find(|pull| pull.number == number)
                {
                    item.labels = labels;
                }
            } else if let Some(items) = self.repository_view.issues.get_mut(&key)
                && let Some(item) = items.iter_mut().find(|issue| issue.number == number)
            {
                item.labels = labels;
            }
            self.repository_view.editing_labels = false;
            self.set_status(
                tr("Demo: labels updated locally (no network request)."),
                false,
            );
            return;
        }
        let Some(account) = self.all_accounts().into_iter().find(|a| a.id == account_id) else {
            self.set_status(tr("Account not found."), true);
            return;
        };
        self.repository_view.labels_busy = true;
        self.worker.send(Command::SetLabels {
            account,
            repo: repo.to_owned(),
            number,
            labels,
            is_pull,
        });
        self.set_status(tr("Saving labels..."), false);
    }

    pub fn apply_labels_loaded(&mut self, key: String, result: Result<Vec<Label>, String>) {
        self.repository_view.label_loading.retain(|id| id != &key);
        match result {
            Ok(labels) => {
                self.repository_view.label_errors.remove(&key);
                self.repository_view.labels.insert(key, labels);
            }
            Err(err) => {
                self.repository_view.label_errors.insert(key, err);
            }
        }
    }

    pub fn apply_labels_updated(
        &mut self,
        key: String,
        number: u64,
        labels: Vec<String>,
        is_pull: bool,
        result: Result<(), String>,
    ) {
        self.repository_view.labels_busy = false;
        match result {
            Ok(()) => {
                if is_pull {
                    if let Some(items) = self.repository_view.pulls.get_mut(&key)
                        && let Some(item) = items.iter_mut().find(|pull| pull.number == number)
                    {
                        item.labels = labels;
                    }
                } else if let Some(items) = self.repository_view.issues.get_mut(&key)
                    && let Some(item) = items.iter_mut().find(|issue| issue.number == number)
                {
                    item.labels = labels;
                }
                self.repository_view.editing_labels = false;
                self.set_status(tr("Labels updated."), false);
            }
            Err(err) => self.set_status(tr_fmt!("Failed to update labels: {}", err), true),
        }
    }

    fn ensure_assignees(&mut self, account_id: &str, repo: &str) {
        let key = repo_items_key(account_id, repo);
        let Some(account) = self.all_accounts().into_iter().find(|a| a.id == account_id) else {
            return;
        };
        if self.is_demo(&account.id) {
            self.repository_view
                .assignees
                .entry(key)
                .or_insert_with(demo::assignees_for);
            return;
        }
        if self.repository_view.assignees.contains_key(&key)
            || self.repository_view.assignee_loading.contains(&key)
            || self.repository_view.assignee_errors.contains_key(&key)
        {
            return;
        }
        self.repository_view.assignee_loading.push(key);
        self.worker.send(Command::LoadAssignees {
            account,
            repo: repo.to_owned(),
        });
    }

    pub fn retry_assignees(&mut self, account_id: &str, repo: &str) {
        let key = repo_items_key(account_id, repo);
        self.repository_view.assignee_errors.remove(&key);
        self.ensure_assignees(account_id, repo);
    }

    fn toggle_assignee_editor(&mut self, account_id: &str, repo: &str, current: &[String]) {
        if self.repository_view.editing_assignees {
            self.repository_view.editing_assignees = false;
            return;
        }
        self.repository_view.editing_labels = false;
        self.repository_view.editing_milestone = false;
        self.repository_view.editing_assignees = true;
        self.repository_view.assignee_draft = current.to_vec();
        self.ensure_assignees(account_id, repo);
    }

    fn submit_assignees(&mut self, account_id: &str, repo: &str, number: u64, is_pull: bool) {
        let assignees = self.repository_view.assignee_draft.clone();
        if self.is_demo(account_id) {
            let key = repo_items_key(account_id, repo);
            if is_pull {
                if let Some(items) = self.repository_view.pulls.get_mut(&key)
                    && let Some(item) = items.iter_mut().find(|pull| pull.number == number)
                {
                    item.assignees = assignees;
                }
            } else if let Some(items) = self.repository_view.issues.get_mut(&key)
                && let Some(item) = items.iter_mut().find(|issue| issue.number == number)
            {
                item.assignees = assignees;
            }
            self.repository_view.editing_assignees = false;
            self.set_status(
                "Demo: assignees updated locally (no network request).",
                false,
            );
            return;
        }
        let Some(account) = self.all_accounts().into_iter().find(|a| a.id == account_id) else {
            self.set_status(tr("Account not found."), true);
            return;
        };
        self.repository_view.meta_busy = true;
        self.worker.send(Command::SetAssignees {
            account,
            repo: repo.to_owned(),
            number,
            assignees,
            is_pull,
        });
        self.set_status(tr("Saving assignees..."), false);
    }

    fn ensure_milestones(&mut self, account_id: &str, repo: &str) {
        let key = repo_items_key(account_id, repo);
        let Some(account) = self.all_accounts().into_iter().find(|a| a.id == account_id) else {
            return;
        };
        if self.is_demo(&account.id) {
            self.repository_view
                .milestones
                .entry(key)
                .or_insert_with(demo::milestones_for);
            return;
        }
        if self.repository_view.milestones.contains_key(&key)
            || self.repository_view.milestone_loading.contains(&key)
            || self.repository_view.milestone_errors.contains_key(&key)
        {
            return;
        }
        self.repository_view.milestone_loading.push(key);
        self.worker.send(Command::LoadMilestones {
            account,
            repo: repo.to_owned(),
        });
    }

    pub fn retry_milestones(&mut self, account_id: &str, repo: &str) {
        let key = repo_items_key(account_id, repo);
        self.repository_view.milestone_errors.remove(&key);
        self.ensure_milestones(account_id, repo);
    }

    fn toggle_milestone_editor(
        &mut self,
        account_id: &str,
        repo: &str,
        current: Option<&Milestone>,
    ) {
        if self.repository_view.editing_milestone {
            self.repository_view.editing_milestone = false;
            return;
        }
        self.repository_view.editing_labels = false;
        self.repository_view.editing_assignees = false;
        self.repository_view.editing_milestone = true;
        self.repository_view.milestone_draft = current.map(|milestone| milestone.id.clone());
        self.ensure_milestones(account_id, repo);
    }

    fn submit_milestone(&mut self, account_id: &str, repo: &str, number: u64, is_pull: bool) {
        let key = repo_items_key(account_id, repo);
        let milestone = self
            .repository_view
            .milestone_draft
            .as_deref()
            .and_then(|id| {
                self.repository_view
                    .milestones
                    .get(&key)
                    .and_then(|milestones| milestones.iter().find(|milestone| milestone.id == id))
            })
            .cloned();
        if self.is_demo(account_id) {
            if is_pull {
                if let Some(items) = self.repository_view.pulls.get_mut(&key)
                    && let Some(item) = items.iter_mut().find(|pull| pull.number == number)
                {
                    item.milestone = milestone;
                }
            } else if let Some(items) = self.repository_view.issues.get_mut(&key)
                && let Some(item) = items.iter_mut().find(|issue| issue.number == number)
            {
                item.milestone = milestone;
            }
            self.repository_view.editing_milestone = false;
            self.set_status(
                "Demo: milestone updated locally (no network request).",
                false,
            );
            return;
        }
        let Some(account) = self.all_accounts().into_iter().find(|a| a.id == account_id) else {
            self.set_status(tr("Account not found."), true);
            return;
        };
        self.repository_view.meta_busy = true;
        self.worker.send(Command::SetMilestone {
            account,
            repo: repo.to_owned(),
            number,
            milestone,
            is_pull,
        });
        self.set_status(tr("Saving milestone..."), false);
    }

    pub fn apply_assignees_loaded(&mut self, key: String, result: Result<Vec<String>, String>) {
        self.repository_view
            .assignee_loading
            .retain(|id| id != &key);
        match result {
            Ok(assignees) => {
                self.repository_view.assignee_errors.remove(&key);
                self.repository_view.assignees.insert(key, assignees);
            }
            Err(err) => {
                self.repository_view.assignee_errors.insert(key, err);
            }
        }
    }

    pub fn apply_milestones_loaded(&mut self, key: String, result: Result<Vec<Milestone>, String>) {
        self.repository_view
            .milestone_loading
            .retain(|id| id != &key);
        match result {
            Ok(milestones) => {
                self.repository_view.milestone_errors.remove(&key);
                self.repository_view.milestones.insert(key, milestones);
            }
            Err(err) => {
                self.repository_view.milestone_errors.insert(key, err);
            }
        }
    }

    pub fn apply_assignees_updated(
        &mut self,
        key: String,
        number: u64,
        assignees: Vec<String>,
        is_pull: bool,
        result: Result<(), String>,
    ) {
        self.repository_view.meta_busy = false;
        match result {
            Ok(()) => {
                if is_pull {
                    if let Some(items) = self.repository_view.pulls.get_mut(&key)
                        && let Some(item) = items.iter_mut().find(|pull| pull.number == number)
                    {
                        item.assignees = assignees;
                    }
                } else if let Some(items) = self.repository_view.issues.get_mut(&key)
                    && let Some(item) = items.iter_mut().find(|issue| issue.number == number)
                {
                    item.assignees = assignees;
                }
                self.repository_view.editing_assignees = false;
                self.set_status(tr("Assignees updated."), false);
            }
            Err(err) => self.set_status(tr_fmt!("Failed to update assignees: {}", err), true),
        }
    }

    pub fn apply_milestone_updated(
        &mut self,
        key: String,
        number: u64,
        milestone: Option<Milestone>,
        is_pull: bool,
        result: Result<(), String>,
    ) {
        self.repository_view.meta_busy = false;
        match result {
            Ok(()) => {
                if is_pull {
                    if let Some(items) = self.repository_view.pulls.get_mut(&key)
                        && let Some(item) = items.iter_mut().find(|pull| pull.number == number)
                    {
                        item.milestone = milestone;
                    }
                } else if let Some(items) = self.repository_view.issues.get_mut(&key)
                    && let Some(item) = items.iter_mut().find(|issue| issue.number == number)
                {
                    item.milestone = milestone;
                }
                self.repository_view.editing_milestone = false;
                self.set_status(tr("Milestone updated."), false);
            }
            Err(err) => self.set_status(tr_fmt!("Failed to update milestone: {}", err), true),
        }
    }

    fn ensure_reviews(&mut self, account_id: &str, repo: &str, number: u64) {
        let key = comments_key(account_id, repo, number);
        let Some(account) = self.all_accounts().into_iter().find(|a| a.id == account_id) else {
            return;
        };
        if self.is_demo(&account.id) {
            self.repository_view
                .reviews
                .entry(key)
                .or_insert_with(|| demo::reviews_for(&account, repo, number));
            return;
        }
        if self.repository_view.reviews.contains_key(&key)
            || self.repository_view.review_loading.contains(&key)
            || self.repository_view.review_errors.contains_key(&key)
        {
            return;
        }
        self.repository_view.review_loading.push(key);
        self.worker.send(Command::LoadReviews {
            account,
            repo: repo.to_owned(),
            number,
        });
    }

    pub fn retry_reviews(&mut self, account_id: &str, repo: &str, number: u64) {
        let key = comments_key(account_id, repo, number);
        self.repository_view.review_errors.remove(&key);
        self.ensure_reviews(account_id, repo, number);
    }

    fn add_inline_comment(&mut self) {
        let path = self.repository_view.review_path.trim().to_owned();
        let line = self
            .repository_view
            .review_line
            .trim()
            .parse::<u64>()
            .ok()
            .filter(|line| *line > 0);
        let body = self.repository_view.review_comment_body.trim().to_owned();
        if path.is_empty() {
            self.set_status(tr("Enter the path of the changed file."), true);
            return;
        }
        let Some(line) = line else {
            self.set_status(tr("Enter a line number greater than zero."), true);
            return;
        };
        if body.is_empty() {
            self.set_status(tr("Write the inline comment first."), true);
            return;
        }
        self.repository_view
            .review_comments
            .push(ReviewCommentInput { path, line, body });
        self.repository_view.review_path.clear();
        self.repository_view.review_line.clear();
        self.repository_view.review_comment_body.clear();
    }

    fn submit_review(&mut self, account_id: &str, repo: &str, number: u64) {
        let event = self.repository_view.review_event;
        let body = self.repository_view.review_body.trim().to_owned();
        let comments = self.repository_view.review_comments.clone();
        if event != ReviewEvent::Approve && body.is_empty() && comments.is_empty() {
            self.set_status(tr("Add a summary or at least one inline comment."), true);
            return;
        }
        let key = comments_key(account_id, repo, number);
        if self.is_demo(account_id) {
            let mut combined = body;
            for comment in &comments {
                if !combined.is_empty() {
                    combined.push_str("\n\n");
                }
                combined.push_str(&tr_fmt!(
                    "{}:{} — {}",
                    comment.path,
                    comment.line,
                    comment.body
                ));
            }
            let state = match event {
                ReviewEvent::Approve => "APPROVED",
                ReviewEvent::RequestChanges => "CHANGES_REQUESTED",
                ReviewEvent::Comment => "COMMENTED",
            };
            let author = self
                .all_accounts()
                .into_iter()
                .find(|account| account.id == account_id)
                .map(|account| account.username)
                .unwrap_or_else(|| "you".into());
            let review = Review {
                id: tr_fmt!(
                    "demo-review:{}",
                    Utc::now().timestamp_nanos_opt().unwrap_or_default()
                ),
                author,
                state: state.to_owned(),
                body: (!combined.is_empty()).then_some(combined),
                submitted_at: Some(Utc::now()),
            };
            self.repository_view
                .reviews
                .entry(key)
                .or_default()
                .push(review);
            self.repository_view.reset_review_composer();
            self.set_status(tr("Demo: review submitted locally."), false);
            return;
        }
        let Some(account) = self.all_accounts().into_iter().find(|a| a.id == account_id) else {
            self.set_status(tr("Account not found."), true);
            return;
        };
        self.repository_view.review_busy = true;
        self.worker.send(Command::SubmitReview {
            account,
            repo: repo.to_owned(),
            number,
            event,
            body,
            comments,
        });
        self.set_status(tr("Submitting review..."), false);
    }

    pub fn apply_reviews_loaded(&mut self, key: String, result: Result<Vec<Review>, String>) {
        self.repository_view.review_loading.retain(|id| id != &key);
        match result {
            Ok(items) => {
                self.repository_view.review_errors.remove(&key);
                self.repository_view.reviews.insert(key, items);
            }
            Err(err) => {
                self.repository_view.review_errors.insert(key, err);
            }
        }
    }

    pub fn apply_review_submitted(&mut self, key: String, number: u64, result: Result<(), String>) {
        self.repository_view.review_busy = false;
        match result {
            Ok(()) => {
                self.repository_view.reset_review_composer();
                self.repository_view.reviews.remove(&key);
                self.set_status(tr_fmt!("Review submitted on #{}.", number), false);
            }
            Err(err) => self.set_status(tr_fmt!("Failed to submit review: {}", err), true),
        }
    }

    fn submit_merge(&mut self, account_id: &str, repo: &str, number: u64) {
        self.repository_view.merge_open = false;
        if self.is_demo(account_id) {
            let key = repo_items_key(account_id, repo);
            if let Some(items) = self.repository_view.pulls.get_mut(&key)
                && let Some(pull) = items.iter_mut().find(|pull| pull.number == number)
            {
                pull.state = ItemState::Merged;
            }
            self.set_status(
                "Demo: pull request merged locally (no network request).",
                false,
            );
            return;
        }
        let Some(account) = self.all_accounts().into_iter().find(|a| a.id == account_id) else {
            self.set_status(tr("Account not found."), true);
            return;
        };
        let method = self.repository_view.merge_method;
        self.repository_view.action_busy = true;
        self.worker.send(Command::MergePullRequest {
            account,
            repo: repo.to_owned(),
            number,
            method,
        });
        self.set_status(tr("Merging pull request..."), false);
    }

    pub fn apply_pull_request_merged(
        &mut self,
        key: String,
        number: u64,
        result: Result<PullRequest, String>,
    ) {
        self.repository_view.action_busy = false;
        match result {
            Ok(pull) => {
                if let Some(items) = self.repository_view.pulls.get_mut(&key)
                    && let Some(slot) = items.iter_mut().find(|item| item.number == number)
                {
                    *slot = pull;
                }
                self.repository_view.merge_open = false;
                self.set_status(tr("Pull request merged."), false);
            }
            Err(err) => self.set_status(tr_fmt!("Failed to merge pull request: {}", err), true),
        }
    }

    pub(crate) fn set_item_state(
        &mut self,
        account_id: &str,
        repo: &str,
        number: u64,
        is_pull: bool,
        state: ItemState,
    ) {
        if self.is_demo(account_id) {
            let key = repo_items_key(account_id, repo);
            if is_pull {
                if let Some(items) = self.repository_view.pulls.get_mut(&key)
                    && let Some(item) = items.iter_mut().find(|p| p.number == number)
                {
                    item.state = state;
                }
            } else if let Some(items) = self.repository_view.issues.get_mut(&key)
                && let Some(item) = items.iter_mut().find(|i| i.number == number)
            {
                item.state = state;
            }
            self.repository_view.editing = false;
            self.set_status(tr("Demo: updated locally (no network request)."), false);
            return;
        }
        let Some(account) = self.all_accounts().into_iter().find(|a| a.id == account_id) else {
            self.set_status(tr("Account not found."), true);
            return;
        };
        let update = ItemUpdate {
            state: Some(state),
            ..Default::default()
        };
        self.repository_view.action_busy = true;
        if is_pull {
            self.worker.send(Command::UpdatePullRequest {
                account,
                repo: repo.to_owned(),
                number,
                update,
            });
        } else {
            self.worker.send(Command::UpdateIssue {
                account,
                repo: repo.to_owned(),
                number,
                update,
            });
        }
        self.set_status(tr("Updating item..."), false);
    }

    fn submit_edit(&mut self, account_id: &str, repo: &str, number: u64, is_pull: bool) {
        let title = self.repository_view.edit_title.trim().to_owned();
        if title.is_empty() {
            self.set_status(tr("Title cannot be empty."), true);
            return;
        }
        let body = self.repository_view.edit_body.clone();
        if self.is_demo(account_id) {
            let key = repo_items_key(account_id, repo);
            let new_body = (!body.trim().is_empty()).then_some(body);
            if is_pull {
                if let Some(items) = self.repository_view.pulls.get_mut(&key)
                    && let Some(item) = items.iter_mut().find(|p| p.number == number)
                {
                    item.title = title;
                    item.body = new_body;
                }
            } else if let Some(items) = self.repository_view.issues.get_mut(&key)
                && let Some(item) = items.iter_mut().find(|i| i.number == number)
            {
                item.title = title;
                item.body = new_body;
            }
            self.repository_view.editing = false;
            self.set_status(tr("Demo: updated locally (no network request)."), false);
            return;
        }
        let Some(account) = self.all_accounts().into_iter().find(|a| a.id == account_id) else {
            self.set_status(tr("Account not found."), true);
            return;
        };
        let update = ItemUpdate {
            title: Some(title),
            body: Some(body),
            state: None,
        };
        self.repository_view.action_busy = true;
        if is_pull {
            self.worker.send(Command::UpdatePullRequest {
                account,
                repo: repo.to_owned(),
                number,
                update,
            });
        } else {
            self.worker.send(Command::UpdateIssue {
                account,
                repo: repo.to_owned(),
                number,
                update,
            });
        }
        self.set_status(tr("Saving changes..."), false);
    }

    fn submit_comment(&mut self, account_id: &str, repo: &str, number: u64) {
        let body = self.repository_view.comment_draft.trim().to_owned();
        if body.is_empty() {
            return;
        }
        let key = comments_key(account_id, repo, number);
        let Some(account) = self.all_accounts().into_iter().find(|a| a.id == account_id) else {
            self.set_status(tr("Account not found."), true);
            return;
        };
        if self.is_demo(&account.id) {
            let comment = Comment {
                id: tr_fmt!(
                    "demo-comment:{}",
                    Utc::now().timestamp_nanos_opt().unwrap_or_default()
                ),
                author: account.username.clone(),
                avatar_url: crate::intern::intern_opt(account.avatar_url.as_deref()),
                body,
                created_at: Some(Utc::now()),
                html_url: None,
            };
            self.repository_view
                .comments
                .entry(key)
                .or_default()
                .push(comment);
            self.repository_view.comment_draft.clear();
            self.set_status(tr("Demo: comment added locally."), false);
            return;
        }
        self.repository_view.comment_pending = true;
        self.worker.send(Command::CreateComment {
            account,
            repo: repo.to_owned(),
            number,
            body,
        });
        self.set_status(tr("Posting comment..."), false);
    }

    pub fn apply_issues_loaded(&mut self, key: String, result: Result<Vec<Issue>, String>) {
        let slot = RepositoryTab::Issues.slot(&key);
        self.repository_view.loading.retain(|id| id != &slot);
        match result {
            Ok(issues) => {
                self.repository_view.errors.remove(&slot);
                self.repository_view.issues.insert(key, issues);
            }
            Err(err) => {
                self.repository_view.errors.insert(slot, err);
            }
        }
    }

    pub fn apply_pulls_loaded(&mut self, key: String, result: Result<Vec<PullRequest>, String>) {
        let slot = RepositoryTab::PullRequests.slot(&key);
        self.repository_view.loading.retain(|id| id != &slot);
        match result {
            Ok(pulls) => {
                self.repository_view.errors.remove(&slot);
                self.repository_view.pulls.insert(key, pulls);
            }
            Err(err) => {
                self.repository_view.errors.insert(slot, err);
            }
        }
    }

    fn request_issues_page(&mut self, key: &str, page: u32) {
        let Some(selection) = self.repository_view.selection.clone() else {
            return;
        };
        if repo_items_key(&selection.account_id, &selection.full_name) != key {
            return;
        }
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == selection.account_id)
        else {
            return;
        };
        let slot = RepositoryTab::Issues.slot(key);
        if page <= 1 {
            if !self.repository_view.loading.contains(&slot) {
                self.repository_view.loading.push(slot);
            }
        } else if !self
            .repository_view
            .issue_loading_more
            .iter()
            .any(|e| e == key)
        {
            self.repository_view.issue_loading_more.push(key.to_owned());
        }
        self.repository_view
            .issue_next_page
            .insert(key.to_owned(), page);
        self.worker.send(Command::LoadIssuesPage {
            account,
            repo: selection.full_name,
            page,
        });
    }

    fn request_pulls_page(&mut self, key: &str, page: u32) {
        let Some(selection) = self.repository_view.selection.clone() else {
            return;
        };
        if repo_items_key(&selection.account_id, &selection.full_name) != key {
            return;
        }
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == selection.account_id)
        else {
            return;
        };
        let slot = RepositoryTab::PullRequests.slot(key);
        if page <= 1 {
            if !self.repository_view.loading.contains(&slot) {
                self.repository_view.loading.push(slot);
            }
        } else if !self
            .repository_view
            .pull_loading_more
            .iter()
            .any(|e| e == key)
        {
            self.repository_view.pull_loading_more.push(key.to_owned());
        }
        self.repository_view
            .pull_next_page
            .insert(key.to_owned(), page);
        self.worker.send(Command::LoadPullRequestsPage {
            account,
            repo: selection.full_name,
            page,
        });
    }

    pub fn apply_issues_page(
        &mut self,
        key: String,
        page: u32,
        result: Result<crate::model::ItemPage<Issue>, String>,
    ) {
        let slot = RepositoryTab::Issues.slot(&key);
        if page <= 1 {
            self.repository_view.loading.retain(|id| id != &slot);
        }
        self.repository_view
            .issue_loading_more
            .retain(|entry| entry != &key);
        match result {
            Ok(page_data) => {
                self.repository_view.errors.remove(&slot);
                self.repository_view.issue_more_errors.remove(&key);
                if page <= 1 {
                    self.repository_view
                        .issues
                        .insert(key.clone(), page_data.items);
                } else {
                    let entry = self.repository_view.issues.entry(key.clone()).or_default();
                    for item in page_data.items {
                        if !entry.iter().any(|existing| existing.id == item.id) {
                            entry.push(item);
                        }
                    }
                }
                self.repository_view
                    .issue_has_more
                    .insert(key.clone(), page_data.has_more);
                if page_data.has_more {
                    self.request_issues_page(&key, page + 1);
                } else {
                    self.repository_view.issue_next_page.insert(key, page + 1);
                }
            }
            Err(err) => {
                if page <= 1 {
                    self.repository_view.errors.insert(slot, err);
                } else {
                    self.repository_view.issue_more_errors.insert(key, err);
                }
            }
        }
    }

    pub fn apply_pulls_page(
        &mut self,
        key: String,
        page: u32,
        result: Result<crate::model::ItemPage<PullRequest>, String>,
    ) {
        let slot = RepositoryTab::PullRequests.slot(&key);
        if page <= 1 {
            self.repository_view.loading.retain(|id| id != &slot);
        }
        self.repository_view
            .pull_loading_more
            .retain(|entry| entry != &key);
        match result {
            Ok(page_data) => {
                self.repository_view.errors.remove(&slot);
                self.repository_view.pull_more_errors.remove(&key);
                if page <= 1 {
                    self.repository_view
                        .pulls
                        .insert(key.clone(), page_data.items);
                } else {
                    let entry = self.repository_view.pulls.entry(key.clone()).or_default();
                    for item in page_data.items {
                        if !entry.iter().any(|existing| existing.id == item.id) {
                            entry.push(item);
                        }
                    }
                }
                self.repository_view
                    .pull_has_more
                    .insert(key.clone(), page_data.has_more);
                if page_data.has_more {
                    self.request_pulls_page(&key, page + 1);
                } else {
                    self.repository_view.pull_next_page.insert(key, page + 1);
                }
            }
            Err(err) => {
                if page <= 1 {
                    self.repository_view.errors.insert(slot, err);
                } else {
                    self.repository_view.pull_more_errors.insert(key, err);
                }
            }
        }
    }

    pub fn retry_more_issues(&mut self, key: &str) {
        self.repository_view.issue_more_errors.remove(key);
        if let Some(page) = self.repository_view.issue_next_page.get(key).copied() {
            self.request_issues_page(key, page);
        }
    }

    pub fn retry_more_pulls(&mut self, key: &str) {
        self.repository_view.pull_more_errors.remove(key);
        if let Some(page) = self.repository_view.pull_next_page.get(key).copied() {
            self.request_pulls_page(key, page);
        }
    }

    pub fn apply_comments_loaded(&mut self, key: String, result: Result<Vec<Comment>, String>) {
        self.repository_view.comment_loading.retain(|id| id != &key);
        match result {
            Ok(comments) => {
                self.repository_view.comment_errors.remove(&key);
                self.repository_view.comments.insert(key, comments);
            }
            Err(err) => {
                self.repository_view.comment_errors.insert(key, err);
            }
        }
    }

    pub fn apply_comment_created(&mut self, key: String, result: Result<Comment, String>) {
        self.repository_view.comment_pending = false;
        match result {
            Ok(comment) => {
                self.repository_view
                    .comments
                    .entry(key.clone())
                    .or_default()
                    .push(comment);
                self.repository_view.comment_draft.clear();
                self.repository_view.comment_preview = false;
                if self.repository_view.comment_draft_key == key {
                    self.config.ui.comment_drafts.remove(&key);
                    self.save_config();
                }
                self.set_status(tr("Comment posted."), false);
            }
            Err(err) => self.set_status(tr_fmt!("Failed to post comment: {}", err), true),
        }
    }

    pub fn submit_comment_edit(&mut self, account_id: &str, repo: &str, number: u64) {
        let Some((comment_id, body)) = self.repository_view.comment_editing.clone() else {
            return;
        };
        let body = body.trim().to_owned();
        if body.is_empty() {
            self.set_status(tr("Comment text cannot be empty."), true);
            return;
        }
        let key = comments_key(account_id, repo, number);
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == account_id)
        else {
            return;
        };
        if self.is_demo(&account.id) {
            if let Some(comments) = self.repository_view.comments.get_mut(&key)
                && let Some(comment) = comments.iter_mut().find(|comment| comment.id == comment_id)
            {
                comment.body = body;
            }
            self.repository_view.comment_editing = None;
            self.set_status(tr("Demo: comment updated locally."), false);
            return;
        }
        self.repository_view.comment_edit_busy = true;
        self.worker.send(Command::EditComment {
            account,
            repo: repo.to_owned(),
            number,
            comment_id,
            body,
        });
        self.set_status(tr("Updating comment..."), false);
    }

    pub fn apply_comment_updated(&mut self, key: String, result: Result<Comment, String>) {
        self.repository_view.comment_edit_busy = false;
        match result {
            Ok(comment) => {
                if let Some(comments) = self.repository_view.comments.get_mut(&key)
                    && let Some(slot) = comments
                        .iter_mut()
                        .find(|existing| existing.id == comment.id)
                {
                    *slot = comment;
                }
                self.repository_view.comment_editing = None;
                self.set_status(tr("Comment updated."), false);
            }
            Err(err) => self.set_status(tr_fmt!("Failed to update comment: {}", err), true),
        }
    }

    pub fn delete_comment(&mut self, account_id: &str, repo: &str, number: u64, comment_id: &str) {
        let key = comments_key(account_id, repo, number);
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == account_id)
        else {
            return;
        };
        if self.is_demo(&account.id) {
            if let Some(comments) = self.repository_view.comments.get_mut(&key) {
                comments.retain(|comment| comment.id != comment_id);
            }
            let reaction_key = comment_reaction_key(&key, comment_id);
            self.repository_view.comment_reactions.remove(&reaction_key);
            self.repository_view.comment_delete_confirm = None;
            self.set_status(tr("Demo: comment deleted locally."), false);
            return;
        }
        self.repository_view.comment_delete_busy = true;
        self.repository_view.comment_delete_confirm = None;
        self.worker.send(Command::DeleteComment {
            account,
            repo: repo.to_owned(),
            number,
            comment_id: comment_id.to_owned(),
        });
        self.set_status(tr("Deleting comment..."), false);
    }

    pub fn apply_comment_deleted(
        &mut self,
        key: String,
        comment_id: String,
        result: Result<(), String>,
    ) {
        self.repository_view.comment_delete_busy = false;
        match result {
            Ok(()) => {
                if let Some(comments) = self.repository_view.comments.get_mut(&key) {
                    comments.retain(|comment| comment.id != comment_id);
                }
                self.repository_view
                    .comment_reactions
                    .remove(&comment_reaction_key(&key, &comment_id));
                self.set_status(tr("Comment deleted."), false);
            }
            Err(err) => self.set_status(tr_fmt!("Failed to delete comment: {}", err), true),
        }
    }

    pub fn load_comment_reactions(
        &mut self,
        account_id: &str,
        repo: &str,
        number: u64,
        comment_id: &str,
    ) {
        let key = comments_key(account_id, repo, number);
        let reaction_key = comment_reaction_key(&key, comment_id);
        if self
            .repository_view
            .comment_reactions
            .contains_key(&reaction_key)
            || self
                .repository_view
                .comment_reactions_loading
                .contains(&reaction_key)
        {
            return;
        }
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == account_id)
        else {
            return;
        };
        if self.is_demo(&account.id) {
            self.repository_view.comment_reactions.insert(
                reaction_key,
                vec![
                    Reaction {
                        content: "+1".into(),
                        count: 1,
                        reacted: false,
                    },
                    Reaction {
                        content: "heart".into(),
                        count: 1,
                        reacted: false,
                    },
                ],
            );
            return;
        }
        self.repository_view
            .comment_reactions_errors
            .remove(&reaction_key);
        self.repository_view
            .comment_reactions_loading
            .push(reaction_key);
        self.worker.send(Command::LoadCommentReactions {
            account,
            repo: repo.to_owned(),
            number,
            comment_id: comment_id.to_owned(),
        });
    }

    pub fn apply_comment_reactions_loaded(
        &mut self,
        key: String,
        comment_id: String,
        result: Result<Vec<Reaction>, String>,
    ) {
        let reaction_key = comment_reaction_key(&key, &comment_id);
        self.repository_view
            .comment_reactions_loading
            .retain(|entry| entry != &reaction_key);
        match result {
            Ok(reactions) => {
                self.repository_view
                    .comment_reactions_errors
                    .remove(&reaction_key);
                self.repository_view
                    .comment_reactions
                    .insert(reaction_key, reactions);
            }
            Err(err) => {
                self.repository_view
                    .comment_reactions_errors
                    .insert(reaction_key, err);
            }
        }
    }

    pub fn toggle_comment_reaction(
        &mut self,
        account_id: &str,
        repo: &str,
        number: u64,
        comment_id: &str,
        content: &str,
        active: bool,
    ) {
        let key = comments_key(account_id, repo, number);
        let reaction_key = comment_reaction_key(&key, comment_id);
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == account_id)
        else {
            return;
        };
        if self.is_demo(&account.id) {
            if let Some(reactions) = self
                .repository_view
                .comment_reactions
                .get_mut(&reaction_key)
            {
                apply_local_reaction_toggle(reactions, content, active);
            }
            return;
        }
        self.repository_view.comment_reaction_busy = true;
        self.worker.send(Command::ToggleCommentReaction {
            account,
            repo: repo.to_owned(),
            number,
            comment_id: comment_id.to_owned(),
            content: content.to_owned(),
            active,
        });
    }

    pub fn apply_comment_reaction_toggled(
        &mut self,
        key: String,
        comment_id: String,
        content: String,
        active: bool,
        result: Result<(), String>,
    ) {
        self.repository_view.comment_reaction_busy = false;
        match result {
            Ok(()) => {
                let reaction_key = comment_reaction_key(&key, &comment_id);
                if let Some(reactions) = self
                    .repository_view
                    .comment_reactions
                    .get_mut(&reaction_key)
                {
                    apply_local_reaction_toggle(reactions, &content, active);
                }
            }
            Err(err) => self.set_status(tr_fmt!("Could not update reaction: {}", err), true),
        }
    }

    pub fn ensure_pull_reviewers(&mut self, account_id: &str, repo: &str, number: u64) {
        let key = comments_key(account_id, repo, number);
        if self.repository_view.pull_reviewers.contains_key(&key)
            || self.repository_view.pull_reviewers_loading.contains(&key)
            || self
                .repository_view
                .pull_reviewers_errors
                .contains_key(&key)
        {
            return;
        }
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == account_id)
        else {
            return;
        };
        if self.is_demo(&account.id) {
            self.repository_view.pull_reviewers.insert(key, Vec::new());
            return;
        }
        let supported = self
            .registry
            .get(&account.forge)
            .is_some_and(|adapter| adapter.supports_reviewers());
        if !supported {
            return;
        }
        self.repository_view.pull_reviewers_loading.push(key);
        self.worker.send(Command::LoadPullReviewers {
            account,
            repo: repo.to_owned(),
            number,
        });
    }

    pub fn apply_pull_reviewers_loaded(
        &mut self,
        key: String,
        result: Result<Vec<String>, String>,
    ) {
        self.repository_view
            .pull_reviewers_loading
            .retain(|entry| entry != &key);
        match result {
            Ok(reviewers) => {
                self.repository_view.pull_reviewers_errors.remove(&key);
                self.repository_view.pull_reviewers.insert(key, reviewers);
            }
            Err(err) => {
                self.repository_view.pull_reviewers_errors.insert(key, err);
            }
        }
    }

    pub fn update_pull_reviewers(
        &mut self,
        account_id: &str,
        repo: &str,
        number: u64,
        add: Vec<String>,
        remove: Vec<String>,
    ) {
        let key = comments_key(account_id, repo, number);
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == account_id)
        else {
            return;
        };
        if self.is_demo(&account.id) {
            let reviewers = self.repository_view.pull_reviewers.entry(key).or_default();
            reviewers.retain(|existing| !remove.iter().any(|name| name == existing));
            for name in &add {
                if !reviewers.iter().any(|existing| existing == name) {
                    reviewers.push(name.clone());
                }
            }
            self.repository_view.reviewer_draft.clear();
            self.set_status(tr("Demo: reviewers updated locally."), false);
            return;
        }
        self.repository_view.pull_reviewers_busy = true;
        self.worker.send(Command::UpdatePullReviewers {
            account,
            repo: repo.to_owned(),
            number,
            add,
            remove,
        });
        self.set_status(tr("Updating reviewers..."), false);
    }

    pub fn apply_pull_reviewers_updated(
        &mut self,
        key: String,
        add: Vec<String>,
        remove: Vec<String>,
        result: Result<(), String>,
    ) {
        self.repository_view.pull_reviewers_busy = false;
        match result {
            Ok(()) => {
                self.repository_view.pull_reviewers_errors.remove(&key);
                let reviewers = self.repository_view.pull_reviewers.entry(key).or_default();
                reviewers.retain(|existing| !remove.iter().any(|name| name == existing));
                for name in add {
                    if !reviewers.iter().any(|existing| existing == &name) {
                        reviewers.push(name);
                    }
                }
                self.repository_view.reviewer_draft.clear();
                self.set_status(tr("Reviewers updated."), false);
            }
            Err(err) => self.set_status(tr_fmt!("Failed to update reviewers: {}", err), true),
        }
    }

    pub fn set_pull_draft(&mut self, account_id: &str, repo: &str, number: u64, draft: bool) {
        let key = repo_items_key(account_id, repo);
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == account_id)
        else {
            return;
        };
        if self.is_demo(&account.id) {
            if let Some(pulls) = self.repository_view.pulls.get_mut(&key)
                && let Some(pull) = pulls.iter_mut().find(|pull| pull.number == number)
            {
                pull.draft = draft;
                pull.state = if draft {
                    ItemState::Draft
                } else if pull.state == ItemState::Draft {
                    ItemState::Open
                } else {
                    pull.state
                };
            }
            self.set_status(tr("Demo: draft state updated locally."), false);
            return;
        }
        self.repository_view.action_busy = true;
        self.worker.send(Command::SetPullDraft {
            account,
            repo: repo.to_owned(),
            number,
            draft,
        });
        self.set_status(tr("Updating draft state..."), false);
    }

    pub fn apply_issue_updated(&mut self, key: String, number: u64, result: Result<Issue, String>) {
        self.repository_view.action_busy = false;
        match result {
            Ok(issue) => {
                if let Some(items) = self.repository_view.issues.get_mut(&key)
                    && let Some(slot) = items.iter_mut().find(|item| item.number == number)
                {
                    *slot = issue;
                }
                self.repository_view.editing = false;
                self.set_status(tr("Issue updated."), false);
            }
            Err(err) => self.set_status(tr_fmt!("Failed to update issue: {}", err), true),
        }
    }

    pub fn apply_pull_request_updated(
        &mut self,
        key: String,
        number: u64,
        result: Result<PullRequest, String>,
    ) {
        self.repository_view.action_busy = false;
        match result {
            Ok(pull) => {
                if let Some(items) = self.repository_view.pulls.get_mut(&key)
                    && let Some(slot) = items.iter_mut().find(|item| item.number == number)
                {
                    *slot = pull;
                }
                self.repository_view.editing = false;
                self.set_status(tr("Pull request updated."), false);
            }
            Err(err) => self.set_status(tr_fmt!("Failed to update pull request: {}", err), true),
        }
    }

    fn ensure_repo_items(&mut self, force: bool) {
        let Some(selection) = self.repository_view.selection.clone() else {
            return;
        };
        let key = repo_items_key(&selection.account_id, &selection.full_name);
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|a| a.id == selection.account_id)
        else {
            return;
        };
        self.touch_repo_cache(&key);
        let page_tab = self.repository_view.page_tab;
        if !matches!(page_tab, RepoPageTab::Issues | RepoPageTab::PullRequests) {
            return;
        }

        if self.is_demo(&account.id) {
            self.repository_view
                .issues
                .entry(key.clone())
                .or_insert_with(|| demo::issues_for(&account, &selection.full_name));
            self.repository_view
                .pulls
                .entry(key)
                .or_insert_with(|| demo::pulls_for(&account, &selection.full_name));
            return;
        }

        let issues_slot = RepositoryTab::Issues.slot(&key);
        let pulls_slot = RepositoryTab::PullRequests.slot(&key);
        if force {
            self.repository_view.errors.remove(&issues_slot);
            self.repository_view.errors.remove(&pulls_slot);
        }

        if page_tab == RepoPageTab::Issues {
            let issues_missing = !self.repository_view.issues.contains_key(&key)
                && !self.repository_view.loading.contains(&issues_slot)
                && !self.repository_view.errors.contains_key(&issues_slot);
            if issues_missing {
                self.request_issues_page(&key, 1);
            }
        } else if page_tab == RepoPageTab::PullRequests {
            let pulls_missing = !self.repository_view.pulls.contains_key(&key)
                && !self.repository_view.loading.contains(&pulls_slot)
                && !self.repository_view.errors.contains_key(&pulls_slot);
            if pulls_missing {
                self.request_pulls_page(&key, 1);
            }
        }
        let _ = account;
    }
}

pub fn show(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette) {
    let Some(selection) = app.repository_view.selection.clone() else {
        card(ui, p, |ui| {
            ui.label(RichText::new(tr("No repository selected.")).color(p.muted));
        });
        ui.add_space(8.0);
        if ui.add(subtle_button(p, tr("< Back"))).clicked() {
            app.go_back();
        }
        return;
    };
    let key = repo_items_key(&selection.account_id, &selection.full_name);
    let repo = app.find_repo(&selection.account_id, &selection.full_name);
    app.ensure_repo_items(false);
    if matches!(
        app.repository_view.page_tab,
        RepoPageTab::Code | RepoPageTab::Activity
    ) {
        app.ensure_repo_browser();
    }
    // Fork metadata may only be discovered by the repository overview (for
    // example GitHub's repository list omits `parent`); fall back to it when
    // the cached repository entry has no upstream yet.
    let upstream = repo
        .as_ref()
        .and_then(|repo| repo.upstream.clone())
        .or_else(|| {
            app.repository_view
                .browser
                .repo_key
                .as_deref()
                .filter(|current| *current == key)
                .and(app.repository_view.browser.overview.as_ref())
                .and_then(|overview| overview.upstream.clone())
        });

    let count_branch = if app.repository_view.browser.branch.is_empty() {
        repo.as_ref()
            .map(|repo| repo.default_branch.clone())
            .unwrap_or_default()
    } else {
        app.repository_view.browser.branch.clone()
    };
    app.ensure_repo_commit_count(&count_branch);
    let commit_count = app
        .repository_view
        .commit_counts
        .get(&commit_count_cache_key(&key, &count_branch))
        .copied();

    // Repository header.
    app.ensure_repo_flags(&key);
    let repository_link = repo
        .as_ref()
        .map(|repo| repo.html_url.clone())
        .or_else(|| app.current_repository_url())
        .or_else(|| {
            app.all_accounts()
                .into_iter()
                .find(|account| account.id == selection.account_id)
                .map(|account| {
                    format!(
                        "{}/{}",
                        account.web_base().trim_end_matches('/'),
                        selection.full_name.trim_matches('/')
                    )
                })
        });
    let tracked = app.is_tracked(&selection.account_id, &selection.full_name);
    let flags = app.repository_view.repo_flags.get(&key).copied();
    let flags_busy = app.repository_view.repo_flags_busy;
    ui.horizontal(|ui| {
        if icons::icon_button(ui, p, icons::Icon::ArrowLeft, tr("Back")).clicked() {
            app.go_back();
        }
        let forge = app.forge_for(&selection.account_id);
        forge_dot(ui, p, &forge);
        let (owner, repo_name) = selection
            .full_name
            .split_once('/')
            .unwrap_or((selection.full_name.as_str(), ""));
        if clickable_name(ui, p, owner, true)
            .on_hover_text(tr_fmt!("View {}'s profile and repositories", owner))
            .clicked()
        {
            app.open_owner_profile(&selection.account_id, owner);
        }
        ui.label(
            RichText::new(tr_fmt!("/{repo_name}"))
                .heading()
                .color(p.text),
        );
        if let Some(repo) = &repo {
            if repo.private {
                badge(ui, p, tr("private"), p.canvas, p.muted);
            }
            if repo.fork {
                badge(ui, p, tr("fork"), p.brand_soft, p.brand_strong);
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            icons::menu_button(ui, p, icons::Icon::More, tr("More actions"), |ui| {
                if icons::menu_item(ui, p, icons::Icon::Fork, tr("Fork")) {
                    app.fork_repository(&key);
                    ui.close();
                }
                if let Some(url) = &repository_link
                    && icons::menu_item(ui, p, icons::Icon::Link, tr("Copy link"))
                {
                    ui.ctx().copy_text(url.clone());
                    app.set_status(tr_fmt!("Repository link copied: {}", url), false);
                    ui.close();
                }
                if app.current_repo_permissions().admin
                    && icons::menu_item(ui, p, icons::Icon::Settings, tr("Repository settings"))
                {
                    app.open_repo_settings();
                    ui.close();
                }
                if app.repository_view.repo_flags.contains_key(&key)
                    && app.current_repo_permissions().admin
                {
                    ui.separator();
                    if icons::menu_item(ui, p, icons::Icon::Trash, tr("Delete repository")) {
                        app.repository_view.delete_repo_confirm = true;
                        app.set_status(
                            "Click the red trash icon to confirm repository deletion.",
                            true,
                        );
                        ui.close();
                    }
                }
            });
            if let Some(url) = repository_link.clone()
                && icons::icon_button(ui, p, icons::Icon::External, tr("Open on forge")).clicked()
            {
                let _ = open::that(&url);
            }
            if let Some(flags) = flags {
                if icons::icon_toggle(
                    ui,
                    p,
                    icons::Icon::Pin,
                    tracked,
                    if tracked {
                        tr("Stop tracking repository")
                    } else {
                        tr("Track repository")
                    },
                )
                .clicked()
                {
                    app.toggle_tracked(&selection.account_id, &selection.full_name);
                }
                if ui
                    .add_enabled_ui(!flags_busy, |ui| {
                        icons::icon_toggle(
                            ui,
                            p,
                            icons::Icon::Eye,
                            flags.watched,
                            if flags.watched {
                                tr("Stop watching repository")
                            } else {
                                tr("Watch repository")
                            },
                        )
                    })
                    .inner
                    .clicked()
                {
                    app.toggle_watch(&key);
                }
                if ui
                    .add_enabled_ui(!flags_busy, |ui| {
                        icons::icon_toggle(
                            ui,
                            p,
                            icons::Icon::Star,
                            flags.starred,
                            if flags.starred {
                                tr("Unstar repository")
                            } else {
                                tr("Star repository")
                            },
                        )
                    })
                    .inner
                    .clicked()
                {
                    app.toggle_star(&key);
                }
            }
            if app.repository_view.delete_repo_confirm && app.current_repo_permissions().admin {
                if icons::icon_button(ui, p, icons::Icon::Close, tr("Cancel")).clicked() {
                    app.repository_view.delete_repo_confirm = false;
                }
                if icons::icon_button_colored(
                    ui,
                    p,
                    icons::Icon::Trash,
                    tr("Confirm delete repository"),
                    p.danger,
                )
                .clicked()
                {
                    app.delete_repository(&key);
                }
            }
        });
    });
    if let Some(upstream) = &upstream {
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr("Fork of")).small().color(p.muted));
            if clickable_name(ui, p, &upstream.full_name, true)
                .on_hover_text(tr("Open the upstream repository inside Jigit"))
                .clicked()
            {
                app.open_repository(&selection.account_id, &upstream.full_name);
            }
            if icons::icon_button(ui, p, icons::Icon::External, tr("Open upstream on forge"))
                .clicked()
            {
                let _ = open::that(&upstream.html_url);
            }
        });
    }
    if let Some(description) = repo.as_ref().and_then(|r| r.description.as_deref()) {
        ui.label(RichText::new(description).color(p.muted));
    }
    if let Some(repo) = &repo {
        if repo.archived {
            badge(ui, p, tr("archived"), p.gold_soft, p.warning);
        }
        if let Some(homepage) = repo
            .homepage
            .as_deref()
            .filter(|value| !value.trim().is_empty())
        {
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr("Homepage")).small().color(p.muted));
                if clickable_name_colored(ui, p, homepage, p.brand_strong, false)
                    .on_hover_text(tr("Open homepage"))
                    .clicked()
                {
                    let _ = open::that(homepage);
                }
            });
        }
        if !repo.topics.is_empty() {
            ui.horizontal_wrapped(|ui| {
                for topic in &repo.topics {
                    badge(ui, p, &format!("#{topic}"), p.canvas, p.muted);
                }
            });
        }
    }
    if app.repository_view.repo_settings_open && app.current_repo_permissions().admin {
        repo_settings_form(app, ui, p, &selection.account_id, &selection.full_name);
    }
    if let Some(repo) = &repo {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(tr_fmt!("Default branch: {}", repo.default_branch))
                    .small()
                    .color(p.muted),
            );
            if let Some(count) = commit_count {
                ui.label(RichText::new(tr("·")).small().color(p.muted));
                ui.label(
                    RichText::new(tr_fmt!(
                        "{count} {}",
                        if count == 1 { "commit" } else { "commits" }
                    ))
                    .small()
                    .color(p.muted),
                );
            }
            ui.label(RichText::new(tr("·")).small().color(p.muted));
            ui.label(
                RichText::new(tr_fmt!("{} stars", repo.stars))
                    .small()
                    .color(p.muted),
            );
            ui.label(RichText::new(tr("·")).small().color(p.muted));
            ui.label(
                RichText::new(tr_fmt!("{} forks", repo.forks))
                    .small()
                    .color(p.muted),
            );
            if let Some(language) = &repo.language {
                ui.label(RichText::new(tr("·")).small().color(p.muted));
                ui.label(RichText::new(language).small().color(p.muted));
            }
        });
    }
    ui.add_space(8.0);

    if app.repository_view.commit_detail.is_some() {
        app.ensure_commit_detail();
        show_commit_detail(app, ui, p);
        return;
    }
    if app.repository_view.selected_tag.is_some() {
        show_tag_detail(app, ui, p);
        return;
    }

    // Codeberg-style repository tabs.
    let issue_count = app.repository_view.issues.get(&key).map(Vec::len);
    let pull_count = app.repository_view.pulls.get(&key).map(Vec::len);
    let release_count = app.repository_view.releases.get(&key).map(Vec::len);
    let tabs = [
        (RepoPageTab::Code, "Code".to_owned()),
        (
            RepoPageTab::Issues,
            match issue_count {
                Some(count) => tr_fmt!("Issues ({})", count),
                None => match repo.as_ref() {
                    Some(repo) => tr_fmt!("Issues ({})", repo.open_issues),
                    None => "Issues".to_owned(),
                },
            },
        ),
        (
            RepoPageTab::PullRequests,
            match pull_count {
                Some(count) => tr_fmt!("Pull requests ({})", count),
                None => "Pull requests".to_owned(),
            },
        ),
        (
            RepoPageTab::Releases,
            match release_count {
                Some(count) => tr_fmt!("Releases ({})", count),
                None => "Releases".to_owned(),
            },
        ),
        (
            RepoPageTab::Activity,
            match commit_count {
                Some(count) => tr_fmt!("Commits ({})", count),
                None => "Commits".to_owned(),
            },
        ),
    ];
    repo_tabs(app, ui, p, &tabs);
    ui.add_space(8.0);

    match app.repository_view.page_tab {
        RepoPageTab::Code => code_tab(app, ui, p, &key),
        RepoPageTab::Issues => issues_panel(app, ui, p, &key),
        RepoPageTab::PullRequests => pulls_panel(app, ui, p, &key),
        RepoPageTab::Releases => releases_tab(app, ui, p, &key),
        RepoPageTab::Activity => activity_tab(app, ui, p, &key),
    }
}

fn repo_tabs(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette, tabs: &[(RepoPageTab, String)]) {
    let response = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (tab, label) in tabs {
                let selected = app.repository_view.page_tab == *tab;
                let text_width = ui
                    .painter()
                    .layout_no_wrap(label.clone(), egui::FontId::proportional(15.5), p.text)
                    .size()
                    .x;
                let (rect, response) = ui
                    .allocate_exact_size(egui::vec2(text_width + 32.0, 46.0), egui::Sense::click());
                let hover_t = ui.ctx().animate_bool_with_time(
                    ui.make_persistent_id(("repo_tab_hover", label)),
                    response.hovered() && !selected,
                    0.14,
                );
                let fill = if selected {
                    p.panel
                } else {
                    super::lerp_color(p.canvas, p.panel, hover_t)
                };
                let text_color = if selected { p.brand_strong } else { p.text };
                let painter = ui.painter();
                painter.rect_filled(
                    egui::Rect::from_min_size(
                        rect.left_top(),
                        egui::vec2(rect.width(), rect.height() - 2.0),
                    ),
                    egui::CornerRadius {
                        nw: 7,
                        ne: 7,
                        sw: 0,
                        se: 0,
                    },
                    fill,
                );
                let galley = painter.layout_no_wrap(
                    label.clone(),
                    egui::FontId::proportional(15.5),
                    text_color,
                );
                let pos = rect.center() - galley.size() / 2.0 + egui::vec2(0.0, -1.0);
                painter.add(egui::Shape::galley(pos, galley, text_color));
                if selected {
                    painter.rect_filled(
                        egui::Rect::from_min_max(
                            egui::pos2(rect.left() + 8.0, rect.bottom() - 4.0),
                            egui::pos2(rect.right() - 8.0, rect.bottom()),
                        ),
                        2.0,
                        p.brand,
                    );
                }
                let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
                if response.clicked() && !selected {
                    app.repository_view.page_tab = *tab;
                    match tab {
                        RepoPageTab::Issues => {
                            app.repository_view.tab = RepositoryTab::Issues;
                            app.repository_view.selected_item = None;
                            app.repository_view.reset_item_forms();
                        }
                        RepoPageTab::PullRequests => {
                            app.repository_view.tab = RepositoryTab::PullRequests;
                            app.repository_view.selected_item = None;
                            app.repository_view.reset_item_forms();
                        }
                        _ => {}
                    }
                }
            }
        })
        .response
        .rect;
    ui.painter().hline(
        response.x_range(),
        response.bottom(),
        egui::Stroke::new(1.0, p.border),
    );
}

fn issues_panel(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette, key: &str) {
    if let Some(selection) = app.repository_view.selection.clone() {
        ui.horizontal(|ui| {
            if icons::labeled_button(
                ui,
                p,
                icons::Icon::Plus,
                tr("New issue"),
                tr("Create a new issue in this repository"),
            )
            .clicked()
            {
                app.open_compose_for_repository(
                    super::compose::ComposeMode::Issue,
                    &selection.account_id,
                    &selection.full_name,
                );
            }
        });
        ui.add_space(6.0);
    }
    let slot = tr_fmt!("{}:issues", key);
    if let Some(error) = app.repository_view.errors.get(&slot).cloned() {
        status_line(ui, p, &tr_fmt!("Could not load issues: {}", error), true);
        ui.add_space(8.0);
        if ui.add(subtle_button(p, tr("Retry"))).clicked() {
            app.retry_repository_load();
        }
        return;
    }
    match app.repository_view.issues.get(key).map(Vec::len) {
        Some(issues_len) => show_issues(app, ui, p, key, issues_len),
        None => loading_state(ui, p, &app.repository_view.loading, &slot, "issues"),
    }
}

fn pulls_panel(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette, key: &str) {
    if let Some(selection) = app.repository_view.selection.clone() {
        ui.horizontal(|ui| {
            if icons::labeled_button(
                ui,
                p,
                icons::Icon::Plus,
                tr("New pull request"),
                tr("Create a new pull request in this repository"),
            )
            .clicked()
            {
                app.open_compose_for_repository(
                    super::compose::ComposeMode::PullRequest,
                    &selection.account_id,
                    &selection.full_name,
                );
            }
        });
        ui.add_space(6.0);
    }
    let slot = tr_fmt!("{}:pulls", key);
    if let Some(error) = app.repository_view.errors.get(&slot).cloned() {
        status_line(
            ui,
            p,
            &tr_fmt!("Could not load pull requests: {}", error),
            true,
        );
        ui.add_space(8.0);
        if ui.add(subtle_button(p, tr("Retry"))).clicked() {
            app.retry_repository_load();
        }
        return;
    }
    match app.repository_view.pulls.get(key).map(Vec::len) {
        Some(pulls_len) => show_pulls(app, ui, p, key, pulls_len),
        None => loading_state(ui, p, &app.repository_view.loading, &slot, "pull requests"),
    }
}

fn browser_overview(
    app: &mut JigitApp,
    ui: &mut egui::Ui,
    p: &Palette,
    key: &str,
) -> Option<std::sync::Arc<RepoOverview>> {
    if let Some(error) = app.repository_view.browser.error.clone() {
        status_line(
            ui,
            p,
            &tr_fmt!("Could not load repository: {}", error),
            true,
        );
        ui.add_space(8.0);
        if ui.add(subtle_button(p, tr("Retry"))).clicked() {
            app.retry_repo_browser();
        }
        return None;
    }
    match app.repository_view.browser.overview.clone() {
        Some(overview) if app.repository_view.browser.repo_key.as_deref() == Some(key) => {
            Some(overview)
        }
        _ => {
            card(ui, p, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new(tr("Loading repository...")).color(p.muted));
                });
            });
            None
        }
    }
}

fn commit_detail_cache_key(repo_key: &str, sha: &str) -> String {
    tr_fmt!("{}::detail::{}", repo_key, sha)
}

fn commit_count_cache_key(repo_key: &str, branch: &str) -> String {
    tr_fmt!("{}::count::{}", repo_key, branch)
}

fn looks_like_file_path(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    if name.contains('.') {
        return true;
    }
    matches!(
        name.as_str(),
        "license"
            | "licence"
            | "readme"
            | "makefile"
            | "dockerfile"
            | "codeowners"
            | "changelog"
            | "authors"
            | "notice"
            | "copying"
            | "gemfile"
            | "rakefile"
            | "procfile"
            | "justfile"
    )
}

fn is_image_path(path: &str) -> bool {
    path.rsplit_once('.').is_some_and(|(_, extension)| {
        matches!(
            extension.to_ascii_lowercase().as_str(),
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "svg" | "avif"
        )
    })
}

fn format_size(size: u64) -> String {
    if size >= 1024 * 1024 {
        tr_fmt!("{:.1} MB", size as f64 / (1024.0 * 1024.0))
    } else if size >= 1024 {
        tr_fmt!("{:.1} KB", size as f64 / 1024.0)
    } else {
        tr_fmt!("{} B", size)
    }
}

fn raw_base_for(app: &JigitApp, branch: &str) -> Option<String> {
    let selection = app.repository_view.selection.as_ref()?;
    let account = app
        .all_accounts()
        .into_iter()
        .find(|account| account.id == selection.account_id)?;
    let (owner, repo) = selection.full_name.split_once('/')?;
    if account.forge == ForgeKind::GITHUB {
        if account.host.eq_ignore_ascii_case("github.com") {
            Some(tr_fmt!(
                "https://raw.githubusercontent.com/{}/{}/{}",
                owner,
                repo,
                branch
            ))
        } else {
            Some(tr_fmt!(
                "https://{}/{owner}/{repo}/raw/{branch}",
                account.host
            ))
        }
    } else {
        Some(tr_fmt!(
            "{}/{}/raw/branch/{branch}",
            account.web_base(),
            selection.full_name
        ))
    }
}

fn author_initials(author: &str) -> String {
    let initials: String = author
        .split_whitespace()
        .filter_map(|word| word.chars().next())
        .take(2)
        .collect();
    if initials.is_empty() {
        "?".to_owned()
    } else {
        initials.to_uppercase()
    }
}

fn commit_avatar(
    app: &mut JigitApp,
    ui: &mut egui::Ui,
    p: &Palette,
    forge: &ForgeKind,
    author: &str,
    avatar_url: Option<&str>,
    size: f32,
) {
    app.ensure_avatar(avatar_url);
    let texture = app.avatar_texture(avatar_url);
    let initials = author_initials(author);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    super::avatars::paint_avatar(
        ui,
        rect,
        p,
        &initials,
        forge,
        texture.as_ref(),
        size * 0.22,
        size * 0.42,
    );
}

fn show_file_viewer(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette, file_path: &str) {
    let is_image = is_image_path(file_path);
    if is_image {
        app.ensure_repo_file_image();
    }
    app.ensure_file_history();

    ui.horizontal(|ui| {
        ui.label(RichText::new(file_path).size(17.0).strong().color(p.text));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if let Some(file) = &app.repository_view.browser.file
                && let Some(url) = &file.html_url
            {
                link_button(ui, p, tr("Open on forge"), url);
            }
        });
    });
    ui.add_space(8.0);

    if let Some(error) = app.repository_view.browser.file_error.clone() {
        status_line(ui, p, &tr_fmt!("Could not load file: {}", error), true);
        ui.add_space(8.0);
        if ui.add(subtle_button(p, tr("Retry"))).clicked() {
            app.retry_repo_file();
        }
        return;
    }

    let Some(file) = app.repository_view.browser.file.clone() else {
        card(ui, p, |ui| {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(tr("Loading file...")).color(p.muted));
            });
        });
        return;
    };

    ui.horizontal_wrapped(|ui| {
        if let Some(size) = file.size {
            ui.label(RichText::new(format_size(size)).small().color(p.muted));
        }
        if let Some(content) = &file.content
            && ui
                .add(subtle_button(p, tr("Copy")))
                .on_hover_text(tr("Copy file contents"))
                .clicked()
        {
            ui.ctx().copy_text(content.to_string());
            app.set_status(tr("File contents copied."), false);
        }
        if file.content.is_some()
            && app.repository_view.file_edit.is_none()
            && app.current_repo_permissions().push
            && ui
                .add(subtle_button(p, tr("Edit")))
                .on_hover_text(tr("Edit this file and commit the change"))
                .clicked()
        {
            app.repository_view.file_edit = Some(FileEditForm {
                content: file.content.as_deref().unwrap_or_default().to_owned(),
                message: String::new(),
                saving: false,
            });
        }
        let history_label = if app.repository_view.browser.show_file_history {
            "Hide history"
        } else {
            "History"
        };
        if ui
            .add(subtle_button(p, history_label))
            .on_hover_text(tr("Show commits that touched this file"))
            .clicked()
        {
            let browser = &mut app.repository_view.browser;
            browser.show_file_history = !browser.show_file_history;
        }
        if app.repository_view.browser.show_file_history {
            file_history_section(app, ui, p, file_path);
        }
    });
    ui.add_space(6.0);
    if app.repository_view.browser.show_file_history {
        file_history_card(app, ui, p);
        ui.add_space(8.0);
    }

    if let Some(mut form) = app.repository_view.file_edit.clone() {
        card(ui, p, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(
                RichText::new(tr_fmt!("Editing {}", file.path))
                    .strong()
                    .color(p.text),
            );
            ui.add_space(4.0);
            egui::ScrollArea::vertical()
                .id_salt("repo_file_editor")
                .max_height(520.0)
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut form.content)
                            .code_editor()
                            .desired_width(f32::INFINITY)
                            .desired_rows(22),
                    );
                });
            ui.add_space(6.0);
            let label = ui.label(
                RichText::new(tr("Commit message"))
                    .small()
                    .strong()
                    .color(p.muted),
            );
            ui.add(
                egui::TextEdit::singleline(&mut form.message)
                    .hint_text(tr("Describe your change..."))
                    .desired_width(380.0),
            )
            .labelled_by(label.id);
            ui.add_space(4.0);
            let mut save = false;
            let mut cancel = false;
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(!form.saving, primary_button(p, tr("Commit change")))
                    .clicked()
                {
                    save = true;
                }
                if ui
                    .add_enabled(!form.saving, subtle_button(p, tr("Cancel")))
                    .clicked()
                {
                    cancel = true;
                }
                if form.saving {
                    ui.spinner();
                    ui.label(
                        RichText::new(tr("Committing change..."))
                            .small()
                            .color(p.muted),
                    );
                }
            });
            if cancel {
                app.repository_view.file_edit = None;
            } else if save {
                app.repository_view.file_edit = Some(form);
                app.save_repo_file_edit();
            } else {
                app.repository_view.file_edit = Some(form);
            }
        });
        return;
    }

    if is_image {
        card(ui, p, |ui| {
            ui.set_min_width(ui.available_width());
            if let Some(error) = app.repository_view.browser.file_raw_error.clone() {
                status_line(ui, p, &tr_fmt!("Could not load image: {}", error), true);
                ui.add_space(6.0);
                if ui.add(subtle_button(p, tr("Retry"))).clicked() {
                    let browser = &mut app.repository_view.browser;
                    browser.file_raw_error = None;
                    browser.file_raw_loading = false;
                }
                return;
            }
            let Some(texture) = app.repository_view.file_image.clone() else {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new(tr("Loading image preview...")).color(p.muted));
                });
                return;
            };
            let natural = texture.resolution_vec2();
            let max_width = (ui.available_width() - 24.0).max(120.0);
            let max_height = 640.0;
            let scale = (max_width / natural.x.max(1.0))
                .min(max_height / natural.y.max(1.0))
                .min(1.0);
            let size = egui::vec2((natural.x * scale).max(1.0), (natural.y * scale).max(1.0));
            ui.vertical_centered(|ui| {
                ui.add(egui::Image::new((texture.id(), size)).corner_radius(6.0));
            });
        });
        return;
    }

    let is_markdown = file.path.rsplit_once('.').is_some_and(|(_, extension)| {
        matches!(
            extension.to_ascii_lowercase().as_str(),
            "md" | "markdown" | "mdown" | "mkd"
        )
    });
    let parent_dir = file
        .path
        .rsplit_once('/')
        .map(|(parent, _)| parent)
        .unwrap_or("");
    let branch = app.repository_view.browser.branch.clone();
    let markdown_link_context = if is_markdown {
        app.markdown_link_context(parent_dir)
            .map(|context| super::markdown::RepoLinkContext {
                branch: branch.clone(),
                ..context
            })
    } else {
        None
    };
    let markdown_raw_base = if is_markdown {
        raw_base_for(app, &branch).map(|base| {
            if parent_dir.is_empty() {
                base
            } else {
                tr_fmt!("{}/{}", base.trim_end_matches('/'), parent_dir)
            }
        })
    } else {
        None
    };

    card(ui, p, |ui| {
        ui.set_min_width(ui.available_width());
        let Some(content) = file.content.as_deref() else {
            ui.label(
                RichText::new(
                    "Preview is not available for binary files or files larger than the forge inline limit.",
                )
                .color(p.muted),
            );
            return;
        };
        if content.is_empty() {
            ui.label(RichText::new(tr("This file is empty.")).color(p.muted));
            return;
        }
        if is_markdown {
            super::markdown::render_markdown_with_repo(
                app,
                ui,
                p,
                content,
                markdown_raw_base.as_deref(),
                markdown_link_context.as_ref(),
            );
            return;
        }
        const MAX_PREVIEW_LINES: usize = 1500;
        const ROW_HEIGHT: f32 = 18.0;
        let language = super::highlight::language_from_path(&file.path);
        let theme = app.config.theme;
        let lines: Vec<&str> = content.lines().collect();
        let shown = lines.len().min(MAX_PREVIEW_LINES);
        egui::ScrollArea::both()
            .id_salt("repo_file_viewer")
            .max_height(620.0)
            .auto_shrink([false, true])
            .show_rows(ui, ROW_HEIGHT, shown, |ui, range| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for index in range {
                    let line = lines[index];
                    ui.horizontal(|ui| {
                        ui.allocate_ui_with_layout(
                            egui::vec2(44.0, ROW_HEIGHT),
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                ui.label(
                                    RichText::new((index + 1).to_string())
                                        .monospace()
                                        .size(11.0)
                                        .color(p.muted),
                                );
                            },
                        );
                        let text = if line.is_empty() { " " } else { line };
                        let job = app.highlight_cache.line(p, theme, language, text, 12.0);
                        ui.add(
                            egui::Label::new(job)
                                .selectable(true)
                                .wrap_mode(egui::TextWrapMode::Extend),
                        );
                    });
                }
            });
        if lines.len() > shown {
            ui.add_space(4.0);
            ui.label(
                RichText::new(tr_fmt!(
                    "Showing the first {} of {} lines. Open on forge to see the whole file.",
                    shown,
                    lines.len()
                ))
                .small()
                .color(p.muted),
            );
        }
    });
}

fn file_history_section(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette, _path: &str) {
    let loading = app.repository_view.browser.file_history_loading;
    if loading {
        ui.spinner();
    } else if let Some(error) = app.repository_view.browser.file_history_error.clone()
        && ui
            .add(subtle_button(p, tr("Retry history")))
            .on_hover_text(tr_fmt!("Could not load history: {}", error))
            .clicked()
    {
        app.repository_view.browser.file_history_error = None;
        app.repository_view.browser.file_history_loading = false;
    }
}

fn file_history_card(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette) {
    let Some(commits) = app.repository_view.browser.file_history.clone() else {
        if app.repository_view.browser.file_history_loading {
            card(ui, p, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new(tr("Loading file history...")).color(p.muted));
                });
            });
        }
        return;
    };
    card(ui, p, |ui| {
        ui.set_min_width(ui.available_width());
        ui.label(
            RichText::new(tr("File history"))
                .small()
                .strong()
                .color(p.muted),
        );
        ui.add_space(4.0);
        if commits.is_empty() {
            ui.label(
                RichText::new(tr("No commits touching this file were returned."))
                    .small()
                    .color(p.muted),
            );
            return;
        }
        let forge = app
            .repository_view
            .selection
            .as_ref()
            .map(|selection| app.forge_for(&selection.account_id))
            .unwrap_or_else(|| ForgeKind::GITHUB.into());
        for (index, commit) in commits.iter().enumerate() {
            if index > 0 {
                ui.separator();
            }
            ui.horizontal(|ui| {
                commit_avatar(
                    app,
                    ui,
                    p,
                    &forge,
                    &commit.author,
                    commit.avatar_url.as_deref(),
                    22.0,
                );
                commit_checks_dot(app, ui, p, &commit.sha);
                let short: String = commit.sha.chars().take(7).collect();
                if clickable_name(ui, p, &short, true)
                    .on_hover_text(tr("Open commit details"))
                    .clicked()
                {
                    app.open_commit_detail(commit.sha.clone());
                }
                if clickable_name(ui, p, &commit.message, false)
                    .on_hover_text(tr("Open commit details"))
                    .clicked()
                {
                    app.open_commit_detail(commit.sha.clone());
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(date) = commit.date {
                        ui.label(
                            RichText::new(super::relative_time(date))
                                .small()
                                .color(p.muted),
                        );
                    }
                    ui.label(RichText::new(&commit.author).small().color(p.muted));
                });
            });
        }
    });
}

fn code_tab(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette, key: &str) {
    let Some(overview) = browser_overview(app, ui, p, key) else {
        return;
    };
    let account_id = app
        .repository_view
        .selection
        .as_ref()
        .map(|selection| selection.account_id.clone())
        .unwrap_or_default();
    let forge = app
        .repository_view
        .selection
        .as_ref()
        .map(|selection| app.forge_for(&selection.account_id))
        .unwrap_or_else(|| ForgeKind::GITHUB.into());
    let raw_base = raw_base_for(app, &overview.branch);
    let readme_link_context =
        app.markdown_link_context("")
            .map(|context| super::markdown::RepoLinkContext {
                branch: overview.branch.clone(),
                ..context
            });
    let current_branch = overview.branch.clone();
    ui.horizontal(|ui| {
        let mut selected = current_branch.clone();
        egui::ComboBox::new(
            "repo_branch",
            RichText::new(tr("Branch")).small().strong().color(p.muted),
        )
        .selected_text(&selected)
        .show_ui(ui, |ui| {
            for branch in &overview.branches {
                ui.selectable_value(&mut selected, branch.clone(), branch);
            }
        });
        if selected != current_branch {
            app.set_repo_branch(selected);
        }
        if !overview.path.is_empty() {
            ui.add_space(6.0);
            if ui.add(subtle_button(p, tr("Root"))).clicked() {
                app.open_repo_path(String::new());
            }
            let mut accumulated = String::new();
            for (index, segment) in overview.path.split('/').enumerate() {
                if !accumulated.is_empty() {
                    accumulated.push('/');
                }
                accumulated.push_str(segment);
                ui.label(RichText::new(tr("/")).color(p.muted));
                let target = accumulated.clone();
                if ui.add(subtle_button(p, segment)).clicked() {
                    app.open_repo_path(target);
                }
                let _ = index;
            }
        }
    });
    ui.add_space(8.0);

    if let Some(file_path) = app.repository_view.browser.file_path.clone() {
        app.ensure_repo_file();
        show_file_viewer(app, ui, p, &file_path);
        return;
    }

    app.ensure_repo_languages();
    let languages = app
        .repository_view
        .languages
        .get(key)
        .cloned()
        .unwrap_or_default();
    if !languages.is_empty() {
        language_bar(ui, p, &languages);
        ui.add_space(6.0);
    }

    if let Some(commit) = overview.commits.first() {
        egui::Frame::default()
            .fill(p.panel)
            .stroke(egui::Stroke::new(1.0, p.border))
            .corner_radius(6.0)
            .inner_margin(egui::Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    commit_avatar(
                        app,
                        ui,
                        p,
                        &forge,
                        &commit.author,
                        commit.avatar_url.as_deref(),
                        24.0,
                    );
                    ui.add_space(4.0);
                    if clickable_name(ui, p, &commit.author, true)
                        .on_hover_text(tr_fmt!("View {}'s profile", commit.author))
                        .clicked()
                    {
                        app.open_owner_profile(&account_id, &commit.author);
                    }
                    commit_checks_dot(app, ui, p, &commit.sha);
                    let short: String = commit.sha.chars().take(7).collect();
                    badge(ui, p, &short, p.canvas, p.muted);
                    let clicked = clickable_name_colored(ui, p, &commit.message, p.text, false)
                        .on_hover_text(tr("View commit changes"))
                        .clicked();
                    if clicked {
                        app.open_commit_detail(commit.sha.clone());
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if let Some(date) = commit.date {
                            ui.label(
                                RichText::new(super::relative_time(date))
                                    .small()
                                    .color(p.muted),
                            );
                        }
                    });
                });
            });
        ui.add_space(8.0);
    }

    app.ensure_repo_entry_commits();
    let commits_loading = app.repository_view.browser.entry_commits_loading;
    let commits_error = app.repository_view.browser.entry_commits_error.clone();
    card(ui, p, |ui| {
        if overview.entries.is_empty() {
            ui.label(
                RichText::new(tr("No files in this directory on the selected branch."))
                    .color(p.muted),
            );
        }
        let row_width = ui.available_width();
        let name_width = (row_width * 0.25).clamp(120.0, 280.0);
        let commit_width = (row_width - name_width - 200.0).clamp(80.0, 520.0);
        if !overview.entries.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(34.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(name_width, 18.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.set_min_width(name_width);
                        ui.label(RichText::new(tr("Name")).small().strong().color(p.muted));
                    },
                );
                ui.add_space(24.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(commit_width, 18.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.set_min_width(commit_width);
                        ui.label(
                            RichText::new(tr("Last commit"))
                                .small()
                                .strong()
                                .color(p.muted),
                        );
                        if commits_loading {
                            ui.spinner();
                        }
                    },
                );
            });
            if let Some(error) = &commits_error {
                ui.label(
                    RichText::new(tr_fmt!("Could not load file commits: {}", error))
                        .small()
                        .color(p.danger),
                );
            }
            ui.separator();
        }
        for (index, entry) in overview.entries.iter().enumerate() {
            if index > 0 {
                ui.separator();
            }
            ui.horizontal(|ui| {
                if entry.is_dir {
                    badge(ui, p, tr("dir"), p.brand_soft, p.brand_strong);
                } else {
                    badge(ui, p, tr("file"), p.canvas, p.muted);
                }
                let name_clicked =
                    clickable_name_sized(ui, p, &entry.name, p.text, true, name_width)
                        .on_hover_text(if entry.is_dir {
                            tr_fmt!("Open directory {}", entry.path)
                        } else {
                            tr_fmt!("Read {} in Jigit", entry.path)
                        })
                        .clicked();
                if name_clicked {
                    if entry.is_dir {
                        app.open_repo_path(entry.path.clone());
                    } else {
                        app.open_repo_file(entry.path.clone());
                    }
                }
                ui.add_space(2.0);
                if let Some(commit) = &entry.last_commit {
                    commit_avatar(
                        app,
                        ui,
                        p,
                        &forge,
                        &commit.author,
                        commit.avatar_url.as_deref(),
                        20.0,
                    );
                    ui.add_space(2.0);
                    let short: String = commit.sha.chars().take(7).collect();
                    let tooltip = tr_fmt!(
                        "{}\n{} · {}{}",
                        commit.message,
                        commit.author,
                        short,
                        commit
                            .date
                            .map(|date| tr_fmt!(" · {}", date.format("%Y-%m-%d %H:%M UTC")))
                            .unwrap_or_default()
                    );
                    let clicked =
                        clickable_name_sized(ui, p, &commit.message, p.muted, false, commit_width)
                            .on_hover_text(tr_fmt!("{}\nClick to view the commit diff", tooltip))
                            .clicked();
                    if clicked {
                        app.open_commit_detail(commit.sha.clone());
                    }
                } else {
                    ui.add_space(22.0);
                    let (rect, _) = ui
                        .allocate_exact_size(egui::vec2(commit_width, 20.0), egui::Sense::hover());
                    ui.painter().text(
                        rect.left_center() + egui::vec2(3.0, 0.0),
                        egui::Align2::LEFT_CENTER,
                        "—",
                        egui::FontId::proportional(13.0),
                        p.muted,
                    );
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let size_text = entry
                        .size
                        .map(format_size)
                        .unwrap_or_else(|| "—".to_owned());
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(76.0, 22.0), egui::Sense::hover());
                    ui.painter().text(
                        rect.right_center(),
                        egui::Align2::RIGHT_CENTER,
                        size_text,
                        egui::FontId::proportional(11.0),
                        p.muted,
                    );
                    if let Some(commit) = &entry.last_commit
                        && let Some(date) = commit.date
                    {
                        ui.label(
                            RichText::new(super::relative_time(date))
                                .small()
                                .color(p.muted),
                        );
                    }
                });
            });
        }
    });
    ui.add_space(12.0);

    if let Some(readme) = &overview.readme {
        card(ui, p, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(&readme.path).strong().color(p.text));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(url) = &readme.html_url {
                        link_button(ui, p, tr("Open on forge"), url);
                    }
                });
            });
            ui.separator();
            ui.add_space(6.0);
            super::markdown::render_markdown_with_repo(
                app,
                ui,
                p,
                &readme.content,
                raw_base.as_deref(),
                readme_link_context.as_ref(),
            );
        });
    } else if overview.path.is_empty() {
        card(ui, p, |ui| {
            ui.label(RichText::new(tr("No README found on this branch.")).color(p.muted));
        });
    }
    super::local_git::show(app, ui, p);
}

fn repo_settings_form(
    app: &mut JigitApp,
    ui: &mut egui::Ui,
    p: &Palette,
    account_id: &str,
    repo_name: &str,
) {
    let mut save = false;
    let mut cancel = false;
    card(ui, p, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(tr("Repository settings"))
                    .strong()
                    .color(p.text),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icons::icon_button(ui, p, icons::Icon::Close, tr("Cancel")).clicked() {
                    cancel = true;
                }
            });
        });
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            let label = ui.label(
                RichText::new(tr("Description"))
                    .small()
                    .strong()
                    .color(p.muted),
            );
            ui.add(
                egui::TextEdit::singleline(&mut app.repository_view.settings_description)
                    .desired_width(360.0),
            )
            .labelled_by(label.id);
            let label = ui.label(
                RichText::new(tr("Homepage"))
                    .small()
                    .strong()
                    .color(p.muted),
            );
            ui.add(
                egui::TextEdit::singleline(&mut app.repository_view.settings_homepage)
                    .hint_text("https://example.org")
                    .desired_width(240.0),
            )
            .labelled_by(label.id);
        });
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            let label = ui.label(RichText::new(tr("Topics")).small().strong().color(p.muted));
            ui.add(
                egui::TextEdit::singleline(&mut app.repository_view.settings_topics)
                    .hint_text(tr("rust, cli, desktop"))
                    .desired_width(360.0),
            )
            .labelled_by(label.id);
            let label = ui.label(
                RichText::new(tr("Default branch"))
                    .small()
                    .strong()
                    .color(p.muted),
            );
            ui.add(
                egui::TextEdit::singleline(&mut app.repository_view.settings_default_branch)
                    .hint_text("main")
                    .desired_width(140.0),
            )
            .labelled_by(label.id);
            ui.checkbox(
                &mut app.repository_view.settings_archived,
                RichText::new(tr("Archived")).color(p.text),
            );
        });
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            let label = ui.label(
                RichText::new(tr("New name"))
                    .small()
                    .strong()
                    .color(p.muted),
            );
            let current_name = repo_name.rsplit('/').next().unwrap_or(repo_name);
            ui.add(
                egui::TextEdit::singleline(&mut app.repository_view.settings_new_name)
                    .hint_text(current_name)
                    .desired_width(180.0),
            )
            .labelled_by(label.id);
            let label = ui.label(
                RichText::new(tr("Transfer to owner"))
                    .small()
                    .strong()
                    .color(p.muted),
            );
            let current_owner = repo_name
                .rsplit_once('/')
                .map(|(owner, _)| owner)
                .unwrap_or_default();
            let keep_label = tr_fmt!("Keep current (@{})", current_owner);
            let selected_text = if app.repository_view.settings_new_owner.trim().is_empty() {
                keep_label.clone()
            } else {
                app.repository_view.settings_new_owner.clone()
            };
            let account_username = app
                .all_accounts()
                .into_iter()
                .find(|account| account.id == account_id)
                .map(|account| account.username)
                .unwrap_or_default();
            let mut choices: Vec<String> = Vec::new();
            if !account_username.is_empty() {
                choices.push(account_username.clone());
            }
            for owner in &app.repository_view.settings_owners {
                if !owner.is_empty()
                    && !choices
                        .iter()
                        .any(|existing| existing.eq_ignore_ascii_case(owner))
                {
                    choices.push(owner.clone());
                }
            }
            let selected_value = app.repository_view.settings_new_owner.trim().to_owned();
            if !selected_value.is_empty()
                && !choices
                    .iter()
                    .any(|existing| existing.eq_ignore_ascii_case(&selected_value))
            {
                choices.push(selected_value);
            }
            egui::ComboBox::new("repo_settings_owner", "")
                .selected_text(RichText::new(&selected_text).small().color(p.text))
                .width(200.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut app.repository_view.settings_new_owner,
                        String::new(),
                        &keep_label,
                    );
                    for owner in &choices {
                        let label = if owner.eq_ignore_ascii_case(&account_username) {
                            tr_fmt!("{} (personal)", owner)
                        } else {
                            owner.clone()
                        };
                        ui.selectable_value(
                            &mut app.repository_view.settings_new_owner,
                            owner.clone(),
                            label,
                        );
                    }
                })
                .response
                .labelled_by(label.id)
                .on_hover_text(tr(
                    "Pick a personal account or organization/group to transfer the repository to",
                ));
            if app.repository_view.settings_owners_loading {
                ui.spinner();
            }
            if let Some(error) = app.repository_view.settings_owners_error.clone() {
                ui.label(
                    RichText::new(tr_fmt!("Could not load owners: {}", error))
                        .small()
                        .color(p.danger),
                );
                if ui.add(subtle_button(p, tr("Retry"))).clicked() {
                    app.retry_repo_settings_owners(account_id);
                }
                ui.add(
                    egui::TextEdit::singleline(&mut app.repository_view.settings_new_owner)
                        .hint_text(tr_fmt!("current: {}", current_owner))
                        .desired_width(140.0),
                );
            }
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    !app.repository_view.settings_busy,
                    primary_button(p, tr("Save settings")),
                )
                .clicked()
            {
                save = true;
            }
            if ui.add(subtle_button(p, tr("Cancel"))).clicked() {
                cancel = true;
            }
            if app.repository_view.settings_busy {
                ui.spinner();
            }
        });
    });
    if cancel {
        app.repository_view.repo_settings_open = false;
    } else if save {
        app.save_repo_settings(account_id, repo_name);
    }
}

fn combined_check_state(checks: &[CheckStatus]) -> &'static str {
    if checks.is_empty() {
        return "neutral";
    }
    if checks.iter().any(|check| check.state == "failure") {
        return "failure";
    }
    if checks.iter().any(|check| check.state == "pending") {
        return "pending";
    }
    if checks.iter().any(|check| check.state == "success") {
        return "success";
    }
    "neutral"
}

fn check_state_colors(p: &Palette, state: &str) -> (egui::Color32, egui::Color32) {
    match state {
        "success" => (p.success_soft, p.success),
        "failure" => (p.danger_soft, p.danger),
        "pending" => (p.gold_soft, p.warning),
        "cancelled" => (p.canvas, p.muted),
        _ => (p.brand_soft, p.brand_strong),
    }
}

fn check_name_link(ui: &mut egui::Ui, p: &Palette, name: &str, url: Option<&str>) {
    if let Some(url) = url {
        if clickable_name_colored(ui, p, name, p.brand_strong, true)
            .on_hover_text(url)
            .clicked()
        {
            let _ = open::that(url);
        }
    } else {
        ui.label(RichText::new(name).strong().color(p.text));
    }
}

fn commit_checks_dot(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette, sha: &str) {
    let Some(selection) = app.repository_view.selection.clone() else {
        return;
    };
    let cache_key = commit_checks_key(&selection.account_id, &selection.full_name, sha);
    app.ensure_commit_checks(sha);
    let loading = app
        .repository_view
        .commit_checks_loading
        .iter()
        .any(|entry| entry == &cache_key);
    let error = app
        .repository_view
        .commit_checks_errors
        .get(&cache_key)
        .cloned();
    let checks = app.repository_view.commit_checks.get(&cache_key).cloned();
    let state = if let Some(checks) = &checks {
        combined_check_state(checks)
    } else if loading {
        "pending"
    } else if error.is_some() {
        "failure"
    } else {
        return;
    };
    let color = match state {
        "success" => p.success,
        "failure" => p.danger,
        "pending" => p.warning,
        _ => p.muted,
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::click());
    let radius = if response.hovered() { 5.0 } else { 4.0 };
    ui.painter().circle_filled(rect.center(), radius, color);
    let summary = match state {
        "success" => tr("All checks passed"),
        "failure" => tr("Some checks failed"),
        "pending" => tr("Checks are running"),
        _ => tr("No checks reported"),
    };
    let response = response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(format!("{summary} · {}", tr("Click to view checks")));
    egui::Popup::menu(&response).show(|ui| {
        ui.set_min_width(240.0);
        ui.label(RichText::new(tr("Checks")).strong().color(p.text));
        if loading {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(
                    RichText::new(tr("Loading checks..."))
                        .small()
                        .color(p.muted),
                );
            });
        }
        if let Some(error) = &error {
            status_line(ui, p, &tr_fmt!("Could not load checks: {}", error), true);
            if ui.add(subtle_button(p, tr("Retry"))).clicked() {
                app.repository_view.commit_checks_errors.remove(&cache_key);
                app.ensure_commit_checks(sha);
            }
        }
        if let Some(checks) = &checks {
            if checks.is_empty() {
                ui.label(
                    RichText::new(tr("No checks reported for this commit."))
                        .small()
                        .color(p.muted),
                );
            }
            for check in checks {
                let (bg, fg) = check_state_colors(p, &check.state);
                ui.horizontal_wrapped(|ui| {
                    badge(ui, p, &check.state, bg, fg);
                    check_name_link(ui, p, &check.name, check.url.as_deref());
                    if !check.description.is_empty() {
                        ui.label(RichText::new(&check.description).small().color(p.muted));
                    }
                });
            }
        }
    });
}

fn show_tag_detail(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette) {
    let Some(tag) = app.repository_view.selected_tag.clone() else {
        return;
    };
    let repo_name = app
        .repository_view
        .selection
        .as_ref()
        .map(|selection| selection.full_name.clone())
        .unwrap_or_default();
    let source_repo = repo_name
        .rsplit('/')
        .next()
        .unwrap_or(&repo_name)
        .to_owned();
    let mut open_commit: Option<String> = None;
    let mut browse_files = false;
    let mut download_zip = false;
    let mut download_tar = false;
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::hover());
        icons::paint(ui.painter(), rect, icons::Icon::Tag, p.brand_strong);
        ui.label(RichText::new(tr("Tag")).size(18.0).strong().color(p.text));
        badge(ui, p, &tag.name, p.brand_soft, p.brand_strong);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if let Some(url) = &tag.html_url {
                link_button(ui, p, tr("Open on forge"), url);
            }
            if tag.tar_url.is_some() && ui.add(subtle_button(p, "TAR.GZ")).clicked() {
                download_tar = true;
            }
            if tag.zip_url.is_some() && ui.add(subtle_button(p, "ZIP")).clicked() {
                download_zip = true;
            }
        });
    });
    ui.add_space(10.0);
    card(ui, p, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(tr("Commit")).small().strong().color(p.muted));
            if let Some(sha) = tag
                .commit_sha
                .as_deref()
                .map(str::trim)
                .filter(|sha| !sha.is_empty())
            {
                let short: String = sha.chars().take(10).collect();
                if clickable_name_colored(ui, p, &short, p.brand_strong, true)
                    .on_hover_text(tr("View commit details"))
                    .clicked()
                {
                    open_commit = Some(sha.to_owned());
                }
            } else {
                ui.label(RichText::new(tr("Unknown commit")).small().color(p.muted));
            }
            if let Some(date) = tag.created_at {
                ui.label(RichText::new(tr("·")).small().color(p.muted));
                ui.label(
                    RichText::new(super::relative_time(date))
                        .small()
                        .color(p.muted),
                )
                .on_hover_text(date.format("%Y-%m-%d %H:%M UTC").to_string());
            }
        });
        if let Some(title) = tag
            .commit_title
            .as_deref()
            .map(str::trim)
            .filter(|title| !title.is_empty())
        {
            ui.add_space(4.0);
            ui.label(RichText::new(title).color(p.text));
        }
        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            if ui
                .add(primary_button(p, tr("Browse files at tag")))
                .on_hover_text(tr("Open the repository code browser at this tag"))
                .clicked()
            {
                browse_files = true;
            }
            if let Some(url) = &tag.zip_url
                && ui
                    .add(subtle_button(p, tr("Download ZIP")))
                    .on_hover_text(tr("Download tag source as ZIP"))
                    .clicked()
            {
                let filename = tr_fmt!("{source_repo}-{}.zip", tag.name);
                app.download_release_asset(url, &filename, &tag.name, None);
            }
            if let Some(url) = &tag.tar_url
                && ui
                    .add(subtle_button(p, tr("Download TAR.GZ")))
                    .on_hover_text(tr("Download tag source as TAR.GZ"))
                    .clicked()
            {
                let filename = tr_fmt!("{source_repo}-{}.tar.gz", tag.name);
                app.download_release_asset(url, &filename, &tag.name, None);
            }
        });
    });
    if let Some(sha) = open_commit {
        app.open_commit_detail(sha);
    } else if browse_files {
        app.browse_tag_files();
    } else if download_zip {
        if let Some(url) = tag.zip_url.as_deref() {
            let filename = tr_fmt!("{source_repo}-{}.zip", tag.name);
            app.download_release_asset(url, &filename, &tag.name, None);
        }
    } else if download_tar && let Some(url) = tag.tar_url.as_deref() {
        let filename = tr_fmt!("{source_repo}-{}.tar.gz", tag.name);
        app.download_release_asset(url, &filename, &tag.name, None);
    }
}

fn repository_tags_section(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette, key: &str) {
    let loading = app
        .repository_view
        .tag_loading
        .iter()
        .any(|entry| entry == key);
    let error = app.repository_view.tag_errors.get(key).cloned();
    let tags = app.repository_view.tags.get(key).cloned();
    let repo_name = app
        .repository_view
        .selection
        .as_ref()
        .map(|selection| selection.full_name.clone())
        .unwrap_or_default();
    let source_repo = repo_name
        .rsplit('/')
        .next()
        .unwrap_or(&repo_name)
        .to_owned();
    section_title(
        ui,
        p,
        tr("Tags"),
        tags.as_ref()
            .map(|tags| tr_fmt!("{} tag(s)", tags.len()))
            .as_deref(),
    );
    ui.add_space(4.0);
    if let Some(error) = error {
        card(ui, p, |ui| {
            status_line(ui, p, &tr_fmt!("Could not load tags: {}", error), true);
            ui.add_space(6.0);
            if ui.add(subtle_button(p, tr("Retry"))).clicked() {
                app.repository_view.tag_errors.remove(key);
            }
        });
        return;
    }
    if loading && tags.is_none() {
        card(ui, p, |ui| {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(tr("Loading tags...")).color(p.muted));
            });
        });
        return;
    }
    let Some(tags) = tags else {
        return;
    };
    if tags.is_empty() {
        card(ui, p, |ui| {
            ui.label(
                RichText::new(tr("No tags in this repository."))
                    .small()
                    .color(p.muted),
            );
        });
        return;
    }
    card(ui, p, |ui| {
        ui.set_min_width(ui.available_width());
        for (index, tag) in tags.iter().enumerate() {
            if index > 0 {
                ui.separator();
            }
            ui.horizontal_wrapped(|ui| {
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
                icons::paint(ui.painter(), rect, icons::Icon::Tag, p.brand_strong);
                if clickable_name(ui, p, &tag.name, true)
                    .on_hover_text(tr("Open tag page inside Jigit"))
                    .clicked()
                {
                    app.open_tag_page(tag.clone());
                }
                if let Some(sha) = tag
                    .commit_sha
                    .as_deref()
                    .filter(|sha| !sha.trim().is_empty())
                {
                    let short: String = sha.chars().take(10).collect();
                    ui.label(RichText::new(short).small().monospace().color(p.muted));
                }
                if let Some(title) = tag
                    .commit_title
                    .as_deref()
                    .map(str::trim)
                    .filter(|title| !title.is_empty())
                {
                    ui.label(RichText::new(title).small().color(p.muted));
                }
                if let Some(date) = tag.created_at {
                    ui.label(
                        RichText::new(super::relative_time(date))
                            .small()
                            .color(p.muted),
                    )
                    .on_hover_text(date.format("%Y-%m-%d %H:%M UTC").to_string());
                }
                if ui
                    .add(subtle_button(p, tr("Open tag")))
                    .on_hover_text(tr("Open tag page inside Jigit"))
                    .clicked()
                {
                    app.open_tag_page(tag.clone());
                }
                if let Some(url) = &tag.html_url
                    && icons::icon_button(ui, p, icons::Icon::External, tr("Open tag on forge"))
                        .clicked()
                {
                    let _ = open::that(url);
                }
                if let Some(url) = &tag.zip_url
                    && ui
                        .add(subtle_button(p, "ZIP"))
                        .on_hover_text(tr("Download tag source as ZIP"))
                        .clicked()
                {
                    let filename = tr_fmt!("{source_repo}-{}.zip", tag.name);
                    app.download_release_asset(url, &filename, &tag.name, None);
                }
                if let Some(url) = &tag.tar_url
                    && ui
                        .add(subtle_button(p, "TAR.GZ"))
                        .on_hover_text(tr("Download tag source as TAR.GZ"))
                        .clicked()
                {
                    let filename = tr_fmt!("{source_repo}-{}.tar.gz", tag.name);
                    app.download_release_asset(url, &filename, &tag.name, None);
                }
            });
        }
    });
}

fn releases_tab(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette, key: &str) {
    app.ensure_repo_releases();
    app.ensure_repo_tags();
    let busy = app.repository_view.release_busy;
    let can_push = app.current_repo_permissions().push;
    ui.horizontal(|ui| {
        if can_push
            && app.repository_view.release_form.is_none()
            && !busy
            && icons::labeled_button(
                ui,
                p,
                icons::Icon::Plus,
                tr("New release"),
                tr("Publish a new release on the forge"),
            )
            .clicked()
        {
            app.open_release_form(None);
        }
        if busy {
            ui.spinner();
            ui.label(
                RichText::new(tr("Applying release change..."))
                    .small()
                    .color(p.muted),
            );
        }
    });
    if can_push && app.repository_view.release_form.is_some() {
        ui.add_space(8.0);
        release_form_card(app, ui, p, key);
    }
    ui.add_space(10.0);
    repository_tags_section(app, ui, p, key);
    ui.add_space(14.0);
    section_title(ui, p, tr("Releases"), None);
    ui.add_space(4.0);

    if let Some(error) = app.repository_view.release_errors.get(key).cloned() {
        status_line(ui, p, &tr_fmt!("Could not load releases: {}", error), true);
        ui.add_space(8.0);
        if ui.add(subtle_button(p, tr("Retry"))).clicked() {
            app.repository_view.release_errors.remove(key);
        }
        return;
    }
    let Some(releases_len) = app.repository_view.releases.get(key).map(Vec::len) else {
        card(ui, p, |ui| {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(tr("Loading releases...")).color(p.muted));
            });
        });
        return;
    };
    let branch = if !app.repository_view.browser.branch.is_empty() {
        app.repository_view.browser.branch.clone()
    } else {
        app.repository_view
            .selection
            .as_ref()
            .and_then(|selection| app.find_repo(&selection.account_id, &selection.full_name))
            .map(|repo| repo.default_branch)
            .unwrap_or_default()
    };
    let raw_base = raw_base_for(app, &branch);
    let link_context = app.markdown_link_context("");
    let repo_name = app
        .repository_view
        .selection
        .as_ref()
        .map(|selection| selection.full_name.clone())
        .unwrap_or_default();
    if releases_len == 0 {
        card(ui, p, |ui| {
            ui.label(
                RichText::new(if can_push {
                    tr("No releases published yet. Use \"New release\" to publish one.")
                } else {
                    tr("No releases published yet.")
                })
                .color(p.muted),
            );
        });
        return;
    }
    for index in 0..releases_len {
        let Some(release) = app
            .repository_view
            .releases
            .get(key)
            .and_then(|releases| releases.get(index))
            .cloned()
        else {
            continue;
        };
        if index > 0 {
            ui.add_space(12.0);
        }
        egui::Frame::default()
            .fill(p.panel)
            .stroke(egui::Stroke::new(1.0, p.border))
            .corner_radius(12.0)
            .inner_margin(egui::Margin::symmetric(18, 16))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    badge(ui, p, &release.tag, p.brand_soft, p.brand_strong);
                    ui.label(
                        RichText::new(&release.name)
                            .size(18.0)
                            .strong()
                            .color(p.text),
                    );
                    if release.prerelease {
                        badge(ui, p, tr("pre-release"), p.gold_soft, p.warning);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if let Some(url) = &release.html_url {
                            link_button(ui, p, tr("Open on forge"), url);
                        }
                        if let Some(date) = release.published_at {
                            ui.label(
                                RichText::new(super::relative_time(date))
                                    .small()
                                    .color(p.muted),
                            )
                            .on_hover_text(date.format("%Y-%m-%d %H:%M UTC").to_string());
                        }
                        if !can_push {
                            return;
                        }
                        let confirming = app.repository_view.release_delete_confirm.as_deref()
                            == Some(release.id.as_str());
                        if confirming {
                            if icons::icon_button(ui, p, icons::Icon::Close, tr("Cancel")).clicked()
                            {
                                app.repository_view.release_delete_confirm = None;
                            }
                            if ui
                                .add_enabled_ui(!busy, |ui| {
                                    icons::icon_button_colored(
                                        ui,
                                        p,
                                        icons::Icon::Trash,
                                        tr("Confirm delete"),
                                        p.danger,
                                    )
                                })
                                .inner
                                .clicked()
                            {
                                app.delete_release(key, &release.id);
                            }
                        } else {
                            if ui
                                .add_enabled_ui(!busy, |ui| {
                                    icons::icon_button(
                                        ui,
                                        p,
                                        icons::Icon::Edit,
                                        tr("Edit this release"),
                                    )
                                })
                                .inner
                                .clicked()
                            {
                                app.open_release_form(Some(&release));
                            }
                            if ui
                                .add_enabled_ui(!busy, |ui| {
                                    icons::icon_button_colored(
                                        ui,
                                        p,
                                        icons::Icon::Trash,
                                        tr("Delete this release and its assets"),
                                        p.danger,
                                    )
                                })
                                .inner
                                .clicked()
                            {
                                app.repository_view.release_delete_confirm =
                                    Some(release.id.clone());
                            }
                        }
                    });
                });
                ui.add_space(8.0);
                if let Some(body) = release
                    .body
                    .as_deref()
                    .map(str::trim)
                    .filter(|body| !body.is_empty())
                {
                    super::markdown::render_markdown_with_repo(
                        app,
                        ui,
                        p,
                        body,
                        raw_base.as_deref(),
                        link_context.as_ref(),
                    );
                } else {
                    ui.label(
                        RichText::new(tr("No release notes were provided."))
                            .small()
                            .color(p.muted),
                    );
                }
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(8.0);
                ui.label(RichText::new(tr("Assets")).small().strong().color(p.muted));
                ui.add_space(4.0);
                if release.assets.is_empty()
                    && release.source_zip.is_none()
                    && release.source_tar.is_none()
                {
                    ui.label(
                        RichText::new(tr("No downloadable assets attached to this release."))
                            .small()
                            .color(p.muted),
                    );
                }
                for asset in &release.assets {
                    let meta = match asset.download_count {
                        Some(downloads) => {
                            tr_fmt!("{} · {downloads} downloads", format_size(asset.size))
                        }
                        None => format_size(asset.size),
                    };
                    if !asset.download_url.is_empty()
                        && full_row_button(ui, p, &asset.name, &meta, "Download")
                            .on_hover_text(tr("Download asset into your Downloads folder"))
                            .clicked()
                    {
                        app.download_release_asset(
                            &asset.download_url,
                            &asset.name,
                            &release.tag,
                            asset.digest.as_deref(),
                        );
                    }
                    ui.add_space(4.0);
                }
                let source_repo = repo_name
                    .rsplit('/')
                    .next()
                    .unwrap_or(&repo_name)
                    .to_owned();
                if let Some(url) = &release.source_zip {
                    let filename = tr_fmt!("{source_repo}-{}.zip", release.tag);
                    if full_row_button(ui, p, &filename, "Source archive (ZIP)", "Download")
                        .clicked()
                    {
                        app.download_release_asset(url, &filename, &release.tag, None);
                    }
                    ui.add_space(4.0);
                }
                if let Some(url) = &release.source_tar {
                    let filename = tr_fmt!("{source_repo}-{}.tar.gz", release.tag);
                    if full_row_button(ui, p, &filename, "Source archive (TAR.GZ)", "Download")
                        .clicked()
                    {
                        app.download_release_asset(url, &filename, &release.tag, None);
                    }
                    ui.add_space(4.0);
                }
                ui.add_space(4.0);
                let attaching = app.repository_view.release_asset_target.as_deref()
                    == Some(release.id.as_str());
                if !can_push {
                } else if attaching {
                    ui.horizontal(|ui| {
                        let label = ui.label(
                            RichText::new(tr("File path"))
                                .small()
                                .strong()
                                .color(p.muted),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut app.repository_view.release_asset_path)
                                .hint_text(tr("/path/to/asset.zip"))
                                .desired_width(340.0),
                        )
                        .labelled_by(label.id);
                        if ui
                            .add_enabled(!busy, subtle_button(p, tr("Upload")))
                            .clicked()
                        {
                            app.upload_release_asset(key, &release.id);
                        }
                        if ui.add(subtle_button(p, tr("Cancel"))).clicked() {
                            app.repository_view.release_asset_target = None;
                            app.repository_view.release_asset_path.clear();
                        }
                    });
                } else if ui
                    .add_enabled(!busy, subtle_button(p, tr("Attach file...")))
                    .on_hover_text(tr("Upload a local file as a release asset (up to 64 MB)"))
                    .clicked()
                {
                    app.repository_view.release_asset_target = Some(release.id.clone());
                    app.repository_view.release_asset_path.clear();
                }
            });
    }
}

fn release_form_card(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette, key: &str) {
    let Some(mut form) = app.repository_view.release_form.clone() else {
        return;
    };
    let editing = form.editing_id.is_some();
    let busy = app.repository_view.release_busy;
    let mut save = false;
    let mut cancel = false;
    card(ui, p, |ui| {
        ui.set_min_width(ui.available_width());
        ui.label(
            RichText::new(if editing {
                "Edit release"
            } else {
                "New release"
            })
            .strong()
            .color(p.text),
        );
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            let label = ui.label(RichText::new(tr("Tag")).small().strong().color(p.muted));
            ui.add(
                egui::TextEdit::singleline(&mut form.tag)
                    .hint_text(tr("v1.0.0"))
                    .desired_width(150.0),
            )
            .labelled_by(label.id);
            let label = ui.label(RichText::new(tr("Title")).small().strong().color(p.muted));
            ui.add(
                egui::TextEdit::singleline(&mut form.name)
                    .hint_text(tr("Release title"))
                    .desired_width(280.0),
            )
            .labelled_by(label.id);
        });
        ui.add_space(4.0);
        let label = ui.label(RichText::new(tr("Notes")).small().strong().color(p.muted));
        ui.add(
            egui::TextEdit::multiline(&mut form.body)
                .hint_text(tr("Markdown release notes..."))
                .desired_rows(4)
                .desired_width(f32::INFINITY),
        )
        .labelled_by(label.id);
        ui.add_space(4.0);
        ui.checkbox(
            &mut form.prerelease,
            RichText::new(tr("Pre-release")).color(p.text),
        );
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    !busy,
                    primary_button(
                        p,
                        if editing {
                            "Save release"
                        } else {
                            "Publish release"
                        },
                    ),
                )
                .clicked()
            {
                save = true;
            }
            if ui.add(subtle_button(p, tr("Cancel"))).clicked() {
                cancel = true;
            }
        });
    });
    if cancel {
        app.repository_view.release_form = None;
        return;
    }
    app.repository_view.release_form = Some(form);
    if save {
        app.submit_release_form(key);
    }
}

fn activity_tab(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette, key: &str) {
    let Some(overview) = browser_overview(app, ui, p, key) else {
        return;
    };
    let branch = overview.branch.clone();
    app.ensure_commit_list(&branch);
    let forge = app
        .repository_view
        .selection
        .as_ref()
        .map(|selection| app.forge_for(&selection.account_id))
        .unwrap_or_else(|| ForgeKind::GITHUB.into());
    let Some((list_branch, commit_count, loading, loading_more, has_more, error)) =
        app.repository_view.commit_list.as_ref().map(|list| {
            (
                list.branch.clone(),
                list.commits.len(),
                list.loading,
                list.loading_more,
                list.has_more,
                list.error.clone(),
            )
        })
    else {
        return;
    };
    app.ensure_commit_list_details();
    if loading && commit_count == 0 {
        card(ui, p, |ui| {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(tr("Loading commits...")).color(p.muted));
            });
        });
        return;
    }
    if let Some(error) = &error
        && commit_count == 0
    {
        status_line(ui, p, &tr_fmt!("Could not load commits: {}", error), true);
        ui.add_space(8.0);
        if ui.add(subtle_button(p, tr("Retry"))).clicked() {
            app.retry_commit_list();
        }
        return;
    }
    if commit_count == 0 {
        card(ui, p, |ui| {
            ui.label(RichText::new(tr("No commits found on this branch.")).color(p.muted));
        });
        return;
    }
    let total_count = app
        .repository_view
        .commit_counts
        .get(&commit_count_cache_key(key, &list_branch))
        .copied();
    let summary = match total_count {
        Some(total) if total as usize > commit_count => {
            tr_fmt!(
                "{} of {} commits loaded on {}",
                commit_count,
                total,
                list_branch
            )
        }
        Some(total) => tr_fmt!("{} commits on {}", total, list_branch),
        None => tr_fmt!("{} commits loaded on {}", commit_count, list_branch),
    };
    ui.label(RichText::new(summary).small().color(p.muted));
    ui.add_space(6.0);
    const COMMIT_ROW_HEIGHT: f32 = 54.0;
    card(ui, p, |ui| {
        ui.set_min_width(ui.available_width());
        egui::ScrollArea::vertical()
            .id_salt(("repo_commits", key))
            .max_height(620.0)
            .auto_shrink([false, true])
            .show_rows(ui, COMMIT_ROW_HEIGHT, commit_count, |ui, range| {
                for index in range {
                    if index > 0 {
                        ui.separator();
                    }
                    let Some(commit) = app
                        .repository_view
                        .commit_list
                        .as_ref()
                        .and_then(|list| list.commits.get(index))
                        .cloned()
                    else {
                        continue;
                    };
                    let detail_key = commit_detail_cache_key(key, &commit.sha);
                    let stats = app
                        .repository_view
                        .commit_details
                        .get(&detail_key)
                        .map(|detail| (detail.additions, detail.deletions));
                    let stats_loading = stats.is_none()
                        && app
                            .repository_view
                            .commit_detail_loading
                            .iter()
                            .any(|entry| entry == &detail_key);
                    ui.horizontal(|ui| {
                        commit_avatar(
                            app,
                            ui,
                            p,
                            &forge,
                            &commit.author,
                            commit.avatar_url.as_deref(),
                            28.0,
                        );
                        ui.add_space(2.0);
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                commit_checks_dot(app, ui, p, &commit.sha);
                                let short: String = commit.sha.chars().take(7).collect();
                                badge(ui, p, &short, p.canvas, p.muted);
                                if clickable_name_colored(ui, p, &commit.message, p.text, true)
                                    .on_hover_text(tr("View commit changes"))
                                    .clicked()
                                {
                                    app.open_commit_detail(commit.sha.clone());
                                }
                            });
                            ui.horizontal(|ui| {
                                if clickable_name_colored(ui, p, &commit.author, p.muted, false)
                                    .on_hover_text(tr_fmt!("View {}'s profile", commit.author))
                                    .clicked()
                                {
                                    let account_id = app
                                        .repository_view
                                        .selection
                                        .as_ref()
                                        .map(|selection| selection.account_id.clone())
                                        .unwrap_or_default();
                                    app.open_owner_profile(&account_id, &commit.author);
                                }
                                if let Some(date) = commit.date {
                                    ui.label(RichText::new(tr("·")).small().color(p.muted));
                                    ui.label(
                                        RichText::new(super::relative_time(date))
                                            .small()
                                            .color(p.muted),
                                    )
                                    .on_hover_text(date.format("%Y-%m-%d %H:%M UTC").to_string());
                                }
                                if let Some((additions, deletions)) = stats {
                                    ui.label(
                                        RichText::new(tr_fmt!("+{}", additions))
                                            .small()
                                            .strong()
                                            .color(p.success),
                                    );
                                    ui.label(
                                        RichText::new(tr_fmt!("-{}", deletions))
                                            .small()
                                            .strong()
                                            .color(p.danger),
                                    );
                                } else if stats_loading {
                                    ui.spinner();
                                }
                            });
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add(subtle_button(p, tr("Full diff")))
                                .on_hover_text(tr("Open the full commit diff page"))
                                .clicked()
                            {
                                app.open_commit_detail(commit.sha.clone());
                            }
                        });
                    });
                }
            });
    });
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if let Some(error) = &error {
            ui.label(
                RichText::new(tr_fmt!("Could not load more commits: {}", error))
                    .small()
                    .color(p.danger),
            );
            if ui.add(subtle_button(p, tr("Retry"))).clicked() {
                app.retry_commit_list();
            }
        } else if loading_more {
            ui.spinner();
            ui.label(
                RichText::new(tr("Loading more commits..."))
                    .small()
                    .color(p.muted),
            );
        } else if has_more {
            if ui.add(subtle_button(p, tr("Load more commits"))).clicked() {
                app.load_more_commits();
            }
            ui.label(
                RichText::new(tr_fmt!("Showing the latest {} commits", commit_count))
                    .small()
                    .color(p.muted),
            );
        } else {
            ui.label(
                RichText::new(tr_fmt!("All {} commits loaded.", commit_count))
                    .small()
                    .color(p.muted),
            );
        }
    });
}

fn show_commit_detail(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette) {
    let (sha, html_url, loading, error, avatar_url) =
        match app.repository_view.commit_detail.as_ref() {
            Some(state) => (
                state.sha.clone(),
                state
                    .detail
                    .as_ref()
                    .and_then(|detail| detail.html_url.clone()),
                state.loading,
                state.error.clone(),
                state
                    .detail
                    .as_ref()
                    .and_then(|detail| detail.avatar_url.clone()),
            ),
            None => return,
        };
    let account_id = app
        .repository_view
        .selection
        .as_ref()
        .map(|selection| selection.account_id.clone())
        .unwrap_or_default();
    let forge = app
        .repository_view
        .selection
        .as_ref()
        .map(|selection| app.forge_for(&selection.account_id))
        .unwrap_or_else(|| ForgeKind::GITHUB.into());
    let short: String = sha.chars().take(7).collect();
    let mut retry = false;
    let mut open_owner: Option<String> = None;
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(tr("Commit"))
                .size(18.0)
                .strong()
                .color(p.text),
        );
        badge(ui, p, &short, p.canvas, p.muted);
        commit_checks_dot(app, ui, p, &sha);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if let Some(url) = &html_url {
                link_button(ui, p, tr("Open on forge"), url);
            }
            let label = if app.config.ui.side_by_side_diff {
                tr("Unified diff")
            } else {
                tr("Side-by-side diff")
            };
            if ui
                .add(subtle_button(p, label))
                .on_hover_text(tr("Toggle diff layout"))
                .clicked()
            {
                app.config.ui.side_by_side_diff = !app.config.ui.side_by_side_diff;
                app.persist_ui_prefs();
            }
        });
    });
    ui.add_space(10.0);
    if let Some(err) = error {
        status_line(ui, p, &tr_fmt!("Could not load commit: {}", err), true);
        ui.add_space(8.0);
        if ui.add(subtle_button(p, tr("Retry"))).clicked() {
            retry = true;
        }
        if retry {
            app.retry_commit_detail();
        }
        return;
    }
    if loading
        || app
            .repository_view
            .commit_detail
            .as_ref()
            .and_then(|state| state.detail.as_ref())
            .is_none()
    {
        card(ui, p, |ui| {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(tr("Loading commit changes...")).color(p.muted));
            });
        });
        return;
    }

    app.ensure_avatar(avatar_url.as_deref());
    let texture = app.avatar_texture(avatar_url.as_deref());
    let side_by_side = app.config.ui.side_by_side_diff;
    let Some(detail) = app
        .repository_view
        .commit_detail
        .as_ref()
        .and_then(|state| state.detail.as_ref())
    else {
        return;
    };

    card(ui, p, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(36.0, 36.0), egui::Sense::hover());
            super::avatars::paint_avatar(
                ui,
                rect,
                p,
                &author_initials(&detail.author),
                &forge,
                texture.as_ref(),
                9.0,
                15.0,
            );
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    if clickable_name(ui, p, &detail.author, true)
                        .on_hover_text(tr_fmt!("View {}'s profile", detail.author))
                        .clicked()
                    {
                        open_owner = Some(detail.author.clone());
                    }
                    if let Some(date) = detail.date {
                        ui.label(
                            RichText::new(super::relative_time(date))
                                .small()
                                .color(p.muted),
                        )
                        .on_hover_text(date.format("%Y-%m-%d %H:%M UTC").to_string());
                    }
                });
                let mut lines = detail.message.lines();
                if let Some(first) = lines.next() {
                    ui.label(RichText::new(first).size(16.0).strong().color(p.text));
                }
                let rest: Vec<&str> = lines.collect();
                if !rest.join("\n").trim().is_empty() {
                    ui.label(RichText::new(rest.join("\n")).color(p.muted));
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                badge(
                    ui,
                    p,
                    &tr_fmt!("+{}", detail.additions),
                    p.success_soft,
                    p.success,
                );
                badge(
                    ui,
                    p,
                    &tr_fmt!("-{}", detail.deletions),
                    p.danger_soft,
                    p.danger,
                );
                ui.label(
                    RichText::new(tr_fmt!("{} files changed", detail.files.len()))
                        .small()
                        .color(p.muted),
                );
            });
        });
    });
    ui.add_space(12.0);

    if detail.files.is_empty() {
        card(ui, p, |ui| {
            ui.label(
                RichText::new(tr("This commit does not list any changed files.")).color(p.muted),
            );
        });
        return;
    }

    for (index, file) in detail.files.iter().enumerate() {
        egui::Frame::default()
            .fill(p.panel)
            .stroke(egui::Stroke::new(1.0, p.border))
            .corner_radius(12)
            .inner_margin(egui::Margin::symmetric(16, 12))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(&file.path)
                            .monospace()
                            .strong()
                            .color(p.text),
                    );
                    if let Some(previous) = &file.previous_path {
                        ui.label(
                            RichText::new(tr_fmt!("from {}", previous))
                                .small()
                                .color(p.muted),
                        );
                    }
                    diff_status_badge(ui, p, &file.status);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if file.additions > 0 {
                            ui.label(
                                RichText::new(tr_fmt!("+{}", file.additions))
                                    .small()
                                    .strong()
                                    .color(p.success),
                            );
                        }
                        if file.deletions > 0 {
                            ui.label(
                                RichText::new(tr_fmt!("-{}", file.deletions))
                                    .small()
                                    .strong()
                                    .color(p.danger),
                            );
                        }
                    });
                });
                ui.add_space(6.0);
                if let Some(patch) = &file.patch {
                    diff_view(ui, p, patch, index, side_by_side);
                } else {
                    ui.label(
                        RichText::new(
                            "No textual diff available (binary file, mode-only change, or diff omitted by the forge).",
                        )
                        .small()
                        .color(p.muted),
                    );
                }
            });
        ui.add_space(10.0);
    }
    if let Some(username) = open_owner {
        app.open_owner_profile(&account_id, &username);
    }
}

fn diff_status_badge(ui: &mut egui::Ui, p: &Palette, status: &str) {
    let lower = status.to_ascii_lowercase();
    let (label, bg, fg) = match lower.as_str() {
        "added" => ("added", p.success_soft, p.success),
        "removed" | "deleted" => ("deleted", p.danger_soft, p.danger),
        "renamed" | "copied" => (lower.as_str(), p.gold_soft, p.warning),
        "modified" | "changed" => ("modified", p.brand_soft, p.brand_strong),
        other => (other, p.canvas, p.muted),
    };
    badge(ui, p, label, bg, fg);
}

fn diff_view(ui: &mut egui::Ui, p: &Palette, patch: &str, file_index: usize, side_by_side: bool) {
    if side_by_side {
        side_by_side_diff_view(ui, p, patch, file_index);
        return;
    }
    const MAX_DIFF_LINES: usize = 1500;
    let all_line_count = patch.lines().count();
    let lines: Vec<String> = patch
        .lines()
        .take(MAX_DIFF_LINES)
        .map(|line| line.replace('\t', "    "))
        .collect();
    if lines.is_empty() {
        return;
    }
    let font = egui::FontId::monospace(12.0);
    let row_height = 18.0;
    let widest = lines
        .iter()
        .map(|line| {
            ui.painter()
                .layout_no_wrap(line.clone(), font.clone(), p.text)
                .size()
                .x
        })
        .fold(0.0_f32, f32::max);
    let width = (widest + 24.0).max(200.0);
    egui::Frame::default()
        .fill(p.field_bg)
        .corner_radius(8)
        .show(ui, |ui| {
            egui::ScrollArea::horizontal()
                .id_salt(("commit_diff_scroll", file_index))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                    let height = lines.len() as f32 * row_height + 8.0;
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
                    let painter = ui.painter_at(rect);
                    for (line_index, line) in lines.iter().enumerate() {
                        let y = rect.top() + 4.0 + line_index as f32 * row_height;
                        let (bg, fg) = if line.starts_with("@@") {
                            (Some(p.brand_soft), p.brand_strong)
                        } else if line.starts_with('+') {
                            (Some(p.success_soft), p.success)
                        } else if line.starts_with('-') {
                            (Some(p.danger_soft), p.danger)
                        } else {
                            (None, p.text)
                        };
                        if let Some(bg) = bg {
                            painter.rect_filled(
                                egui::Rect::from_min_size(
                                    egui::pos2(rect.left(), y),
                                    egui::vec2(rect.width(), row_height),
                                ),
                                0.0,
                                bg,
                            );
                        }
                        painter.text(
                            egui::pos2(rect.left() + 10.0, y + row_height / 2.0),
                            egui::Align2::LEFT_CENTER,
                            line.clone(),
                            font.clone(),
                            fg,
                        );
                    }
                });
        });
    if all_line_count > lines.len() {
        ui.label(
            RichText::new(tr_fmt!(
                "Diff truncated: showing the first {} of {} lines. Open on forge to see the rest.",
                lines.len(),
                all_line_count
            ))
            .small()
            .color(p.muted),
        );
    }
}

fn side_by_side_diff_view(ui: &mut egui::Ui, p: &Palette, patch: &str, file_index: usize) {
    const MAX_DIFF_LINES: usize = 1500;
    let all_line_count = patch.lines().count();
    let lines: Vec<String> = patch
        .lines()
        .take(MAX_DIFF_LINES)
        .map(|line| line.replace('\t', "    "))
        .collect();
    if lines.is_empty() {
        return;
    }
    let mut rows: Vec<(Option<String>, Option<String>, bool)> = Vec::new();
    let mut deletions: Vec<String> = Vec::new();
    let mut additions: Vec<String> = Vec::new();
    let flush = |rows: &mut Vec<(Option<String>, Option<String>, bool)>,
                 deletions: &mut Vec<String>,
                 additions: &mut Vec<String>| {
        let count = deletions.len().max(additions.len());
        for index in 0..count {
            rows.push((
                deletions.get(index).cloned(),
                additions.get(index).cloned(),
                false,
            ));
        }
        deletions.clear();
        additions.clear();
    };
    for line in &lines {
        if line.starts_with("@@") || line.starts_with("--- ") || line.starts_with("+++ ") {
            flush(&mut rows, &mut deletions, &mut additions);
            rows.push((Some(line.clone()), None, true));
        } else if line.starts_with('-') {
            deletions.push(line.clone());
        } else if line.starts_with('+') {
            additions.push(line.clone());
        } else if line.starts_with('\\') {
            flush(&mut rows, &mut deletions, &mut additions);
            rows.push((Some(line.clone()), None, false));
        } else {
            flush(&mut rows, &mut deletions, &mut additions);
            rows.push((Some(line.clone()), Some(line.clone()), false));
        }
    }
    flush(&mut rows, &mut deletions, &mut additions);
    if rows.is_empty() {
        return;
    }
    let font = egui::FontId::monospace(12.0);
    let row_height = 18.0;
    let widest = rows
        .iter()
        .flat_map(|(left, right, _)| [left.as_deref(), right.as_deref()])
        .flatten()
        .map(|line| {
            ui.painter()
                .layout_no_wrap(line.to_owned(), font.clone(), p.text)
                .size()
                .x
        })
        .fold(0.0_f32, f32::max);
    let column_width = (widest + 24.0).max(220.0);
    let width = column_width * 2.0 + 20.0;
    egui::Frame::default()
        .fill(p.field_bg)
        .corner_radius(8)
        .show(ui, |ui| {
            egui::ScrollArea::horizontal()
                .id_salt(("commit_diff_scroll", file_index))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                    let height = rows.len() as f32 * row_height + 8.0;
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
                    let painter = ui.painter_at(rect);
                    let divider = rect.left() + column_width + 10.0;
                    painter.line_segment(
                        [
                            egui::pos2(divider, rect.top()),
                            egui::pos2(divider, rect.bottom()),
                        ],
                        egui::Stroke::new(1.0, p.border),
                    );
                    for (row_index, (left, right, header)) in rows.iter().enumerate() {
                        let y = rect.top() + 4.0 + row_index as f32 * row_height;
                        let row_rect = egui::Rect::from_min_size(
                            egui::pos2(rect.left(), y),
                            egui::vec2(rect.width(), row_height),
                        );
                        if *header {
                            painter.rect_filled(row_rect, 0.0, p.brand_soft);
                            let text = left.clone().unwrap_or_default();
                            painter.text(
                                egui::pos2(rect.left() + 10.0, y + row_height / 2.0),
                                egui::Align2::LEFT_CENTER,
                                text,
                                font.clone(),
                                p.brand_strong,
                            );
                            continue;
                        }
                        let left_x = rect.left() + 10.0;
                        let right_x = divider + 10.0;
                        if let Some(line) = left {
                            let (bg, fg) = if line.starts_with('-') {
                                (Some(p.danger_soft), p.danger)
                            } else {
                                (None, p.text)
                            };
                            if let Some(bg) = bg {
                                painter.rect_filled(
                                    egui::Rect::from_min_size(
                                        egui::pos2(rect.left(), y),
                                        egui::vec2(column_width + 10.0, row_height),
                                    ),
                                    0.0,
                                    bg,
                                );
                            }
                            painter.text(
                                egui::pos2(left_x, y + row_height / 2.0),
                                egui::Align2::LEFT_CENTER,
                                line.clone(),
                                font.clone(),
                                fg,
                            );
                        }
                        if let Some(line) = right {
                            let (bg, fg) = if line.starts_with('+') {
                                (Some(p.success_soft), p.success)
                            } else {
                                (None, p.text)
                            };
                            if let Some(bg) = bg {
                                painter.rect_filled(
                                    egui::Rect::from_min_size(
                                        egui::pos2(divider + 10.0, y),
                                        egui::vec2(column_width, row_height),
                                    ),
                                    0.0,
                                    bg,
                                );
                            }
                            painter.text(
                                egui::pos2(right_x, y + row_height / 2.0),
                                egui::Align2::LEFT_CENTER,
                                line.clone(),
                                font.clone(),
                                fg,
                            );
                        }
                    }
                });
        });
    if all_line_count > lines.len() {
        ui.label(
            RichText::new(tr_fmt!(
                "Diff truncated: showing the first {} of {} lines. Open on forge to see the rest.",
                lines.len(),
                all_line_count
            ))
            .small()
            .color(p.muted),
        );
    }
}

fn language_bar(ui: &mut egui::Ui, p: &Palette, languages: &[LanguageStat]) {
    let total: u64 = languages.iter().map(|language| language.bytes).sum();
    if total == 0 {
        return;
    }
    let width = ui.available_width().max(120.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 10.0), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 5.0, p.border);
    let mut widths: Vec<f32> = languages
        .iter()
        .map(|language| width * language.bytes as f32 / total as f32)
        .collect();
    // Keep every language visible and make sure the first/last segments are
    // at least a full rounded cap wide (2 * radius), so both ends of the bar
    // are always visibly rounded even when the last language is tiny.
    let cap_width = 10.0_f32;
    let minima: Vec<f32> = (0..languages.len())
        .map(|index| {
            if index == 0 || index + 1 == languages.len() {
                cap_width
            } else {
                2.0
            }
        })
        .collect();
    let total_minimum: f32 = minima.iter().sum();
    if total_minimum <= width {
        let mut deficit = 0.0_f32;
        for (segment, minimum) in widths.iter_mut().zip(minima.iter()) {
            if *segment < *minimum {
                deficit += *minimum - *segment;
                *segment = *minimum;
            }
        }
        let surplus: f32 = widths
            .iter()
            .zip(minima.iter())
            .map(|(segment, minimum)| (segment - minimum).max(0.0))
            .sum();
        if deficit > 0.0 && surplus > 0.0 {
            for (segment, minimum) in widths.iter_mut().zip(minima.iter()) {
                let flexible = (*segment - *minimum).max(0.0);
                *segment -= deficit * flexible / surplus;
            }
        }
    }
    let mut x = rect.left();
    for (index, (language, segment_width)) in languages.iter().zip(widths.iter()).enumerate() {
        let first = index == 0;
        let last = index + 1 == languages.len();
        let end_x = if last {
            rect.right()
        } else {
            (x + segment_width).min(rect.right())
        };
        let corner = egui::CornerRadius {
            nw: if first { 5 } else { 0 },
            sw: if first { 5 } else { 0 },
            ne: if last { 5 } else { 0 },
            se: if last { 5 } else { 0 },
        };
        if end_x > x {
            painter.rect_filled(
                egui::Rect::from_min_max(
                    egui::pos2(x, rect.top()),
                    egui::pos2(end_x, rect.bottom()),
                ),
                corner,
                p.language_color(&language.name),
            );
        }
        x = end_x;
    }
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        for language in languages.iter().take(8) {
            let share = language.bytes as f32 / total as f32 * 100.0;
            let percent = if share >= 10.0 {
                tr_fmt!("{:.0}%", share)
            } else {
                tr_fmt!("{:.1}%", share)
            };
            let (dot, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
            ui.painter()
                .circle_filled(dot.center(), 4.0, p.language_color(&language.name));
            ui.label(
                RichText::new(tr_fmt!("{} {percent}", language.name))
                    .small()
                    .color(p.text),
            )
            .on_hover_text(tr_fmt!("{} bytes ({share:.1}%)", language.bytes));
        }
    });
}

fn loading_state(ui: &mut egui::Ui, p: &Palette, loading: &[String], slot: &str, noun: &str) {
    card(ui, p, |ui| {
        if loading.iter().any(|entry| entry == slot) {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(tr_fmt!("Loading {}...", noun)).color(p.muted));
            });
        } else {
            ui.label(RichText::new(tr_fmt!("No {} loaded yet.", noun)).color(p.muted));
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn action_buttons(
    app: &mut JigitApp,
    ui: &mut egui::Ui,
    p: &Palette,
    account_id: &str,
    repo: &str,
    number: u64,
    state: ItemState,
    is_pull: bool,
    author: &str,
    title: &str,
    body: Option<&str>,
    labels: &[String],
    assignees: &[String],
    milestone: Option<&Milestone>,
) {
    let permissions = app.repo_permissions(account_id, repo);
    let own_username = app
        .all_accounts()
        .into_iter()
        .find(|account| account.id == account_id)
        .map(|account| account.username);
    let can_manage = permissions.triage
        || own_username
            .as_deref()
            .is_some_and(|username| username.eq_ignore_ascii_case(author));
    if !can_manage {
        return;
    }
    ui.horizontal(|ui| {
        match state {
            ItemState::Closed => {
                if ui
                    .add_enabled(
                        !app.repository_view.action_busy,
                        subtle_button(p, tr("Reopen")),
                    )
                    .clicked()
                {
                    app.set_item_state(account_id, repo, number, is_pull, ItemState::Open);
                }
            }
            ItemState::Merged => {}
            _ => {
                if ui
                    .add_enabled(
                        !app.repository_view.action_busy,
                        subtle_button(p, tr("Close")),
                    )
                    .clicked()
                {
                    app.set_item_state(account_id, repo, number, is_pull, ItemState::Closed);
                }
            }
        }
        let editing = app.repository_view.editing;
        if icons::icon_toggle(
            ui,
            p,
            icons::Icon::Edit,
            editing,
            if editing {
                tr("Cancel edit")
            } else {
                tr("Edit")
            },
        )
        .clicked()
        {
            if editing {
                app.repository_view.editing = false;
            } else {
                app.repository_view.editing = true;
                app.repository_view.edit_title = title.to_owned();
                app.repository_view.edit_body = body.unwrap_or_default().to_owned();
            }
        }
        if permissions.triage {
            icons::menu_button(ui, p, icons::Icon::More, tr("More actions"), |ui| {
                let labels_label = if app.repository_view.editing_labels {
                    tr("Close labels")
                } else {
                    tr("Labels")
                };
                if icons::menu_item(ui, p, icons::Icon::Filter, labels_label) {
                    app.toggle_label_editor(account_id, repo, labels);
                    ui.close();
                }
                let assignees_label = if app.repository_view.editing_assignees {
                    tr("Close assignees")
                } else {
                    tr("Assignees")
                };
                if icons::menu_item(ui, p, icons::Icon::User, assignees_label) {
                    app.toggle_assignee_editor(account_id, repo, assignees);
                    ui.close();
                }
                let milestone_label = if app.repository_view.editing_milestone {
                    tr("Close milestone")
                } else {
                    tr("Milestone")
                };
                if icons::menu_item(ui, p, icons::Icon::Pin, milestone_label) {
                    app.toggle_milestone_editor(account_id, repo, milestone);
                    ui.close();
                }
            });
        }
    });
}

fn label_editor(
    app: &mut JigitApp,
    ui: &mut egui::Ui,
    p: &Palette,
    account_id: &str,
    repo: &str,
    number: u64,
    is_pull: bool,
) {
    let key = repo_items_key(account_id, repo);
    ui.add_space(8.0);
    ui.label(
        RichText::new(tr("Repository labels"))
            .small()
            .strong()
            .color(p.muted),
    );
    match app.repository_view.labels.get(&key).cloned() {
        Some(labels) => {
            if labels.is_empty() {
                ui.label(
                    RichText::new(tr("This repository has no labels."))
                        .small()
                        .color(p.muted),
                );
            }
            ui.horizontal_wrapped(|ui| {
                for label in &labels {
                    let selected = app.repository_view.label_draft.contains(&label.name);
                    let text = if selected {
                        tr_fmt!("x {}", label.name)
                    } else {
                        label.name.clone()
                    };
                    let fill = if selected { p.brand } else { p.panel };
                    let color = if selected { p.on_brand } else { p.text };
                    let button = subtle_button(p, RichText::new(text).color(color)).fill(fill);
                    let response = ui.add(button);
                    let response = match label.description.as_deref() {
                        Some(description) if !description.is_empty() => {
                            response.on_hover_text(description)
                        }
                        _ => response,
                    };
                    if response.clicked() {
                        if selected {
                            app.repository_view
                                .label_draft
                                .retain(|name| name != &label.name);
                        } else {
                            app.repository_view.label_draft.push(label.name.clone());
                        }
                    }
                }
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !app.repository_view.labels_busy,
                        primary_button(p, tr("Save labels")),
                    )
                    .clicked()
                {
                    app.submit_labels(account_id, repo, number, is_pull);
                }
                if ui.add(subtle_button(p, tr("Cancel"))).clicked() {
                    app.repository_view.editing_labels = false;
                }
            });
        }
        None => {
            if app
                .repository_view
                .label_loading
                .iter()
                .any(|entry| entry == &key)
            {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(
                        RichText::new(tr("Loading labels..."))
                            .small()
                            .color(p.muted),
                    );
                });
            } else if let Some(error) = app.repository_view.label_errors.get(&key).cloned() {
                status_line(ui, p, &tr_fmt!("Could not load labels: {}", error), true);
                if ui.add(subtle_button(p, tr("Retry"))).clicked() {
                    app.retry_labels(account_id, repo);
                }
            } else {
                ui.label(
                    RichText::new(tr("No labels loaded yet."))
                        .small()
                        .color(p.muted),
                );
            }
        }
    }
}

fn assignee_editor(
    app: &mut JigitApp,
    ui: &mut egui::Ui,
    p: &Palette,
    account_id: &str,
    repo: &str,
    number: u64,
    is_pull: bool,
) {
    let key = repo_items_key(account_id, repo);
    ui.add_space(8.0);
    ui.label(
        RichText::new(tr("Assignees"))
            .small()
            .strong()
            .color(p.muted),
    );
    match app.repository_view.assignees.get(&key).cloned() {
        Some(candidates) => {
            if candidates.is_empty() {
                ui.label(
                    RichText::new(tr("No assignable users returned by the forge."))
                        .small()
                        .color(p.muted),
                );
            }
            ui.horizontal_wrapped(|ui| {
                for login in &candidates {
                    let selected = app.repository_view.assignee_draft.contains(login);
                    let text = if selected {
                        tr_fmt!("x @{}", login)
                    } else {
                        tr_fmt!("@{}", login)
                    };
                    let fill = if selected { p.brand } else { p.panel };
                    let color = if selected { p.on_brand } else { p.text };
                    if ui
                        .add(subtle_button(p, RichText::new(text).color(color)).fill(fill))
                        .clicked()
                    {
                        if selected {
                            app.repository_view
                                .assignee_draft
                                .retain(|entry| entry != login);
                        } else {
                            app.repository_view.assignee_draft.push(login.clone());
                        }
                    }
                }
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !app.repository_view.meta_busy,
                        primary_button(p, tr("Save assignees")),
                    )
                    .clicked()
                {
                    app.submit_assignees(account_id, repo, number, is_pull);
                }
                if ui.add(subtle_button(p, tr("Cancel"))).clicked() {
                    app.repository_view.editing_assignees = false;
                }
            });
        }
        None => {
            if app
                .repository_view
                .assignee_loading
                .iter()
                .any(|entry| entry == &key)
            {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(
                        RichText::new(tr("Loading assignees..."))
                            .small()
                            .color(p.muted),
                    );
                });
            } else if let Some(error) = app.repository_view.assignee_errors.get(&key).cloned() {
                status_line(ui, p, &tr_fmt!("Could not load assignees: {}", error), true);
                if ui.add(subtle_button(p, tr("Retry"))).clicked() {
                    app.retry_assignees(account_id, repo);
                }
            } else {
                ui.label(
                    RichText::new(tr("No assignees loaded yet."))
                        .small()
                        .color(p.muted),
                );
            }
        }
    }
}

fn milestone_editor(
    app: &mut JigitApp,
    ui: &mut egui::Ui,
    p: &Palette,
    account_id: &str,
    repo: &str,
    number: u64,
    is_pull: bool,
) {
    let key = repo_items_key(account_id, repo);
    ui.add_space(8.0);
    ui.label(
        RichText::new(tr("Milestone"))
            .small()
            .strong()
            .color(p.muted),
    );
    match app.repository_view.milestones.get(&key).cloned() {
        Some(milestones) => {
            if milestones.is_empty() {
                ui.label(
                    RichText::new(tr("This repository has no open milestones."))
                        .small()
                        .color(p.muted),
                );
            }
            ui.horizontal_wrapped(|ui| {
                let none_selected = app.repository_view.milestone_draft.is_none();
                let text = if none_selected {
                    "x No milestone".to_owned()
                } else {
                    "No milestone".to_owned()
                };
                let fill = if none_selected { p.brand } else { p.panel };
                let color = if none_selected { p.on_brand } else { p.text };
                if ui
                    .add(subtle_button(p, RichText::new(text).color(color)).fill(fill))
                    .clicked()
                    && !none_selected
                {
                    app.repository_view.milestone_draft = None;
                }
                for milestone in &milestones {
                    let selected = app.repository_view.milestone_draft.as_deref()
                        == Some(milestone.id.as_str());
                    let text = if selected {
                        tr_fmt!("x {}", milestone.title)
                    } else {
                        milestone.title.clone()
                    };
                    let fill = if selected { p.brand } else { p.panel };
                    let color = if selected { p.on_brand } else { p.text };
                    if ui
                        .add(subtle_button(p, RichText::new(text).color(color)).fill(fill))
                        .clicked()
                        && !selected
                    {
                        app.repository_view.milestone_draft = Some(milestone.id.clone());
                    }
                }
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !app.repository_view.meta_busy,
                        primary_button(p, tr("Save milestone")),
                    )
                    .clicked()
                {
                    app.submit_milestone(account_id, repo, number, is_pull);
                }
                if ui.add(subtle_button(p, tr("Cancel"))).clicked() {
                    app.repository_view.editing_milestone = false;
                }
            });
        }
        None => {
            if app
                .repository_view
                .milestone_loading
                .iter()
                .any(|entry| entry == &key)
            {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(
                        RichText::new(tr("Loading milestones..."))
                            .small()
                            .color(p.muted),
                    );
                });
            } else if let Some(error) = app.repository_view.milestone_errors.get(&key).cloned() {
                status_line(
                    ui,
                    p,
                    &tr_fmt!("Could not load milestones: {}", error),
                    true,
                );
                if ui.add(subtle_button(p, tr("Retry"))).clicked() {
                    app.retry_milestones(account_id, repo);
                }
            } else {
                ui.label(
                    RichText::new(tr("No milestones loaded yet."))
                        .small()
                        .color(p.muted),
                );
            }
        }
    }
}

fn user_label(ui: &mut egui::Ui, p: &Palette, username: &str) {
    ui.label(
        RichText::new(tr_fmt!("@{}", username))
            .small()
            .color(p.brand_strong),
    );
}

fn edit_form(
    app: &mut JigitApp,
    ui: &mut egui::Ui,
    p: &Palette,
    account_id: &str,
    repo: &str,
    number: u64,
    is_pull: bool,
) {
    let title_label = ui.label(RichText::new(tr("Title")).small().strong().color(p.muted));
    ui.add(egui::TextEdit::singleline(
        &mut app.repository_view.edit_title,
    ))
    .labelled_by(title_label.id);
    ui.add_space(6.0);
    let body_label = ui.label(
        RichText::new(tr("Description"))
            .small()
            .strong()
            .color(p.muted),
    );
    ui.add(egui::TextEdit::multiline(&mut app.repository_view.edit_body).desired_rows(5))
        .labelled_by(body_label.id);
    ui.add_space(6.0);
    let can_save =
        !app.repository_view.edit_title.trim().is_empty() && !app.repository_view.action_busy;
    ui.horizontal(|ui| {
        if ui
            .add_enabled(can_save, primary_button(p, tr("Save changes")))
            .clicked()
        {
            app.submit_edit(account_id, repo, number, is_pull);
        }
        if ui.add(subtle_button(p, tr("Cancel"))).clicked() {
            app.repository_view.editing = false;
        }
    });
}

fn body_view(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette, body: Option<&str>) {
    let body = body.map(str::trim).filter(|body| !body.is_empty());
    match body {
        Some(body) => {
            super::markdown::render_markdown(app, ui, p, body);
        }
        None => {
            ui.label(RichText::new(tr("No description provided.")).color(p.muted));
        }
    }
}

fn add_mention(names: &mut Vec<String>, name: &str) {
    let name = name.trim().trim_start_matches('@');
    if !name.is_empty()
        && (name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.')))
        && !names
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(name))
    {
        names.push(name.to_owned());
    }
}

fn mention_token(text: &str, cursor_char: usize) -> Option<(usize, usize, String)> {
    let char_count = text.chars().count();
    let cursor_char = cursor_char.min(char_count);
    let byte_cursor = text
        .char_indices()
        .nth(cursor_char)
        .map(|(index, _)| index)
        .unwrap_or(text.len());
    let before = &text[..byte_cursor];
    let at = before.rfind('@')?;
    if before[..at].chars().next_back().is_some_and(|ch| {
        !ch.is_whitespace() && !matches!(ch, '(' | '[' | '{' | '"' | '\'' | ',' | ';' | ':')
    }) {
        return None;
    }
    let allowed = |ch: char| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.');
    let prefix = &before[at + 1..];
    if !prefix.chars().all(allowed) {
        return None;
    }
    let mut end = byte_cursor;
    for (offset, ch) in text[byte_cursor..].char_indices() {
        if allowed(ch) {
            end = byte_cursor + offset + ch.len_utf8();
        } else {
            break;
        }
    }
    Some((at, end, prefix.to_ascii_lowercase()))
}

pub(super) fn mention_suggestions(
    ui: &mut egui::Ui,
    p: &Palette,
    text: &mut String,
    cursor: Option<usize>,
    candidates: &[String],
) -> bool {
    let Some(cursor) = cursor else {
        return false;
    };
    let Some((start, end, prefix)) = mention_token(text, cursor) else {
        return false;
    };
    let mut matches: Vec<&String> = candidates
        .iter()
        .filter(|name| !name.is_empty() && name.to_ascii_lowercase().starts_with(&prefix))
        .collect();
    matches.sort_by_key(|name| name.to_ascii_lowercase());
    matches.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    matches.truncate(6);
    if matches.is_empty() {
        return false;
    }
    let mut chosen: Option<String> = None;
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(tr("@mention")).small().color(p.muted));
        for name in matches {
            if ui
                .add(subtle_button(p, RichText::new(format!("@{name}")).small()))
                .clicked()
            {
                chosen = Some(name.clone());
            }
        }
    });
    if let Some(name) = chosen {
        text.replace_range(start..end, &format!("@{name} "));
        return true;
    }
    false
}

fn comment_composer_card(
    app: &mut JigitApp,
    ui: &mut egui::Ui,
    p: &Palette,
    account_id: &str,
    repo: &str,
    number: u64,
) {
    let mention_candidates = app.mention_candidates(account_id, repo, Some(number));
    card(ui, p, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(tr("Add a comment"))
                    .small()
                    .strong()
                    .color(p.muted),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icons::tab_button(
                    ui,
                    p,
                    icons::Icon::Eye,
                    tr("Preview"),
                    app.repository_view.comment_preview,
                )
                .clicked()
                {
                    app.repository_view.comment_preview = true;
                }
                if icons::tab_button(
                    ui,
                    p,
                    icons::Icon::Edit,
                    tr("Write"),
                    !app.repository_view.comment_preview,
                )
                .clicked()
                {
                    app.repository_view.comment_preview = false;
                }
            });
        });
        if app.repository_view.comment_preview {
            egui::Frame::default()
                .fill(p.field_bg)
                .corner_radius(8.0)
                .inner_margin(egui::Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    if app.repository_view.comment_draft.trim().is_empty() {
                        ui.label(
                            RichText::new(tr("Nothing to preview yet."))
                                .small()
                                .color(p.muted),
                        );
                    } else {
                        let draft = app.repository_view.comment_draft.clone();
                        super::markdown::render_markdown(app, ui, p, &draft);
                    }
                });
        } else {
            let output = egui::TextEdit::multiline(&mut app.repository_view.comment_draft)
                .desired_rows(3)
                .hint_text(tr("Write a comment..."))
                .show(ui);
            let cursor = output
                .response
                .has_focus()
                .then(|| {
                    output
                        .cursor_range
                        .map(|range| usize::from(range.primary.index))
                })
                .flatten();
            mention_suggestions(
                ui,
                p,
                &mut app.repository_view.comment_draft,
                cursor,
                &mention_candidates,
            );
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let can_send = !app.repository_view.comment_draft.trim().is_empty()
                && !app.repository_view.comment_pending;
            if ui
                .add_enabled(can_send, primary_button(p, tr("Comment")))
                .clicked()
            {
                app.submit_comment(account_id, repo, number);
            }
            if app.repository_view.comment_pending {
                ui.spinner();
            }
        });
    });
}

fn comment_reactions_section(
    app: &mut JigitApp,
    ui: &mut egui::Ui,
    p: &Palette,
    account_id: &str,
    repo: &str,
    number: u64,
    comment_id: &str,
) {
    let key = comments_key(account_id, repo, number);
    let reaction_key = comment_reaction_key(&key, comment_id);
    let reactions = app
        .repository_view
        .comment_reactions
        .get(&reaction_key)
        .cloned();
    if let Some(reactions) = reactions {
        let busy = app.repository_view.comment_reaction_busy;
        ui.horizontal_wrapped(|ui| {
            ui.add_space(2.0);
            for reaction in reactions.iter().filter(|reaction| reaction.count > 0) {
                let label = format!("{} {}", reaction_label(&reaction.content), reaction.count);
                let mut button = subtle_button(
                    p,
                    RichText::new(label).color(if reaction.reacted {
                        p.brand_strong
                    } else {
                        p.text
                    }),
                );
                if reaction.reacted {
                    button = button.fill(p.brand_soft);
                }
                if ui
                    .add_enabled(!busy, button)
                    .on_hover_text(tr_fmt!("React with {}", reaction.content))
                    .clicked()
                {
                    app.toggle_comment_reaction(
                        account_id,
                        repo,
                        number,
                        comment_id,
                        &reaction.content,
                        !reaction.reacted,
                    );
                }
            }
            icons::menu_button(ui, p, icons::Icon::Smile, tr("Add reaction"), |ui| {
                ui.horizontal_wrapped(|ui| {
                    for content in REACTION_CONTENTS {
                        let existing = reactions
                            .iter()
                            .find(|reaction| reaction.content == content);
                        let count = existing.map(|reaction| reaction.count).unwrap_or(0);
                        let reacted = existing.is_some_and(|reaction| reaction.reacted);
                        let label_text = reaction_label(content);
                        let label = if count > 0 {
                            format!("{label_text} {count}")
                        } else {
                            label_text.to_owned()
                        };
                        let mut button = subtle_button(
                            p,
                            RichText::new(label).color(if reacted {
                                p.brand_strong
                            } else {
                                p.text
                            }),
                        );
                        if reacted {
                            button = button.fill(p.brand_soft);
                        }
                        if ui
                            .add_enabled(!busy, button)
                            .on_hover_text(tr_fmt!("React with {}", content))
                            .clicked()
                        {
                            app.toggle_comment_reaction(
                                account_id, repo, number, comment_id, content, !reacted,
                            );
                            ui.close();
                        }
                    }
                });
            });
        });
    } else if app
        .repository_view
        .comment_reactions_loading
        .iter()
        .any(|entry| entry == &reaction_key)
    {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(
                RichText::new(tr("Loading reactions..."))
                    .small()
                    .color(p.muted),
            );
        });
    } else if let Some(error) = app
        .repository_view
        .comment_reactions_errors
        .get(&reaction_key)
        .cloned()
    {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(tr_fmt!("Could not load reactions: {}", error))
                    .small()
                    .color(p.danger),
            );
            if icons::icon_button(ui, p, icons::Icon::Refresh, tr("Retry")).clicked() {
                app.load_comment_reactions(account_id, repo, number, comment_id);
            }
        });
    } else if icons::icon_button(ui, p, icons::Icon::Smile, tr("React")).clicked() {
        app.load_comment_reactions(account_id, repo, number, comment_id);
    }
}

fn review_badge(ui: &mut egui::Ui, p: &Palette, state: &str) {
    let upper = state.to_ascii_uppercase();
    if upper.contains("APPROV") {
        badge(ui, p, tr("approved"), p.success_soft, p.success);
    } else if upper.contains("CHANGE") {
        badge(ui, p, tr("changes requested"), p.danger_soft, p.danger);
    } else if upper.contains("COMMENT") {
        badge(ui, p, tr("commented"), p.canvas, p.muted);
    } else if upper.contains("DISMISS") {
        badge(ui, p, tr("dismissed"), p.canvas, p.muted);
    } else if upper.contains("PENDING") {
        badge(ui, p, tr("pending"), p.gold_soft, p.warning);
    } else {
        badge(ui, p, &state.to_ascii_lowercase(), p.canvas, p.muted);
    }
}

fn review_section(
    app: &mut JigitApp,
    ui: &mut egui::Ui,
    p: &Palette,
    account_id: &str,
    repo: &str,
    number: u64,
) {
    let key = comments_key(account_id, repo, number);
    ui.add_space(10.0);
    ui.separator();
    ui.add_space(6.0);
    let heading = match app.repository_view.reviews.get(&key).map(Vec::len) {
        Some(count) => tr_fmt!("Reviews ({})", count),
        None => "Reviews".to_owned(),
    };
    ui.label(RichText::new(heading).strong().color(p.text));
    match app.repository_view.reviews.get(&key).cloned() {
        Some(reviews) => {
            if reviews.is_empty() {
                ui.label(RichText::new(tr("No reviews yet.")).small().color(p.muted));
            }
            for review in &reviews {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    review_badge(ui, p, &review.state);
                    user_label(ui, p, &review.author);
                    if let Some(submitted) = review.submitted_at {
                        ui.label(
                            RichText::new(super::relative_time(submitted))
                                .small()
                                .color(p.muted),
                        );
                    }
                });
                if let Some(body) = review
                    .body
                    .as_deref()
                    .map(str::trim)
                    .filter(|body| !body.is_empty())
                {
                    ui.label(RichText::new(body).color(p.text));
                }
            }
        }
        None => {
            if app
                .repository_view
                .review_loading
                .iter()
                .any(|entry| entry == &key)
            {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(
                        RichText::new(tr("Loading reviews..."))
                            .small()
                            .color(p.muted),
                    );
                });
            } else if let Some(error) = app.repository_view.review_errors.get(&key).cloned() {
                status_line(ui, p, &tr_fmt!("Could not load reviews: {}", error), true);
                if ui.add(subtle_button(p, tr("Retry"))).clicked() {
                    app.retry_reviews(account_id, repo, number);
                }
            }
        }
    }
    ui.add_space(8.0);
    let can_approve = app.repo_permissions(account_id, repo).push;
    if app.repository_view.review_open {
        ui.label(RichText::new(tr("Verdict")).small().strong().color(p.muted));
        ui.horizontal(|ui| {
            for event in [
                ReviewEvent::Comment,
                ReviewEvent::Approve,
                ReviewEvent::RequestChanges,
            ] {
                if !can_approve && event != ReviewEvent::Comment {
                    continue;
                }
                let selected = app.repository_view.review_event == event;
                if ui
                    .add(
                        subtle_button(
                            p,
                            RichText::new(event.label()).color(if selected {
                                p.on_brand
                            } else {
                                p.text
                            }),
                        )
                        .fill(if selected { p.brand } else { p.panel }),
                    )
                    .clicked()
                    && !selected
                {
                    app.repository_view.review_event = event;
                }
            }
        });
        ui.add_space(6.0);
        let summary_label = ui.label(RichText::new(tr("Summary")).small().strong().color(p.muted));
        ui.add(
            egui::TextEdit::multiline(&mut app.repository_view.review_body)
                .desired_rows(3)
                .hint_text(tr("Leave a review summary...")),
        )
        .labelled_by(summary_label.id);
        ui.add_space(8.0);
        ui.label(
            RichText::new(tr("Inline comments (optional)"))
                .small()
                .strong()
                .color(p.muted),
        );
        if !app.repository_view.review_comments.is_empty() {
            let mut remove_index = None;
            for (index, comment) in app.repository_view.review_comments.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(tr_fmt!(
                            "{}:{} — {}",
                            comment.path,
                            comment.line,
                            comment.body
                        ))
                        .small()
                        .color(p.text),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .button(RichText::new(tr("Remove")).small().color(p.danger))
                            .clicked()
                        {
                            remove_index = Some(index);
                        }
                    });
                });
            }
            if let Some(index) = remove_index {
                app.repository_view.review_comments.remove(index);
            }
        }
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                let path_label = ui.label(RichText::new(tr("File path")).small().color(p.muted));
                ui.add(
                    egui::TextEdit::singleline(&mut app.repository_view.review_path)
                        .hint_text(tr("src/main.rs"))
                        .desired_width(190.0),
                )
                .labelled_by(path_label.id);
            });
            ui.add_space(6.0);
            ui.vertical(|ui| {
                let line_label = ui.label(RichText::new(tr("Line")).small().color(p.muted));
                ui.add(
                    egui::TextEdit::singleline(&mut app.repository_view.review_line)
                        .hint_text(tr("42"))
                        .desired_width(55.0),
                )
                .labelled_by(line_label.id);
            });
        });
        let comment_label = ui.label(RichText::new(tr("Comment")).small().color(p.muted));
        ui.add(
            egui::TextEdit::singleline(&mut app.repository_view.review_comment_body)
                .hint_text(tr("Comment on this line...")),
        )
        .labelled_by(comment_label.id);
        let can_add = !app.repository_view.review_path.trim().is_empty()
            && app
                .repository_view
                .review_line
                .trim()
                .parse::<u64>()
                .is_ok_and(|line| line > 0)
            && !app.repository_view.review_comment_body.trim().is_empty();
        if ui
            .add_enabled(can_add, subtle_button(p, tr("Add inline comment")))
            .clicked()
        {
            app.add_inline_comment();
        }
        ui.add_space(8.0);
        let can_submit = !app.repository_view.review_busy
            && (app.repository_view.review_event == ReviewEvent::Approve
                || !app.repository_view.review_body.trim().is_empty()
                || !app.repository_view.review_comments.is_empty());
        ui.horizontal(|ui| {
            if ui
                .add_enabled(can_submit, primary_button(p, tr("Submit review")))
                .clicked()
            {
                app.submit_review(account_id, repo, number);
            }
            if ui.add(subtle_button(p, tr("Cancel"))).clicked() {
                app.repository_view.reset_review_composer();
            }
        });
    } else if ui.add(subtle_button(p, tr("Write a review..."))).clicked() {
        app.repository_view.review_open = true;
    }
}

fn matches_issue(issue: &Issue, filters: &ItemFilters) -> bool {
    if !filters.status.matches(issue.state) {
        return false;
    }
    if let Some(label) = &filters.label
        && !issue.labels.iter().any(|item| item == label)
    {
        return false;
    }
    let query = filters.search.trim().to_ascii_lowercase();
    if query.is_empty() {
        return true;
    }
    let haystack = tr_fmt!(
        "#{} {} {} {} {}",
        issue.number,
        issue.title,
        issue.body.as_deref().unwrap_or_default(),
        issue.author,
        issue.labels.join(" ")
    )
    .to_ascii_lowercase();
    haystack.contains(&query)
}

fn matches_pull(pull: &PullRequest, filters: &ItemFilters) -> bool {
    if !filters.status.matches(pull.state) {
        return false;
    }
    if let Some(label) = &filters.label
        && !pull.labels.iter().any(|item| item == label)
    {
        return false;
    }
    let query = filters.search.trim().to_ascii_lowercase();
    if query.is_empty() {
        return true;
    }
    let haystack = tr_fmt!(
        "#{} {} {} {} {} {} {}",
        pull.number,
        pull.title,
        pull.body.as_deref().unwrap_or_default(),
        pull.author,
        pull.head,
        pull.base,
        pull.labels.join(" ")
    )
    .to_ascii_lowercase();
    haystack.contains(&query)
}

fn filter_bar(
    ui: &mut egui::Ui,
    p: &Palette,
    filters: &mut ItemFilters,
    labels: &[String],
    is_pull: bool,
) {
    let id_prefix = if is_pull { "pull" } else { "issue" };
    ui.horizontal_wrapped(|ui| {
        let search = ui.add(
            egui::TextEdit::singleline(&mut filters.search)
                .hint_text(if is_pull {
                    "Search pull requests..."
                } else {
                    "Search issues..."
                })
                .desired_width(220.0),
        );
        let _ = search;
        egui::ComboBox::new(
            tr_fmt!("{}_status_filter", id_prefix),
            RichText::new(tr("Status")).small().color(p.muted),
        )
        .selected_text(filters.status.label())
        .show_ui(ui, |ui| {
            let mut statuses = vec![
                ItemStatusFilter::All,
                ItemStatusFilter::Open,
                ItemStatusFilter::Closed,
            ];
            if is_pull {
                statuses.push(ItemStatusFilter::Merged);
                statuses.push(ItemStatusFilter::Draft);
            }
            for status in statuses {
                ui.selectable_value(&mut filters.status, status, status.label());
            }
        });
        let label_text = filters.label.as_deref().unwrap_or("All labels");
        egui::ComboBox::new(
            tr_fmt!("{}_label_filter", id_prefix),
            RichText::new(tr("Label")).small().color(p.muted),
        )
        .selected_text(label_text)
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut filters.label, None, "All labels");
            for label in labels {
                ui.selectable_value(&mut filters.label, Some(label.clone()), label);
            }
        });
        egui::ComboBox::new(
            tr_fmt!("{}_sort", id_prefix),
            RichText::new(tr("Sort")).small().color(p.muted),
        )
        .selected_text(filters.sort.label())
        .show_ui(ui, |ui| {
            for sort in [ItemSort::Newest, ItemSort::Oldest, ItemSort::Title] {
                ui.selectable_value(&mut filters.sort, sort, sort.label());
            }
        });
        if filters.is_active() && ui.add(subtle_button(p, tr("Clear filters"))).clicked() {
            *filters = ItemFilters::default();
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn item_author_row(
    app: &mut JigitApp,
    ui: &mut egui::Ui,
    p: &Palette,
    forge: &ForgeKind,
    account_id: &str,
    author: &str,
    avatar_url: Option<&str>,
    created_at: Option<chrono::DateTime<chrono::Utc>>,
) {
    commit_avatar(app, ui, p, forge, author, avatar_url, 22.0);
    ui.add_space(2.0);
    if clickable_name_colored(ui, p, &tr_fmt!("@{}", author), p.muted, false)
        .on_hover_text(tr_fmt!("View {}'s profile", author))
        .clicked()
    {
        app.open_owner_profile(account_id, author);
    }
    if let Some(created) = created_at {
        ui.label(RichText::new(tr("·")).small().color(p.muted));
        ui.label(
            RichText::new(super::relative_time(created))
                .small()
                .color(p.muted),
        )
        .on_hover_text(created.format("%Y-%m-%d %H:%M UTC").to_string());
    }
}

fn issue_list_selection_key(key: &str) -> String {
    format!("issues:{key}")
}

fn pull_list_selection_key(key: &str) -> String {
    format!("pulls:{key}")
}

fn filtered_issue_indices(state: &RepositoryState, key: &str) -> Vec<usize> {
    let Some(issues) = state.issues.get(key) else {
        return Vec::new();
    };
    let mut indices: Vec<usize> = issues
        .iter()
        .enumerate()
        .filter(|(_, issue)| matches_issue(issue, &state.issue_filters))
        .map(|(index, _)| index)
        .collect();
    match state.issue_filters.sort {
        ItemSort::Newest => {
            indices.sort_by_key(|&index| std::cmp::Reverse(issues[index].created_at))
        }
        ItemSort::Oldest => indices.sort_by_key(|&index| issues[index].created_at),
        ItemSort::Title => indices.sort_by(|&a, &b| {
            issues[a]
                .title
                .to_ascii_lowercase()
                .cmp(&issues[b].title.to_ascii_lowercase())
        }),
    }
    indices
}

fn filtered_pull_indices(state: &RepositoryState, key: &str) -> Vec<usize> {
    let Some(pulls) = state.pulls.get(key) else {
        return Vec::new();
    };
    let mut indices: Vec<usize> = pulls
        .iter()
        .enumerate()
        .filter(|(_, pull)| matches_pull(pull, &state.pull_filters))
        .map(|(index, _)| index)
        .collect();
    match state.pull_filters.sort {
        ItemSort::Newest => {
            indices.sort_by_key(|&index| std::cmp::Reverse(pulls[index].created_at))
        }
        ItemSort::Oldest => indices.sort_by_key(|&index| pulls[index].created_at),
        ItemSort::Title => indices.sort_by(|&a, &b| {
            pulls[a]
                .title
                .to_ascii_lowercase()
                .cmp(&pulls[b].title.to_ascii_lowercase())
        }),
    }
    indices
}

/// Keyboard navigation for the Issues / Pull requests lists inside a repository.
pub fn handle_list_keys(app: &mut JigitApp, ctx: &egui::Context) {
    if app.settings.capturing.is_some()
        || app.palette.open
        || app.show_shortcuts
        || ctx.egui_wants_keyboard_input()
    {
        return;
    }
    if app.repository_view.selected_item.is_some() {
        if app.repository_view.page_tab == RepoPageTab::PullRequests {
            handle_pull_detail_keys(app, ctx);
        }
        return;
    }
    let Some(selection) = app.repository_view.selection.clone() else {
        return;
    };
    let repo_key = repo_items_key(&selection.account_id, &selection.full_name);
    let (state_key, items): (String, Vec<(String, String)>) = match app.repository_view.page_tab {
        RepoPageTab::Issues => {
            let indices = filtered_issue_indices(&app.repository_view, &repo_key);
            let Some(issues) = app.repository_view.issues.get(&repo_key) else {
                return;
            };
            (
                issue_list_selection_key(&repo_key),
                indices
                    .into_iter()
                    .filter_map(|index| {
                        issues
                            .get(index)
                            .map(|item| (item.id.clone(), item.title.clone()))
                    })
                    .collect(),
            )
        }
        RepoPageTab::PullRequests => {
            let indices = filtered_pull_indices(&app.repository_view, &repo_key);
            let Some(pulls) = app.repository_view.pulls.get(&repo_key) else {
                return;
            };
            (
                pull_list_selection_key(&repo_key),
                indices
                    .into_iter()
                    .filter_map(|index| {
                        pulls
                            .get(index)
                            .map(|item| (item.id.clone(), item.title.clone()))
                    })
                    .collect(),
            )
        }
        _ => return,
    };
    if items.is_empty() {
        return;
    }
    let selected = app
        .list_selection
        .get(&state_key)
        .copied()
        .unwrap_or(0)
        .min(items.len() - 1);
    let down = ctx.input_mut(|input| {
        input.consume_key(egui::Modifiers::NONE, egui::Key::J)
            || input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown)
    });
    let up = ctx.input_mut(|input| {
        input.consume_key(egui::Modifiers::NONE, egui::Key::K)
            || input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp)
    });
    let enter = ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
    let mut next = selected;
    if down {
        next = (selected + 1).min(items.len() - 1);
    }
    if up {
        next = selected.saturating_sub(1);
    }
    app.list_selection.insert(state_key, next);
    if enter && let Some((id, _)) = items.get(next) {
        app.repository_view.selected_item = Some(id.clone());
        app.repository_view.reset_item_forms();
    }
}

fn handle_pull_detail_keys(app: &mut JigitApp, ctx: &egui::Context) {
    let (overview, files, commits) = ctx.input_mut(|input| {
        (
            input.consume_key(egui::Modifiers::ALT, egui::Key::Num1),
            input.consume_key(egui::Modifiers::ALT, egui::Key::Num2),
            input.consume_key(egui::Modifiers::ALT, egui::Key::Num3),
        )
    });
    if overview {
        app.repository_view.pull_detail_tab = PullDetailTab::Overview;
    } else if files {
        app.repository_view.pull_detail_tab = PullDetailTab::Files;
    } else if commits {
        app.repository_view.pull_detail_tab = PullDetailTab::Commits;
    }
}

fn show_issues(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette, key: &str, issues_len: usize) {
    if issues_len == 0 {
        if let Some(error) = app.repository_view.issue_more_errors.get(key).cloned() {
            status_line(
                ui,
                p,
                &tr_fmt!("Could not load more issues: {}", error),
                true,
            );
        } else if app
            .repository_view
            .issue_loading_more
            .iter()
            .any(|e| e == key)
        {
            card(ui, p, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new(tr("Loading issues...")).color(p.muted));
                });
            });
        } else {
            card(ui, p, |ui| {
                ui.label(RichText::new(tr("No issues in this repository yet.")).color(p.muted));
            });
        }
        return;
    }
    let selected = app.repository_view.selected_item.as_deref().and_then(|id| {
        app.repository_view
            .issues
            .get(key)
            .and_then(|items| items.iter().find(|issue| issue.id == id))
            .cloned()
    });
    if let Some(issue) = selected {
        app.ensure_comments(&issue.account_id, &issue.repo_full_name, issue.number);
        show_issue_detail(app, ui, p, &issue);
        return;
    }

    let labels: Vec<String> = {
        let Some(issues) = app.repository_view.issues.get(key) else {
            return;
        };
        let mut labels: Vec<String> = issues
            .iter()
            .flat_map(|issue| issue.labels.iter().cloned())
            .collect();
        labels.sort();
        labels.dedup();
        labels
    };
    let mut filters = app.repository_view.issue_filters.clone();
    filter_bar(ui, p, &mut filters, &labels, false);
    app.repository_view.issue_filters = filters.clone();
    ui.add_space(6.0);

    let filtered: Vec<usize> = {
        let Some(issues) = app.repository_view.issues.get(key) else {
            return;
        };
        let mut indices: Vec<usize> = issues
            .iter()
            .enumerate()
            .filter(|(_, issue)| matches_issue(issue, &filters))
            .map(|(index, _)| index)
            .collect();
        match filters.sort {
            ItemSort::Newest => {
                indices.sort_by_key(|&index| std::cmp::Reverse(issues[index].created_at))
            }
            ItemSort::Oldest => indices.sort_by_key(|&index| issues[index].created_at),
            ItemSort::Title => indices.sort_by(|&a, &b| {
                issues[a]
                    .title
                    .to_ascii_lowercase()
                    .cmp(&issues[b].title.to_ascii_lowercase())
            }),
        }
        indices
    };
    let has_more = app
        .repository_view
        .issue_has_more
        .get(key)
        .copied()
        .unwrap_or(false);
    let loading_more = app
        .repository_view
        .issue_loading_more
        .iter()
        .any(|e| e == key);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(tr_fmt!(
                "Showing {} of {} loaded issues",
                filtered.len(),
                issues_len
            ))
            .small()
            .color(p.muted),
        );
        if loading_more {
            ui.spinner();
            ui.label(RichText::new(tr("Loading more...")).small().color(p.muted));
        }
    });
    ui.add_space(6.0);
    if filtered.is_empty() {
        card(ui, p, |ui| {
            ui.label(
                RichText::new(tr("No issues match the current search and filters.")).color(p.muted),
            );
        });
    } else {
        let forge = app
            .repository_view
            .selection
            .as_ref()
            .map(|selection| app.forge_for(&selection.account_id))
            .unwrap_or_else(|| ForgeKind::GITHUB.into());
        let selection_key = issue_list_selection_key(key);
        let selected_pos = app.list_selection.get(&selection_key).copied().unwrap_or(0);
        card(ui, p, |ui| {
            ui.set_min_width(ui.available_width());
            for (position, index) in filtered.iter().enumerate() {
                if position > 0 {
                    ui.separator();
                }
                let Some(issue) = app
                    .repository_view
                    .issues
                    .get(key)
                    .and_then(|items| items.get(*index))
                    .cloned()
                else {
                    continue;
                };
                let is_selected = position == selected_pos;
                egui::Frame::default()
                    .fill(if is_selected { p.brand_soft } else { p.panel })
                    .corner_radius(6.0)
                    .inner_margin(egui::Margin::symmetric(4, 4))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            state_badge(ui, p, issue.state);
                            if clickable_name_colored(
                                ui,
                                p,
                                &tr_fmt!("#{} {}", issue.number, issue.title),
                                p.text,
                                true,
                            )
                            .on_hover_text(tr("Open issue"))
                            .clicked()
                            {
                                app.list_selection.insert(selection_key.clone(), position);
                                app.repository_view.selected_item = Some(issue.id.clone());
                                app.repository_view.reset_item_forms();
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let comments = if issue.comments == 1 {
                                        "1 comment".to_owned()
                                    } else {
                                        tr_fmt!("{} comments", issue.comments)
                                    };
                                    ui.label(RichText::new(comments).small().color(p.muted));
                                },
                            );
                        });
                        ui.horizontal(|ui| {
                            ui.add_space(4.0);
                            item_author_row(
                                app,
                                ui,
                                p,
                                &forge,
                                &issue.account_id,
                                &issue.author,
                                issue.avatar_url.as_deref(),
                                issue.created_at,
                            );
                            for label in &issue.labels {
                                badge(ui, p, label, p.canvas, p.muted);
                            }
                        });
                    });
            }
        });
    }
    ui.add_space(8.0);
    let more_error = app.repository_view.issue_more_errors.get(key).cloned();
    let retry = more_items_footer(
        ui,
        p,
        if has_more { Some("issues") } else { None },
        loading_more,
        more_error.as_deref(),
    );
    if retry {
        app.retry_more_issues(key);
    }
}

#[derive(Default)]
struct CommentHeaderAction {
    ask_delete: bool,
    confirm_delete: bool,
    cancel_delete: bool,
    edit_requested: bool,
}

fn issue_comment_header<R>(
    ui: &mut egui::Ui,
    p: &Palette,
    author: &str,
    created_at: Option<chrono::DateTime<chrono::Utc>>,
    is_author: bool,
    right: impl FnOnce(&mut egui::Ui) -> R,
) -> (bool, R) {
    let mut author_clicked = false;
    let result = egui::Frame::default()
        .fill(p.field_bg)
        .corner_radius(egui::CornerRadius {
            nw: 9,
            ne: 9,
            sw: 0,
            se: 0,
        })
        .inner_margin(egui::Margin::symmetric(12, 7))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                if clickable_name_colored(ui, p, &tr_fmt!("@{}", author), p.brand_strong, true)
                    .on_hover_text(tr_fmt!("View {}'s profile", author))
                    .clicked()
                {
                    author_clicked = true;
                }
                if let Some(created) = created_at {
                    ui.label(
                        RichText::new(tr_fmt!("commented {}", super::relative_time(created)))
                            .small()
                            .color(p.muted),
                    )
                    .on_hover_text(created.format("%Y-%m-%d %H:%M UTC").to_string());
                }
                if is_author {
                    badge(ui, p, tr("Author"), p.brand_soft, p.brand_strong);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), right)
                    .inner
            })
            .inner
        });
    (author_clicked, result.inner)
}

fn show_issue_detail(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette, issue: &Issue) {
    app.ensure_issue_meta(&issue.account_id, &issue.repo_full_name, issue.number);
    app.ensure_timeline(&issue.account_id, &issue.repo_full_name, issue.number);
    let forge = app.forge_for(&issue.account_id);
    let key = comments_key(&issue.account_id, &issue.repo_full_name, issue.number);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(&issue.title)
                .size(24.0)
                .strong()
                .color(p.text),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if let Some(url) = Some(issue.html_url.clone()) {
                link_button(ui, p, tr("Open on forge"), &url);
            }
        });
    });
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        state_badge(ui, p, issue.state);
        if let Some(created) = issue.created_at {
            ui.label(
                RichText::new(tr_fmt!("opened {}", super::relative_time(created)))
                    .small()
                    .color(p.muted),
            )
            .on_hover_text(created.format("%Y-%m-%d %H:%M UTC").to_string());
        }
        ui.label(RichText::new(tr("by")).small().color(p.muted));
        if clickable_name_colored(ui, p, &tr_fmt!("@{}", issue.author), p.brand_strong, true)
            .on_hover_text(tr_fmt!("View {}'s profile", issue.author))
            .clicked()
        {
            app.open_owner_profile(&issue.account_id, &issue.author);
        }
        if issue.comments > 0 {
            ui.label(
                RichText::new(tr_fmt!("· {} comments", issue.comments))
                    .small()
                    .color(p.muted),
            );
        }
    });
    ui.add_space(10.0);
    let full_width = ui.available_width();
    if full_width >= 720.0 {
        let side_width = 260.0;
        let main_width = (full_width - side_width - 16.0).max(320.0);
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(main_width, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_min_width(main_width);
                    ui.set_max_width(main_width);
                    issue_main_column(app, ui, p, &forge, issue, &key);
                },
            );
            ui.add_space(16.0);
            ui.allocate_ui_with_layout(
                egui::vec2(side_width, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_min_width(side_width);
                    ui.set_max_width(side_width);
                    issue_sidebar(app, ui, p, issue, &key);
                },
            );
        });
    } else {
        issue_main_column(app, ui, p, &forge, issue, &key);
        ui.add_space(12.0);
        issue_sidebar(app, ui, p, issue, &key);
    }
}

fn issue_main_column(
    app: &mut JigitApp,
    ui: &mut egui::Ui,
    p: &Palette,
    forge: &ForgeKind,
    issue: &Issue,
    key: &str,
) {
    // Issue description as the first comment-style card.
    ui.horizontal_top(|ui| {
        commit_avatar(
            app,
            ui,
            p,
            forge,
            &issue.author,
            issue.avatar_url.as_deref(),
            32.0,
        );
        ui.add_space(4.0);
        let card_width = ui.available_width();
        ui.allocate_ui_with_layout(
            egui::vec2(card_width, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_min_width(card_width);
                egui::Frame::default()
                    .fill(p.panel)
                    .stroke(egui::Stroke::new(1.0, p.border))
                    .corner_radius(9.0)
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 0.0;
                        let (author_clicked, _) = issue_comment_header(
                            ui,
                            p,
                            &issue.author,
                            issue.created_at,
                            true,
                            |_ui| (),
                        );
                        if author_clicked {
                            app.open_owner_profile(&issue.account_id, &issue.author);
                        }
                        ui.separator();
                        egui::Frame::default()
                            .inner_margin(egui::Margin::symmetric(12, 10))
                            .show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                if app.repository_view.editing {
                                    edit_form(
                                        app,
                                        ui,
                                        p,
                                        &issue.account_id,
                                        &issue.repo_full_name,
                                        issue.number,
                                        false,
                                    );
                                } else {
                                    body_view(app, ui, p, issue.body.as_deref());
                                }
                                reactions_section(
                                    app,
                                    ui,
                                    p,
                                    &issue.account_id,
                                    &issue.repo_full_name,
                                    issue.number,
                                    false,
                                );
                            });
                    });
            },
        );
    });
    ui.add_space(8.0);

    let own_username = app
        .all_accounts()
        .into_iter()
        .find(|account| account.id == issue.account_id.to_string())
        .map(|account| account.username);
    let supports_reactions = app.is_demo(&issue.account_id)
        || app
            .registry
            .get(&app.forge_for(&issue.account_id))
            .is_some_and(|adapter| adapter.supports_reactions());
    let delete_busy = app.repository_view.comment_delete_busy;
    let comments = app.repository_view.comments.get(key).cloned();
    let comments_loading = app
        .repository_view
        .comment_loading
        .iter()
        .any(|entry| entry == key);
    let comments_error = app.repository_view.comment_errors.get(key).cloned();
    let events = app.repository_view.timelines.get(key).cloned();
    let timeline_loading = app
        .repository_view
        .timeline_loading
        .iter()
        .any(|entry| entry == key);
    let timeline_error = app.repository_view.timeline_errors.get(key).cloned();

    enum Feed<'a> {
        Event(&'a TimelineEvent),
        Comment(&'a Comment),
    }
    let mut feed: Vec<(i64, u8, Feed<'_>)> = Vec::new();
    if let Some(events) = &events {
        for event in events {
            let kind = event.kind.to_ascii_lowercase();
            if kind.contains("comment") {
                continue;
            }
            let ts = event
                .created_at
                .map(|date| date.timestamp())
                .unwrap_or(i64::MAX);
            feed.push((ts, 0, Feed::Event(event)));
        }
    }
    if let Some(comments) = &comments {
        for comment in comments {
            let ts = comment
                .created_at
                .map(|date| date.timestamp())
                .unwrap_or(i64::MAX);
            feed.push((ts, 1, Feed::Comment(comment)));
        }
    }
    feed.sort_by_key(|(ts, order, _)| (*ts, *order));
    for (_, _, item) in feed {
        match item {
            Feed::Event(event) => issue_timeline_row(app, ui, p, &issue.account_id, forge, event),
            Feed::Comment(comment) => issue_comment_card(
                app,
                ui,
                p,
                forge,
                &issue.account_id,
                &issue.repo_full_name,
                issue.number,
                &issue.author,
                own_username.as_deref(),
                comment,
                delete_busy,
                supports_reactions,
            ),
        }
    }
    if comments.is_none() {
        if comments_loading {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(
                    RichText::new(tr("Loading comments..."))
                        .small()
                        .color(p.muted),
                );
            });
        } else if let Some(error) = comments_error {
            status_line(ui, p, &tr_fmt!("Could not load comments: {}", error), true);
            if ui.add(subtle_button(p, tr("Retry"))).clicked() {
                app.retry_comments(&issue.account_id, &issue.repo_full_name, issue.number);
            }
        }
    }
    if events.is_none() {
        if timeline_loading {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(
                    RichText::new(tr("Loading activity..."))
                        .small()
                        .color(p.muted),
                );
            });
        } else if let Some(error) = timeline_error {
            ui.label(
                RichText::new(tr_fmt!("Activity timeline unavailable: {}", error))
                    .small()
                    .color(p.muted),
            );
        }
    }
    ui.add_space(8.0);
    comment_composer_card(
        app,
        ui,
        p,
        &issue.account_id,
        &issue.repo_full_name,
        issue.number,
    );
}

fn timeline_event_icon(kind: &str) -> icons::Icon {
    let lower = kind.to_ascii_lowercase();
    if lower.contains("label") {
        icons::Icon::Filter
    } else if lower.contains("commit") || lower.contains("referenc") || lower.contains("push") {
        icons::Icon::Commit
    } else if lower.contains("close") || lower.contains("reopen") || lower.contains("merge") {
        icons::Icon::Issues
    } else if lower.contains("assign") {
        icons::Icon::User
    } else if lower.contains("milestone") {
        icons::Icon::Pin
    } else if lower.contains("review") {
        icons::Icon::Comment
    } else {
        icons::Icon::History
    }
}

fn issue_timeline_row(
    app: &mut JigitApp,
    ui: &mut egui::Ui,
    p: &Palette,
    account_id: &str,
    forge: &ForgeKind,
    event: &TimelineEvent,
) {
    ui.horizontal_wrapped(|ui| {
        let (icon_rect, _) = ui.allocate_exact_size(egui::vec2(24.0, 24.0), egui::Sense::hover());
        ui.painter()
            .circle_filled(icon_rect.center(), 11.0, p.field_bg);
        icons::paint(
            ui.painter(),
            icon_rect.shrink(5.0),
            timeline_event_icon(&event.kind),
            p.muted,
        );
        commit_avatar(
            app,
            ui,
            p,
            forge,
            &event.actor,
            event.avatar_url.as_deref(),
            20.0,
        );
        if clickable_name(ui, p, &tr_fmt!("@{}", event.actor), true)
            .on_hover_text(tr_fmt!("View {}'s profile", event.actor))
            .clicked()
        {
            app.open_owner_profile(account_id, &event.actor);
        }
        ui.label(RichText::new(&event.summary).small().color(p.text));
        if let Some(date) = event.created_at {
            ui.label(
                RichText::new(super::relative_time(date))
                    .small()
                    .color(p.muted),
            )
            .on_hover_text(date.format("%Y-%m-%d %H:%M UTC").to_string());
        }
    });
    ui.add_space(4.0);
}

#[allow(clippy::too_many_arguments)]
fn issue_comment_card(
    app: &mut JigitApp,
    ui: &mut egui::Ui,
    p: &Palette,
    forge: &ForgeKind,
    account_id: &str,
    repo: &str,
    number: u64,
    issue_author: &str,
    own_username: Option<&str>,
    comment: &Comment,
    delete_busy: bool,
    supports_reactions: bool,
) {
    let can_delete =
        own_username.is_some_and(|username| username.eq_ignore_ascii_case(&comment.author));
    let confirming =
        app.repository_view.comment_delete_confirm.as_deref() == Some(comment.id.as_str());
    let editing_this = app
        .repository_view
        .comment_editing
        .as_ref()
        .is_some_and(|(id, _)| id == &comment.id);
    ui.horizontal_top(|ui| {
        commit_avatar(
            app,
            ui,
            p,
            forge,
            &comment.author,
            comment.avatar_url.as_deref(),
            32.0,
        );
        ui.add_space(4.0);
        let card_width = ui.available_width();
        ui.allocate_ui_with_layout(
            egui::vec2(card_width, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_min_width(card_width);
                egui::Frame::default()
                    .fill(p.panel)
                    .stroke(egui::Stroke::new(1.0, p.border))
                    .corner_radius(9.0)
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 0.0;
                        let (author_clicked, action) = issue_comment_header(
                            ui,
                            p,
                            &comment.author,
                            comment.created_at,
                            comment.author.eq_ignore_ascii_case(issue_author),
                            |ui| {
                                let mut action = CommentHeaderAction::default();
                                if can_delete
                                    && !editing_this
                                    && ui
                                        .add_enabled_ui(!delete_busy, |ui| {
                                            icons::icon_button(
                                                ui,
                                                p,
                                                icons::Icon::Edit,
                                                tr("Edit comment"),
                                            )
                                        })
                                        .inner
                                        .clicked()
                                {
                                    action.edit_requested = true;
                                }
                                if can_delete && confirming {
                                    if icons::icon_button(ui, p, icons::Icon::Close, tr("Cancel"))
                                        .clicked()
                                    {
                                        action.cancel_delete = true;
                                    }
                                    if ui
                                        .add_enabled_ui(!delete_busy, |ui| {
                                            icons::icon_button_colored(
                                                ui,
                                                p,
                                                icons::Icon::Trash,
                                                tr("Confirm delete"),
                                                p.danger,
                                            )
                                        })
                                        .inner
                                        .clicked()
                                    {
                                        action.confirm_delete = true;
                                    }
                                } else if can_delete
                                    && ui
                                        .add_enabled_ui(!delete_busy, |ui| {
                                            icons::icon_button_colored(
                                                ui,
                                                p,
                                                icons::Icon::Trash,
                                                tr("Delete this comment"),
                                                p.danger,
                                            )
                                        })
                                        .inner
                                        .clicked()
                                {
                                    action.ask_delete = true;
                                }
                                action
                            },
                        );
                        if author_clicked {
                            app.open_owner_profile(account_id, &comment.author);
                        }
                        if action.cancel_delete {
                            app.repository_view.comment_delete_confirm = None;
                        }
                        if action.ask_delete {
                            app.repository_view.comment_delete_confirm = Some(comment.id.clone());
                        }
                        if action.confirm_delete {
                            app.delete_comment(account_id, repo, number, &comment.id);
                        }
                        if action.edit_requested {
                            app.repository_view.comment_editing =
                                Some((comment.id.clone(), comment.body.clone()));
                            app.repository_view.comment_delete_confirm = None;
                        }
                        ui.separator();
                        egui::Frame::default()
                            .inner_margin(egui::Margin::symmetric(12, 10))
                            .show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                if editing_this {
                                    let mention_candidates =
                                        app.mention_candidates(account_id, repo, Some(number));
                                    let mut form = app
                                        .repository_view
                                        .comment_editing
                                        .clone()
                                        .unwrap_or_default();
                                    let output = egui::TextEdit::multiline(&mut form.1)
                                        .desired_rows(3)
                                        .hint_text(tr("Write a comment..."))
                                        .show(ui);
                                    let cursor = output
                                        .response
                                        .has_focus()
                                        .then(|| {
                                            output
                                                .cursor_range
                                                .map(|range| usize::from(range.primary.index))
                                        })
                                        .flatten();
                                    mention_suggestions(
                                        ui,
                                        p,
                                        &mut form.1,
                                        cursor,
                                        &mention_candidates,
                                    );
                                    ui.add_space(4.0);
                                    let mut save = false;
                                    let mut cancel = false;
                                    ui.horizontal(|ui| {
                                        let can_save = !app.repository_view.comment_edit_busy
                                            && !form.1.trim().is_empty();
                                        if ui
                                            .add_enabled(can_save, primary_button(p, tr("Save")))
                                            .clicked()
                                        {
                                            save = true;
                                        }
                                        if ui.add(subtle_button(p, tr("Cancel"))).clicked() {
                                            cancel = true;
                                        }
                                        if app.repository_view.comment_edit_busy {
                                            ui.spinner();
                                        }
                                    });
                                    if cancel {
                                        app.repository_view.comment_editing = None;
                                    } else if save {
                                        app.repository_view.comment_editing = Some(form);
                                        app.submit_comment_edit(account_id, repo, number);
                                    } else {
                                        app.repository_view.comment_editing = Some(form);
                                    }
                                } else {
                                    super::markdown::render_markdown(app, ui, p, &comment.body);
                                    if supports_reactions {
                                        comment_reactions_section(
                                            app,
                                            ui,
                                            p,
                                            account_id,
                                            repo,
                                            number,
                                            &comment.id,
                                        );
                                    }
                                }
                            });
                    });
            },
        );
    });
    ui.add_space(8.0);
}

fn issue_sidebar(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette, issue: &Issue, key: &str) {
    let account_id = issue.account_id.as_ref();
    let repo = issue.repo_full_name.as_ref();
    let permissions = app.repo_permissions(account_id, repo);
    let own_username = app
        .all_accounts()
        .into_iter()
        .find(|account| account.id == account_id)
        .map(|account| account.username);
    let is_author = own_username
        .as_deref()
        .is_some_and(|username| username.eq_ignore_ascii_case(&issue.author));
    let can_manage = permissions.triage || is_author;
    card(ui, p, |ui| {
        ui.set_min_width(ui.available_width());

        // Labels
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr("Labels")).small().strong().color(p.muted));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if permissions.triage
                    && icons::icon_toggle(
                        ui,
                        p,
                        icons::Icon::Edit,
                        app.repository_view.editing_labels,
                        tr("Edit labels"),
                    )
                    .clicked()
                {
                    app.toggle_label_editor(account_id, repo, &issue.labels);
                }
            });
        });
        if issue.labels.is_empty() {
            ui.label(RichText::new(tr("None")).small().color(p.muted));
        } else {
            ui.horizontal_wrapped(|ui| {
                for label in &issue.labels {
                    badge(ui, p, label, p.brand_soft, p.brand_strong);
                }
            });
        }
        if permissions.triage && app.repository_view.editing_labels {
            label_editor(app, ui, p, account_id, repo, issue.number, false);
        }
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(8.0);

        // Assignees
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(tr("Assignees"))
                    .small()
                    .strong()
                    .color(p.muted),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if permissions.triage
                    && icons::icon_toggle(
                        ui,
                        p,
                        icons::Icon::Edit,
                        app.repository_view.editing_assignees,
                        tr("Edit assignees"),
                    )
                    .clicked()
                {
                    app.toggle_assignee_editor(account_id, repo, &issue.assignees);
                }
            });
        });
        if issue.assignees.is_empty() {
            ui.label(RichText::new(tr("None")).small().color(p.muted));
        } else {
            ui.horizontal_wrapped(|ui| {
                for login in &issue.assignees {
                    user_label(ui, p, login);
                }
            });
        }
        if permissions.triage && app.repository_view.editing_assignees {
            assignee_editor(app, ui, p, account_id, repo, issue.number, false);
        }
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(8.0);

        // Milestone
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(tr("Milestone"))
                    .small()
                    .strong()
                    .color(p.muted),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if permissions.triage
                    && icons::icon_toggle(
                        ui,
                        p,
                        icons::Icon::Edit,
                        app.repository_view.editing_milestone,
                        tr("Edit milestone"),
                    )
                    .clicked()
                {
                    app.toggle_milestone_editor(account_id, repo, issue.milestone.as_ref());
                }
            });
        });
        if let Some(milestone) = &issue.milestone {
            badge(ui, p, &milestone.title, p.brand_soft, p.brand_strong);
        } else {
            ui.label(RichText::new(tr("No milestone")).small().color(p.muted));
        }
        if permissions.triage && app.repository_view.editing_milestone {
            milestone_editor(app, ui, p, account_id, repo, issue.number, false);
        }
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(8.0);

        // Participants
        ui.label(
            RichText::new(tr("Participants"))
                .small()
                .strong()
                .color(p.muted),
        );
        let mut participants: Vec<(String, Option<String>)> = vec![(
            issue.author.clone(),
            issue.avatar_url.as_ref().map(|value| value.to_string()),
        )];
        if let Some(comments) = app.repository_view.comments.get(key) {
            for comment in comments {
                if !participants
                    .iter()
                    .any(|(name, _)| name.eq_ignore_ascii_case(&comment.author))
                {
                    participants.push((
                        comment.author.clone(),
                        comment.avatar_url.as_ref().map(|value| value.to_string()),
                    ));
                }
            }
        }
        let forge = app.forge_for(account_id);
        ui.horizontal_wrapped(|ui| {
            for (name, avatar) in &participants {
                commit_avatar(app, ui, p, &forge, name, avatar.as_deref(), 22.0);
            }
        });
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(8.0);

        // Notifications
        ui.label(
            RichText::new(tr("Notifications"))
                .small()
                .strong()
                .color(p.muted),
        );
        let subscription = app.repository_view.subscription.get(key).copied().flatten();
        if let Some(subscribed) = subscription {
            let label = if subscribed {
                tr("Subscribed")
            } else {
                tr("Subscribe")
            };
            if icons::labeled_button(
                ui,
                p,
                icons::Icon::Bell,
                label,
                tr("Toggle notifications for this issue"),
            )
            .clicked()
            {
                app.toggle_subscription(account_id, repo, issue.number, !subscribed);
            }
        } else if app
            .repository_view
            .subscription_loading
            .iter()
            .any(|id| id == key)
        {
            ui.spinner();
        }
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(8.0);

        // Reference
        ui.label(
            RichText::new(tr("Reference"))
                .small()
                .strong()
                .color(p.muted),
        );
        let reference = tr_fmt!("{}#{}", repo, issue.number);
        ui.horizontal(|ui| {
            ui.label(RichText::new(&reference).monospace().small().color(p.text));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icons::icon_button(ui, p, icons::Icon::Link, tr("Copy reference")).clicked() {
                    ui.ctx().copy_text(reference.clone());
                    app.set_status(tr_fmt!("Copied {}", reference), false);
                }
                if icons::icon_button(ui, p, icons::Icon::External, tr("Open on forge")).clicked() {
                    let _ = open::that(&issue.html_url);
                }
            });
        });
        if can_manage {
            ui.add_space(8.0);
            ui.separator();
            ui.add_space(8.0);

            // Actions
            ui.label(RichText::new(tr("Actions")).small().strong().color(p.muted));
            ui.horizontal_wrapped(|ui| {
                let editing = app.repository_view.editing;
                if icons::labeled_button(
                    ui,
                    p,
                    icons::Icon::Edit,
                    if editing {
                        tr("Cancel edit")
                    } else {
                        tr("Edit")
                    },
                    tr("Edit title and description"),
                )
                .clicked()
                {
                    if editing {
                        app.repository_view.editing = false;
                    } else {
                        app.repository_view.editing = true;
                        app.repository_view.edit_title = issue.title.clone();
                        app.repository_view.edit_body = issue.body.clone().unwrap_or_default();
                    }
                }
                let state_label = if issue.state == ItemState::Closed {
                    tr("Reopen")
                } else {
                    tr("Close")
                };
                let state_icon = if issue.state == ItemState::Closed {
                    icons::Icon::Check
                } else {
                    icons::Icon::Close
                };
                if icons::labeled_button(ui, p, state_icon, state_label, tr("Change issue state"))
                    .clicked()
                {
                    app.set_item_state(
                        account_id,
                        repo,
                        issue.number,
                        false,
                        if issue.state == ItemState::Closed {
                            ItemState::Open
                        } else {
                            ItemState::Closed
                        },
                    );
                }
            });
        }
    });
}

fn show_pulls(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette, key: &str, pulls_len: usize) {
    if pulls_len == 0 {
        if let Some(error) = app.repository_view.pull_more_errors.get(key).cloned() {
            status_line(
                ui,
                p,
                &tr_fmt!("Could not load more pull requests: {}", error),
                true,
            );
        } else if app
            .repository_view
            .pull_loading_more
            .iter()
            .any(|e| e == key)
        {
            card(ui, p, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new(tr("Loading pull requests...")).color(p.muted));
                });
            });
        } else {
            card(ui, p, |ui| {
                ui.label(
                    RichText::new(tr("No pull requests in this repository yet.")).color(p.muted),
                );
            });
        }
        return;
    }
    let selected = app.repository_view.selected_item.as_deref().and_then(|id| {
        app.repository_view
            .pulls
            .get(key)
            .and_then(|items| items.iter().find(|pull| pull.id == id))
            .cloned()
    });
    if let Some(pull) = selected {
        app.ensure_comments(&pull.account_id, &pull.repo_full_name, pull.number);
        app.ensure_reviews(&pull.account_id, &pull.repo_full_name, pull.number);
        show_pull_detail(app, ui, p, &pull);
        return;
    }

    let labels: Vec<String> = {
        let Some(pulls) = app.repository_view.pulls.get(key) else {
            return;
        };
        let mut labels: Vec<String> = pulls
            .iter()
            .flat_map(|pull| pull.labels.iter().cloned())
            .collect();
        labels.sort();
        labels.dedup();
        labels
    };
    let mut filters = app.repository_view.pull_filters.clone();
    filter_bar(ui, p, &mut filters, &labels, true);
    app.repository_view.pull_filters = filters.clone();
    ui.add_space(6.0);

    let filtered: Vec<usize> = {
        let Some(pulls) = app.repository_view.pulls.get(key) else {
            return;
        };
        let mut indices: Vec<usize> = pulls
            .iter()
            .enumerate()
            .filter(|(_, pull)| matches_pull(pull, &filters))
            .map(|(index, _)| index)
            .collect();
        match filters.sort {
            ItemSort::Newest => {
                indices.sort_by_key(|&index| std::cmp::Reverse(pulls[index].created_at))
            }
            ItemSort::Oldest => indices.sort_by_key(|&index| pulls[index].created_at),
            ItemSort::Title => indices.sort_by(|&a, &b| {
                pulls[a]
                    .title
                    .to_ascii_lowercase()
                    .cmp(&pulls[b].title.to_ascii_lowercase())
            }),
        }
        indices
    };
    let has_more = app
        .repository_view
        .pull_has_more
        .get(key)
        .copied()
        .unwrap_or(false);
    let loading_more = app
        .repository_view
        .pull_loading_more
        .iter()
        .any(|e| e == key);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(tr_fmt!(
                "Showing {} of {} loaded pull requests",
                filtered.len(),
                pulls_len
            ))
            .small()
            .color(p.muted),
        );
        if loading_more {
            ui.spinner();
            ui.label(RichText::new(tr("Loading more...")).small().color(p.muted));
        }
    });
    ui.add_space(6.0);
    if filtered.is_empty() {
        card(ui, p, |ui| {
            ui.label(
                RichText::new(tr("No pull requests match the current search and filters."))
                    .color(p.muted),
            );
        });
    } else {
        let forge = app
            .repository_view
            .selection
            .as_ref()
            .map(|selection| app.forge_for(&selection.account_id))
            .unwrap_or_else(|| ForgeKind::GITHUB.into());
        let selection_key = pull_list_selection_key(key);
        let selected_pos = app.list_selection.get(&selection_key).copied().unwrap_or(0);
        card(ui, p, |ui| {
            ui.set_min_width(ui.available_width());
            for (position, index) in filtered.iter().enumerate() {
                if position > 0 {
                    ui.separator();
                }
                let Some(pull) = app
                    .repository_view
                    .pulls
                    .get(key)
                    .and_then(|items| items.get(*index))
                    .cloned()
                else {
                    continue;
                };
                let is_selected = position == selected_pos;
                egui::Frame::default()
                    .fill(if is_selected { p.brand_soft } else { p.panel })
                    .corner_radius(6.0)
                    .inner_margin(egui::Margin::symmetric(4, 4))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            state_badge(ui, p, pull.state);
                            if clickable_name_colored(
                                ui,
                                p,
                                &tr_fmt!("#{} {}", pull.number, pull.title),
                                p.text,
                                true,
                            )
                            .on_hover_text(tr("Open pull request"))
                            .clicked()
                            {
                                app.list_selection.insert(selection_key.clone(), position);
                                app.repository_view.selected_item = Some(pull.id.clone());
                                app.repository_view.reset_item_forms();
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    badge(
                                        ui,
                                        p,
                                        &tr_fmt!("{} -> {}", pull.head, pull.base),
                                        p.brand_soft,
                                        p.brand_strong,
                                    );
                                },
                            );
                        });
                        ui.horizontal(|ui| {
                            ui.add_space(4.0);
                            item_author_row(
                                app,
                                ui,
                                p,
                                &forge,
                                &pull.account_id,
                                &pull.author,
                                pull.avatar_url.as_deref(),
                                pull.created_at,
                            );
                            for label in &pull.labels {
                                badge(ui, p, label, p.canvas, p.muted);
                            }
                        });
                    });
            }
        });
    }
    ui.add_space(8.0);
    let more_error = app.repository_view.pull_more_errors.get(key).cloned();
    let retry = more_items_footer(
        ui,
        p,
        if has_more {
            Some("pull requests")
        } else {
            None
        },
        loading_more,
        more_error.as_deref(),
    );
    if retry {
        app.retry_more_pulls(key);
    }
}

fn more_items_footer(
    ui: &mut egui::Ui,
    p: &Palette,
    has_more: Option<&str>,
    loading_more: bool,
    error: Option<&str>,
) -> bool {
    let mut retry = false;
    if let Some(error) = error {
        status_line(
            ui,
            p,
            &tr_fmt!(
                "Could not load more {}: {}",
                has_more.unwrap_or("items"),
                error
            ),
            true,
        );
        ui.add_space(4.0);
        if ui.add(subtle_button(p, tr("Retry"))).clicked() {
            retry = true;
        }
    } else if loading_more || has_more.is_some() {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(
                RichText::new(tr_fmt!("Loading more {}...", has_more.unwrap_or("items")))
                    .small()
                    .color(p.muted),
            );
        });
    }
    retry
}

fn show_pull_detail(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette, pull: &PullRequest) {
    app.ensure_issue_meta(&pull.account_id, &pull.repo_full_name, pull.number);
    app.ensure_pull_reviewers(&pull.account_id, &pull.repo_full_name, pull.number);
    let forge = app.forge_for(&pull.account_id);
    let key = comments_key(&pull.account_id, &pull.repo_full_name, pull.number);
    let permissions = app.repo_permissions(&pull.account_id, &pull.repo_full_name);
    let own_username = app
        .all_accounts()
        .into_iter()
        .find(|account| account.id == pull.account_id.as_ref())
        .map(|account| account.username);
    let is_author = own_username
        .as_deref()
        .is_some_and(|username| username.eq_ignore_ascii_case(&pull.author));
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(tr_fmt!("#{} {}", pull.number, pull.title))
                .size(24.0)
                .strong()
                .color(p.text),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            link_button(ui, p, tr("Open on forge"), &pull.html_url);
        });
    });
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        state_badge(ui, p, pull.state);
        if let Some(created) = pull.created_at {
            ui.label(
                RichText::new(tr_fmt!("opened {}", super::relative_time(created)))
                    .small()
                    .color(p.muted),
            )
            .on_hover_text(created.format("%Y-%m-%d %H:%M UTC").to_string());
        }
        ui.label(RichText::new(tr("by")).small().color(p.muted));
        if clickable_name_colored(ui, p, &tr_fmt!("@{}", pull.author), p.brand_strong, true)
            .on_hover_text(tr_fmt!("View {}'s profile", pull.author))
            .clicked()
        {
            app.open_owner_profile(&pull.account_id, &pull.author);
        }
        if let Some(count) = app.repository_view.comments.get(&key).map(Vec::len) {
            ui.label(
                RichText::new(tr_fmt!("· {} comments", count))
                    .small()
                    .color(p.muted),
            );
        }
        badge(
            ui,
            p,
            &tr_fmt!("{} -> {}", pull.head, pull.base),
            p.brand_soft,
            p.brand_strong,
        );
    });
    ui.add_space(10.0);
    let full_width = ui.available_width();
    if full_width >= 760.0 {
        let side_width = 280.0;
        let main_width = (full_width - side_width - 16.0).max(320.0);
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(main_width, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_min_width(main_width);
                    ui.set_max_width(main_width);
                    pull_main_column(app, ui, p, &forge, pull, &key, permissions, is_author);
                },
            );
            ui.add_space(16.0);
            ui.allocate_ui_with_layout(
                egui::vec2(side_width, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_min_width(side_width);
                    ui.set_max_width(side_width);
                    pull_sidebar(app, ui, p, pull, &key, permissions, is_author);
                },
            );
        });
    } else {
        pull_main_column(app, ui, p, &forge, pull, &key, permissions, is_author);
        ui.add_space(12.0);
        pull_sidebar(app, ui, p, pull, &key, permissions, is_author);
    }
}

#[allow(clippy::too_many_arguments)]
fn pull_main_column(
    app: &mut JigitApp,
    ui: &mut egui::Ui,
    p: &Palette,
    forge: &ForgeKind,
    pull: &PullRequest,
    key: &str,
    permissions: crate::model::RepoPermissions,
    is_author: bool,
) {
    let detail_tab = app.repository_view.pull_detail_tab;
    ui.horizontal_wrapped(|ui| {
        for (tab, icon, label, shortcut) in [
            (
                PullDetailTab::Overview,
                icons::Icon::Comment,
                tr("Overview"),
                "Alt+1",
            ),
            (
                PullDetailTab::Files,
                icons::Icon::Edit,
                tr("Files changed"),
                "Alt+2",
            ),
            (
                PullDetailTab::Commits,
                icons::Icon::Commit,
                tr("Commits"),
                "Alt+3",
            ),
        ] {
            if icons::tab_button(ui, p, icon, label, detail_tab == tab)
                .on_hover_text(tr_fmt!("{} ({})", label, shortcut))
                .clicked()
            {
                app.repository_view.pull_detail_tab = tab;
            }
        }
    });
    ui.add_space(8.0);
    match detail_tab {
        PullDetailTab::Overview => {
            // PR description as a comment-style card.
            ui.horizontal_top(|ui| {
                commit_avatar(
                    app,
                    ui,
                    p,
                    forge,
                    &pull.author,
                    pull.avatar_url.as_deref(),
                    32.0,
                );
                ui.add_space(4.0);
                let card_width = ui.available_width();
                ui.allocate_ui_with_layout(
                    egui::vec2(card_width, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_min_width(card_width);
                        egui::Frame::default()
                            .fill(p.panel)
                            .stroke(egui::Stroke::new(1.0, p.border))
                            .corner_radius(9.0)
                            .show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.spacing_mut().item_spacing.y = 0.0;
                                let (clicked, _) = issue_comment_header(
                                    ui,
                                    p,
                                    &pull.author,
                                    pull.created_at,
                                    true,
                                    |_ui| (),
                                );
                                if clicked {
                                    app.open_owner_profile(&pull.account_id, &pull.author);
                                }
                                ui.separator();
                                egui::Frame::default()
                                    .inner_margin(egui::Margin::symmetric(12, 10))
                                    .show(ui, |ui| {
                                        ui.set_min_width(ui.available_width());
                                        if app.repository_view.editing {
                                            edit_form(
                                                app,
                                                ui,
                                                p,
                                                &pull.account_id,
                                                &pull.repo_full_name,
                                                pull.number,
                                                true,
                                            );
                                        } else {
                                            body_view(app, ui, p, pull.body.as_deref());
                                        }
                                        reactions_section(
                                            app,
                                            ui,
                                            p,
                                            &pull.account_id,
                                            &pull.repo_full_name,
                                            pull.number,
                                            false,
                                        );
                                    });
                            });
                    },
                );
            });
            ui.add_space(8.0);

            let comments = app.repository_view.comments.get(key).cloned();
            let comments_loading = app
                .repository_view
                .comment_loading
                .iter()
                .any(|entry| entry == key);
            let comments_error = app.repository_view.comment_errors.get(key).cloned();
            let events = app.repository_view.timelines.get(key).cloned();
            let timeline_loading = app
                .repository_view
                .timeline_loading
                .iter()
                .any(|entry| entry == key);
            let timeline_error = app.repository_view.timeline_errors.get(key).cloned();
            let delete_busy = app.repository_view.comment_delete_busy;
            let supports_reactions = app.is_demo(&pull.account_id)
                || app
                    .registry
                    .get(&app.forge_for(&pull.account_id))
                    .is_some_and(|adapter| adapter.supports_reactions());
            enum Feed<'a> {
                Event(&'a TimelineEvent),
                Comment(&'a Comment),
            }
            let mut feed: Vec<(i64, u8, Feed<'_>)> = Vec::new();
            if let Some(events) = &events {
                for event in events {
                    if event.kind.to_ascii_lowercase().contains("comment") {
                        continue;
                    }
                    feed.push((
                        event
                            .created_at
                            .map(|date| date.timestamp())
                            .unwrap_or(i64::MAX),
                        0,
                        Feed::Event(event),
                    ));
                }
            }
            if let Some(comments) = &comments {
                for comment in comments {
                    feed.push((
                        comment
                            .created_at
                            .map(|date| date.timestamp())
                            .unwrap_or(i64::MAX),
                        1,
                        Feed::Comment(comment),
                    ));
                }
            }
            feed.sort_by_key(|(ts, order, _)| (*ts, *order));
            for (_, _, item) in feed {
                match item {
                    Feed::Event(event) => {
                        issue_timeline_row(app, ui, p, &pull.account_id, forge, event)
                    }
                    Feed::Comment(comment) => issue_comment_card(
                        app,
                        ui,
                        p,
                        forge,
                        &pull.account_id,
                        &pull.repo_full_name,
                        pull.number,
                        &pull.author,
                        own_username_for(app, &pull.account_id).as_deref(),
                        comment,
                        delete_busy,
                        supports_reactions,
                    ),
                }
            }
            if comments.is_none() {
                if comments_loading {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(
                            RichText::new(tr("Loading comments..."))
                                .small()
                                .color(p.muted),
                        );
                    });
                } else if let Some(error) = comments_error {
                    status_line(ui, p, &tr_fmt!("Could not load comments: {}", error), true);
                    if ui.add(subtle_button(p, tr("Retry"))).clicked() {
                        app.retry_comments(&pull.account_id, &pull.repo_full_name, pull.number);
                    }
                }
            }
            if events.is_none() {
                if timeline_loading {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(
                            RichText::new(tr("Loading activity..."))
                                .small()
                                .color(p.muted),
                        );
                    });
                } else if let Some(error) = timeline_error {
                    ui.label(
                        RichText::new(tr_fmt!("Activity timeline unavailable: {}", error))
                            .small()
                            .color(p.muted),
                    );
                }
            }
            ui.add_space(8.0);
            comment_composer_card(
                app,
                ui,
                p,
                &pull.account_id,
                &pull.repo_full_name,
                pull.number,
            );
            app.ensure_timeline(&pull.account_id, &pull.repo_full_name, pull.number);
            review_section(
                app,
                ui,
                p,
                &pull.account_id,
                &pull.repo_full_name,
                pull.number,
            );
            let _ = permissions;
            let _ = is_author;
        }
        PullDetailTab::Files => {
            app.ensure_pull_files(&pull.account_id, &pull.repo_full_name, pull.number);
            app.ensure_review_threads(&pull.account_id, &pull.repo_full_name, pull.number);
            review_threads_section(
                app,
                ui,
                p,
                &pull.account_id,
                &pull.repo_full_name,
                pull.number,
                &pull.author,
            );
            pull_files_section(
                app,
                ui,
                p,
                &pull.account_id,
                &pull.repo_full_name,
                pull.number,
            );
        }
        PullDetailTab::Commits => {
            app.ensure_pull_commits(&pull.account_id, &pull.repo_full_name, pull.number);
            pull_commits_section(
                app,
                ui,
                p,
                &pull.account_id,
                &pull.repo_full_name,
                pull.number,
            );
        }
    }
}

fn own_username_for(app: &JigitApp, account_id: &str) -> Option<String> {
    app.all_accounts()
        .into_iter()
        .find(|account| account.id == account_id)
        .map(|account| account.username)
}

#[allow(clippy::too_many_arguments)]
fn pull_sidebar(
    app: &mut JigitApp,
    ui: &mut egui::Ui,
    p: &Palette,
    pull: &PullRequest,
    key: &str,
    permissions: crate::model::RepoPermissions,
    is_author: bool,
) {
    let account_id = pull.account_id.as_ref();
    let repo = pull.repo_full_name.as_ref();
    card(ui, p, |ui| {
        ui.set_min_width(ui.available_width());

        // Reviewers
        let reviewers_supported = app.is_demo(account_id)
            || app
                .registry
                .get(&app.forge_for(account_id))
                .is_some_and(|adapter| adapter.supports_reviewers());
        if reviewers_supported {
            app.ensure_pull_reviewers(account_id, repo, pull.number);
            let reviewers_loading = app
                .repository_view
                .pull_reviewers_loading
                .iter()
                .any(|entry| entry == key);
            let reviewers_error = app.repository_view.pull_reviewers_errors.get(key).cloned();
            let reviewers = app
                .repository_view
                .pull_reviewers
                .get(key)
                .cloned()
                .unwrap_or_default();
            let reviewers_busy = app.repository_view.pull_reviewers_busy;
            let can_assign = permissions.triage || permissions.push;
            ui.label(
                RichText::new(tr("Reviewers"))
                    .small()
                    .strong()
                    .color(p.muted),
            );
            if reviewers_loading {
                ui.spinner();
            } else if let Some(error) = &reviewers_error {
                ui.label(
                    RichText::new(tr_fmt!("Could not load reviewers: {}", error))
                        .small()
                        .color(p.danger),
                );
            } else {
                if reviewers.is_empty() {
                    ui.label(RichText::new(tr("None")).small().color(p.muted));
                }
                for reviewer in &reviewers {
                    ui.horizontal(|ui| {
                        user_label(ui, p, reviewer);
                        if can_assign
                            && ui
                                .add_enabled_ui(!reviewers_busy, |ui| {
                                    icons::icon_button_colored(
                                        ui,
                                        p,
                                        icons::Icon::Close,
                                        &tr_fmt!("Remove reviewer {}", reviewer),
                                        p.danger,
                                    )
                                })
                                .inner
                                .clicked()
                        {
                            app.update_pull_reviewers(
                                account_id,
                                repo,
                                pull.number,
                                Vec::new(),
                                vec![reviewer.clone()],
                            );
                        }
                    });
                }
                if can_assign {
                    ui.horizontal(|ui| {
                        let label =
                            ui.label(RichText::new(tr("Add reviewer")).small().color(p.muted));
                        ui.add(
                            egui::TextEdit::singleline(&mut app.repository_view.reviewer_draft)
                                .hint_text(tr("username"))
                                .desired_width(120.0),
                        )
                        .labelled_by(label.id);
                        let can_add = !reviewers_busy
                            && !app.repository_view.reviewer_draft.trim().is_empty();
                        if ui
                            .add_enabled(can_add, subtle_button(p, tr("Request")))
                            .clicked()
                        {
                            let name = app
                                .repository_view
                                .reviewer_draft
                                .trim()
                                .trim_start_matches('@')
                                .to_owned();
                            if !name.is_empty() {
                                app.update_pull_reviewers(
                                    account_id,
                                    repo,
                                    pull.number,
                                    vec![name],
                                    Vec::new(),
                                );
                            }
                        }
                    });
                }
                if reviewers_busy {
                    ui.spinner();
                }
            }
            ui.add_space(8.0);
            ui.separator();
            ui.add_space(8.0);
        }

        // Labels
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr("Labels")).small().strong().color(p.muted));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if permissions.triage
                    && icons::icon_toggle(
                        ui,
                        p,
                        icons::Icon::Edit,
                        app.repository_view.editing_labels,
                        tr("Edit labels"),
                    )
                    .clicked()
                {
                    app.toggle_label_editor(account_id, repo, &pull.labels);
                }
            });
        });
        if pull.labels.is_empty() {
            ui.label(RichText::new(tr("None")).small().color(p.muted));
        } else {
            ui.horizontal_wrapped(|ui| {
                for label in &pull.labels {
                    badge(ui, p, label, p.brand_soft, p.brand_strong);
                }
            });
        }
        if permissions.triage && app.repository_view.editing_labels {
            label_editor(app, ui, p, account_id, repo, pull.number, true);
        }
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(8.0);

        // Assignees
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(tr("Assignees"))
                    .small()
                    .strong()
                    .color(p.muted),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if permissions.triage
                    && icons::icon_toggle(
                        ui,
                        p,
                        icons::Icon::Edit,
                        app.repository_view.editing_assignees,
                        tr("Edit assignees"),
                    )
                    .clicked()
                {
                    app.toggle_assignee_editor(account_id, repo, &pull.assignees);
                }
            });
        });
        if pull.assignees.is_empty() {
            ui.label(RichText::new(tr("None")).small().color(p.muted));
        } else {
            ui.horizontal_wrapped(|ui| {
                for login in &pull.assignees {
                    user_label(ui, p, login);
                }
            });
        }
        if permissions.triage && app.repository_view.editing_assignees {
            assignee_editor(app, ui, p, account_id, repo, pull.number, true);
        }
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(8.0);

        // Milestone
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(tr("Milestone"))
                    .small()
                    .strong()
                    .color(p.muted),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if permissions.triage
                    && icons::icon_toggle(
                        ui,
                        p,
                        icons::Icon::Edit,
                        app.repository_view.editing_milestone,
                        tr("Edit milestone"),
                    )
                    .clicked()
                {
                    app.toggle_milestone_editor(account_id, repo, pull.milestone.as_ref());
                }
            });
        });
        if let Some(milestone) = &pull.milestone {
            badge(ui, p, &milestone.title, p.brand_soft, p.brand_strong);
        } else {
            ui.label(RichText::new(tr("No milestone")).small().color(p.muted));
        }
        if permissions.triage && app.repository_view.editing_milestone {
            milestone_editor(app, ui, p, account_id, repo, pull.number, true);
        }
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(8.0);

        // Checks & jobs
        app.ensure_pull_checks(account_id, repo, pull.number);
        app.ensure_pull_jobs(account_id, repo, pull.number);
        app.auto_refresh_pull_checks(account_id, repo, pull.number);
        pull_checks_section(app, ui, p, account_id, repo, pull.number);
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(8.0);

        // Notifications
        ui.label(
            RichText::new(tr("Notifications"))
                .small()
                .strong()
                .color(p.muted),
        );
        let subscription = app.repository_view.subscription.get(key).copied().flatten();
        if let Some(subscribed) = subscription {
            let label = if subscribed {
                tr("Subscribed")
            } else {
                tr("Subscribe")
            };
            if icons::labeled_button(
                ui,
                p,
                icons::Icon::Bell,
                label,
                tr("Toggle notifications for this conversation"),
            )
            .clicked()
            {
                app.toggle_subscription(account_id, repo, pull.number, !subscribed);
            }
        } else if app
            .repository_view
            .subscription_loading
            .iter()
            .any(|id| id == key)
        {
            ui.spinner();
        }
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(8.0);

        // Reference
        ui.label(
            RichText::new(tr("Reference"))
                .small()
                .strong()
                .color(p.muted),
        );
        let reference = tr_fmt!("{}#{}", repo, pull.number);
        ui.horizontal(|ui| {
            ui.label(RichText::new(&reference).monospace().small().color(p.text));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icons::icon_button(ui, p, icons::Icon::Link, tr("Copy reference")).clicked() {
                    ui.ctx().copy_text(reference.clone());
                    app.set_status(tr_fmt!("Copied {}", reference), false);
                }
                if icons::icon_button(ui, p, icons::Icon::External, tr("Open on forge")).clicked() {
                    let _ = open::that(&pull.html_url);
                }
            });
        });

        // Actions
        let can_act = permissions.triage || is_author;
        if can_act {
            ui.add_space(8.0);
            ui.separator();
            ui.add_space(8.0);
            ui.label(RichText::new(tr("Actions")).small().strong().color(p.muted));
            action_buttons(
                app,
                ui,
                p,
                account_id,
                repo,
                pull.number,
                pull.state,
                true,
                &pull.author,
                &pull.title,
                pull.body.as_deref(),
                &pull.labels,
                &pull.assignees,
                pull.milestone.as_ref(),
            );
        }
        if matches!(pull.state, ItemState::Open | ItemState::Draft) {
            let draft_supported = app.is_demo(account_id)
                || app
                    .registry
                    .get(&app.forge_for(account_id))
                    .is_some_and(|adapter| adapter.supports_draft_toggle());
            if draft_supported && (permissions.push || is_author) {
                ui.add_space(6.0);
                let is_draft = pull.state == ItemState::Draft;
                let label = if is_draft {
                    tr("Mark ready for review")
                } else {
                    tr("Convert to draft")
                };
                if ui
                    .add_enabled(!app.repository_view.action_busy, subtle_button(p, label))
                    .on_hover_text(tr("Toggle the draft state of this pull request"))
                    .clicked()
                {
                    app.set_pull_draft(account_id, repo, pull.number, !is_draft);
                }
            }
            if permissions.push {
                ui.add_space(6.0);
                if app.repository_view.merge_open {
                    ui.label(
                        RichText::new(tr("Merge method"))
                            .small()
                            .strong()
                            .color(p.muted),
                    );
                    ui.horizontal_wrapped(|ui| {
                        for method in [MergeMethod::Merge, MergeMethod::Squash, MergeMethod::Rebase]
                        {
                            let selected = app.repository_view.merge_method == method;
                            if ui
                                .add(
                                    subtle_button(
                                        p,
                                        RichText::new(method.label()).color(if selected {
                                            p.on_brand
                                        } else {
                                            p.text
                                        }),
                                    )
                                    .fill(if selected {
                                        p.brand
                                    } else {
                                        p.panel
                                    }),
                                )
                                .clicked()
                                && !selected
                            {
                                app.repository_view.merge_method = method;
                            }
                        }
                    });
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(
                                !app.repository_view.action_busy,
                                primary_button(p, tr("Confirm merge")),
                            )
                            .clicked()
                        {
                            app.submit_merge(account_id, repo, pull.number);
                        }
                        if ui.add(subtle_button(p, tr("Cancel"))).clicked() {
                            app.repository_view.merge_open = false;
                        }
                    });
                } else if ui
                    .add_enabled(
                        !app.repository_view.action_busy,
                        subtle_button(p, tr("Merge pull request...")),
                    )
                    .clicked()
                {
                    app.repository_view.merge_open = true;
                }
            }
        }
    });
}

fn pull_checks_section(
    app: &mut JigitApp,
    ui: &mut egui::Ui,
    p: &Palette,
    account_id: &str,
    repo: &str,
    number: u64,
) {
    let key = comments_key(account_id, repo, number);
    let checks_loading = app
        .repository_view
        .pull_checks_loading
        .iter()
        .any(|id| id == &key);
    let jobs_loading = app
        .repository_view
        .pull_jobs_loading
        .iter()
        .any(|id| id == &key);
    let checks = app.repository_view.pull_checks.get(&key).cloned();
    let jobs = app.repository_view.pull_jobs.get(&key).cloned();
    if checks.is_none() && jobs.is_none() {
        if checks_loading || jobs_loading {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(
                    RichText::new(tr("Loading checks..."))
                        .small()
                        .color(p.muted),
                );
            });
        } else if let Some(error) = app
            .repository_view
            .pull_checks_errors
            .get(&key)
            .or_else(|| app.repository_view.pull_jobs_errors.get(&key))
            .cloned()
        {
            ui.add_space(6.0);
            ui.label(
                RichText::new(tr_fmt!("Checks unavailable: {}", error))
                    .small()
                    .color(p.muted),
            );
        }
        return;
    }
    let checks = checks.unwrap_or_default();
    let jobs = jobs.unwrap_or_default();
    if checks.iter().any(|check| check.state == "pending")
        || jobs.iter().any(|job| job.state == "pending")
    {
        ui.ctx().request_repaint_after(Duration::from_secs(5));
    }
    let passed = checks
        .iter()
        .filter(|check| check.state == "success")
        .count();
    ui.add_space(8.0);
    ui.separator();
    ui.add_space(6.0);
    if !checks.is_empty() {
        ui.label(
            RichText::new(tr_fmt!("Checks · {}/{} passing", passed, checks.len()))
                .small()
                .strong()
                .color(p.muted),
        );
        for check in &checks {
            let (bg, fg) = match check.state.as_str() {
                "success" => (p.success_soft, p.success),
                "failure" => (p.danger_soft, p.danger),
                "pending" => (p.gold_soft, p.warning),
                "cancelled" => (p.canvas, p.muted),
                _ => (p.brand_soft, p.brand_strong),
            };
            ui.horizontal_wrapped(|ui| {
                badge(ui, p, &check.state, bg, fg);
                check_name_link(ui, p, &check.name, check.url.as_deref());
                if !check.description.is_empty() {
                    ui.label(RichText::new(&check.description).small().color(p.muted));
                }
            });
        }
    }
    if !jobs.is_empty() {
        if !checks.is_empty() {
            ui.add_space(6.0);
        }
        ui.label(
            RichText::new(tr_fmt!("Jobs ({})", jobs.len()))
                .small()
                .strong()
                .color(p.muted),
        );
        for job in &jobs {
            let (bg, fg) = match job.state.as_str() {
                "success" => (p.success_soft, p.success),
                "failure" => (p.danger_soft, p.danger),
                "pending" => (p.gold_soft, p.warning),
                "cancelled" => (p.canvas, p.muted),
                _ => (p.brand_soft, p.brand_strong),
            };
            ui.horizontal_wrapped(|ui| {
                badge(ui, p, &job.state, bg, fg);
                check_name_link(ui, p, &job.name, job.url.as_deref());
                if !job.description.is_empty() {
                    ui.label(RichText::new(&job.description).small().color(p.muted));
                }
            });
        }
    }
    ui.add_space(6.0);
    let busy = app.repository_view.ci_action_busy || checks_loading || jobs_loading;
    let can_push = app.repo_permissions(account_id, repo).push;
    ui.horizontal(|ui| {
        if ui
            .add_enabled_ui(!busy, |ui| {
                icons::icon_button(ui, p, icons::Icon::Refresh, tr("Refresh checks"))
            })
            .inner
            .on_hover_text(tr("Reload checks and jobs for this pull request"))
            .clicked()
        {
            app.refresh_pull_checks(account_id, repo, number);
        }
        let logs_shown = app.repository_view.check_logs.contains_key(&key);
        if icons::icon_toggle(
            ui,
            p,
            icons::Icon::Info,
            logs_shown,
            if logs_shown {
                tr("Hide check logs")
            } else {
                tr("Show check logs")
            },
        )
        .on_hover_text(tr("Load output for the pull request checks"))
        .clicked()
        {
            if logs_shown {
                app.repository_view.check_logs.remove(&key);
            } else {
                app.load_check_logs(account_id, repo, number);
            }
        }
        if can_push {
            if ui
                .add_enabled_ui(!busy, |ui| {
                    icons::icon_button(ui, p, icons::Icon::Play, tr("Rerun failed checks"))
                })
                .inner
                .on_hover_text(tr("Re-run failed workflow jobs or pipeline jobs"))
                .clicked()
            {
                app.rerun_checks(account_id, repo, number);
            }
            if ui
                .add_enabled_ui(!busy, |ui| {
                    icons::icon_button(ui, p, icons::Icon::Stop, tr("Cancel running checks"))
                })
                .inner
                .on_hover_text(tr("Cancel in-progress workflow runs or pipelines"))
                .clicked()
            {
                app.cancel_checks(account_id, repo, number);
            }
        }
    });
    if app
        .repository_view
        .check_logs_loading
        .iter()
        .any(|id| id == &key)
    {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(
                RichText::new(tr("Loading check logs..."))
                    .small()
                    .color(p.muted),
            );
        });
    } else if let Some(logs) = app.repository_view.check_logs.get(&key).cloned() {
        ui.add_space(4.0);
        egui::Frame::default()
            .fill(p.field_bg)
            .stroke(egui::Stroke::new(1.0, p.border))
            .corner_radius(8.0)
            .inner_margin(egui::Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.set_max_width(ui.available_width());
                egui::ScrollArea::both()
                    .id_salt(("check_logs", key.as_str()))
                    .max_height(240.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.add(
                            egui::Label::new(RichText::new(logs).monospace().small().color(p.text))
                                .selectable(true),
                        );
                    });
            });
    } else if let Some(error) = app.repository_view.check_logs_errors.get(&key).cloned() {
        ui.label(
            RichText::new(tr_fmt!("Could not load check logs: {}", error))
                .small()
                .color(p.muted),
        );
    }
}

fn comment_reaction_key(key: &str, comment_id: &str) -> String {
    format!("{key}|{comment_id}")
}

fn apply_local_reaction_toggle(reactions: &mut Vec<Reaction>, content: &str, active: bool) {
    if let Some(reaction) = reactions.iter_mut().find(|item| item.content == content) {
        if reaction.reacted != active {
            reaction.reacted = active;
            reaction.count = if active {
                reaction.count.saturating_add(1)
            } else {
                reaction.count.saturating_sub(1)
            };
        }
    } else if active {
        reactions.push(Reaction {
            content: content.to_owned(),
            count: 1,
            reacted: true,
        });
    }
}

const REACTION_CONTENTS: [&str; 8] = [
    "+1", "-1", "laugh", "hooray", "confused", "heart", "rocket", "eyes",
];

fn reaction_label(content: &str) -> &'static str {
    match content {
        "+1" => "+1",
        "-1" => "-1",
        "laugh" => tr("laugh"),
        "hooray" => tr("hooray"),
        "confused" => tr("confused"),
        "heart" => tr("heart"),
        "rocket" => tr("rocket"),
        "eyes" => tr("eyes"),
        _ => tr("other"),
    }
}

fn reactions_section(
    app: &mut JigitApp,
    ui: &mut egui::Ui,
    p: &Palette,
    account_id: &str,
    repo: &str,
    number: u64,
    show_subscription: bool,
) {
    let key = comments_key(account_id, repo, number);
    let reactions = app.repository_view.reactions.get(&key).cloned();
    let subscription = app
        .repository_view
        .subscription
        .get(&key)
        .copied()
        .flatten();
    let subscription = if show_subscription {
        subscription
    } else {
        None
    };
    if reactions.is_none() && subscription.is_none() {
        return;
    }
    let busy = app.repository_view.reaction_busy;
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        if let Some(reactions) = reactions {
            for reaction in reactions.iter().filter(|reaction| reaction.count > 0) {
                let label = format!("{} {}", reaction_label(&reaction.content), reaction.count);
                let mut button = subtle_button(
                    p,
                    RichText::new(label).color(if reaction.reacted {
                        p.brand_strong
                    } else {
                        p.text
                    }),
                );
                if reaction.reacted {
                    button = button.fill(p.brand_soft);
                }
                if ui
                    .add_enabled(!busy, button)
                    .on_hover_text(tr_fmt!("React with {}", reaction.content))
                    .clicked()
                {
                    app.toggle_reaction(
                        account_id,
                        repo,
                        number,
                        &reaction.content,
                        !reaction.reacted,
                    );
                }
            }
            icons::menu_button(ui, p, icons::Icon::Smile, tr("Add reaction"), |ui| {
                ui.horizontal_wrapped(|ui| {
                    for content in REACTION_CONTENTS {
                        let existing = reactions
                            .iter()
                            .find(|reaction| reaction.content == content);
                        let count = existing.map(|reaction| reaction.count).unwrap_or(0);
                        let reacted = existing.is_some_and(|reaction| reaction.reacted);
                        let label_text = reaction_label(content);
                        let label = if count > 0 {
                            format!("{label_text} {count}")
                        } else {
                            label_text.to_owned()
                        };
                        let mut button = subtle_button(
                            p,
                            RichText::new(label).color(if reacted {
                                p.brand_strong
                            } else {
                                p.text
                            }),
                        );
                        if reacted {
                            button = button.fill(p.brand_soft);
                        }
                        if ui
                            .add_enabled(!busy, button)
                            .on_hover_text(tr_fmt!("React with {}", content))
                            .clicked()
                        {
                            app.toggle_reaction(account_id, repo, number, content, !reacted);
                            ui.close();
                        }
                    }
                });
            });
        }
        if let Some(subscribed) = subscription {
            let tooltip = if subscribed {
                tr("Subscribed — click to unsubscribe")
            } else {
                tr("Subscribe to notifications")
            };
            if icons::icon_toggle(ui, p, icons::Icon::Bell, subscribed, tooltip).clicked() {
                app.toggle_subscription(account_id, repo, number, !subscribed);
            }
        }
    });
}

fn review_threads_section(
    app: &mut JigitApp,
    ui: &mut egui::Ui,
    p: &Palette,
    account_id: &str,
    repo: &str,
    number: u64,
    pull_author: &str,
) {
    let key = comments_key(account_id, repo, number);
    if app
        .repository_view
        .review_threads_loading
        .iter()
        .any(|id| id == &key)
    {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(
                RichText::new(tr("Loading review threads..."))
                    .small()
                    .color(p.muted),
            );
        });
        ui.add_space(6.0);
        return;
    }
    if let Some(error) = app.repository_view.review_threads_errors.get(&key).cloned() {
        ui.label(
            RichText::new(tr_fmt!("Review threads unavailable: {}", error))
                .small()
                .color(p.muted),
        );
        ui.add_space(6.0);
        return;
    }
    let Some(threads) = app.repository_view.review_threads.get(&key).cloned() else {
        return;
    };
    if threads.is_empty() {
        return;
    }
    let unresolved = threads
        .iter()
        .filter(|thread| thread.resolved == Some(false))
        .count();
    ui.label(
        RichText::new(tr_fmt!(
            "Review threads · {} unresolved of {}",
            unresolved,
            threads.len()
        ))
        .small()
        .strong()
        .color(p.muted),
    );
    ui.add_space(4.0);
    let busy = app.repository_view.review_thread_busy || app.repository_view.thread_action_busy;
    let account_username = app
        .all_accounts()
        .into_iter()
        .find(|account| account.id == account_id)
        .map(|account| account.username)
        .unwrap_or_default();
    let permissions = app.repo_permissions(account_id, repo);
    let can_resolve = permissions.push
        || account_username.eq_ignore_ascii_case(pull_author)
        || permissions.triage;
    for thread in &threads {
        let resolved = thread.resolved == Some(true);
        card(ui, p, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                if resolved {
                    badge(ui, p, tr("resolved"), p.success_soft, p.success);
                } else {
                    badge(ui, p, tr("unresolved"), p.gold_soft, p.warning);
                }
                if !thread.path.is_empty() {
                    let location = match thread.line {
                        Some(line) => tr_fmt!("{}:{line}", thread.path),
                        None => thread.path.clone(),
                    };
                    ui.label(RichText::new(location).monospace().small().color(p.muted));
                }
                if thread.resolvable && can_resolve {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let label = if resolved {
                            tr("Unresolve")
                        } else {
                            tr("Resolve")
                        };
                        if ui.add_enabled(!busy, subtle_button(p, label)).clicked() {
                            app.toggle_review_thread(
                                account_id, repo, number, &thread.id, !resolved,
                            );
                        }
                    });
                }
            });
            for comment in &thread.comments {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if !comment.author.is_empty()
                        && clickable_name(ui, p, &tr_fmt!("@{}", comment.author), false)
                            .on_hover_text(tr_fmt!("View {}'s profile", comment.author))
                            .clicked()
                    {
                        app.open_owner_profile(account_id, &comment.author);
                    }
                    if let Some(date) = comment.created_at {
                        ui.label(
                            RichText::new(super::relative_time(date))
                                .small()
                                .color(p.muted),
                        );
                    }
                    let editing_this = app
                        .repository_view
                        .thread_comment_edit
                        .as_ref()
                        .is_some_and(|(id, _)| id == &comment.id);
                    if !comment.id.is_empty()
                        && comment.author.eq_ignore_ascii_case(&account_username)
                        && !editing_this
                        && ui
                            .add_enabled(!busy, subtle_button(p, tr("Edit comment")))
                            .clicked()
                    {
                        app.repository_view.thread_comment_edit =
                            Some((comment.id.clone(), comment.body.clone()));
                    }
                });
                let editing_this = app
                    .repository_view
                    .thread_comment_edit
                    .as_ref()
                    .is_some_and(|(id, _)| id == &comment.id);
                if editing_this {
                    let mut form = app
                        .repository_view
                        .thread_comment_edit
                        .clone()
                        .unwrap_or_default();
                    let mut save = false;
                    let mut cancel = false;
                    ui.horizontal_wrapped(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut form.1)
                                .desired_width(420.0)
                                .hint_text(tr("Comment text")),
                        );
                        if ui
                            .add_enabled(!busy, subtle_button(p, tr("Save comment")))
                            .clicked()
                        {
                            save = true;
                        }
                        if ui.add(subtle_button(p, tr("Cancel"))).clicked() {
                            cancel = true;
                        }
                    });
                    if cancel {
                        app.repository_view.thread_comment_edit = None;
                    } else if save {
                        app.repository_view.thread_comment_edit = Some(form);
                        app.submit_thread_comment_edit(account_id, repo, number);
                    } else {
                        app.repository_view.thread_comment_edit = Some(form);
                    }
                } else {
                    super::markdown::render_markdown(app, ui, p, &comment.body);
                }
            }
            let replying = app
                .repository_view
                .thread_reply_form
                .as_ref()
                .is_some_and(|(id, _)| id == &thread.id);
            if replying {
                let mut form = app
                    .repository_view
                    .thread_reply_form
                    .clone()
                    .unwrap_or_default();
                let mut send = false;
                let mut cancel = false;
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut form.1)
                            .desired_width(420.0)
                            .hint_text(tr("Write a reply...")),
                    );
                    if ui
                        .add_enabled(!busy, subtle_button(p, tr("Send reply")))
                        .clicked()
                    {
                        send = true;
                    }
                    if ui.add(subtle_button(p, tr("Cancel"))).clicked() {
                        cancel = true;
                    }
                });
                if cancel {
                    app.repository_view.thread_reply_form = None;
                } else if send {
                    app.repository_view.thread_reply_form = Some(form);
                    app.submit_thread_reply(account_id, repo, number);
                } else {
                    app.repository_view.thread_reply_form = Some(form);
                }
            } else if can_resolve
                && ui
                    .add_enabled(!busy, subtle_button(p, tr("Reply")))
                    .on_hover_text(tr("Reply to this review thread"))
                    .clicked()
            {
                app.repository_view.thread_reply_form = Some((thread.id.clone(), String::new()));
            }
        });
        ui.add_space(6.0);
    }
}

fn pull_files_section(
    app: &mut JigitApp,
    ui: &mut egui::Ui,
    p: &Palette,
    account_id: &str,
    repo: &str,
    number: u64,
) {
    let key = comments_key(account_id, repo, number);
    let retry = if let Some(error) = app.repository_view.pull_files_errors.get(&key).cloned() {
        status_line(
            ui,
            p,
            &tr_fmt!("Could not load changed files: {}", error),
            true,
        );
        ui.add_space(6.0);
        ui.add(subtle_button(p, tr("Retry"))).clicked()
    } else {
        false
    };
    if retry {
        app.repository_view.pull_files_errors.remove(&key);
        return;
    }
    if app
        .repository_view
        .pull_files_loading
        .iter()
        .any(|id| id == &key)
    {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(
                RichText::new(tr("Loading changed files..."))
                    .small()
                    .color(p.muted),
            );
        });
        return;
    }
    let Some(files) = app.repository_view.pull_files.get(&key).cloned() else {
        return;
    };
    if files.is_empty() {
        ui.label(
            RichText::new(tr("No changed files are available for this pull request."))
                .small()
                .color(p.muted),
        );
        return;
    }
    let total_additions: u32 = files.iter().map(|file| file.additions).sum();
    let total_deletions: u32 = files.iter().map(|file| file.deletions).sum();
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(tr_fmt!(
                "{} changed {} · +{} -{}",
                files.len(),
                if files.len() == 1 { "file" } else { "files" },
                total_additions,
                total_deletions
            ))
            .small()
            .strong()
            .color(p.muted),
        );
        let label = if app.config.ui.side_by_side_diff {
            tr("Unified diff")
        } else {
            tr("Side-by-side diff")
        };
        if ui
            .add(subtle_button(p, label))
            .on_hover_text(tr("Toggle diff layout"))
            .clicked()
        {
            app.config.ui.side_by_side_diff = !app.config.ui.side_by_side_diff;
            app.persist_ui_prefs();
        }
    });
    ui.add_space(6.0);
    let pending_total = app.repository_view.review_comments.len();
    if pending_total > 0 {
        card(ui, p, |ui| {
            ui.horizontal(|ui| {
                let label = if pending_total == 1 {
                    "1 inline comment pending in the review composer.".to_owned()
                } else {
                    tr_fmt!(
                        "{} inline comments pending in the review composer.",
                        pending_total
                    )
                };
                ui.label(RichText::new(label).small().color(p.text));
                if ui.add(subtle_button(p, tr("Review & submit"))).clicked() {
                    app.repository_view.pull_detail_tab = PullDetailTab::Overview;
                    app.repository_view.review_open = true;
                }
            });
        });
        ui.add_space(6.0);
    }
    let side_by_side = app.config.ui.side_by_side_diff;
    for (index, file) in files.iter().enumerate() {
        if index > 0 {
            ui.add_space(10.0);
            ui.separator();
            ui.add_space(8.0);
        }
        ui.horizontal(|ui| {
            diff_status_badge(ui, p, &file.status);
            ui.label(RichText::new(&file.path).monospace().strong().color(p.text));
            if let Some(previous) = &file.previous_path {
                ui.label(
                    RichText::new(tr_fmt!("from {}", previous))
                        .small()
                        .color(p.muted),
                );
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(tr_fmt!("-{}", file.deletions))
                        .small()
                        .color(p.danger),
                );
                ui.label(
                    RichText::new(tr_fmt!("+{}", file.additions))
                        .small()
                        .color(p.success),
                );
            });
        });
        if let Some(patch) = &file.patch {
            diff_view(ui, p, patch, index, side_by_side);
        } else {
            ui.label(
                RichText::new(tr("Diff preview is not available for this file."))
                    .small()
                    .color(p.muted),
            );
        }
        let pending: Vec<(usize, ReviewCommentInput)> = app
            .repository_view
            .review_comments
            .iter()
            .cloned()
            .enumerate()
            .filter(|(_, comment)| comment.path == file.path)
            .collect();
        if !pending.is_empty() {
            ui.add_space(4.0);
            for (comment_index, comment) in pending.into_iter().rev() {
                ui.horizontal_wrapped(|ui| {
                    badge(
                        ui,
                        p,
                        &tr_fmt!("line {}", comment.line),
                        p.brand_soft,
                        p.brand_strong,
                    );
                    ui.label(RichText::new(&comment.body).small().color(p.text));
                    if ui.add(subtle_button(p, tr("Remove"))).clicked() {
                        app.repository_view.review_comments.remove(comment_index);
                    }
                });
            }
        }
        let editing_this = app
            .repository_view
            .inline_review_form
            .as_ref()
            .is_some_and(|form| form.path == file.path);
        if editing_this {
            let mut form = app
                .repository_view
                .inline_review_form
                .clone()
                .unwrap_or_default();
            let mut submit = false;
            let mut cancel = false;
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                let label = ui.label(RichText::new(tr("Line")).small().strong().color(p.muted));
                ui.add(
                    egui::TextEdit::singleline(&mut form.line)
                        .desired_width(56.0)
                        .hint_text(tr("42")),
                )
                .labelled_by(label.id);
                let label = ui.label(RichText::new(tr("Comment")).small().strong().color(p.muted));
                ui.add(
                    egui::TextEdit::singleline(&mut form.body)
                        .hint_text(tr("Leave a review comment for this line"))
                        .desired_width(360.0),
                )
                .labelled_by(label.id);
                if ui.add(subtle_button(p, tr("Add to review"))).clicked() {
                    submit = true;
                }
                if ui.add(subtle_button(p, tr("Cancel"))).clicked() {
                    cancel = true;
                }
            });
            if cancel {
                app.repository_view.inline_review_form = None;
            } else if submit {
                let line = form
                    .line
                    .trim()
                    .parse::<u64>()
                    .ok()
                    .filter(|line| *line > 0);
                let body = form.body.trim().to_owned();
                if let Some(line) = line
                    && !body.is_empty()
                {
                    app.repository_view
                        .review_comments
                        .push(ReviewCommentInput {
                            path: file.path.clone(),
                            line,
                            body,
                        });
                    app.repository_view.review_open = true;
                    app.repository_view.inline_review_form = None;
                    app.set_status(
                        "Inline comment added. Submit it from the review composer.",
                        false,
                    );
                } else {
                    app.set_status(tr("Enter a line number and comment text."), true);
                    app.repository_view.inline_review_form = Some(form);
                }
            } else {
                app.repository_view.inline_review_form = Some(form);
            }
        } else if ui
            .add(subtle_button(p, tr("Comment on line...")))
            .on_hover_text(tr("Add an inline review comment to this file"))
            .clicked()
        {
            app.repository_view.inline_review_form = Some(InlineReviewForm {
                path: file.path.clone(),
                line: "1".into(),
                body: String::new(),
            });
        }
    }
}

fn pull_commits_section(
    app: &mut JigitApp,
    ui: &mut egui::Ui,
    p: &Palette,
    account_id: &str,
    repo: &str,
    number: u64,
) {
    let key = comments_key(account_id, repo, number);
    if let Some(error) = app.repository_view.pull_commits_errors.get(&key).cloned() {
        status_line(
            ui,
            p,
            &tr_fmt!("Could not load pull request commits: {}", error),
            true,
        );
        ui.add_space(6.0);
        if ui.add(subtle_button(p, tr("Retry"))).clicked() {
            app.repository_view.pull_commits_errors.remove(&key);
        }
        return;
    }
    if app
        .repository_view
        .pull_commits_loading
        .iter()
        .any(|id| id == &key)
    {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(
                RichText::new(tr("Loading commits..."))
                    .small()
                    .color(p.muted),
            );
        });
        return;
    }
    let Some(commits) = app.repository_view.pull_commits.get(&key).cloned() else {
        return;
    };
    if commits.is_empty() {
        ui.label(
            RichText::new(tr("No commits are available for this pull request."))
                .small()
                .color(p.muted),
        );
        return;
    }
    let forge = app.forge_for(account_id);
    for (index, commit) in commits.iter().enumerate() {
        if index > 0 {
            ui.separator();
        }
        ui.horizontal(|ui| {
            commit_avatar(
                app,
                ui,
                p,
                &forge,
                &commit.author,
                commit.avatar_url.as_deref(),
                24.0,
            );
            commit_checks_dot(app, ui, p, &commit.sha);
            let short: String = commit.sha.chars().take(7).collect();
            if clickable_name(ui, p, &short, true)
                .on_hover_text(tr("Open commit details"))
                .clicked()
            {
                app.open_commit_detail(commit.sha.clone());
            }
            if clickable_name(ui, p, &commit.message, false)
                .on_hover_text(tr("Open commit details"))
                .clicked()
            {
                app.open_commit_detail(commit.sha.clone());
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(date) = commit.date {
                    ui.label(
                        RichText::new(super::relative_time(date))
                            .small()
                            .color(p.muted),
                    );
                }
                ui.label(RichText::new(&commit.author).small().color(p.muted));
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::mention_token;

    #[test]
    fn mention_token_finds_partial_username_at_cursor() {
        assert_eq!(mention_token("Hello @ali", 10), Some((6, 10, "ali".into())));
        assert_eq!(
            mention_token("Hello @ali, how are you", 10),
            Some((6, 10, "ali".into()))
        );
        assert_eq!(mention_token("mail me at a@b.com", 18), None);
        assert_eq!(mention_token("(@bo", 4), Some((1, 4, "bo".into())));
        assert_eq!(mention_token("no mentions", 11), None);
    }
}
