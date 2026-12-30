//! Main page: Codeberg-style profile overview for the active account.

use super::JigitApp;
use super::widgets::{card, clickable_name, forge_dot, link_button, section_title, status_line};
use crate::demo;
use crate::i18n::tr;
use crate::model::{Account, ActivityDay, UserOverview};
use crate::theme::{Palette, subtle_button};
use crate::tr_fmt;
use crate::worker::user_key;
use chrono::NaiveDate;
use egui::{RichText, Vec2};
use std::collections::HashMap;

pub fn show(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette) {
    let accounts = app.all_accounts();
    let all_mode = app
        .config
        .ui
        .active_account
        .as_deref()
        .is_none_or(|id| !accounts.iter().any(|account| account.id == id));
    if all_mode {
        show_all_accounts(app, ui, p);
        return;
    }
    let Some(account) = app.active_account() else {
        card(ui, p, |ui| {
            ui.label(RichText::new(tr("No account selected.")).color(p.muted));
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
                RichText::new(tr_fmt!("Oh, hi {}", display_name))
                    .size(28.0)
                    .strong()
                    .color(p.text),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new(tr_fmt!("Welcome to your {} workspace on {}. Use the tabs on the left to browse repositories, follow issues and pull requests, and triage notifications.",
                    account.forge, account.host
                ))
                .color(p.muted),
            );
            ui.add_space(16.0);

            if loading {
                card(ui, p, |ui| {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(RichText::new(tr("Loading profile and activity...")).color(p.muted));
                    });
                });
                ui.add_space(12.0);
            }
            if let Some(error) = &error {
                status_line(ui, p, &tr_fmt!("Could not load profile: {}", error), true);
                ui.add_space(8.0);
                if ui.add(subtle_button(p, tr("Retry"))).clicked() {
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
                    Some(&tr_fmt!("{} loaded", repos.len())),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(subtle_button(p, tr("Browse all"))).clicked() {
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
                                RichText::new(tr("Loading repositories..."))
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
                        if clickable_name(ui, p, &repo.full_name, true)
                            .on_hover_text(tr("Open repository"))
                            .clicked()
                        {
                            app.open_repository(&repo.account_id, &repo.full_name);
                        }
                        if let Some(language) = &repo.language {
                            ui.label(RichText::new(language).small().color(p.muted));
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            link_button(ui, p, tr("Open on forge"), &repo.html_url);
                            ui.label(
                                RichText::new(tr_fmt!("{} stars", repo.stars))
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
                section_title(ui, p, tr("Activity"), Some("last 12 months"));
                ui.add_space(6.0);
                super::users::activity_card(ui, p, &overview.activity);
            }
        });
    });
}

