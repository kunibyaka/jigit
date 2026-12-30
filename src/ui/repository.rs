//! Repository detail: browse issues and pull requests with an inline preview.

use super::JigitApp;
use super::widgets::{badge, card, forge_dot, link_button, state_badge, status_line};
use crate::demo;
use crate::model::{
    Comment, ForgeKind, Issue, ItemState, ItemUpdate, Label, MergeMethod, Milestone, PullRequest,
    RepoFile, RepoOverview, Review, ReviewCommentInput, ReviewEvent,
};
use crate::theme::{Palette, primary_button, subtle_button};
use crate::worker::{Command, comments_key, repo_items_key};
use chrono::Utc;
use egui::RichText;
use std::collections::HashMap;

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
            Self::Issues => format!("{key}:issues"),
            Self::PullRequests => format!("{key}:pulls"),
        }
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

#[derive(Default)]
pub struct RepoBrowserState {
    pub repo_key: Option<String>,
    pub branch: String,
    pub path: String,
    pub loading: bool,
    pub overview: Option<RepoOverview>,
    pub error: Option<String>,
    pub file_path: Option<String>,
    pub file: Option<RepoFile>,
    pub file_loading: bool,
    pub file_error: Option<String>,
}

#[derive(Default)]
pub struct RepositoryState {
    pub selection: Option<RepositorySelection>,
    pub page_tab: RepoPageTab,
    pub browser: RepoBrowserState,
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
        self.comment_draft.clear();
        self.comment_pending = false;
        self.labels_busy = false;
        self.meta_busy = false;
        self.review_busy = false;
        self.reset_item_forms();
        self.browser = RepoBrowserState::default();
        self.selected_item = None;
    }

    fn evict_repo(&mut self, key: &str) {
        self.issues.remove(key);
        self.pulls.remove(key);
        self.labels.remove(key);
        self.assignees.remove(key);
        self.milestones.remove(key);
        let item_prefix = format!("{key}#");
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
        let slot_prefix = format!("{key}:");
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
    }

    pub fn reset_item_forms(&mut self) {
        self.editing = false;
        self.edit_title.clear();
        self.edit_body.clear();
        self.comment_draft.clear();
        self.editing_labels = false;
        self.label_draft.clear();
        self.editing_assignees = false;
        self.assignee_draft.clear();
        self.editing_milestone = false;
        self.milestone_draft = None;
        self.merge_open = false;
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
        self.repository_view.selected_item = item_id;
        self.repository_view.reset_item_forms();
        if !same_repo {
            self.repository_view.browser = RepoBrowserState::default();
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
        self.repository_view.browser.error = None;
        self.repository_view.browser.loading = false;
        self.clear_repo_file();
    }

    fn clear_repo_file(&mut self) {
        self.repository_view.browser.file_path = None;
        self.repository_view.browser.file = None;
        self.repository_view.browser.file_loading = false;
        self.repository_view.browser.file_error = None;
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
        self.repository_view.browser.file_path = Some(path);
        self.repository_view.browser.file = None;
        self.repository_view.browser.file_loading = false;
        self.repository_view.browser.file_error = None;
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
            self.repository_view.browser.error = None;
            self.repository_view.browser.loading = false;
            self.repository_view.browser.file_path = None;
            self.repository_view.browser.file = None;
            self.repository_view.browser.file_loading = false;
            self.repository_view.browser.file_error = None;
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
            self.repository_view.browser.overview = Some(demo::repo_overview(
                &account,
                &selection.full_name,
                &branch,
                &path,
            ));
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
                browser.overview = Some(overview);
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
            }
        }
    }

    fn ensure_comments(&mut self, account_id: &str, repo: &str, number: u64) {
        let key = comments_key(account_id, repo, number);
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
            self.set_status("Demo: labels updated locally (no network request).", false);
            return;
        }
        let Some(account) = self.all_accounts().into_iter().find(|a| a.id == account_id) else {
            self.set_status("Account not found.", true);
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
        self.set_status("Saving labels...", false);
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
                self.set_status("Labels updated.", false);
            }
            Err(err) => self.set_status(format!("Failed to update labels: {err}"), true),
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
            self.set_status("Account not found.", true);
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
        self.set_status("Saving assignees...", false);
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
            self.set_status("Account not found.", true);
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
        self.set_status("Saving milestone...", false);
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
                self.set_status("Assignees updated.", false);
            }
            Err(err) => self.set_status(format!("Failed to update assignees: {err}"), true),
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
                self.set_status("Milestone updated.", false);
            }
            Err(err) => self.set_status(format!("Failed to update milestone: {err}"), true),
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
            self.set_status("Enter the path of the changed file.", true);
            return;
        }
        let Some(line) = line else {
            self.set_status("Enter a line number greater than zero.", true);
            return;
        };
        if body.is_empty() {
            self.set_status("Write the inline comment first.", true);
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
            self.set_status("Add a summary or at least one inline comment.", true);
            return;
        }
        let key = comments_key(account_id, repo, number);
        if self.is_demo(account_id) {
            let mut combined = body;
            for comment in &comments {
                if !combined.is_empty() {
                    combined.push_str("\n\n");
                }
                combined.push_str(&format!(
                    "{}:{} — {}",
                    comment.path, comment.line, comment.body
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
                id: format!(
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
            self.set_status("Demo: review submitted locally.", false);
            return;
        }
        let Some(account) = self.all_accounts().into_iter().find(|a| a.id == account_id) else {
            self.set_status("Account not found.", true);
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
        self.set_status("Submitting review...", false);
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
                self.set_status(format!("Review submitted on #{number}."), false);
            }
            Err(err) => self.set_status(format!("Failed to submit review: {err}"), true),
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
            self.set_status("Account not found.", true);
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
        self.set_status("Merging pull request...", false);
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
                self.set_status("Pull request merged.", false);
            }
            Err(err) => self.set_status(format!("Failed to merge pull request: {err}"), true),
        }
    }

    fn set_item_state(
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
            self.set_status("Demo: updated locally (no network request).", false);
            return;
        }
        let Some(account) = self.all_accounts().into_iter().find(|a| a.id == account_id) else {
            self.set_status("Account not found.", true);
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
        self.set_status("Updating item...", false);
    }

    fn submit_edit(&mut self, account_id: &str, repo: &str, number: u64, is_pull: bool) {
        let title = self.repository_view.edit_title.trim().to_owned();
        if title.is_empty() {
            self.set_status("Title cannot be empty.", true);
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
            self.set_status("Demo: updated locally (no network request).", false);
            return;
        }
        let Some(account) = self.all_accounts().into_iter().find(|a| a.id == account_id) else {
            self.set_status("Account not found.", true);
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
        self.set_status("Saving changes...", false);
    }

    fn submit_comment(&mut self, account_id: &str, repo: &str, number: u64) {
        let body = self.repository_view.comment_draft.trim().to_owned();
        if body.is_empty() {
            return;
        }
        let key = comments_key(account_id, repo, number);
        let Some(account) = self.all_accounts().into_iter().find(|a| a.id == account_id) else {
            self.set_status("Account not found.", true);
            return;
        };
        if self.is_demo(&account.id) {
            let comment = Comment {
                id: format!(
                    "demo-comment:{}",
                    Utc::now().timestamp_nanos_opt().unwrap_or_default()
                ),
                author: account.username.clone(),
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
            self.set_status("Demo: comment added locally.", false);
            return;
        }
        self.repository_view.comment_pending = true;
        self.worker.send(Command::CreateComment {
            account,
            repo: repo.to_owned(),
            number,
            body,
        });
        self.set_status("Posting comment...", false);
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
                    .entry(key)
                    .or_default()
                    .push(comment);
                self.repository_view.comment_draft.clear();
                self.set_status("Comment posted.", false);
            }
            Err(err) => self.set_status(format!("Failed to post comment: {err}"), true),
        }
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
                self.set_status("Issue updated.", false);
            }
            Err(err) => self.set_status(format!("Failed to update issue: {err}"), true),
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
                self.set_status("Pull request updated.", false);
            }
            Err(err) => self.set_status(format!("Failed to update pull request: {err}"), true),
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

        let issues_missing = !self.repository_view.issues.contains_key(&key)
            && !self.repository_view.loading.contains(&issues_slot)
            && !self.repository_view.errors.contains_key(&issues_slot);
        if issues_missing {
            self.repository_view.loading.push(issues_slot);
            self.worker.send(Command::LoadIssues {
                account: account.clone(),
                repo: selection.full_name.clone(),
            });
        }

        let pulls_missing = !self.repository_view.pulls.contains_key(&key)
            && !self.repository_view.loading.contains(&pulls_slot)
            && !self.repository_view.errors.contains_key(&pulls_slot);
        if pulls_missing {
            self.repository_view.loading.push(pulls_slot);
            self.worker.send(Command::LoadPullRequests {
                account,
                repo: selection.full_name,
            });
        }
    }
}

