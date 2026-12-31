//! Last updates: tracked repositories sorted by their latest forge update.

use super::JigitApp;
use super::icons;
use super::widgets::{badge, card, clickable_name, clickable_name_sized, forge_dot};
use crate::i18n::tr;
use crate::model::{ForgeKind, RepoCommit, RepoUpstream};
use crate::theme::{Palette, subtle_button};
use crate::tr_fmt;
use chrono::{DateTime, Utc};
use egui::RichText;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UpdateSort {
    #[default]
    Updated,
    Name,
    Stars,
    Forks,
}

impl UpdateSort {
    fn label(self) -> &'static str {
        match self {
            Self::Updated => tr("Recently updated"),
            Self::Name => tr("Name (A-Z)"),
            Self::Stars => tr("Most stars"),
            Self::Forks => tr("Most forks"),
        }
    }
}

struct UpdateRow {
    account_id: String,
    repo: String,
    label: String,
    host: String,
    forge: ForgeKind,
    private: bool,
    upstream: Option<RepoUpstream>,
    updated_at: Option<DateTime<Utc>>,
    loading: bool,
    error: Option<String>,
    latest_commit: Option<RepoCommit>,
    latest_commit_loading: bool,
    latest_commit_error: Option<String>,
    stars: u64,
    forks: u64,
    open_issues: u64,
    language: Option<String>,
    html_url: Option<String>,
    synced: bool,
}

