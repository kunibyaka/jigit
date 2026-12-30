//! Main page: Codeberg-style profile overview for the active account.

use super::JigitApp;
use super::widgets::{card, forge_dot, link_button, section_title, status_line};
use crate::demo;
use crate::model::{Account, UserOverview};
use crate::theme::{Palette, primary_button, subtle_button};
use egui::{RichText, Vec2};

pub fn show(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette) {
    let Some(account) = app.active_account() else {
        card(ui, p, |ui| {
            ui.label(RichText::new("No account selected.").color(p.muted));
        });
        return;
    };
    app.ensure_dashboard_profile();

    let profile = app.dashboard_profile.overview.clone();
    let loading = app.dashboard_profile.loading;
    let error = app.dashboard_profile.error.clone();
    let workspace_loading = app.loading.contains(&account.id);
    let avatar_url = profile
        .as_ref()
        .and_then(|overview| overview.profile.avatar_url.clone())
        .or_else(|| account.avatar_url.clone());
    app.ensure_avatar(avatar_url.as_deref());
    let avatar_texture = app.avatar_texture(avatar_url.as_deref());
    let mut repos: Vec<_> = if let Some(workspace) = app.workspaces.get(&account.id) {
        workspace
            .repos
            .iter()
            .filter(|repo| repo.account_id == account.id)
            .cloned()
            .collect()
    } else if app.is_demo(&account.id) {
        demo::workspace()
            .repos
            .into_iter()
            .filter(|repo| repo.account_id == account.id)
            .collect()
    } else {
        Vec::new()
    };
    repos.sort_by_key(|repo| std::cmp::Reverse(repo.updated_at));

    let total_width = ui.available_width();
    let left_width = 304.0;
    let right_width = (total_width - left_width - 58.0).max(320.0);
    ui.horizontal_top(|ui| {
        // Left profile column.
        ui.vertical(|ui| {
            ui.set_width(left_width);
            profile_card(
                app,
                ui,
                p,
                &account,
                profile.as_ref(),
                avatar_texture.as_ref(),
            );
        });
        ui.add_space(18.0);
        ui.separator();
        ui.add_space(18.0);

        // Right content column fills the remaining width.
        ui.vertical(|ui| {
            ui.set_width(right_width);
            ui.set_max_width(right_width);
            let display_name = profile
                .as_ref()
                .and_then(|overview| overview.profile.name.clone())
                .filter(|name| !name.trim().is_empty())
                .unwrap_or_else(|| account.label());
            ui.label(
                RichText::new(format!("Oh, hi {display_name}"))
                    .size(28.0)
                    .strong()
                    .color(p.text),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new(format!(
                    "Welcome to your {} workspace on {}. Use the tabs on the left to browse repositories, follow issues and pull requests, and triage notifications.",
                    account.forge, account.host
                ))
                .color(p.muted),
            );
            ui.add_space(16.0);

            if loading {
                card(ui, p, |ui| {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(RichText::new("Loading profile and activity...").color(p.muted));
                    });
                });
                ui.add_space(12.0);
            }
            if let Some(error) = &error {
                status_line(ui, p, &format!("Could not load profile: {error}"), true);
                ui.add_space(8.0);
                if ui.add(subtle_button(p, "Retry")).clicked() {
                    app.retry_dashboard_profile();
                }
                ui.add_space(12.0);
            }

            // Summary tiles.
            let profile_stats = profile.as_ref().map(|overview| &overview.profile);
            let public_repos = profile_stats
                .map(|stats| stats.public_repos)
                .unwrap_or(repos.len() as u64);
            let followers = profile_stats.map(|stats| stats.followers).unwrap_or(0);
            let following = profile_stats.map(|stats| stats.following).unwrap_or(0);
            let tracked = app
                .config
                .ui
                .tracked_repos
                .iter()
                .filter(|tracked| tracked.account_id == account.id)
                .count();
            ui.horizontal(|ui| {
                let gap = ui.spacing().item_spacing.x;
                let tile_width = ((ui.available_width() - gap * 3.0) / 4.0).max(96.0);
                let inner_width = (tile_width - 28.0).max(60.0);
                stat_tile(
                    ui,
                    p,
                    inner_width,
                    "Public repositories",
                    &public_repos.to_string(),
                );
                stat_tile(ui, p, inner_width, "Followers", &followers.to_string());
                stat_tile(ui, p, inner_width, "Following", &following.to_string());
                stat_tile(
                    ui,
                    p,
                    inner_width,
                    "Tracked repositories",
                    &tracked.to_string(),
                );
            });
            ui.add_space(18.0);

            // Repositories table-ish list.
            ui.horizontal(|ui| {
                section_title(
                    ui,
                    p,
                    "Repositories",
                    Some(&format!("{} loaded", repos.len())),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(subtle_button(p, "Browse all")).clicked() {
                        app.set_view(super::View::Repositories);
                    }
                });
            });
            ui.add_space(6.0);
            card(ui, p, |ui| {
                if repos.is_empty() {
                    if workspace_loading {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(
                                RichText::new("Loading repositories...")
                                    .color(p.muted),
                            );
                        });
                    } else {
                        ui.label(
                            RichText::new(
                                "No repositories loaded yet. Press Refresh to sync this account.",
                            )
                            .color(p.muted),
                        );
                    }
                }
                for (index, repo) in repos.iter().take(6).enumerate() {
                    if index > 0 {
                        ui.separator();
                    }
                    ui.horizontal(|ui| {
                        forge_dot(ui, p, &repo.forge);
                        if ui
                            .button(RichText::new(&repo.full_name).strong().color(p.text))
                            .on_hover_text("Open repository")
                            .clicked()
                        {
                            app.open_repository(&repo.account_id, &repo.full_name);
                        }
                        if let Some(language) = &repo.language {
                            ui.label(RichText::new(language).small().color(p.muted));
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            link_button(ui, p, "Open on forge", &repo.html_url);
                            ui.label(
                                RichText::new(format!("{} stars", repo.stars))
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
            ui.add_space(18.0);

            if let Some(overview) = &profile {
                section_title(ui, p, "Activity", Some("last 12 months"));
                ui.add_space(6.0);
                super::users::activity_card(ui, p, &overview.activity);
            }
        });
    });
}

fn stat_tile(ui: &mut egui::Ui, p: &Palette, width: f32, label: &str, value: &str) {
    egui::Frame::default()
        .fill(p.panel)
        .stroke(egui::Stroke::new(1.0, p.border))
        .corner_radius(6.0)
        .inner_margin(egui::Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_width(width);
            ui.set_max_width(width);
            ui.add(egui::Label::new(RichText::new(value).size(22.0).strong().color(p.text)).wrap());
            ui.add(egui::Label::new(RichText::new(label).small().color(p.muted)).wrap());
        });
}

fn profile_card(
    app: &mut JigitApp,
    ui: &mut egui::Ui,
    p: &Palette,
    account: &Account,
    overview: Option<&UserOverview>,
    avatar_texture: Option<&egui::TextureHandle>,
) {
    let profile = overview.map(|overview| &overview.profile);
    egui::Frame::default()
        .fill(p.panel)
        .stroke(egui::Stroke::new(1.0, p.border))
        .corner_radius(8.0)
        .inner_margin(egui::Margin::symmetric(16, 16))
        .show(ui, |ui| {
            ui.vertical_centered(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(136.0), egui::Sense::hover());
                super::avatars::paint_avatar(
                    ui,
                    rect,
                    p,
                    &account.initials(),
                    &account.forge,
                    avatar_texture,
                    20.0,
                    46.0,
                );
                let _ = ui.painter().rect_stroke(
                    rect.expand(3.0),
                    23.0,
                    egui::Stroke::new(1.5, p.brand),
                    egui::StrokeKind::Outside,
                );
                ui.add_space(12.0);
                ui.label(
                    RichText::new(
                        profile
                            .and_then(|profile| profile.name.clone())
                            .filter(|name| !name.trim().is_empty())
                            .unwrap_or_else(|| account.label()),
                    )
                    .size(21.0)
                    .strong()
                    .color(p.text),
                );
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("@{}", account.username)).color(p.muted));
                    ui.label(RichText::new("·").color(p.muted));
                    ui.label(RichText::new(account.forge.as_str()).color(p.muted));
                });
            });
            ui.add_space(10.0);
            if let Some(bio) = profile
                .and_then(|profile| profile.bio.as_deref())
                .filter(|bio| !bio.trim().is_empty())
            {
                super::markdown::render_markdown(app, ui, p, bio);
                ui.add_space(8.0);
            }
            ui.separator();
            ui.add_space(6.0);
            if let Some(profile) = profile {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!("{} followers", profile.followers))
                            .small()
                            .color(p.muted),
                    );
                    ui.label(RichText::new("·").small().color(p.muted));
                    ui.label(
                        RichText::new(format!("{} following", profile.following))
                            .small()
                            .color(p.muted),
                    );
                    ui.label(RichText::new("·").small().color(p.muted));
                    ui.label(
                        RichText::new(format!("{} repositories", profile.public_repos))
                            .small()
                            .color(p.muted),
                    );
                });
                ui.add_space(6.0);
                link_button(ui, p, "Open profile on forge", &profile.html_url);
                if let Some(created) = profile.created_at {
                    ui.label(
                        RichText::new(format!("Joined {}", created.format("%b %d, %Y")))
                            .small()
                            .color(p.muted),
                    );
                }
            } else {
                ui.label(
                    RichText::new(format!("Host: {}", account.host))
                        .small()
                        .color(p.muted),
                );
            }
            ui.add_space(10.0);
            if ui
                .add_sized(
                    [ui.available_width(), 32.0],
                    primary_button(p, "View full profile & activity"),
                )
                .clicked()
            {
                app.open_user(&account.id, &account.username);
            }
        });
}
