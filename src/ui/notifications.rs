//! Unified notification inbox.

use super::JigitApp;
use super::icons;
use super::repository::RepositoryTab;
use super::widgets::{badge, card, forge_dot, subject_badge};
use crate::i18n::tr;
use crate::model::{ForgeKind, Notification, SubjectType};
use crate::storage::{SnoozedNotification, UiPrefs};
use crate::theme::{Palette, subtle_button};
use crate::tr_fmt;
use egui::RichText;
use std::collections::BTreeMap;

const SNOOZE_HOUR: i64 = 3600;
const SNOOZE_DAY: i64 = 86_400;
const SNOOZE_WEEK: i64 = 604_800;

#[derive(Default)]
pub struct NotificationUiState {
    pub selected: usize,
    pub show_hidden: bool,
}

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

pub fn thread_key(account_id: &str, notification_id: &str) -> String {
    format!("{account_id}:{notification_id}")
}

fn repo_muted(prefs: &UiPrefs, repo: &str) -> bool {
    prefs
        .muted_notification_repos
        .iter()
        .any(|muted| muted == repo)
}

fn thread_muted(prefs: &UiPrefs, account_id: &str, notification_id: &str) -> bool {
    let key = thread_key(account_id, notification_id);
    prefs
        .muted_notification_threads
        .iter()
        .any(|muted| muted == &key)
}

fn snoozed_until(
    prefs: &UiPrefs,
    account_id: &str,
    notification_id: &str,
    now: i64,
) -> Option<i64> {
    let key = thread_key(account_id, notification_id);
    prefs
        .snoozed_notifications
        .iter()
        .find(|entry| entry.key == key && entry.until > now)
        .map(|entry| entry.until)
}

fn notification_hidden(prefs: &UiPrefs, note: &Notification, now: i64) -> bool {
    repo_muted(prefs, &note.repo_full_name)
        || thread_muted(prefs, &note.account_id, &note.id)
        || snoozed_until(prefs, &note.account_id, &note.id, now).is_some()
}

/// Visible notifications in display order plus the number hidden by mute/snooze.
fn compute_notes(app: &mut JigitApp) -> (Vec<Notification>, usize) {
    let all_notes = app.combined_notifications_shared();
    let query = app.search.trim().to_ascii_lowercase();
    let mut notes: Vec<Notification> = all_notes
        .iter()
        .filter(|n| match app.notification_filter {
            NotificationFilter::All => true,
            NotificationFilter::Unread => n.unread,
            NotificationFilter::Mentions => is_mention(n),
            NotificationFilter::Issues => n.subject_type == SubjectType::Issue,
            NotificationFilter::Pulls => n.subject_type == SubjectType::PullRequest,
        })
        .filter(|n| {
            app.notification_forge
                .as_ref()
                .is_none_or(|kind| &app.forge_for(&n.account_id) == kind)
        })
        .filter(|n| {
            query.is_empty()
                || n.subject_title.to_ascii_lowercase().contains(&query)
                || n.repo_full_name.to_ascii_lowercase().contains(&query)
                || n.reason.to_ascii_lowercase().contains(&query)
        })
        .cloned()
        .collect();
    let now = chrono::Utc::now().timestamp();
    let hidden = notes
        .iter()
        .filter(|note| notification_hidden(&app.config.ui, note, now))
        .count();
    if !app.notification_ui.show_hidden {
        notes.retain(|note| !notification_hidden(&app.config.ui, note, now));
    }
    if app.notification_grouped {
        notes.sort_by(|a, b| {
            a.repo_full_name
                .to_ascii_lowercase()
                .cmp(&b.repo_full_name.to_ascii_lowercase())
                .then_with(|| b.updated_at.cmp(&a.updated_at))
        });
    } else {
        notes.sort_by_key(|a| std::cmp::Reverse(a.updated_at));
    }
    (notes, hidden)
}

/// Open an issue/pull request notification inside Jigit when possible.
pub fn open_notification_in_app(app: &mut JigitApp, note: &Notification) -> bool {
    let is_item = matches!(
        note.subject_type,
        SubjectType::Issue | SubjectType::PullRequest
    );
    if !is_item || note.repo_full_name.trim().is_empty() || note.html_url.is_empty() {
        return false;
    }
    if note.unread {
        app.mark_notification_read(&note.account_id, &note.id);
    }
    app.open_repository_at(
        &note.account_id,
        &note.repo_full_name,
        if note.subject_type == SubjectType::PullRequest {
            RepositoryTab::PullRequests
        } else {
            RepositoryTab::Issues
        },
        Some(note.html_url.clone()),
    );
    true
}