pub fn show(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette) {
    let Some(selection) = app.repository_view.selection.clone() else {
        card(ui, p, |ui| {
            ui.label(RichText::new("No repository selected.").color(p.muted));
        });
        ui.add_space(8.0);
        if ui.add(subtle_button(p, "Back to repositories")).clicked() {
            app.set_view(super::View::Repositories);
        }
        return;
    };
    let key = repo_items_key(&selection.account_id, &selection.full_name);
    let repo = app.find_repo(&selection.account_id, &selection.full_name);
    app.ensure_repo_items(false);
    if matches!(
        app.repository_view.page_tab,
        RepoPageTab::Code | RepoPageTab::Releases | RepoPageTab::Activity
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

    // Repository header.
    ui.horizontal(|ui| {
        if ui.add(subtle_button(p, "Back")).clicked() {
            app.set_view(super::View::Repositories);
        }
        ui.add_space(4.0);
        let forge = app.forge_for(&selection.account_id);
        forge_dot(ui, p, &forge);
        ui.label(
            RichText::new(&selection.full_name)
                .heading()
                .color(p.text),
        );
        if let Some(repo) = &repo {
            if repo.private {
                badge(ui, p, "private", p.canvas, p.muted);
            }
            if repo.fork {
                badge(ui, p, "fork", p.canvas, p.muted);
            }
        }
        if let Some(upstream) = &upstream {
            let target = upstream.full_name.clone();
            if ui
                .add(subtle_button(p, format!("Upstream: {}", upstream.full_name)))
                .on_hover_text("Open the upstream repository inside Jigit")
                .clicked()
            {
                app.open_repository(&selection.account_id, &target);
            }
        }
        let tracked = app.is_tracked(&selection.account_id, &selection.full_name);
        let track_label = if tracked { "Tracked" } else { "Track" };
        if ui
            .add(subtle_button(p, track_label))
            .on_hover_text(
                "Track this repository to show its issues and pull requests in the Issues and Pull requests tabs",
            )
            .clicked()
        {
            app.toggle_tracked(&selection.account_id, &selection.full_name);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if let Some(repo) = &repo {
                link_button(ui, p, "Open on forge", &repo.html_url);
            }
            if let Some(upstream) = &upstream {
                link_button(ui, p, "Open upstream", &upstream.html_url);
            }
        });
    });
    if let Some(description) = repo.as_ref().and_then(|r| r.description.as_deref()) {
        ui.label(RichText::new(description).color(p.muted));
    }
    if let Some(repo) = &repo {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(format!("Default branch: {}", repo.default_branch))
                    .small()
                    .color(p.muted),
            );
            ui.label(RichText::new("·").small().color(p.muted));
            ui.label(
                RichText::new(format!("{} stars", repo.stars))
                    .small()
                    .color(p.muted),
            );
            ui.label(RichText::new("·").small().color(p.muted));
            ui.label(
                RichText::new(format!("{} forks", repo.forks))
                    .small()
                    .color(p.muted),
            );
            if let Some(language) = &repo.language {
                ui.label(RichText::new("·").small().color(p.muted));
                ui.label(RichText::new(language).small().color(p.muted));
            }
        });
    }
    ui.add_space(8.0);

    // Codeberg-style repository tabs.
    let issue_count = app.repository_view.issues.get(&key).map(Vec::len);
    let pull_count = app.repository_view.pulls.get(&key).map(Vec::len);
    let release_count = app
        .repository_view
        .browser
        .overview
        .as_ref()
        .filter(|_| app.repository_view.browser.repo_key.as_deref() == Some(key.as_str()))
        .map(|overview| overview.releases.len());
    let tabs = [
        (RepoPageTab::Code, "Code".to_owned()),
        (
            RepoPageTab::Issues,
            match issue_count {
                Some(count) => format!("Issues ({count})"),
                None => match repo.as_ref() {
                    Some(repo) => format!("Issues ({})", repo.open_issues),
                    None => "Issues".to_owned(),
                },
            },
        ),
        (
            RepoPageTab::PullRequests,
            match pull_count {
                Some(count) => format!("Pull requests ({count})"),
                None => "Pull requests".to_owned(),
            },
        ),
        (
            RepoPageTab::Releases,
            match release_count {
                Some(count) => format!("Releases ({count})"),
                None => "Releases".to_owned(),
            },
        ),
        (RepoPageTab::Activity, "Activity".to_owned()),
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
    let slot = format!("{key}:issues");
    if let Some(error) = app.repository_view.errors.get(&slot).cloned() {
        status_line(ui, p, &format!("Could not load issues: {error}"), true);
        ui.add_space(8.0);
        if ui.add(subtle_button(p, "Retry")).clicked() {
            app.retry_repository_load();
        }
        return;
    }
    match app.repository_view.issues.get(key).cloned() {
        Some(issues) => show_issues(app, ui, p, &issues),
        None => loading_state(ui, p, &app.repository_view.loading, &slot, "issues"),
    }
}

