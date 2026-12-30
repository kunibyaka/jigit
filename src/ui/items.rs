//! Cross-repository Issues and Pull requests views over tracked repositories.

use super::JigitApp;
use super::repository::RepositoryTab;
use super::widgets::{badge, card, link_button, state_badge, status_line};
use crate::demo;
use crate::model::ItemState;
use crate::theme::{Palette, primary_button, subtle_button};
use crate::worker::{Command, repo_items_key};
use chrono::{DateTime, Utc};
use egui::RichText;

struct Row {
    account_id: String,
    repo: String,
    item_id: String,
    number: u64,
    title: String,
    author: String,
    labels: Vec<String>,
    state: ItemState,
    created_at: Option<DateTime<Utc>>,
    comments: u64,
    html_url: String,
}

impl JigitApp {
    pub fn ensure_tracked_items(&mut self) {
        let tracked: Vec<_> = self.tracked_repos_visible().into_iter().collect();
        for tracked_repo in tracked {
            let Some(account) = self
                .all_accounts()
                .into_iter()
                .find(|account| account.id == tracked_repo.account_id)
            else {
                continue;
            };
            let key = repo_items_key(&account.id, &tracked_repo.full_name);
            if self.is_demo(&account.id) {
                self.repository_view
                    .issues
                    .entry(key.clone())
                    .or_insert_with(|| demo::issues_for(&account, &tracked_repo.full_name));
                self.repository_view
                    .pulls
                    .entry(key)
                    .or_insert_with(|| demo::pulls_for(&account, &tracked_repo.full_name));
                continue;
            }
            let issues_slot = format!("{key}:issues");
            if !self.repository_view.issues.contains_key(&key)
                && !self.repository_view.loading.contains(&issues_slot)
                && !self.repository_view.errors.contains_key(&issues_slot)
            {
                self.repository_view.loading.push(issues_slot);
                self.worker.send(Command::LoadIssues {
                    account: account.clone(),
                    repo: tracked_repo.full_name.clone(),
                });
            }
            let pulls_slot = format!("{key}:pulls");
            if !self.repository_view.pulls.contains_key(&key)
                && !self.repository_view.loading.contains(&pulls_slot)
                && !self.repository_view.errors.contains_key(&pulls_slot)
            {
                self.repository_view.loading.push(pulls_slot);
                self.worker.send(Command::LoadPullRequests {
                    account,
                    repo: tracked_repo.full_name,
                });
            }
        }
    }

    pub fn tracked_repos_visible(&self) -> Vec<crate::storage::TrackedRepo> {
        let accounts = self.visible_accounts();
        self.config
            .ui
            .tracked_repos
            .iter()
            .filter(|tracked| {
                accounts
                    .iter()
                    .any(|account| account.id == tracked.account_id)
            })
            .cloned()
            .collect()
    }

    pub fn retry_tracked_items(&mut self) {
        for tracked in self.tracked_repos_visible() {
            let key = repo_items_key(&tracked.account_id, &tracked.full_name);
            self.repository_view.errors.remove(&format!("{key}:issues"));
            self.repository_view.errors.remove(&format!("{key}:pulls"));
        }
        self.ensure_tracked_items();
    }
}

pub fn show_issues(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette) {
    show_items(app, ui, p, false);
}

pub fn show_pull_requests(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette) {
    show_items(app, ui, p, true);
}

fn tracked_header(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette, title: &str, blurb: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).heading().color(p.text));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .add(primary_button(p, "Track repositories"))
                .on_hover_text(
                    "Pick repositories whose issues and pull requests should appear here",
                )
                .clicked()
            {
                app.set_view(super::View::Repositories);
            }
        });
    });
    ui.label(RichText::new(blurb).color(p.muted));
    ui.add_space(10.0);
}

