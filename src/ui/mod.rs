//! Application shell, navigation, and state.

pub mod accounts;
pub mod avatars;
pub mod compose;
pub mod dashboard;
pub mod downloads;
pub mod help;
pub mod highlight;
pub mod icons;
pub mod items;
pub mod local_git;
pub mod markdown;
pub mod notifications;
pub mod owner;
pub mod palette;
pub mod repos;
pub mod repository;
pub mod search;
pub mod settings;
pub mod updates;
pub mod users;
pub mod widgets;

use crate::demo;
use crate::forge::ForgeRegistry;
use crate::i18n::tr;
use crate::model::{Account, ForgeCapabilities, ForgeKind, Notification, Repo, Workspace};
use crate::shortcuts::{self, ShortcutAction};
use crate::storage::{AppConfig, ComposeDraft, TrackedRepo};
use crate::theme::{self, Palette, ThemeMode};
use crate::tr_fmt;
use crate::worker::{Command, Event, Worker};
use chrono::{DateTime, Utc};
use eframe::egui::{self, RichText};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

pub fn tracked_repo_key(account_id: &str, full_name: &str) -> String {
    tr_fmt!("{}::{}", account_id, full_name)
}

/// Scale smooth touchpad scroll deltas by the user speed setting and apply
/// scroll acceleration to both touchpad Point and discrete wheel Line events
/// (egui also scales Line deltas by `InputOptions::line_scroll_speed`).
pub fn scale_wheel_scroll(events: &mut [egui::Event], point_factor: f32, line_accel: f32) {
    for event in events {
        if let egui::Event::MouseWheel { unit, delta, .. } = event {
            match unit {
                egui::MouseWheelUnit::Point => *delta *= point_factor,
                egui::MouseWheelUnit::Line => *delta *= line_accel,
                _ => {}
            }
        }
    }
}

#[derive(Clone, Debug)]
enum NotificationAction {
    Open {
        account_id: String,
        notification_id: String,
        url: String,
    },
    MarkRead {
        account_id: String,
        notification_id: String,
    },
}

/// Best-effort desktop notification using the system `notify-send` helper.
fn notify_desktop(body: &str) {
    let _ = std::process::Command::new("notify-send")
        .args(["Jigit", body])
        .spawn();
}

/// Desktop notification with Open / Mark read actions. The blocking wait runs
/// on a background thread and reports the chosen action over `tx`.
fn notify_desktop_action(
    body: String,
    url: String,
    account_id: String,
    notification_id: String,
    tx: Sender<NotificationAction>,
) {
    std::thread::spawn(move || {
        let open_label = tr("Open");
        let read_label = tr("Mark read");
        let output = std::process::Command::new("notify-send")
            .args([
                "--wait",
                "-a",
                "Jigit",
                "-A",
                &format!("open={open_label}"),
                "-A",
                &format!("read={read_label}"),
                "-A",
                &format!("default={open_label}"),
                "Jigit",
                &body,
            ])
            .output();
        let Ok(output) = output else {
            return;
        };
        let choice = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        match choice.as_str() {
            "read" => {
                let _ = tx.send(NotificationAction::MarkRead {
                    account_id,
                    notification_id,
                });
            }
            "open" | "default" => {
                let _ = tx.send(NotificationAction::Open {
                    account_id,
                    notification_id,
                    url,
                });
            }
            _ => {}
        }
    });
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Dashboard,
    Repositories,
    Repository,
    Issues,
    PullRequests,
    Notifications,
    LastUpdates,
    Downloads,
    Compose,
    Accounts,
    Settings,
    Owner,
    Search,
}

impl View {
    fn label(self) -> &'static str {
        match self {
            Self::Dashboard => tr("Dashboard"),
            Self::Repositories => tr("Repositories"),
            Self::Repository => tr("Repository"),
            Self::Issues => tr("Issues"),
            Self::PullRequests => tr("Pull requests"),
            Self::Notifications => tr("Notifications"),
            Self::LastUpdates => tr("Last updates"),
            Self::Downloads => tr("Downloads"),
            Self::Compose => tr("Create"),
            Self::Accounts => tr("Accounts"),
            Self::Settings => tr("Settings"),
            Self::Owner => tr("Profile"),
            Self::Search => tr("Search"),
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Dashboard => "dashboard",
            Self::Repositories | Self::Repository => "repositories",
            Self::Issues => "issues",
            Self::PullRequests => "pull-requests",
            Self::Notifications => "notifications",
            Self::LastUpdates => "last-updates",
            Self::Downloads => "downloads",
            Self::Compose => "compose",
            Self::Accounts => "accounts",
            Self::Settings => "settings",
            Self::Owner => "owner",
            Self::Search => "search",
        }
    }

    fn from_key(key: &str) -> Self {
        match key {
            "repositories" => Self::Repositories,
            "issues" => Self::Issues,
            "pull-requests" => Self::PullRequests,
            "notifications" => Self::Notifications,
            "last-updates" => Self::LastUpdates,
            "downloads" => Self::Downloads,
            "compose" => Self::Compose,
            "accounts" => Self::Accounts,
            "settings" => Self::Settings,
            "owner" => Self::Owner,
            "search" => Self::Search,
            _ => Self::Dashboard,
        }
    }
}

#[derive(Clone, Debug)]
pub enum DownloadStatus {
    Queued { downloaded: u64, total: Option<u64> },
    Downloading { downloaded: u64, total: Option<u64> },
    Paused { downloaded: u64, total: Option<u64> },
    Done { path: String, bytes: u64 },
    Cancelled,
    Failed { error: String },
}

#[derive(Clone, Debug)]
pub struct DownloadEntry {
    pub id: u64,
    pub account_id: String,
    pub repo_full_name: String,
    pub release_tag: String,
    pub url: String,
    pub filename: String,
    pub digest: Option<String>,
    pub speed_bps: f64,
    pub last_bytes: u64,
    pub last_progress: Instant,
    pub partial_path: Option<String>,
    pub pause_requested: bool,
    pub status: DownloadStatus,
}

pub struct JigitApp {
    pub config: AppConfig,
    pub registry: ForgeRegistry,
    pub worker: Worker,
    pub view: View,
    pub applied_theme: ThemeMode,
    applied_accent: theme::Accent,
    applied_font_scale: f32,
    applied_density: theme::Density,
    applied_zoom: f32,
    applied_scroll_speed: f32,
    last_scroll_time: Option<Instant>,
    scroll_velocity: f32,
    wheel_streak: u32,
    pub search: String,
    pub focus_search: bool,
    pub search_open: bool,
    pub status: Option<(String, bool)>,
    pub workspaces: HashMap<String, Workspace>,
    combined_repos_cache: Arc<Vec<Repo>>,
    combined_notifications_cache: Arc<Vec<Notification>>,
    combined_cache_dirty: bool,
    pub loading: Vec<String>,
    pub account_form: accounts::AccountForm,
    pub compose: compose::ComposeForm,
    pub created_items: Vec<compose::CreatedItem>,
    pub repo_filter: Option<ForgeKind>,
    pub repo_sort: repos::RepoSort,
    pub new_repo: repos::NewRepoState,
    pub notification_filter: notifications::NotificationFilter,
    pub notification_grouped: bool,
    pub notification_forge: Option<ForgeKind>,
    pub notification_ui: notifications::NotificationUiState,
    pub repository_view: repository::RepositoryState,
    pub tracked_repo_cache: HashMap<String, Repo>,
    pub tracked_repo_loading: Vec<String>,
    pub tracked_repo_errors: HashMap<String, String>,
    pub latest_commits: HashMap<String, Option<crate::model::RepoCommit>>,
    pub latest_commit_loading: Vec<String>,
    pub latest_commit_errors: HashMap<String, String>,
    pub downloads: Vec<DownloadEntry>,
    next_download_id: u64,
    vim_pending_g: bool,
    pub dashboard_profile: users::ProfileSlot,
    pub dashboard_overviews: HashMap<String, users::ProfileSlot>,
    pub settings: settings::SettingsState,
    pub owner: owner::OwnerState,
    pub palette: palette::PaletteState,
    pub item_selection: std::collections::HashSet<String>,
    pub list_selection: HashMap<String, usize>,
    pub local_git: local_git::LocalGitState,
    pub global_search: search::GlobalSearchState,
    last_window_title: String,
    pub updates_sort: updates::UpdateSort,
    pub account_errors: HashMap<String, String>,
    pub onboarding_form_open: bool,
    pub show_shortcuts: bool,
    pub avatars: avatars::AvatarCache,
    pub tray: crate::tray::TrayHandle,
    last_tray_unread: Option<usize>,
    quitting_via_tray: bool,
    notification_actions_tx: Sender<NotificationAction>,
    notification_actions_rx: Receiver<NotificationAction>,
    pub highlight_cache: highlight::HighlightCache,
    last_refresh: Instant,
}

