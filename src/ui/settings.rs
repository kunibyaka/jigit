//! Settings page: appearance and theme selection.

use super::JigitApp;
use super::widgets::{badge, card, section_title};
use crate::theme::{Palette, ThemeMode, primary_button, subtle_button};
use egui::{CornerRadius, RichText, Sense, Stroke, Vec2};

impl JigitApp {
    pub fn set_theme(&mut self, theme: ThemeMode) {
        if self.config.theme == theme {
            return;
        }
        self.config.theme = theme;
        self.save_config();
        self.set_status(format!("Theme changed to {}.", theme.label()), false);
    }
}

pub fn show(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette) {
    ui.label(RichText::new("Settings").heading().color(p.text));
    ui.label(RichText::new("Appearance and interface preferences for this device.").color(p.muted));
    ui.add_space(16.0);

    section_title(ui, p, "Theme", Some("pick a color theme for Jigit"));
    ui.add_space(8.0);

    let gap = 14.0;
    let card_width = ((ui.available_width() - gap) / 2.0).clamp(260.0, 440.0);
    let mut selected_theme = app.config.theme;
    egui::Grid::new("settings_theme_grid")
        .num_columns(2)
        .spacing([gap, gap])
        .show(ui, |ui| {
            for (index, theme) in ThemeMode::ALL.iter().enumerate() {
                if theme_card(ui, p, card_width, *theme, app.config.theme == *theme) {
                    selected_theme = *theme;
                }
                if index % 2 == 1 {
                    ui.end_row();
                }
            }
        });
    if selected_theme != app.config.theme {
        app.set_theme(selected_theme);
    }

    ui.add_space(18.0);
    section_title(
        ui,
        p,
        "Current palette",
        Some(&format!(
            "{} · saved automatically",
            app.config.theme.label()
        )),
    );
    ui.add_space(8.0);
    card(ui, p, |ui| {
        ui.set_min_width(ui.available_width());
        let preview = Palette::for_mode(app.config.theme);
        ui.horizontal(|ui| {
            theme_swatch(ui, &preview, 76.0, 52.0);
            ui.add_space(6.0);
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(app.config.theme.label())
                        .size(16.0)
                        .strong()
                        .color(p.text),
                );
                ui.label(
                    RichText::new(app.config.theme.description())
                        .small()
                        .color(p.muted),
                );
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    badge(ui, p, "open", p.success_soft, p.success);
                    badge(ui, p, "merged", p.brand_soft, p.brand_strong);
                    badge(ui, p, "closed", p.danger_soft, p.danger);
                    badge(ui, p, "warning", p.gold_soft, p.warning);
                });
            });
        });
        ui.add_space(10.0);
        ui.separator();
        ui.add_space(8.0);
        ui.label(
            RichText::new(
                "Clickable repository, issue and file names highlight with an accent pill and underline on hover.",
            )
            .small()
            .color(p.muted),
        );
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let _ = ui.add(primary_button(p, "Primary action"));
            let _ = ui.add(subtle_button(p, "Secondary"));
            ui.label(RichText::new("Muted hint text").small().color(p.muted));
        });
    });
    ui.add_space(18.0);

    section_title(ui, p, "Keyboard", Some("quick navigation"));
    ui.add_space(8.0);
    card(ui, p, |ui| {
        ui.set_min_width(ui.available_width());
        for (keys, action) in [
            (
                "Ctrl+1 … Ctrl+6",
                "Dashboard, Repositories, Issues, Pull requests, Notifications, Last updates",
            ),
            ("Ctrl+,", "Settings"),
            ("Ctrl+R / F5", "Refresh all connected accounts"),
            ("Ctrl+F", "Focus search"),
            ("Esc", "Go back or clear search"),
        ] {
            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(
                    egui::vec2(130.0, 20.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.set_min_width(130.0);
                        ui.label(
                            RichText::new(keys)
                                .monospace()
                                .small()
                                .color(p.brand_strong),
                        );
                    },
                );
                ui.label(RichText::new(action).small().color(p.muted));
            });
        }
    });
}

fn theme_card(
    ui: &mut egui::Ui,
    p: &Palette,
    width: f32,
    theme: ThemeMode,
    selected: bool,
) -> bool {
    let preview = Palette::for_mode(theme);
    let frame = egui::Frame::default()
        .fill(if selected { p.brand_soft } else { p.panel })
        .stroke(Stroke::new(
            if selected { 1.5 } else { 1.0 },
            if selected { p.brand } else { p.border },
        ))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::symmetric(14, 12));
    let response = frame
        .show(ui, |ui| {
            ui.set_min_width((width - 28.0).max(120.0));
            ui.set_max_width((width - 28.0).max(120.0));
            ui.horizontal(|ui| {
                theme_swatch(ui, &preview, 62.0, 42.0);
                ui.add_space(4.0);
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(theme.label()).strong().color(p.text));
                        if selected {
                            let bg = if selected { p.panel } else { p.brand_soft };
                            badge(ui, p, "Active", bg, p.brand_strong);
                        }
                    });
                    ui.label(RichText::new(theme.description()).small().color(p.muted));
                });
            });
        })
        .response;
    let response = response.interact(Sense::click());
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        ui.painter().rect_stroke(
            response.rect,
            CornerRadius::same(12),
            Stroke::new(1.5, p.brand),
            egui::StrokeKind::Inside,
        );
    }
    response.clicked()
}

fn theme_swatch(ui: &mut egui::Ui, preview: &Palette, width: f32, height: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 8.0, preview.canvas);
    painter.rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0, preview.border),
        egui::StrokeKind::Inside,
    );
    let inner = rect.shrink(4.0);
    let sidebar_width = inner.width() * 0.32;
    painter.rect_filled(
        egui::Rect::from_min_size(inner.min, egui::vec2(sidebar_width, inner.height())),
        5.0,
        preview.sidebar,
    );
    let panel = egui::Rect::from_min_max(
        egui::pos2(inner.left() + sidebar_width + 3.0, inner.top()),
        inner.max,
    );
    painter.rect_filled(panel, 4.0, preview.panel);
    let x = panel.left() + 5.0;
    painter.rect_filled(
        egui::Rect::from_min_size(
            egui::pos2(x, panel.top() + 6.0),
            egui::vec2(panel.width() * 0.62, 4.0),
        ),
        2.0,
        preview.brand,
    );
    painter.rect_filled(
        egui::Rect::from_min_size(
            egui::pos2(x, panel.top() + 14.0),
            egui::vec2(panel.width() * 0.78, 3.0),
        ),
        1.5,
        preview.brand_soft,
    );
    painter.rect_filled(
        egui::Rect::from_min_size(
            egui::pos2(x, panel.top() + 21.0),
            egui::vec2(panel.width() * 0.5, 3.0),
        ),
        1.5,
        preview.muted,
    );
    painter.circle_filled(
        egui::pos2(inner.left() + sidebar_width / 2.0, inner.top() + 9.0),
        2.7,
        preview.brand_soft,
    );
}
