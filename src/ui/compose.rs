//! Issue and pull request composer.

use super::JigitApp;
use super::widgets::card;
use crate::model::{Issue, PullRequest};
use crate::theme::{Palette, primary_button};
use egui::RichText;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ComposeMode {
    #[default]
    Issue,
    PullRequest,
}

impl ComposeMode {
    fn label(self) -> &'static str {
        match self {
            Self::Issue => "New issue",
            Self::PullRequest => "New pull request",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct ComposeForm {
    pub mode: ComposeMode,
    pub account_id: String,
    pub repo: String,
    pub title: String,
    pub body: String,
    pub head: String,
    pub base: String,
    pub draft: bool,
}

#[derive(Clone, Debug)]
pub enum CreatedItem {
    Issue(Issue),
    PullRequest(PullRequest),
}

pub fn show(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette) {
    ui.label(
        RichText::new(app.compose.mode.label())
            .heading()
            .color(p.text),
    );
    ui.label(
        RichText::new("Pick an account and repository, then write the details.").color(p.muted),
    );
    ui.add_space(10.0);

    ui.horizontal(|ui| {
        for mode in [ComposeMode::Issue, ComposeMode::PullRequest] {
            let selected = app.compose.mode == mode;
            let label = if mode == ComposeMode::Issue {
                "Issue"
            } else {
                "Pull request"
            };
            if ui
                .add(
                    crate::theme::subtle_button(
                        p,
                        RichText::new(label).color(if selected { p.on_brand } else { p.text }),
                    )
                    .fill(if selected { p.brand } else { p.panel }),
                )
                .clicked()
            {
                app.compose.mode = mode;
            }
        }
    });
    ui.add_space(10.0);

    let accounts = app.all_accounts();
    if accounts.is_empty() {
        card(ui, p, |ui| {
            ui.label(RichText::new("Connect an account first.").color(p.muted));
        });
        return;
    }

    if !app.compose.account_id.is_empty()
        && !accounts.iter().any(|a| a.id == app.compose.account_id)
    {
        app.compose.account_id.clear();
    }
    if app.compose.account_id.is_empty() {
        app.compose.account_id = accounts[0].id.clone();
    }

    card(ui, p, |ui| {
        egui::ComboBox::new(
            "compose_account",
            RichText::new("Account").small().strong().color(p.muted),
        )
        .selected_text(
            accounts
                .iter()
                .find(|a| a.id == app.compose.account_id)
                .map(|a| format!("{} · {} ({})", a.label(), a.username, a.forge))
                .unwrap_or_else(|| "Select account".into()),
        )
        .show_ui(ui, |ui| {
            for account in &accounts {
                ui.selectable_value(
                    &mut app.compose.account_id,
                    account.id.clone(),
                    format!(
                        "{} · {} ({})",
                        account.label(),
                        account.username,
                        account.forge
                    ),
                );
            }
        });
        ui.add_space(8.0);

        let repos = app
            .workspace_for(&app.compose.account_id)
            .map(|w| w.repos.clone())
            .unwrap_or_default();
        if !repos.is_empty() {
            let selected = if app.compose.repo.is_empty() {
                "Choose or type a repository".to_owned()
            } else {
                app.compose.repo.clone()
            };
            egui::ComboBox::new(
                "compose_repo",
                RichText::new("Repository").small().strong().color(p.muted),
            )
            .selected_text(selected)
            .show_ui(ui, |ui| {
                for repo in &repos {
                    ui.selectable_value(
                        &mut app.compose.repo,
                        repo.full_name.clone(),
                        &repo.full_name,
                    );
                }
            });
            ui.add_space(4.0);
        }
        let repo_label = ui.label(
            RichText::new("Repository (owner/name)")
                .small()
                .strong()
                .color(p.muted),
        );
        ui.add(egui::TextEdit::singleline(&mut app.compose.repo).hint_text("owner/repository"))
            .labelled_by(repo_label.id);

        ui.add_space(8.0);
        let title_label = ui.label(RichText::new("Title").small().strong().color(p.muted));
        ui.add(
            egui::TextEdit::singleline(&mut app.compose.title)
                .hint_text("A concise, descriptive title"),
        )
        .labelled_by(title_label.id);

        ui.add_space(8.0);
        let desc_label = ui.label(RichText::new("Description").small().strong().color(p.muted));
        ui.add(
            egui::TextEdit::multiline(&mut app.compose.body)
                .desired_rows(5)
                .hint_text("Markdown is supported by both forges"),
        )
        .labelled_by(desc_label.id);

        if app.compose.mode == ComposeMode::PullRequest {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    let head_label =
                        ui.label(RichText::new("Head branch").small().strong().color(p.muted));
                    ui.add(
                        egui::TextEdit::singleline(&mut app.compose.head)
                            .hint_text("feature/my-change"),
                    )
                    .labelled_by(head_label.id);
                });
                ui.add_space(10.0);
                ui.vertical(|ui| {
                    let base_label =
                        ui.label(RichText::new("Base branch").small().strong().color(p.muted));
                    ui.add(egui::TextEdit::singleline(&mut app.compose.base).hint_text("main"))
                        .labelled_by(base_label.id);
                });
            });
            ui.add_space(4.0);
            ui.checkbox(&mut app.compose.draft, "Create as draft");
            ui.label(
                RichText::new("Both branches must already exist on the remote forge.")
                    .small()
                    .color(p.muted),
            );
        }

