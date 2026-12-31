//! Settings page: appearance and theme selection.

use super::JigitApp;
use super::icons;
use super::widgets::{badge, card, section_title, status_line};
use crate::i18n::{self, Language, tr};
use crate::shortcuts::{self, ShortcutAction};
use crate::theme::{Accent, Density, Palette, ThemeMode, primary_button, subtle_button};
use crate::tr_fmt;
use crate::updater::{InstalledUpdate, UpdateInfo};
use crate::worker::Command;
use egui::{CornerRadius, RichText, Sense, Stroke, Vec2};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SettingsTab {
    #[default]
    Appearance,
    Behaviour,
    Shortcuts,
}

#[derive(Default)]
pub struct SettingsState {
    pub capturing: Option<ShortcutAction>,
    pub error: Option<String>,
    pub tab: SettingsTab,
    pub update_checking: bool,
    pub update_installing: bool,
    pub update_result: Option<Result<UpdateInfo, String>>,
    pub update_install_result: Option<Result<InstalledUpdate, String>>,
}

impl JigitApp {
    pub fn check_for_updates(&mut self) {
        if self.settings.update_checking || self.settings.update_installing {
            return;
        }
        self.settings.update_checking = true;
        self.worker.send(Command::CheckForUpdates);
    }

    pub fn install_update(&mut self, info: UpdateInfo) {
        if self.settings.update_installing {
            return;
        }
        self.settings.update_installing = true;
        self.settings.update_install_result = None;
        self.worker.send(Command::InstallUpdate { info });
        self.set_status(tr("Downloading update..."), false);
    }

    pub fn apply_update_checked(&mut self, result: Result<UpdateInfo, String>) {
        self.settings.update_checking = false;
        self.config.ui.last_update_check = chrono::Utc::now().timestamp();
        self.save_config();
        match &result {
            Ok(info) if info.available => self.set_status(
                tr_fmt!(
                    "Update {} is available (current {}).",
                    info.latest_version,
                    info.current_version
                ),
                false,
            ),
            Ok(info) => self.set_status(
                tr_fmt!("Jigit is up to date (v{}).", info.current_version),
                false,
            ),
            Err(err) => self.set_status(tr_fmt!("Update check failed: {}", err), true),
        }
        self.settings.update_result = Some(result);
    }

    pub fn apply_update_installed(&mut self, result: Result<InstalledUpdate, String>) {
        self.settings.update_installing = false;
        match &result {
            Ok(installed) => self.set_status(
                tr_fmt!("Update {} installed; restart Jigit.", installed.version),
                false,
            ),
            Err(err) => self.set_status(tr_fmt!("Update installation failed: {}", err), true),
        }
        self.settings.update_install_result = Some(result);
    }