fn pulls_panel(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette, key: &str) {
    let slot = format!("{key}:pulls");
    if let Some(error) = app.repository_view.errors.get(&slot).cloned() {
        status_line(
            ui,
            p,
            &format!("Could not load pull requests: {error}"),
            true,
        );
        ui.add_space(8.0);
        if ui.add(subtle_button(p, "Retry")).clicked() {
            app.retry_repository_load();
        }
        return;
    }
    match app.repository_view.pulls.get(key).cloned() {
        Some(pulls) => show_pulls(app, ui, p, &pulls),
        None => loading_state(ui, p, &app.repository_view.loading, &slot, "pull requests"),
    }
}

fn browser_overview(
    app: &mut JigitApp,
    ui: &mut egui::Ui,
    p: &Palette,
    key: &str,
) -> Option<RepoOverview> {
    if let Some(error) = app.repository_view.browser.error.clone() {
        status_line(ui, p, &format!("Could not load repository: {error}"), true);
        ui.add_space(8.0);
        if ui.add(subtle_button(p, "Retry")).clicked() {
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
                    ui.label(RichText::new("Loading repository...").color(p.muted));
                });
            });
            None
        }
    }
}

fn format_size(size: u64) -> String {
    if size >= 1024 * 1024 {
        format!("{:.1} MB", size as f64 / (1024.0 * 1024.0))
    } else if size >= 1024 {
        format!("{:.1} KB", size as f64 / 1024.0)
    } else {
        format!("{size} B")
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
            Some(format!(
                "https://raw.githubusercontent.com/{owner}/{repo}/{branch}"
            ))
        } else {
            Some(format!(
                "https://{}/{owner}/{repo}/raw/{branch}",
                account.host
            ))
        }
    } else {
        Some(format!(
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
    ui.horizontal(|ui| {
        if ui.add(subtle_button(p, "Back to files")).clicked() {
            app.close_repo_file();
        }
        ui.label(RichText::new(file_path).strong().color(p.text));
    });
    ui.add_space(8.0);

    if let Some(error) = app.repository_view.browser.file_error.clone() {
        status_line(ui, p, &format!("Could not load file: {error}"), true);
        ui.add_space(8.0);
        if ui.add(subtle_button(p, "Retry")).clicked() {
            app.retry_repo_file();
        }
        return;
    }

    let Some(file) = app.repository_view.browser.file.clone() else {
        card(ui, p, |ui| {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new("Loading file...").color(p.muted));
            });
        });
        return;
    };

    ui.horizontal(|ui| {
        if let Some(size) = file.size {
            ui.label(RichText::new(format_size(size)).small().color(p.muted));
        }
        if let Some(content) = &file.content
            && ui
                .add(subtle_button(p, "Copy"))
                .on_hover_text("Copy file contents")
                .clicked()
        {
            ui.ctx().copy_text(content.clone());
            app.set_status("File contents copied.", false);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if let Some(url) = &file.html_url {
                link_button(ui, p, "Open on forge", url);
            }
        });
    });
    ui.add_space(6.0);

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
            ui.label(RichText::new("This file is empty.").color(p.muted));
            return;
        }
        const MAX_PREVIEW_LINES: usize = 1500;
        let lines: Vec<&str> = content.lines().collect();
        let shown = lines.len().min(MAX_PREVIEW_LINES);
        egui::ScrollArea::both()
            .id_salt("repo_file_viewer")
            .max_height(620.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                for (index, line) in lines.iter().take(shown).enumerate() {
                    ui.horizontal(|ui| {
                        ui.allocate_ui_with_layout(
                            egui::vec2(44.0, 17.0),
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
                        let text = if line.is_empty() { " " } else { *line };
                        ui.add(
                            egui::Label::new(RichText::new(text).monospace().color(p.text))
                                .selectable(true)
                                .wrap_mode(egui::TextWrapMode::Extend),
                        );
                    });
                }
            });
        if lines.len() > shown {
            ui.add_space(4.0);
            ui.label(
                RichText::new(format!(
                    "Showing the first {shown} of {} lines. Open on forge to see the whole file.",
                    lines.len()
                ))
                .small()
                .color(p.muted),
            );
        }
    });
}