fn open_notification_external(app: &mut JigitApp, note: &Notification) {
    if note.unread {
        app.mark_notification_read(&note.account_id, &note.id);
    }
    if let Err(err) = open::that(&note.html_url) {
        app.set_status(tr_fmt!("Could not open link: {}", err), true);
    }
}

fn open_notification(app: &mut JigitApp, note: &Notification) {
    if !open_notification_in_app(app, note) {
        open_notification_external(app, note);
    }
}

impl JigitApp {
    pub fn prune_expired_snoozes(&mut self) -> bool {
        let now = chrono::Utc::now().timestamp();
        let before = self.config.ui.snoozed_notifications.len();
        self.config
            .ui
            .snoozed_notifications
            .retain(|entry| entry.until > now);
        self.config.ui.snoozed_notifications.len() != before
    }

    pub fn toggle_mute_notification_repo(&mut self, repo: &str) {
        if let Some(index) = self
            .config
            .ui
            .muted_notification_repos
            .iter()
            .position(|entry| entry == repo)
        {
            self.config.ui.muted_notification_repos.remove(index);
            self.set_status(tr_fmt!("Unmuted notifications from {}.", repo), false);
        } else {
            self.config
                .ui
                .muted_notification_repos
                .push(repo.to_owned());
            self.set_status(tr_fmt!("Muted notifications from {}.", repo), false);
        }
        self.persist_ui_prefs();
    }

    pub fn toggle_mute_notification_thread(&mut self, account_id: &str, notification_id: &str) {
        let key = thread_key(account_id, notification_id);
        if let Some(index) = self
            .config
            .ui
            .muted_notification_threads
            .iter()
            .position(|entry| entry == &key)
        {
            self.config.ui.muted_notification_threads.remove(index);
            self.set_status(tr("Unmuted this notification thread."), false);
        } else {
            self.config.ui.muted_notification_threads.push(key);
            self.set_status(tr("Muted this notification thread."), false);
        }
        self.persist_ui_prefs();
    }

    pub fn snooze_notification(&mut self, account_id: &str, notification_id: &str, seconds: i64) {
        let key = thread_key(account_id, notification_id);
        let until = chrono::Utc::now().timestamp() + seconds;
        self.config
            .ui
            .snoozed_notifications
            .retain(|entry| entry.key != key);
        self.config
            .ui
            .snoozed_notifications
            .push(SnoozedNotification { key, until });
        let message = match seconds {
            SNOOZE_HOUR => tr("Snoozed for 1 hour."),
            SNOOZE_DAY => tr("Snoozed for 1 day."),
            SNOOZE_WEEK => tr("Snoozed for 1 week."),
            _ => tr("Notification snoozed."),
        };
        self.set_status(message, false);
        self.persist_ui_prefs();
    }

    pub fn unsnooze_notification(&mut self, account_id: &str, notification_id: &str) {
        let key = thread_key(account_id, notification_id);
        self.config
            .ui
            .snoozed_notifications
            .retain(|entry| entry.key != key);
        self.set_status(tr("Notification unsnoozed."), false);
        self.persist_ui_prefs();
    }
}

