//! Command palette (Ctrl+K): fuzzy-filtered navigation, repositories,
//! accounts, themes and quick actions.

use super::JigitApp;
use super::View;
use crate::i18n::tr;
use crate::theme::{Palette, ThemeMode};
use crate::tr_fmt;
use crate::worker::repo_items_key;
use egui::RichText;

#[derive(Default)]
pub struct PaletteState {
    pub open: bool,
    pub query: String,
    pub selected: usize,
}

#[derive(Clone)]
enum PaletteAction {
    View(View),
    ComposeIssue,
    ComposePull,
    NewRepository,
    SwitchAccount(String),
    OpenRepo {
        account_id: String,
        full_name: String,
    },
    RefreshAll,
    MarkAllRead,
    ShowShortcuts,
    ToggleSideBySide,
    ToggleTrackCurrent,
    ToggleStarCurrent,
    ForkCurrent,
    CopyCurrentLink,
    ToggleVim,
    Theme(ThemeMode),
}

#[derive(Clone)]
struct PaletteItem {
    title: String,
    hint: String,
    action: PaletteAction,
}

impl JigitApp {
    pub fn open_palette(&mut self) {
        self.palette.open = true;
        self.palette.query.clear();
        self.palette.selected = 0;
    }

    pub fn close_palette(&mut self) {
        self.palette.open = false;
        self.palette.query.clear();
    }

    fn palette_items(&self) -> Vec<PaletteItem> {
        let mut items = Vec::new();
        for view in [
            View::Dashboard,
            View::Repositories,
            View::Issues,
            View::PullRequests,
            View::Notifications,
            View::LastUpdates,
            View::Downloads,
            View::Compose,
            View::Accounts,
            View::Settings,
        ] {
            items.push(PaletteItem {
                title: tr(view.label()).to_owned(),
                hint: "Go to page".to_owned(),
                action: PaletteAction::View(view),
            });
        }
        items.push(PaletteItem {
            title: tr("New issue").to_owned(),
            hint: tr("Compose").to_owned(),
            action: PaletteAction::ComposeIssue,
        });
        items.push(PaletteItem {
            title: tr("New pull request").to_owned(),
            hint: tr("Compose").to_owned(),
            action: PaletteAction::ComposePull,
        });
        items.push(PaletteItem {
            title: tr("New repository").to_owned(),
            hint: tr("Repositories").to_owned(),
            action: PaletteAction::NewRepository,
        });
        items.push(PaletteItem {
            title: tr("Refresh all accounts").to_owned(),
            hint: "Ctrl+R".to_owned(),
            action: PaletteAction::RefreshAll,
        });
        if let Some(selection) = self.repository_view.selection.clone() {
            let tracked = self.is_tracked(&selection.account_id, &selection.full_name);
            items.push(PaletteItem {
                title: if tracked {
                    tr("Stop tracking current repository").to_owned()
                } else {
                    tr("Track current repository").to_owned()
                },
                hint: selection.full_name.clone(),
                action: PaletteAction::ToggleTrackCurrent,
            });
            let key = repo_items_key(&selection.account_id, &selection.full_name);
            if let Some(flags) = self.repository_view.repo_flags.get(&key) {
                items.push(PaletteItem {
                    title: if flags.starred {
                        tr("Unstar current repository").to_owned()
                    } else {
                        tr("Star current repository").to_owned()
                    },
                    hint: selection.full_name.clone(),
                    action: PaletteAction::ToggleStarCurrent,
                });
            }
            items.push(PaletteItem {
                title: tr("Fork current repository").to_owned(),
                hint: selection.full_name.clone(),
                action: PaletteAction::ForkCurrent,
            });
            if self.current_repository_url().is_some() {
                items.push(PaletteItem {
                    title: tr("Copy current repository link").to_owned(),
                    hint: selection.full_name,
                    action: PaletteAction::CopyCurrentLink,
                });
            }
        }
        items.push(PaletteItem {
            title: tr("Mark all notifications read").to_owned(),
            hint: tr("Notifications").to_owned(),
            action: PaletteAction::MarkAllRead,
        });
        items.push(PaletteItem {
            title: tr("Show keyboard shortcuts").to_owned(),
            hint: "?".to_owned(),
            action: PaletteAction::ShowShortcuts,
        });
        items.push(PaletteItem {
            title: if self.config.ui.side_by_side_diff {
                tr("Use unified diffs").to_owned()
            } else {
                tr("Use side-by-side diffs").to_owned()
            },
            hint: tr("Diff layout").to_owned(),
            action: PaletteAction::ToggleSideBySide,
        });
        items.push(PaletteItem {
            title: tr("Toggle Vim mode").to_owned(),
            hint: if self.config.vim_mode {
                tr("currently on").to_owned()
            } else {
                tr("currently off").to_owned()
            },
            action: PaletteAction::ToggleVim,
        });
        for theme in ThemeMode::ALL {
            items.push(PaletteItem {
                title: tr_fmt!("{}: {}", tr("Theme"), theme.label()),
                hint: theme.description().to_owned(),
                action: PaletteAction::Theme(theme),
            });
        }
        for account in self.all_accounts() {
            if self.config.ui.active_account.as_deref() == Some(account.id.as_str()) {
                continue;
            }
            items.push(PaletteItem {
                title: tr_fmt!("{} {}", tr("Switch account"), account.label()),
                hint: account.host.clone(),
                action: PaletteAction::SwitchAccount(account.id.clone()),
            });
        }
        let mut seen = std::collections::HashSet::new();
        for (account_id, workspace) in &self.workspaces {
            for repo in &workspace.repos {
                if seen.insert((account_id.clone(), repo.full_name.clone())) {
                    items.push(PaletteItem {
                        title: repo.full_name.clone(),
                        hint: tr_fmt!("{} · {}", tr("Repository"), self.forge_for(account_id)),
                        action: PaletteAction::OpenRepo {
                            account_id: account_id.clone(),
                            full_name: repo.full_name.clone(),
                        },
                    });
                }
            }
        }
        for (key, repo) in &self.tracked_repo_cache {
            let Some((account_id, full_name)) = key.split_once("::") else {
                continue;
            };
            if seen.insert((account_id.to_owned(), full_name.to_owned())) {
                items.push(PaletteItem {
                    title: repo.full_name.clone(),
                    hint: tr_fmt!("{} · {}", tr("Repository"), self.forge_for(account_id)),
                    action: PaletteAction::OpenRepo {
                        account_id: account_id.to_owned(),
                        full_name: full_name.to_owned(),
                    },
                });
            }
        }
        items
    }

