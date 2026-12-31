//! Cross-repository Issues and Pull requests views over tracked repositories.

use super::JigitApp;
use super::repository::RepositoryTab;
use super::widgets::{badge, card, clickable_name, link_button, state_badge, status_line};
use crate::demo;
use crate::i18n::tr;
use crate::model::ItemState;
use crate::theme::{Palette, primary_button, subtle_button};
use crate::tr_fmt;
use crate::worker::{Command, repo_items_key};
use chrono::{DateTime, Utc};
use egui::RichText;

struct Row {
    account_id: String,
    repo: String,
    item_id: String,
    number: u64,
    title: String,
    author: String,
    labels: Vec<String>,
    state: ItemState,
    created_at: Option<DateTime<Utc>>,
    comments: u64,
    html_url: String,
}

impl JigitApp {
    pub fn ensure_tracked_items(&mut self) {
        let tracked: Vec<_> = self.tracked_repos_visible().into_iter().collect();
        for tracked_repo in tracked {
            let Some(account) = self
                .all_accounts()
                .into_iter()
                .find(|account| account.id == tracked_repo.account_id)
            else {
                continue;
            };
            let key = repo_items_key(&account.id, &tracked_repo.full_name);
            self.touch_repo_cache(&key);
            if self.is_demo(&account.id) {
                self.repository_view
                    .issues
                    .entry(key.clone())
                    .or_insert_with(|| demo::issues_for(&account, &tracked_repo.full_name));
                self.repository_view
                    .pulls
                    .entry(key)
                    .or_insert_with(|| demo::pulls_for(&account, &tracked_repo.full_name));
                continue;
            }
            let issues_slot = tr_fmt!("{}:issues", key);
            if !self.repository_view.issues.contains_key(&key)
                && !self.repository_view.loading.contains(&issues_slot)
                && !self.repository_view.errors.contains_key(&issues_slot)
            {
                self.repository_view.loading.push(issues_slot);
                self.worker.send(Command::LoadIssues {
                    account: account.clone(),
                    repo: tracked_repo.full_name.clone(),
                });
            }
            let pulls_slot = tr_fmt!("{}:pulls", key);
            if !self.repository_view.pulls.contains_key(&key)
                && !self.repository_view.loading.contains(&pulls_slot)
                && !self.repository_view.errors.contains_key(&pulls_slot)
            {
                self.repository_view.loading.push(pulls_slot);
                self.worker.send(Command::LoadPullRequests {
                    account,
                    repo: tracked_repo.full_name,
                });
            }
        }
    }

    pub fn tracked_repos_visible(&self) -> Vec<crate::storage::TrackedRepo> {
        let accounts = self.visible_accounts();
        self.config
            .ui
            .tracked_repos
            .iter()
            .filter(|tracked| {
                accounts
                    .iter()
                    .any(|account| account.id == tracked.account_id)
            })
            .cloned()
            .collect()
    }

    pub fn retry_tracked_items(&mut self) {
        for tracked in self.tracked_repos_visible() {
            let key = repo_items_key(&tracked.account_id, &tracked.full_name);
            self.repository_view
                .errors
                .remove(&tr_fmt!("{}:issues", key));
            self.repository_view
                .errors
                .remove(&tr_fmt!("{}:pulls", key));
        }
        self.ensure_tracked_items();
    }
}

pub fn show_issues(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette) {
    show_items(app, ui, p, false);
}

pub fn show_pull_requests(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette) {
    show_items(app, ui, p, true);
}

fn tracked_header(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette, title: &str, blurb: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).heading().color(p.text));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .add(primary_button(p, tr("Track repositories")))
                .on_hover_text(
                    "Pick repositories whose issues and pull requests should appear here",
                )
                .clicked()
            {
                app.set_view(super::View::Repositories);
            }
        });
    });
    ui.label(RichText::new(blurb).color(p.muted));
    ui.add_space(10.0);
}

fn selection_key(account_id: &str, repo: &str, number: u64) -> String {
    format!("{account_id}|{repo}#{number}")
}

fn row_selection_key(row: &Row) -> String {
    selection_key(&row.account_id, &row.repo, row.number)
}

