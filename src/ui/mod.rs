//! Application shell, navigation, and state.

pub mod accounts;
pub mod compose;
pub mod dashboard;
pub mod notifications;
pub mod repos;
pub mod repository;
pub mod users;
pub mod widgets;

use crate::demo;
use crate::forge::ForgeRegistry;
use crate::model::{Account, ForgeCapabilities, ForgeKind, Workspace};
use crate::storage::AppConfig;
use crate::theme::{self, Palette, ThemeMode};
use crate::worker::{Command, Event, Worker};
use chrono::{DateTime, Utc};
use eframe::egui::{self, RichText};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Background refresh interval for connected (non-demo) accounts.
pub const AUTO_REFRESH_INTERVAL: Duration = Duration::from_secs(5 * 60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Dashboard,
    Repositories,
    Repository,
    Notifications,
    People,
    Compose,
    Accounts,
}

impl View {
    fn label(self) -> &'static str {
        match self {
            Self::Dashboard => "Dashboard",
            Self::Repositories => "Repositories",
            Self::Repository => "Repository",
            Self::Notifications => "Notifications",
            Self::People => "People",
            Self::Compose => "Create",
            Self::Accounts => "Accounts",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Dashboard => "dashboard",
            Self::Repositories | Self::Repository => "repositories",
            Self::Notifications => "notifications",
            Self::People => "people",
            Self::Compose => "compose",
            Self::Accounts => "accounts",
        }
    }

    fn from_key(key: &str) -> Self {
        match key {
            "repositories" => Self::Repositories,
            "notifications" => Self::Notifications,
            "people" => Self::People,
            "compose" => Self::Compose,
            "accounts" => Self::Accounts,
            _ => Self::Dashboard,
        }
    }
}

pub struct JigitApp {
    pub config: AppConfig,
    pub registry: ForgeRegistry,
    pub worker: Worker,
    pub view: View,
    pub applied_theme: ThemeMode,
    pub search: String,
    pub focus_search: bool,
    pub status: Option<(String, bool)>,
    pub workspaces: HashMap<String, Workspace>,
    pub loading: Vec<String>,
    pub account_form: accounts::AccountForm,
    pub compose: compose::ComposeForm,
    pub created_items: Vec<compose::CreatedItem>,
    pub repo_filter: Option<ForgeKind>,
    pub repo_sort: repos::RepoSort,
    pub repo_search: repos::RepoSearchState,
    pub notification_filter: notifications::NotificationFilter,
    pub notification_forge: Option<ForgeKind>,
    pub repository_view: repository::RepositoryState,
    pub user_view: users::UserViewState,
    last_refresh: Instant,
}

