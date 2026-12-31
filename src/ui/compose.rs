//! Issue and pull request composer.

use super::JigitApp;
use super::icons;
use super::widgets::{badge, card, forge_dot, status_line};
use crate::git::LocalRepoInfo;
use crate::i18n::tr;
use crate::model::{Issue, PullRequest};
use crate::theme::{Palette, primary_button, subtle_button};
use crate::tr_fmt;
use crate::worker::LocalPushRequest;
use egui::RichText;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ComposeMode {
    #[default]
    Issue,
    PullRequest,
}

#[derive(Clone, Debug)]
pub struct ComposeForm {
    pub mode: ComposeMode,
    pub account_id: String,
    pub repo: String,
    pub title: String,
    pub body: String,
    pub head: String,
    pub base: String,
    pub draft: bool,
    pub push_local: bool,
    pub local_path: String,
    pub remote: String,
    pub probing_local: bool,
    pub local_probe: Option<Result<LocalRepoInfo, String>>,
    pub preview: bool,
    pub body_selection: Option<(usize, usize)>,
}

impl Default for ComposeForm {
    fn default() -> Self {
        Self {
            mode: ComposeMode::default(),
            account_id: String::new(),
            repo: String::new(),
            title: String::new(),
            body: String::new(),
            head: String::new(),
            base: String::new(),
            draft: false,
            push_local: false,
            local_path: String::new(),
            remote: "origin".to_owned(),
            probing_local: false,
            local_probe: None,
            preview: false,
            body_selection: None,
        }
    }
}

#[derive(Clone, Debug)]
pub enum CreatedItem {
    Issue(Issue),
    PullRequest(PullRequest),
}

#[derive(Clone, Copy)]
enum MarkdownAction {
    Heading,
    Bold,
    Italic,
    Code,
    Link,
    Quote,
    Bullet,
    Numbered,
    Task,
}

fn char_to_byte(text: &str, index: usize) -> usize {
    text.char_indices()
        .nth(index)
        .map(|(byte, _)| byte)
        .unwrap_or(text.len())
}

fn prefix_lines(selected: &str, prefix: &str, numbered: bool) -> String {
    if selected.is_empty() {
        return prefix.to_owned();
    }
    selected
        .split_inclusive('\n')
        .enumerate()
        .map(|(index, line)| {
            if numbered {
                format!("{}{}{}", index + 1, prefix, line)
            } else {
                format!("{prefix}{line}")
            }
        })
        .collect()
}

fn apply_markdown_action(
    text: &mut String,
    selection: Option<(usize, usize)>,
    action: MarkdownAction,
) {
    let char_len = text.chars().count();
    let (start, end) = selection.unwrap_or((char_len, char_len));
    let start = start.min(char_len);
    let end = end.min(char_len).max(start);
    let start_byte = char_to_byte(text, start);
    let end_byte = char_to_byte(text, end);
    let selected = text[start_byte..end_byte].to_owned();
    let replacement = match action {
        MarkdownAction::Heading => prefix_lines(&selected, "## ", false),
        MarkdownAction::Bold => format!(
            "**{}**",
            if selected.is_empty() {
                "bold text"
            } else {
                &selected
            }
        ),
        MarkdownAction::Italic => format!(
            "*{}*",
            if selected.is_empty() {
                "italic text"
            } else {
                &selected
            }
        ),
        MarkdownAction::Code => format!(
            "`{}`",
            if selected.is_empty() {
                "code"
            } else {
                &selected
            }
        ),
        MarkdownAction::Link => format!(
            "[{}](https://)",
            if selected.is_empty() {
                "link text"
            } else {
                &selected
            }
        ),
        MarkdownAction::Quote => prefix_lines(&selected, "> ", false),
        MarkdownAction::Bullet => prefix_lines(&selected, "- ", false),
        MarkdownAction::Numbered => prefix_lines(&selected, ". ", true),
        MarkdownAction::Task => prefix_lines(&selected, "- [ ] ", false),
    };
    text.replace_range(start_byte..end_byte, &replacement);
}