impl JigitApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let config = AppConfig::load();
        crate::i18n::set_language(config.language);
        theme::install(
            &cc.egui_ctx,
            config.theme,
            config.accent,
            config.font_scale,
            config.density,
        );
        let registry = ForgeRegistry::with_cache_limits(
            config.cache_max_entries,
            config.cache_max_mb.saturating_mul(1024 * 1024),
        );
        let avatar_cache = avatars::AvatarCache::with_limits(
            config.image_cache_entries,
            config.image_cache_mb.saturating_mul(1024 * 1024),
        );
        let worker = {
            let ctx = cc.egui_ctx.clone();
            Worker::spawn_with_wake_and_proxy(
                registry.clone(),
                Some(config.proxy.clone()),
                move || ctx.request_repaint(),
            )
        };
        let tray = {
            let ctx = cc.egui_ctx.clone();
            crate::tray::TrayHandle::start(move || ctx.request_repaint())
        };
        let config_local_git_path = config.ui.local_git_path.clone();
        let (notification_actions_tx, notification_actions_rx) = mpsc::channel();
        let view = View::from_key(&config.ui.view);
        let repo_filter = config.ui.repo_filter.as_deref().map(ForgeKind::from);
        let repo_sort = repos::RepoSort::from_key(&config.ui.repo_sort);
        let notification_filter =
            notifications::NotificationFilter::from_key(&config.ui.notification_filter);
        let notification_grouped = config.ui.notification_grouped;
        let notification_forge = config.ui.notification_forge.as_deref().map(ForgeKind::from);
        let search = config.ui.search.clone();
        let mut app = Self {
            config,
            registry,
            worker,
            view,
            applied_theme: ThemeMode::Light,
            applied_accent: theme::Accent::default(),
            applied_font_scale: 1.0,
            applied_density: theme::Density::default(),
            applied_zoom: 0.0,
            applied_scroll_speed: 0.0,
            last_scroll_time: None,
            scroll_velocity: 0.0,
            wheel_streak: 0,
            search_open: !search.is_empty(),
            search,
            focus_search: false,
            status: None,
            workspaces: HashMap::new(),
            combined_repos_cache: Arc::new(Vec::new()),
            combined_notifications_cache: Arc::new(Vec::new()),
            combined_cache_dirty: true,
            loading: Vec::new(),
            account_form: accounts::AccountForm::default(),
            compose: compose::ComposeForm::default(),
            created_items: Vec::new(),
            repo_filter,
            repo_sort,
            new_repo: repos::NewRepoState::default(),
            notification_filter,
            notification_grouped,
            notification_forge,
            notification_ui: notifications::NotificationUiState::default(),
            repository_view: repository::RepositoryState::default(),
            tracked_repo_cache: HashMap::new(),
            tracked_repo_loading: Vec::new(),
            tracked_repo_errors: HashMap::new(),
            latest_commits: HashMap::new(),
            latest_commit_loading: Vec::new(),
            latest_commit_errors: HashMap::new(),
            downloads: Vec::new(),
            next_download_id: 1,
            vim_pending_g: false,
            dashboard_profile: users::ProfileSlot::default(),
            dashboard_overviews: HashMap::new(),
            settings: settings::SettingsState::default(),
            owner: owner::OwnerState::default(),
            palette: palette::PaletteState::default(),
            item_selection: std::collections::HashSet::new(),
            list_selection: HashMap::new(),
            local_git: local_git::LocalGitState::new(config_local_git_path),
            global_search: search::GlobalSearchState::default(),
            last_window_title: String::new(),
            updates_sort: updates::UpdateSort::default(),
            account_errors: HashMap::new(),
            onboarding_form_open: false,
            show_shortcuts: false,
            avatars: avatar_cache,
            tray,
            last_tray_unread: None,
            quitting_via_tray: false,
            notification_actions_tx,
            notification_actions_rx,
            highlight_cache: highlight::HighlightCache::default(),
            last_refresh: Instant::now(),
        };
        app.applied_theme = app.config.theme;
        app.applied_accent = app.config.accent;
        app.applied_font_scale = app.config.font_scale;
        app.applied_density = app.config.density;
        if let Some(draft) = app.config.ui.compose_draft.clone() {
            app.compose.mode = if draft.mode == "pull" {
                compose::ComposeMode::PullRequest
            } else {
                compose::ComposeMode::Issue
            };
            app.compose.account_id = draft.account_id;
            app.compose.repo = draft.repo;
            app.compose.title = draft.title;
            app.compose.body = draft.body;
            app.compose.head = draft.head;
            app.compose.base = draft.base;
            app.compose.draft = draft.draft;
            app.compose.push_local = draft.push_local;
            app.compose.local_path = draft.local_path;
            app.compose.remote = draft.remote;
        }
        // A repository URL left in the shared search box from an earlier
        // session would silently filter notifications and lists to nothing.
        if repos::parse_repo_url(&app.search).is_some() {
            app.search.clear();
            app.config.ui.search.clear();
        }
        if app.config.demo_enabled {
            app.load_demo_workspaces();
        }
        if app.config.ui.check_updates
            && !crate::updater::auto_check_disabled()
            && crate::updater::check_due(
                app.config.ui.last_update_check,
                chrono::Utc::now().timestamp(),
            )
        {
            app.check_for_updates();
        }
        app.worker.send(Command::LoadDownloads);
        let accounts = app.config.accounts.clone();
        for account in &accounts {
            app.worker.send(Command::LoadCachedWorkspace {
                account_id: account.id.clone(),
            });
            app.refresh_account(account);
        }
        app
    }

    /// Apply updated HTTP/image cache limits immediately without a restart.
    pub fn apply_cache_limits(&mut self) {
        self.registry.set_cache_limits(
            self.config.cache_max_entries,
            self.config.cache_max_mb.saturating_mul(1024 * 1024),
        );
        self.avatars.set_limits(
            self.config.image_cache_entries,
            self.config.image_cache_mb.saturating_mul(1024 * 1024),
        );
    }

    pub fn set_status(&mut self, text: impl Into<String>, is_error: bool) {
        self.status = Some((text.into(), is_error));
    }

    pub fn all_accounts(&self) -> Vec<Account> {
        let mut accounts = self.config.accounts.clone();
        if self.config.demo_enabled {
            for demo_account in demo::accounts() {
                if !accounts.iter().any(|a| a.id == demo_account.id) {
                    accounts.push(demo_account);
                }
            }
        }
        accounts
    }

    pub fn is_demo(&self, account_id: &str) -> bool {
        demo::accounts().iter().any(|a| a.id == account_id)
    }

    pub fn forge_for(&self, account_id: &str) -> ForgeKind {
        self.all_accounts()
            .into_iter()
            .find(|a| a.id == account_id)
            .map(|a| a.forge)
            .unwrap_or_else(|| ForgeKind::GITHUB.into())
    }

    pub fn workspace_for(&self, account_id: &str) -> Option<&Workspace> {
        self.workspaces.get(account_id)
    }

    /// Accounts visible under the current account filter. Falls back to all
    /// accounts when the stored active account no longer exists.
    pub fn visible_accounts(&self) -> Vec<Account> {
        let accounts = self.all_accounts();
        if let Some(active) = self.config.ui.active_account.as_deref()
            && accounts.iter().any(|account| account.id == active)
        {
            return accounts
                .into_iter()
                .filter(|account| account.id == active)
                .collect();
        }
        accounts
    }

    /// The account whose profile is shown on the Dashboard.
    pub fn active_account(&self) -> Option<Account> {
        let accounts = self.all_accounts();
        if let Some(active) = self.config.ui.active_account.as_deref()
            && let Some(account) = accounts.iter().find(|account| account.id == active)
        {
            return Some(account.clone());
        }
        accounts.into_iter().next()
    }

    pub fn set_active_account(&mut self, account_id: Option<String>) {
        if self.config.ui.active_account != account_id {
            self.config.ui.active_account = account_id;
            self.repository_view.clear_caches();
            self.dashboard_overviews.clear();
            self.invalidate_combined_cache();
            self.save_config();
        }
    }

    pub fn is_tracked(&self, account_id: &str, full_name: &str) -> bool {
        self.config
            .ui
            .tracked_repos
            .iter()
            .any(|tracked| tracked.account_id == account_id && tracked.full_name == full_name)
    }

    pub fn toggle_tracked(&mut self, account_id: &str, full_name: &str) {
        if let Some(index) =
            self.config.ui.tracked_repos.iter().position(|tracked| {
                tracked.account_id == account_id && tracked.full_name == full_name
            })
        {
            self.config.ui.tracked_repos.remove(index);
            let key = tracked_repo_key(account_id, full_name);
            self.tracked_repo_cache.remove(&key);
            self.tracked_repo_loading.retain(|entry| entry != &key);
            self.tracked_repo_errors.remove(&key);
            self.latest_commits.remove(&key);
            self.latest_commit_loading.retain(|entry| entry != &key);
            self.latest_commit_errors.remove(&key);
            self.set_status(tr_fmt!("Stopped tracking {}.", full_name), false);
        } else {
            self.config.ui.tracked_repos.push(TrackedRepo {
                account_id: account_id.to_owned(),
                full_name: full_name.to_owned(),
            });
            self.set_status(tr_fmt!("Tracking {}.", full_name), false);
        }
        self.save_config();
    }

    pub fn combined_repos(&self) -> Vec<crate::model::Repo> {
        let mut result = Vec::new();
        for account in self.visible_accounts() {
            let workspace = if self.is_demo(&account.id) {
                Some(
                    self.workspaces
                        .get(&account.id)
                        .cloned()
                        .unwrap_or_else(demo::workspace),
                )
            } else {
                self.workspaces.get(&account.id).cloned()
            };
            if let Some(ws) = workspace {
                result.extend(ws.repos);
            }
        }
        result
    }

    /// Effective permissions for a repository, with an ownership fallback for
    /// responses that omit explicit permission blocks.
    pub fn repo_permissions(
        &self,
        account_id: &str,
        full_name: &str,
    ) -> crate::model::RepoPermissions {
        let mut permissions = self
            .find_repo(account_id, full_name)
            .map(|repo| repo.permissions)
            .unwrap_or_default();
        if let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == account_id)
        {
            let owner = full_name.split('/').next().unwrap_or_default();
            if owner.eq_ignore_ascii_case(&account.username) {
                permissions = crate::model::RepoPermissions::OWNER;
            }
        }
        if self.is_demo(account_id) {
            permissions = crate::model::RepoPermissions::OWNER;
        }
        if permissions.admin {
            permissions.push = true;
        }
        if permissions.push {
            permissions.triage = true;
        }
        permissions
    }

    pub fn current_repo_permissions(&self) -> crate::model::RepoPermissions {
        let Some(selection) = self.repository_view.selection.as_ref() else {
            return crate::model::RepoPermissions::NONE;
        };
        self.repo_permissions(&selection.account_id, &selection.full_name)
    }

    pub fn find_repo(&self, account_id: &str, full_name: &str) -> Option<crate::model::Repo> {
        if let Some(workspace) = self.workspaces.get(account_id)
            && let Some(repo) = workspace
                .repos
                .iter()
                .find(|repo| repo.account_id == account_id && repo.full_name == full_name)
        {
            return Some(repo.clone());
        }
        if self.is_demo(account_id) {
            return demo::workspace()
                .repos
                .into_iter()
                .find(|repo| repo.account_id == account_id && repo.full_name == full_name);
        }
        self.tracked_repo_cache
            .get(&tracked_repo_key(account_id, full_name))
            .cloned()
    }

    pub fn combined_notifications(&self) -> Vec<crate::model::Notification> {
        let mut result = Vec::new();
        for account in self.visible_accounts() {
            let workspace = if self.is_demo(&account.id) {
                Some(
                    self.workspaces
                        .get(&account.id)
                        .cloned()
                        .unwrap_or_else(demo::workspace),
                )
            } else {
                self.workspaces.get(&account.id).cloned()
            };
            if let Some(ws) = workspace {
                result.extend(ws.notifications);
            }
        }
        let unread_keys = &self.config.ui.locally_unread_notifications;
        if !unread_keys.is_empty() {
            for note in &mut result {
                let key = notifications::thread_key(&note.account_id, &note.id);
                if unread_keys.iter().any(|entry| entry == &key) {
                    note.unread = true;
                }
            }
        }
        result
    }

    pub fn invalidate_combined_cache(&mut self) {
        self.combined_cache_dirty = true;
    }

    fn ensure_combined_cache(&mut self) {
        if !self.combined_cache_dirty {
            return;
        }
        let repos = self.combined_repos();
        let notifications = self.combined_notifications();
        self.combined_repos_cache = Arc::new(repos);
        self.combined_notifications_cache = Arc::new(notifications);
        self.combined_cache_dirty = false;
    }

    pub fn combined_repos_shared(&mut self) -> Arc<Vec<Repo>> {
        self.ensure_combined_cache();
        Arc::clone(&self.combined_repos_cache)
    }

    pub fn combined_notifications_shared(&mut self) -> Arc<Vec<Notification>> {
        self.ensure_combined_cache();
        Arc::clone(&self.combined_notifications_cache)
    }

    /// Load metadata for tracked repositories that are not part of the
    /// current account workspace (for example repositories tracked from
    /// public forge search).
    pub fn ensure_tracked_repo_details(&mut self) {
        let tracked = self.tracked_repos_visible();
        for tracked_repo in tracked {
            let key = tracked_repo_key(&tracked_repo.account_id, &tracked_repo.full_name);
            if self
                .find_repo(&tracked_repo.account_id, &tracked_repo.full_name)
                .is_some()
                || self.tracked_repo_cache.contains_key(&key)
                || self.tracked_repo_loading.contains(&key)
                || self.tracked_repo_errors.contains_key(&key)
            {
                continue;
            }
            let Some(account) = self
                .all_accounts()
                .into_iter()
                .find(|account| account.id == tracked_repo.account_id)
            else {
                continue;
            };
            if self.is_demo(&account.id) {
                continue;
            }
            self.tracked_repo_loading.push(key);
            self.worker.send(Command::LoadRepoDetails {
                account,
                repo: tracked_repo.full_name,
            });
        }
    }

    pub fn retry_tracked_repo_details(&mut self) {
        let tracked = self.tracked_repos_visible();
        for tracked_repo in tracked {
            let key = tracked_repo_key(&tracked_repo.account_id, &tracked_repo.full_name);
            self.tracked_repo_errors.remove(&key);
            self.tracked_repo_loading.retain(|entry| entry != &key);
            self.latest_commit_errors.remove(&key);
            self.latest_commit_loading.retain(|entry| entry != &key);
        }
    }

    pub fn apply_repo_details(
        &mut self,
        account_id: String,
        repo: String,
        result: Result<Repo, String>,
    ) {
        let key = tracked_repo_key(&account_id, &repo);
        self.tracked_repo_loading.retain(|entry| entry != &key);
        match result {
            Ok(repo) => {
                self.tracked_repo_errors.remove(&key);
                self.tracked_repo_cache.insert(key, repo);
            }
            Err(err) => {
                self.tracked_repo_errors.insert(key, err);
            }
        }
    }

    pub fn ensure_tracked_latest_commits(&mut self) {
        let tracked = self.tracked_repos_visible();
        for tracked_repo in tracked {
            let key = tracked_repo_key(&tracked_repo.account_id, &tracked_repo.full_name);
            if self.latest_commits.contains_key(&key)
                || self.latest_commit_loading.contains(&key)
                || self.latest_commit_errors.contains_key(&key)
            {
                continue;
            }
            let Some(account) = self
                .all_accounts()
                .into_iter()
                .find(|account| account.id == tracked_repo.account_id)
            else {
                continue;
            };
            let Some(repo) = self
                .find_repo(&tracked_repo.account_id, &tracked_repo.full_name)
                .or_else(|| self.tracked_repo_cache.get(&key).cloned())
            else {
                continue;
            };
            let branch = repo.default_branch;
            if self.is_demo(&account.id) {
                let commit = demo::repo_commits(&account, &tracked_repo.full_name, &branch, 1, 1)
                    .into_iter()
                    .next();
                self.latest_commits.insert(key, commit);
                continue;
            }
            self.latest_commit_loading.push(key);
            self.worker.send(Command::LoadLatestCommit {
                account,
                repo: tracked_repo.full_name,
                branch,
            });
        }
    }

    pub fn apply_latest_commit(
        &mut self,
        account_id: String,
        repo: String,
        result: Result<Option<crate::model::RepoCommit>, String>,
    ) {
        let key = tracked_repo_key(&account_id, &repo);
        self.latest_commit_loading.retain(|entry| entry != &key);
        match result {
            Ok(commit) => {
                self.latest_commit_errors.remove(&key);
                self.latest_commits.insert(key, commit);
            }
            Err(err) => {
                self.latest_commit_errors.insert(key, err);
            }
        }
    }

    /// Count unread notifications without cloning every workspace list.
    pub fn unread_notification_count(&self) -> usize {
        let mut count = 0;
        for account in self.visible_accounts() {
            if let Some(workspace) = self.workspaces.get(&account.id) {
                count += workspace
                    .notifications
                    .iter()
                    .filter(|note| note.unread)
                    .count();
            } else if self.is_demo(&account.id) {
                count += demo::workspace()
                    .notifications
                    .iter()
                    .filter(|note| note.unread)
                    .count();
            }
        }
        count
    }

    pub fn active_forge_count(&self) -> usize {
        let mut kinds: Vec<String> = self
            .all_accounts()
            .into_iter()
            .map(|a| a.forge.to_string())
            .collect();
        kinds.sort();
        kinds.dedup();
        kinds.len()
    }

    pub fn enable_demo(&mut self) {
        self.config.demo_enabled = true;
        self.load_demo_workspaces();
        self.repository_view.clear_caches();
        self.invalidate_combined_cache();
        self.save_config();
        self.set_status(tr("Offline demo workspace loaded."), false);
    }

    pub fn disable_demo(&mut self) {
        self.config.demo_enabled = false;
        for account in demo::accounts() {
            self.workspaces.remove(&account.id);
        }
        self.repository_view.clear_caches();
        self.dashboard_overviews.clear();
        self.invalidate_combined_cache();
        self.save_config();
        self.set_status(tr("Demo workspace unloaded."), false);
    }

    fn load_demo_workspaces(&mut self) {
        let ws = demo::workspace();
        for account in demo::accounts() {
            let mut account_ws = ws.clone();
            account_ws
                .repos
                .retain(|repo| repo.account_id == account.id);
            account_ws
                .notifications
                .retain(|note| note.account_id.as_ref() == account.id);
            self.workspaces.insert(account.id.clone(), account_ws);
        }
    }

    pub fn save_config(&mut self) {
        if let Err(err) = self.config.save() {
            self.set_status(tr_fmt!("Failed to save config: {}", err), true);
        }
    }

    /// Persist the current view, filters, and search text for the next launch.
    pub fn persist_ui_prefs(&mut self) {
        self.config.ui.view = self.view.key().to_owned();
        self.config.ui.repo_filter = self.repo_filter.as_ref().map(ForgeKind::to_string);
        self.config.ui.repo_sort = self.repo_sort.key().to_owned();
        self.config.ui.notification_filter = self.notification_filter.key().to_owned();
        self.config.ui.notification_grouped = self.notification_grouped;
        self.config.ui.notification_forge =
            self.notification_forge.as_ref().map(ForgeKind::to_string);
        self.config.ui.search = self.search.clone();
        self.config.ui.local_git_path = self.local_git.path.clone();
        let draft_key = self.repository_view.comment_draft_key.clone();
        if !draft_key.is_empty() {
            if self.repository_view.comment_draft.trim().is_empty() {
                self.config.ui.comment_drafts.remove(&draft_key);
            } else {
                self.config
                    .ui
                    .comment_drafts
                    .insert(draft_key, self.repository_view.comment_draft.clone());
            }
        }
        let compose = &self.compose;
        if !compose.title.trim().is_empty()
            || !compose.body.trim().is_empty()
            || !compose.head.trim().is_empty()
            || !compose.base.trim().is_empty()
        {
            self.config.ui.compose_draft = Some(ComposeDraft {
                mode: match compose.mode {
                    compose::ComposeMode::Issue => "issue".into(),
                    compose::ComposeMode::PullRequest => "pull".into(),
                },
                account_id: compose.account_id.clone(),
                repo: compose.repo.clone(),
                title: compose.title.clone(),
                body: compose.body.clone(),
                head: compose.head.clone(),
                base: compose.base.clone(),
                draft: compose.draft,
                push_local: compose.push_local,
                local_path: compose.local_path.clone(),
                remote: compose.remote.clone(),
            });
        } else {
            self.config.ui.compose_draft = None;
        }
        self.save_config();
    }

    pub fn set_view(&mut self, view: View) {
        if self.view != view {
            self.view = view;
            if view != View::Settings {
                self.settings.capturing = None;
                self.settings.error = None;
            }
            self.persist_ui_prefs();
        }
    }

    pub fn refresh_all(&mut self) {
        self.last_refresh = Instant::now();
        let accounts = self.all_accounts();
        let mut refreshed = 0usize;
        for account in accounts {
            if self.is_demo(&account.id) {
                continue;
            }
            self.refresh_account(&account);
            refreshed += 1;
        }
        if refreshed > 0 {
            self.set_status(tr("Refreshing connected accounts..."), false);
        }
    }

    fn maybe_auto_refresh(&mut self, ctx: &egui::Context) {
        if !self.loading.is_empty() {
            // Pending worker events will wake the UI when they arrive.
            return;
        }
        let interval = Duration::from_secs(self.config.auto_refresh_secs.max(30));
        let elapsed = self.last_refresh.elapsed();
        if elapsed >= interval {
            self.refresh_all();
        } else {
            ctx.request_repaint_after(interval - elapsed);
        }
    }

    fn handle_vim_mode(&mut self, ctx: &egui::Context) {
        if !self.config.vim_mode
            || self.settings.capturing.is_some()
            || ctx.egui_wants_keyboard_input()
        {
            self.vim_pending_g = false;
            return;
        }
        let mut delta = egui::Vec2::ZERO;
        let mut pending_g = self.vim_pending_g;
        let mut handled = false;
        ctx.input_mut(|input| {
            let Some(index) = input
                .events
                .iter()
                .position(|event| matches!(event, egui::Event::Key { pressed: true, .. }))
            else {
                return;
            };
            let (key, modifiers) = match &input.events[index] {
                egui::Event::Key { key, modifiers, .. } => (*key, *modifiers),
                _ => return,
            };
            let ctrl = modifiers.ctrl || modifiers.command || modifiers.mac_cmd;
            let alt = modifiers.alt;
            let shift = modifiers.shift;
            if ctrl && !alt {
                match key {
                    egui::Key::D => {
                        delta.y -= 420.0;
                        handled = true;
                    }
                    egui::Key::U => {
                        delta.y += 420.0;
                        handled = true;
                    }
                    egui::Key::B => {
                        delta.y += 620.0;
                        handled = true;
                    }
                    _ => {}
                }
                if handled {
                    pending_g = false;
                }
            } else if !alt {
                match key {
                    egui::Key::J => {
                        delta.y -= 90.0;
                        pending_g = false;
                        handled = true;
                    }
                    egui::Key::K => {
                        delta.y += 90.0;
                        pending_g = false;
                        handled = true;
                    }
                    egui::Key::H => {
                        delta.x += 90.0;
                        pending_g = false;
                        handled = true;
                    }
                    egui::Key::L => {
                        delta.x -= 90.0;
                        pending_g = false;
                        handled = true;
                    }
                    egui::Key::G if shift => {
                        delta.y -= 100_000.0;
                        pending_g = false;
                        handled = true;
                    }
                    egui::Key::G => {
                        if pending_g {
                            delta.y += 100_000.0;
                            pending_g = false;
                        } else {
                            pending_g = true;
                        }
                        handled = true;
                    }
                    _ => {}
                }
            }
            if handled {
                input.events.remove(index);
            } else {
                pending_g = false;
            }
        });
        self.vim_pending_g = pending_g;
        if handled && delta != egui::Vec2::ZERO {
            ctx.input_mut(|input| {
                input.smooth_scroll_delta += delta;
            });
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if self.settings.capturing.is_some() {
            return;
        }
        let typing = ctx.egui_wants_keyboard_input();
        if self.show_shortcuts {
            let close = ctx.input_mut(|input| {
                input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
                    || input.consume_key(egui::Modifiers::SHIFT, egui::Key::Questionmark)
                    || input.consume_key(egui::Modifiers::NONE, egui::Key::Questionmark)
            });
            if close {
                self.show_shortcuts = false;
            }
            return;
        }
        if !typing
            && ctx.input_mut(|input| {
                input.consume_key(egui::Modifiers::SHIFT, egui::Key::Questionmark)
                    || input.consume_key(egui::Modifiers::NONE, egui::Key::Questionmark)
            })
        {
            self.show_shortcuts = true;
            return;
        }
        if !typing
            && ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Slash))
        {
            self.search_open = true;
            self.focus_search = true;
            return;
        }
        let bindings = self.config.keybindings.clone();
        let mut triggered = Vec::new();
        for action in ShortcutAction::ALL {
            let Some(chord) = shortcuts::parse_binding(bindings.binding(action)) else {
                continue;
            };
            if typing && chord.conflicts_with_text_editing() {
                continue;
            }
            if shortcuts::consume_chord(ctx, chord) {
                triggered.push(action);
            }
        }
        for action in triggered {
            self.run_shortcut(action, ctx);
        }
    }

    fn run_shortcut(&mut self, action: ShortcutAction, ctx: &egui::Context) {
        match action {
            ShortcutAction::Dashboard => self.set_view(View::Dashboard),
            ShortcutAction::Repositories => self.set_view(View::Repositories),
            ShortcutAction::Issues => self.set_view(View::Issues),
            ShortcutAction::PullRequests => self.set_view(View::PullRequests),
            ShortcutAction::Notifications => self.set_view(View::Notifications),
            ShortcutAction::LastUpdates => self.set_view(View::LastUpdates),
            ShortcutAction::Downloads => self.set_view(View::Downloads),
            ShortcutAction::Settings => self.set_view(View::Settings),
            ShortcutAction::Refresh => self.refresh_all(),
            ShortcutAction::Search => {
                self.search_open = true;
                self.focus_search = true;
            }
            ShortcutAction::CopyRepoLink => self.copy_repository_link(ctx),
            ShortcutAction::CommandPalette => self.open_palette(),
            ShortcutAction::Back => {
                if self.palette.open {
                    self.close_palette();
                } else {
                    self.go_back();
                }
            }
        }
    }

    pub fn go_back(&mut self) {
        if self.view == View::Owner {
            let view = self.owner.return_view;
            self.set_view(view);
            return;
        }
        if self.view == View::Repository {
            if self.go_back_in_repository() {
                return;
            }
            let return_view = self
                .repository_view
                .return_view
                .unwrap_or(View::Repositories);
            self.set_view(return_view);
            return;
        }
        if !self.search.is_empty() {
            self.search.clear();
            self.persist_ui_prefs();
        }
    }

    pub fn current_repository_url(&self) -> Option<String> {
        if self.view != View::Repository {
            return None;
        }
        let selection = self.repository_view.selection.as_ref()?;
        if let Some(repo) = self.find_repo(&selection.account_id, &selection.full_name) {
            return Some(repo.html_url);
        }
        let account = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == selection.account_id)?;
        Some(tr_fmt!("{}/{}", account.web_base(), selection.full_name))
    }

    pub fn download_release_asset(
        &mut self,
        url: &str,
        filename: &str,
        release_tag: &str,
        digest: Option<&str>,
    ) {
        let Some(selection) = self.repository_view.selection.as_ref() else {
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
            self.set_status(
                "Downloads are unavailable in the offline demo workspace.",
                false,
            );
            return;
        }
        let id = self.next_download_id;
        self.next_download_id += 1;
        self.downloads.insert(
            0,
            DownloadEntry {
                id,
                account_id: account.id.clone(),
                repo_full_name: selection.full_name.clone(),
                release_tag: release_tag.to_owned(),
                url: url.to_owned(),
                filename: filename.to_owned(),
                digest: digest.map(str::to_owned),
                speed_bps: 0.0,
                last_bytes: 0,
                last_progress: Instant::now(),
                partial_path: None,
                pause_requested: false,
                status: DownloadStatus::Queued {
                    downloaded: 0,
                    total: None,
                },
            },
        );
        self.pump_download_queue();
        self.persist_downloads();
    }

    /// Start queued downloads while fewer than `max_parallel_downloads` are active.
    pub fn pump_download_queue(&mut self) {
        let limit = self.config.max_parallel_downloads.clamp(1, 8);
        let mut changed = false;
        loop {
            let active = self
                .downloads
                .iter()
                .filter(|entry| matches!(entry.status, DownloadStatus::Downloading { .. }))
                .count();
            if active >= limit {
                break;
            }
            // New entries are inserted at the front, so the oldest queued entry is last.
            let Some(position) = self
                .downloads
                .iter()
                .rposition(|entry| matches!(entry.status, DownloadStatus::Queued { .. }))
            else {
                break;
            };
            let entry = &self.downloads[position];
            let DownloadStatus::Queued { downloaded, total } = entry.status else {
                break;
            };
            let id = entry.id;
            let account_id = entry.account_id.clone();
            let url = entry.url.clone();
            let filename = entry.filename.clone();
            let expected_digest = entry.digest.clone();
            let partial_path = entry.partial_path.clone();
            let Some(account) = self
                .all_accounts()
                .into_iter()
                .find(|account| account.id == account_id)
            else {
                if let Some(entry) = self.downloads.get_mut(position) {
                    entry.status = DownloadStatus::Failed {
                        error: "Account is no longer connected.".into(),
                    };
                    changed = true;
                }
                continue;
            };
            if let Some(entry) = self.downloads.get_mut(position) {
                entry.status = DownloadStatus::Downloading { downloaded, total };
                entry.speed_bps = 0.0;
                entry.last_bytes = downloaded;
                entry.last_progress = Instant::now();
                entry.pause_requested = false;
            }
            self.worker.send(Command::DownloadReleaseAsset {
                id,
                account,
                url,
                filename: filename.clone(),
                resume_from: downloaded,
                partial_path,
                expected_digest,
                speed_limit_bps: self.config.download_speed_limit_kb.saturating_mul(1024) as u64,
            });
            self.set_status(tr_fmt!("Downloading {}...", filename), false);
            changed = true;
        }
        if changed {
            self.persist_downloads();
        }
    }

    pub fn retry_download(&mut self, id: u64) {
        let Some(entry) = self.downloads.iter().find(|entry| entry.id == id).cloned() else {
            return;
        };
        if let Some(partial) = entry.partial_path.clone() {
            self.worker.send(Command::CancelDownload {
                id: entry.id,
                partial_path: Some(partial),
            });
        }
        let new_id = self.next_download_id;
        self.next_download_id += 1;
        if let Some(slot) = self.downloads.iter_mut().find(|item| item.id == id) {
            slot.id = new_id;
            slot.status = DownloadStatus::Queued {
                downloaded: 0,
                total: None,
            };
            slot.speed_bps = 0.0;
            slot.last_bytes = 0;
            slot.last_progress = Instant::now();
            slot.partial_path = None;
            slot.pause_requested = false;
        }
        self.pump_download_queue();
        self.persist_downloads();
    }

    pub fn pause_download(&mut self, id: u64) {
        let Some(entry) = self.downloads.iter_mut().find(|entry| entry.id == id) else {
            return;
        };
        if !matches!(entry.status, DownloadStatus::Downloading { .. }) || entry.pause_requested {
            return;
        }
        entry.pause_requested = true;
        self.worker.send(Command::PauseDownload { id });
    }

    pub fn resume_download(&mut self, id: u64) {
        let message = {
            let Some(entry) = self.downloads.iter_mut().find(|entry| entry.id == id) else {
                return;
            };
            let DownloadStatus::Paused { downloaded, total } = entry.status else {
                return;
            };
            if entry.partial_path.is_none() {
                return;
            }
            entry.status = DownloadStatus::Queued { downloaded, total };
            entry.speed_bps = 0.0;
            entry.last_bytes = downloaded;
            entry.pause_requested = false;
            tr_fmt!("Queued resume for {}...", entry.filename)
        };
        self.set_status(message, false);
        self.pump_download_queue();
        self.persist_downloads();
    }

    pub fn cancel_download(&mut self, id: u64) {
        let mut partial_to_delete = None;
        let mut was_active = false;
        if let Some(entry) = self.downloads.iter_mut().find(|entry| entry.id == id) {
            match entry.status {
                DownloadStatus::Downloading { .. } => {
                    was_active = true;
                    if let Some(partial) = entry.partial_path.clone() {
                        partial_to_delete = Some(partial);
                    }
                }
                DownloadStatus::Paused { .. } | DownloadStatus::Queued { .. } => {
                    partial_to_delete = entry.partial_path.clone();
                }
                _ => {}
            }
            entry.status = DownloadStatus::Cancelled;
            entry.partial_path = None;
            entry.pause_requested = false;
        } else {
            return;
        }
        if was_active || partial_to_delete.is_some() {
            self.worker.send(Command::CancelDownload {
                id,
                partial_path: partial_to_delete,
            });
        }
        self.pump_download_queue();
        self.persist_downloads();
    }

    pub fn clear_finished_downloads(&mut self) {
        self.downloads.retain(|entry| {
            matches!(
                entry.status,
                DownloadStatus::Downloading { .. }
                    | DownloadStatus::Paused { .. }
                    | DownloadStatus::Queued { .. }
            )
        });
        self.persist_downloads();
    }

    /// Persist queued and paused downloads so they survive an app restart.
    pub fn persist_downloads(&self) {
        let items: Vec<crate::storage::PersistedDownload> = self
            .downloads
            .iter()
            .filter_map(|entry| match entry.status {
                DownloadStatus::Queued { downloaded, total } => {
                    Some(crate::storage::PersistedDownload {
                        account_id: entry.account_id.clone(),
                        repo_full_name: entry.repo_full_name.clone(),
                        release_tag: entry.release_tag.clone(),
                        url: entry.url.clone(),
                        filename: entry.filename.clone(),
                        digest: entry.digest.clone(),
                        partial_path: entry.partial_path.clone(),
                        downloaded,
                        total,
                        paused: false,
                    })
                }
                DownloadStatus::Paused { downloaded, total } => {
                    Some(crate::storage::PersistedDownload {
                        account_id: entry.account_id.clone(),
                        repo_full_name: entry.repo_full_name.clone(),
                        release_tag: entry.release_tag.clone(),
                        url: entry.url.clone(),
                        filename: entry.filename.clone(),
                        digest: entry.digest.clone(),
                        partial_path: entry.partial_path.clone(),
                        downloaded,
                        total,
                        paused: true,
                    })
                }
                _ => None,
            })
            .collect();
        if let Ok(json) = serde_json::to_string(&items) {
            self.worker.send(Command::SaveDownloads { json });
        }
    }

    /// Restore queued/paused downloads from a previous session.
    pub fn apply_downloads_loaded(&mut self, items: Vec<crate::storage::PersistedDownload>) {
        for item in items.into_iter().rev() {
            if item.url.is_empty() || item.filename.is_empty() {
                continue;
            }
            let id = self.next_download_id;
            self.next_download_id += 1;
            let has_partial = item
                .partial_path
                .as_deref()
                .is_some_and(|path| !path.is_empty() && item.downloaded > 0);
            let downloaded = if has_partial { item.downloaded } else { 0 };
            let status = if item.paused && has_partial {
                DownloadStatus::Paused {
                    downloaded,
                    total: item.total,
                }
            } else {
                DownloadStatus::Queued {
                    downloaded,
                    total: item.total,
                }
            };
            self.downloads.insert(
                0,
                DownloadEntry {
                    id,
                    account_id: item.account_id,
                    repo_full_name: item.repo_full_name,
                    release_tag: item.release_tag,
                    url: item.url,
                    filename: item.filename,
                    digest: item.digest,
                    speed_bps: 0.0,
                    last_bytes: downloaded,
                    last_progress: Instant::now(),
                    partial_path: has_partial.then_some(item.partial_path).flatten(),
                    pause_requested: false,
                    status,
                },
            );
        }
        self.pump_download_queue();
    }

    pub fn copy_repository_link(&mut self, ctx: &egui::Context) {
        match self.current_repository_url() {
            Some(url) => {
                ctx.copy_text(url.clone());
                self.set_status(tr_fmt!("Repository link copied: {}", url), false);
            }
            None => self.set_status(tr("Open a repository to copy its link."), false),
        }
    }

    pub fn refresh_account(&mut self, account: &Account) {
        self.account_errors.remove(&account.id);
        if account.oauth_client_id.is_some()
            && account
                .oauth_expires_at
                .is_some_and(|expires| expires <= Utc::now() + chrono::Duration::seconds(60))
        {
            if !self.loading.contains(&account.id) {
                self.loading.push(account.id.clone());
            }
            self.worker.send(Command::RefreshOAuthToken {
                account: account.clone(),
            });
            return;
        }
        self.loading.push(account.id.clone());
        self.worker.send(Command::LoadWorkspace {
            account: account.clone(),
        });
    }

    pub fn remove_account(&mut self, account_id: &str) {
        let account = self
            .config
            .accounts
            .iter()
            .find(|account| account.id == account_id)
            .cloned();
        self.config.accounts.retain(|a| a.id != account_id);
        self.config
            .ui
            .tracked_repos
            .retain(|tracked| tracked.account_id != account_id);
        if self.config.ui.active_account.as_deref() == Some(account_id) {
            self.config.ui.active_account = None;
        }
        self.workspaces.remove(account_id);
        self.account_errors.remove(account_id);
        self.loading.retain(|id| id != account_id);
        self.repository_view.clear_caches();
        self.dashboard_overviews.clear();
        let key_prefix = tr_fmt!("{}::", account_id);
        self.tracked_repo_cache
            .retain(|key, _| !key.starts_with(&key_prefix));
        self.tracked_repo_loading
            .retain(|key| !key.starts_with(&key_prefix));
        self.tracked_repo_errors
            .retain(|key, _| !key.starts_with(&key_prefix));
        self.latest_commits
            .retain(|key, _| !key.starts_with(&key_prefix));
        self.latest_commit_loading
            .retain(|key| !key.starts_with(&key_prefix));
        self.latest_commit_errors
            .retain(|key, _| !key.starts_with(&key_prefix));
        self.invalidate_combined_cache();
        self.save_config();
        self.worker.send(Command::DeleteAccount {
            account_id: account_id.to_owned(),
            account,
        });
        self.set_status(tr("Removing account..."), false);
    }

    pub fn mark_notification_read(&mut self, account_id: &str, notification_id: &str) {
        if let Some(ws) = self.workspaces.get_mut(account_id)
            && let Some(note) = ws
                .notifications
                .iter_mut()
                .find(|n| n.id == notification_id)
        {
            note.unread = false;
        }
        let key = notifications::thread_key(account_id, notification_id);
        let before = self.config.ui.locally_unread_notifications.len();
        self.config
            .ui
            .locally_unread_notifications
            .retain(|entry| entry != &key);
        if self.config.ui.locally_unread_notifications.len() != before {
            self.save_config();
        }
        self.invalidate_combined_cache();
        let Some(account) = self.all_accounts().into_iter().find(|a| a.id == account_id) else {
            return;
        };
        if self.is_demo(account_id) {
            return;
        }
        self.worker.send(Command::MarkNotificationRead {
            account,
            notification_id: notification_id.to_owned(),
        });
    }

    pub fn mark_notification_unread_local(&mut self, account_id: &str, notification_id: &str) {
        if let Some(ws) = self.workspaces.get_mut(account_id)
            && let Some(note) = ws
                .notifications
                .iter_mut()
                .find(|n| n.id == notification_id)
        {
            note.unread = true;
        }
        let key = notifications::thread_key(account_id, notification_id);
        if !self
            .config
            .ui
            .locally_unread_notifications
            .iter()
            .any(|entry| entry == &key)
        {
            self.config.ui.locally_unread_notifications.push(key);
            self.save_config();
        }
        self.invalidate_combined_cache();
        self.set_status(tr("Marked as unread (locally)."), false);
    }

    pub fn mark_all_notifications_read(&mut self) {
        if !self.config.ui.locally_unread_notifications.is_empty() {
            self.config.ui.locally_unread_notifications.clear();
            self.save_config();
        }
        let accounts = self.all_accounts();
        let mut live_sent = 0usize;
        for account in accounts {
            let has_unread = self
                .workspaces
                .get(&account.id)
                .is_some_and(|workspace| workspace.notifications.iter().any(|note| note.unread));
            if !has_unread {
                continue;
            }
            if self.is_demo(&account.id) {
                if let Some(workspace) = self.workspaces.get_mut(&account.id) {
                    for note in &mut workspace.notifications {
                        note.unread = false;
                    }
                }
                continue;
            }
            self.worker
                .send(Command::MarkAllNotificationsRead { account });
            live_sent += 1;
        }
        self.invalidate_combined_cache();
        if live_sent > 0 {
            self.set_status(tr("Marking all notifications read..."), false);
        } else {
            self.set_status(tr("All notifications are already read."), false);
        }
    }

    pub fn adapter_label(&self, kind: &ForgeKind) -> String {
        self.registry
            .get(kind)
            .map(|a| a.label().to_owned())
            .unwrap_or_else(|| kind.to_string())
    }

    pub fn adapter_default_host(&self) -> &'static str {
        self.adapter_default_host_for(&self.account_form.forge)
    }

    pub fn adapter_default_host_for(&self, kind: &ForgeKind) -> &'static str {
        self.registry
            .get(kind)
            .map(|adapter| adapter.default_host())
            .unwrap_or("")
    }

    /// True when `host` is the default host of a different registered adapter.
    pub fn host_belongs_to_other_forge(&self, kind: &ForgeKind, host: &str) -> Option<ForgeKind> {
        self.registry.kinds().into_iter().find_map(|candidate| {
            let candidate = ForgeKind::new(candidate);
            if &candidate == kind {
                return None;
            }
            (self.adapter_default_host_for(&candidate) == host).then_some(candidate)
        })
    }

    pub fn adapter_capabilities(&self, kind: &ForgeKind) -> ForgeCapabilities {
        self.registry
            .get(kind)
            .map(|a| a.capabilities())
            .unwrap_or_default()
    }

    fn drain_events(&mut self, ctx: &egui::Context) {
        for event in self.worker.drain() {
            match event {
                Event::AccountVerified(result) => {
                    let via_oauth = self.account_form.oauth_pending;
                    self.account_form.oauth_pending = false;
                    self.account_form.device_code = None;
                    self.account_form.oauth_url = None;
                    match result {
                        Ok(account) => {
                            self.account_form.token.clear();
                            self.account_form.token_visible = false;
                            if !self.config.accounts.iter().any(|a| a.id == account.id) {
                                self.config.accounts.push(account.clone());
                                self.invalidate_combined_cache();
                                self.save_config();
                            }
                            self.set_status(
                                tr_fmt!("Connected to {} as @{}", account.forge, account.username),
                                false,
                            );
                            self.account_errors.remove(&account.id);
                            self.refresh_account(&account);
                        }
                        Err(err) => {
                            let prefix = if via_oauth {
                                "Sign-in failed"
                            } else {
                                "Verification failed"
                            };
                            self.set_status(tr_fmt!("{}: {}", prefix, err), true);
                        }
                    }
                }
                Event::OAuthTokenRefreshed {
                    account_id,
                    expires_at,
                    result,
                } => match result {
                    Ok(()) => {
                        let account = self
                            .config
                            .accounts
                            .iter_mut()
                            .find(|account| account.id == account_id)
                            .map(|account| {
                                account.oauth_expires_at = expires_at;
                                account.clone()
                            });
                        self.save_config();
                        match account {
                            Some(account) => self.refresh_account(&account),
                            None => self.loading.retain(|id| id != &account_id),
                        }
                    }
                    Err(err) => {
                        self.loading.retain(|id| id != &account_id);
                        if let Some(account) = self
                            .config
                            .accounts
                            .iter_mut()
                            .find(|account| account.id == account_id)
                        {
                            // Stop retrying automatically until the user reconnects.
                            account.oauth_expires_at = None;
                        }
                        self.save_config();
                        self.set_status(tr_fmt!("OAuth token refresh failed: {}", err), true);
                    }
                },
                Event::DeviceCodeReady(info) => {
                    self.set_status(
                        tr_fmt!("Enter code {} at {}", info.user_code, info.verification_uri),
                        false,
                    );
                    let _ = open::that(&info.verification_uri);
                    self.account_form.device_code = Some(info);
                }
                Event::OAuthUrlReady { url } => {
                    if let Err(err) = open::that(&url) {
                        self.set_status(
                            tr_fmt!("Open this URL in your browser: {} ({})", url, err),
                            true,
                        );
                    } else {
                        self.set_status(
                            "Browser opened. Finish authorization there, then return here.",
                            false,
                        );
                    }
                    self.account_form.oauth_url = Some(url);
                }
                Event::AccountRechecked { account_id, result } => {
                    self.account_form.checking.retain(|id| id != &account_id);
                    match result {
                        Ok(updated) => {
                            if let Some(slot) = self
                                .config
                                .accounts
                                .iter_mut()
                                .find(|account| account.id == account_id)
                            {
                                *slot = updated.clone();
                            }
                            self.account_form.check_errors.remove(&account_id);
                            self.save_config();
                            self.invalidate_combined_cache();
                            self.ensure_avatar(updated.avatar_url.as_deref());
                            self.set_status(
                                tr_fmt!("Token is valid for @{}", updated.username),
                                false,
                            );
                        }
                        Err(err) => {
                            self.account_form
                                .check_errors
                                .insert(account_id, err.clone());
                            self.set_status(tr_fmt!("Token check failed: {}", err), true);
                        }
                    }
                }
                Event::WorkspaceCacheLoaded {
                    account_id,
                    workspace,
                } => {
                    if let Some(workspace) = workspace
                        && !self.workspaces.contains_key(&account_id)
                    {
                        self.workspaces.insert(account_id, workspace);
                        self.invalidate_combined_cache();
                    }
                }
                Event::WorkspaceLoaded { account_id, result } => {
                    self.loading.retain(|id| id != &account_id);
                    match result {
                        Ok(ws) => {
                            let repo_count = ws.repos.len();
                            let warning = ws.warnings.first().cloned();
                            let previous_unread = self.workspaces.get(&account_id).map(|old| {
                                old.notifications.iter().filter(|note| note.unread).count()
                            });
                            let new_unread =
                                ws.notifications.iter().filter(|note| note.unread).count();
                            let latest_unread = ws
                                .notifications
                                .iter()
                                .filter(|note| note.unread)
                                .max_by_key(|note| note.updated_at)
                                .cloned();
                            self.account_errors.remove(&account_id);
                            self.workspaces.insert(account_id.clone(), ws);
                            self.invalidate_combined_cache();
                            if self.config.desktop_notifications
                                && previous_unread.is_some_and(|old| new_unread > old)
                            {
                                match latest_unread {
                                    Some(note) => notify_desktop_action(
                                        tr_fmt!("{} · {}", note.repo_full_name, note.subject_title),
                                        note.html_url.clone(),
                                        account_id.clone(),
                                        note.id.clone(),
                                        self.notification_actions_tx.clone(),
                                    ),
                                    None => {
                                        notify_desktop(&tr_fmt!(
                                            "{} unread notifications",
                                            new_unread
                                        ));
                                    }
                                }
                            }
                            match warning {
                                Some(warning) => self.set_status(
                                    tr_fmt!("Synced {} repositories; {}", repo_count, warning),
                                    true,
                                ),
                                None => self.set_status(
                                    tr_fmt!("Synced {} repositories.", repo_count),
                                    false,
                                ),
                            }
                        }
                        Err(err) => {
                            self.account_errors.insert(account_id, err.clone());
                            self.set_status(tr_fmt!("Sync failed: {}", err), true);
                        }
                    }
                }
                Event::IssuesLoaded { key, result } => {
                    self.apply_issues_loaded(key, result);
                }
                Event::IssuesPageLoaded { key, page, result } => {
                    self.apply_issues_page(key, page, result);
                }
                Event::PullRequestsLoaded { key, result } => {
                    self.apply_pulls_loaded(key, result);
                }
                Event::PullRequestsPageLoaded { key, page, result } => {
                    self.apply_pulls_page(key, page, result);
                }
                Event::CommentsLoaded { key, result } => {
                    self.apply_comments_loaded(key, result);
                }
                Event::CommentCreated { key, result } => {
                    self.apply_comment_created(key, result);
                }
                Event::CommentDeleted {
                    key,
                    comment_id,
                    result,
                } => {
                    self.apply_comment_deleted(key, comment_id, result);
                }
                Event::CommentUpdated { key, result } => {
                    self.apply_comment_updated(key, result);
                }
                Event::CommentReactionsLoaded {
                    key,
                    comment_id,
                    result,
                } => {
                    self.apply_comment_reactions_loaded(key, comment_id, result);
                }
                Event::CommentReactionToggled {
                    key,
                    comment_id,
                    content,
                    active,
                    result,
                } => {
                    self.apply_comment_reaction_toggled(key, comment_id, content, active, result);
                }
                Event::PullReviewersLoaded { key, result } => {
                    self.apply_pull_reviewers_loaded(key, result);
                }
                Event::PullReviewersUpdated {
                    key,
                    add,
                    remove,
                    result,
                } => {
                    self.apply_pull_reviewers_updated(key, add, remove, result);
                }
                Event::LabelsLoaded { key, result } => {
                    self.apply_labels_loaded(key, result);
                }
                Event::LabelsUpdated {
                    key,
                    number,
                    labels,
                    is_pull,
                    result,
                } => {
                    self.apply_labels_updated(key, number, labels, is_pull, result);
                }
                Event::AssigneesLoaded { key, result } => {
                    self.apply_assignees_loaded(key, result);
                }
                Event::MilestonesLoaded { key, result } => {
                    self.apply_milestones_loaded(key, result);
                }
                Event::AssigneesUpdated {
                    key,
                    number,
                    assignees,
                    is_pull,
                    result,
                } => {
                    self.apply_assignees_updated(key, number, assignees, is_pull, result);
                }
                Event::MilestoneUpdated {
                    key,
                    number,
                    milestone,
                    is_pull,
                    result,
                } => {
                    self.apply_milestone_updated(key, number, milestone, is_pull, result);
                }
                Event::ReviewsLoaded { key, result } => {
                    self.apply_reviews_loaded(key, result);
                }
                Event::ReviewSubmitted {
                    key,
                    number,
                    result,
                } => {
                    self.apply_review_submitted(key, number, result);
                }
                Event::IssueUpdated {
                    key,
                    number,
                    result,
                } => {
                    self.apply_issue_updated(key, number, result);
                }
                Event::PullRequestUpdated {
                    key,
                    number,
                    result,
                } => {
                    self.apply_pull_request_updated(key, number, result);
                }
                Event::PullRequestMerged {
                    key,
                    number,
                    result,
                } => {
                    self.apply_pull_request_merged(key, number, result);
                }
                Event::IssueCreated(result) => match result {
                    Ok(issue) => {
                        self.created_items
                            .push(compose::CreatedItem::Issue(issue.clone()));
                        self.compose.title.clear();
                        self.compose.body.clear();
                        self.compose.preview = false;
                        self.config.ui.compose_draft = None;
                        self.save_config();
                        self.set_status(tr_fmt!("Issue #{} created.", issue.number), false);
                    }
                    Err(err) => self.set_status(tr_fmt!("Failed to create issue: {}", err), true),
                },
                Event::PullRequestCreated(result) => match result {
                    Ok(pr) => {
                        self.created_items
                            .push(compose::CreatedItem::PullRequest(pr.clone()));
                        self.compose.title.clear();
                        self.compose.body.clear();
                        self.compose.preview = false;
                        self.config.ui.compose_draft = None;
                        self.save_config();
                        self.set_status(tr_fmt!("Pull request #{} created.", pr.number), false);
                    }
                    Err(err) => self.set_status(tr_fmt!("Failed to create PR: {}", err), true),
                },
                Event::LocalRepoProbed(result) => {
                    self.compose.probing_local = false;
                    if let Err(err) = &result {
                        self.set_status(tr_fmt!("Local git: {}", err), true);
                    }
                    self.compose.local_probe = Some(result);
                }
                Event::UserLoaded { key, result } => {
                    self.apply_user_loaded(key, result);
                }
                Event::OwnerProfileLoaded {
                    account_id,
                    username,
                    result,
                } => {
                    self.apply_owner_profile(account_id, username, result);
                }
                Event::RepoOverviewLoaded {
                    key,
                    branch,
                    path,
                    result,
                } => {
                    self.apply_repo_overview(key, branch, path, result);
                }
                Event::RepoEntryCommitsLoaded {
                    key,
                    branch,
                    path,
                    result,
                } => {
                    self.apply_repo_entry_commits(key, branch, path, result);
                }
                Event::RepoFileLoaded {
                    key,
                    branch,
                    path,
                    result,
                } => {
                    self.apply_repo_file(key, branch, path, result);
                }
                Event::CommitDetailLoaded { key, sha, result } => {
                    self.apply_commit_detail(key, sha, result);
                }
                Event::CommitsLoaded {
                    key,
                    branch,
                    page,
                    result,
                } => {
                    self.apply_commits_loaded(key, branch, page, result);
                }
                Event::RepoLanguagesLoaded { key, result } => {
                    self.apply_repo_languages(key, result);
                }
                Event::RepoCommitCountLoaded {
                    key,
                    branch,
                    result,
                } => {
                    self.apply_repo_commit_count(key, branch, result);
                }
                Event::RepoDetailsLoaded {
                    account_id,
                    repo,
                    result,
                } => {
                    self.apply_repo_details(account_id, repo, result);
                }
                Event::ReleasesLoaded { key, result } => {
                    self.apply_repo_releases(key, result);
                }
                Event::TagsLoaded { key, result } => {
                    self.apply_repo_tags(key, result);
                }
                Event::CommitChecksLoaded { key, result } => {
                    self.apply_commit_checks(key, result);
                }
                Event::LatestCommitLoaded {
                    account_id,
                    repo,
                    result,
                } => {
                    self.apply_latest_commit(account_id, repo, result);
                }
                Event::ReleaseAssetProgress {
                    id,
                    downloaded,
                    total,
                } => {
                    if let Some(entry) = self.downloads.iter_mut().find(|entry| entry.id == id)
                        && matches!(entry.status, DownloadStatus::Downloading { .. })
                    {
                        let now = Instant::now();
                        let elapsed = now.duration_since(entry.last_progress).as_secs_f64();
                        if downloaded > entry.last_bytes && elapsed > 0.02 {
                            entry.speed_bps = (downloaded - entry.last_bytes) as f64 / elapsed;
                            entry.last_progress = now;
                            entry.last_bytes = downloaded;
                        }
                        entry.status = DownloadStatus::Downloading { downloaded, total };
                    }
                }
                Event::DownloadPaused {
                    id,
                    path,
                    downloaded,
                    total,
                } => {
                    let mut drop_partial = false;
                    if let Some(entry) = self.downloads.iter_mut().find(|entry| entry.id == id) {
                        if matches!(entry.status, DownloadStatus::Downloading { .. }) {
                            entry.status = DownloadStatus::Paused { downloaded, total };
                            entry.partial_path = Some(path);
                            entry.pause_requested = false;
                            entry.speed_bps = 0.0;
                        } else {
                            drop_partial = true;
                        }
                    }
                    if drop_partial {
                        self.worker.send(Command::CancelDownload {
                            id,
                            partial_path: self
                                .downloads
                                .iter()
                                .find(|entry| entry.id == id)
                                .and_then(|entry| entry.partial_path.clone()),
                        });
                    }
                    self.persist_downloads();
                }
                Event::Noop => {}
                Event::DownloadsLoaded { items } => {
                    self.apply_downloads_loaded(items);
                }
                Event::LocalGitDone { result, info } => {
                    self.apply_local_git_done(result, info);
                }
                Event::LocalGitStatusLoaded { result } => {
                    self.apply_local_git_status(result);
                }
                Event::LocalGitDiffLoaded { staged, result } => {
                    self.apply_local_git_diff(staged, result);
                }
                Event::LocalGitBranchesLoaded { path, result } => {
                    self.apply_local_git_branches(path, result);
                }
                Event::LocalGitLogLoaded { path, result } => {
                    self.apply_local_git_log(path, result);
                }
                Event::LocalGitCommitDiffLoaded { sha, result } => {
                    self.apply_local_git_commit_diff(sha, result);
                }
                Event::RepoFileUpdated { key, path, result } => {
                    self.apply_repo_file_updated(key, path, result);
                }
                Event::GlobalSearchLoaded {
                    query,
                    hits,
                    errors,
                } => {
                    self.apply_global_search(query, hits, errors);
                }
                Event::CheckLogsLoaded { key, result } => {
                    self.apply_check_logs(key, result);
                }
                Event::PullJobsLoaded { key, result } => {
                    self.apply_pull_jobs(key, result);
                }
                Event::CiActionDone { key, result } => {
                    self.apply_ci_action(key, result);
                }
                Event::DownloadCancelled { id } => {
                    if let Some(entry) = self.downloads.iter_mut().find(|entry| entry.id == id)
                        && matches!(
                            entry.status,
                            DownloadStatus::Downloading { .. } | DownloadStatus::Paused { .. }
                        )
                    {
                        entry.status = DownloadStatus::Cancelled;
                        entry.partial_path = None;
                        entry.pause_requested = false;
                    }
                    self.persist_downloads();
                }
                Event::ReleaseAssetDownloaded {
                    id,
                    filename,
                    result,
                } => {
                    match result {
                        Ok(path) => {
                            if let Some(entry) =
                                self.downloads.iter_mut().find(|entry| entry.id == id)
                            {
                                let bytes = match entry.status {
                                    DownloadStatus::Downloading { downloaded, .. } => downloaded,
                                    DownloadStatus::Paused { downloaded, .. } => downloaded,
                                    _ => 0,
                                };
                                entry.status = DownloadStatus::Done {
                                    path: path.clone(),
                                    bytes,
                                };
                                entry.partial_path = None;
                                entry.pause_requested = false;
                            }
                            self.set_status(tr_fmt!("Saved {} to {}", filename, path), false);
                        }
                        Err(err) => {
                            if let Some(entry) =
                                self.downloads.iter_mut().find(|entry| entry.id == id)
                                && !matches!(entry.status, DownloadStatus::Cancelled)
                            {
                                entry.status = DownloadStatus::Failed { error: err.clone() };
                                entry.partial_path = None;
                                entry.pause_requested = false;
                            }
                            if err != "Download cancelled." {
                                self.set_status(
                                    tr_fmt!("Failed to download {}: {}", filename, err),
                                    true,
                                );
                            }
                        }
                    }
                    self.persist_downloads();
                }
                Event::RepoFileRawLoaded {
                    key,
                    branch,
                    path,
                    result,
                } => {
                    self.apply_repo_file_raw(ctx, key, branch, path, result);
                }
                Event::FileHistoryLoaded { key, path, result } => {
                    self.apply_file_history(key, path, result);
                }
                Event::PullCommitsLoaded {
                    key,
                    number,
                    result,
                } => {
                    self.apply_pull_commits(key, number, result);
                }
                Event::PullFilesLoaded {
                    key,
                    number,
                    result,
                } => {
                    self.apply_pull_files(key, number, result);
                }
                Event::PullChecksLoaded {
                    key,
                    number,
                    result,
                } => {
                    self.apply_pull_checks(key, number, result);
                }
                Event::ReviewThreadsLoaded {
                    key,
                    number,
                    result,
                } => {
                    self.apply_review_threads(key, number, result);
                }
                Event::ReviewThreadResolved {
                    key,
                    number: _,
                    thread_id,
                    resolved,
                    result,
                } => {
                    self.apply_review_thread_resolved(key, thread_id, resolved, result);
                }
                Event::ReviewThreadReplied { key, result } => {
                    self.apply_thread_reply(key, result);
                }
                Event::ReviewCommentEdited { key, result } => {
                    self.apply_thread_comment_edit(key, result);
                }
                Event::ReactionsLoaded { key, result } => {
                    self.apply_reactions_loaded(key, result);
                }
                Event::ReactionToggled { key, result } => {
                    self.apply_reaction_toggled(key, result);
                }
                Event::SubscriptionLoaded { key, result } => {
                    self.apply_subscription_loaded(key, result);
                }
                Event::SubscriptionUpdated {
                    key,
                    subscribed,
                    result,
                } => {
                    self.apply_subscription_updated(key, subscribed, result);
                }
                Event::TimelineLoaded {
                    key,
                    number,
                    result,
                } => {
                    self.apply_timeline(key, number, result);
                }
                Event::RepoFlagsLoaded { key, result } => {
                    self.apply_repo_flags(key, result);
                }
                Event::RepoStarred {
                    key,
                    starred,
                    result,
                } => {
                    self.apply_repo_starred(key, starred, result);
                }
                Event::RepoWatched {
                    key,
                    watched,
                    result,
                } => {
                    self.apply_repo_watched(key, watched, result);
                }
                Event::RepoForked {
                    account_id,
                    repo,
                    result,
                } => {
                    self.apply_repo_forked(account_id, repo, result);
                }
                Event::RepoCreated { account_id, result } => {
                    self.apply_repo_created(account_id, result);
                }
                Event::RepoOwnersLoaded { account_id, result } => {
                    self.apply_repo_owners(account_id, result);
                }
                Event::RepoSettingsUpdated {
                    account_id,
                    repo,
                    result,
                } => {
                    self.apply_repo_settings_updated(account_id, repo, result);
                }
                Event::UpdateChecked { result } => {
                    self.apply_update_checked(result);
                }
                Event::UpdateInstalled { result } => {
                    self.apply_update_installed(result);
                }
                Event::RepoDeleted {
                    account_id,
                    repo,
                    result,
                } => {
                    self.apply_repo_deleted_event(account_id, repo, result);
                }
                Event::ReleaseMutated { key, result } => {
                    self.apply_release_mutated(key, result);
                }
                Event::AvatarLoaded { url, result } => {
                    self.apply_avatar_loaded(ctx, url, result);
                }
                Event::NotificationMarked {
                    result: Err(err), ..
                } => self.set_status(tr_fmt!("Failed to mark notification read: {}", err), true),
                Event::NotificationMarked { .. } => {}
                Event::AllNotificationsMarked { account_id, result } => match result {
                    Ok(()) => {
                        if let Some(workspace) = self.workspaces.get_mut(&account_id) {
                            for note in &mut workspace.notifications {
                                note.unread = false;
                            }
                        }
                        self.invalidate_combined_cache();
                        self.set_status(tr("All notifications marked read."), false);
                    }
                    Err(err) => {
                        self.set_status(tr_fmt!("Failed to mark notifications read: {}", err), true)
                    }
                },
                Event::AccountDeleted {
                    result: Err(err), ..
                } => self.set_status(tr_fmt!("Failed to remove token: {}", err), true),
                Event::AccountDeleted { .. } => {
                    self.set_status(tr("Account removed."), false);
                }
            }
            self.pump_download_queue();
        }
    }
}

