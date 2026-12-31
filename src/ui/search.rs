//! Forge-wide search over issues, pull requests and users.

use super::JigitApp;
use super::View;
use super::repository::RepositoryTab;
use super::widgets::{badge, card, clickable_name, link_button, status_line};
use crate::i18n::tr;
use crate::model::GlobalSearchHit;
use crate::theme::{Palette, primary_button, subtle_button};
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
        self.global_search.hits = hits;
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
        let Some(full_name) = repo_full_name_from_hit(&hit.html_url) else {
            let _ = open::that(&hit.html_url);
            return;
        };
        self.open_repository_at(
            &hit.account_id,
            &full_name,
            if hit.kind == "pull" {
                RepositoryTab::PullRequests
            } else {
                RepositoryTab::Issues
            },
            None,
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

pub fn show(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette) {
    ui.label(RichText::new(tr("Global search")).heading().color(p.text));
    ui.label(
        RichText::new(tr(
            "Search issues, pull requests and users across every connected forge.",
        ))
        .color(p.muted),
    );
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        let response = ui.add(
            egui::TextEdit::singleline(&mut app.search)
                .hint_text(tr("Search issues, pull requests and users..."))
                .desired_width(420.0),
        );
        let enter = response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        if (ui
            .add_enabled(!app.global_search.loading, primary_button(p, tr("Search")))
            .clicked()
            || enter)
            && !app.global_search.loading
        {
            app.start_global_search();
        }
        if app.global_search.loading {
            ui.spinner();
            ui.label(RichText::new(tr("Searching...")).small().color(p.muted));
        }
        if ui
            .add(subtle_button(p, tr("Open repositories search")))
            .on_hover_text(tr("Search repositories on connected forges instead"))
            .clicked()
        {
            app.set_view(View::Repositories);
        }
    });
    ui.add_space(10.0);

    if !app.global_search.errors.is_empty() {
        for error in &app.global_search.errors {
            status_line(ui, p, error, true);
            ui.add_space(4.0);
        }
        ui.add_space(4.0);
    }

    if !app.global_search.searched {
        card(ui, p, |ui| {
            ui.label(
                RichText::new(tr(
                    "Type a query and press Enter to search all connected accounts.",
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
                    RichText::new(tr("No issues, pull requests or users matched.")).color(p.muted),
                );
            });
        }
        return;
    }

    let mut hits = app.global_search.hits.clone();
    hits.sort_by(|a, b| a.kind.cmp(&b.kind).then_with(|| a.title.cmp(&b.title)));
    let mut last_kind = String::new();
    for hit in &hits {
        if hit.kind != last_kind {
            if !last_kind.is_empty() {
                ui.add_space(10.0);
            }
            last_kind = hit.kind.clone();
            let label = match hit.kind.as_str() {
                "issue" => tr("Issues"),
                "pull" => tr("Pull requests"),
                "user" => tr("Users"),
                _ => tr("Other"),
            };
            ui.label(RichText::new(label).strong().color(p.text));
            ui.add_space(4.0);
        }
        card(ui, p, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                let kind = match hit.kind.as_str() {
                    "issue" => tr("issue"),
                    "pull" => tr("pull"),
                    "user" => tr("user"),
                    _ => tr("other"),
                };
                badge(ui, p, kind, p.canvas, p.muted);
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
