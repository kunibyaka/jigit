//! Unified notification inbox.

use super::JigitApp;
use super::widgets::{badge, card, forge_dot, link_button, subject_badge};
use crate::i18n::tr;
use crate::model::{ForgeKind, Notification, SubjectType};
use crate::theme::{Palette, subtle_button};
use crate::tr_fmt;
use egui::RichText;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NotificationFilter {
    #[default]
    All,
    Unread,
    Mentions,
    Issues,
    Pulls,
}

impl NotificationFilter {
    fn label(self) -> &'static str {
        match self {
            Self::All => tr("All"),
            Self::Unread => tr("Unread"),
            Self::Mentions => tr("Mentions"),
            Self::Issues => tr("Issues"),
            Self::Pulls => tr("Pull requests"),
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Unread => "unread",
            Self::Mentions => "mentions",
            Self::Issues => "issues",
            Self::Pulls => "pulls",
        }
    }

    pub fn from_key(key: &str) -> Self {
        match key {
            "unread" => Self::Unread,
            "mentions" => Self::Mentions,
            "issues" => Self::Issues,
            "pulls" => Self::Pulls,
            _ => Self::All,
        }
    }
}

fn is_mention(note: &Notification) -> bool {
    note.reason.to_ascii_lowercase().contains("mention")
}