    fn execute_palette_action(&mut self, action: PaletteAction, ctx: &egui::Context) {
        self.close_palette();
        match action {
            PaletteAction::View(view) => self.set_view(view),
            PaletteAction::ComposeIssue => {
                self.compose.mode = super::compose::ComposeMode::Issue;
                self.set_view(View::Compose);
            }
            PaletteAction::ComposePull => {
                self.compose.mode = super::compose::ComposeMode::PullRequest;
                self.set_view(View::Compose);
            }
            PaletteAction::NewRepository => self.open_new_repository_form(),
            PaletteAction::SwitchAccount(account_id) => {
                self.set_active_account(Some(account_id));
            }
            PaletteAction::OpenRepo {
                account_id,
                full_name,
            } => {
                self.open_repository(&account_id, &full_name);
            }
            PaletteAction::RefreshAll => self.refresh_all(),
            PaletteAction::ToggleTrackCurrent => {
                if let Some(selection) = self.repository_view.selection.clone() {
                    self.toggle_tracked(&selection.account_id, &selection.full_name);
                }
            }
            PaletteAction::ToggleStarCurrent => {
                if let Some(selection) = self.repository_view.selection.clone() {
                    let key = repo_items_key(&selection.account_id, &selection.full_name);
                    if self.repository_view.repo_flags.contains_key(&key) {
                        self.toggle_star(&key);
                    } else {
                        self.set_status(tr("Repository details are still loading."), true);
                    }
                }
            }
            PaletteAction::ForkCurrent => {
                if let Some(selection) = self.repository_view.selection.clone() {
                    let key = repo_items_key(&selection.account_id, &selection.full_name);
                    self.fork_repository(&key);
                }
            }
            PaletteAction::CopyCurrentLink => self.copy_repository_link(ctx),
            PaletteAction::MarkAllRead => self.mark_all_notifications_read(),
            PaletteAction::ShowShortcuts => self.show_shortcuts = true,
            PaletteAction::ToggleSideBySide => {
                self.config.ui.side_by_side_diff = !self.config.ui.side_by_side_diff;
                self.persist_ui_prefs();
                self.set_status(
                    if self.config.ui.side_by_side_diff {
                        "Side-by-side diffs enabled."
                    } else {
                        "Unified diffs enabled."
                    },
                    false,
                );
            }
            PaletteAction::ToggleVim => {
                self.config.vim_mode = !self.config.vim_mode;
                self.save_config();
                self.set_status(
                    if self.config.vim_mode {
                        "Vim mode enabled."
                    } else {
                        "Vim mode disabled."
                    },
                    false,
                );
            }
            PaletteAction::Theme(theme) => self.set_theme(theme),
        }
    }
}