impl JigitApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let config = AppConfig::load();
        theme::install(&cc.egui_ctx, config.theme);
        let registry = ForgeRegistry::with_defaults();
        let worker = Worker::spawn(registry.clone());
        let view = View::from_key(&config.ui.view);
        let repo_filter = config.ui.repo_filter.as_deref().map(ForgeKind::from);
        let repo_sort = repos::RepoSort::from_key(&config.ui.repo_sort);
        let notification_filter =
            notifications::NotificationFilter::from_key(&config.ui.notification_filter);
        let notification_forge = config.ui.notification_forge.as_deref().map(ForgeKind::from);
        let search = config.ui.search.clone();
        let mut app = Self {
            config,
            registry,
            worker,
            view,
            applied_theme: ThemeMode::Light,
            search,
            focus_search: false,
            status: None,
            workspaces: HashMap::new(),
            loading: Vec::new(),
            account_form: accounts::AccountForm::default(),
            compose: compose::ComposeForm::default(),
            created_items: Vec::new(),
            repo_filter,
            repo_sort,
            repo_search: repos::RepoSearchState::default(),
            notification_filter,
            notification_forge,
            repository_view: repository::RepositoryState::default(),
            user_view: users::UserViewState::default(),
            last_refresh: Instant::now(),
        };
        app.applied_theme = app.config.theme;
        if app.config.demo_enabled {
            app.load_demo_workspaces();
        }
        let accounts = app.config.accounts.clone();
        for account in &accounts {
            app.refresh_account(account);
        }
        app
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

    pub fn combined_repos(&self) -> Vec<crate::model::Repo> {
        let mut result = Vec::new();
        for account in self.all_accounts() {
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
        None
    }

    pub fn combined_notifications(&self) -> Vec<crate::model::Notification> {
        let mut result = Vec::new();
        for account in self.all_accounts() {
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
        result
    }

    /// Count unread notifications without cloning every workspace list.
    pub fn unread_notification_count(&self) -> usize {
        let mut count = 0;
        for account in self.all_accounts() {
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
        self.save_config();
        self.set_status("Offline demo workspace loaded.", false);
    }

    pub fn disable_demo(&mut self) {
        self.config.demo_enabled = false;
        for account in demo::accounts() {
            self.workspaces.remove(&account.id);
        }
        self.save_config();
        self.set_status("Demo workspace unloaded.", false);
    }

    fn load_demo_workspaces(&mut self) {
        let ws = demo::workspace();
        for account in demo::accounts() {
            self.workspaces.insert(account.id.clone(), ws.clone());
        }
    }

    pub fn save_config(&mut self) {
        if let Err(err) = self.config.save() {
            self.set_status(format!("Failed to save config: {err}"), true);
        }
    }

    /// Persist the current view, filters, and search text for the next launch.
    pub fn persist_ui_prefs(&mut self) {
        self.config.ui.view = self.view.key().to_owned();
        self.config.ui.repo_filter = self.repo_filter.as_ref().map(ForgeKind::to_string);
        self.config.ui.repo_sort = self.repo_sort.key().to_owned();
        self.config.ui.notification_filter = self.notification_filter.key().to_owned();
        self.config.ui.notification_forge =
            self.notification_forge.as_ref().map(ForgeKind::to_string);
        self.config.ui.search = self.search.clone();
        self.save_config();
    }

    pub fn set_view(&mut self, view: View) {
        if self.view != view {
            self.view = view;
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
            self.set_status("Refreshing connected accounts...", false);
        }
    }

    fn maybe_auto_refresh(&mut self, ctx: &egui::Context) {
        if !self.loading.is_empty() {
            // Pending worker events will wake the UI when they arrive.
            return;
        }
        let elapsed = self.last_refresh.elapsed();
        if elapsed >= AUTO_REFRESH_INTERVAL {
            self.refresh_all();
        } else {
            ctx.request_repaint_after(AUTO_REFRESH_INTERVAL - elapsed);
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        use egui::{Key, KeyboardShortcut, Modifiers};
        for (key, view) in [
            (Key::Num1, View::Dashboard),
            (Key::Num2, View::Repositories),
            (Key::Num3, View::Notifications),
            (Key::Num4, View::People),
            (Key::Num5, View::Compose),
            (Key::Num6, View::Accounts),
        ] {
            let shortcut = KeyboardShortcut::new(Modifiers::COMMAND, key);
            if ctx.input_mut(|input| input.consume_shortcut(&shortcut)) {
                self.set_view(view);
            }
        }
        if ctx.input_mut(|input| {
            input.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::R))
                || input.consume_shortcut(&KeyboardShortcut::new(Modifiers::NONE, Key::F5))
        }) {
            self.refresh_all();
        }
        if ctx.input_mut(|input| {
            input.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::F))
        }) {
            self.focus_search = true;
        }
        if !ctx.egui_wants_keyboard_input() && ctx.input(|input| input.key_pressed(Key::Escape)) {
            if self.view == View::Repository {
                self.set_view(View::Repositories);
            } else if !self.search.is_empty() {
                self.search.clear();
                self.persist_ui_prefs();
            }
        }
    }

    pub fn refresh_account(&mut self, account: &Account) {
        self.loading.push(account.id.clone());
        self.worker.send(Command::LoadWorkspace {
            account: account.clone(),
        });
    }

    pub fn remove_account(&mut self, account_id: &str) {
        self.config.accounts.retain(|a| a.id != account_id);
        self.workspaces.remove(account_id);
        self.save_config();
        self.worker.send(Command::DeleteAccount {
            account_id: account_id.to_owned(),
        });
        self.set_status("Removing account...", false);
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

    pub fn mark_all_notifications_read(&mut self) {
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
        if live_sent > 0 {
            self.set_status("Marking all notifications read...", false);
        } else {
            self.set_status("All notifications are already read.", false);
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

    fn drain_events(&mut self) {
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
                                self.save_config();
                            }
                            self.set_status(
                                format!("Connected to {} as @{}", account.forge, account.username),
                                false,
                            );
                            self.refresh_account(&account);
                        }
                        Err(err) => {
                            let prefix = if via_oauth {
                                "Sign-in failed"
                            } else {
                                "Verification failed"
                            };
                            self.set_status(format!("{prefix}: {err}"), true);
                        }
                    }
                }
                Event::DeviceCodeReady(info) => {
                    self.set_status(
                        format!("Enter code {} at {}", info.user_code, info.verification_uri),
                        false,
                    );
                    let _ = open::that(&info.verification_uri);
                    self.account_form.device_code = Some(info);
                }
                Event::OAuthUrlReady { url } => {
                    if let Err(err) = open::that(&url) {
                        self.set_status(
                            format!("Open this URL in your browser: {url} ({err})"),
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
                Event::WorkspaceLoaded { account_id, result } => {
                    self.loading.retain(|id| id != &account_id);
                    match result {
                        Ok(ws) => {
                            let repo_count = ws.repos.len();
                            let warning = ws.warnings.first().cloned();
                            self.workspaces.insert(account_id, ws);
                            match warning {
                                Some(warning) => self.set_status(
                                    format!("Synced {repo_count} repositories; {warning}"),
                                    true,
                                ),
                                None => self.set_status(
                                    format!("Synced {repo_count} repositories."),
                                    false,
                                ),
                            }
                        }
                        Err(err) => self.set_status(format!("Sync failed: {err}"), true),
                    }
                }
                Event::IssuesLoaded { key, result } => {
                    self.apply_issues_loaded(key, result);
                }
                Event::PullRequestsLoaded { key, result } => {
                    self.apply_pulls_loaded(key, result);
                }
                Event::CommentsLoaded { key, result } => {
                    self.apply_comments_loaded(key, result);
                }
                Event::CommentCreated { key, result } => {
                    self.apply_comment_created(key, result);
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
                        self.set_status(format!("Issue #{} created.", issue.number), false);
                    }
                    Err(err) => self.set_status(format!("Failed to create issue: {err}"), true),
                },
                Event::PullRequestCreated(result) => match result {
                    Ok(pr) => {
                        self.created_items
                            .push(compose::CreatedItem::PullRequest(pr.clone()));
                        self.compose.title.clear();
                        self.compose.body.clear();
                        self.set_status(format!("Pull request #{} created.", pr.number), false);
                    }
                    Err(err) => self.set_status(format!("Failed to create PR: {err}"), true),
                },
                Event::LocalRepoProbed(result) => {
                    self.compose.probing_local = false;
                    if let Err(err) = &result {
                        self.set_status(format!("Local git: {err}"), true);
                    }
                    self.compose.local_probe = Some(result);
                }
                Event::UserLoaded { key, result } => {
                    self.apply_user_loaded(key, result);
                }
                Event::RepositoriesSearched {
                    account_id,
                    query,
                    result,
                } => {
                    self.apply_repo_search(account_id, query, result);
                }
                Event::NotificationMarked {
                    result: Err(err), ..
                } => self.set_status(format!("Failed to mark notification read: {err}"), true),
                Event::NotificationMarked { .. } => {}
                Event::AllNotificationsMarked { account_id, result } => match result {
                    Ok(()) => {
                        if let Some(workspace) = self.workspaces.get_mut(&account_id) {
                            for note in &mut workspace.notifications {
                                note.unread = false;
                            }
                        }
                        self.set_status("All notifications marked read.", false);
                    }
                    Err(err) => {
                        self.set_status(format!("Failed to mark notifications read: {err}"), true)
                    }
                },
                Event::AccountDeleted {
                    result: Err(err), ..
                } => self.set_status(format!("Failed to remove token: {err}"), true),
                Event::AccountDeleted { .. } => {
                    self.set_status("Account removed.", false);
                }
            }
        }
    }
}

