//! Keyboard shortcut cheat sheet overlay (`?`).

use super::JigitApp;
use crate::i18n::tr;
use crate::shortcuts::ShortcutAction;
use crate::theme::Palette;
use crate::tr_fmt;
use egui::RichText;

pub fn show(app: &mut JigitApp, ctx: &egui::Context) {
    if !app.show_shortcuts {
        return;
    }
    let p = Palette::for_mode(app.config.theme);
    let bindings: Vec<(String, String)> = ShortcutAction::ALL
        .into_iter()
        .map(|action| {
            (
                tr(action.label()).to_owned(),
                app.config.keybindings.binding(action).to_owned(),
            )
        })
        .collect();
    let mut open = true;
    egui::Window::new(tr("Keyboard shortcuts"))
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .frame(
            egui::Frame::default()
                .fill(p.panel)
                .stroke(egui::Stroke::new(1.0, p.border))
                .corner_radius(12.0)
                .inner_margin(egui::Margin::symmetric(18, 14)),
        )
        .open(&mut open)
        .show(ctx, |ui| {
            ui.set_min_width(480.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(tr("Keyboard shortcuts"))
                        .strong()
                        .color(p.text),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(tr("Press ? or Esc to close"))
                            .small()
                            .color(p.muted),
                    );
                });
            });
            ui.add_space(8.0);
            egui::Grid::new("shortcut_cheatsheet_grid")
                .num_columns(2)
                .spacing([24.0, 6.0])
                .show(ui, |ui| {
                    for (label, binding) in &bindings {
                        ui.label(RichText::new(label).small().color(p.text));
                        ui.label(
                            RichText::new(binding)
                                .monospace()
                                .small()
                                .color(p.brand_strong),
                        );
                        ui.end_row();
                    }
                });
            ui.add_space(8.0);
            ui.separator();
            ui.add_space(6.0);
            ui.label(
                RichText::new(tr("Lists and notifications"))
                    .small()
                    .strong()
                    .color(p.muted),
            );
            let fixed = [
                (
                    "j / k, arrows",
                    "Move selection in Issues, Pull requests and Notifications",
                ),
                ("Enter", "Open selected notification or item"),
                ("m / u", "Mark selected notification read / unread"),
                ("s / Shift+S", "Snooze selected notification 1 hour / 1 day"),
                ("x", "Mute or unmute the selected notification repository"),
                ("?", "Show or hide this shortcut cheat sheet"),
            ];
            egui::Grid::new("shortcut_cheatsheet_fixed")
                .num_columns(2)
                .spacing([24.0, 6.0])
                .show(ui, |ui| {
                    for (binding, description) in fixed {
                        ui.label(
                            RichText::new(binding)
                                .monospace()
                                .small()
                                .color(p.brand_strong),
                        );
                        ui.label(RichText::new(tr(description)).small().color(p.text));
                        ui.end_row();
                    }
                });
            ui.add_space(8.0);
            if app.config.vim_mode {
                ui.label(
                    RichText::new(tr(
                        "Vim mode: j/k scroll, h/l horizontal, gg/G top/bottom, Ctrl+D/U half page, Ctrl+B page, / or Ctrl+F search",
                    ))
                    .small()
                    .color(p.muted),
                );
            } else {
                ui.label(
                    RichText::new(tr_fmt!(
                        "{} is bound to {}",
                        tr("Command palette"),
                        app.config
                            .keybindings
                            .binding(ShortcutAction::CommandPalette)
                    ))
                    .small()
                    .color(p.muted),
                );
            }
        });
    app.show_shortcuts = open;
}
