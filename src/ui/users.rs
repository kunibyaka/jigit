//! User profile and daily activity heatmap.

use super::JigitApp;
use super::widgets::{card, link_button, status_line};
use crate::demo;
use crate::model::{ActivityDay, ForgeKind, UserOverview};
use crate::theme::{Palette, primary_button, subtle_button};
use crate::worker::{Command, user_key};
use chrono::{Datelike, Duration, NaiveDate, Utc};
use egui::{Color32, RichText, Vec2};
use std::collections::{BTreeSet, HashMap};

#[derive(Default)]
pub struct UserViewState {
    pub account_id: Option<String>,
    pub username: String,
    pub requested_key: Option<String>,
    pub overview: Option<UserOverview>,
    pub loading: bool,
    pub error: Option<String>,
}

/// Profile load state for the Dashboard's active account.
#[derive(Default)]
pub struct ProfileSlot {
    pub key: Option<String>,
    pub loading: bool,
    pub overview: Option<UserOverview>,
    pub error: Option<String>,
}

impl JigitApp {
    pub fn ensure_dashboard_profile(&mut self) {
        let Some(account) = self.active_account() else {
            return;
        };
        let key = user_key(&account.id, &account.username);
        let settled = self.dashboard_profile.key.as_deref() == Some(key.as_str())
            && (self.dashboard_profile.loading
                || self.dashboard_profile.overview.is_some()
                || self.dashboard_profile.error.is_some());
        if settled {
            return;
        }
        self.dashboard_profile.key = Some(key);
        self.dashboard_profile.overview = None;
        self.dashboard_profile.error = None;
        if self.is_demo(&account.id) {
            self.dashboard_profile.loading = false;
            self.dashboard_profile.overview =
                Some(demo::user_overview(&account, &account.username));
        } else {
            self.dashboard_profile.loading = true;
            let username = account.username.clone();
            self.worker
                .send(Command::LoadUserOverview { account, username });
        }
    }

    pub fn retry_dashboard_profile(&mut self) {
        self.dashboard_profile.key = None;
        self.dashboard_profile.loading = false;
        self.dashboard_profile.overview = None;
        self.dashboard_profile.error = None;
        self.ensure_dashboard_profile();
    }
}

impl JigitApp {
    pub fn open_user(&mut self, account_id: &str, username: &str) {
        let username = username.trim().trim_start_matches('@').to_owned();
        if username.is_empty() {
            return;
        }
        self.user_view.account_id = Some(account_id.to_owned());
        self.user_view.username = username.clone();
        let key = user_key(account_id, &username);
        self.user_view.requested_key = Some(key);
        self.user_view.overview = None;
        self.user_view.error = None;
        let Some(account) = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == account_id)
        else {
            self.user_view.loading = false;
            self.user_view.error = Some("Account not found.".into());
            self.set_view(super::View::People);
            return;
        };
        if self.is_demo(&account.id) {
            self.user_view.loading = false;
            self.user_view.overview = Some(demo::user_overview(&account, &username));
        } else {
            self.user_view.loading = true;
            self.worker
                .send(Command::LoadUserOverview { account, username });
        }
        self.set_view(super::View::People);
    }

    pub fn retry_user(&mut self) {
        let Some(account_id) = self.user_view.account_id.clone() else {
            return;
        };
        let username = self.user_view.username.clone();
        self.open_user(&account_id, &username);
    }

    pub fn apply_user_loaded(&mut self, key: String, result: Result<UserOverview, String>) {
        if self.dashboard_profile.key.as_deref() == Some(key.as_str()) {
            self.dashboard_profile.loading = false;
            match &result {
                Ok(overview) => {
                    self.dashboard_profile.overview = Some(overview.clone());
                    self.dashboard_profile.error = None;
                }
                Err(err) => {
                    self.dashboard_profile.overview = None;
                    self.dashboard_profile.error = Some(err.clone());
                }
            }
        }
        if self.user_view.requested_key.as_deref() != Some(key.as_str()) {
            return;
        }
        self.user_view.loading = false;
        match result {
            Ok(overview) => {
                self.user_view.error = None;
                self.user_view.overview = Some(overview);
            }
            Err(err) => {
                self.user_view.error = Some(err);
            }
        }
    }
}