fn code_tab(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette, key: &str) {
    let Some(overview) = browser_overview(app, ui, p, key) else {
        return;
    };
    let forge = app
        .repository_view
        .selection
        .as_ref()
        .map(|selection| app.forge_for(&selection.account_id))
        .unwrap_or_else(|| ForgeKind::GITHUB.into());
    let raw_base = raw_base_for(app, &overview.branch);
    let current_branch = overview.branch.clone();
    ui.horizontal(|ui| {
        let mut selected = current_branch.clone();
        egui::ComboBox::new(
            "repo_branch",
            RichText::new("Branch").small().strong().color(p.muted),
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
            if ui.add(subtle_button(p, "Root")).clicked() {
                app.open_repo_path(String::new());
            }
            let mut accumulated = String::new();
            for (index, segment) in overview.path.split('/').enumerate() {
                if !accumulated.is_empty() {
                    accumulated.push('/');
                }
                accumulated.push_str(segment);
                ui.label(RichText::new("/").color(p.muted));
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
                    ui.label(RichText::new(&commit.author).strong().color(p.text));
                    let short: String = commit.sha.chars().take(7).collect();
                    badge(ui, p, &short, p.canvas, p.muted);
                    ui.label(RichText::new(&commit.message).color(p.text));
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

    card(ui, p, |ui| {
        if overview.entries.is_empty() {
            ui.label(
                RichText::new("No files in this directory on the selected branch.").color(p.muted),
            );
        }
        let row_width = ui.available_width();
        let name_width = (row_width * 0.22).clamp(120.0, 260.0);
        let commit_width = (row_width - name_width - 360.0).clamp(80.0, 420.0);
        if !overview.entries.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(34.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(name_width, 18.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.set_min_width(name_width);
                        ui.label(RichText::new("Name").small().strong().color(p.muted));
                    },
                );
                ui.add_space(24.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(commit_width, 18.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.set_min_width(commit_width);
                        ui.label(RichText::new("Last commit").small().strong().color(p.muted));
                    },
                );
            });
            ui.separator();
        }
        for (index, entry) in overview.entries.iter().enumerate() {
            if index > 0 {
                ui.separator();
            }
            ui.horizontal(|ui| {
                if entry.is_dir {
                    badge(ui, p, "dir", p.brand_soft, p.brand_strong);
                } else {
                    badge(ui, p, "file", p.canvas, p.muted);
                }
                let name_clicked = ui
                    .allocate_ui_with_layout(
                        egui::vec2(name_width, 24.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.set_min_width(name_width);
                            ui.add(
                                egui::Button::new(
                                    RichText::new(&entry.name).strong().color(p.text),
                                )
                                .frame(false)
                                .truncate(),
                            )
                            .on_hover_text(if entry.is_dir {
                                format!("Open directory {}", entry.path)
                            } else {
                                format!("Read {} in Jigit", entry.path)
                            })
                            .clicked()
                        },
                    )
                    .inner;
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
                    let tooltip = format!(
                        "{}\n{} · {}{}",
                        commit.message,
                        commit.author,
                        short,
                        commit
                            .date
                            .map(|date| format!(" · {}", date.format("%Y-%m-%d %H:%M UTC")))
                            .unwrap_or_default()
                    );
                    let clicked = ui
                        .allocate_ui_with_layout(
                            egui::vec2(commit_width, 22.0),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.set_min_width(commit_width);
                                ui.add(
                                    egui::Button::new(
                                        RichText::new(&commit.message).small().color(p.muted),
                                    )
                                    .frame(false)
                                    .truncate(),
                                )
                                .on_hover_text(tooltip)
                                .clicked()
                            },
                        )
                        .inner;
                    if clicked && let Some(url) = &commit.html_url {
                        let _ = open::that(url);
                    }
                } else {
                    ui.add_space(22.0);
                    ui.allocate_ui_with_layout(
                        egui::vec2(commit_width, 22.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.set_min_width(commit_width);
                            ui.label(RichText::new("—").small().color(p.muted));
                        },
                    );
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if entry.is_dir {
                        if let Some(url) = &entry.html_url {
                            if ui
                                .add_sized([68.0, 26.0], subtle_button(p, "Open"))
                                .on_hover_text(url)
                                .clicked()
                            {
                                let _ = open::that(url);
                            }
                        } else {
                            ui.add_space(68.0);
                        }
                    } else if ui
                        .add_sized([68.0, 26.0], subtle_button(p, "View"))
                        .on_hover_text("Read this file in Jigit")
                        .clicked()
                    {
                        app.open_repo_file(entry.path.clone());
                    }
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
                        link_button(ui, p, "Open on forge", url);
                    }
                });
            });
            ui.separator();
            ui.add_space(6.0);
            super::markdown::render_markdown_with_base(
                app,
                ui,
                p,
                &readme.content,
                raw_base.as_deref(),
            );
        });
    } else if overview.path.is_empty() {
        card(ui, p, |ui| {
            ui.label(RichText::new("No README found on this branch.").color(p.muted));
        });
    }
}

fn releases_tab(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette, key: &str) {
    let Some(overview) = browser_overview(app, ui, p, key) else {
        return;
    };
    if overview.releases.is_empty() {
        card(ui, p, |ui| {
            ui.label(RichText::new("No releases published yet.").color(p.muted));
        });
        return;
    }
    card(ui, p, |ui| {
        for (index, release) in overview.releases.iter().enumerate() {
            if index > 0 {
                ui.separator();
            }
            ui.horizontal(|ui| {
                badge(ui, p, &release.tag, p.brand_soft, p.brand_strong);
                ui.label(RichText::new(&release.name).strong().color(p.text));
                if release.prerelease {
                    badge(ui, p, "pre-release", p.gold_soft, p.warning);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(date) = release.published_at {
                        ui.label(
                            RichText::new(super::relative_time(date))
                                .small()
                                .color(p.muted),
                        );
                    }
                    if let Some(url) = &release.html_url {
                        link_button(ui, p, "Open", url);
                    }
                });
            });
            if let Some(body) = release
                .body
                .as_deref()
                .map(str::trim)
                .filter(|body| !body.is_empty())
            {
                ui.label(RichText::new(body).small().color(p.muted));
            }
        }
    });
}