impl eframe::App for JigitApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.avatars.begin_frame();
        self.drain_events(ui.ctx());
        for action in self.tray.take_actions() {
            self.handle_tray_action(ui.ctx(), action);
        }
        while let Ok(action) = self.notification_actions_rx.try_recv() {
            match action {
                NotificationAction::Open {
                    account_id,
                    notification_id,
                    url,
                } => {
                    let note = self
                        .workspaces
                        .get(&account_id)
                        .and_then(|workspace| {
                            workspace
                                .notifications
                                .iter()
                                .find(|note| note.id == notification_id)
                        })
                        .cloned();
                    let handled = note
                        .as_ref()
                        .is_some_and(|note| notifications::open_notification_in_app(self, note));
                    if !handled {
                        self.mark_notification_read(&account_id, &notification_id);
                        let _ = open::that(url);
                    }
                }
                NotificationAction::MarkRead {
                    account_id,
                    notification_id,
                } => {
                    self.mark_notification_read(&account_id, &notification_id);
                }
            }
        }
        if ui.ctx().input(|input| input.viewport().close_requested())
            && !self.quitting_via_tray
            && self.config.close_to_tray
            && self.tray.is_active()
        {
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::CancelClose);
            // winit's `set_visible(false)` is a no-op on Wayland; minimizing
            // asks the compositor to hide the window while the tray stays.
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::Visible(false));
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
        let unread = self.unread_notification_count();
        if self.last_tray_unread != Some(unread) {
            self.tray.set_unread(unread);
            self.last_tray_unread = Some(unread);
        }
        let title = if unread > 0 {
            format!("jigit ({unread})")
        } else {
            "jigit".to_owned()
        };
        if self.last_window_title != title {
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.last_window_title = title;
        }
        let zoom = self.config.ui_zoom.clamp(0.7, 1.6);
        if (self.applied_zoom - zoom).abs() > 0.001 {
            ui.ctx().set_zoom_factor(zoom);
            self.applied_zoom = zoom;
        }
        let scroll_speed = self.config.scroll_speed.clamp(25.0, 200.0);
        if (self.applied_scroll_speed - scroll_speed).abs() > 0.01 {
            ui.ctx().options_mut(|options| {
                options.input_options.line_scroll_speed = scroll_speed;
            });
            self.applied_scroll_speed = scroll_speed;
        }
        let effective_theme = if self.config.follow_system_theme {
            match ui.ctx().system_theme() {
                Some(egui::Theme::Dark) => ThemeMode::Dark,
                Some(egui::Theme::Light) => ThemeMode::Light,
                None => self.config.theme,
            }
        } else {
            self.config.theme
        };
        let accent = self.config.accent;
        let font_scale = self.config.font_scale.clamp(0.8, 1.3);
        let density = self.config.density;
        if self.applied_theme != effective_theme
            || self.applied_accent != accent
            || (self.applied_font_scale - font_scale).abs() > 0.001
            || self.applied_density != density
        {
            theme::install(ui.ctx(), effective_theme, accent, font_scale, density);
            self.applied_theme = effective_theme;
            self.applied_accent = accent;
            self.applied_font_scale = font_scale;
            self.applied_density = density;
        }
        let mut p = Palette::for_mode(effective_theme);
        p.apply_accent(effective_theme, accent);
        if let Some(rgb) = self.config.ui.sidebar_color {
            p.apply_sidebar_rgb(rgb);
        }

        // First launch: no connected accounts and no demo workspace yet.
        if self.config.accounts.is_empty() && !self.config.demo_enabled {
            self.render_onboarding(ui, &p);
            return;
        }

        if self.view != View::Dashboard && !self.dashboard_overviews.is_empty() {
            self.dashboard_overviews.clear();
        }
        if self.view == View::Notifications {
            notifications::handle_keys(self, ui.ctx());
        } else if self.view == View::Issues {
            items::handle_keys(self, ui.ctx(), false);
        } else if self.view == View::PullRequests {
            items::handle_keys(self, ui.ctx(), true);
        } else if self.view == View::Repository {
            repository::handle_list_keys(self, ui.ctx());
        }
        self.handle_vim_mode(ui.ctx());
        self.handle_shortcuts(ui.ctx());
        self.maybe_auto_refresh(ui.ctx());
        self.render_sidebar(ui, &p);
        self.render_main(ui, &p);
        palette::show(self, ui.ctx());
        help::show(self, ui.ctx());
    }

    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        let now = Instant::now();
        let mut line_events = 0u32;
        let mut point_delta = 0.0f32;
        for event in &raw_input.events {
            if let egui::Event::MouseWheel { unit, delta, .. } = event {
                match unit {
                    egui::MouseWheelUnit::Line => line_events += 1,
                    egui::MouseWheelUnit::Point => point_delta += delta.x.abs() + delta.y.abs(),
                    _ => {}
                }
            }
        }
        let gap = self.last_scroll_time.map(|time| now.duration_since(time));
        if line_events == 0 && point_delta == 0.0 {
            if gap.is_some_and(|gap| gap > Duration::from_millis(220)) {
                self.scroll_velocity = 0.0;
                self.wheel_streak = 0;
                self.last_scroll_time = None;
            }
            return;
        }
        let dt = gap
            .map(|gap| gap.as_secs_f32().clamp(0.004, 0.1))
            .unwrap_or(0.016);
        if gap.is_some_and(|gap| gap > Duration::from_millis(180)) {
            self.scroll_velocity = 0.0;
            self.wheel_streak = 0;
        }
        let mut acceleration = 1.0f32;
        if self.config.scroll_acceleration {
            if line_events > 0 {
                self.wheel_streak = self.wheel_streak.saturating_add(line_events);
                let extra = self.wheel_streak.saturating_sub(1) as f32;
                acceleration = (1.0 + extra * 0.18).min(2.5);
            }
            if point_delta > 0.0 {
                let instantaneous = point_delta / dt;
                self.scroll_velocity = self.scroll_velocity * 0.6 + instantaneous * 0.4;
                let boost = (self.scroll_velocity / 2200.0).clamp(0.0, 1.0);
                acceleration = acceleration.max(1.0 + boost);
            }
        }
        self.last_scroll_time = Some(now);
        let point_factor = (self.config.scroll_speed / crate::storage::DEFAULT_SCROLL_SPEED)
            .clamp(0.25, 4.0)
            * acceleration;
        scale_wheel_scroll(&mut raw_input.events, point_factor, acceleration);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.tray.shutdown();
        self.persist_ui_prefs();
    }
}

