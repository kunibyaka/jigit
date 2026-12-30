//! Repository detail: browse issues and pull requests with an inline preview.

use super::JigitApp;
use super::widgets::{badge, card, forge_dot, link_button, state_badge, status_line};
use crate::demo;
use crate::model::{Issue, ItemState, PullRequest};
use crate::theme::{Palette, subtle_button};
use crate::worker::{Command, repo_items_key};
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

#[derive(Default)]
pub struct RepositoryState {
    pub selection: Option<RepositorySelection>,
    pub tab: RepositoryTab,
    pub issues: HashMap<String, Vec<Issue>>,
    pub pulls: HashMap<String, Vec<PullRequest>>,
    pub loading: Vec<String>,
    pub errors: HashMap<String, String>,
    pub selected_item: Option<String>,
}

impl JigitApp {
    pub fn open_repository(&mut self, account_id: &str, full_name: &str) {
        self.repository_view.selection = Some(RepositorySelection {
            account_id: account_id.to_owned(),
            full_name: full_name.to_owned(),
        });
        self.repository_view.tab = RepositoryTab::Issues;
        self.repository_view.selected_item = None;
        self.set_view(super::View::Repository);
    }

    pub fn retry_repository_load(&mut self) {
        self.ensure_repo_items(true);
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
    let repo = app
        .combined_repos()
        .into_iter()
        .find(|r| r.account_id == selection.account_id && r.full_name == selection.full_name);
    app.ensure_repo_items(false);

    ui.horizontal(|ui| {
        if ui.add(subtle_button(p, "Back")).clicked() {
            app.set_view(super::View::Repositories);
        }
        ui.add_space(4.0);
        let forge = app.forge_for(&selection.account_id);
        forge_dot(ui, p, &forge);
        ui.label(RichText::new(&selection.full_name).heading().color(p.text));
        if let Some(repo) = &repo {
            if repo.private {
                badge(ui, p, "private", p.canvas, p.muted);
            }
            if repo.fork {
                badge(ui, p, "fork", p.canvas, p.muted);
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if let Some(repo) = &repo {
                link_button(ui, p, "Open on forge", &repo.html_url);
            }
        });
    });
    if let Some(description) = repo.as_ref().and_then(|r| r.description.as_deref()) {
        ui.label(RichText::new(description).color(p.muted));
    }
    ui.add_space(10.0);

    let issue_count = app.repository_view.issues.get(&key).map(Vec::len);
    let pull_count = app.repository_view.pulls.get(&key).map(Vec::len);
    ui.horizontal(|ui| {
        for (tab, label) in [
            (
                RepositoryTab::Issues,
                match issue_count {
                    Some(count) => format!("Issues ({count})"),
                    None => "Issues".to_owned(),
                },
            ),
            (
                RepositoryTab::PullRequests,
                match pull_count {
                    Some(count) => format!("Pull requests ({count})"),
                    None => "Pull requests".to_owned(),
                },
            ),
        ] {
            let selected = app.repository_view.tab == tab;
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
                app.repository_view.tab = tab;
                app.repository_view.selected_item = None;
            }
        }
    });
    ui.add_space(10.0);

    let tab = app.repository_view.tab;
    let slot = tab.slot(&key);
    if let Some(error) = app.repository_view.errors.get(&slot).cloned() {
        status_line(ui, p, &format!("Could not load items: {error}"), true);
        ui.add_space(8.0);
        if ui.add(subtle_button(p, "Retry")).clicked() {
            app.retry_repository_load();
        }
        return;
    }

    match tab {
        RepositoryTab::Issues => match app.repository_view.issues.get(&key).cloned() {
            Some(issues) => show_issues(app, ui, p, &issues),
            None => loading_state(ui, p, &app.repository_view.loading, &slot, "issues"),
        },
        RepositoryTab::PullRequests => match app.repository_view.pulls.get(&key).cloned() {
            Some(pulls) => show_pulls(app, ui, p, &pulls),
            None => loading_state(ui, p, &app.repository_view.loading, &slot, "pull requests"),
        },
    }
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
                    if ui.selectable_label(is_selected, label).clicked() {
                        app.repository_view.selected_item = Some(issue.id.clone());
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
                    ui.label(
                        RichText::new(format!("opened by @{}", issue.author))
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
                });
                if !issue.labels.is_empty() {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        for label in &issue.labels {
                            badge(ui, p, label, p.canvas, p.muted);
                        }
                    });
                }
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(8.0);
                let body = issue
                    .body
                    .as_deref()
                    .map(str::trim)
                    .filter(|body| !body.is_empty());
                match body {
                    Some(body) => {
                        ui.label(RichText::new(body).color(p.text));
                    }
                    None => {
                        ui.label(RichText::new("No description provided.").color(p.muted));
                    }
                }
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
                    if ui.selectable_label(is_selected, label).clicked() {
                        app.repository_view.selected_item = Some(pull.id.clone());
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
                    ui.label(
                        RichText::new(format!("opened by @{}", pull.author))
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
                ui.horizontal(|ui| {
                    badge(
                        ui,
                        p,
                        &format!("{} -> {}", pull.head, pull.base),
                        p.brand_soft,
                        p.brand_strong,
                    );
                });
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(8.0);
                let body = pull
                    .body
                    .as_deref()
                    .map(str::trim)
                    .filter(|body| !body.is_empty());
                match body {
                    Some(body) => {
                        ui.label(RichText::new(body).color(p.text));
                    }
                    None => {
                        ui.label(RichText::new("No description provided.").color(p.muted));
                    }
                }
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
