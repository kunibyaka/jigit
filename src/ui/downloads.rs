//! Downloads tab: active, completed, and failed release asset downloads.

use super::icons;
use super::repository::RepoPageTab;
use super::widgets::{badge, card, clickable_name, section_title};
use super::{DownloadStatus, JigitApp};
use crate::i18n::tr;
use crate::theme::Palette;
use crate::tr_fmt;
use egui::RichText;
use std::path::Path;

fn format_bytes(bytes: u64) -> String {
    if bytes >= 1024 * 1024 * 1024 {
        tr_fmt!("{:.2} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    } else if bytes >= 1024 * 1024 {
        tr_fmt!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        tr_fmt!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        tr_fmt!("{} B", bytes)
    }
}

pub fn show(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette) {
    ui.label(RichText::new(tr("Downloads")).heading().color(p.text));
    ui.label(
        RichText::new(tr(
            "Release assets and source archives downloaded by Jigit.",
        ))
        .color(p.muted),
    );
    ui.add_space(12.0);

    if app.downloads.is_empty() {
        card(ui, p, |ui| {
            ui.label(
                RichText::new(
                    "No downloads yet. Open a release and click an asset or source archive to download it.",
                )
                .color(p.muted),
            );
        });
        return;
    }

    let has_finished = app.downloads.iter().any(|entry| {
        !matches!(
            entry.status,
            DownloadStatus::Downloading { .. }
                | DownloadStatus::Paused { .. }
                | DownloadStatus::Queued { .. }
        )
    });
    let active = app
        .downloads
        .iter()
        .filter(|entry| matches!(entry.status, DownloadStatus::Downloading { .. }))
        .count();
    let paused = app
        .downloads
        .iter()
        .filter(|entry| matches!(entry.status, DownloadStatus::Paused { .. }))
        .count();
    let queued = app
        .downloads
        .iter()
        .filter(|entry| matches!(entry.status, DownloadStatus::Queued { .. }))
        .count();
    ui.horizontal(|ui| {
        let mut summary = tr_fmt!("{} total · {} active", app.downloads.len(), active);
        if paused > 0 {
            summary.push_str(&tr_fmt!(" · {} paused", paused));
        }
        if queued > 0 {
            summary.push_str(&tr_fmt!(" · {} queued", queued));
        }
        ui.label(RichText::new(summary).small().color(p.muted));
        if has_finished
            && icons::icon_button_colored(ui, p, icons::Icon::Trash, tr("Clear finished"), p.danger)
                .clicked()
        {
            app.clear_finished_downloads();
        }
    });
    ui.add_space(8.0);

    section_title(ui, p, tr("History"), None);
    ui.add_space(6.0);
    let entry_count = app.downloads.len();
    for index in 0..entry_count {
        let Some(entry) = app.downloads.get(index).cloned() else {
            continue;
        };
        card(ui, p, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(&entry.filename)
                        .monospace()
                        .strong()
                        .color(p.text),
                );
                ui.with_layout(
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| match &entry.status {
                        DownloadStatus::Downloading { .. } => {
                            ui.spinner();
                            ui.label(
                                RichText::new(tr("Downloading"))
                                    .small()
                                    .color(p.brand_strong),
                            );
                        }
                        DownloadStatus::Paused { .. } => {
                            badge(ui, p, tr("paused"), p.gold_soft, p.warning);
                        }
                        DownloadStatus::Queued { .. } => {
                            badge(ui, p, tr("queued"), p.canvas, p.muted);
                        }
                        DownloadStatus::Done { .. } => {
                            if entry.digest.is_some() {
                                badge(ui, p, tr("sha256 verified"), p.success_soft, p.success);
                            } else {
                                badge(ui, p, tr("saved"), p.success_soft, p.success);
                            }
                        }
                        DownloadStatus::Failed { .. } => {
                            badge(ui, p, tr("failed"), p.danger_soft, p.danger);
                        }
                        DownloadStatus::Cancelled => {
                            badge(ui, p, tr("cancelled"), p.canvas, p.muted);
                        }
                    },
                );
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(tr("from")).small().color(p.muted));
                if clickable_name(ui, p, &entry.repo_full_name, true)
                    .on_hover_text(tr("Open repository"))
                    .clicked()
                {
                    app.open_repository(&entry.account_id, &entry.repo_full_name);
                }
                ui.label(RichText::new(tr("·")).small().color(p.muted));
                if clickable_name(ui, p, &tr_fmt!("release {}", entry.release_tag), false)
                    .on_hover_text(tr("Open Releases tab"))
                    .clicked()
                {
                    app.open_repository(&entry.account_id, &entry.repo_full_name);
                    app.repository_view.page_tab = RepoPageTab::Releases;
                }
            });
            ui.add_space(4.0);
            match &entry.status {
                DownloadStatus::Downloading { downloaded, total } => {
                    let speed = if entry.speed_bps > 0.0 {
                        tr_fmt!("{}/s", format_bytes(entry.speed_bps as u64))
                    } else {
                        "calculating speed...".to_owned()
                    };
                    if let Some(total) = total.filter(|total| *total > 0) {
                        let fraction = (*downloaded as f32 / total as f32).clamp(0.0, 1.0);
                        ui.add(
                            egui::ProgressBar::new(fraction)
                                .desired_width(ui.available_width())
                                .text(tr_fmt!(
                                    "{} / {} · {speed}",
                                    format_bytes(*downloaded),
                                    format_bytes(total)
                                )),
                        );
                    } else {
                        ui.label(
                            RichText::new(tr_fmt!(
                                "{} downloaded · {speed}",
                                format_bytes(*downloaded)
                            ))
                            .small()
                            .color(p.muted),
                        );
                    }
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if entry.pause_requested {
                            ui.spinner();
                            ui.label(
                                RichText::new(tr("Pausing after the current chunk..."))
                                    .small()
                                    .color(p.muted),
                            );
                        } else if icons::icon_button(
                            ui,
                            p,
                            icons::Icon::Stop,
                            tr("Pause and keep the partial file for resuming"),
                        )
                        .clicked()
                        {
                            app.pause_download(entry.id);
                        }
                        if icons::icon_button_colored(
                            ui,
                            p,
                            icons::Icon::Close,
                            tr("Stop and delete the partial file"),
                            p.danger,
                        )
                        .clicked()
                        {
                            app.cancel_download(entry.id);
                        }
                    });
                }
                DownloadStatus::Queued { .. } => {
                    ui.label(
                        RichText::new(tr("Waiting for a free download slot..."))
                            .small()
                            .color(p.muted),
                    );
                    ui.add_space(4.0);
                    if icons::icon_button_colored(
                        ui,
                        p,
                        icons::Icon::Close,
                        tr("Remove this queued download"),
                        p.danger,
                    )
                    .clicked()
                    {
                        app.cancel_download(entry.id);
                    }
                }
                DownloadStatus::Paused { downloaded, total } => {
                    let speed = "paused";
                    if let Some(total) = total.filter(|total| *total > 0) {
                        let fraction = (*downloaded as f32 / total as f32).clamp(0.0, 1.0);
                        ui.add(
                            egui::ProgressBar::new(fraction)
                                .desired_width(ui.available_width())
                                .text(tr_fmt!(
                                    "{} / {} · {speed}",
                                    format_bytes(*downloaded),
                                    format_bytes(total)
                                )),
                        );
                    } else {
                        ui.label(
                            RichText::new(tr_fmt!(
                                "{} downloaded · {speed}",
                                format_bytes(*downloaded)
                            ))
                            .small()
                            .color(p.muted),
                        );
                    }
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if icons::icon_button(
                            ui,
                            p,
                            icons::Icon::Play,
                            tr("Continue downloading from where it stopped"),
                        )
                        .clicked()
                        {
                            app.resume_download(entry.id);
                        }
                        if icons::icon_button_colored(
                            ui,
                            p,
                            icons::Icon::Close,
                            tr("Delete the partial file"),
                            p.danger,
                        )
                        .clicked()
                        {
                            app.cancel_download(entry.id);
                        }
                    });
                }
                DownloadStatus::Done { path, bytes } => {
                    ui.label(
                        RichText::new(tr_fmt!("{} · {path}", format_bytes(*bytes)))
                            .small()
                            .color(p.muted),
                    );
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if icons::icon_button(ui, p, icons::Icon::External, tr("Open file"))
                            .clicked()
                        {
                            let _ = open::that(path);
                        }
                        if let Some(parent) = Path::new(path).parent()
                            && icons::icon_button(ui, p, icons::Icon::Folder, tr("Show folder"))
                                .clicked()
                        {
                            let _ = open::that(parent);
                        }
                    });
                }
                DownloadStatus::Cancelled => {
                    ui.label(
                        RichText::new(tr("Download cancelled; partial file removed."))
                            .small()
                            .color(p.muted),
                    );
                    ui.add_space(4.0);
                    if icons::icon_button(ui, p, icons::Icon::Refresh, tr("Retry")).clicked() {
                        app.retry_download(entry.id);
                    }
                }
                DownloadStatus::Failed { error } => {
                    ui.label(
                        RichText::new(tr_fmt!("Download failed: {}", error))
                            .small()
                            .color(p.danger),
                    );
                    ui.add_space(4.0);
                    if icons::icon_button(ui, p, icons::Icon::Refresh, tr("Retry")).clicked() {
                        app.retry_download(entry.id);
                    }
                }
            }
        });
        ui.add_space(8.0);
    }
}