pub fn show(app: &mut JigitApp, ctx: &egui::Context) {
    if !app.palette.open {
        return;
    }
    let p = Palette::for_mode(app.config.theme);
    let query = app.palette.query.trim().to_ascii_lowercase();
    let tokens: Vec<&str> = query.split_whitespace().collect();
    let all_items = app.palette_items();
    let items: Vec<PaletteItem> = all_items
        .into_iter()
        .filter(|item| {
            if tokens.is_empty() {
                return true;
            }
            let haystack = tr_fmt!("{} {}", item.title, item.hint).to_ascii_lowercase();
            tokens.iter().all(|token| haystack.contains(token))
        })
        .collect();
    if app.palette.selected >= items.len() {
        app.palette.selected = items.len().saturating_sub(1);
    }
    let mut selected = app.palette.selected;
    let mut execute = false;
    let (mut query_changed, mut clicked) = (false, None);
    let enter = ctx.input(|input| input.key_pressed(egui::Key::Enter));
    let down = ctx.input(|input| input.key_pressed(egui::Key::ArrowDown));
    let up = ctx.input(|input| input.key_pressed(egui::Key::ArrowUp));
    let escape = ctx.input(|input| input.key_pressed(egui::Key::Escape));
    if down && !items.is_empty() {
        selected = (selected + 1).min(items.len() - 1);
    }
    if up {
        selected = selected.saturating_sub(1);
    }
    if escape {
        app.close_palette();
        return;
    }
    egui::Window::new(tr("Command palette"))
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_TOP, [0.0, 72.0])
        .fixed_size([640.0, 420.0])
        .frame(
            egui::Frame::default()
                .fill(p.panel)
                .stroke(egui::Stroke::new(1.0, p.border))
                .corner_radius(12.0)
                .inner_margin(egui::Margin::symmetric(14, 12)),
        )
        .show(ctx, |ui| {
            ui.set_min_width(612.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr("Command palette")).strong().color(p.text));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(tr("Esc")).small().color(p.muted));
                });
            });
            ui.add_space(6.0);
            let response = ui.add(
                egui::TextEdit::singleline(&mut app.palette.query)
                    .hint_text(tr("Type a command or repository name..."))
                    .desired_width(f32::INFINITY),
            );
            if !response.has_focus() {
                response.request_focus();
            }
            query_changed = response.changed();
            ui.add_space(8.0);
            ui.separator();
            ui.add_space(6.0);
            let mut chosen = None;
            if items.is_empty() {
                ui.label(RichText::new(tr("No matching commands.")).color(p.muted));
            } else {
                egui::ScrollArea::vertical()
                    .id_salt("command_palette_list")
                    .max_height(320.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for (index, item) in items.iter().enumerate() {
                            let is_selected = index == selected;
                            let fill = if is_selected { p.brand_soft } else { p.panel };
                            let response = egui::Frame::default()
                                .fill(fill)
                                .corner_radius(7.0)
                                .inner_margin(egui::Margin::symmetric(10, 6))
                                .show(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new(&item.title).strong().color(
                                            if is_selected { p.brand_strong } else { p.text },
                                        ));
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.label(
                                                    RichText::new(&item.hint)
                                                        .small()
                                                        .color(p.muted),
                                                );
                                            },
                                        );
                                    });
                                })
                                .response
                                .interact(egui::Sense::click());
                            if response.clicked() {
                                chosen = Some(index);
                            }
                            ui.add_space(2.0);
                        }
                    });
            }
            if let Some(index) = chosen {
                clicked = Some(index);
            }
            if enter && !items.is_empty() {
                execute = true;
            }
        });
    app.palette.selected = selected;
    if query_changed {
        app.palette.selected = 0;
        app.palette.selected = selected.min(items.len().saturating_sub(1));
    }
    if let Some(item) = clicked
        .or_else(|| execute.then_some(selected))
        .and_then(|index| items.get(index))
    {
        app.execute_palette_action(item.action.clone(), ctx);
    }
}