impl eframe::App for JigitApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.drain_events();
        self.handle_shortcuts(ui.ctx());
        self.maybe_auto_refresh(ui.ctx());
        if self.applied_theme != self.config.theme {
            theme::install(ui.ctx(), self.config.theme);
            self.applied_theme = self.config.theme;
        }
        let p = Palette::for_mode(self.config.theme);

        self.render_sidebar(ui, &p);
        self.render_main(ui, &p);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.persist_ui_prefs();
    }
}

impl JigitApp {
    fn render_sidebar(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let unread = self.unread_notification_count();
        let accounts = self.all_accounts();

        egui::Panel::left("jigit_sidebar")
            .resizable(false)
            .exact_size(216.0)
            .frame(
                egui::Frame::default()
                    .fill(p.sidebar)
                    .inner_margin(egui::Margin::symmetric(14, 16)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    widgets::logo(ui, p, 30.0);
                    ui.add_space(6.0);
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("jigit")
                                .size(19.0)
                                .strong()
                                .color(p.sidebar_text),
                        );
                        ui.label(
                            RichText::new("multi-forge client")
                                .size(10.5)
                                .color(p.sidebar_muted),
                        );
                    });
                });
                ui.add_space(20.0);

                ui.label(
                    RichText::new("WORKSPACE")
                        .small()
                        .strong()
                        .color(p.sidebar_muted),
                );
                ui.add_space(4.0);

                nav_item(
                    ui,
                    p,
                    "Dashboard",
                    self.view == View::Dashboard,
                    None,
                    || {
                        self.set_view(View::Dashboard);
                    },
                );
                nav_item(
                    ui,
                    p,
                    "Repositories",
                    matches!(self.view, View::Repositories | View::Repository),
                    None,
                    || {
                        self.set_view(View::Repositories);
                    },
                );
                nav_item(
                    ui,
                    p,
                    "Notifications",
                    self.view == View::Notifications,
                    (unread > 0).then(|| unread.to_string()),
                    || {
                        self.set_view(View::Notifications);
                    },
                );
                nav_item(ui, p, "People", self.view == View::People, None, || {
                    self.set_view(View::People);
                });
                nav_item(ui, p, "Create", self.view == View::Compose, None, || {
                    self.set_view(View::Compose);
                });
                nav_item(ui, p, "Accounts", self.view == View::Accounts, None, || {
                    self.set_view(View::Accounts);
                });

                ui.add_space(20.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("CONNECTED")
                            .small()
                            .strong()
                            .color(p.sidebar_muted),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .button(RichText::new("+").size(15.0).color(p.sidebar_text))
                            .on_hover_text("Add an account")
                            .clicked()
                        {
                            self.set_view(View::Accounts);
                        }
                    });
                });
                ui.add_space(4.0);

                if accounts.is_empty() {
                    ui.label(
                        RichText::new("No accounts yet")
                            .small()
                            .color(p.sidebar_muted),
                    );
                }
                for account in &accounts {
                    ui.horizontal(|ui| {
                        widgets::forge_dot(ui, p, &account.forge);
                        let account_forge = account.forge.clone();
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(&account.username).color(p.sidebar_text),
                                )
                                .frame(false),
                            )
                            .on_hover_text("View profile and activity")
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            self.open_user(&account.id, &account.username);
                        }
                        ui.label(
                            RichText::new(format!("· {}", self.adapter_label(&account_forge)))
                                .small()
                                .color(p.sidebar_muted),
                        );
                    });
                }

                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    ui.add_space(8.0);
                    let theme_label = format!("{} mode", self.config.theme.label());
                    if ui
                        .button(RichText::new(theme_label).small().color(p.sidebar_muted))
                        .clicked()
                    {
                        self.config.theme = self.config.theme.toggle();
                        self.save_config();
                    }
                    ui.label(
                        RichText::new(concat!("jigit ", env!("CARGO_PKG_VERSION")))
                            .small()
                            .color(p.sidebar_muted),
                    );
                });
            });
    }

    fn render_main(&mut self, ui: &mut egui::Ui, p: &Palette) {
        egui::CentralPanel::default()
            .frame(egui::Frame::default().fill(p.canvas))
            .show(ui, |ui| {
                // Top bar.
                egui::Frame::default()
                    .fill(p.panel)
                    .inner_margin(egui::Margin::symmetric(20, 10))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("jigit").small().color(p.muted));
                            ui.label(RichText::new("/").small().color(p.border));
                            ui.label(RichText::new(self.view.label()).strong().color(p.text));

                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .add(theme::primary_button(p, "New"))
                                        .on_hover_text("Create an issue or pull request (Ctrl+5)")
                                        .clicked()
                                    {
                                        self.compose.mode = compose::ComposeMode::Issue;
                                        self.set_view(View::Compose);
                                    }
                                    if ui
                                        .add(theme::subtle_button(p, "Refresh"))
                                        .on_hover_text(
                                            "Refresh all connected accounts (Ctrl+R or F5)",
                                        )
                                        .clicked()
                                    {
                                        self.refresh_all();
                                    }
                                    let search = ui
                                        .add(
                                            egui::TextEdit::singleline(&mut self.search)
                                                .hint_text("Search…")
                                                .desired_width(200.0),
                                        )
                                        .accessible_name("Search repositories and notifications")
                                        .on_hover_text(
                                            "Search repositories and notifications (Ctrl+F)",
                                        );
                                    if self.focus_search {
                                        search.request_focus();
                                        self.focus_search = false;
                                    }
                                    if search.changed() {
                                        if self.repo_search.query != self.search.trim() {
                                            self.repo_search.reset();
                                        }
                                        if !self.search.is_empty()
                                            && self.view != View::Notifications
                                        {
                                            self.set_view(View::Repositories);
                                        }
                                    }
                                    if search.lost_focus() {
                                        self.persist_ui_prefs();
                                    }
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

                egui::ScrollArea::vertical()
                    .id_salt("main_scroll")
                    .show(ui, |ui| {
                        egui::Frame::default()
                            .inner_margin(egui::Margin::symmetric(24, 20))
                            .show(ui, |ui| {
                                let max_width = ui.available_width().min(1040.0);
                                ui.set_max_width(max_width);
                                if let Some((message, is_error)) = &self.status {
                                    widgets::status_line(ui, p, message, *is_error);
                                    ui.add_space(10.0);
                                }
                                match self.view {
                                    View::Dashboard => dashboard::show(self, ui, p),
                                    View::Repositories => repos::show(self, ui, p),
                                    View::Repository => repository::show(self, ui, p),
                                    View::Notifications => notifications::show(self, ui, p),
                                    View::People => users::show(self, ui, p),
                                    View::Compose => compose::show(self, ui, p),
                                    View::Accounts => accounts::show(self, ui, p),
                                }
                            });
                    });
            });
    }
}