/// Keyboard shortcuts for the notification inbox. Called before Vim scrolling
/// so `j`/`k` navigate notifications instead of scrolling this view.
pub fn handle_keys(app: &mut JigitApp, ctx: &egui::Context) {
    if app.settings.capturing.is_some() || ctx.egui_wants_keyboard_input() {
        return;
    }
    let (notes, _) = compute_notes(app);
    if notes.is_empty() {
        app.notification_ui.selected = 0;
        return;
    }
    if app.notification_ui.selected >= notes.len() {
        app.notification_ui.selected = notes.len() - 1;
    }
    let down = ctx.input_mut(|input| {
        input.consume_key(egui::Modifiers::NONE, egui::Key::J)
            || input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown)
    });
    let up = ctx.input_mut(|input| {
        input.consume_key(egui::Modifiers::NONE, egui::Key::K)
            || input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp)
    });
    if down {
        app.notification_ui.selected = (app.notification_ui.selected + 1).min(notes.len() - 1);
    }
    if up {
        app.notification_ui.selected = app.notification_ui.selected.saturating_sub(1);
    }
    let open = ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
    let mark_read = ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::M));
    let snooze_day = ctx.input_mut(|input| input.consume_key(egui::Modifiers::SHIFT, egui::Key::S));
    let snooze_hour = ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::S));
    let mark_unread = ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::U));
    let toggle_mute = ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::X));
    let Some(note) = notes.get(app.notification_ui.selected).cloned() else {
        return;
    };
    if open {
        open_notification(app, &note);
    }
    if mark_read {
        app.mark_notification_read(&note.account_id, &note.id);
    }
    if mark_unread {
        app.mark_notification_unread_local(&note.account_id, &note.id);
    }
    if snooze_hour {
        app.snooze_notification(&note.account_id, &note.id, SNOOZE_HOUR);
    }
    if snooze_day {
        app.snooze_notification(&note.account_id, &note.id, SNOOZE_DAY);
    }
    if toggle_mute {
        let repo = note.repo_full_name.to_string();
        app.toggle_mute_notification_repo(&repo);
    }
}

