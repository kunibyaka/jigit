//! Owner/user profile page with repositories (works for users and organizations).

use super::JigitApp;
use super::View;
use super::widgets::{
    badge, card, clickable_name, forge_dot, link_button, section_title, status_line,
};
use crate::demo;
use crate::i18n::tr;
use crate::model::{Account, ForgeKind, OwnerProfile, Repo, UserProfile};
use crate::theme::{Palette, subtle_button};
use crate::tr_fmt;
use crate::worker::Command;
use chrono::{Duration, Utc};
use egui::RichText;

pub struct OwnerState {
    pub account_id: String,
    pub username: String,
    pub loading: bool,
    pub profile: Option<UserProfile>,
    pub is_organization: bool,
    pub repos: Vec<Repo>,
    pub error: Option<String>,
    pub return_view: View,
}

impl Default for OwnerState {
    fn default() -> Self {
        Self {
            account_id: String::new(),
            username: String::new(),
            loading: false,
            profile: None,
            is_organization: false,
            repos: Vec::new(),
            error: None,
            return_view: View::Dashboard,
        }
    }
}

fn demo_owner_profile(account: &Account, username: &str) -> OwnerProfile {
    let now = Utc::now();
    let workspace = demo::workspace();
    let prefix = tr_fmt!("{}/", username);
    let repos: Vec<Repo> = workspace
        .repos
        .into_iter()
        .filter(|repo| repo.full_name.starts_with(&prefix))
        .collect();
    let is_organization = matches!(username, "acme" | "coop");
    let display_name = match username {
        "mira" => "Mira Solis".to_owned(),
        "acme" => "Acme Collective".to_owned(),
        "coop" => "Commons Co-op".to_owned(),
        other => other.to_owned(),
    };
    let profile = UserProfile {
        login: username.to_owned(),
        name: Some(display_name),
        bio: Some(tr_fmt!(
            "Demo profile for @{}. Click a repository below to open it in Jigit.",
            username
        )),
        avatar_url: None,
        html_url: tr_fmt!("{}/{username}", account.web_base()),
        public_repos: repos.len() as u64,
        followers: if is_organization { 128 } else { 34 },
        following: if is_organization { 0 } else { 12 },
        created_at: Some(now - Duration::days(320)),
    };
    OwnerProfile {
        profile,
        is_organization,
        repos,
    }
}

impl JigitApp {
    pub fn open_owner_profile(&mut self, account_id: &str, username: &str) {
        let username = username.trim().trim_start_matches('@');
        if username.is_empty() {
            return;
        }
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == account_id)
        else {
            self.set_status(tr("Account not found."), true);
            return;
        };
        let return_view = if self.view == View::Owner {
            self.owner.return_view
        } else {
            self.view
        };
        self.owner.return_view = return_view;
        self.owner.account_id = account_id.to_owned();
        self.owner.username = username.to_owned();
        self.owner.profile = None;
        self.owner.is_organization = false;
        self.owner.repos.clear();
        self.owner.error = None;
        self.set_view(View::Owner);
        if self.is_demo(&account.id) {
            let demo_profile = demo_owner_profile(&account, username);
            self.owner.profile = Some(demo_profile.profile);
            self.owner.is_organization = demo_profile.is_organization;
            self.owner.repos = demo_profile.repos;
            self.owner.loading = false;
            return;
        }
        self.owner.loading = true;
        self.worker.send(Command::LoadOwnerProfile {
            account,
            username: username.to_owned(),
        });
    }

    pub fn retry_owner_profile(&mut self) {
        if self.owner.username.is_empty() {
            return;
        }
        let account_id = self.owner.account_id.clone();
        let username = self.owner.username.clone();
        self.owner.loading = false;
        self.owner.error = None;
        self.owner.profile = None;
        self.owner.repos.clear();
        if let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == account_id)
        {
            if self.is_demo(&account.id) {
                let demo_profile = demo_owner_profile(&account, &username);
                self.owner.profile = Some(demo_profile.profile);
                self.owner.is_organization = demo_profile.is_organization;
                self.owner.repos = demo_profile.repos;
            } else {
                self.owner.loading = true;
                self.worker
                    .send(Command::LoadOwnerProfile { account, username });
            }
        }
    }

    pub fn apply_owner_profile(
        &mut self,
        account_id: String,
        username: String,
        result: Result<OwnerProfile, String>,
    ) {
        if self.owner.account_id != account_id || self.owner.username != username {
            return;
        }
        self.owner.loading = false;
        match result {
            Ok(profile) => {
                self.owner.error = None;
                self.owner.profile = Some(profile.profile);
                self.owner.is_organization = profile.is_organization;
                self.owner.repos = profile.repos;
            }
            Err(err) => {
                self.owner.profile = None;
                self.owner.repos.clear();
                self.owner.error = Some(err);
            }
        }
    }
}