fn markdown_tool_button(
    ui: &mut egui::Ui,
    p: &Palette,
    label: &str,
    tooltip: &str,
    bold: bool,
    italic: bool,
    mono: bool,
) -> bool {
    let mut text = RichText::new(label).size(12.0).color(p.text);
    if bold {
        text = text.strong();
    }
    if italic {
        text = text.italics();
    }
    if mono {
        text = text.monospace();
    }
    ui.add(
        egui::Button::new(text)
            .fill(p.panel)
            .stroke(egui::Stroke::new(1.0, p.border))
            .corner_radius(6.0)
            .min_size(egui::vec2(28.0, 26.0)),
    )
    .on_hover_text(tooltip)
    .clicked()
}

fn compose_main(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette, account_id: &str) {
    card(ui, p, |ui| {
        ui.set_min_width(ui.available_width());
        let title_border = if app.compose.title.trim().is_empty() {
            p.border
        } else {
            p.brand
        };
        egui::Frame::default()
            .fill(p.field_bg)
            .stroke(egui::Stroke::new(1.0, title_border))
            .corner_radius(8.0)
            .inner_margin(egui::Margin::symmetric(12, 10))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.add(
                    egui::TextEdit::singleline(&mut app.compose.title)
                        .frame(egui::Frame::NONE)
                        .font(egui::FontId::proportional(17.0))
                        .hint_text(tr("Title"))
                        .desired_width(ui.available_width()),
                )
                .accessible_name(tr("Title"));
            });
        ui.add_space(10.0);

        let body_frame = egui::Frame::default()
            .fill(p.field_bg)
            .stroke(egui::Stroke::new(1.0, p.border))
            .corner_radius(8.0)
            .inner_margin(egui::Margin::same(0));
        body_frame.show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.add_space(4.0);
            let mut format_action: Option<MarkdownAction> = None;
            ui.horizontal_wrapped(|ui| {
                ui.add_space(4.0);
                if icons::tab_button(ui, p, icons::Icon::Edit, tr("Write"), !app.compose.preview)
                    .clicked()
                {
                    app.compose.preview = false;
                }
                if icons::tab_button(ui, p, icons::Icon::Eye, tr("Preview"), app.compose.preview)
                    .clicked()
                {
                    app.compose.preview = true;
                }
                ui.separator();
                if markdown_tool_button(ui, p, "H", tr("Heading"), true, false, false) {
                    format_action = Some(MarkdownAction::Heading);
                }
                if markdown_tool_button(ui, p, "B", tr("Bold"), true, false, false) {
                    format_action = Some(MarkdownAction::Bold);
                }
                if markdown_tool_button(ui, p, "I", tr("Italic"), false, true, false) {
                    format_action = Some(MarkdownAction::Italic);
                }
                if markdown_tool_button(ui, p, "</>", tr("Inline code"), false, false, true) {
                    format_action = Some(MarkdownAction::Code);
                }
                if markdown_tool_button(ui, p, "<>", tr("Link"), false, false, true) {
                    format_action = Some(MarkdownAction::Link);
                }
                if markdown_tool_button(ui, p, ">", tr("Quote"), false, false, true) {
                    format_action = Some(MarkdownAction::Quote);
                }
                if markdown_tool_button(ui, p, "-", tr("Bulleted list"), false, false, true) {
                    format_action = Some(MarkdownAction::Bullet);
                }
                if markdown_tool_button(ui, p, "1.", tr("Numbered list"), false, false, true) {
                    format_action = Some(MarkdownAction::Numbered);
                }
                if markdown_tool_button(ui, p, "[ ]", tr("Task list"), false, false, true) {
                    format_action = Some(MarkdownAction::Task);
                }
            });
            if let Some(action) = format_action {
                apply_markdown_action(&mut app.compose.body, app.compose.body_selection, action);
                app.compose.preview = false;
            }
            ui.separator();
            if app.compose.preview {
                egui::Frame::default()
                    .inner_margin(egui::Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.set_min_height(220.0);
                        if app.compose.body.trim().is_empty() {
                            ui.label(RichText::new(tr("Nothing to preview yet.")).color(p.muted));
                        } else {
                            let body = app.compose.body.clone();
                            super::markdown::render_markdown(app, ui, p, &body);
                        }
                    });
            } else {
                let mention_candidates = if app.compose.repo.trim().is_empty() {
                    Vec::new()
                } else {
                    let repo = app.compose.repo.trim().to_owned();
                    app.mention_candidates(account_id, &repo, None)
                };
                egui::Frame::default()
                    .inner_margin(egui::Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        let width = ui.available_width().max(120.0);
                        let output = egui::TextEdit::multiline(&mut app.compose.body)
                            .frame(egui::Frame::NONE)
                            .desired_rows(10)
                            .desired_width(width)
                            .min_size(egui::vec2(width, 220.0))
                            .hint_text(tr("Markdown is supported by both forges"))
                            .show(ui);
                        if let Some(range) = output.cursor_range {
                            let a = usize::from(range.primary.index);
                            let b = usize::from(range.secondary.index);
                            app.compose.body_selection = Some(if a <= b { (a, b) } else { (b, a) });
                        }
                        let cursor = output
                            .response
                            .has_focus()
                            .then(|| {
                                output
                                    .cursor_range
                                    .map(|range| usize::from(range.primary.index))
                            })
                            .flatten();
                        super::repository::mention_suggestions(
                            ui,
                            p,
                            &mut app.compose.body,
                            cursor,
                            &mention_candidates,
                        );
                    });
            }
            ui.add_space(4.0);
        });

        ui.add_space(10.0);
        let push_local = app.compose.push_local;
        let local_ok = !push_local
            || (!app.compose.local_path.trim().is_empty() && !app.compose.remote.trim().is_empty());
        let branches_ok = app.compose.mode == ComposeMode::Issue
            || (!app.compose.base.trim().is_empty()
                && (!app.compose.head.trim().is_empty()
                    || (push_local && !app.compose.local_path.trim().is_empty())));
        let ready = !app.compose.title.trim().is_empty()
            && !app.compose.repo.trim().is_empty()
            && local_ok
            && branches_ok;
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(tr("Markdown is supported in the description."))
                    .small()
                    .color(p.muted),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = match app.compose.mode {
                    ComposeMode::Issue => tr("Create issue"),
                    ComposeMode::PullRequest => tr("Create pull request"),
                };
                if ui.add_enabled(ready, primary_button(p, label)).clicked() {
                    app.submit_compose();
                }
            });
        });
    });
}