fn show_all_accounts(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette) {
    app.ensure_all_dashboard_profiles();
    let accounts = app.visible_accounts();
    for account in &accounts {
        app.ensure_avatar(account.avatar_url.as_deref());
    }
    let all_repos = app.combined_repos_shared();
    let mut repos: Vec<&crate::model::Repo> = all_repos.iter().collect();
    repos.sort_by_key(|repo| std::cmp::Reverse(repo.updated_at));
    let all_notifications = app.combined_notifications_shared();
    let unread = all_notifications.iter().filter(|note| note.unread).count();
    let tracked = app
        .config
        .ui
        .tracked_repos
        .iter()
        .filter(|tracked| {
            accounts
                .iter()
                .any(|account| account.id == tracked.account_id)
        })
        .count();

    ui.label(
        RichText::new(tr("Oh, hi!"))
            .size(28.0)
            .strong()
            .color(p.text),
    );
    ui.label(
        RichText::new(tr_fmt!(
            "All accounts · {} connected · {} loaded repositories",
            accounts.len(),
            repos.len()
        ))
        .color(p.muted),
    );
    ui.add_space(14.0);

    ui.horizontal(|ui| {
        let gap = ui.spacing().item_spacing.x;
        let tile_width = ((ui.available_width() - gap * 3.0) / 4.0).max(96.0);
        let inner_width = (tile_width - 28.0).max(60.0);
        stat_tile(
            ui,
            p,
            inner_width,
            "Connected accounts",
            &accounts.len().to_string(),
        );
        stat_tile(
            ui,
            p,
            inner_width,
            "Loaded repositories",
            &repos.len().to_string(),
        );
        stat_tile(
            ui,
            p,
            inner_width,
            "Tracked repositories",
            &tracked.to_string(),
        );
        stat_tile(
            ui,
            p,
            inner_width,
            "Unread notifications",
            &unread.to_string(),
        );
    });
    ui.add_space(18.0);

    section_title(
        ui,
        p,
        "Accounts",
        Some("select an account to open its profile card"),
    );
    ui.add_space(6.0);
    let mut selected_account = None;
    ui.columns(2, |columns| {
        for (index, account) in accounts.iter().enumerate() {
            let key = user_key(&account.id, &account.username);
            let texture = app.avatar_texture(account.avatar_url.as_deref());
            let slot = app.dashboard_overviews.get(&key);
            let overview = slot.and_then(|slot| slot.overview.as_ref());
            let loading = slot.is_some_and(|slot| slot.loading);
            if account_summary_card(
                &mut columns[index % 2],
                p,
                account,
                overview,
                loading,
                texture.as_ref(),
            ) {
                selected_account = Some(account.id.clone());
            }
            columns[index % 2].add_space(10.0);
        }
    });
    if let Some(account_id) = selected_account {
        app.set_active_account(Some(account_id));
    }
    ui.add_space(8.0);

    section_title(
        ui,
        p,
        "Repositories",
        Some(&tr_fmt!("{} across all accounts", repos.len())),
    );
    ui.add_space(6.0);
    card(ui, p, |ui| {
        if repos.is_empty() {
            ui.label(
                RichText::new(tr(
                    "No repositories loaded yet. Press Refresh to sync accounts.",
                ))
                .color(p.muted),
            );
        }
        for (index, repo) in repos.iter().enumerate() {
            if index > 0 {
                ui.separator();
            }
            ui.horizontal(|ui| {
                forge_dot(ui, p, &repo.forge);
                if clickable_name(ui, p, &repo.full_name, true)
                    .on_hover_text(tr("Open repository"))
                    .clicked()
                {
                    app.open_repository(&repo.account_id, &repo.full_name);
                }
                if repo.private {
                    super::widgets::badge(ui, p, tr("private"), p.canvas, p.muted);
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
                        RichText::new(tr_fmt!("{} stars", repo.stars))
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

    let mut any_loading = false;
    let mut any_overview = false;
    let mut counts: HashMap<NaiveDate, u32> = HashMap::new();
    for account in &accounts {
        let key = user_key(&account.id, &account.username);
        if let Some(slot) = app.dashboard_overviews.get(&key) {
            any_loading |= slot.loading;
            if let Some(overview) = &slot.overview {
                any_overview = true;
                for day in &overview.activity {
                    *counts.entry(day.date).or_insert(0) += day.count;
                }
            }
        }
    }
    let mut activity: Vec<ActivityDay> = counts
        .into_iter()
        .map(|(date, count)| ActivityDay { date, count })
        .collect();
    activity.sort_by_key(|day| day.date);
    section_title(ui, p, tr("Activity"), Some("combined across all accounts"));
    ui.add_space(6.0);
    if any_overview {
        super::users::activity_card(ui, p, &activity);
    } else if any_loading {
        card(ui, p, |ui| {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(tr("Loading account activity...")).color(p.muted));
            });
        });
    } else {
        card(ui, p, |ui| {
            ui.label(RichText::new(tr("No activity data loaded yet.")).color(p.muted));
        });
    }
}

fn account_summary_card(
    ui: &mut egui::Ui,
    p: &Palette,
    account: &Account,
    overview: Option<&UserOverview>,
    loading: bool,
    texture: Option<&egui::TextureHandle>,
) -> bool {
    let mut selected = false;
    egui::Frame::default()
        .fill(p.panel)
        .stroke(egui::Stroke::new(1.0, p.border))
        .corner_radius(8.0)
        .inner_margin(egui::Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(64.0), egui::Sense::hover());
                super::avatars::paint_avatar(
                    ui,
                    rect,
                    p,
                    &account.initials(),
                    &account.forge,
                    texture,
                    12.0,
                    24.0,
                );
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    let name = overview
                        .and_then(|overview| overview.profile.name.clone())
                        .filter(|name| !name.trim().is_empty())
                        .unwrap_or_else(|| account.label());
                    ui.label(RichText::new(name).size(16.0).strong().color(p.text));
                    ui.label(
                        RichText::new(tr_fmt!("@{} · {}", account.username, account.forge))
                            .small()
                            .color(p.muted),
                    );
                    let details = if let Some(overview) = overview {
                        tr_fmt!(
                            "{} repos · {} followers · {} following",
                            overview.profile.public_repos,
                            overview.profile.followers,
                            overview.profile.following
                        )
                    } else if loading {
                        "Loading profile...".to_owned()
                    } else {
                        account.host.clone()
                    };
                    ui.label(RichText::new(details).small().color(p.muted));
                });
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui
                    .add(subtle_button(p, tr("Open profile card")))
                    .on_hover_text(tr("Select this account for the Dashboard"))
                    .clicked()
                {
                    selected = true;
                }
                if let Some(overview) = overview {
                    link_button(ui, p, tr("Open on forge"), &overview.profile.html_url);
                }
            });
        });
    selected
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
        .corner_radius(12.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let cover_width = ui.available_width();
            let (rect, _) =
                ui.allocate_exact_size(egui::vec2(cover_width, cover_width), egui::Sense::hover());
            super::avatars::paint_avatar_with_corners(
                ui,
                rect,
                p,
                &account.initials(),
                &account.forge,
                avatar_texture,
                egui::CornerRadius {
                    nw: 11,
                    ne: 11,
                    sw: 0,
                    se: 0,
                },
                cover_width * 0.28,
            );
            ui.add_space(12.0);
            egui::Frame::default()
                .inner_margin(egui::Margin::symmetric(16, 0))
                .show(ui, |ui| {
                    ui.vertical_centered(|ui| {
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
                            // Center the handle and forge line inside the
                            // narrow profile column.
                            let line_width = 150.0;
                            ui.add_space(((ui.available_width() - line_width) / 2.0).max(0.0));
                            ui.label(
                                RichText::new(tr_fmt!("@{}", account.username)).color(p.muted),
                            );
                            ui.label(RichText::new(tr("·")).color(p.muted));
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
                            ui.label(RichText::new(tr("·")).small().color(p.muted));
                            ui.label(
                                RichText::new(tr_fmt!("{} repositories", profile.public_repos))
                                    .small()
                                    .color(p.muted),
                            );
                        });
                        ui.add_space(6.0);
                        link_button(ui, p, tr("Open profile on forge"), &profile.html_url);
                        if let Some(created) = profile.created_at {
                            ui.label(
                                RichText::new(tr_fmt!("Joined {}", created.format("%b %d, %Y")))
                                    .small()
                                    .color(p.muted),
                            );
                        }
                    } else {
                        ui.label(
                            RichText::new(tr_fmt!("Host: {}", account.host))
                                .small()
                                .color(p.muted),
                        );
                    }
                });
            ui.add_space(16.0);
        });
}