impl JigitApp {
    fn handle_tray_action(&mut self, ctx: &egui::Context, action: crate::tray::TrayAction) {
        use crate::tray::TrayAction;
        let show_window = |ctx: &egui::Context| {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        };
        match action {
            TrayAction::Show => show_window(ctx),
            TrayAction::Refresh => {
                show_window(ctx);
                self.refresh_all();
            }
            TrayAction::MarkAllRead => {
                self.mark_all_notifications_read();
            }
            TrayAction::OpenNotifications => {
                show_window(ctx);
                self.set_view(View::Notifications);
            }
            TrayAction::OpenDownloads => {
                show_window(ctx);
                self.set_view(View::Downloads);
            }
            TrayAction::OpenSettings => {
                show_window(ctx);
                self.set_view(View::Settings);
            }
            TrayAction::Quit => {
                self.quitting_via_tray = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    fn render_onboarding(&mut self, ui: &mut egui::Ui, p: &Palette) {
        egui::CentralPanel::default()
            .frame(egui::Frame::default().fill(p.canvas))
            .show(ui, |ui| {
                if self.onboarding_form_open {
                    ui.horizontal(|ui| {
                        if ui.add(theme::subtle_button(p, tr("Back"))).clicked() {
                            self.onboarding_form_open = false;
                        }
                        ui.label(
                            RichText::new(tr("Connect an account"))
                                .strong()
                                .color(p.text),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add(theme::subtle_button(p, tr("Use demo workspace")))
                                .clicked()
                            {
                                self.enable_demo();
                            }
                        });
                    });
                    ui.add_space(8.0);
                    egui::ScrollArea::vertical()
                        .id_salt("onboarding_scroll")
                        .show(ui, |ui| {
                            ui.set_max_width(760.0);
                            accounts::show(self, ui, p);
                        });
                    return;
                }
                ui.vertical_centered(|ui| {
                    ui.add_space((ui.available_height() * 0.2).max(36.0));
                    widgets::logo(ui, p, 64.0);
                    ui.add_space(14.0);
                    ui.label(RichText::new(tr("jigit")).size(32.0).strong().color(p.text));
                    ui.label(
                        RichText::new(tr("One desktop client for GitHub and Codeberg."))
                            .color(p.muted),
                    );
                    ui.add_space(28.0);
                    let width = (ui.available_width() - 80.0).clamp(320.0, 760.0);
                    let button = ui.add_sized(
                        [width, 92.0],
                        theme::primary_button(
                            p,
                            RichText::new(tr("+ Add account")).size(24.0).strong(),
                        ),
                    );
                    if button.clicked() {
                        self.onboarding_form_open = true;
                    }
                    ui.add_space(14.0);
                    if ui
                        .add(theme::subtle_button(
                            p,
                            "Explore the offline demo workspace",
                        ))
                        .clicked()
                    {
                        self.enable_demo();
                    }
                    ui.add_space(10.0);
                    ui.label(
                        RichText::new(
                            "Tokens are stored in your OS keyring, never in accounts.json.",
                        )
                        .small()
                        .color(p.muted),
                    );
                });
            });
    }

    fn render_sidebar(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let unread = self.unread_notification_count();
        let accounts = self.all_accounts();
        let active_account = self.config.ui.active_account.clone();
        for account in &accounts {
            self.ensure_avatar(account.avatar_url.as_deref());
        }
        let active = accounts
            .iter()
            .find(|account| Some(account.id.as_str()) == active_account.as_deref());
        let width = self.config.ui.sidebar_width.clamp(56.0, 280.0);
        let expanded = width >= 140.0;
        let margin = if expanded { 12 } else { 8 };

        let panel = egui::Panel::left("jigit_sidebar")
            .resizable(false)
            .exact_size(width)
            .frame(
                egui::Frame::default()
                    .fill(p.sidebar)
                    .inner_margin(egui::Margin::symmetric(margin, 12)),
            )
            .show(ui, |ui| {
                let switcher_text = active
                    .map(|account| account.label())
                    .unwrap_or_else(|| tr("All accounts").to_owned());
                let texture = active
                    .map(|account| self.avatar_texture(account.avatar_url.as_deref()))
                    .unwrap_or(None);
                let role_status = active
                    .filter(|account| self.loading.contains(&account.id))
                    .map(|_| p.gold)
                    .or_else(|| {
                        active
                            .filter(|account| self.account_errors.contains_key(&account.id))
                            .map(|_| p.danger)
                    });
                let switcher = account_switcher(
                    ui,
                    p,
                    &switcher_text,
                    active,
                    texture.as_ref(),
                    role_status,
                    expanded,
                );
                egui::Popup::menu(&switcher).show(|ui| {
                    ui.set_width(200.0);
                    icons::menu_heading(ui, p, tr("Accounts"));
                    if icons::menu_item(ui, p, icons::Icon::User, tr("All accounts")) {
                        self.set_active_account(None);
                        ui.close();
                    }
                    for account in accounts.iter().rev() {
                        let selected = active_account.as_deref() == Some(account.id.as_str());
                        let label = if selected {
                            tr_fmt!("{} (current)", account.label())
                        } else {
                            account.label().to_owned()
                        };
                        if icons::menu_item_with_hint(
                            ui,
                            p,
                            icons::Icon::User,
                            &label,
                            &account.host,
                        ) {
                            self.set_active_account(Some(account.id.clone()));
                            ui.close();
                        }
                    }
                    ui.separator();
                    if icons::menu_item(ui, p, icons::Icon::User, tr("Manage accounts")) {
                        self.set_view(View::Accounts);
                        ui.close();
                    }
                    if icons::menu_item(ui, p, icons::Icon::Keyboard, tr("Keyboard shortcuts")) {
                        self.show_shortcuts = true;
                        ui.close();
                    }
                });
                if expanded {
                    ui.add_space(6.0);
                    ui.separator();
                    ui.add_space(4.0);
                } else {
                    ui.add_space(4.0);
                }

                nav_item_with_icon(
                    ui,
                    p,
                    icons::Icon::Dashboard,
                    "Dashboard",
                    self.view == View::Dashboard,
                    None,
                    expanded,
                    || self.set_view(View::Dashboard),
                );
                nav_item_with_icon(
                    ui,
                    p,
                    icons::Icon::Repository,
                    "Repositories",
                    matches!(self.view, View::Repositories | View::Repository),
                    None,
                    expanded,
                    || self.set_view(View::Repositories),
                );
                nav_item_with_icon(
                    ui,
                    p,
                    icons::Icon::Issues,
                    "Issues",
                    self.view == View::Issues,
                    None,
                    expanded,
                    || self.set_view(View::Issues),
                );
                nav_item_with_icon(
                    ui,
                    p,
                    icons::Icon::PullRequest,
                    "Pull requests",
                    self.view == View::PullRequests,
                    None,
                    expanded,
                    || self.set_view(View::PullRequests),
                );
                nav_item_with_icon(
                    ui,
                    p,
                    icons::Icon::Bell,
                    "Notifications",
                    self.view == View::Notifications,
                    (unread > 0).then(|| unread.to_string()),
                    expanded,
                    || self.set_view(View::Notifications),
                );

                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    let expanded_now = self.config.ui.sidebar_width >= 140.0;
                    nav_item_with_icon(
                        ui,
                        p,
                        if expanded_now {
                            icons::Icon::ChevronLeft
                        } else {
                            icons::Icon::ChevronRight
                        },
                        if expanded_now {
                            "Collapse sidebar"
                        } else {
                            "Expand sidebar"
                        },
                        false,
                        None,
                        expanded_now,
                        || {
                            self.config.ui.sidebar_width = if expanded_now { 64.0 } else { 212.0 };
                            self.persist_ui_prefs();
                        },
                    );
                    nav_item_with_icon(
                        ui,
                        p,
                        icons::Icon::Settings,
                        "Settings",
                        self.view == View::Settings,
                        None,
                        expanded,
                        || self.set_view(View::Settings),
                    );
                    let active_downloads = self
                        .downloads
                        .iter()
                        .filter(|entry| matches!(entry.status, DownloadStatus::Downloading { .. }))
                        .count();
                    nav_item_with_icon(
                        ui,
                        p,
                        icons::Icon::Download,
                        "Downloads",
                        self.view == View::Downloads,
                        (active_downloads > 0).then(|| active_downloads.to_string()),
                        expanded,
                        || self.set_view(View::Downloads),
                    );
                    nav_item_with_icon(
                        ui,
                        p,
                        icons::Icon::History,
                        "Last updates",
                        self.view == View::LastUpdates,
                        None,
                        expanded,
                        || self.set_view(View::LastUpdates),
                    );
                    ui.add_space(4.0);
                    ui.separator();
                });
            });
        let rect = panel.response.rect;
        let resize_rect = egui::Rect::from_min_max(
            egui::pos2(rect.right() - 3.0, rect.top()),
            egui::pos2(rect.right() + 3.0, rect.bottom()),
        );
        let resize = ui.interact(
            resize_rect,
            ui.scope_id().with("sidebar_resize_handle"),
            egui::Sense::drag(),
        );
        if resize.hovered() || resize.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            let painter = ui.ctx().layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                ui.scope_id().with("sidebar_resize_line"),
            ));
            painter.line_segment(
                [
                    egui::pos2(rect.right(), rect.top()),
                    egui::pos2(rect.right(), rect.bottom()),
                ],
                egui::Stroke::new(2.0, p.brand),
            );
        }
        if resize.dragged()
            && let Some(pointer) = ui.ctx().pointer_interact_pos()
        {
            let new_width = (pointer.x + 4.0).clamp(56.0, 280.0);
            if (new_width - self.config.ui.sidebar_width).abs() > 0.5 {
                self.config.ui.sidebar_width = new_width;
            }
        }
        if resize.drag_stopped() {
            self.persist_ui_prefs();
        }
    }

    fn render_main(&mut self, ui: &mut egui::Ui, p: &Palette) {
        egui::CentralPanel::default()
            .frame(egui::Frame::default().fill(p.canvas))
            .show(ui, |ui| {
                // Top bar.
                egui::Frame::default()
                    .fill(p.panel)
                    .inner_margin(egui::Margin::symmetric(20, 8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(self.view.label())
                                    .size(16.0)
                                    .strong()
                                    .color(p.text),
                            );

                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if self.focus_search {
                                        self.search_open = true;
                                    }
                                    let target = if self.search_open || !self.search.is_empty() {
                                        1.0
                                    } else {
                                        0.0
                                    };
                                    let anim = ui.ctx().animate_value_with_time(
                                        ui.make_persistent_id("top_search_expand"),
                                        target,
                                        0.18,
                                    );
                                    let eased = 1.0 - (1.0 - anim.clamp(0.0, 1.0)).powi(3);
                                    let search_button = icons::icon_toggle(
                                        ui,
                                        p,
                                        icons::Icon::Search,
                                        self.search_open,
                                        tr("Search (Ctrl+F)"),
                                    )
                                    .on_hover_text(tr(
                                        "Search repositories, issues, pull requests, code and users (Ctrl+F or /)",
                                    ));
                                    if search_button.clicked() {
                                        if self.search_open && self.search.trim().is_empty() {
                                            self.search_open = false;
                                            self.focus_search = false;
                                        } else {
                                            self.search_open = true;
                                            self.focus_search = true;
                                        }
                                    }
                                    if anim > 0.01 {
                                        let width = (280.0 * eased).max(1.0);
                                        let search = ui
                                            .add_sized(
                                                [width, 28.0],
                                                egui::TextEdit::singleline(&mut self.search)
                                                    .hint_text(tr("Search…"))
                                                    .clip_text(true),
                                            )
                                            .accessible_name(
                                                "Search repositories, issues, pull requests, code and users",
                                            )
                                            .on_hover_text(
                                                "Search repositories, issues, pull requests, code and users (Ctrl+F or /)",
                                            );
                                        if self.focus_search {
                                            search.request_focus();
                                            self.focus_search = false;
                                        }
                                        if search.has_focus()
                                            && ui
                                                .input(|input| input.key_pressed(egui::Key::Escape))
                                        {
                                            search.surrender_focus();
                                            if self.search.trim().is_empty() {
                                                self.search_open = false;
                                            }
                                        }
                                        let submitted = search.lost_focus()
                                            && ui
                                                .input(|input| input.key_pressed(egui::Key::Enter));
                                        if search.changed() {
                                            let query = self.search.trim().to_owned();
                                            if self.view == View::Search {
                                                if self.global_search.query != query {
                                                    self.global_search.searched = false;
                                                    self.global_search.hits.clear();
                                                    self.global_search.errors.clear();
                                                    self.global_search.query.clear();
                                                }
                                            } else if !self.try_open_repo_url(&query)
                                                && !self.search.is_empty()
                                                && self.view != View::Notifications
                                            {
                                                self.set_view(View::Repositories);
                                            }
                                        }
                                        if submitted {
                                            let query = self.search.trim().to_owned();
                                            if query.is_empty() {
                                            } else if crate::ui::repos::parse_repo_url(&query)
                                                .is_some()
                                            {
                                                self.try_open_repo_url(&query);
                                            } else {
                                                self.start_global_search();
                                                self.set_view(View::Search);
                                            }
                                        }
                                        if search.lost_focus() {
                                            self.persist_ui_prefs();
                                            if self.search.trim().is_empty() {
                                                self.search_open = false;
                                            }
                                        }
                                    }
                                    if icons::icon_button(
                                        ui,
                                        p,
                                        icons::Icon::Refresh,
                                        "Refresh all connected accounts (Ctrl+R or F5)",
                                    )
                                    .clicked()
                                    {
                                        self.refresh_all();
                                    }
                                    icons::menu_button(
                                        ui,
                                        p,
                                        icons::Icon::Plus,
                                        tr("Create"),
                                        |ui| {
                                            if icons::menu_item(
                                                ui,
                                                p,
                                                icons::Icon::Issues,
                                                tr("New issue"),
                                            ) {
                                                self.compose.mode = compose::ComposeMode::Issue;
                                                self.set_view(View::Compose);
                                                ui.close();
                                            }
                                            if icons::menu_item(
                                                ui,
                                                p,
                                                icons::Icon::PullRequest,
                                                tr("New pull request"),
                                            ) {
                                                self.compose.mode =
                                                    compose::ComposeMode::PullRequest;
                                                self.set_view(View::Compose);
                                                ui.close();
                                            }
                                            ui.separator();
                                            if icons::menu_item(
                                                ui,
                                                p,
                                                icons::Icon::Repository,
                                                tr("New repository"),
                                            ) {
                                                self.open_new_repository_form();
                                                ui.close();
                                            }
                                        },
                                    );
                                    if !self.loading.is_empty() {
                                        ui.spinner();
                                    }
                                },
                            );
                        });
                    });
                ui.painter().line_segment(
                    [
                        egui::pos2(ui.min_rect().left(), ui.min_rect().bottom()),
                        egui::pos2(ui.max_rect().right(), ui.min_rect().bottom()),
                    ],
                    egui::Stroke::new(1.0, p.border),
                );
                if !self.loading.is_empty() {
                    let time = ui.input(|input| input.time) as f32;
                    let phase = (time * 0.65).fract();
                    let width = ui.available_width();
                    let top = ui.min_rect().bottom() - 1.0;
                    let track = egui::Rect::from_min_size(
                        egui::pos2(ui.min_rect().left(), top),
                        egui::vec2(width, 2.0),
                    );
                    let head = width * 0.28;
                    let x = track.left() + (width + head) * phase - head;
                    let start = x.max(track.left());
                    let end = (x + head).min(track.right());
                    let painter = ui.painter();
                    painter.rect_filled(track, 0.0, p.border);
                    if end > start {
                        let bar = egui::Rect::from_min_max(
                            egui::pos2(start, top),
                            egui::pos2(end, top + 2.0),
                        );
                        painter.rect_filled(bar, 1.0, p.brand);
                    }
                    ui.ctx().request_repaint();
                }

                egui::ScrollArea::vertical()
                    .id_salt("main_scroll")
                    .show(ui, |ui| {
                        egui::Frame::default()
                            .inner_margin(egui::Margin::symmetric(28, 24))
                            .show(ui, |ui| {
                                let full_width = ui.available_width();
                                ui.set_min_width(full_width);
                                if let Some((message, is_error)) = &self.status {
                                    widgets::status_line(ui, p, message, *is_error);
                                    ui.add_space(10.0);
                                }
                                match self.view {
                                    View::Dashboard => dashboard::show(self, ui, p),
                                    View::Repositories => repos::show(self, ui, p),
                                    View::Repository => repository::show(self, ui, p),
                                    View::Issues => items::show_issues(self, ui, p),
                                    View::PullRequests => items::show_pull_requests(self, ui, p),
                                    View::Notifications => notifications::show(self, ui, p),
                                    View::LastUpdates => updates::show(self, ui, p),
                                    View::Downloads => downloads::show(self, ui, p),
                                    View::Compose => compose::show(self, ui, p),
                                    View::Accounts => accounts::show(self, ui, p),
                                    View::Settings => settings::show(self, ui, p),
                                    View::Owner => owner::show(self, ui, p),
                                    View::Search => search::show(self, ui, p),
                                }
                            });
                    });
            });
    }
}