pub fn show(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette) {
    let all_notes = app.combined_notifications_shared();
    let unread = all_notes.iter().filter(|n| n.unread).count();
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr("Notifications")).heading().color(p.text));
        if unread > 0 {
            badge(ui, p, &unread.to_string(), p.gold_soft, p.warning);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let grouped = app.notification_grouped;
            let label = if grouped {
                tr("Flat list")
            } else {
                tr("Group by repository")
            };
            if ui
                .add(subtle_button(p, label))
                .on_hover_text(tr("Group notifications under their repository"))
                .clicked()
            {
                app.notification_grouped = !grouped;
                app.persist_ui_prefs();
            }
        });
    });
    ui.label(RichText::new(tr("One inbox for GitHub and Codeberg.")).color(p.muted));
    ui.add_space(10.0);

    ui.horizontal(|ui| {
        for filter in [
            NotificationFilter::All,
            NotificationFilter::Unread,
            NotificationFilter::Mentions,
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
                && !selected
            {
                app.notification_filter = filter;
                app.persist_ui_prefs();
            }
        }
    });
    ui.add_space(6.0);

    ui.horizontal(|ui| {
        let all = app.notification_forge.is_none();
        if ui
            .add(
                subtle_button(
                    p,
                    RichText::new(tr("All forges")).color(if all { p.on_brand } else { p.text }),
                )
                .fill(if all { p.brand } else { p.panel }),
            )
            .clicked()
            && !all
        {
            app.notification_forge = None;
            app.persist_ui_prefs();
        }
        let mut kinds: Vec<ForgeKind> = app.all_accounts().into_iter().map(|a| a.forge).collect();
        kinds.sort_by_key(|k| k.to_string());
        kinds.dedup();
        for kind in kinds {
            let label = match kind.as_str() {
                ForgeKind::GITHUB => "GitHub",
                ForgeKind::CODEBERG => "Codeberg",
                other => other,
            };
            let selected = app.notification_forge.as_ref() == Some(&kind);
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
                app.notification_forge = Some(kind);
                app.persist_ui_prefs();
            }
        }
    });
    ui.add_space(10.0);

    let query = app.search.trim().to_ascii_lowercase();
    let has_custom_filter = app.notification_filter != NotificationFilter::All
        || app.notification_forge.is_some()
        || !query.is_empty();
    let mut notes: Vec<&Notification> = all_notes.iter().collect();
    match app.notification_filter {
        NotificationFilter::All => {}
        NotificationFilter::Unread => notes.retain(|n| n.unread),
        NotificationFilter::Mentions => notes.retain(|n| is_mention(n)),
        NotificationFilter::Issues => notes.retain(|n| n.subject_type == SubjectType::Issue),
        NotificationFilter::Pulls => notes.retain(|n| n.subject_type == SubjectType::PullRequest),
    }
    if let Some(kind) = &app.notification_forge {
        notes.retain(|n| &app.forge_for(&n.account_id) == kind);
    }
    let before_search = notes.len();
    if !query.is_empty() {
        notes.retain(|n| {
            n.subject_title.to_ascii_lowercase().contains(&query)
                || n.repo_full_name.to_ascii_lowercase().contains(&query)
                || n.reason.to_ascii_lowercase().contains(&query)
        });
    }
    let hidden_by_search = before_search.saturating_sub(notes.len());
    notes.sort_by_key(|a| std::cmp::Reverse(a.updated_at));

    if hidden_by_search > 0 && !query.is_empty() {
        card(ui, p, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(tr_fmt!(
                        "{} notifications hidden by the current search.",
                        hidden_by_search
                    ))
                    .small()
                    .color(p.warning),
                );
                if ui
                    .add(subtle_button(p, tr("Clear search")))
                    .on_hover_text(tr("Show all notifications again"))
                    .clicked()
                {
                    app.search.clear();
                    app.persist_ui_prefs();
                }
            });
        });
        ui.add_space(6.0);
    }

    if notes.iter().any(|n| n.unread) {
        // Right-to-left layouts must live inside a horizontal row; placing one
        // directly in the vertical page would stretch it to all remaining height.
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = if has_custom_filter {
                    tr("Mark shown read")
                } else {
                    tr("Mark all read")
                };
                if ui
                    .button(RichText::new(label).small().color(p.brand_strong))
                    .clicked()
                {
                    if has_custom_filter {
                        let ids: Vec<(std::sync::Arc<str>, String)> = notes
                            .iter()
                            .filter(|n| n.unread)
                            .map(|n| (n.account_id.clone(), n.id.clone()))
                            .collect();
                        for (account_id, id) in ids {
                            app.mark_notification_read(&account_id, &id);
                        }
                    } else {
                        app.mark_all_notifications_read();
                    }
                }
            });
        });
        ui.add_space(6.0);
    }

    if notes.is_empty() {
        card(ui, p, |ui| {
            let message = if hidden_by_search > 0 {
                tr("No notifications match the current search.")
            } else if has_custom_filter {
                tr("No notifications match the current filters.")
            } else {
                tr("Nothing here. You are all caught up.")
            };
            ui.label(RichText::new(message).color(p.muted));
        });
        return;
    }

    if app.notification_grouped {
        let mut groups: BTreeMap<String, Vec<&Notification>> = BTreeMap::new();
        for note in &notes {
            let repo = if note.repo_full_name.trim().is_empty() {
                tr("Unknown repository").to_owned()
            } else {
                note.repo_full_name.to_string()
            };
            groups.entry(repo).or_default().push(note);
        }
        for (repo, group) in groups {
            let unread_in_group = group.iter().filter(|note| note.unread).count();
            ui.horizontal(|ui| {
                ui.label(RichText::new(&repo).strong().color(p.text));
                badge(ui, p, &group.len().to_string(), p.canvas, p.muted);
                if unread_in_group > 0 {
                    ui.label(
                        RichText::new(tr_fmt!("{} unread", unread_in_group))
                            .small()
                            .color(p.warning),
                    );
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if unread_in_group > 0
                        && ui
                            .add(subtle_button(p, tr("Mark group read")))
                            .on_hover_text(tr("Mark every notification in this repository as read"))
                            .clicked()
                    {
                        let ids: Vec<(std::sync::Arc<str>, String)> = group
                            .iter()
                            .filter(|note| note.unread)
                            .map(|note| (note.account_id.clone(), note.id.clone()))
                            .collect();
                        for (account_id, id) in ids {
                            app.mark_notification_read(&account_id, &id);
                        }
                    }
                });
            });
            ui.add_space(4.0);
            card(ui, p, |ui| {
                for (idx, note) in group.iter().enumerate() {
                    if idx > 0 {
                        ui.separator();
                    }
                    note_row(app, ui, p, note);
                }
            });
            ui.add_space(10.0);
        }
    } else {
        card(ui, p, |ui| {
            for (idx, note) in notes.iter().enumerate() {
                if idx > 0 {
                    ui.separator();
                }
                note_row(app, ui, p, note);
            }
        });
    }
}

fn note_row(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette, note: &Notification) {
    ui.horizontal(|ui| {
        if note.unread {
            let pos = ui.cursor().left_top();
            ui.painter().rect_filled(
                egui::Rect::from_min_size(pos + egui::vec2(0.0, 2.0), egui::vec2(3.0, 32.0)),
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
                if is_mention(note) {
                    badge(ui, p, tr("mention"), p.gold_soft, p.warning);
                }
            });
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(note.repo_full_name.as_ref())
                        .small()
                        .color(p.muted),
                );
                ui.label(
                    RichText::new(tr(note.reason.as_str()))
                        .small()
                        .color(p.muted),
                );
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
                    .button(RichText::new(tr("Mark read")).small().color(p.brand_strong))
                    .clicked()
            {
                app.mark_notification_read(&note.account_id, &note.id);
            }
            link_button(ui, p, tr("Open"), &note.html_url);
        });
    });
}
