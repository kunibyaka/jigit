//! Forge-wide search over issues, pull requests and users.

use super::JigitApp;
use super::View;
use super::icons;
use super::repository::RepositoryTab;
use super::widgets::{badge, card, clickable_name, forge_dot, link_button, status_line};
use crate::i18n::tr;
use crate::model::GlobalSearchHit;
use crate::theme::Palette;
use crate::tr_fmt;
use egui::RichText;

#[derive(Default)]
pub struct GlobalSearchState {
    pub query: String,
    pub loading: bool,
    pub hits: Vec<GlobalSearchHit>,
    pub errors: Vec<String>,
    pub searched: bool,
}

impl JigitApp {
    pub fn start_global_search(&mut self) {
        let query = self.search.trim().to_owned();
        if query.is_empty() {
            return;
        }
        let accounts: Vec<_> = self
            .all_accounts()
            .into_iter()
            .filter(|account| !self.is_demo(&account.id))
            .collect();
        if accounts.is_empty() {
            self.set_status("Connect an account to search forge issues and users.", true);
            return;
        }
        self.global_search.query = query.clone();
        self.global_search.loading = true;
        self.global_search.searched = true;
        self.global_search.hits.clear();
        self.global_search.errors.clear();
        self.config
            .ui
            .search_history
            .retain(|entry| entry != &query);
        self.config.ui.search_history.insert(0, query.clone());
        self.config.ui.search_history.truncate(10);
        self.persist_ui_prefs();
        self.worker.send(crate::worker::Command::GlobalSearch {
            accounts,
            query: query.clone(),
        });
        self.set_status(
            format!("Searching {query} across connected forges..."),
            false,
        );
    }

    pub fn apply_global_search(
        &mut self,
        query: String,
        hits: Vec<GlobalSearchHit>,
        errors: Vec<String>,
    ) {
        if self.global_search.query != query {
            return;
        }
        self.global_search.loading = false;
        let parsed = crate::search_query::parse(&query);
        self.global_search.hits = hits
            .into_iter()
            .filter(|hit| crate::search_query::matches(hit, &parsed))
            .collect();
        self.global_search.errors = errors;
        self.set_status(
            format!(
                "Found {} matches for \"{}\".",
                self.global_search.hits.len(),
                self.global_search.query
            ),
            false,
        );
    }

    fn open_search_hit(&mut self, hit: &GlobalSearchHit) {
        if hit.kind == "user" {
            self.open_owner_profile(&hit.account_id, &hit.title);
            return;
        }
        if hit.kind == "repo" {
            let full_name = if !hit.repo_full_name.is_empty() {
                hit.repo_full_name.as_str()
            } else {
                hit.title.as_str()
            };
            self.open_repository(&hit.account_id, full_name);
            return;
        }
        let full_name = if !hit.repo_full_name.is_empty() {
            Some(hit.repo_full_name.clone())
        } else {
            repo_full_name_from_hit(&hit.html_url)
        };
        let Some(full_name) = full_name else {
            let _ = open::that(&hit.html_url);
            return;
        };
        if hit.kind == "code" {
            self.open_repository(&hit.account_id, &full_name);
            self.open_repo_file(hit.title.clone());
            return;
        }
        self.open_repository_at(
            &hit.account_id,
            &full_name,
            if hit.kind == "pull" {
                RepositoryTab::PullRequests
            } else {
                RepositoryTab::Issues
            },
            Some(hit.html_url.clone()),
        );
    }
}

fn repo_full_name_from_hit(url: &str) -> Option<String> {
    let url = reqwest::Url::parse(url).ok()?;
    let path = url.path().trim_matches('/');
    let repo_part = if let Some((before, _)) = path.split_once("/-/") {
        before
    } else if let Some(index) = path.find("/issues/") {
        &path[..index]
    } else if let Some(index) = path.find("/pull/") {
        &path[..index]
    } else if let Some(index) = path.find("/merge_requests/") {
        &path[..index]
    } else {
        path
    };
    let trimmed = repo_part.trim_matches('/');
    if trimmed.matches('/').count() >= 1 {
        Some(trimmed.to_owned())
    } else {
        None
    }
}

fn forge_display_name(forge: &crate::model::ForgeKind) -> &str {
    match forge.as_str() {
        "github" => "GitHub",
        "codeberg" => "Codeberg",
        "gitlab" => "GitLab",
        "gitea" => "Gitea",
        other => other,
    }
}

fn kind_rank(kind: &str) -> u8 {
    match kind {
        "repo" => 0,
        "issue" => 1,
        "pull" => 2,
        "code" => 3,
        "user" => 4,
        _ => 5,
    }
}

