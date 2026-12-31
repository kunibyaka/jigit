//! Unified repository browser and search.

use super::JigitApp;
use super::repository::RepositoryTab;
use super::widgets::{badge, card, clickable_name, forge_dot, link_button, section_title};
use crate::i18n::tr;
use crate::model::{CreateRepoRequest, ForgeKind, Repo};
use crate::theme::{Palette, primary_button, subtle_button};
use crate::tr_fmt;
use crate::worker::Command;
use egui::RichText;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RepoSort {
    #[default]
    Updated,
    Name,
    Stars,
    Forks,
    Issues,
}

impl RepoSort {
    pub fn key(self) -> &'static str {
        match self {
            Self::Updated => "updated",
            Self::Name => "name",
            Self::Stars => "stars",
            Self::Forks => "forks",
            Self::Issues => "issues",
        }
    }

    pub fn from_key(key: &str) -> Self {
        match key {
            "name" => Self::Name,
            "stars" => Self::Stars,
            "forks" => Self::Forks,
            "issues" => Self::Issues,
            _ => Self::Updated,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Updated => tr("Recently updated"),
            Self::Name => tr("Name (A-Z)"),
            Self::Stars => tr("Most stars"),
            Self::Forks => tr("Most forks"),
            Self::Issues => tr("Most open issues"),
        }
    }
}

/// State of the "New repository" form on the Repositories page.
pub struct NewRepoState {
    pub open: bool,
    pub account_id: String,
    pub name: String,
    pub description: String,
    pub private: bool,
    pub busy: bool,
    pub owner: Option<String>,
    pub owners: Vec<String>,
    pub owners_loading: bool,
    pub owners_account: String,
    pub init_readme: bool,
    pub gitignore: String,
    pub license: String,
}

impl Default for NewRepoState {
    fn default() -> Self {
        Self {
            open: false,
            account_id: String::new(),
            name: String::new(),
            description: String::new(),
            private: false,
            busy: false,
            owner: None,
            owners: Vec::new(),
            owners_loading: false,
            owners_account: String::new(),
            init_readme: true,
            gitignore: String::new(),
            license: String::new(),
        }
    }
}

impl JigitApp {
    /// Open the Repositories page and reveal the new-repository form for a
    /// connected live account.
    pub fn apply_repo_owners(&mut self, account_id: String, result: Result<Vec<String>, String>) {
        let settings_pending = self.repository_view.settings_owners_loading
            && self.repository_view.settings_owners_account == account_id;
        match result {
            Ok(owners) => {
                if self.new_repo.account_id == account_id {
                    self.new_repo.owners_loading = false;
                    self.new_repo.owners = owners.clone();
                }
                if settings_pending {
                    self.repository_view.settings_owners_loading = false;
                    self.repository_view.settings_owners = owners;
                    self.repository_view.settings_owners_error = None;
                }
            }
            Err(error) => {
                if self.new_repo.account_id == account_id {
                    self.new_repo.owners_loading = false;
                    self.new_repo.owners.clear();
                }
                if settings_pending {
                    self.repository_view.settings_owners_loading = false;
                    self.repository_view.settings_owners.clear();
                    self.repository_view.settings_owners_error = Some(error);
                }
            }
        }
    }

    pub fn open_new_repository_form(&mut self) {
        let live_accounts: Vec<_> = self
            .all_accounts()
            .into_iter()
            .filter(|account| !self.is_demo(&account.id))
            .collect();
        if live_accounts.is_empty() {
            self.set_status(tr("Connect an account to create repositories."), true);
            return;
        }
        self.set_view(super::View::Repositories);
        if !self.new_repo.open {
            self.new_repo.owner = None;
            self.new_repo.init_readme = true;
        }
        self.new_repo.open = true;
        let preferred = self
            .active_account()
            .filter(|account| !self.is_demo(&account.id))
            .unwrap_or_else(|| live_accounts[0].clone());
        if self.new_repo.account_id.is_empty()
            || !live_accounts
                .iter()
                .any(|account| account.id == self.new_repo.account_id)
        {
            self.new_repo.account_id = preferred.id;
        }
    }