pub fn show(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette) {
    if app.prune_expired_snoozes() {
        app.persist_ui_prefs();
    }
    let unread = app
        .combined_notifications_shared()
        .iter()
        .filter(|n| n.unread)
        .count();
    let mut kinds: Vec<ForgeKind> = app.all_accounts().into_iter().map(|a| a.forge).collect();
    kinds.sort_by_key(|k| k.to_string());
    kinds.dedup();
    let kind_labels: Vec<(ForgeKind, String)> = kinds
        .into_iter()
        .map(|kind| {
            let label = match kind.as_str() {
                ForgeKind::GITHUB => "GitHub".to_owned(),
                ForgeKind::CODEBERG => "Codeberg".to_owned(),
                other => other.to_owned(),
            };
            (kind, label)
        })
        .collect();
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr("Notifications")).heading().color(p.text));
        if unread > 0 {
            badge(ui, p, &unread.to_string(), p.gold_soft, p.warning);
        }
        if app.notification_filter != NotificationFilter::All || app.notification_forge.is_some() {
            let mut parts = Vec::new();
            if app.notification_filter != NotificationFilter::All {
                parts.push(app.notification_filter.label().to_owned());
            }
            if let Some(kind) = &app.notification_forge {
                parts.push(
                    kind_labels
                        .iter()
                        .find(|(candidate, _)| candidate == kind)
                        .map(|(_, label)| label.clone())
                        .unwrap_or_else(|| kind.to_string()),
                );
            }
            ui.label(RichText::new(parts.join(" · ")).small().color(p.muted));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let grouped = app.notification_grouped;
            if icons::icon_toggle(
                ui,
                p,
                icons::Icon::Repository,
                grouped,
                if grouped {
                    tr("Group by repository")
                } else {
                    tr("Flat list")
                },
            )
            .clicked()
            {
                app.notification_grouped = !grouped;
                app.persist_ui_prefs();
            }
            icons::menu_button(ui, p, icons::Icon::Filter, tr("Filters"), |ui| {
                icons::menu_heading(ui, p, tr("Status"));
                for filter in [
                    NotificationFilter::All,
                    NotificationFilter::Unread,
                    NotificationFilter::Mentions,
                    NotificationFilter::Issues,
                    NotificationFilter::Pulls,
                ] {
                    let selected = app.notification_filter == filter;
                    let label = if selected {
                        format!("{} (current)", filter.label())
                    } else {
                        filter.label().to_owned()
                    };
                    if icons::menu_item(ui, p, icons::Icon::Filter, &label) {
                        app.notification_filter = filter;
                        app.notification_ui.selected = 0;
                        app.persist_ui_prefs();
                        ui.close();
                    }
                }
                if !kind_labels.is_empty() {
                    ui.separator();
                    icons::menu_heading(ui, p, tr("Forge"));
                    let all = app.notification_forge.is_none();
                    let label = if all {
                        format!("{} (current)", tr("All forges"))
                    } else {
                        tr("All forges").to_owned()
                    };
                    if icons::menu_item(ui, p, icons::Icon::Repository, &label) {
                        app.notification_forge = None;
                        app.notification_ui.selected = 0;
                        app.persist_ui_prefs();
                        ui.close();
                    }
                    for (kind, name) in &kind_labels {
                        let selected = app.notification_forge.as_ref() == Some(kind);
                        let label = if selected {
                            format!("{name} (current)")
                        } else {
                            name.clone()
                        };
                        if icons::menu_item(ui, p, icons::Icon::Repository, &label) {
                            app.notification_forge = Some(kind.clone());
                            app.notification_ui.selected = 0;
                            app.persist_ui_prefs();
                            ui.close();
                        }
                    }
                }
            });
        });
    });
    ui.add_space(8.0);

    let query = app.search.trim().to_ascii_lowercase();
    let has_custom_filter = app.notification_filter != NotificationFilter::All
        || app.notification_forge.is_some()
        || !query.is_empty();
    let all_notes = app.combined_notifications_shared();
    let before_search = all_notes
        .iter()
        .filter(|n| match app.notification_filter {
            NotificationFilter::All => true,
            NotificationFilter::Unread => n.unread,
            NotificationFilter::Mentions => is_mention(n),
            NotificationFilter::Issues => n.subject_type == SubjectType::Issue,
            NotificationFilter::Pulls => n.subject_type == SubjectType::PullRequest,
        })
        .filter(|n| {
            app.notification_forge
                .as_ref()
                .is_none_or(|kind| &app.forge_for(&n.account_id) == kind)
        })
        .count();
    let matching = all_notes
        .iter()
        .filter(|n| match app.notification_filter {
            NotificationFilter::All => true,
            NotificationFilter::Unread => n.unread,
            NotificationFilter::Mentions => is_mention(n),
            NotificationFilter::Issues => n.subject_type == SubjectType::Issue,
            NotificationFilter::Pulls => n.subject_type == SubjectType::PullRequest,
        })
        .filter(|n| {
            app.notification_forge
                .as_ref()
                .is_none_or(|kind| &app.forge_for(&n.account_id) == kind)
        })
        .filter(|n| {
            query.is_empty()
                || n.subject_title.to_ascii_lowercase().contains(&query)
                || n.repo_full_name.to_ascii_lowercase().contains(&query)
                || n.reason.to_ascii_lowercase().contains(&query)
        })
        .count();
    let hidden_by_search = before_search.saturating_sub(matching);
    let (notes, hidden_by_mute) = compute_notes(app);
    if notes.is_empty() {
        app.notification_ui.selected = 0;
    } else if app.notification_ui.selected >= notes.len() {
        app.notification_ui.selected = notes.len() - 1;
    }
    let now = chrono::Utc::now().timestamp();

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

    if hidden_by_mute > 0 || app.notification_ui.show_hidden {
        card(ui, p, |ui| {
            ui.horizontal_wrapped(|ui| {
                if app.notification_ui.show_hidden {
                    ui.label(
                        RichText::new(tr("Showing muted and snoozed notifications."))
                            .small()
                            .color(p.muted),
                    );
                    if ui
                        .add(subtle_button(p, tr("Hide hidden")))
                        .on_hover_text(tr("Hide muted and snoozed notifications again"))
                        .clicked()
                    {
                        app.notification_ui.show_hidden = false;
                    }
                } else {
                    ui.label(
                        RichText::new(tr_fmt!(
                            "{} muted or snoozed notifications hidden.",
                            hidden_by_mute
                        ))
                        .small()
                        .color(p.muted),
                    );
                    if ui
                        .add(subtle_button(p, tr("Show hidden")))
                        .on_hover_text(tr("Show muted and snoozed notifications"))
                        .clicked()
                    {
                        app.notification_ui.show_hidden = true;
                    }
                }
            });
        });
        ui.add_space(6.0);
    }

    let unread_visible = notes.iter().filter(|n| n.unread).count();
    if unread_visible > 0 {
        // Right-to-left layouts must live inside a horizontal row; placing one
        // directly in the vertical page would stretch it to all remaining height.
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = if has_custom_filter {
                    tr("Mark shown read")
                } else {
                    tr("Mark all read")
                };
                if icons::icon_button(ui, p, icons::Icon::Check, label).clicked() {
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
        let mut groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (index, note) in notes.iter().enumerate() {
            let repo = if note.repo_full_name.trim().is_empty() {
                tr("Unknown repository").to_owned()
            } else {
                note.repo_full_name.to_string()
            };
            groups.entry(repo).or_default().push(index);
        }
        for (repo, indices) in groups {
            let unread_in_group = indices.iter().filter(|idx| notes[**idx].unread).count();
            ui.horizontal(|ui| {
                ui.label(RichText::new(&repo).strong().color(p.text));
                badge(ui, p, &indices.len().to_string(), p.canvas, p.muted);
                if unread_in_group > 0 {
                    ui.label(
                        RichText::new(tr_fmt!("{} unread", unread_in_group))
                            .small()
                            .color(p.warning),
                    );
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if unread_in_group > 0
                        && icons::icon_button(ui, p, icons::Icon::Check, tr("Mark group read"))
                            .on_hover_text(tr("Mark every notification in this repository as read"))
                            .clicked()
                    {
                        let ids: Vec<(std::sync::Arc<str>, String)> = indices
                            .iter()
                            .filter(|idx| notes[**idx].unread)
                            .map(|idx| {
                                let note = &notes[*idx];
                                (note.account_id.clone(), note.id.clone())
                            })
                            .collect();
                        for (account_id, id) in ids {
                            app.mark_notification_read(&account_id, &id);
                        }
                    }
                });
            });
            ui.add_space(4.0);
            card(ui, p, |ui| {
                for (row, index) in indices.iter().enumerate() {
                    if row > 0 {
                        ui.separator();
                    }
                    let selected = app.notification_ui.selected == *index;
                    note_row(app, ui, p, &notes[*index], selected, now);
                }
            });
            ui.add_space(10.0);
        }
    } else {
        card(ui, p, |ui| {
            for (index, note) in notes.iter().enumerate() {
                if index > 0 {
                    ui.separator();
                }
                let selected = app.notification_ui.selected == index;
                note_row(app, ui, p, note, selected, now);
            }
        });
    }
}