fn collect_rows(app: &JigitApp, is_pull: bool) -> (Vec<Row>, Vec<String>, Vec<String>) {
    let tracked = app.tracked_repos_visible();
    let query = app.search.trim().to_ascii_lowercase();
    let mut rows: Vec<Row> = Vec::new();
    let mut loading_slots: Vec<String> = Vec::new();
    let mut errors: Vec<String> = Vec::new();
    for tracked in &tracked {
        let key = repo_items_key(&tracked.account_id, &tracked.full_name);
        let slot = tr_fmt!("{key}:{}", if is_pull { "pulls" } else { "issues" });
        if let Some(error) = app.repository_view.errors.get(&slot) {
            errors.push(tr_fmt!("{}: {error}", tracked.full_name));
        }
        if app
            .repository_view
            .loading
            .iter()
            .any(|entry| entry == &slot)
        {
            loading_slots.push(tracked.full_name.clone());
        }
        if is_pull {
            if let Some(pulls) = app.repository_view.pulls.get(&key) {
                for pull in pulls {
                    if !query.is_empty()
                        && !pull.title.to_ascii_lowercase().contains(&query)
                        && !tracked.full_name.to_ascii_lowercase().contains(&query)
                        && !pull.author.to_ascii_lowercase().contains(&query)
                    {
                        continue;
                    }
                    rows.push(Row {
                        account_id: tracked.account_id.clone(),
                        repo: tracked.full_name.clone(),
                        item_id: pull.id.clone(),
                        number: pull.number,
                        title: pull.title.clone(),
                        author: pull.author.clone(),
                        labels: pull.labels.clone(),
                        state: pull.state,
                        created_at: pull.created_at,
                        comments: 0,
                        html_url: pull.html_url.clone(),
                    });
                }
            }
        } else if let Some(issues) = app.repository_view.issues.get(&key) {
            for issue in issues {
                if !query.is_empty()
                    && !issue.title.to_ascii_lowercase().contains(&query)
                    && !tracked.full_name.to_ascii_lowercase().contains(&query)
                    && !issue.author.to_ascii_lowercase().contains(&query)
                {
                    continue;
                }
                rows.push(Row {
                    account_id: tracked.account_id.clone(),
                    repo: tracked.full_name.clone(),
                    item_id: issue.id.clone(),
                    number: issue.number,
                    title: issue.title.clone(),
                    author: issue.author.clone(),
                    labels: issue.labels.clone(),
                    state: issue.state,
                    created_at: issue.created_at,
                    comments: issue.comments,
                    html_url: issue.html_url.clone(),
                });
            }
        }
    }
    rows.sort_by_key(|row| std::cmp::Reverse(row.created_at));
    (rows, loading_slots, errors)
}

fn list_key(is_pull: bool) -> &'static str {
    if is_pull {
        "cross:pulls"
    } else {
        "cross:issues"
    }
}

/// Keyboard navigation for the cross-repository Issues / Pull requests lists.
pub fn handle_keys(app: &mut JigitApp, ctx: &egui::Context, is_pull: bool) {
    if app.settings.capturing.is_some()
        || app.palette.open
        || app.show_shortcuts
        || ctx.egui_wants_keyboard_input()
    {
        return;
    }
    let (rows, _, _) = collect_rows(app, is_pull);
    if rows.is_empty() {
        return;
    }
    let key = list_key(is_pull).to_owned();
    let selected = app
        .list_selection
        .get(&key)
        .copied()
        .unwrap_or(0)
        .min(rows.len() - 1);
    let down = ctx.input_mut(|input| {
        input.consume_key(egui::Modifiers::NONE, egui::Key::J)
            || input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown)
    });
    let up = ctx.input_mut(|input| {
        input.consume_key(egui::Modifiers::NONE, egui::Key::K)
            || input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp)
    });
    let enter = ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
    let mut next = selected;
    if down {
        next = (selected + 1).min(rows.len() - 1);
    }
    if up {
        next = selected.saturating_sub(1);
    }
    app.list_selection.insert(key, next);
    if enter && let Some(row) = rows.get(next) {
        app.open_repository_at(
            &row.account_id,
            &row.repo,
            if is_pull {
                RepositoryTab::PullRequests
            } else {
                RepositoryTab::Issues
            },
            Some(row.item_id.clone()),
        );
    }
}

fn row_can_manage(app: &JigitApp, row: &Row) -> bool {
    let permissions = app.repo_permissions(&row.account_id, &row.repo);
    if permissions.triage {
        return true;
    }
    app.all_accounts()
        .into_iter()
        .find(|account| account.id == row.account_id)
        .is_some_and(|account| account.username.eq_ignore_ascii_case(&row.author))
}