    pub fn apply_repo_created(&mut self, account_id: String, result: Result<Repo, String>) {
        self.new_repo.busy = false;
        match result {
            Ok(repo) => {
                if let Some(workspace) = self.workspaces.get_mut(&account_id)
                    && !workspace
                        .repos
                        .iter()
                        .any(|r| r.full_name == repo.full_name)
                {
                    workspace.repos.push(repo.clone());
                }
                self.invalidate_combined_cache();
                self.new_repo.open = false;
                self.new_repo.name.clear();
                self.new_repo.description.clear();
                self.new_repo.private = false;
                self.new_repo.owner = None;
                self.new_repo.init_readme = true;
                self.new_repo.gitignore.clear();
                self.new_repo.license.clear();
                self.set_status(tr_fmt!("Created repository {}.", repo.full_name), false);
                self.open_repository(&account_id, &repo.full_name);
            }
            Err(err) => self.set_status(tr_fmt!("Could not create repository: {}", err), true),
        }
    }
}

/// Remote (forge-side) repository search state.
#[derive(Default)]
pub struct RepoSearchState {
    pub query: String,
    pub loading: Vec<String>,
    pub results: Vec<Repo>,
    pub errors: Vec<String>,
    pub searched: bool,
}

impl RepoSearchState {
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

fn normalize_host(raw: &str) -> String {
    let raw = raw.trim().trim_end_matches('/');
    let raw = raw
        .strip_prefix("https://")
        .or_else(|| raw.strip_prefix("http://"))
        .unwrap_or(raw);
    let raw = raw.split('/').next().unwrap_or(raw);
    let raw = raw.strip_prefix("www.").unwrap_or(raw);
    raw.to_ascii_lowercase()
}

/// Extract `(host, owner/repo)` from a repository URL on a supported forge.
pub fn parse_repo_url(input: &str) -> Option<(String, String)> {
    let input = input.trim();
    if input.is_empty() || input.chars().any(char::is_whitespace) {
        return None;
    }
    let (host, path) = if let Some(rest) = input.strip_prefix("git@") {
        let (host, path) = rest.split_once(':')?;
        (host.to_owned(), path.to_owned())
    } else {
        let has_scheme = input.starts_with("http://") || input.starts_with("https://");
        if !has_scheme {
            let first = input.split('/').next().unwrap_or(input);
            if !first.contains('.') && !first.contains(':') && first != "localhost" {
                return None;
            }
        }
        let candidate = if has_scheme {
            input.to_owned()
        } else {
            tr_fmt!("https://{}", input)
        };
        let url = reqwest::Url::parse(&candidate).ok()?;
        let host = match url.port() {
            Some(port) => tr_fmt!("{}:{port}", url.host_str()?),
            None => url.host_str()?.to_owned(),
        };
        (host, url.path().trim_start_matches('/').to_owned())
    };
    let host = normalize_host(&host);
    let mut segments = path.trim_matches('/').split('/');
    let owner = segments.next()?.trim();
    let repo = segments.next()?.trim().trim_end_matches(".git");
    if owner.is_empty() || repo.is_empty() || repo.contains('/') {
        return None;
    }
    Some((host, tr_fmt!("{}/{}", owner, repo)))
}

impl JigitApp {
    /// If `input` is a repository URL for a connected forge, open that
    /// repository and return `true`. Otherwise return `false` so normal
    /// search can continue.
    pub fn try_open_repo_url(&mut self, input: &str) -> bool {
        let Some((host, full_name)) = parse_repo_url(input) else {
            return false;
        };
        let accounts = self.all_accounts();
        let mut account = accounts
            .iter()
            .find(|account| normalize_host(&account.host) == host)
            .cloned();
        if account.is_none() {
            account = if host == "github.com" {
                accounts
                    .iter()
                    .find(|account| account.forge == ForgeKind::GITHUB)
                    .cloned()
            } else if host == "codeberg.org" {
                accounts
                    .iter()
                    .find(|account| account.forge == ForgeKind::CODEBERG)
                    .cloned()
            } else {
                None
            };
        }
        let Some(account) = account else {
            self.set_status(
                tr_fmt!("Connect an account for {} to open {}.", host, full_name),
                true,
            );
            return true;
        };
        if !self.is_demo(&account.id) && self.find_repo(&account.id, &full_name).is_none() {
            self.worker.send(Command::LoadRepoDetails {
                account: account.clone(),
                repo: full_name.clone(),
            });
        }
        self.search.clear();
        self.persist_ui_prefs();
        self.open_repository(&account.id, &full_name);
        self.set_status(tr_fmt!("Opening {} on {}...", full_name, host), false);
        true
    }