fn note_row(
    app: &mut JigitApp,
    ui: &mut egui::Ui,
    p: &Palette,
    note: &Notification,
    selected: bool,
    now: i64,
) {
    let prefs = &app.config.ui;
    let is_repo_muted = repo_muted(prefs, &note.repo_full_name);
    let is_thread_muted = thread_muted(prefs, &note.account_id, &note.id);
    let snooze_until = snoozed_until(prefs, &note.account_id, &note.id, now);
    egui::Frame::default()
        .fill(if selected { p.brand_soft } else { p.panel })
        .corner_radius(8.0)
        .inner_margin(egui::Margin::symmetric(6, 5))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                if note.unread {
                    let pos = ui.cursor().left_top();
                    ui.painter().rect_filled(
                        egui::Rect::from_min_size(
                            pos + egui::vec2(0.0, 2.0),
                            egui::vec2(3.0, 30.0),
                        ),
                        1.0,
                        p.gold,
                    );
                    ui.add_space(6.0);
                } else {
                    ui.add_space(9.0);
                }
                forge_dot(ui, p, &app.forge_for(&note.account_id));
                ui.vertical(|ui| {
                    ui.horizontal_wrapped(|ui| {
                        if super::widgets::clickable_name(ui, p, &note.subject_title, true)
                            .on_hover_text(tr("Open"))
                            .clicked()
                        {
                            open_notification(app, note);
                        }
                        subject_badge(ui, p, note.subject_type);
                        if is_mention(note) {
                            badge(ui, p, tr("mention"), p.gold_soft, p.warning);
                        }
                        if is_repo_muted {
                            badge(ui, p, tr("muted repo"), p.canvas, p.muted);
                        }
                        if is_thread_muted {
                            badge(ui, p, tr("muted thread"), p.canvas, p.muted);
                        }
                        if snooze_until.is_some() {
                            badge(ui, p, tr("snoozed"), p.gold_soft, p.warning);
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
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
                    icons::menu_button(ui, p, icons::Icon::More, tr("More"), |ui| {
                        if matches!(
                            note.subject_type,
                            SubjectType::Issue | SubjectType::PullRequest
                        ) && !note.repo_full_name.trim().is_empty()
                            && icons::menu_item(ui, p, icons::Icon::External, tr("Open in Jigit"))
                        {
                            open_notification_in_app(app, note);
                            ui.close();
                        }
                        if icons::menu_item(ui, p, icons::Icon::External, tr("Open on forge")) {
                            open_notification_external(app, note);
                            ui.close();
                        }
                        if note.unread
                            && icons::menu_item(ui, p, icons::Icon::Check, tr("Mark read"))
                        {
                            app.mark_notification_read(&note.account_id, &note.id);
                            ui.close();
                        }
                        if icons::menu_item(ui, p, icons::Icon::Comment, tr("Mark unread")) {
                            app.mark_notification_unread_local(&note.account_id, &note.id);
                            ui.close();
                        }
                        ui.separator();
                        if is_repo_muted {
                            if icons::menu_item(ui, p, icons::Icon::Eye, tr("Unmute repository")) {
                                app.toggle_mute_notification_repo(&note.repo_full_name);
                                ui.close();
                            }
                        } else if icons::menu_item(ui, p, icons::Icon::Eye, tr("Mute repository")) {
                            app.toggle_mute_notification_repo(&note.repo_full_name);
                            ui.close();
                        }
                        if is_thread_muted {
                            if icons::menu_item(
                                ui,
                                p,
                                icons::Icon::Comment,
                                tr("Unmute this thread"),
                            ) {
                                app.toggle_mute_notification_thread(&note.account_id, &note.id);
                                ui.close();
                            }
                        } else if icons::menu_item(
                            ui,
                            p,
                            icons::Icon::Comment,
                            tr("Mute this thread"),
                        ) {
                            app.toggle_mute_notification_thread(&note.account_id, &note.id);
                            ui.close();
                        }
                        ui.separator();
                        if icons::menu_item(ui, p, icons::Icon::History, tr("Snooze 1 hour")) {
                            app.snooze_notification(&note.account_id, &note.id, SNOOZE_HOUR);
                            ui.close();
                        }
                        if icons::menu_item(ui, p, icons::Icon::History, tr("Snooze 1 day")) {
                            app.snooze_notification(&note.account_id, &note.id, SNOOZE_DAY);
                            ui.close();
                        }
                        if icons::menu_item(ui, p, icons::Icon::History, tr("Snooze 1 week")) {
                            app.snooze_notification(&note.account_id, &note.id, SNOOZE_WEEK);
                            ui.close();
                        }
                        if snooze_until.is_some()
                            && icons::menu_item(ui, p, icons::Icon::Close, tr("Unsnooze"))
                        {
                            app.unsnooze_notification(&note.account_id, &note.id);
                            ui.close();
                        }
                    });
                });
            });
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Notification;

    fn note(account: &str, id: &str, repo: &str) -> Notification {
        Notification {
            id: id.into(),
            account_id: account.into(),
            repo_full_name: repo.into(),
            subject_title: "Title".into(),
            subject_type: SubjectType::Issue,
            reason: "subscribed".into(),
            unread: true,
            html_url: format!("https://example.test/{repo}/issues/1"),
            updated_at: None,
        }
    }

    #[test]
    fn repo_thread_and_snooze_mute_rules() {
        let mut prefs = UiPrefs::default();
        let target = note("github:alice", "42", "acme/demo");
        let other = note("github:alice", "43", "acme/other");
        let now = 1_000;
        assert!(!notification_hidden(&prefs, &target, now));

        prefs.muted_notification_repos.push("acme/demo".into());
        assert!(notification_hidden(&prefs, &target, now));
        assert!(!notification_hidden(&prefs, &other, now));
        prefs.muted_notification_repos.clear();

        prefs
            .muted_notification_threads
            .push(thread_key("github:alice", "42"));
        assert!(notification_hidden(&prefs, &target, now));
        assert!(!notification_hidden(&prefs, &other, now));
        prefs.muted_notification_threads.clear();

        prefs.snoozed_notifications.push(SnoozedNotification {
            key: thread_key("github:alice", "42"),
            until: now + 60,
        });
        assert!(notification_hidden(&prefs, &target, now));
        assert!(!notification_hidden(&prefs, &target, now + 61));
    }
}