    pub fn relaunch_after_update(&mut self, ctx: &egui::Context, path: &str) {
        match std::process::Command::new(path).spawn() {
            Ok(_) => {
                self.quitting_via_tray = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Err(err) => self.set_status(tr_fmt!("Could not restart Jigit: {}", err), true),
        }
    }

    pub fn set_theme(&mut self, theme: ThemeMode) {
        if self.config.theme == theme {
            return;
        }
        self.config.theme = theme;
        self.highlight_cache.clear();
        self.save_config();
        self.set_status(tr_fmt!("Theme changed to {}.", theme.label()), false);
    }
}

pub fn show(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette) {
    ui.label(RichText::new(tr("Settings")).heading().color(p.text));
    ui.label(
        RichText::new(tr("Appearance and interface preferences for this device.")).color(p.muted),
    );
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        for (tab, icon, label) in [
            (SettingsTab::Appearance, icons::Icon::Star, tr("Appearance")),
            (
                SettingsTab::Behaviour,
                icons::Icon::Settings,
                tr("Behaviour"),
            ),
            (
                SettingsTab::Shortcuts,
                icons::Icon::Keyboard,
                tr("Shortcuts"),
            ),
        ] {
            if icons::tab_button(ui, p, icon, label, app.settings.tab == tab).clicked() {
                app.settings.tab = tab;
            }
        }
    });
    ui.add_space(14.0);

    if app.settings.tab == SettingsTab::Appearance {
        section_title(ui, p, tr("Theme"), Some("pick a color theme for Jigit"));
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
            tr("Accent color"),
            Some(tr(
                "override the theme accent across buttons, links and highlights",
            )),
        );
        ui.add_space(8.0);
        card(ui, p, |ui| {
            ui.set_min_width(ui.available_width());
            let mut changed = false;
            ui.horizontal_wrapped(|ui| {
                for accent in Accent::ALL {
                    if accent_chip(ui, p, app.config.theme, accent, app.config.accent == accent) {
                        app.config.accent = accent;
                        changed = true;
                    }
                }
            });
            ui.add_space(8.0);
            ui.separator();
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(tr("Text size")).color(p.text));
                let mut font_scale = app.config.font_scale;
                if ui
                    .add(
                        egui::Slider::new(&mut font_scale, 0.85..=1.25)
                            .step_by(0.05)
                            .custom_formatter(|value, _| tr_fmt!("{:.0}%", value * 100.0)),
                    )
                    .on_hover_text(tr("Scale interface text independently of overall zoom"))
                    .changed()
                {
                    app.config.font_scale = font_scale.clamp(0.85, 1.25);
                    changed = true;
                }
                ui.add_space(8.0);
                ui.label(RichText::new(tr("Density")).color(p.text));
                for density in Density::ALL {
                    if ui
                        .selectable_label(
                            app.config.density == density,
                            RichText::new(tr(density.label())).color(p.text),
                        )
                        .clicked()
                    {
                        app.config.density = density;
                        changed = true;
                    }
                }
            });
            ui.add_space(8.0);
            ui.separator();
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(tr("Sidebar background")).color(p.text));
                let mut custom = app.config.ui.sidebar_color.unwrap_or_else(|| {
                    let sidebar = p.sidebar;
                    [sidebar.r(), sidebar.g(), sidebar.b()]
                });
                if app.config.ui.sidebar_color.is_some()
                    && ui
                        .add(subtle_button(p, tr("Reset to theme")))
                        .on_hover_text(tr("Use the sidebar color from the active theme"))
                        .clicked()
                {
                    app.config.ui.sidebar_color = None;
                    changed = true;
                }
                let response = ui
                    .color_edit_button_srgb(&mut custom)
                    .on_hover_text(tr("Pick a custom sidebar background color"));
                if response.changed() {
                    app.config.ui.sidebar_color = Some(custom);
                    changed = true;
                }
                if app.config.ui.sidebar_color.is_some() {
                    ui.label(
                        RichText::new(tr_fmt!(
                            "#{:02X}{:02X}{:02X}",
                            custom[0],
                            custom[1],
                            custom[2]
                        ))
                        .small()
                        .monospace()
                        .color(p.muted),
                    );
                } else {
                    ui.label(RichText::new(tr("Theme default")).small().color(p.muted));
                }
            });
            if changed {
                app.highlight_cache.clear();
                app.save_config();
            }
        });

        ui.add_space(18.0);
        section_title(
            ui,
            p,
            "Current palette",
            Some(&tr_fmt!(
                "{} · saved automatically",
                app.config.theme.label()
            )),
        );
        ui.add_space(8.0);
        card(ui, p, |ui| {
            ui.set_min_width(ui.available_width());
            let mut preview = Palette::for_mode(app.config.theme);
            preview.apply_accent(app.config.theme, app.config.accent);
            if let Some(rgb) = app.config.ui.sidebar_color {
                preview.apply_sidebar_rgb(rgb);
            }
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
                        badge(ui, p, tr("open"), p.success_soft, p.success);
                        badge(ui, p, tr("merged"), p.brand_soft, p.brand_strong);
                        badge(ui, p, tr("closed"), p.danger_soft, p.danger);
                        badge(ui, p, tr("warning"), p.gold_soft, p.warning);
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
                let _ = ui.add(primary_button(p, tr("Primary action")));
                let _ = ui.add(subtle_button(p, tr("Secondary")));
                ui.label(RichText::new(tr("Muted hint text")).small().color(p.muted));
            });
        });
        ui.add_space(18.0);
    }

    if app.settings.tab == SettingsTab::Behaviour {
        section_title(
            ui,
            p,
            tr("Updates"),
            Some(tr("check GitHub Releases for a new Linux AppImage")),
        );
        ui.add_space(8.0);
        card(ui, p, |ui| {
            ui.set_min_width(ui.available_width());
            let mut check_updates = app.config.ui.check_updates;
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(tr_fmt!(
                        "Current version: {}",
                        crate::updater::current_version()
                    ))
                    .color(p.text),
                );
                if ui
                    .add_enabled(
                        !app.settings.update_checking && !app.settings.update_installing,
                        subtle_button(p, tr("Check for updates")),
                    )
                    .on_hover_text(tr("Query GitHub Releases for the latest Jigit AppImage"))
                    .clicked()
                {
                    app.check_for_updates();
                }
                if ui
                    .checkbox(
                        &mut check_updates,
                        RichText::new(tr("Check automatically on startup")).color(p.text),
                    )
                    .changed()
                {
                    app.config.ui.check_updates = check_updates;
                    app.save_config();
                }
                if app.settings.update_checking {
                    ui.spinner();
                    ui.label(RichText::new(tr("Checking...")).small().color(p.muted));
                }
                if app.settings.update_installing {
                    ui.spinner();
                    ui.label(
                        RichText::new(tr("Downloading and verifying AppImage..."))
                            .small()
                            .color(p.muted),
                    );
                }
            });
            if let Some(result) = app.settings.update_result.clone() {
                ui.add_space(8.0);
                match result {
                    Ok(info) if info.available => {
                        ui.label(
                            RichText::new(tr_fmt!(
                                "Version {} is available (current {}).",
                                info.latest_version,
                                info.current_version
                            ))
                            .strong()
                            .color(p.brand_strong),
                        );
                        if let Some(asset) = &info.asset {
                            ui.label(
                                RichText::new(tr_fmt!("Asset: {}", asset.name))
                                    .small()
                                    .color(p.muted),
                            );
                        }
                        ui.horizontal_wrapped(|ui| {
                            if info.can_self_update {
                                if ui
                                    .add_enabled(
                                        !app.settings.update_installing,
                                        primary_button(p, tr("Install update")),
                                    )
                                    .on_hover_text(tr(
                                        "Download the new AppImage, verify its SHA-256 and replace this file",
                                    ))
                                    .clicked()
                                {
                                    app.install_update(info.clone());
                                }
                            } else {
                                ui.label(
                                    RichText::new(tr(
                                        "Automatic replacement is available for the Linux AppImage; download this platform package from the release page.",
                                    ))
                                    .small()
                                    .color(p.muted),
                                );
                            }
                            if ui.add(subtle_button(p, tr("Open release page"))).clicked()
                                && let Err(err) = open::that(&info.release_url)
                            {
                                app.set_status(tr_fmt!("Could not open page: {}", err), true);
                            }
                        });
                        if !info.notes.trim().is_empty() {
                            ui.add_space(6.0);
                            egui::CollapsingHeader::new(tr("Release notes"))
                                .default_open(false)
                                .show(ui, |ui| {
                                    egui::ScrollArea::vertical()
                                        .id_salt("settings_update_notes")
                                        .max_height(180.0)
                                        .show(ui, |ui| {
                                            let notes = info.notes.clone();
                                            super::markdown::render_markdown(app, ui, p, &notes);
                                        });
                                });
                        }
                    }
                    Ok(info) => {
                        ui.label(
                            RichText::new(tr_fmt!(
                                "Jigit is up to date (v{}).",
                                info.current_version
                            ))
                            .small()
                            .color(p.success),
                        );
                    }
                    Err(err) => {
                        status_line(ui, p, &tr_fmt!("Update check failed: {}", err), true);
                    }
                }
            }
            if let Some(result) = app.settings.update_install_result.clone() {
                ui.add_space(8.0);
                match result {
                    Ok(installed) => {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(tr_fmt!(
                                    "Update {} installed. Restart Jigit to use it.",
                                    installed.version
                                ))
                                .small()
                                .color(p.success),
                            );
                            if ui.add(primary_button(p, tr("Restart Jigit"))).clicked() {
                                app.relaunch_after_update(ui.ctx(), &installed.path);
                            }
                        });
                    }
                    Err(err) => {
                        status_line(ui, p, &tr_fmt!("Update installation failed: {}", err), true);
                    }
                }
            }
        });
        ui.add_space(18.0);

        section_title(
            ui,
            p,
            "Refresh, cache and notifications",
            Some("background sync and memory limits"),
        );
        ui.add_space(8.0);
        card(ui, p, |ui| {
            ui.set_min_width(ui.available_width());
            let mut changed = false;
            let mut limits_changed = false;
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr("Auto-refresh interval")).color(p.text));
                let mut secs = app.config.auto_refresh_secs;
                if ui
                    .add(
                        egui::DragValue::new(&mut secs)
                            .range(30..=3600)
                            .suffix(" s"),
                    )
                    .on_hover_text(tr("How often connected accounts refresh in the background"))
                    .changed()
                {
                    app.config.auto_refresh_secs = secs.clamp(30, 3600);
                    changed = true;
                }
                ui.label(
                    RichText::new(tr("minimum 30 seconds"))
                        .small()
                        .color(p.muted),
                );
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr("HTTP cache pages")).color(p.text));
                let mut entries = app.config.cache_max_entries;
                if ui
                    .add(egui::DragValue::new(&mut entries).range(0..=4096))
                    .on_hover_text(tr("Maximum cached API responses; 0 disables the cache"))
                    .changed()
                {
                    app.config.cache_max_entries = entries.min(4096);
                    changed = true;
                    limits_changed = true;
                }
                ui.label(RichText::new(tr("·")).small().color(p.muted));
                ui.label(RichText::new(tr("Cache size (MiB)")).color(p.text));
                let mut megabytes = app.config.cache_max_mb;
                if ui
                    .add(egui::DragValue::new(&mut megabytes).range(0..=128))
                    .on_hover_text(tr("Maximum memory used by cached API response bodies"))
                    .changed()
                {
                    app.config.cache_max_mb = megabytes.min(128);
                    changed = true;
                    limits_changed = true;
                }
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr("Image cache entries")).color(p.text));
                let mut image_entries = app.config.image_cache_entries;
                if ui
                    .add(egui::DragValue::new(&mut image_entries).range(8..=256))
                    .on_hover_text(tr(
                        "Decoded avatar and Markdown image textures kept in memory",
                    ))
                    .changed()
                {
                    app.config.image_cache_entries = image_entries.clamp(8, 256);
                    changed = true;
                    limits_changed = true;
                }
                ui.label(RichText::new(tr("·")).small().color(p.muted));
                ui.label(RichText::new(tr("Image cache size (MiB)")).color(p.text));
                let mut image_mb = app.config.image_cache_mb;
                if ui
                    .add(egui::DragValue::new(&mut image_mb).range(1..=64))
                    .on_hover_text(tr("Maximum texture memory for cached images"))
                    .changed()
                {
                    app.config.image_cache_mb = image_mb.clamp(1, 64);
                    changed = true;
                    limits_changed = true;
                }
                ui.label(
                    RichText::new(tr("visible images are never evicted mid-frame"))
                        .small()
                        .color(p.muted),
                );
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let label = ui.label(RichText::new(tr("Proxy URL")).color(p.text));
                let mut proxy = app.config.proxy.clone();
                if ui
                .add(
                    egui::TextEdit::singleline(&mut proxy)
                        .hint_text(tr("http://127.0.0.1:7890"))
                        .desired_width(300.0),
                )
                .labelled_by(label.id)
                .on_hover_text(
                    "Optional HTTP(S) proxy applied to all forge requests; applies after restart",
                )
                .changed()
            {
                app.config.proxy = proxy.trim().to_owned();
                changed = true;
            }
                ui.label(
                    RichText::new(tr("applies after restart"))
                        .small()
                        .color(p.muted),
                );
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
            ui.label(RichText::new(tr("Interface scale")).color(p.text));
            let mut zoom = app.config.ui_zoom;
            if ui
                .add(
                    egui::Slider::new(&mut zoom, 0.8..=1.4)
                        .step_by(0.05)
                        .custom_formatter(|value, _| tr_fmt!("{:.0}%", value * 100.0)),
                )
                .on_hover_text(tr(
                    "Zoom the whole interface; native pixel density is preserved",
                ))
                .changed()
            {
                app.config.ui_zoom = zoom.clamp(0.8, 1.4);
                changed = true;
            }
            ui.label(RichText::new(tr("Wheel scroll speed")).color(p.text));
            let mut speed = app.config.scroll_speed;
            if ui
                .add(egui::Slider::new(&mut speed, 30.0..=200.0).step_by(2.0))
                .on_hover_text(tr(
                    "Points scrolled per mouse wheel notch; touchpad scrolling scales proportionally",
                ))
                .changed()
            {
                app.config.scroll_speed = speed.clamp(30.0, 200.0);
                changed = true;
            }
        });
            ui.add_space(4.0);
            let mut scroll_acceleration = app.config.scroll_acceleration;
            if ui
            .checkbox(
                &mut scroll_acceleration,
                RichText::new(tr("Accelerated scrolling")).color(p.text),
            )
            .on_hover_text(tr(
                "Speed up during fast repeated wheel notches and touchpad flicks, like macOS/Firefox",
            ))
            .changed()
        {
            app.config.scroll_acceleration = scroll_acceleration;
            changed = true;
        }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr("Parallel downloads")).color(p.text));
                let mut parallel = app.config.max_parallel_downloads;
                if ui
                    .add(egui::DragValue::new(&mut parallel).range(1..=8))
                    .on_hover_text(tr("How many release assets download at the same time"))
                    .changed()
                {
                    app.config.max_parallel_downloads = parallel.clamp(1, 8);
                    changed = true;
                    app.pump_download_queue();
                }
                ui.label(RichText::new(tr("·")).small().color(p.muted));
                ui.label(
                    RichText::new(tr("Download speed limit (KiB/s, 0 = unlimited)")).color(p.text),
                );
                let mut speed_limit = app.config.download_speed_limit_kb;
                if ui
                    .add(
                        egui::DragValue::new(&mut speed_limit)
                            .range(0..=102400)
                            .suffix(" KiB/s"),
                    )
                    .on_hover_text(tr("Per-download speed cap; 0 means unlimited"))
                    .changed()
                {
                    app.config.download_speed_limit_kb = speed_limit.min(102400);
                    changed = true;
                }
            });
            if app.tray.is_active() {
                let mut close_to_tray = app.config.close_to_tray;
                if ui
                    .checkbox(
                        &mut close_to_tray,
                        RichText::new(tr("Close window to tray")).color(p.text),
                    )
                    .on_hover_text(tr(
                        "Keep Jigit running in the system tray when the window is closed",
                    ))
                    .changed()
                {
                    app.config.close_to_tray = close_to_tray;
                    changed = true;
                }
                ui.add_space(4.0);
            }
            let mut side_by_side = app.config.ui.side_by_side_diff;
            if ui
                .checkbox(
                    &mut side_by_side,
                    RichText::new(tr("Side-by-side diffs")).color(p.text),
                )
                .on_hover_text(tr("Show commit and pull request diffs in two columns"))
                .changed()
            {
                app.config.ui.side_by_side_diff = side_by_side;
                changed = true;
            }
            ui.add_space(4.0);
            let mut follow_system = app.config.follow_system_theme;
            if ui
                .checkbox(
                    &mut follow_system,
                    RichText::new(tr("Follow system light/dark theme")).color(p.text),
                )
                .on_hover_text(tr(
                    "Use the operating system appearance instead of the selected theme",
                ))
                .changed()
            {
                app.config.follow_system_theme = follow_system;
                changed = true;
            }
            ui.add_space(4.0);
            let mut desktop = app.config.desktop_notifications;
            if ui
                .checkbox(
                    &mut desktop,
                    RichText::new(tr("Desktop notifications for new unread items")).color(p.text),
                )
                .on_hover_text(tr(
                    "Uses notify-send when a background refresh finds new notifications",
                ))
                .changed()
            {
                app.config.desktop_notifications = desktop;
                changed = true;
            }
            if limits_changed {
                app.apply_cache_limits();
            }
            if changed {
                app.save_config();
            }
            ui.label(
            RichText::new(
                "Workspace snapshots are cached on disk so repositories and notifications appear instantly on the next launch, then refresh in the background.",
            )
            .small()
            .color(p.muted),
        );
        });
        ui.add_space(18.0);

        section_title(ui, p, tr("Language"), Some("interface language"));
        ui.add_space(8.0);
        card(ui, p, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr("Interface language")).color(p.text));
                for language in Language::ALL {
                    let selected = app.config.language == language;
                    if ui
                        .add(
                            subtle_button(
                                p,
                                RichText::new(language.label()).color(if selected {
                                    p.on_brand
                                } else {
                                    p.text
                                }),
                            )
                            .fill(if selected {
                                p.brand
                            } else {
                                p.panel
                            }),
                        )
                        .clicked()
                        && !selected
                    {
                        app.config.language = language;
                        i18n::set_language(language);
                        app.highlight_cache.clear();
                        app.save_config();
                    }
                }
            });
        });
        ui.add_space(18.0);

        section_title(
            ui,
            p,
            "Navigation",
            Some("optional keyboard-driven scrolling"),
        );
        ui.add_space(8.0);
        card(ui, p, |ui| {
            ui.set_min_width(ui.available_width());
            let mut vim_mode = app.config.vim_mode;
            if ui
                .checkbox(
                    &mut vim_mode,
                    RichText::new(tr("Enable Vim mode")).color(p.text),
                )
                .on_hover_text(tr("Vim-style scrolling keys when no text field is focused"))
                .changed()
            {
                app.config.vim_mode = vim_mode;
                app.save_config();
            }
            ui.label(
            RichText::new(
                "j / k — scroll down / up, h / l — scroll left / right, gg — top, G — bottom, Ctrl+D / Ctrl+U — half page, Ctrl+B — page, / or Ctrl+F — search.",
            )
            .small()
            .color(p.muted),
        );
        });
        ui.add_space(18.0);
    }

    if app.settings.tab == SettingsTab::Shortcuts {
        if let Some(action) = app.settings.capturing
            && let Some(chord) = shortcuts::capture_chord(ui.ctx())
        {
            let binding = chord.format();
            if let Some(other) = app.config.keybindings.conflict(action, &binding) {
                app.settings.error = Some(tr_fmt!(
                    "{} is already assigned to {}.",
                    binding,
                    tr(other.label())
                ));
            } else {
                app.config.keybindings.set(action, binding.clone());
                app.settings.capturing = None;
                app.settings.error = None;
                app.save_config();
                app.set_status(tr_fmt!("{} is now {}.", tr(action.label()), binding), false);
            }
        }

        section_title(
            ui,
            p,
            "Keyboard shortcuts",
            Some("click Change, then press the new combination"),
        );
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui
                .add(subtle_button(p, tr("Reset all to defaults")))
                .clicked()
            {
                app.config.keybindings.reset_all();
                app.settings.capturing = None;
                app.settings.error = None;
                app.save_config();
                app.set_status(tr("Keyboard shortcuts reset to defaults."), false);
            }
            ui.label(
                RichText::new(tr("Esc can be bound too; use Cancel to stop recording."))
                    .small()
                    .color(p.muted),
            );
        });
        if let Some(action) = app.settings.capturing {
            ui.add_space(8.0);
            let mut cancel = false;
            card(ui, p, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(tr_fmt!(
                            "Press a key combination for \"{}\"…",
                            tr(action.label())
                        ))
                        .strong()
                        .color(p.brand_strong),
                    );
                    if ui.add(subtle_button(p, tr("Cancel"))).clicked() {
                        cancel = true;
                    }
                });
            });
            if cancel {
                app.settings.capturing = None;
                app.settings.error = None;
            }
        }
        if let Some(error) = app.settings.error.clone() {
            ui.add_space(6.0);
            status_line(ui, p, &error, true);
        }
        ui.add_space(8.0);
        card(ui, p, |ui| {
            ui.set_min_width(ui.available_width());
            egui::Grid::new("shortcut_grid")
                .num_columns(3)
                .spacing([16.0, 10.0])
                .show(ui, |ui| {
                    for action in ShortcutAction::ALL {
                        let capturing = app.settings.capturing == Some(action);
                        ui.label(RichText::new(tr(action.label())).small().color(p.text));
                        ui.allocate_ui_with_layout(
                            egui::vec2(170.0, 22.0),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.set_min_width(170.0);
                                if capturing {
                                    ui.label(
                                        RichText::new(tr("Press keys…"))
                                            .monospace()
                                            .small()
                                            .color(p.brand_strong),
                                    );
                                } else {
                                    ui.label(
                                        RichText::new(app.config.keybindings.binding(action))
                                            .monospace()
                                            .small()
                                            .color(p.brand_strong),
                                    );
                                }
                            },
                        );
                        ui.horizontal(|ui| {
                            if capturing {
                                if ui.add(subtle_button(p, tr("Cancel"))).clicked() {
                                    app.settings.capturing = None;
                                    app.settings.error = None;
                                }
                            } else if ui.add(subtle_button(p, tr("Change"))).clicked() {
                                app.settings.capturing = Some(action);
                                app.settings.error = None;
                            }
                            if !app.config.keybindings.is_default(action)
                                && ui.add(subtle_button(p, tr("Reset"))).clicked()
                            {
                                app.config.keybindings.reset_action(action);
                                app.settings.capturing = None;
                                app.settings.error = None;
                                app.save_config();
                            }
                        });
                        ui.end_row();
                    }
                });
        });
    }
}

fn accent_chip(
    ui: &mut egui::Ui,
    p: &Palette,
    mode: ThemeMode,
    accent: Accent,
    selected: bool,
) -> bool {
    let frame = egui::Frame::default()
        .fill(if selected { p.brand_soft } else { p.panel })
        .stroke(Stroke::new(
            if selected { 1.5 } else { 1.0 },
            if selected { p.brand } else { p.border },
        ))
        .corner_radius(18.0)
        .inner_margin(egui::Margin::symmetric(10, 6));
    let response = frame
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                ui.painter()
                    .circle_filled(rect.center(), 7.0, accent.swatch(mode));
                ui.painter()
                    .circle_stroke(rect.center(), 7.0, Stroke::new(1.0, p.border));
                ui.label(
                    RichText::new(tr(accent.label()))
                        .small()
                        .color(if selected { p.brand_strong } else { p.text }),
                );
            });
        })
        .response
        .interact(Sense::click());
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response.clicked()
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
                            badge(ui, p, tr("Active"), bg, p.brand_strong);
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