pub(crate) fn lerp_color(a: egui::Color32, b: egui::Color32, t: f32) -> egui::Color32 {
    let t = t.clamp(0.0, 1.0);
    let lerp = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    egui::Color32::from_rgba_unmultiplied(
        lerp(a.r(), b.r()),
        lerp(a.g(), b.g()),
        lerp(a.b(), b.b()),
        lerp(a.a(), b.a()),
    )
}

fn account_switcher(
    ui: &mut egui::Ui,
    p: &Palette,
    label: &str,
    account: Option<&Account>,
    texture: Option<&egui::TextureHandle>,
    status: Option<egui::Color32>,
    expanded: bool,
) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 44.0), egui::Sense::click());
    let fill = if response.hovered() {
        p.sidebar_hover
    } else {
        p.sidebar
    };
    ui.painter().rect_filled(rect, 10.0, fill);
    let avatar_size = 28.0;
    let avatar_rect = if expanded {
        egui::Rect::from_min_size(
            egui::pos2(rect.left() + 6.0, rect.center().y - avatar_size / 2.0),
            egui::vec2(avatar_size, avatar_size),
        )
    } else {
        egui::Rect::from_center_size(rect.center(), egui::vec2(avatar_size, avatar_size))
    };
    if let Some(account) = account {
        avatars::paint_avatar(
            ui,
            avatar_rect,
            p,
            &account.initials(),
            &account.forge,
            texture,
            8.0,
            11.0,
        );
    } else {
        icons::paint(
            ui.painter(),
            avatar_rect.shrink(4.0),
            icons::Icon::User,
            p.sidebar_muted,
        );
    }
    if expanded {
        let painter = ui.painter();
        let text = fit_line(
            painter,
            label,
            egui::FontId::proportional(13.0),
            p.sidebar_text,
            (rect.width() - 64.0).max(40.0),
        );
        painter.text(
            egui::pos2(avatar_rect.right() + 8.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            text,
            egui::FontId::proportional(13.0),
            p.sidebar_text,
        );
        let chevron_rect = egui::Rect::from_center_size(
            egui::pos2(rect.right() - 15.0, rect.center().y),
            egui::vec2(13.0, 13.0),
        );
        icons::paint(
            ui.painter(),
            chevron_rect,
            icons::Icon::ChevronDown,
            p.sidebar_muted,
        );
    }
    if let Some(color) = status {
        let pos = if expanded {
            egui::pos2(rect.right() - 30.0, rect.center().y)
        } else {
            avatar_rect.right_top() + egui::vec2(0.0, 1.0)
        };
        ui.painter().circle_filled(pos, 3.5, color);
    }
    let response = response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tr("Switch account"));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    response
}

