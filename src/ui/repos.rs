//! Unified repository browser.

use super::JigitApp;
use super::widgets::{badge, card, forge_dot, link_button};
use crate::model::ForgeKind;
use crate::theme::{Palette, subtle_button};
use egui::RichText;

pub fn show(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette) {
    ui.label(RichText::new("Repositories").heading().color(p.text));
    ui.label(RichText::new("Every connected forge, one list.").color(p.muted));
    ui.add_space(10.0);

    // Forge filter chips.
    ui.horizontal(|ui| {
        let all = app.repo_filter.is_none();
        if ui
            .add(
                subtle_button(
                    p,
                    RichText::new("All forges").color(if all { p.on_brand } else { p.text }),
                )
                .fill(if all { p.brand } else { p.panel }),
            )
            .clicked()
            && !all
        {
            app.repo_filter = None;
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
            let selected = app.repo_filter.as_ref() == Some(&kind);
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
                app.repo_filter = Some(kind);
                app.persist_ui_prefs();
            }
        }
    });
    ui.add_space(10.0);

    let query = app.search.trim().to_ascii_lowercase();
    let mut repos = app.combined_repos();
    if let Some(kind) = &app.repo_filter {
        repos.retain(|r| &r.forge == kind);
    }
    if !query.is_empty() {
        repos.retain(|r| {
            r.full_name.to_ascii_lowercase().contains(&query)
                || r.description
                    .as_deref()
                    .unwrap_or_default()
                    .to_ascii_lowercase()
                    .contains(&query)
                || r.language
                    .as_deref()
                    .unwrap_or_default()
                    .to_ascii_lowercase()
                    .contains(&query)
        });
    }
    repos.sort_by_key(|a| std::cmp::Reverse(a.updated_at));

    if repos.is_empty() {
        card(ui, p, |ui| {
            ui.label(RichText::new("No repositories match the current filters.").color(p.muted));
        });
        return;
    }

    card(ui, p, |ui| {
        for (idx, repo) in repos.iter().enumerate() {
            if idx > 0 {
                ui.separator();
            }
            ui.horizontal(|ui| {
                forge_dot(ui, p, &repo.forge);
                ui.label(RichText::new(&repo.full_name).strong().color(p.text));
                if repo.private {
                    badge(ui, p, "private", p.canvas, p.muted);
                }
                if repo.fork {
                    badge(ui, p, "fork", p.canvas, p.muted);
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
                ui.label(
                    RichText::new(format!("{} forks", repo.forks))
                        .small()
                        .color(p.muted),
                );
                ui.label(
                    RichText::new(format!("{} issues", repo.open_issues))
                        .small()
                        .color(p.muted),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    link_button(ui, p, "Open", &repo.html_url);
                    if ui
                        .button(RichText::new("Issues & PRs").small().color(p.brand_strong))
                        .clicked()
                    {
                        app.open_repository(&repo.account_id, &repo.full_name);
                    }
                });
            });
        }
    });
}