pub fn show(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette) {
    ui.label(RichText::new("People").heading().color(p.text));
    ui.label(
        RichText::new("Pick a user on a connected forge to view their profile and activity.")
            .color(p.muted),
    );
    ui.add_space(10.0);

    card(ui, p, |ui| {
        let accounts = app.all_accounts();
        if accounts.is_empty() {
            ui.label(RichText::new("Connect an account first.").color(p.muted));
            return;
        }
        if app
            .user_view
            .account_id
            .as_ref()
            .is_none_or(|id| !accounts.iter().any(|account| &account.id == id))
        {
            app.user_view.account_id = Some(accounts[0].id.clone());
        }
        ui.horizontal(|ui| {
            egui::ComboBox::new(
                "people_account",
                RichText::new("Account").small().strong().color(p.muted),
            )
            .selected_text(
                accounts
                    .iter()
                    .find(|account| Some(&account.id) == app.user_view.account_id.as_ref())
                    .map(|account| {
                        format!(
                            "{} · @{} ({})",
                            account.label(),
                            account.username,
                            account.forge
                        )
                    })
                    .unwrap_or_else(|| "Select account".into()),
            )
            .show_ui(ui, |ui| {
                for account in &accounts {
                    ui.selectable_value(
                        &mut app.user_view.account_id,
                        Some(account.id.clone()),
                        format!(
                            "{} · @{} ({})",
                            account.label(),
                            account.username,
                            account.forge
                        ),
                    );
                }
            });
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let label = ui.label(RichText::new("Username").small().strong().color(p.muted));
            let response = ui
                .add(
                    egui::TextEdit::singleline(&mut app.user_view.username)
                        .hint_text("username")
                        .desired_width(220.0),
                )
                .labelled_by(label.id);
            let enter =
                response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            let ready = !app.user_view.username.trim().is_empty();
            let clicked = ui
                .add_enabled(ready, primary_button(p, "View profile"))
                .clicked();
            if (clicked || (enter && ready))
                && let Some(account_id) = app.user_view.account_id.clone()
            {
                let username = app.user_view.username.trim().to_owned();
                app.open_user(&account_id, &username);
            }
        });
        let known = known_users(app);
        if !known.is_empty() {
            ui.add_space(8.0);
            ui.label(
                RichText::new("Known users from connected accounts and loaded work")
                    .small()
                    .color(p.muted),
            );
            ui.horizontal_wrapped(|ui| {
                for (account_id, username) in known {
                    let forge = app.forge_for(&account_id);
                    let forge_name = match forge.as_str() {
                        ForgeKind::GITHUB => "GitHub",
                        ForgeKind::CODEBERG => "Codeberg",
                        other => other,
                    };
                    let key = user_key(&account_id, &username);
                    let selected = app.user_view.requested_key.as_deref() == Some(key.as_str());
                    let fill = if selected { p.brand } else { p.panel };
                    let color = if selected { p.on_brand } else { p.text };
                    if ui
                        .add(
                            subtle_button(
                                p,
                                RichText::new(format!("@{username} ({forge_name})")).color(color),
                            )
                            .fill(fill),
                        )
                        .clicked()
                    {
                        app.open_user(&account_id, &username);
                    }
                }
            });
        }
    });
    ui.add_space(12.0);

    if app.user_view.loading {
        card(ui, p, |ui| {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(
                    RichText::new("Loading profile and activity...")
                        .small()
                        .color(p.muted),
                );
            });
        });
        return;
    }
    if let Some(error) = app.user_view.error.clone() {
        status_line(ui, p, &format!("Could not load profile: {error}"), true);
        ui.add_space(8.0);
        if ui.add(subtle_button(p, "Retry")).clicked() {
            app.retry_user();
        }
        return;
    }
    let Some(overview) = app.user_view.overview.clone() else {
        card(ui, p, |ui| {
            ui.label(
                RichText::new("Choose an account and a user above, or pick a known user.")
                    .color(p.muted),
            );
        });
        return;
    };
    let forge = app
        .user_view
        .account_id
        .as_deref()
        .map(|account_id| app.forge_for(account_id))
        .unwrap_or_else(|| ForgeKind::GITHUB.into());
    let avatar_url = overview.profile.avatar_url.clone();
    app.ensure_avatar(avatar_url.as_deref());
    let avatar_texture = app.avatar_texture(avatar_url.as_deref());
    profile_card(app, ui, p, &overview, &forge, avatar_texture.as_ref());
    ui.add_space(12.0);
    activity_card(ui, p, &overview.activity);
}