fn compose_sidebar(
    app: &mut JigitApp,
    ui: &mut egui::Ui,
    p: &Palette,
    accounts: &[crate::model::Account],
) {
    card(ui, p, |ui| {
        ui.set_min_width(ui.available_width());
        ui.label(
            RichText::new(tr("Repository & account"))
                .small()
                .strong()
                .color(p.muted),
        );
        ui.add_space(6.0);
        let account_label = ui.label(RichText::new(tr("Account")).small().strong().color(p.muted));
        let selected_account = accounts
            .iter()
            .find(|account| account.id == app.compose.account_id)
            .cloned();
        egui::ComboBox::new("compose_account", "")
            .selected_text(
                selected_account
                    .as_ref()
                    .map(|a| tr_fmt!("{} · @{} ({})", a.label(), a.username, a.forge))
                    .unwrap_or_else(|| "Select account".into()),
            )
            .width(ui.available_width())
            .show_ui(ui, |ui| {
                for account in accounts {
                    ui.selectable_value(
                        &mut app.compose.account_id,
                        account.id.clone(),
                        tr_fmt!(
                            "{} · @{} ({})",
                            account.label(),
                            account.username,
                            account.forge
                        ),
                    );
                }
            })
            .response
            .labelled_by(account_label.id);
        if let Some(account) = &selected_account {
            ui.horizontal(|ui| {
                forge_dot(ui, p, &account.forge);
                ui.label(
                    RichText::new(tr_fmt!("{} · {}", account.forge.to_string(), account.host))
                        .small()
                        .color(p.muted),
                );
            });
        }
        ui.add_space(8.0);
        let account_id = app.compose.account_id.clone();
        let repos: Vec<_> = app
            .workspace_for(&account_id)
            .map(|w| w.repos.clone())
            .unwrap_or_default()
            .into_iter()
            .filter(|repo| {
                app.compose.mode != ComposeMode::PullRequest
                    || app.repo_permissions(&account_id, &repo.full_name).push
            })
            .collect();
        if !repos.is_empty() {
            let repo_combo_label = ui.label(
                RichText::new(tr("Repository"))
                    .small()
                    .strong()
                    .color(p.muted),
            );
            let selected = if app.compose.repo.is_empty() {
                "Choose or type a repository".to_owned()
            } else {
                app.compose.repo.clone()
            };
            egui::ComboBox::new("compose_repo", "")
                .selected_text(selected)
                .width(ui.available_width())
                .show_ui(ui, |ui| {
                    for repo in &repos {
                        ui.selectable_value(
                            &mut app.compose.repo,
                            repo.full_name.clone(),
                            &repo.full_name,
                        );
                    }
                })
                .response
                .labelled_by(repo_combo_label.id);
            ui.add_space(6.0);
        }
        let repo_label = ui.label(
            RichText::new(tr("Repository (owner/name)"))
                .small()
                .strong()
                .color(p.muted),
        );
        ui.add(
            egui::TextEdit::singleline(&mut app.compose.repo)
                .hint_text(tr("owner/repository"))
                .desired_width(ui.available_width()),
        )
        .labelled_by(repo_label.id);
    });

    if app.compose.mode == ComposeMode::PullRequest {
        ui.add_space(10.0);
        card(ui, p, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(
                RichText::new(tr("Branches & git"))
                    .small()
                    .strong()
                    .color(p.muted),
            );
            ui.add_space(6.0);
            let sender = if app.compose.push_local {
                "current local branch"
            } else {
                "feature/my-change"
            };
            let head_label = ui.label(
                RichText::new(tr("Head branch"))
                    .small()
                    .strong()
                    .color(p.muted),
            );
            ui.add(
                egui::TextEdit::singleline(&mut app.compose.head)
                    .hint_text(sender)
                    .desired_width(ui.available_width()),
            )
            .labelled_by(head_label.id);
            ui.add_space(6.0);
            let base_label = ui.label(
                RichText::new(tr("Base branch"))
                    .small()
                    .strong()
                    .color(p.muted),
            );
            ui.add(
                egui::TextEdit::singleline(&mut app.compose.base)
                    .hint_text(tr("main"))
                    .desired_width(ui.available_width()),
            )
            .labelled_by(base_label.id);
            ui.add_space(6.0);
            ui.checkbox(&mut app.compose.draft, tr("Create as draft"));
            ui.add_space(4.0);
            egui::CollapsingHeader::new(tr("Local git"))
                .id_salt("compose_local_git")
                .default_open(app.compose.push_local)
                .show(ui, |ui| {
                    ui.checkbox(
                        &mut app.compose.push_local,
                        tr("Push the checked-out local branch before creating"),
                    );
                    if app.compose.push_local {
                        ui.add_space(6.0);
                        let path_label = ui.label(
                            RichText::new(tr("Local repository path"))
                                .small()
                                .strong()
                                .color(p.muted),
                        );
                        let path_response = ui
                            .add(
                                egui::TextEdit::singleline(&mut app.compose.local_path)
                                    .hint_text(tr("/path/to/repository"))
                                    .desired_width(ui.available_width()),
                            )
                            .labelled_by(path_label.id);
                        if path_response.changed() {
                            app.compose.local_probe = None;
                        }
                        ui.add_space(4.0);
                        let remote_label =
                            ui.label(RichText::new(tr("Remote")).small().strong().color(p.muted));
                        ui.add(
                            egui::TextEdit::singleline(&mut app.compose.remote)
                                .hint_text(tr("origin"))
                                .desired_width(ui.available_width()),
                        )
                        .labelled_by(remote_label.id);
                        let can_inspect =
                            !app.compose.local_path.trim().is_empty() && !app.compose.probing_local;
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            let inspect_label = if app.compose.probing_local {
                                "Inspecting..."
                            } else {
                                "Inspect"
                            };
                            if ui
                                .add_enabled(can_inspect, subtle_button(p, inspect_label))
                                .clicked()
                            {
                                app.probe_local_repo();
                            }
                        });
                        ui.label(
                            RichText::new(tr("Leave Head blank for the checked-out branch."))
                                .small()
                                .color(p.muted),
                        );
                        if let Some(result) = &app.compose.local_probe {
                            match result {
                                Ok(info) => {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(tr_fmt!("On branch {}", info.branch))
                                                .small()
                                                .color(p.text),
                                        );
                                        if info.dirty {
                                            badge(
                                                ui,
                                                p,
                                                &tr_fmt!("{} uncommitted", info.changed_files),
                                                p.gold_soft,
                                                p.warning,
                                            );
                                        } else {
                                            badge(ui, p, tr("clean"), p.success_soft, p.success);
                                        }
                                    });
                                    if info.remotes.is_empty() {
                                        ui.label(
                                            RichText::new(tr(
                                                "No remotes are configured in this repository.",
                                            ))
                                            .small()
                                            .color(p.danger),
                                        );
                                    } else if !app.compose.remote.trim().is_empty()
                                        && !info
                                            .remotes
                                            .iter()
                                            .any(|remote| remote == app.compose.remote.trim())
                                    {
                                        ui.label(
                                            RichText::new(tr_fmt!(
                                                "Remote '{}' is not configured (available: {}).",
                                                app.compose.remote.trim(),
                                                info.remotes.join(", ")
                                            ))
                                            .small()
                                            .color(p.danger),
                                        );
                                    } else {
                                        ui.label(
                                            RichText::new(tr_fmt!(
                                                "Remotes: {}",
                                                info.remotes.join(", ")
                                            ))
                                            .small()
                                            .color(p.muted),
                                        );
                                    }
                                }
                                Err(err) => {
                                    status_line(ui, p, &tr_fmt!("Local git: {}", err), true);
                                }
                            }
                        }
                    }
                });
            ui.add_space(4.0);
            ui.label(
                RichText::new(
                    "Without a local push, both branches must already exist on the remote forge.",
                )
                .small()
                .color(p.muted),
            );
        });
    }
}

