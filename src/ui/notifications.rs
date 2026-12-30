//! Unified notification inbox.

use super::JigitApp;
use super::widgets::{card, forge_dot, link_button, subject_badge};
use crate::model::SubjectType;
use crate::theme::{Palette, subtle_button};
use egui::RichText;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NotificationFilter {
    #[default]
    All,
    Unread,
    Issues,
    Pulls,
}

impl NotificationFilter {
    fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Unread => "Unread",
            Self::Issues => "Issues",
            Self::Pulls => "Pull requests",
        }
    }
}

pub fn show(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette) {
    let unread = app
        .combined_notifications()
        .iter()
        .filter(|n| n.unread)
        .count();
    ui.horizontal(|ui| {
        ui.label(RichText::new("Notifications").heading().color(p.text));
        if unread > 0 {
            super::widgets::badge(ui, p, &unread.to_string(), p.gold_soft, p.warning);
        }
    });
    ui.label(RichText::new("One inbox for GitHub and Codeberg.").color(p.muted));
    ui.add_space(10.0);

    ui.horizontal(|ui| {
        for filter in [
            NotificationFilter::All,
            NotificationFilter::Unread,
            NotificationFilter::Issues,
            NotificationFilter::Pulls,
        ] {
            let selected = app.notification_filter == filter;
            if ui
                .add(
                    subtle_button(
                        p,
                        RichText::new(filter.label()).color(if selected {
                            p.on_brand
                        } else {
                            p.text
                        }),
                    )
                    .fill(if selected { p.brand } else { p.panel }),
                )
                .clicked()
            {
                app.notification_filter = filter;
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .button(RichText::new("Mark all read").small().color(p.brand_strong))
                .clicked()
            {
                let ids: Vec<(String, String)> = app
                    .combined_notifications()
                    .into_iter()
                    .filter(|n| n.unread)
                    .map(|n| (n.account_id, n.id))
                    .collect();
                for (account_id, id) in ids {
                    app.mark_notification_read(&account_id, &id);
                }
            }
        });
    });
    ui.add_space(10.0);

    let mut notes = app.combined_notifications();
    match app.notification_filter {
        NotificationFilter::All => {}
        NotificationFilter::Unread => notes.retain(|n| n.unread),
        NotificationFilter::Issues => notes.retain(|n| n.subject_type == SubjectType::Issue),
        NotificationFilter::Pulls => notes.retain(|n| n.subject_type == SubjectType::PullRequest),
    }
    notes.sort_by_key(|a| std::cmp::Reverse(a.updated_at));

    if notes.is_empty() {
        card(ui, p, |ui| {
            ui.label(RichText::new("Nothing here. You are all caught up.").color(p.muted));
        });
        return;
    }

    card(ui, p, |ui| {
        for (idx, note) in notes.iter().enumerate() {
            if idx > 0 {
                ui.separator();
            }
            let row = ui.horizontal(|ui| {
                if note.unread {
                    let pos = ui.cursor().left_top();
                    ui.painter().rect_filled(
                        egui::Rect::from_min_size(
                            pos + egui::vec2(0.0, 2.0),
                            egui::vec2(3.0, 32.0),
                        ),
                        1.0,
                        p.gold,
                    );
                    ui.add_space(7.0);
                } else {
                    ui.add_space(10.0);
                }
                forge_dot(ui, p, &app.forge_for(&note.account_id));
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(&note.subject_title)
                                .strong()
                                .color(if note.unread { p.text } else { p.muted }),
                        );
                        subject_badge(ui, p, note.subject_type);
                    });
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&note.repo_full_name).small().color(p.muted));
                        ui.label(RichText::new(&note.reason).small().color(p.muted));
                        if let Some(dt) = note.updated_at {
                            ui.label(
                                RichText::new(super::relative_time(dt))
                                    .small()
                                    .color(p.muted),
                            );
                        }
                    });
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if note.unread
                        && ui
                            .button(RichText::new("Mark read").small().color(p.brand_strong))
                            .clicked()
                    {
                        app.mark_notification_read(&note.account_id, &note.id);
                    }
                    link_button(ui, p, "Open", &note.html_url);
                });
            });
            let _ = row;
        }
    });
}