pub fn show(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette) {
    ui.label(
        RichText::new(
            "Repositories you track with Track, sorted by their latest update on the forge.",
        )
        .color(p.muted),
    );
    ui.add_space(10.0);

    let tracked = app.tracked_repos_visible();
    if tracked.is_empty() {
        card(ui, p, |ui| {
            let all_tracked = !app.config.ui.tracked_repos.is_empty();
            let message = if all_tracked {
                "No tracked repositories for the selected account. Switch to All accounts or track repositories from this account."
            } else {
                "Nothing tracked yet. Open Repositories and press Track on repositories you want to follow."
            };
            ui.label(RichText::new(message).color(p.muted));
            ui.add_space(8.0);
            if ui.add(subtle_button(p, tr("Go to Repositories"))).clicked() {
                app.set_view(super::View::Repositories);
            }
        });
        return;
    }

    app.ensure_tracked_repo_details();
    app.ensure_tracked_latest_commits();
    let accounts = app.all_accounts();
    let mut rows: Vec<UpdateRow> = tracked
        .iter()
        .map(|tracked| {
            let account = accounts
                .iter()
                .find(|account| account.id == tracked.account_id);
            let cache_key = super::tracked_repo_key(&tracked.account_id, &tracked.full_name);
            let repo = app
                .find_repo(&tracked.account_id, &tracked.full_name)
                .or_else(|| app.tracked_repo_cache.get(&cache_key).cloned());
            let loading = repo.is_none() && app.tracked_repo_loading.contains(&cache_key);
            let error = if repo.is_none() {
                app.tracked_repo_errors.get(&cache_key).cloned()
            } else {
                None
            };
            let latest_commit = app
                .latest_commits
                .get(&cache_key)
                .and_then(|commit| commit.clone());
            let latest_commit_loading =
                repo.is_some() && app.latest_commit_loading.contains(&cache_key);
            let latest_commit_error = if repo.is_some() {
                app.latest_commit_errors.get(&cache_key).cloned()
            } else {
                None
            };
            UpdateRow {
                account_id: tracked.account_id.clone(),
                repo: tracked.full_name.clone(),
                label: account
                    .map(|account| account.label())
                    .unwrap_or_else(|| tracked.account_id.clone()),
                host: account
                    .map(|account| account.host.clone())
                    .unwrap_or_default(),
                forge: account
                    .map(|account| account.forge.clone())
                    .unwrap_or_else(|| ForgeKind::GITHUB.into()),
                private: repo.as_ref().is_some_and(|repo| repo.private),
                upstream: repo.as_ref().and_then(|repo| repo.upstream.clone()),
                updated_at: repo.as_ref().and_then(|repo| repo.updated_at),
                loading,
                error,
                latest_commit,
                latest_commit_loading,
                latest_commit_error,
                stars: repo.as_ref().map(|repo| repo.stars).unwrap_or(0),
                forks: repo.as_ref().map(|repo| repo.forks).unwrap_or(0),
                open_issues: repo.as_ref().map(|repo| repo.open_issues).unwrap_or(0),
                language: repo.as_ref().and_then(|repo| repo.language.clone()),
                html_url: repo.as_ref().map(|repo| repo.html_url.clone()),
                synced: repo.is_some(),
            }
        })
        .collect();

    let has_errors = rows
        .iter()
        .any(|row| row.error.is_some() || row.latest_commit_error.is_some());
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(tr_fmt!("{} tracked repositories", rows.len()))
                .small()
                .color(p.muted),
        );
        if has_errors && ui.add(subtle_button(p, tr("Retry failed"))).clicked() {
            app.retry_tracked_repo_details();
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let mut selected = app.updates_sort;
            egui::ComboBox::new(
                "updates_sort",
                RichText::new(tr("Sort by")).small().color(p.muted),
            )
            .selected_text(selected.label())
            .show_ui(ui, |ui| {
                for sort in [
                    UpdateSort::Updated,
                    UpdateSort::Name,
                    UpdateSort::Stars,
                    UpdateSort::Forks,
                ] {
                    ui.selectable_value(&mut selected, sort, sort.label());
                }
            });
            app.updates_sort = selected;
        });
    });
    ui.add_space(8.0);

    match app.updates_sort {
        UpdateSort::Updated => rows.sort_by(|a, b| {
            b.updated_at
                .cmp(&a.updated_at)
                .then_with(|| a.repo.cmp(&b.repo))
        }),
        UpdateSort::Name => rows.sort_by(|a, b| {
            a.repo
                .to_ascii_lowercase()
                .cmp(&b.repo.to_ascii_lowercase())
        }),
        UpdateSort::Stars => {
            rows.sort_by(|a, b| b.stars.cmp(&a.stars).then_with(|| a.repo.cmp(&b.repo)))
        }
        UpdateSort::Forks => {
            rows.sort_by(|a, b| b.forks.cmp(&a.forks).then_with(|| a.repo.cmp(&b.repo)))
        }
    }

    card(ui, p, |ui| {
        egui::Grid::new("last_updates_grid")
            .num_columns(5)
            .min_col_width(120.0)
            .spacing([18.0, 10.0])
            .show(ui, |ui| {
                ui.label(
                    RichText::new(tr("Repository"))
                        .small()
                        .strong()
                        .color(p.muted),
                );
                ui.label(RichText::new(tr("Account")).small().strong().color(p.muted));
                ui.label(
                    RichText::new(tr("Last update"))
                        .small()
                        .strong()
                        .color(p.muted),
                );
                ui.label(RichText::new(tr("Stars")).small().strong().color(p.muted));
                ui.label(RichText::new("").small());
                ui.end_row();

                for row in &rows {
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            forge_dot(ui, p, &row.forge);
                            if clickable_name(ui, p, &row.repo, true)
                                .on_hover_text(tr("Open repository"))
                                .clicked()
                            {
                                app.open_repository(&row.account_id, &row.repo);
                            }
                            if row.private {
                                badge(ui, p, tr("private"), p.canvas, p.muted);
                            }
                            if let Some(upstream) = &row.upstream {
                                badge(
                                    ui,
                                    p,
                                    &tr_fmt!("fork of {}", upstream.full_name),
                                    p.canvas,
                                    p.muted,
                                );
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.add_space(16.0);
                            if let Some(commit) = &row.latest_commit {
                                let short: String = commit.sha.chars().take(7).collect();
                                badge(ui, p, &short, p.canvas, p.muted);
                                let tooltip = tr_fmt!(
                                    "{}\n{} · {}{}",
                                    commit.message,
                                    commit.author,
                                    commit
                                        .date
                                        .map(|date| tr_fmt!(
                                            " · {}",
                                            date.format("%Y-%m-%d %H:%M UTC")
                                        ))
                                        .unwrap_or_default(),
                                    if commit.html_url.is_some() {
                                        "\nClick to view commit diff"
                                    } else {
                                        ""
                                    }
                                );
                                if clickable_name_sized(
                                    ui,
                                    p,
                                    &commit.message,
                                    p.muted,
                                    false,
                                    230.0,
                                )
                                .on_hover_text(tooltip)
                                .clicked()
                                {
                                    app.open_repository(&row.account_id, &row.repo);
                                    app.repository_view.commit_detail =
                                        Some(super::repository::CommitDetailState {
                                            sha: commit.sha.clone(),
                                            loading: false,
                                            detail: None,
                                            error: None,
                                        });
                                }
                                if let Some(date) = commit.date {
                                    ui.label(
                                        RichText::new(super::relative_time(date))
                                            .small()
                                            .color(p.muted),
                                    );
                                }
                            } else if row.latest_commit_loading {
                                ui.spinner();
                                ui.label(
                                    RichText::new(tr("Loading latest commit..."))
                                        .small()
                                        .color(p.muted),
                                );
                            } else if let Some(error) = &row.latest_commit_error {
                                ui.label(
                                    RichText::new(tr("Latest commit unavailable"))
                                        .small()
                                        .color(p.danger),
                                )
                                .on_hover_text(error);
                            } else {
                                ui.label(
                                    RichText::new(tr("Latest commit unavailable"))
                                        .small()
                                        .color(p.muted),
                                );
                            }
                        });
                    });
                    ui.vertical(|ui| {
                        ui.label(RichText::new(&row.label).small().color(p.text));
                        ui.label(RichText::new(&row.host).small().color(p.muted));
                    });
                    ui.vertical(|ui| {
                        if let Some(updated) = row.updated_at {
                            ui.label(
                                RichText::new(super::relative_time(updated))
                                    .small()
                                    .color(p.text),
                            );
                            ui.label(
                                RichText::new(updated.format("%Y-%m-%d").to_string())
                                    .small()
                                    .color(p.muted),
                            )
                            .on_hover_text(updated.format("%Y-%m-%d %H:%M UTC").to_string());
                        } else if row.loading {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(
                                    RichText::new(tr("Loading metadata..."))
                                        .small()
                                        .color(p.muted),
                                );
                            });
                        } else if let Some(error) = &row.error {
                            ui.label(
                                RichText::new(tr("Could not load metadata"))
                                    .small()
                                    .color(p.danger),
                            )
                            .on_hover_text(error);
                        } else if row.synced {
                            ui.label(RichText::new(tr("No timestamp")).small().color(p.muted));
                        } else {
                            ui.label(
                                RichText::new(tr("Metadata unavailable"))
                                    .small()
                                    .color(p.muted),
                            );
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(tr_fmt!("{} stars", row.stars))
                                .small()
                                .color(p.muted),
                        );
                        ui.label(
                            RichText::new(tr_fmt!("· {} forks", row.forks))
                                .small()
                                .color(p.muted),
                        );
                        ui.label(
                            RichText::new(tr_fmt!("· {} issues", row.open_issues))
                                .small()
                                .color(p.muted),
                        );
                        if let Some(language) = &row.language {
                            ui.label(
                                RichText::new(tr_fmt!("· {}", language))
                                    .small()
                                    .color(p.muted),
                            );
                        }
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if let Some(url) = &row.html_url
                            && icons::icon_button(ui, p, icons::Icon::External, tr("Open"))
                                .clicked()
                        {
                            let _ = open::that(url);
                        }
                    });
                    ui.end_row();
                }
            });
    });
}