fn account_for_key<'a>(account_ids: &'a [String], key: &str) -> Option<&'a str> {
    account_ids
        .iter()
        .find(|account_id| key.starts_with(&format!("{account_id}:")))
        .map(String::as_str)
}

fn known_users(app: &JigitApp) -> Vec<(String, String)> {
    let mut seen = BTreeSet::new();
    let mut users = Vec::new();
    let mut push = |account_id: &str, username: &str| {
        let username = username.trim().trim_start_matches('@');
        if !username.is_empty()
            && seen.insert((account_id.to_owned(), username.to_ascii_lowercase()))
        {
            users.push((account_id.to_owned(), username.to_owned()));
        }
    };
    let accounts = app.all_accounts();
    for account in &accounts {
        push(&account.id, &account.username);
        if app.is_demo(&account.id) {
            for username in demo::assignees_for() {
                push(&account.id, &username);
            }
        }
    }
    let account_ids: Vec<String> = accounts.iter().map(|account| account.id.clone()).collect();
    for (key, issues) in &app.repository_view.issues {
        let Some(account_id) = account_for_key(&account_ids, key) else {
            continue;
        };
        for issue in issues {
            push(account_id, &issue.author);
            for assignee in &issue.assignees {
                push(account_id, assignee);
            }
        }
    }
    for (key, pulls) in &app.repository_view.pulls {
        let Some(account_id) = account_for_key(&account_ids, key) else {
            continue;
        };
        for pull in pulls {
            push(account_id, &pull.author);
            for assignee in &pull.assignees {
                push(account_id, assignee);
            }
        }
    }
    for (key, assignees) in &app.repository_view.assignees {
        let Some(account_id) = account_for_key(&account_ids, key) else {
            continue;
        };
        for assignee in assignees {
            push(account_id, assignee);
        }
    }
    for (key, comments) in &app.repository_view.comments {
        let Some(account_id) = account_for_key(&account_ids, key) else {
            continue;
        };
        for comment in comments {
            push(account_id, &comment.author);
        }
    }
    for (key, reviews) in &app.repository_view.reviews {
        let Some(account_id) = account_for_key(&account_ids, key) else {
            continue;
        };
        for review in reviews {
            push(account_id, &review.author);
        }
    }
    users
}

