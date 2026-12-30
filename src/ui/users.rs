//! Dashboard profile state and the daily activity heatmap.

use super::JigitApp;
use crate::demo;
use crate::i18n::tr;
use crate::model::{ActivityDay, UserOverview};
use crate::theme::Palette;
use crate::tr_fmt;
use crate::worker::{Command, user_key};
use chrono::{Datelike, Duration, NaiveDate, Utc};
use egui::{Color32, RichText, Vec2};
use std::collections::HashMap;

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
        if let Some(slot) = self.dashboard_overviews.get_mut(&key) {
            slot.loading = false;
            match result {
                Ok(overview) => {
                    slot.overview = Some(overview);
                    slot.error = None;
                }
                Err(err) => {
                    slot.overview = None;
                    slot.error = Some(err);
                }
            }
        }
    }

    /// Load profile overviews for every visible account (All accounts mode).
    pub fn ensure_all_dashboard_profiles(&mut self) {
        let accounts = self.visible_accounts();
        for account in accounts {
            let key = user_key(&account.id, &account.username);
            if let Some(slot) = self.dashboard_overviews.get(&key)
                && (slot.loading || slot.overview.is_some() || slot.error.is_some())
            {
                continue;
            }
            if self.is_demo(&account.id) {
                let overview = demo::user_overview(&account, &account.username);
                self.dashboard_overviews.insert(
                    key.clone(),
                    ProfileSlot {
                        key: Some(key),
                        loading: false,
                        overview: Some(overview),
                        error: None,
                    },
                );
            } else {
                let username = account.username.clone();
                self.worker
                    .send(Command::LoadUserOverview { account, username });
                self.dashboard_overviews.insert(
                    key.clone(),
                    ProfileSlot {
                        key: Some(key),
                        loading: true,
                        overview: None,
                        error: None,
                    },
                );
            }
        }
    }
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
    super::widgets::card(ui, p, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr("Activity")).strong().color(p.text));
            ui.label(
                RichText::new(tr_fmt!("{} contributions in the last year", total))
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
                                let _ = response.on_hover_text(tr_fmt!(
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
            ui.label(RichText::new(tr("Less")).small().color(p.muted));
            for level in 0..=5 {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(11.0), egui::Sense::hover());
                ui.painter()
                    .rect_filled(rect, 2.0, activity_level_color(p, level));
            }
            ui.label(RichText::new(tr("More")).small().color(p.muted));
        });
    });
}