fn fit_line(
    painter: &egui::Painter,
    text: &str,
    font: egui::FontId,
    color: egui::Color32,
    max_width: f32,
) -> String {
    if painter
        .layout_no_wrap(text.to_owned(), font.clone(), color)
        .size()
        .x
        <= max_width
    {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut low = 0usize;
    let mut high = chars.len();
    while low < high {
        let mid = (low + high).div_ceil(2);
        let mut candidate: String = chars[..mid].iter().collect();
        candidate.push('…');
        if painter
            .layout_no_wrap(candidate, font.clone(), color)
            .size()
            .x
            <= max_width
        {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    let mut result: String = chars[..low].iter().collect();
    result.push('…');
    result
}

#[allow(clippy::too_many_arguments)]
fn nav_item_with_icon(
    ui: &mut egui::Ui,
    p: &Palette,
    icon: icons::Icon,
    label: &str,
    selected: bool,
    badge: Option<String>,
    expanded: bool,
    on_click: impl FnOnce(),
) {
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 34.0), egui::Sense::click());
    let fill = if selected {
        p.brand_soft
    } else if response.hovered() {
        p.sidebar_hover
    } else {
        p.sidebar
    };
    let text_color = if selected {
        p.brand_strong
    } else {
        p.sidebar_text
    };
    let hint = match label {
        "Dashboard" => "Ctrl+1",
        "Repositories" => "Ctrl+2",
        "Issues" => "Ctrl+3",
        "Pull requests" => "Ctrl+4",
        "Notifications" => "Ctrl+5",
        "Last updates" => "Ctrl+6",
        "Downloads" => "Ctrl+7",
        _ => "",
    };
    {
        let painter = ui.painter();
        painter.rect_filled(rect, 8.0, fill);
        if selected && expanded {
            painter.rect_filled(
                egui::Rect::from_min_size(
                    egui::pos2(rect.left() + 3.0, rect.center().y - 7.0),
                    egui::vec2(3.0, 14.0),
                ),
                2.0,
                p.brand,
            );
        }
        let icon_x = if expanded {
            rect.left() + 20.0
        } else {
            rect.center().x
        };
        let icon_rect = egui::Rect::from_center_size(
            egui::pos2(icon_x, rect.center().y),
            egui::vec2(20.0, 20.0),
        );
        icons::paint(
            painter,
            icon_rect,
            icon,
            if selected || response.hovered() {
                p.brand_strong
            } else {
                p.sidebar_muted
            },
        );
        if expanded {
            let galley = painter.layout_no_wrap(
                tr(label).to_owned(),
                egui::FontId::proportional(13.5),
                text_color,
            );
            let text_pos = egui::pos2(rect.left() + 36.0, rect.center().y - galley.size().y / 2.0);
            painter.add(egui::Shape::galley(text_pos, galley, text_color));
        }
        if let Some(badge_text) = &badge {
            let pos = if expanded {
                rect.right_center() + egui::vec2(-13.0, 0.0)
            } else {
                egui::pos2(icon_rect.right() - 1.0, icon_rect.top() + 2.0)
            };
            painter.circle_filled(pos, 7.5, p.gold);
            painter.text(
                pos,
                egui::Align2::CENTER_CENTER,
                badge_text,
                egui::FontId::proportional(9.0),
                p.on_brand,
            );
        }
    }
    let response = if hint.is_empty() {
        response.on_hover_text(tr(label))
    } else {
        response.on_hover_text(tr_fmt!("{} ({})", label, hint))
    };
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if response.clicked() {
        on_click();
    }
}

/// Compact human-readable relative timestamp.
pub fn relative_time(dt: DateTime<Utc>) -> String {
    let elapsed = Utc::now().signed_duration_since(dt);
    let minutes = elapsed.num_minutes();
    if minutes < 1 {
        "just now".into()
    } else if minutes < 60 {
        tr_fmt!("{}m ago", minutes)
    } else if elapsed.num_hours() < 24 {
        tr_fmt!("{}h ago", elapsed.num_hours())
    } else {
        tr_fmt!("{}d ago", elapsed.num_days())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn touchpad_point_scroll_scales_and_wheel_accelerates() {
        use egui::{Event, MouseWheelUnit, TouchPhase, Vec2};
        let mut events = vec![
            Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta: Vec2::new(2.0, -10.0),
                phase: TouchPhase::Move,
                source: egui::MouseWheelSource::Trackpad,
                modifiers: egui::Modifiers::NONE,
            },
            Event::MouseWheel {
                unit: MouseWheelUnit::Line,
                delta: Vec2::new(0.0, 1.0),
                phase: TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
                modifiers: egui::Modifiers::NONE,
            },
        ];
        scale_wheel_scroll(&mut events, 1.5 * 1.6, 1.6);
        match &events[0] {
            Event::MouseWheel { delta, .. } => assert_eq!(*delta, Vec2::new(4.8, -24.0)),
            _ => panic!("expected wheel event"),
        }
        match &events[1] {
            Event::MouseWheel { delta, .. } => assert_eq!(*delta, Vec2::new(0.0, 1.6)),
            _ => panic!("expected wheel event"),
        }
    }
}