fn activity_tab(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette, key: &str) {
    let Some(overview) = browser_overview(app, ui, p, key) else {
        return;
    };
    let forge = app
        .repository_view
        .selection
        .as_ref()
        .map(|selection| app.forge_for(&selection.account_id))
        .unwrap_or_else(|| ForgeKind::GITHUB.into());
    if overview.commits.is_empty() {
        card(ui, p, |ui| {
            ui.label(RichText::new("No commits found on this branch.").color(p.muted));
        });
        return;
    }
    card(ui, p, |ui| {
        for (index, commit) in overview.commits.iter().enumerate() {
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
                ui.add_space(2.0);
                let short: String = commit.sha.chars().take(7).collect();
                badge(ui, p, &short, p.canvas, p.muted);
                ui.label(RichText::new(&commit.message).strong().color(p.text));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(date) = commit.date {
                        ui.label(
                            RichText::new(super::relative_time(date))
                                .small()
                                .color(p.muted),
                        );
                    }
                    if let Some(url) = &commit.html_url {
                        link_button(ui, p, "Open", url);
                    }
                });
            });
            ui.horizontal(|ui| {
                ui.add_space(26.0);
                ui.label(RichText::new(&commit.author).small().color(p.muted));
            });
        }
    });
}

fn loading_state(ui: &mut egui::Ui, p: &Palette, loading: &[String], slot: &str, noun: &str) {
    card(ui, p, |ui| {
        if loading.iter().any(|entry| entry == slot) {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(format!("Loading {noun}...")).color(p.muted));
            });
        } else {
            ui.label(RichText::new(format!("No {noun} loaded yet.")).color(p.muted));
        }
    });
}