fn show_items(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette, is_pull: bool) {
    if is_pull {
        tracked_header(
            app,
            ui,
            p,
            "Pull requests",
            "Pull requests across the repositories you track.",
        );
    } else {
        tracked_header(
            app,
            ui,
            p,
            "Issues",
            "Issues across the repositories you track.",
        );
    }
    // Saved searches: quick chips that restore a search query.
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(tr("Saved searches"))
                .small()
                .strong()
                .color(p.muted),
        );
        let saved = app.config.ui.saved_searches.clone();
        let mut remove_query: Option<String> = None;
        for query in &saved {
            if ui
                .add(subtle_button(p, query))
                .on_hover_text(tr("Apply this saved search"))
                .clicked()
            {
                app.search = query.clone();
                app.persist_ui_prefs();
            }
            if ui
                .add(subtle_button(p, "×"))
                .on_hover_text(tr("Remove saved search"))
                .clicked()
            {
                remove_query = Some(query.clone());
            }
        }
        if let Some(query) = remove_query {
            app.config
                .ui
                .saved_searches
                .retain(|saved_query| saved_query != &query);
            app.save_config();
        }
        let current = app.search.trim().to_owned();
        if !current.is_empty()
            && !app
                .config
                .ui
                .saved_searches
                .iter()
                .any(|saved_query| saved_query.eq_ignore_ascii_case(&current))
            && ui
                .add(subtle_button(p, tr("Save current search")))
                .on_hover_text(tr("Pin the current search query for quick access"))
                .clicked()
        {
            app.config.ui.saved_searches.push(current);
            app.save_config();
        }
        if saved.is_empty() {
            ui.label(
                RichText::new(tr("Search and press Save current search to pin it here."))
                    .small()
                    .color(p.muted),
            );
        }
    });
    ui.add_space(8.0);
    app.ensure_tracked_items();

    let tracked = app.tracked_repos_visible();
    if tracked.is_empty() {
        let all_tracked = !app.config.ui.tracked_repos.is_empty();
        card(ui, p, |ui| {
            let message = if all_tracked {
                "No tracked repositories for the selected account. Switch to All accounts or track repositories from this account."
            } else {
                "No tracked repositories yet. Open Repositories and press Track on the repositories whose issues and pull requests you want to follow."
            };
            ui.label(RichText::new(message).color(p.muted));
            ui.add_space(8.0);
            if ui.add(subtle_button(p, tr("Go to Repositories"))).clicked() {
                app.set_view(super::View::Repositories);
            }
        });
        return;
    }

    let (mut rows, loading_slots, errors) = collect_rows(app, is_pull);
    rows.sort_by_key(|row| std::cmp::Reverse(row.created_at));

    let query = app.search.trim().to_ascii_lowercase();
    if !errors.is_empty() {
        for error in &errors {
            status_line(ui, p, &tr_fmt!("Could not load items: {}", error), true);
            ui.add_space(6.0);
        }
        if ui.add(subtle_button(p, tr("Retry"))).clicked() {
            app.retry_tracked_items();
        }
        ui.add_space(8.0);
    }
    if !loading_slots.is_empty() {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(
                RichText::new(tr_fmt!("Loading items for {}...", loading_slots.join(", ")))
                    .small()
                    .color(p.muted),
            );
        });
        ui.add_space(6.0);
    }

    if rows.is_empty() {
        card(ui, p, |ui| {
            let message = if !loading_slots.is_empty() || !errors.is_empty() {
                "Waiting for tracked repositories to load..."
            } else if !query.is_empty() {
                "No tracked issues or pull requests match the search."
            } else {
                "Nothing here yet."
            };
            ui.label(RichText::new(message).color(p.muted));
        });
        return;
    }

    let selected_rows: Vec<Row> = rows
        .iter()
        .filter(|row| app.item_selection.contains(&row_selection_key(row)))
        .map(|row| Row {
            account_id: row.account_id.clone(),
            repo: row.repo.clone(),
            item_id: row.item_id.clone(),
            number: row.number,
            title: row.title.clone(),
            author: row.author.clone(),
            labels: row.labels.clone(),
            state: row.state,
            created_at: row.created_at,
            comments: row.comments,
            html_url: row.html_url.clone(),
        })
        .collect();
    if !selected_rows.is_empty() {
        card(ui, p, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(tr_fmt!("{} selected", selected_rows.len()))
                        .small()
                        .strong()
                        .color(p.text),
                );
                let closable = selected_rows
                    .iter()
                    .filter(|row| {
                        matches!(row.state, ItemState::Open | ItemState::Draft)
                            && row_can_manage(app, row)
                    })
                    .count();
                if closable > 0
                    && ui
                        .add(subtle_button(p, tr("Close selected")))
                        .on_hover_text(tr("Close every selected open item"))
                        .clicked()
                {
                    for row in &selected_rows {
                        if matches!(row.state, ItemState::Open | ItemState::Draft)
                            && row_can_manage(app, row)
                        {
                            app.set_item_state(
                                &row.account_id,
                                &row.repo,
                                row.number,
                                is_pull,
                                ItemState::Closed,
                            );
                        }
                    }
                }
                let reopenable = selected_rows
                    .iter()
                    .filter(|row| row.state == ItemState::Closed && row_can_manage(app, row))
                    .count();
                if reopenable > 0
                    && ui
                        .add(subtle_button(p, tr("Reopen selected")))
                        .on_hover_text(tr("Reopen every selected closed item"))
                        .clicked()
                {
                    for row in &selected_rows {
                        if row.state == ItemState::Closed && row_can_manage(app, row) {
                            app.set_item_state(
                                &row.account_id,
                                &row.repo,
                                row.number,
                                is_pull,
                                ItemState::Open,
                            );
                        }
                    }
                }
                if ui.add(subtle_button(p, tr("Clear selection"))).clicked() {
                    for row in &selected_rows {
                        app.item_selection.remove(&row_selection_key(row));
                    }
                }
            });
        });
        ui.add_space(8.0);
    }
    let selected_row = app
        .list_selection
        .get(list_key(is_pull))
        .copied()
        .unwrap_or(0)
        .min(rows.len() - 1);
    let key = list_key(is_pull).to_owned();
    let mut clicked_index: Option<usize> = None;
    card(ui, p, |ui| {
        for (index, row) in rows.iter().enumerate() {
            if index > 0 {
                ui.separator();
            }
            let is_selected = index == selected_row;
            egui::Frame::default()
                .fill(if is_selected { p.brand_soft } else { p.panel })
                .corner_radius(6.0)
                .inner_margin(egui::Margin::symmetric(4, 4))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let key = row_selection_key(row);
                        let mut selected = app.item_selection.contains(&key);
                        if ui
                            .checkbox(&mut selected, "")
                            .on_hover_text(tr("Select item"))
                            .changed()
                        {
                            if selected {
                                app.item_selection.insert(key);
                            } else {
                                app.item_selection.remove(&row_selection_key(row));
                            }
                        }
                        state_badge(ui, p, row.state);
                        if clickable_name(ui, p, &tr_fmt!("#{} {}", row.number, row.title), true)
                            .on_hover_text(tr("Open in repository"))
                            .clicked()
                        {
                            clicked_index = Some(index);
                            app.open_repository_at(
                                &row.account_id,
                                &row.repo,
                                if is_pull {
                                    RepositoryTab::PullRequests
                                } else {
                                    RepositoryTab::Issues
                                },
                                Some(row.item_id.clone()),
                            );
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&row.repo).small().color(p.muted));
                        ui.label(RichText::new(tr("·")).small().color(p.muted));
                        ui.label(
                            RichText::new(tr_fmt!("@{}", row.author))
                                .small()
                                .color(p.brand_strong),
                        );
                        if let Some(created) = row.created_at {
                            ui.label(
                                RichText::new(super::relative_time(created))
                                    .small()
                                    .color(p.muted),
                            );
                        }
                        if row.comments > 0 {
                            ui.label(
                                RichText::new(tr_fmt!("{} comments", row.comments))
                                    .small()
                                    .color(p.muted),
                            );
                        }
                        for label in &row.labels {
                            badge(ui, p, label, p.canvas, p.muted);
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            link_button(ui, p, tr("Open on forge"), &row.html_url);
                        });
                    });
                });
        }
    });
    if let Some(index) = clicked_index {
        app.list_selection.insert(key, index);
    }
}