    pub fn start_repo_search(&mut self) {
        let query = self.search.trim().to_owned();
        if query.is_empty() {
            return;
        }
        if self.try_open_repo_url(&query) {
            return;
        }
        self.repo_search.query = query.clone();
        self.repo_search.loading.clear();
        self.repo_search.results.clear();
        self.repo_search.errors.clear();
        self.repo_search.searched = true;
        let accounts: Vec<_> = self
            .all_accounts()
            .into_iter()
            .filter(|account| !self.is_demo(&account.id))
            .collect();
        if accounts.is_empty() {
            self.repo_search.searched = false;
            self.set_status(
                "Connect an account to search public repositories on a forge.",
                true,
            );
            return;
        }
        for account in accounts {
            self.repo_search.loading.push(account.id.clone());
            self.worker.send(Command::SearchRepositories {
                account,
                query: query.clone(),
            });
        }
        self.set_status(
            tr_fmt!("Searching connected forges for \"{}\"...", query),
            false,
        );
    }

    pub fn apply_repo_search(
        &mut self,
        account_id: String,
        query: String,
        result: Result<Vec<Repo>, String>,
    ) {
        if self.repo_search.query != query {
            return;
        }
        self.repo_search.loading.retain(|id| id != &account_id);
        match result {
            Ok(repos) => {
                for repo in repos {
                    if !self
                        .repo_search
                        .results
                        .iter()
                        .any(|existing| existing.html_url == repo.html_url)
                    {
                        self.repo_search.results.push(repo);
                    }
                }
            }
            Err(err) => self.repo_search.errors.push(err),
        }
        if self.repo_search.loading.is_empty() {
            if !self.repo_search.errors.is_empty() {
                let errors = self.repo_search.errors.join("; ");
                self.set_status(tr_fmt!("Repository search failed: {}", errors), true);
            } else {
                self.set_status(
                    tr_fmt!(
                        "Found {} public repositories on connected forges.",
                        self.repo_search.results.len()
                    ),
                    false,
                );
            }
        }
    }
}

fn repo_matches(repo: &Repo, query: &str) -> bool {
    repo.full_name.to_ascii_lowercase().contains(query)
        || repo
            .description
            .as_deref()
            .unwrap_or_default()
            .to_ascii_lowercase()
            .contains(query)
        || repo
            .language
            .as_deref()
            .unwrap_or_default()
            .to_ascii_lowercase()
            .contains(query)
}

fn repo_row(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette, repo: &Repo) {
    ui.horizontal(|ui| {
        forge_dot(ui, p, &repo.forge);
        if clickable_name(ui, p, &repo.full_name, true)
            .on_hover_text(tr("Open repository code page"))
            .clicked()
        {
            app.open_repository(&repo.account_id, &repo.full_name);
        }
        if repo.private {
            badge(ui, p, tr("private"), p.canvas, p.muted);
        }
        if repo.fork {
            badge(ui, p, tr("fork"), p.canvas, p.muted);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let tracked = app.is_tracked(&repo.account_id, &repo.full_name);
            let label = if tracked { "Tracked" } else { "Track" };
            if ui
                .add(subtle_button(p, label))
                .on_hover_text(
                    "Track this repository to show its issues and pull requests in the top-level tabs",
                )
                .clicked()
            {
                app.toggle_tracked(&repo.account_id, &repo.full_name);
            }
        });
    });
    if let Some(desc) = &repo.description {
        ui.label(RichText::new(desc).small().color(p.muted));
    }
    ui.horizontal(|ui| {
        if let Some(lang) = &repo.language {
            ui.label(RichText::new(lang).small().color(p.muted));
        }
        ui.label(
            RichText::new(tr_fmt!("{} stars", repo.stars))
                .small()
                .color(p.muted),
        );
        ui.label(
            RichText::new(tr_fmt!("{} forks", repo.forks))
                .small()
                .color(p.muted),
        );
        ui.label(
            RichText::new(tr_fmt!("{} issues", repo.open_issues))
                .small()
                .color(p.muted),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            link_button(ui, p, tr("Open"), &repo.html_url);
            if ui
                .button(
                    RichText::new(tr("Issues & PRs"))
                        .small()
                        .color(p.brand_strong),
                )
                .clicked()
            {
                app.open_repository_at(
                    &repo.account_id,
                    &repo.full_name,
                    RepositoryTab::Issues,
                    None,
                );
            }
            if ui
                .button(RichText::new(tr("Code")).small().color(p.brand_strong))
                .clicked()
            {
                app.open_repository(&repo.account_id, &repo.full_name);
            }
        });
    });
}