fn pick_selected<'a, T>(
    app: &mut JigitApp,
    items: &'a [T],
    id_of: impl Fn(&T) -> &str,
) -> Option<&'a T> {
    if let Some(selected) = app
        .repository_view
        .selected_item
        .as_deref()
        .and_then(|id| items.iter().find(|item| id_of(item) == id))
    {
        return Some(selected);
    }
    let first = items.first()?;
    app.repository_view.selected_item = Some(id_of(first).to_owned());
    Some(first)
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
    title: &str,
    body: Option<&str>,
    labels: &[String],
    assignees: &[String],
    milestone: Option<&Milestone>,
) {
    ui.horizontal(|ui| {
        match state {
            ItemState::Closed => {
                if ui
                    .add_enabled(!app.repository_view.action_busy, subtle_button(p, "Reopen"))
                    .clicked()
                {
                    app.set_item_state(account_id, repo, number, is_pull, ItemState::Open);
                }
            }
            ItemState::Merged => {}
            _ => {
                if ui
                    .add_enabled(!app.repository_view.action_busy, subtle_button(p, "Close"))
                    .clicked()
                {
                    app.set_item_state(account_id, repo, number, is_pull, ItemState::Closed);
                }
            }
        }
        let edit_label = if app.repository_view.editing {
            "Cancel edit"
        } else {
            "Edit"
        };
        if ui.add(subtle_button(p, edit_label)).clicked() {
            if app.repository_view.editing {
                app.repository_view.editing = false;
            } else {
                app.repository_view.editing = true;
                app.repository_view.edit_title = title.to_owned();
                app.repository_view.edit_body = body.unwrap_or_default().to_owned();
            }
        }
        let labels_label = if app.repository_view.editing_labels {
            "Close labels"
        } else {
            "Labels"
        };
        if ui.add(subtle_button(p, labels_label)).clicked() {
            app.toggle_label_editor(account_id, repo, labels);
        }
        let assignees_label = if app.repository_view.editing_assignees {
            "Close assignees"
        } else {
            "Assignees"
        };
        if ui.add(subtle_button(p, assignees_label)).clicked() {
            app.toggle_assignee_editor(account_id, repo, assignees);
        }
        let milestone_label = if app.repository_view.editing_milestone {
            "Close milestone"
        } else {
            "Milestone"
        };
        if ui.add(subtle_button(p, milestone_label)).clicked() {
            app.toggle_milestone_editor(account_id, repo, milestone);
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
        RichText::new("Repository labels")
            .small()
            .strong()
            .color(p.muted),
    );
    match app.repository_view.labels.get(&key).cloned() {
        Some(labels) => {
            if labels.is_empty() {
                ui.label(
                    RichText::new("This repository has no labels.")
                        .small()
                        .color(p.muted),
                );
            }
            ui.horizontal_wrapped(|ui| {
                for label in &labels {
                    let selected = app.repository_view.label_draft.contains(&label.name);
                    let text = if selected {
                        format!("x {}", label.name)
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
                        primary_button(p, "Save labels"),
                    )
                    .clicked()
                {
                    app.submit_labels(account_id, repo, number, is_pull);
                }
                if ui.add(subtle_button(p, "Cancel")).clicked() {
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
                    ui.label(RichText::new("Loading labels...").small().color(p.muted));
                });
            } else if let Some(error) = app.repository_view.label_errors.get(&key).cloned() {
                status_line(ui, p, &format!("Could not load labels: {error}"), true);
                if ui.add(subtle_button(p, "Retry")).clicked() {
                    app.retry_labels(account_id, repo);
                }
            } else {
                ui.label(
                    RichText::new("No labels loaded yet.")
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
    ui.label(RichText::new("Assignees").small().strong().color(p.muted));
    match app.repository_view.assignees.get(&key).cloned() {
        Some(candidates) => {
            if candidates.is_empty() {
                ui.label(
                    RichText::new("No assignable users returned by the forge.")
                        .small()
                        .color(p.muted),
                );
            }
            ui.horizontal_wrapped(|ui| {
                for login in &candidates {
                    let selected = app.repository_view.assignee_draft.contains(login);
                    let text = if selected {
                        format!("x @{login}")
                    } else {
                        format!("@{login}")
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
                        primary_button(p, "Save assignees"),
                    )
                    .clicked()
                {
                    app.submit_assignees(account_id, repo, number, is_pull);
                }
                if ui.add(subtle_button(p, "Cancel")).clicked() {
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
                    ui.label(RichText::new("Loading assignees...").small().color(p.muted));
                });
            } else if let Some(error) = app.repository_view.assignee_errors.get(&key).cloned() {
                status_line(ui, p, &format!("Could not load assignees: {error}"), true);
                if ui.add(subtle_button(p, "Retry")).clicked() {
                    app.retry_assignees(account_id, repo);
                }
            } else {
                ui.label(
                    RichText::new("No assignees loaded yet.")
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
    ui.label(RichText::new("Milestone").small().strong().color(p.muted));
    match app.repository_view.milestones.get(&key).cloned() {
        Some(milestones) => {
            if milestones.is_empty() {
                ui.label(
                    RichText::new("This repository has no open milestones.")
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
                        format!("x {}", milestone.title)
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
                        primary_button(p, "Save milestone"),
                    )
                    .clicked()
                {
                    app.submit_milestone(account_id, repo, number, is_pull);
                }
                if ui.add(subtle_button(p, "Cancel")).clicked() {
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
                        RichText::new("Loading milestones...")
                            .small()
                            .color(p.muted),
                    );
                });
            } else if let Some(error) = app.repository_view.milestone_errors.get(&key).cloned() {
                status_line(ui, p, &format!("Could not load milestones: {error}"), true);
                if ui.add(subtle_button(p, "Retry")).clicked() {
                    app.retry_milestones(account_id, repo);
                }
            } else {
                ui.label(
                    RichText::new("No milestones loaded yet.")
                        .small()
                        .color(p.muted),
                );
            }
        }
    }
}

fn user_label(ui: &mut egui::Ui, p: &Palette, username: &str) {
    ui.label(
        RichText::new(format!("@{username}"))
            .small()
            .color(p.brand_strong),
    );
}

fn item_meta_line(
    ui: &mut egui::Ui,
    p: &Palette,
    assignees: &[String],
    milestone: Option<&Milestone>,
) {
    if assignees.is_empty() && milestone.is_none() {
        return;
    }
    ui.horizontal(|ui| {
        if !assignees.is_empty() {
            ui.label(RichText::new("Assigned to").small().color(p.muted));
            for login in assignees {
                user_label(ui, p, login);
            }
        }
        if let Some(milestone) = milestone {
            badge(
                ui,
                p,
                &format!("Milestone: {}", milestone.title),
                p.brand_soft,
                p.brand_strong,
            );
        }
    });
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
    let title_label = ui.label(RichText::new("Title").small().strong().color(p.muted));
    ui.add(egui::TextEdit::singleline(
        &mut app.repository_view.edit_title,
    ))
    .labelled_by(title_label.id);
    ui.add_space(6.0);
    let body_label = ui.label(RichText::new("Description").small().strong().color(p.muted));
    ui.add(egui::TextEdit::multiline(&mut app.repository_view.edit_body).desired_rows(5))
        .labelled_by(body_label.id);
    ui.add_space(6.0);
    let can_save =
        !app.repository_view.edit_title.trim().is_empty() && !app.repository_view.action_busy;
    ui.horizontal(|ui| {
        if ui
            .add_enabled(can_save, primary_button(p, "Save changes"))
            .clicked()
        {
            app.submit_edit(account_id, repo, number, is_pull);
        }
        if ui.add(subtle_button(p, "Cancel")).clicked() {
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
            ui.label(RichText::new("No description provided.").color(p.muted));
        }
    }
}

fn comment_section(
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
    let heading = match app.repository_view.comments.get(&key).map(Vec::len) {
        Some(count) => format!("Comments ({count})"),
        None => "Comments".to_owned(),
    };
    ui.label(RichText::new(heading).strong().color(p.text));
    match app.repository_view.comments.get(&key).cloned() {
        Some(comments) => {
            if comments.is_empty() {
                ui.label(RichText::new("No comments yet.").small().color(p.muted));
            }
            for comment in &comments {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    user_label(ui, p, &comment.author);
                    if let Some(created) = comment.created_at {
                        ui.label(
                            RichText::new(super::relative_time(created))
                                .small()
                                .color(p.muted),
                        );
                    }
                });
                ui.label(RichText::new(&comment.body).color(p.text));
            }
        }
        None => {
            if app
                .repository_view
                .comment_loading
                .iter()
                .any(|entry| entry == &key)
            {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new("Loading comments...").small().color(p.muted));
                });
            } else if let Some(error) = app.repository_view.comment_errors.get(&key).cloned() {
                status_line(ui, p, &format!("Could not load comments: {error}"), true);
                if ui.add(subtle_button(p, "Retry")).clicked() {
                    app.retry_comments(account_id, repo, number);
                }
            }
        }
    }
    ui.add_space(8.0);
    let draft_label = ui.label(
        RichText::new("Add a comment")
            .small()
            .strong()
            .color(p.muted),
    );
    ui.add(
        egui::TextEdit::multiline(&mut app.repository_view.comment_draft)
            .desired_rows(3)
            .hint_text("Write a comment..."),
    )
    .labelled_by(draft_label.id);
    ui.add_space(4.0);
    let can_send = !app.repository_view.comment_draft.trim().is_empty()
        && !app.repository_view.comment_pending;
    if ui
        .add_enabled(can_send, subtle_button(p, "Comment"))
        .clicked()
    {
        app.submit_comment(account_id, repo, number);
    }
}

fn review_badge(ui: &mut egui::Ui, p: &Palette, state: &str) {
    let upper = state.to_ascii_uppercase();
    if upper.contains("APPROV") {
        badge(ui, p, "approved", p.success_soft, p.success);
    } else if upper.contains("CHANGE") {
        badge(ui, p, "changes requested", p.danger_soft, p.danger);
    } else if upper.contains("COMMENT") {
        badge(ui, p, "commented", p.canvas, p.muted);
    } else if upper.contains("DISMISS") {
        badge(ui, p, "dismissed", p.canvas, p.muted);
    } else if upper.contains("PENDING") {
        badge(ui, p, "pending", p.gold_soft, p.warning);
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
        Some(count) => format!("Reviews ({count})"),
        None => "Reviews".to_owned(),
    };
    ui.label(RichText::new(heading).strong().color(p.text));
    match app.repository_view.reviews.get(&key).cloned() {
        Some(reviews) => {
            if reviews.is_empty() {
                ui.label(RichText::new("No reviews yet.").small().color(p.muted));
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
                    ui.label(RichText::new("Loading reviews...").small().color(p.muted));
                });
            } else if let Some(error) = app.repository_view.review_errors.get(&key).cloned() {
                status_line(ui, p, &format!("Could not load reviews: {error}"), true);
                if ui.add(subtle_button(p, "Retry")).clicked() {
                    app.retry_reviews(account_id, repo, number);
                }
            }
        }
    }
    ui.add_space(8.0);
    if app.repository_view.review_open {
        ui.label(RichText::new("Verdict").small().strong().color(p.muted));
        ui.horizontal(|ui| {
            for event in [
                ReviewEvent::Comment,
                ReviewEvent::Approve,
                ReviewEvent::RequestChanges,
            ] {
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
        let summary_label = ui.label(RichText::new("Summary").small().strong().color(p.muted));
        ui.add(
            egui::TextEdit::multiline(&mut app.repository_view.review_body)
                .desired_rows(3)
                .hint_text("Leave a review summary..."),
        )
        .labelled_by(summary_label.id);
        ui.add_space(8.0);
        ui.label(
            RichText::new("Inline comments (optional)")
                .small()
                .strong()
                .color(p.muted),
        );
        if !app.repository_view.review_comments.is_empty() {
            let mut remove_index = None;
            for (index, comment) in app.repository_view.review_comments.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "{}:{} — {}",
                            comment.path, comment.line, comment.body
                        ))
                        .small()
                        .color(p.text),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .button(RichText::new("Remove").small().color(p.danger))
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
                let path_label = ui.label(RichText::new("File path").small().color(p.muted));
                ui.add(
                    egui::TextEdit::singleline(&mut app.repository_view.review_path)
                        .hint_text("src/main.rs")
                        .desired_width(190.0),
                )
                .labelled_by(path_label.id);
            });
            ui.add_space(6.0);
            ui.vertical(|ui| {
                let line_label = ui.label(RichText::new("Line").small().color(p.muted));
                ui.add(
                    egui::TextEdit::singleline(&mut app.repository_view.review_line)
                        .hint_text("42")
                        .desired_width(55.0),
                )
                .labelled_by(line_label.id);
            });
        });
        let comment_label = ui.label(RichText::new("Comment").small().color(p.muted));
        ui.add(
            egui::TextEdit::singleline(&mut app.repository_view.review_comment_body)
                .hint_text("Comment on this line..."),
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
            .add_enabled(can_add, subtle_button(p, "Add inline comment"))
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
                .add_enabled(can_submit, primary_button(p, "Submit review"))
                .clicked()
            {
                app.submit_review(account_id, repo, number);
            }
            if ui.add(subtle_button(p, "Cancel")).clicked() {
                app.repository_view.reset_review_composer();
            }
        });
    } else if ui.add(subtle_button(p, "Write a review...")).clicked() {
        app.repository_view.review_open = true;
    }
}

fn show_issues(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette, issues: &[Issue]) {
    if issues.is_empty() {
        card(ui, p, |ui| {
            ui.label(RichText::new("No issues in this repository yet.").color(p.muted));
        });
        return;
    }
    let selected_id = pick_selected(app, issues, |issue| issue.id.as_str()).map(|i| i.id.clone());
    let selected = selected_id
        .as_deref()
        .and_then(|id| issues.iter().find(|i| i.id == id))
        .cloned();
    if let Some(issue) = &selected {
        app.ensure_comments(&issue.account_id, &issue.repo_full_name, issue.number);
    }

    ui.columns(2, |columns| {
        card(&mut columns[0], p, |ui| {
            for (idx, issue) in issues.iter().enumerate() {
                if idx > 0 {
                    ui.separator();
                }
                let is_selected = selected_id.as_deref() == Some(issue.id.as_str());
                ui.horizontal(|ui| {
                    state_badge(ui, p, issue.state);
                    let label = RichText::new(format!("#{} {}", issue.number, issue.title))
                        .strong()
                        .color(if is_selected { p.brand_strong } else { p.text });
                    if ui.selectable_label(is_selected, label).clicked() && !is_selected {
                        app.repository_view.selected_item = Some(issue.id.clone());
                        app.repository_view.reset_item_forms();
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("@{}", issue.author))
                            .small()
                            .color(p.muted),
                    );
                    if let Some(created) = issue.created_at {
                        ui.label(
                            RichText::new(super::relative_time(created))
                                .small()
                                .color(p.muted),
                        );
                    }
                    if issue.comments > 0 {
                        ui.label(
                            RichText::new(format!("{} comments", issue.comments))
                                .small()
                                .color(p.muted),
                        );
                    }
                });
                if !issue.labels.is_empty() {
                    ui.horizontal(|ui| {
                        for label in &issue.labels {
                            badge(ui, p, label, p.canvas, p.muted);
                        }
                    });
                }
            }
        });

        if let Some(issue) = &selected {
            card(&mut columns[1], p, |ui| {
                ui.horizontal(|ui| {
                    state_badge(ui, p, issue.state);
                    ui.label(
                        RichText::new(format!("#{} {}", issue.number, issue.title))
                            .heading()
                            .color(p.text),
                    );
                });
                ui.horizontal(|ui| {
                    ui.label(RichText::new("opened by").small().color(p.muted));
                    user_label(ui, p, &issue.author);
                    if let Some(created) = issue.created_at {
                        ui.label(
                            RichText::new(super::relative_time(created))
                                .small()
                                .color(p.muted),
                        );
                    }
                });
                if !issue.labels.is_empty() {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        for label in &issue.labels {
                            badge(ui, p, label, p.canvas, p.muted);
                        }
                    });
                }
                item_meta_line(ui, p, &issue.assignees, issue.milestone.as_ref());
                ui.add_space(6.0);
                action_buttons(
                    app,
                    ui,
                    p,
                    &issue.account_id,
                    &issue.repo_full_name,
                    issue.number,
                    issue.state,
                    false,
                    &issue.title,
                    issue.body.as_deref(),
                    &issue.labels,
                    &issue.assignees,
                    issue.milestone.as_ref(),
                );
                if app.repository_view.editing_labels {
                    label_editor(
                        app,
                        ui,
                        p,
                        &issue.account_id,
                        &issue.repo_full_name,
                        issue.number,
                        false,
                    );
                }
                if app.repository_view.editing_assignees {
                    assignee_editor(
                        app,
                        ui,
                        p,
                        &issue.account_id,
                        &issue.repo_full_name,
                        issue.number,
                        false,
                    );
                }
                if app.repository_view.editing_milestone {
                    milestone_editor(
                        app,
                        ui,
                        p,
                        &issue.account_id,
                        &issue.repo_full_name,
                        issue.number,
                        false,
                    );
                }
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(8.0);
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
                comment_section(
                    app,
                    ui,
                    p,
                    &issue.account_id,
                    &issue.repo_full_name,
                    issue.number,
                );
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("{} comments", issue.comments))
                            .small()
                            .color(p.muted),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        link_button(ui, p, "Open on forge", &issue.html_url);
                    });
                });
            });
        }
    });
}