        ui.add_space(12.0);
        let ready = !app.compose.title.trim().is_empty()
            && !app.compose.repo.trim().is_empty()
            && (app.compose.mode == ComposeMode::Issue
                || (!app.compose.head.trim().is_empty() && !app.compose.base.trim().is_empty()));
        if ui
            .add_enabled(ready, primary_button(p, app.compose.mode.label()))
            .clicked()
        {
            app.submit_compose();
        }
    });

    if !app.created_items.is_empty() {
        ui.add_space(16.0);
        super::widgets::section_title(ui, p, "Created in this session", None);
        ui.add_space(6.0);
        card(ui, p, |ui| {
            for item in &app.created_items {
                match item {
                    CreatedItem::Issue(issue) => {
                        ui.horizontal(|ui| {
                            super::widgets::state_badge(ui, p, issue.state);
                            ui.label(RichText::new(&issue.title).strong().color(p.text));
                            ui.label(
                                RichText::new(format!(
                                    "#{} · {}",
                                    issue.number, issue.repo_full_name
                                ))
                                .small()
                                .color(p.muted),
                            );
                        });
                    }
                    CreatedItem::PullRequest(pr) => {
                        ui.horizontal(|ui| {
                            super::widgets::state_badge(ui, p, pr.state);
                            ui.label(RichText::new(&pr.title).strong().color(p.text));
                            ui.label(
                                RichText::new(format!(
                                    "#{} · {} -> {}",
                                    pr.number, pr.head, pr.base
                                ))
                                .small()
                                .color(p.muted),
                            );
                        });
                    }
                }
            }
        });
    }
}

impl JigitApp {
    pub fn submit_compose(&mut self) {
        let account_id = self.compose.account_id.clone();
        let Some(account) = self.all_accounts().into_iter().find(|a| a.id == account_id) else {
            self.set_status("Select an account first.", true);
            return;
        };
        let repo = self.compose.repo.trim().to_owned();
        let title = self.compose.title.trim().to_owned();
        let body = self.compose.body.clone();

        if self.is_demo(&account.id) {
            match self.compose.mode {
                ComposeMode::Issue => {
                    self.created_items
                        .push(CreatedItem::Issue(crate::demo::demo_issue(
                            &repo,
                            &title,
                            &body,
                            &account.id,
                        )));
                }
                ComposeMode::PullRequest => {
                    self.created_items
                        .push(CreatedItem::PullRequest(crate::demo::demo_pull(
                            &repo,
                            &title,
                            &body,
                            self.compose.head.trim(),
                            self.compose.base.trim(),
                            self.compose.draft,
                            &account.id,
                        )));
                }
            }
            self.set_status("Demo: created locally (no network request).", false);
            self.compose.title.clear();
            self.compose.body.clear();
            return;
        }

        match self.compose.mode {
            ComposeMode::Issue => {
                self.worker.send(crate::worker::Command::CreateIssue {
                    account,
                    repo,
                    title,
                    body,
                });
            }
            ComposeMode::PullRequest => {
                self.worker.send(crate::worker::Command::CreatePullRequest {
                    account,
                    repo,
                    title,
                    body,
                    head: self.compose.head.trim().to_owned(),
                    base: self.compose.base.trim().to_owned(),
                    draft: self.compose.draft,
                });
            }
        }
        self.set_status("Submitting...", false);
    }
}