fn profile_card(
    app: &mut JigitApp,
    ui: &mut egui::Ui,
    p: &Palette,
    overview: &UserOverview,
    forge: &ForgeKind,
    avatar_texture: Option<&egui::TextureHandle>,
) {
    let profile = &overview.profile;
    card(ui, p, |ui| {
        ui.horizontal(|ui| {
            let initials: String = profile
                .login
                .chars()
                .filter(|ch| ch.is_alphanumeric())
                .take(2)
                .collect::<String>()
                .to_uppercase();
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(84.0), egui::Sense::hover());
            super::avatars::paint_avatar(ui, rect, p, &initials, forge, avatar_texture, 16.0, 30.0);
            let _ = ui.painter().rect_stroke(
                rect.expand(3.0),
                19.0,
                egui::Stroke::new(1.5, p.brand),
                egui::StrokeKind::Outside,
            );
            ui.add_space(8.0);
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(
                        profile
                            .name
                            .clone()
                            .filter(|name| !name.trim().is_empty())
                            .unwrap_or_else(|| profile.login.clone()),
                    )
                    .heading()
                    .color(p.text),
                );
                ui.label(RichText::new(format!("@{}", profile.login)).color(p.muted));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                link_button(ui, p, "Open profile", &profile.html_url);
            });
        });
        if let Some(bio) = profile.bio.as_deref().filter(|bio| !bio.trim().is_empty()) {
            ui.add_space(6.0);
            super::markdown::render_markdown(app, ui, p, bio);
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("{} public repositories", profile.public_repos))
                    .small()
                    .color(p.muted),
            );
            ui.label(
                RichText::new(format!("{} followers", profile.followers))
                    .small()
                    .color(p.muted),
            );
            ui.label(
                RichText::new(format!("{} following", profile.following))
                    .small()
                    .color(p.muted),
            );
            if let Some(created) = profile.created_at {
                ui.label(
                    RichText::new(format!("joined {}", created.format("%b %Y")))
                        .small()
                        .color(p.muted),
                );
            }
        });
    });
}

fn activity_level_color(p: &Palette, level: u32) -> Color32 {
    match level {
        0 => super::lerp_color(p.panel, p.border, 0.55),
        1 => super::lerp_color(p.border, p.brand, 0.35),
        2 => super::lerp_color(p.border, p.brand, 0.65),
        3 => p.brand,
        4 => p.brand_strong,
        _ => p.gold,
    }
}

fn activity_color(p: &Palette, count: u32) -> Color32 {
    let level = match count {
        0 => 0,
        1..=2 => 1,
        3..=5 => 2,
        6..=9 => 3,
        10..=19 => 4,
        _ => 5,
    };
    activity_level_color(p, level)
}

pub(crate) fn activity_card(ui: &mut egui::Ui, p: &Palette, activity: &[ActivityDay]) {
    let counts: HashMap<NaiveDate, u32> =
        activity.iter().map(|day| (day.date, day.count)).collect();
    let total: u32 = activity.iter().map(|day| day.count).sum();
    card(ui, p, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Activity").strong().color(p.text));
            ui.label(
                RichText::new(format!("{total} contributions in the last year"))
                    .small()
                    .color(p.muted),
            );
        });
        ui.label(
            RichText::new(
                "One cube = one day (UTC), based on public activity reported by the forge.",
            )
            .small()
            .color(p.muted),
        );
        ui.add_space(8.0);
        let today = Utc::now().date_naive();
        let days_since_monday = i64::from(today.weekday().num_days_from_monday());
        let start = today - Duration::days(days_since_monday) - Duration::weeks(52);
        let cell = 13.0;
        let gap = 3.0;
        egui::ScrollArea::horizontal()
            .id_salt("activity_heatmap")
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(gap, gap);
                    for week in 0..53 {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = gap;
                            for weekday in 0..7 {
                                let date = start + Duration::days(i64::from(week) * 7 + weekday);
                                if date > today {
                                    ui.add_space(cell);
                                    continue;
                                }
                                let count = counts.get(&date).copied().unwrap_or(0);
                                let (rect, response) =
                                    ui.allocate_exact_size(Vec2::splat(cell), egui::Sense::hover());
                                ui.painter()
                                    .rect_filled(rect, 2.0, activity_color(p, count));
                                let _ = response.on_hover_text(format!(
                                    "{}: {} event(s)",
                                    date.format("%Y-%m-%d"),
                                    count
                                ));
                            }
                        });
                    }
                });
            });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Less").small().color(p.muted));
            for level in 0..=5 {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(11.0), egui::Sense::hover());
                ui.painter()
                    .rect_filled(rect, 2.0, activity_level_color(p, level));
            }
            ui.label(RichText::new("More").small().color(p.muted));
        });
    });
}
