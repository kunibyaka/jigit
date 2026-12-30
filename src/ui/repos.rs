//! Unified repository browser and search.

use super::JigitApp;
use super::repository::RepositoryTab;
use super::widgets::{badge, card, forge_dot, link_button, section_title};
use crate::model::{ForgeKind, Repo};
use crate::theme::{Palette, primary_button, subtle_button};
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
            Self::Updated => "Recently updated",
            Self::Name => "Name (A-Z)",
            Self::Stars => "Most stars",
            Self::Forks => "Most forks",
            Self::Issues => "Most open issues",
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

impl JigitApp {
    pub fn start_repo_search(&mut self) {
        let query = self.search.trim().to_owned();
        if query.is_empty() {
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
            format!("Searching connected forges for \"{query}\"..."),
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
                self.set_status(format!("Repository search failed: {errors}"), true);
            } else {
                self.set_status(
                    format!(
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
        if ui
            .add(
                egui::Button::new(RichText::new(&repo.full_name).strong().color(p.text))
                    .frame(false),
            )
            .on_hover_text("Open repository code page")
            .clicked()
        {
            app.open_repository(&repo.account_id, &repo.full_name);
        }
        if repo.private {
            badge(ui, p, "private", p.canvas, p.muted);
        }
        if repo.fork {
            badge(ui, p, "fork", p.canvas, p.muted);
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
            RichText::new(format!("{} stars", repo.stars))
                .small()
                .color(p.muted),
        );
        ui.label(
            RichText::new(format!("{} forks", repo.forks))
                .small()
                .color(p.muted),
        );
        ui.label(
            RichText::new(format!("{} issues", repo.open_issues))
                .small()
                .color(p.muted),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            link_button(ui, p, "Open", &repo.html_url);
            if ui
                .button(RichText::new("Issues & PRs").small().color(p.brand_strong))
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
                .button(RichText::new("Code").small().color(p.brand_strong))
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
    ui.label(RichText::new("Repositories").heading().color(p.text));
    ui.label(
        RichText::new(
            "Filter your loaded repositories, or search public repositories on connected forges.",
        )
        .color(p.muted),
    );
    ui.add_space(10.0);

    // Search field: instant local filtering plus an explicit forge-wide search.
    ui.horizontal(|ui| {
        let label = ui.label(RichText::new("Search").small().strong().color(p.muted));
        let response = ui
            .add(
                egui::TextEdit::singleline(&mut app.search)
                    .hint_text("Name, description or language…")
                    .desired_width(340.0),
            )
            .labelled_by(label.id);
        let enter = response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        if response.changed() && app.repo_search.query != app.search.trim() {
            app.repo_search.reset();
        }
        if response.lost_focus() {
            app.persist_ui_prefs();
        }
        if !app.search.is_empty() && ui.add(subtle_button(p, "Clear")).clicked() {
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
                primary_button(p, "Search connected forges"),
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
                    RichText::new("All forges").color(if all { p.on_brand } else { p.text }),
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
            egui::ComboBox::new("repo_sort", RichText::new("Sort by").small().color(p.muted))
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
        RichText::new(format!(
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
                RichText::new(format!(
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
                        RichText::new(format!(
                            "Loading repositories for {}...",
                            loading_accounts.join(", ")
                        ))
                        .strong()
                        .color(p.text),
                    );
                });
                ui.label(
                    RichText::new("Fetching repositories from the forge. This can take a moment for large accounts.")
                        .small()
                        .color(p.muted),
                );
                ui.add_space(10.0);
                skeleton_list(ui, p);
            });
        } else {
            card(ui, p, |ui| {
                ui.label(
                    RichText::new("No repositories match the current filters.").color(p.muted),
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
            Some(&format!("for \"{}\"", app.repo_search.query)),
        );
        ui.add_space(6.0);
        let errors = app.repo_search.errors.clone();
        for error in &errors {
            ui.label(
                RichText::new(format!("Search failed: {error}"))
                    .small()
                    .color(p.danger),
            );
        }
        if !app.repo_search.loading.is_empty() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(
                    RichText::new("Searching connected forges...")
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
