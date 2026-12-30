//! Overview view: account strip, summary counters, recent activity, repositories.

use super::JigitApp;
use super::widgets::{card, forge_dot, link_button, section_title, subject_badge};
use crate::theme::Palette;
use egui::RichText;

pub fn show(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette) {
    ui.add_space(2.0);
    ui.label(RichText::new("Overview").heading().color(p.text));
    ui.label(
        RichText::new("Repositories, issues and notifications across every connected forge.")
            .color(p.muted),
    );
    ui.add_space(12.0);

    // Active accounts strip.
    let accounts = app.all_accounts();
    if accounts.is_empty() {
        card(ui, p, |ui| {
            ui.label(
                RichText::new("No accounts connected yet")
                    .strong()
                    .color(p.text),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new("Add a GitHub or Codeberg personal access token, or load the offline demo workspace.")
                    .color(p.muted),
            );
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui
                    .add(crate::theme::primary_button(p, "Add account"))
                    .clicked()
                {
                    app.view = super::View::Accounts;
                }
                if ui
                    .add(crate::theme::subtle_button(p, "Load demo workspace"))
                    .clicked()
                {
                    app.enable_demo();
                }
            });
        });
        return;
    }

    ui.horizontal_wrapped(|ui| {
        for account in &accounts {
            let frame = egui::Frame::default()
                .fill(p.panel)
                .stroke(egui::Stroke::new(1.0, p.border))
                .corner_radius(5.0)
                .inner_margin(egui::Margin::symmetric(10, 6));
            frame.show(ui, |ui| {
                ui.horizontal(|ui| {
                    forge_dot(ui, p, &account.forge);
                    ui.label(RichText::new(account.label()).strong().color(p.text));
                    ui.label(
                        RichText::new(format!("@{}", account.username))
                            .small()
                            .color(p.muted),
                    );
                });
            });
        }
    });
    ui.add_space(14.0);

    let repos = app.combined_repos();
    let notifications = app.combined_notifications();
    let unread = notifications.iter().filter(|n| n.unread).count();
    let issues = repos.iter().map(|r| r.open_issues).sum::<u64>();

    // Summary cards.
    ui.horizontal(|ui| {
        let width = (ui.available_width() - 36.0) / 4.0;
        stat_card(
            ui,
            p,
            width,
            "Repositories",
            &repos.len().to_string(),
            p.brand,
        );
        stat_card(ui, p, width, "Open issues", &issues.to_string(), p.success);
        stat_card(ui, p, width, "Unread", &unread.to_string(), p.gold);
        stat_card(
            ui,
            p,
            width,
            "Forges",
            &app.active_forge_count().to_string(),
            p.brand_strong,
        );
    });
    ui.add_space(18.0);

    // Two-column content.
    ui.columns(2, |columns| {
        let left = &mut columns[0];
        section_title(left, p, "Recent activity", Some("unified inbox"));
        left.add_space(6.0);
        card(left, p, |ui| {
            if notifications.is_empty() {
                ui.label(RichText::new("No notifications yet.").color(p.muted));
            }
            for (idx, note) in notifications.iter().take(6).enumerate() {
                if idx > 0 {
                    ui.separator();
                }
                ui.horizontal(|ui| {
                    if note.unread {
                        ui.painter().rect_filled(
                            egui::Rect::from_min_size(
                                ui.cursor().left_top(),
                                egui::vec2(3.0, 16.0),
                            ),
                            1.0,
                            p.gold,
                        );
                        ui.add_space(6.0);
                    }
                    forge_dot(ui, p, &app.forge_for(&note.account_id));
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(&note.subject_title)
                                .strong()
                                .color(if note.unread { p.text } else { p.muted }),
                        );
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&note.repo_full_name).small().color(p.muted));
                            subject_badge(ui, p, note.subject_type);
                        });
                    });
                });
            }
            ui.add_space(6.0);
            if ui
                .button(
                    RichText::new("Open notification inbox")
                        .small()
                        .color(p.brand_strong),
                )
                .clicked()
            {
                app.view = super::View::Notifications;
            }
        });

        let right = &mut columns[1];
        section_title(right, p, "Your repositories", Some("recently updated"));
        right.add_space(6.0);
        card(right, p, |ui| {
            if repos.is_empty() {
                ui.label(RichText::new("No repositories loaded.").color(p.muted));
            }
            for (idx, repo) in repos.iter().take(6).enumerate() {
                if idx > 0 {
                    ui.separator();
                }
                ui.horizontal(|ui| {
                    forge_dot(ui, p, &repo.forge);
                    ui.label(RichText::new(&repo.full_name).strong().color(p.text));
                    if repo.private {
                        super::widgets::badge(ui, p, "private", p.canvas, p.muted);
                    }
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
                    link_button(ui, p, "Open", &repo.html_url);
                });
            }
            ui.add_space(6.0);
            if ui
                .button(
                    RichText::new("Browse all repositories")
                        .small()
                        .color(p.brand_strong),
                )
                .clicked()
            {
                app.view = super::View::Repositories;
            }
        });
    });

    ui.add_space(18.0);
    section_title(ui, p, "Quick actions", None);
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if ui
            .add(crate::theme::primary_button(p, "New issue"))
            .clicked()
        {
            app.compose.mode = super::compose::ComposeMode::Issue;
            app.view = super::View::Compose;
        }
        if ui
            .add(crate::theme::subtle_button(p, "New pull request"))
            .clicked()
        {
            app.compose.mode = super::compose::ComposeMode::PullRequest;
            app.view = super::View::Compose;
        }
        if ui
            .add(crate::theme::subtle_button(p, "Refresh all"))
            .clicked()
        {
            app.refresh_all();
        }
    });
}

fn stat_card(
    ui: &mut egui::Ui,
    p: &Palette,
    width: f32,
    label: &str,
    value: &str,
    accent: egui::Color32,
) {
    ui.set_min_width(width);
    let frame = egui::Frame::default()
        .fill(p.panel)
        .stroke(egui::Stroke::new(1.0, p.border))
        .corner_radius(egui::CornerRadius::same(6))
        .inner_margin(egui::Margin {
            left: 14,
            right: 12,
            top: 10,
            bottom: 10,
        })
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new(label).small().color(p.muted));
                ui.label(RichText::new(value).size(22.0).strong().color(p.text));
            });
        });
    let rect = frame.response.rect;
    ui.painter().rect_filled(
        egui::Rect::from_min_size(rect.left_top(), egui::vec2(3.0, rect.height())),
        0.0,
        accent,
    );
}