fn show_pulls(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette, pulls: &[PullRequest]) {
    if pulls.is_empty() {
        card(ui, p, |ui| {
            ui.label(RichText::new("No pull requests in this repository yet.").color(p.muted));
        });
        return;
    }
    let selected_id = pick_selected(app, pulls, |pull| pull.id.as_str()).map(|p| p.id.clone());
    let selected = selected_id
        .as_deref()
        .and_then(|id| pulls.iter().find(|p| p.id == id))
        .cloned();
    if let Some(pull) = &selected {
        app.ensure_comments(&pull.account_id, &pull.repo_full_name, pull.number);
        app.ensure_reviews(&pull.account_id, &pull.repo_full_name, pull.number);
    }

    ui.columns(2, |columns| {
        card(&mut columns[0], p, |ui| {
            for (idx, pull) in pulls.iter().enumerate() {
                if idx > 0 {
                    ui.separator();
                }
                let is_selected = selected_id.as_deref() == Some(pull.id.as_str());
                ui.horizontal(|ui| {
                    state_badge(ui, p, pull.state);
                    let label = RichText::new(format!("#{} {}", pull.number, pull.title))
                        .strong()
                        .color(if is_selected { p.brand_strong } else { p.text });
                    if ui.selectable_label(is_selected, label).clicked() && !is_selected {
                        app.repository_view.selected_item = Some(pull.id.clone());
                        app.repository_view.reset_item_forms();
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("@{}", pull.author))
                            .small()
                            .color(p.muted),
                    );
                    ui.label(
                        RichText::new(format!("{} -> {}", pull.head, pull.base))
                            .small()
                            .color(p.muted),
                    );
                    if let Some(created) = pull.created_at {
                        ui.label(
                            RichText::new(super::relative_time(created))
                                .small()
                                .color(p.muted),
                        );
                    }
                });
            }
        });

        if let Some(pull) = &selected {
            card(&mut columns[1], p, |ui| {
                ui.horizontal(|ui| {
                    state_badge(ui, p, pull.state);
                    ui.label(
                        RichText::new(format!("#{} {}", pull.number, pull.title))
                            .heading()
                            .color(p.text),
                    );
                });
                ui.horizontal(|ui| {
                    ui.label(RichText::new("opened by").small().color(p.muted));
                    user_label(ui, p, &pull.author);
                    if let Some(created) = pull.created_at {
                        ui.label(
                            RichText::new(super::relative_time(created))
                                .small()
                                .color(p.muted),
                        );
                    }
                });
                ui.horizontal(|ui| {
                    badge(
                        ui,
                        p,
                        &format!("{} -> {}", pull.head, pull.base),
                        p.brand_soft,
                        p.brand_strong,
                    );
                });
                if !pull.labels.is_empty() {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        for label in &pull.labels {
                            badge(ui, p, label, p.canvas, p.muted);
                        }
                    });
                }
                item_meta_line(ui, p, &pull.assignees, pull.milestone.as_ref());
                ui.add_space(6.0);
                action_buttons(
                    app,
                    ui,
                    p,
                    &pull.account_id,
                    &pull.repo_full_name,
                    pull.number,
                    pull.state,
                    true,
                    &pull.title,
                    pull.body.as_deref(),
                    &pull.labels,
                    &pull.assignees,
                    pull.milestone.as_ref(),
                );
                if app.repository_view.editing_labels {
                    label_editor(
                        app,
                        ui,
                        p,
                        &pull.account_id,
                        &pull.repo_full_name,
                        pull.number,
                        true,
                    );
                }
                if app.repository_view.editing_assignees {
                    assignee_editor(
                        app,
                        ui,
                        p,
                        &pull.account_id,
                        &pull.repo_full_name,
                        pull.number,
                        true,
                    );
                }
                if app.repository_view.editing_milestone {
                    milestone_editor(
                        app,
                        ui,
                        p,
                        &pull.account_id,
                        &pull.repo_full_name,
                        pull.number,
                        true,
                    );
                }
                if matches!(pull.state, ItemState::Open | ItemState::Draft) {
                    ui.add_space(8.0);
                    if app.repository_view.merge_open {
                        ui.label(
                            RichText::new("Merge method")
                                .small()
                                .strong()
                                .color(p.muted),
                        );
                        ui.horizontal(|ui| {
                            for method in
                                [MergeMethod::Merge, MergeMethod::Squash, MergeMethod::Rebase]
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
                                        .fill(if selected { p.brand } else { p.panel }),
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
                                    primary_button(p, "Confirm merge"),
                                )
                                .clicked()
                            {
                                app.submit_merge(
                                    &pull.account_id,
                                    &pull.repo_full_name,
                                    pull.number,
                                );
                            }
                            if ui.add(subtle_button(p, "Cancel")).clicked() {
                                app.repository_view.merge_open = false;
                            }
                        });
                    } else if ui
                        .add_enabled(
                            !app.repository_view.action_busy,
                            subtle_button(p, "Merge pull request..."),
                        )
                        .clicked()
                    {
                        app.repository_view.merge_open = true;
                    }
                }
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(8.0);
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
                comment_section(
                    app,
                    ui,
                    p,
                    &pull.account_id,
                    &pull.repo_full_name,
                    pull.number,
                );
                review_section(
                    app,
                    ui,
                    p,
                    &pull.account_id,
                    &pull.repo_full_name,
                    pull.number,
                );
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if pull.state == ItemState::Merged {
                        ui.label(RichText::new("Merged").small().color(p.muted));
                    } else if pull.state == ItemState::Draft {
                        ui.label(RichText::new("Draft").small().color(p.muted));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        link_button(ui, p, "Open on forge", &pull.html_url);
                    });
                });
            });
        }
    });
}