pub fn show(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette) {
    let history = app.config.ui.search_history.clone();
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr("Global search")).heading().color(p.text));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if !history.is_empty() {
                icons::menu_button(ui, p, icons::Icon::History, tr("Recent searches"), |ui| {
                    for entry in &history {
                        if icons::menu_item(ui, p, icons::Icon::Search, entry) {
                            app.search = entry.clone();
                            app.search_open = true;
                            app.start_global_search();
                            ui.close();
                        }
                    }
                    ui.separator();
                    if icons::menu_item(ui, p, icons::Icon::Trash, tr("Clear history")) {
                        app.config.ui.search_history.clear();
                        app.persist_ui_prefs();
                        ui.close();
                    }
                });
            }
            icons::icon_button(
                ui,
                p,
                icons::Icon::Info,
                tr("Qualifiers: is:pr, is:issue, author:name, repo:owner/name (or just owner/name)"),
            );
            if icons::icon_button(ui, p, icons::Icon::Repository, tr("Open repositories page"))
                .clicked()
            {
                app.set_view(View::Repositories);
            }
        });
    });
    if !app.global_search.query.is_empty() {
        ui.label(
            RichText::new(tr_fmt!("Results for \"{}\"", app.global_search.query))
                .small()
                .color(p.muted),
        );
    }
    let parsed = crate::search_query::parse(app.search.trim());
    let mut active_filters: Vec<String> = Vec::new();
    if parsed.is_pull {
        active_filters.push("is:pr".into());
    }
    if parsed.is_issue {
        active_filters.push("is:issue".into());
    }
    if let Some(author) = &parsed.author {
        active_filters.push(format!("author:{author}"));
    }
    if let Some(repo) = &parsed.repo {
        active_filters.push(format!("repo:{repo}"));
    }
    if !active_filters.is_empty() {
        ui.horizontal_wrapped(|ui| {
            for filter in &active_filters {
                badge(ui, p, filter, p.brand_soft, p.brand_strong);
            }
        });
    }
    if let Some(repo) = &parsed.repo
        && parsed.text.is_empty()
        && app.global_search.searched
    {
        ui.label(
            RichText::new(tr_fmt!(
                "Showing issues and pull requests in {}. Add keywords to search inside.",
                repo
            ))
            .small()
            .color(p.muted),
        );
    }
    ui.add_space(10.0);

    if !app.global_search.errors.is_empty() {
        for error in &app.global_search.errors {
            status_line(ui, p, error, true);
            ui.add_space(4.0);
        }
        ui.add_space(4.0);
    }

    if app.global_search.loading && app.global_search.hits.is_empty() {
        card(ui, p, |ui| {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(tr("Searching connected forges...")).color(p.muted));
            });
        });
        return;
    }

    if !app.global_search.searched {
        card(ui, p, |ui| {
            ui.label(
                RichText::new(tr(
                    "Type a query in the top search field and press Enter to search all connected accounts.",
                ))
                .color(p.muted),
            );
            if let Some(account) = app
                .all_accounts()
                .into_iter()
                .find(|account| !app.is_demo(&account.id))
            {
                ui.label(
                    RichText::new(tr_fmt!(
                        "Searching as @{} on {}",
                        account.username,
                        account.host
                    ))
                    .small()
                    .color(p.muted),
                );
            }
        });
        return;
    }

    if app.global_search.hits.is_empty() {
        if !app.global_search.loading {
            card(ui, p, |ui| {
                ui.label(
                    RichText::new(tr(
                        "No repositories, issues, pull requests, code or users matched.",
                    ))
                    .color(p.muted),
                );
            });
        }
        return;
    }

    let mut hits = app.global_search.hits.clone();
    hits.sort_by(|a, b| {
        kind_rank(&a.kind).cmp(&kind_rank(&b.kind)).then_with(|| {
            a.title
                .to_ascii_lowercase()
                .cmp(&b.title.to_ascii_lowercase())
        })
    });
    let accounts = app.all_accounts();
    let mut last_kind = String::new();
    for hit in &hits {
        if hit.kind != last_kind {
            if !last_kind.is_empty() {
                ui.add_space(10.0);
            }
            last_kind = hit.kind.clone();
            let label = match hit.kind.as_str() {
                "repo" => tr("Repositories"),
                "issue" => tr("Issues"),
                "pull" => tr("Pull requests"),
                "user" => tr("Users"),
                "code" => tr("Code"),
                _ => tr("Other"),
            };
            ui.label(RichText::new(label).strong().color(p.text));
            ui.add_space(4.0);
        }
        card(ui, p, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                let kind = match hit.kind.as_str() {
                    "repo" => tr("repo"),
                    "issue" => tr("issue"),
                    "pull" => tr("pull"),
                    "user" => tr("user"),
                    "code" => tr("code"),
                    _ => tr("other"),
                };
                badge(ui, p, kind, p.canvas, p.muted);
                if let Some(account) = accounts.iter().find(|account| account.id == hit.account_id)
                {
                    forge_dot(ui, p, &account.forge);
                    ui.label(
                        RichText::new(format!(
                            "{} · {}",
                            forge_display_name(&account.forge),
                            account.host
                        ))
                        .small()
                        .color(p.muted),
                    )
                    .on_hover_text(format!(
                        "@{} · {}",
                        account.username,
                        account.label()
                    ));
                } else if let Ok(url) = reqwest::Url::parse(&hit.html_url)
                    && let Some(host) = url.host_str()
                {
                    ui.label(RichText::new(host).small().color(p.muted));
                }
                if clickable_name(ui, p, &hit.title, true)
                    .on_hover_text(tr("Open"))
                    .clicked()
                {
                    app.open_search_hit(hit);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    link_button(ui, p, tr("Open on forge"), &hit.html_url);
                });
            });
            if !hit.subtitle.is_empty() {
                ui.label(RichText::new(&hit.subtitle).small().color(p.muted));
            }
        });
        ui.add_space(6.0);
    }
}