pub fn show(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette) {
    ui.horizontal(|ui| {
        if ui
            .add(subtle_button(p, tr("< Back")))
            .on_hover_text(tr("Go back (same as Escape)"))
            .clicked()
        {
            app.go_back();
        }
        ui.label(RichText::new(tr("Profile")).heading().color(p.text));
    });
    ui.add_space(8.0);

    if let Some(error) = app.owner.error.clone() {
        status_line(ui, p, &tr_fmt!("Could not load profile: {}", error), true);
        ui.add_space(8.0);
        if ui.add(subtle_button(p, tr("Retry"))).clicked() {
            app.retry_owner_profile();
        }
        return;
    }
    if app.owner.loading {
        card(ui, p, |ui| {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(tr("Loading profile and repositories...")).color(p.muted));
            });
        });
        return;
    }
    let Some(profile) = app.owner.profile.clone() else {
        card(ui, p, |ui| {
            ui.label(RichText::new(tr("No profile selected.")).color(p.muted));
        });
        return;
    };
    let account_id = app.owner.account_id.clone();
    let is_organization = app.owner.is_organization;
    let repo_count = app.owner.repos.len();
    let forge = app
        .all_accounts()
        .into_iter()
        .find(|account| account.id == account_id)
        .map(|account| account.forge)
        .unwrap_or_else(|| ForgeKind::GITHUB.into());
    app.ensure_avatar(profile.avatar_url.as_deref());
    let texture = app.avatar_texture(profile.avatar_url.as_deref());

    card(ui, p, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(112.0, 112.0), egui::Sense::hover());
            super::avatars::paint_avatar(
                ui,
                rect,
                p,
                &profile
                    .login
                    .chars()
                    .next()
                    .unwrap_or('?')
                    .to_uppercase()
                    .collect::<String>(),
                &forge,
                texture.as_ref(),
                22.0,
                42.0,
            );
            ui.add_space(12.0);
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(
                            profile
                                .name
                                .clone()
                                .unwrap_or_else(|| profile.login.clone()),
                        )
                        .size(22.0)
                        .strong()
                        .color(p.text),
                    );
                    badge(
                        ui,
                        p,
                        if is_organization {
                            "organization"
                        } else {
                            "user"
                        },
                        p.brand_soft,
                        p.brand_strong,
                    );
                });
                ui.label(RichText::new(tr_fmt!("@{}", profile.login)).color(p.muted));
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(tr_fmt!("{} repositories", profile.public_repos))
                            .small()
                            .color(p.muted),
                    );
                    ui.label(RichText::new(tr("·")).small().color(p.muted));
                    ui.label(
                        RichText::new(tr_fmt!("{} followers", profile.followers))
                            .small()
                            .color(p.muted),
                    );
                    ui.label(RichText::new(tr("·")).small().color(p.muted));
                    ui.label(
                        RichText::new(tr_fmt!("{} following", profile.following))
                            .small()
                            .color(p.muted),
                    );
                    if let Some(created) = profile.created_at {
                        ui.label(RichText::new(tr("·")).small().color(p.muted));
                        ui.label(
                            RichText::new(tr_fmt!("Joined {}", created.format("%b %d, %Y")))
                                .small()
                                .color(p.muted),
                        );
                    }
                });
                ui.add_space(4.0);
                link_button(ui, p, tr("Open profile on forge"), &profile.html_url);
            });
        });
        if let Some(bio) = profile.bio.as_deref().filter(|bio| !bio.trim().is_empty()) {
            ui.add_space(8.0);
            super::markdown::render_markdown(app, ui, p, bio);
        }
    });
    ui.add_space(16.0);

    section_title(
        ui,
        p,
        tr("Repositories"),
        Some(&tr_fmt!("{} public", repo_count)),
    );
    ui.add_space(6.0);
    card(ui, p, |ui| {
        ui.set_min_width(ui.available_width());
        if repo_count == 0 {
            ui.label(
                RichText::new(tr("No public repositories found for this profile.")).color(p.muted),
            );
        }
        for index in 0..repo_count {
            let Some(repo) = app.owner.repos.get(index).cloned() else {
                continue;
            };
            if index > 0 {
                ui.separator();
            }
            ui.horizontal(|ui| {
                forge_dot(ui, p, &repo.forge);
                if clickable_name(ui, p, &repo.full_name, true)
                    .on_hover_text(tr("Open repository in Jigit"))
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
                if let Some(language) = &repo.language {
                    ui.label(RichText::new(language).small().color(p.muted));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(updated) = repo.updated_at {
                        ui.label(
                            RichText::new(super::relative_time(updated))
                                .small()
                                .color(p.muted),
                        );
                    }
                    link_button(ui, p, tr("Open on forge"), &repo.html_url);
                    ui.label(
                        RichText::new(tr_fmt!(
                            "{} stars · {} forks · {} issues",
                            repo.stars,
                            repo.forks,
                            repo.open_issues
                        ))
                        .small()
                        .color(p.muted),
                    );
                });
            });
            if let Some(description) = &repo.description {
                ui.label(RichText::new(description).small().color(p.muted));
            }
        }
    });
}