pub fn show(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette) {
    let accounts = app.all_accounts();
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        for (mode, icon, label) in [
            (ComposeMode::Issue, icons::Icon::Issues, tr("Issue")),
            (
                ComposeMode::PullRequest,
                icons::Icon::PullRequest,
                tr("Pull request"),
            ),
        ] {
            if icons::tab_button(ui, p, icon, label, app.compose.mode == mode).clicked() {
                app.compose.mode = mode;
            }
        }
    });
    ui.add_space(10.0);

    if accounts.is_empty() {
        card(ui, p, |ui| {
            ui.label(RichText::new(tr("Connect an account first.")).color(p.muted));
        });
        return;
    }
    if !app.compose.account_id.is_empty()
        && !accounts.iter().any(|a| a.id == app.compose.account_id)
    {
        app.compose.account_id.clear();
    }
    if app.compose.account_id.is_empty() {
        app.compose.account_id = accounts[0].id.clone();
    }
    let account_id = app.compose.account_id.clone();
    let available = ui.available_width();
    let two_column = available >= 860.0;
    if two_column {
        let sidebar_width = 300.0;
        let main_width = (available - sidebar_width - 18.0).max(360.0);
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(main_width, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_min_width(main_width);
                    ui.set_max_width(main_width);
                    compose_main(app, ui, p, &account_id);
                },
            );
            ui.add_space(18.0);
            ui.allocate_ui_with_layout(
                egui::vec2(sidebar_width, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_min_width(sidebar_width);
                    ui.set_max_width(sidebar_width);
                    compose_sidebar(app, ui, p, &accounts);
                },
            );
        });
    } else {
        compose_main(app, ui, p, &account_id);
        ui.add_space(10.0);
        compose_sidebar(app, ui, p, &accounts);
    }

    if !app.created_items.is_empty() {
        ui.add_space(16.0);
        super::widgets::section_title(ui, p, tr("Created in this session"), None);
        ui.add_space(6.0);
        card(ui, p, |ui| {
            for item in &app.created_items {
                match item {
                    CreatedItem::Issue(issue) => {
                        ui.horizontal(|ui| {
                            super::widgets::state_badge(ui, p, issue.state);
                            ui.label(RichText::new(&issue.title).strong().color(p.text));
                            ui.label(
                                RichText::new(tr_fmt!(
                                    "#{} · {}",
                                    issue.number,
                                    issue.repo_full_name
                                ))
                                .small()
                                .color(p.muted),
                            );
                        });
                    }
                    CreatedItem::PullRequest(pr) => {
                        ui.horizontal(|ui| {
                            super::widgets::state_badge(ui, p, pr.state);
                            ui.label(RichText::new(&pr.title).strong().color(p.text));
                            ui.label(
                                RichText::new(tr_fmt!(
                                    "#{} · {} -> {}",
                                    pr.number,
                                    pr.head,
                                    pr.base
                                ))
                                .small()
                                .color(p.muted),
                            );
                        });
                    }
                }
            }
        });
    }
}