fn skeleton_list(ui: &mut egui::Ui, p: &Palette) {
    let time = ui.input(|input| input.time) as f32;
    let width = ui.available_width();
    for row in 0..5 {
        let pulse = ((time * 2.2 - row as f32 * 0.25).sin() * 0.5 + 0.5) * 0.55 + 0.2;
        let color = super::lerp_color(p.panel, p.border, pulse);
        let (rect, _) =
            ui.allocate_exact_size(egui::vec2(width * 0.45, 14.0), egui::Sense::hover());
        ui.painter().rect_filled(rect, 4.0, color);
        ui.add_space(6.0);
        let (rect, _) =
            ui.allocate_exact_size(egui::vec2(width * 0.85, 10.0), egui::Sense::hover());
        ui.painter().rect_filled(rect, 4.0, color);
        ui.add_space(12.0);
    }
    ui.ctx().request_repaint();
}

pub fn show(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette) {
    let visible_accounts = app.visible_accounts();
    let loading_accounts: Vec<String> = visible_accounts
        .iter()
        .filter(|account| {
            !app.is_demo(&account.id)
                && (app.loading.contains(&account.id)
                    || (!app.workspaces.contains_key(&account.id)
                        && !app.account_errors.contains_key(&account.id)))
        })
        .map(|account| account.label())
        .collect();
    let syncing_accounts: Vec<String> = visible_accounts
        .iter()
        .filter(|account| !app.is_demo(&account.id) && app.loading.contains(&account.id))
        .map(|account| account.label())
        .collect();
    ui.label(RichText::new(tr("Repositories")).heading().color(p.text));
    ui.label(
        RichText::new(
            "Filter your loaded repositories, or search public repositories on connected forges.",
        )
        .color(p.muted),
    );
    ui.add_space(10.0);

    // Create a repository on a connected forge account.
    let live_accounts: Vec<crate::model::Account> = app
        .all_accounts()
        .into_iter()
        .filter(|account| !app.is_demo(&account.id))
        .collect();
    ui.horizontal(|ui| {
        if ui
            .add_enabled(
                !live_accounts.is_empty() && !app.new_repo.busy,
                primary_button(p, tr("New repository")),
            )
            .on_hover_text(tr("Create a repository on one of your connected accounts"))
            .clicked()
        {
            if app.new_repo.open {
                app.new_repo.open = false;
            } else {
                app.open_new_repository_form();
            }
        }
        if live_accounts.is_empty() {
            ui.label(
                RichText::new(tr("Connect an account to create repositories."))
                    .small()
                    .color(p.muted),
            );
        }
        if app.new_repo.busy {
            ui.spinner();
            ui.label(RichText::new(tr("Creating...")).small().color(p.muted));
        }
    });
    if app.new_repo.open && !live_accounts.is_empty() {
        ui.add_space(8.0);
        if !live_accounts
            .iter()
            .any(|account| account.id == app.new_repo.account_id)
        {
            app.new_repo.account_id = live_accounts[0].id.clone();
        }
        let mut submit = false;
        let mut cancel = false;
        let selected_account = live_accounts
            .iter()
            .find(|account| account.id == app.new_repo.account_id)
            .cloned();
        if let Some(account) = &selected_account
            && app.new_repo.owners_account != account.id
            && !app.new_repo.owners_loading
        {
            app.new_repo.owners_account = account.id.clone();
            app.new_repo.owners.clear();
            app.new_repo.owner = None;
            app.new_repo.owners_loading = true;
            app.worker.send(Command::LoadRepoOwners {
                account: account.clone(),
            });
        }
        let selected_label = selected_account
            .as_ref()
            .map(|account| account.label())
            .unwrap_or_default();
        card(ui, p, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                let label = ui.label(RichText::new(tr("Account")).small().strong().color(p.muted));
                egui::ComboBox::new("new_repo_account", "")
                    .selected_text(selected_label)
                    .show_ui(ui, |ui| {
                        for account in &live_accounts {
                            ui.selectable_value(
                                &mut app.new_repo.account_id,
                                account.id.clone(),
                                account.label(),
                            );
                        }
                    })
                    .response
                    .labelled_by(label.id);
                let owner_label =
                    ui.label(RichText::new(tr("Owner")).small().strong().color(p.muted));
                let owners = app.new_repo.owners.clone();
                let account_username = selected_account
                    .as_ref()
                    .map(|account| account.username.clone())
                    .unwrap_or_default();
                let personal = tr_fmt!("Personal (@{})", account_username);
                let owner_text = app
                    .new_repo
                    .owner
                    .clone()
                    .unwrap_or_else(|| personal.clone());
                egui::ComboBox::new("new_repo_owner", "")
                    .selected_text(owner_text)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut app.new_repo.owner, None, &personal);
                        for owner in &owners {
                            ui.selectable_value(
                                &mut app.new_repo.owner,
                                Some(owner.clone()),
                                owner,
                            );
                        }
                    })
                    .response
                    .labelled_by(owner_label.id);
                if app.new_repo.owners_loading {
                    ui.spinner();
                }
                let label = ui.label(RichText::new(tr("Name")).small().strong().color(p.muted));
                ui.add(
                    egui::TextEdit::singleline(&mut app.new_repo.name)
                        .hint_text(tr("my-project"))
                        .desired_width(200.0),
                )
                .labelled_by(label.id);
                ui.checkbox(
                    &mut app.new_repo.private,
                    RichText::new(tr("Private")).color(p.text),
                );
            });
            ui.add_space(4.0);
            let label = ui.label(
                RichText::new(tr("Description"))
                    .small()
                    .strong()
                    .color(p.muted),
            );
            ui.add(
                egui::TextEdit::singleline(&mut app.new_repo.description)
                    .hint_text(tr("Optional short description"))
                    .desired_width(f32::INFINITY),
            )
            .labelled_by(label.id);
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(
                    &mut app.new_repo.init_readme,
                    RichText::new(tr("Initialize with README")).color(p.text),
                );
                if selected_account
                    .as_ref()
                    .is_none_or(|account| account.forge != ForgeKind::GITLAB)
                {
                    let label = ui.label(
                        RichText::new(tr("Gitignore template"))
                            .small()
                            .color(p.muted),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut app.new_repo.gitignore)
                            .hint_text("Rust")
                            .desired_width(120.0),
                    )
                    .labelled_by(label.id);
                    let label =
                        ui.label(RichText::new(tr("License template")).small().color(p.muted));
                    ui.add(
                        egui::TextEdit::singleline(&mut app.new_repo.license)
                            .hint_text("MIT")
                            .desired_width(120.0),
                    )
                    .labelled_by(label.id);
                }
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !app.new_repo.busy && !app.new_repo.name.trim().is_empty(),
                        primary_button(p, tr("Create repository")),
                    )
                    .clicked()
                {
                    submit = true;
                }
                if ui.add(subtle_button(p, tr("Cancel"))).clicked() {
                    cancel = true;
                }
            });
        });
        if cancel {
            app.new_repo.open = false;
        }
        if submit {
            let name = app.new_repo.name.trim().to_owned();
            let Some(account) = live_accounts
                .into_iter()
                .find(|account| account.id == app.new_repo.account_id)
            else {
                return;
            };
            app.new_repo.busy = true;
            let request = CreateRepoRequest {
                name: name.clone(),
                description: app.new_repo.description.trim().to_owned(),
                private: app.new_repo.private,
                owner: app.new_repo.owner.clone(),
                init_readme: app.new_repo.init_readme,
                gitignore: Some(app.new_repo.gitignore.trim().to_owned())
                    .filter(|value| !value.is_empty()),
                license: Some(app.new_repo.license.trim().to_owned())
                    .filter(|value| !value.is_empty()),
            };
            app.worker.send(Command::CreateRepo { account, request });
            app.set_status(tr_fmt!("Creating repository {}...", name), false);
        }
        ui.add_space(10.0);
    }

    // Search field: instant local filtering plus an explicit forge-wide search.
    ui.horizontal(|ui| {
        let label = ui.label(RichText::new(tr("Search")).small().strong().color(p.muted));
        let response = ui
            .add(
                egui::TextEdit::singleline(&mut app.search)
                    .hint_text(tr("Name, description or language…"))
                    .desired_width(340.0),
            )
            .labelled_by(label.id);
        let enter = response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        if response.changed() {
            if app.repo_search.query != app.search.trim() {
                app.repo_search.reset();
            }
            let pasted = app.search.clone();
            app.try_open_repo_url(&pasted);
        }
        if response.lost_focus() {
            app.persist_ui_prefs();
        }
        if !app.search.is_empty() && ui.add(subtle_button(p, tr("Clear"))).clicked() {
            app.search.clear();
            app.repo_search.reset();
            app.persist_ui_prefs();
        }
        let query = app.search.trim().to_owned();
        let has_live_accounts = app
            .all_accounts()
            .iter()
            .any(|account| !app.is_demo(&account.id));
        let can_search_forge = !query.is_empty() && has_live_accounts;
        let forge_search = ui
            .add_enabled(
                can_search_forge,
                primary_button(p, tr("Search connected forges")),
            )
            .on_hover_text(
                "Search public repositories across your connected GitHub and Codeberg hosts, \
                 including repositories that are not yours.",
            );
        if (forge_search.clicked() || (enter && can_search_forge))
            && app.repo_search.loading.is_empty()
        {
            app.start_repo_search();
        }
        if !app.repo_search.loading.is_empty() {
            ui.spinner();
        }
    });
    ui.add_space(10.0);

    // Forge filter chips and sort selector.
    ui.horizontal(|ui| {
        let all = app.repo_filter.is_none();
        if ui
            .add(
                subtle_button(
                    p,
                    RichText::new(tr("All forges")).color(if all { p.on_brand } else { p.text }),
                )
                .fill(if all { p.brand } else { p.panel }),
            )
            .clicked()
            && !all
        {
            app.repo_filter = None;
            app.persist_ui_prefs();
        }
        let mut kinds: Vec<ForgeKind> = app.all_accounts().into_iter().map(|a| a.forge).collect();
        kinds.sort_by_key(|k| k.to_string());
        kinds.dedup();
        for kind in kinds {
            let label = match kind.as_str() {
                ForgeKind::GITHUB => "GitHub",
                ForgeKind::CODEBERG => "Codeberg",
                other => other,
            };
            let selected = app.repo_filter.as_ref() == Some(&kind);
            if ui
                .add(
                    subtle_button(
                        p,
                        RichText::new(label).color(if selected { p.on_brand } else { p.text }),
                    )
                    .fill(if selected { p.brand } else { p.panel }),
                )
                .clicked()
                && !selected
            {
                app.repo_filter = Some(kind);
                app.persist_ui_prefs();
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let mut selected = app.repo_sort;
            egui::ComboBox::new(
                "repo_sort",
                RichText::new(tr("Sort by")).small().color(p.muted),
            )
            .selected_text(selected.label())
            .show_ui(ui, |ui| {
                for sort in [
                    RepoSort::Updated,
                    RepoSort::Name,
                    RepoSort::Stars,
                    RepoSort::Forks,
                    RepoSort::Issues,
                ] {
                    ui.selectable_value(&mut selected, sort, sort.label());
                }
            });
            if selected != app.repo_sort {
                app.repo_sort = selected;
                app.persist_ui_prefs();
            }
        });
    });
    ui.add_space(10.0);

    let query = app.search.trim().to_ascii_lowercase();
    let all_repos = app.combined_repos_shared();
    let mut repos: Vec<&Repo> = all_repos.iter().collect();
    let total_loaded = repos.len();
    if let Some(kind) = &app.repo_filter {
        repos.retain(|r| &r.forge == kind);
    }
    if !query.is_empty() {
        repos.retain(|repo| repo_matches(repo, &query));
    }
    let sort = app.repo_sort;
    match sort {
        RepoSort::Updated => repos.sort_by(|a, b| {
            b.updated_at
                .cmp(&a.updated_at)
                .then_with(|| a.full_name.cmp(&b.full_name))
        }),
        RepoSort::Name => repos.sort_by(|a, b| {
            a.full_name
                .to_ascii_lowercase()
                .cmp(&b.full_name.to_ascii_lowercase())
        }),
        RepoSort::Stars => repos.sort_by(|a, b| {
            b.stars
                .cmp(&a.stars)
                .then_with(|| a.full_name.cmp(&b.full_name))
        }),
        RepoSort::Forks => repos.sort_by(|a, b| {
            b.forks
                .cmp(&a.forks)
                .then_with(|| a.full_name.cmp(&b.full_name))
        }),
        RepoSort::Issues => repos.sort_by(|a, b| {
            b.open_issues
                .cmp(&a.open_issues)
                .then_with(|| a.full_name.cmp(&b.full_name))
        }),
    }
    ui.label(
        RichText::new(tr_fmt!(
            "Showing {} of {} loaded repositories",
            repos.len(),
            total_loaded
        ))
        .small()
        .color(p.muted),
    );
    ui.add_space(6.0);

    if !syncing_accounts.is_empty() && !repos.is_empty() {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(
                RichText::new(tr_fmt!(
                    "Syncing {} in the background...",
                    syncing_accounts.join(", ")
                ))
                .small()
                .color(p.muted),
            );
        });
        ui.add_space(6.0);
    }

    if repos.is_empty() {
        if !loading_accounts.is_empty() {
            card(ui, p, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(
                        RichText::new(tr_fmt!(
                            "Loading repositories for {}...",
                            loading_accounts.join(", ")
                        ))
                        .strong()
                        .color(p.text),
                    );
                });
                ui.label(
                    RichText::new(tr("Fetching repositories from the forge. This can take a moment for large accounts."))
                        .small()
                        .color(p.muted),
                );
                ui.add_space(10.0);
                skeleton_list(ui, p);
            });
        } else {
            card(ui, p, |ui| {
                ui.label(
                    RichText::new(tr("No repositories match the current filters.")).color(p.muted),
                );
            });
        }
    } else {
        card(ui, p, |ui| {
            for (idx, repo) in repos.iter().enumerate() {
                if idx > 0 {
                    ui.separator();
                }
                repo_row(app, ui, p, repo);
            }
        });
    }

    // Results of the explicit forge-wide public repository search.
    if app.repo_search.searched {
        ui.add_space(16.0);
        section_title(
            ui,
            p,
            "More repositories from connected forges",
            Some(&tr_fmt!("for \"{}\"", app.repo_search.query)),
        );
        ui.add_space(6.0);
        let errors = app.repo_search.errors.clone();
        for error in &errors {
            ui.label(
                RichText::new(tr_fmt!("Search failed: {}", error))
                    .small()
                    .color(p.danger),
            );
        }
        if !app.repo_search.loading.is_empty() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(
                    RichText::new(tr("Searching connected forges..."))
                        .small()
                        .color(p.muted),
                );
            });
            ui.add_space(6.0);
        }
        let loaded = app.combined_repos_shared();
        let remote: Vec<Repo> = app
            .repo_search
            .results
            .iter()
            .filter(|repo| !loaded.iter().any(|local| local.html_url == repo.html_url))
            .cloned()
            .collect();
        if remote.is_empty() {
            if app.repo_search.loading.is_empty() {
                card(ui, p, |ui| {
                    ui.label(
                        RichText::new(
                            "No additional public repositories found on connected forges.",
                        )
                        .color(p.muted),
                    );
                });
            }
        } else {
            card(ui, p, |ui| {
                for (idx, repo) in remote.iter().enumerate() {
                    if idx > 0 {
                        ui.separator();
                    }
                    repo_row(app, ui, p, repo);
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_repository_urls_for_supported_forges() {
        assert_eq!(
            parse_repo_url("https://github.com/kunibyaka/kvid"),
            Some(("github.com".into(), "kunibyaka/kvid".into()))
        );
        assert_eq!(
            parse_repo_url("https://github.com/kunibyaka/kvid.git?tab=readme#top"),
            Some(("github.com".into(), "kunibyaka/kvid".into()))
        );
        assert_eq!(
            parse_repo_url("https://codeberg.org/forgejo/forgejo/tree/main/src"),
            Some(("codeberg.org".into(), "forgejo/forgejo".into()))
        );
        assert_eq!(
            parse_repo_url("git@github.com:WarRaft/wc3-run.git"),
            Some(("github.com".into(), "WarRaft/wc3-run".into()))
        );
        assert_eq!(
            parse_repo_url("github.com/acme/relay"),
            Some(("github.com".into(), "acme/relay".into()))
        );
        assert_eq!(
            parse_repo_url("https://github.enterprise.test/team/project"),
            Some(("github.enterprise.test".into(), "team/project".into()))
        );
        assert_eq!(parse_repo_url("just a search query"), None);
        assert_eq!(parse_repo_url("owner/repo"), None);
        assert_eq!(parse_repo_url("https://github.com/only-owner"), None);
    }
}