fn show_items(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette, is_pull: bool) {
    if is_pull {
        tracked_header(
            app,
            ui,
            p,
            "Pull requests",
            "Pull requests across the repositories you track.",
        );
    } else {
        tracked_header(
            app,
            ui,
            p,
            "Issues",
            "Issues across the repositories you track.",
        );
    }
    app.ensure_tracked_items();

    let tracked = app.tracked_repos_visible();
    if tracked.is_empty() {
        let all_tracked = !app.config.ui.tracked_repos.is_empty();
        card(ui, p, |ui| {
            let message = if all_tracked {
                "No tracked repositories for the selected account. Switch to All accounts or track repositories from this account."
            } else {
                "No tracked repositories yet. Open Repositories and press Track on the repositories whose issues and pull requests you want to follow."
            };
            ui.label(RichText::new(message).color(p.muted));
            ui.add_space(8.0);
            if ui.add(subtle_button(p, "Go to Repositories")).clicked() {
                app.set_view(super::View::Repositories);
            }
        });
        return;
    }

    let query = app.search.trim().to_ascii_lowercase();
    let mut rows: Vec<Row> = Vec::new();
    let mut loading_slots: Vec<String> = Vec::new();
    let mut errors: Vec<String> = Vec::new();
    for tracked in &tracked {
        let key = repo_items_key(&tracked.account_id, &tracked.full_name);
        let slot = format!("{key}:{}", if is_pull { "pulls" } else { "issues" });
        if let Some(error) = app.repository_view.errors.get(&slot) {
            errors.push(format!("{}: {error}", tracked.full_name));
        }
        if app
            .repository_view
            .loading
            .iter()
            .any(|entry| entry == &slot)
        {
            loading_slots.push(tracked.full_name.clone());
        }
        if is_pull {
            if let Some(pulls) = app.repository_view.pulls.get(&key) {
                for pull in pulls {
                    if !query.is_empty()
                        && !pull.title.to_ascii_lowercase().contains(&query)
                        && !tracked.full_name.to_ascii_lowercase().contains(&query)
                        && !pull.author.to_ascii_lowercase().contains(&query)
                    {
                        continue;
                    }
                    rows.push(Row {
                        account_id: tracked.account_id.clone(),
                        repo: tracked.full_name.clone(),
                        item_id: pull.id.clone(),
                        number: pull.number,
                        title: pull.title.clone(),
                        author: pull.author.clone(),
                        labels: pull.labels.clone(),
                        state: pull.state,
                        created_at: pull.created_at,
                        comments: 0,
                        html_url: pull.html_url.clone(),
                    });
                }
            }
        } else if let Some(issues) = app.repository_view.issues.get(&key) {
            for issue in issues {
                if !query.is_empty()
                    && !issue.title.to_ascii_lowercase().contains(&query)
                    && !tracked.full_name.to_ascii_lowercase().contains(&query)
                    && !issue.author.to_ascii_lowercase().contains(&query)
                {
                    continue;
                }
                rows.push(Row {
                    account_id: tracked.account_id.clone(),
                    repo: tracked.full_name.clone(),
                    item_id: issue.id.clone(),
                    number: issue.number,
                    title: issue.title.clone(),
                    author: issue.author.clone(),
                    labels: issue.labels.clone(),
                    state: issue.state,
                    created_at: issue.created_at,
                    comments: issue.comments,
                    html_url: issue.html_url.clone(),
                });
            }
        }
    }
    rows.sort_by_key(|row| std::cmp::Reverse(row.created_at));

    if !errors.is_empty() {
        for error in &errors {
            status_line(ui, p, &format!("Could not load items: {error}"), true);
            ui.add_space(6.0);
        }
        if ui.add(subtle_button(p, "Retry")).clicked() {
            app.retry_tracked_items();
        }
        ui.add_space(8.0);
    }
    if !loading_slots.is_empty() {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(
                RichText::new(format!("Loading items for {}...", loading_slots.join(", ")))
                    .small()
                    .color(p.muted),
            );
        });
        ui.add_space(6.0);
    }

    if rows.is_empty() {
        card(ui, p, |ui| {
            let message = if !loading_slots.is_empty() || !errors.is_empty() {
                "Waiting for tracked repositories to load..."
            } else if !query.is_empty() {
                "No tracked issues or pull requests match the search."
            } else {
                "Nothing here yet."
            };
            ui.label(RichText::new(message).color(p.muted));
        });
        return;
    }

    card(ui, p, |ui| {
        for (index, row) in rows.iter().enumerate() {
            if index > 0 {
                ui.separator();
            }
            ui.horizontal(|ui| {
                state_badge(ui, p, row.state);
                if ui
                    .button(
                        RichText::new(format!("#{} {}", row.number, row.title))
                            .strong()
                            .color(p.text),
                    )
                    .on_hover_text("Open in repository")
                    .clicked()
                {
                    app.open_repository_at(
                        &row.account_id,
                        &row.repo,
                        if is_pull {
                            RepositoryTab::PullRequests
                        } else {
                            RepositoryTab::Issues
                        },
                        Some(row.item_id.clone()),
                    );
                }
            });
            ui.horizontal(|ui| {
                ui.label(RichText::new(&row.repo).small().color(p.muted));
                ui.label(RichText::new("·").small().color(p.muted));
                if ui
                    .button(
                        RichText::new(format!("@{}", row.author))
                            .small()
                            .color(p.brand_strong),
                    )
                    .on_hover_text("View profile and activity")
                    .clicked()
                {
                    app.open_user(&row.account_id, &row.author);
                }
                if let Some(created) = row.created_at {
                    ui.label(
                        RichText::new(super::relative_time(created))
                            .small()
                            .color(p.muted),
                    );
                }
                if row.comments > 0 {
                    ui.label(
                        RichText::new(format!("{} comments", row.comments))
                            .small()
                            .color(p.muted),
                    );
                }
                for label in &row.labels {
                    badge(ui, p, label, p.canvas, p.muted);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    link_button(ui, p, "Open on forge", &row.html_url);
                });
            });
        }
    });
}