impl JigitApp {
    pub fn open_compose_for_repository(&mut self, mode: ComposeMode, account_id: &str, repo: &str) {
        let changed = self.compose.mode != mode
            || self.compose.account_id != account_id
            || self.compose.repo != repo;
        self.compose.mode = mode;
        self.compose.account_id = account_id.to_owned();
        self.compose.repo = repo.to_owned();
        if changed {
            self.compose.title.clear();
            self.compose.body.clear();
            self.compose.head.clear();
            self.compose.base.clear();
            self.compose.preview = false;
            self.compose.body_selection = None;
        }
        if self.compose.base.trim().is_empty()
            && let Some(repo_info) = self.find_repo(account_id, repo)
            && !repo_info.default_branch.trim().is_empty()
        {
            self.compose.base = repo_info.default_branch;
        }
        self.set_view(super::View::Compose);
    }

    pub fn submit_compose(&mut self) {
        let account_id = self.compose.account_id.clone();
        let Some(account) = self.all_accounts().into_iter().find(|a| a.id == account_id) else {
            self.set_status(tr("Select an account first."), true);
            return;
        };
        let repo = self.compose.repo.trim().to_owned();
        let title = self.compose.title.trim().to_owned();
        let body = self.compose.body.clone();

        if self.is_demo(&account.id) {
            match self.compose.mode {
                ComposeMode::Issue => {
                    self.created_items
                        .push(CreatedItem::Issue(crate::demo::demo_issue(
                            &repo,
                            &title,
                            &body,
                            &account.id,
                        )));
                }
                ComposeMode::PullRequest => {
                    let head = if self.compose.head.trim().is_empty() && self.compose.push_local {
                        "local-branch"
                    } else {
                        self.compose.head.trim()
                    };
                    self.created_items
                        .push(CreatedItem::PullRequest(crate::demo::demo_pull(
                            &repo,
                            &title,
                            &body,
                            head,
                            self.compose.base.trim(),
                            self.compose.draft,
                            &account.id,
                        )));
                }
            }
            let note = if self.compose.mode == ComposeMode::PullRequest && self.compose.push_local {
                "Demo: created locally (local push simulated, no network request)."
            } else {
                "Demo: created locally (no network request)."
            };
            self.set_status(note, false);
            self.compose.title.clear();
            self.compose.body.clear();
            self.compose.preview = false;
            self.config.ui.compose_draft = None;
            self.save_config();
            return;
        }

        match self.compose.mode {
            ComposeMode::Issue => {
                self.worker.send(crate::worker::Command::CreateIssue {
                    account,
                    repo,
                    title,
                    body,
                });
                self.set_status(tr("Submitting..."), false);
            }
            ComposeMode::PullRequest => {
                let push_local = self.compose.push_local;
                let local = push_local.then(|| LocalPushRequest {
                    path: self.compose.local_path.trim().to_owned(),
                    remote: self.compose.remote.trim().to_owned(),
                });
                self.worker.send(crate::worker::Command::CreatePullRequest {
                    account,
                    repo,
                    title,
                    body,
                    head: self.compose.head.trim().to_owned(),
                    base: self.compose.base.trim().to_owned(),
                    draft: self.compose.draft,
                    local,
                });
                self.set_status(
                    if push_local {
                        "Pushing local branch and creating pull request..."
                    } else {
                        "Submitting..."
                    },
                    false,
                );
            }
        }
    }

    pub fn probe_local_repo(&mut self) {
        let path = self.compose.local_path.trim().to_owned();
        if path.is_empty() {
            return;
        }
        self.compose.probing_local = true;
        self.compose.local_probe = None;
        self.worker
            .send(crate::worker::Command::ProbeLocalRepo { path });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_toolbar_actions_format_selection() {
        let mut body = "hello world".to_owned();
        apply_markdown_action(&mut body, Some((6, 11)), MarkdownAction::Bold);
        assert_eq!(body, "hello **world**");

        let mut body = "привет".to_owned();
        apply_markdown_action(&mut body, Some((0, 6)), MarkdownAction::Italic);
        assert_eq!(body, "*привет*");

        let mut body = "one\ntwo".to_owned();
        apply_markdown_action(&mut body, Some((0, 7)), MarkdownAction::Bullet);
        assert_eq!(body, "- one\n- two");

        let mut body = String::new();
        apply_markdown_action(&mut body, None, MarkdownAction::Heading);
        assert_eq!(body, "## ");
    }
}