fn nav_item(
    ui: &mut egui::Ui,
    p: &Palette,
    label: &str,
    selected: bool,
    badge: Option<String>,
    on_click: impl FnOnce(),
) {
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 32.0), egui::Sense::click());
    let fill = if selected {
        p.brand
    } else if response.hovered() {
        p.sidebar_hover
    } else {
        egui::Color32::TRANSPARENT
    };
    let text_color = if selected { p.on_brand } else { p.sidebar_text };
    let hint = match label {
        "Dashboard" => "Ctrl+1",
        "Repositories" => "Ctrl+2",
        "Notifications" => "Ctrl+3",
        "People" => "Ctrl+4",
        "Create" => "Ctrl+5",
        "Accounts" => "Ctrl+6",
        _ => "",
    };
    {
        let painter = ui.painter();
        painter.rect_filled(rect, 5.0, fill);
        let galley = painter.layout_no_wrap(
            label.to_owned(),
            egui::FontId::proportional(14.0),
            text_color,
        );
        let text_pos = egui::pos2(rect.left() + 12.0, rect.center().y - galley.size().y / 2.0);
        painter.add(egui::Shape::galley(text_pos, galley, text_color));
        if let Some(badge_text) = &badge {
            let pos = rect.right_center() + egui::vec2(-14.0, 0.0);
            painter.circle_filled(pos, 9.0, p.gold);
            painter.text(
                pos,
                egui::Align2::CENTER_CENTER,
                badge_text,
                egui::FontId::proportional(10.0),
                p.sidebar,
            );
        }
    }
    let response = if hint.is_empty() {
        response
    } else {
        response.on_hover_text(format!("{label} ({hint})"))
    };
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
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
        format!("{minutes}m ago")
    } else if elapsed.num_hours() < 24 {
        format!("{}h ago", elapsed.num_hours())
    } else {
        format!("{}d ago", elapsed.num_days())
    }
}
