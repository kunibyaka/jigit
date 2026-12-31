//! Local working copy panel: inspect, diff, branches, clone, fetch, pull,
//! checkout, commit and push via the git CLI.

use super::JigitApp;
use super::icons;
use super::widgets::{card, status_line};
use crate::git::{LocalBranch, LocalChangedFile, LocalCommit, LocalRepoInfo, PullMode};
use crate::i18n::tr;
use crate::storage::RepoLocalLink;
use crate::theme::{Palette, primary_button, subtle_button};
use crate::tr_fmt;
use crate::worker::Command;
use egui::RichText;

#[derive(Default)]
pub struct LocalGitState {
    pub path: String,
    pub remote: String,
    pub branch: String,
    pub new_branch: String,
    pub commit_message: String,
    pub clone_url: String,
    pub clone_dest: String,
    pub pull_mode: PullMode,
    pub busy: bool,
    pub info: Option<LocalRepoInfo>,
    pub result: Option<Result<String, String>>,
    pub changes: Vec<LocalChangedFile>,
    pub changes_loading: bool,
    pub branches: Vec<LocalBranch>,
    pub branches_loading: bool,
    pub commits: Vec<LocalCommit>,
    pub commits_loading: bool,
    pub confirm_delete_branch: Option<String>,
    pub expanded: bool,
    pub log_limit: usize,
    pub diff: Option<(String, String)>,
    pub diff_loading: bool,
    pub diff_file: Option<String>,
    pub diff_staged: bool,
    pub confirm_discard: Option<String>,
    pub confirm_discard_all: bool,
    pub selected_commit: Option<(String, String)>,
    pub commit_diff_loading: bool,
    context_key: Option<String>,
    context_account: Option<String>,
    context_repo: Option<String>,
    clone_dest_pending: Option<String>,
}

impl LocalGitState {
    pub fn new(path: String) -> Self {
        Self {
            path,
            remote: "origin".into(),
            pull_mode: PullMode::FfOnly,
            log_limit: 20,
            ..Default::default()
        }
    }
}

impl JigitApp {
    pub fn apply_local_git_done(
        &mut self,
        result: Result<String, String>,
        info: Option<LocalRepoInfo>,
    ) {
        self.local_git.busy = false;
        let cloned = result.is_ok() && self.local_git.clone_dest_pending.is_some();
        if let Some(dest) = self.local_git.clone_dest_pending.take()
            && result.is_ok()
        {
            self.local_git.path = dest.clone();
            self.config.ui.local_git_path = dest;
            self.local_git.confirm_discard = None;
        }
        if let Some(info) = info {
            if self.local_git.branch.trim().is_empty() || cloned {
                self.local_git.branch = info.branch.clone();
            }
            self.local_git.info = Some(info);
        }
        match &result {
            Ok(message) => {
                self.set_status(message.clone(), false);
                if cloned || result.as_ref().is_ok() {
                    self.remember_local_repo_link();
                }
            }
            Err(err) => self.set_status(format!("Local git: {err}"), true),
        }
        self.local_git.result = Some(result);
        if self.local_git.info.is_some() {
            self.request_local_git_status();
            self.request_local_git_branches();
            self.request_local_git_log();
            if let Some(file) = self.local_git.diff_file.clone()
                && !self.local_git.diff_staged
            {
                let path = self.local_git.path.trim().to_owned();
                if !path.is_empty() {
                    self.local_git.diff_loading = true;
                    self.local_git.diff = Some((
                        tr("Unstaged diff").to_owned(),
                        tr("Loading diff...").to_owned(),
                    ));
                    self.worker.send(Command::LocalGitDiff {
                        path,
                        staged: false,
                    });
                }
                let _ = file;
            }
        }
    }

    pub fn apply_local_git_status(&mut self, result: Result<Vec<LocalChangedFile>, String>) {
        self.local_git.changes_loading = false;
        match result {
            Ok(changes) => self.local_git.changes = changes,
            Err(err) => {
                self.local_git.changes.clear();
                self.local_git.result = Some(Err(err));
            }
        }
    }

    pub fn apply_local_git_diff(&mut self, staged: bool, result: Result<String, String>) {
        self.local_git.diff_loading = false;
        self.local_git.diff_staged = staged;
        match result {
            Ok(text) => {
                self.local_git.diff = Some((
                    if staged {
                        tr("Staged diff").to_owned()
                    } else {
                        tr("Unstaged diff").to_owned()
                    },
                    text,
                ));
            }
            Err(err) => self.local_git.result = Some(Err(err)),
        }
    }

    pub fn apply_local_git_branches(
        &mut self,
        path: String,
        result: Result<Vec<LocalBranch>, String>,
    ) {
        if path.trim() != self.local_git.path.trim() {
            return;
        }
        self.local_git.branches_loading = false;
        match result {
            Ok(branches) => {
                if let Some(current) = branches.iter().find(|branch| branch.current)
                    && (self.local_git.branch.trim().is_empty() || self.local_git.info.is_some())
                {
                    self.local_git.branch = current.name.clone();
                }
                self.local_git.branches = branches;
            }
            Err(err) => self.local_git.result = Some(Err(err)),
        }
    }

    pub fn apply_local_git_log(&mut self, path: String, result: Result<Vec<LocalCommit>, String>) {
        if path.trim() != self.local_git.path.trim() {
            return;
        }
        self.local_git.commits_loading = false;
        match result {
            Ok(commits) => self.local_git.commits = commits,
            Err(err) => {
                self.local_git.commits.clear();
                self.local_git.result = Some(Err(err));
            }
        }
    }

    pub fn apply_local_git_commit_diff(&mut self, sha: String, result: Result<String, String>) {
        self.local_git.commit_diff_loading = false;
        match result {
            Ok(text) => {
                let short: String = sha.chars().take(7).collect();
                self.local_git.selected_commit = Some((short, text));
            }
            Err(err) => self.local_git.result = Some(Err(err)),
        }
    }

    fn remember_local_repo_link(&mut self) {
        let (Some(account_id), Some(full_name)) = (
            self.local_git.context_account.clone(),
            self.local_git.context_repo.clone(),
        ) else {
            return;
        };
        let path = self.local_git.path.trim().to_owned();
        if path.is_empty() {
            return;
        }
        self.config.ui.local_git_path = path.clone();
        if let Some(link) = self
            .config
            .ui
            .local_repo_links
            .iter_mut()
            .find(|link| link.account_id == account_id && link.full_name == full_name)
        {
            if link.path != path {
                link.path = path;
                self.save_config();
            }
        } else {
            self.config.ui.local_repo_links.push(RepoLocalLink {
                account_id,
                full_name,
                path,
            });
            self.save_config();
        }
    }

    fn request_local_git_status(&mut self) {
        let path = self.local_git.path.trim().to_owned();
        if path.is_empty() {
            return;
        }
        self.local_git.changes_loading = true;
        self.worker.send(Command::LocalGitStatus { path });
    }

    fn request_local_git_branches(&mut self) {
        let path = self.local_git.path.trim().to_owned();
        if path.is_empty() {
            return;
        }
        self.local_git.branches_loading = true;
        self.worker.send(Command::LocalGitBranches { path });
    }

    fn request_local_git_log(&mut self) {
        let path = self.local_git.path.trim().to_owned();
        if path.is_empty() {
            return;
        }
        self.local_git.commits_loading = true;
        let limit = self.local_git.log_limit.max(20);
        self.worker.send(Command::LocalGitLog { path, limit });
    }

    fn local_git_command(&mut self, command: impl FnOnce(&str) -> Command) {
        let path = self.local_git.path.trim().to_owned();
        if path.is_empty() {
            self.set_status(tr("Enter a local repository path first."), true);
            return;
        }
        self.local_git.path = path.clone();
        self.local_git.busy = true;
        self.local_git.result = None;
        self.local_git.confirm_discard = None;
        self.local_git.confirm_discard_all = false;
        self.local_git.confirm_delete_branch = None;
        self.config.ui.local_git_path = path.clone();
        self.remember_local_repo_link();
        self.save_config();
        self.worker.send(command(&path));
    }

    /// Bind the panel to the repository page currently on screen.
    fn bind_local_git_context(&mut self) {
        let Some(selection) = self.repository_view.selection.clone() else {
            return;
        };
        let key = format!("{}|{}", selection.account_id, selection.full_name);
        if self.local_git.context_key.as_deref() == Some(key.as_str()) {
            return;
        }
        let account = self
            .all_accounts()
            .into_iter()
            .find(|account| account.id == selection.account_id);
        self.local_git.context_key = Some(key);
        self.local_git.context_account = Some(selection.account_id.clone());
        self.local_git.context_repo = Some(selection.full_name.clone());
        if let Some(account) = &account {
            self.local_git.clone_url = tr_fmt!(
                "{}/{}.git",
                account.web_base().trim_end_matches('/'),
                selection.full_name
            );
        }
        if self.local_git.clone_dest.trim().is_empty()
            && let Some(home) = dirs::home_dir()
        {
            let name = selection
                .full_name
                .rsplit('/')
                .next()
                .unwrap_or("repository");
            self.local_git.clone_dest = home.join(name).to_string_lossy().into_owned();
        }
        let linked = self
            .config
            .ui
            .local_repo_links
            .iter()
            .find(|link| {
                link.account_id == selection.account_id && link.full_name == selection.full_name
            })
            .map(|link| link.path.clone());
        if let Some(path) = linked
            && self.local_git.path.trim() != path
        {
            self.local_git.path = path;
            self.config.ui.local_git_path = self.local_git.path.clone();
            self.local_git.branch.clear();
            self.local_git.info = None;
            self.local_git.changes.clear();
            self.local_git.branches.clear();
            self.local_git.diff = None;
            self.local_git.confirm_discard = None;
            self.local_git.confirm_discard_all = false;
            self.local_git.selected_commit = None;
            self.save_config();
            self.local_git_command(|path| Command::LocalGitInspect {
                path: path.to_owned(),
            });
        }
    }
}

pub fn show(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette) {
    app.bind_local_git_context();
    ui.add_space(10.0);
    let summary = match &app.local_git.info {
        Some(info) if info.conflicts > 0 => tr_fmt!(
            "{} · {} changed · {} conflict(s)",
            info.branch,
            info.changed_files,
            info.conflicts
        ),
        Some(info) => tr_fmt!("{} · {} changed file(s)", info.branch, info.changed_files),
        None if app.local_git.path.trim().is_empty() => tr("Not linked").to_owned(),
        None => app.local_git.path.trim().to_owned(),
    };
    ui.horizontal(|ui| {
        if icons::icon_button(ui, p, icons::Icon::Branch, tr("Local working copy"))
            .on_hover_text(tr("Toggle local working copy panel"))
            .clicked()
        {
            app.local_git.expanded = !app.local_git.expanded;
        }
        if ui
            .add(
                egui::Button::new(
                    RichText::new(tr("Local working copy"))
                        .strong()
                        .color(p.text),
                )
                .frame(false),
            )
            .on_hover_text(tr("Toggle local working copy panel"))
            .clicked()
        {
            app.local_git.expanded = !app.local_git.expanded;
        }
        ui.label(RichText::new(summary).small().color(p.muted));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if icons::icon_toggle(
                ui,
                p,
                icons::Icon::ChevronDown,
                app.local_git.expanded,
                tr("Toggle local working copy panel"),
            )
            .clicked()
            {
                app.local_git.expanded = !app.local_git.expanded;
            }
            if let Some(result) = &app.local_git.result {
                let (message, color) = match result {
                    Ok(message) => (message.clone(), p.success),
                    Err(error) => (error.clone(), p.danger),
                };
                ui.label(RichText::new(message).small().color(color));
            }
        });
    });
    if !app.local_git.expanded {
        return;
    }
    ui.add_space(6.0);
    card(ui, p, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            let label = ui.label(RichText::new(tr("Path")).small().strong().color(p.muted));
            ui.add(
                egui::TextEdit::singleline(&mut app.local_git.path)
                    .hint_text("/path/to/repository")
                    .desired_width(300.0),
            )
            .labelled_by(label.id);
            if ui
                .add_enabled(!app.local_git.busy, subtle_button(p, tr("Inspect")))
                .clicked()
            {
                app.local_git_command(|path| Command::LocalGitInspect {
                    path: path.to_owned(),
                });
            }
            if ui
                .add_enabled(!app.local_git.busy, subtle_button(p, tr("Fetch")))
                .on_hover_text(tr("git fetch --all --prune"))
                .clicked()
            {
                app.local_git_command(|path| Command::LocalGitFetch {
                    path: path.to_owned(),
                });
            }
            let selected_mode = match app.local_git.pull_mode {
                PullMode::FfOnly => tr("Fast-forward only"),
                PullMode::Merge => tr("Merge"),
                PullMode::Rebase => tr("Rebase"),
            };
            egui::ComboBox::new(
                "local_git_pull_mode",
                RichText::new(tr("Pull mode")).small().color(p.muted),
            )
            .selected_text(RichText::new(selected_mode).small().color(p.text))
            .width(120.0)
            .show_ui(ui, |ui| {
                for (mode, label) in [
                    (PullMode::FfOnly, tr("Fast-forward only")),
                    (PullMode::Merge, tr("Merge")),
                    (PullMode::Rebase, tr("Rebase")),
                ] {
                    ui.selectable_value(&mut app.local_git.pull_mode, mode, label);
                }
            });
            if ui
                .add_enabled(!app.local_git.busy, subtle_button(p, tr("Pull")))
                .on_hover_text(tr("git pull with the selected strategy"))
                .clicked()
            {
                let mode = match app.local_git.pull_mode {
                    PullMode::FfOnly => "ff-only",
                    PullMode::Merge => "merge",
                    PullMode::Rebase => "rebase",
                }
                .to_owned();
                app.local_git_command(|path| Command::LocalGitPullMode {
                    path: path.to_owned(),
                    mode: mode.clone(),
                });
            }
            if ui
                .add_enabled(!app.local_git.busy, subtle_button(p, tr("Push")))
                .clicked()
            {
                let remote = if app.local_git.remote.trim().is_empty() {
                    "origin".to_owned()
                } else {
                    app.local_git.remote.trim().to_owned()
                };
                app.local_git_command(|path| Command::LocalGitPush {
                    path: path.to_owned(),
                    remote: remote.clone(),
                });
            }
            let local_path = app.local_git.path.trim().to_owned();
            if ui
                .add_enabled(!local_path.is_empty(), subtle_button(p, tr("Open folder")))
                .on_hover_text(tr("Open the local repository folder"))
                .clicked()
                && let Err(err) = open::that(&local_path)
            {
                app.set_status(tr_fmt!("Could not open folder: {}", err), true);
            }
            if app.local_git.busy {
                ui.spinner();
            }
        });
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if app.local_git.branches.is_empty() {
                let label = ui.label(RichText::new(tr("Branch")).small().strong().color(p.muted));
                ui.add(
                    egui::TextEdit::singleline(&mut app.local_git.branch)
                        .hint_text("main")
                        .desired_width(140.0),
                )
                .labelled_by(label.id);
            } else {
                let branches = app.local_git.branches.clone();
                let current = if app.local_git.branch.trim().is_empty() {
                    branches
                        .iter()
                        .find(|branch| branch.current)
                        .map(|branch| branch.name.clone())
                        .unwrap_or_default()
                } else {
                    app.local_git.branch.trim().to_owned()
                };
                egui::ComboBox::new(
                    "local_git_branch_picker",
                    RichText::new(tr("Branch")).small().strong().color(p.muted),
                )
                .selected_text(RichText::new(&current).small().color(p.text))
                .width(160.0)
                .show_ui(ui, |ui| {
                    for branch in &branches {
                        let text = if branch.current {
                            tr_fmt!("{} (current)", branch.name)
                        } else {
                            branch.name.clone()
                        };
                        if ui.selectable_label(branch.name == current, text).clicked() {
                            app.local_git.branch = branch.name.clone();
                        }
                    }
                });
            }
            if app.local_git.branches_loading {
                ui.spinner();
            }
            if ui
                .add_enabled(
                    !app.local_git.busy && !app.local_git.branch.trim().is_empty(),
                    subtle_button(p, tr("Checkout")),
                )
                .clicked()
            {
                let branch = app.local_git.branch.trim().to_owned();
                app.local_git_command(|path| Command::LocalGitCheckout {
                    path: path.to_owned(),
                    branch: branch.clone(),
                });
            }
            let branch = app.local_git.branch.trim().to_owned();
            let is_current = app
                .local_git
                .info
                .as_ref()
                .is_some_and(|info| info.branch == branch);
            if !branch.is_empty() && !is_current {
                let confirming =
                    app.local_git.confirm_delete_branch.as_deref() == Some(branch.as_str());
                let label = if confirming {
                    tr("Confirm delete")
                } else {
                    tr("Delete branch")
                };
                if ui
                    .add_enabled(
                        !app.local_git.busy,
                        subtle_button(p, RichText::new(label).small().color(p.danger)),
                    )
                    .on_hover_text(tr("Delete this local branch (git branch -d)"))
                    .clicked()
                {
                    if confirming {
                        app.local_git.confirm_delete_branch = None;
                        app.local_git_command(|path| Command::LocalGitDeleteBranch {
                            path: path.to_owned(),
                            branch: branch.clone(),
                        });
                    } else {
                        app.local_git.confirm_delete_branch = Some(branch.clone());
                    }
                }
            }
            if !branch.is_empty() && !is_current {
                if icons::labeled_button(
                    ui,
                    p,
                    icons::Icon::PullRequest,
                    tr("Merge"),
                    tr("Merge the selected branch into the current branch"),
                )
                .clicked()
                {
                    app.local_git_command(|path| Command::LocalGitMerge {
                        path: path.to_owned(),
                        branch: branch.clone(),
                    });
                }
                if icons::labeled_button(
                    ui,
                    p,
                    icons::Icon::Sync,
                    tr("Rebase"),
                    tr("Rebase the current branch onto the selected branch"),
                )
                .clicked()
                {
                    app.local_git_command(|path| Command::LocalGitRebase {
                        path: path.to_owned(),
                        branch: branch.clone(),
                    });
                }
            }
            let label = ui.label(RichText::new(tr("Remote")).small().strong().color(p.muted));
            ui.add(
                egui::TextEdit::singleline(&mut app.local_git.remote)
                    .hint_text("origin")
                    .desired_width(100.0),
            )
            .labelled_by(label.id);
            let label = ui.label(
                RichText::new(tr("New branch"))
                    .small()
                    .strong()
                    .color(p.muted),
            );
            ui.add(
                egui::TextEdit::singleline(&mut app.local_git.new_branch)
                    .hint_text("feature/name")
                    .desired_width(160.0),
            )
            .labelled_by(label.id);
            if ui
                .add_enabled(
                    !app.local_git.busy && !app.local_git.new_branch.trim().is_empty(),
                    subtle_button(p, tr("Create branch")),
                )
                .clicked()
            {
                let branch = app.local_git.new_branch.trim().to_owned();
                app.local_git.new_branch.clear();
                app.local_git_command(|path| Command::LocalGitCreateBranch {
                    path: path.to_owned(),
                    branch: branch.clone(),
                });
            }
        });
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            let label = ui.label(
                RichText::new(tr("Commit message"))
                    .small()
                    .strong()
                    .color(p.muted),
            );
            ui.add(
                egui::TextEdit::singleline(&mut app.local_git.commit_message)
                    .hint_text(tr("Describe your change..."))
                    .desired_width(320.0),
            )
            .labelled_by(label.id);
            let can_commit = !app.local_git.busy && !app.local_git.commit_message.trim().is_empty();
            if ui
                .add_enabled(can_commit, primary_button(p, tr("Commit")))
                .on_hover_text(tr("Stage all changes and commit"))
                .clicked()
            {
                let message = app.local_git.commit_message.trim().to_owned();
                app.local_git.commit_message.clear();
                app.local_git_command(|path| Command::LocalGitCommit {
                    path: path.to_owned(),
                    message: message.clone(),
                });
            }
            let can_push = can_commit && !app.local_git.remote.trim().is_empty();
            if can_push
                && icons::labeled_button(
                    ui,
                    p,
                    icons::Icon::Upload,
                    tr("Commit & push"),
                    tr("Stage all changes, commit and push to the selected remote"),
                )
                .clicked()
            {
                let message = app.local_git.commit_message.trim().to_owned();
                app.local_git.commit_message.clear();
                let remote = app.local_git.remote.trim().to_owned();
                app.local_git_command(|path| Command::LocalGitCommitPush {
                    path: path.to_owned(),
                    message: message.clone(),
                    remote: remote.clone(),
                });
            }
        });
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(tr("Clone")).small().strong().color(p.muted));
            let label = ui.label(RichText::new(tr("URL")).small().color(p.muted));
            ui.add(
                egui::TextEdit::singleline(&mut app.local_git.clone_url)
                    .hint_text("https://github.com/owner/repo.git")
                    .desired_width(300.0),
            )
            .labelled_by(label.id);
            let label = ui.label(RichText::new(tr("Destination")).small().color(p.muted));
            ui.add(
                egui::TextEdit::singleline(&mut app.local_git.clone_dest)
                    .hint_text("/path/to/clone")
                    .desired_width(220.0),
            )
            .labelled_by(label.id);
            let can_clone = !app.local_git.busy
                && !app.local_git.clone_url.trim().is_empty()
                && !app.local_git.clone_dest.trim().is_empty();
            if ui
                .add_enabled(can_clone, subtle_button(p, tr("Clone")))
                .clicked()
            {
                let url = app.local_git.clone_url.trim().to_owned();
                let dest = app.local_git.clone_dest.trim().to_owned();
                app.local_git.busy = true;
                app.local_git.result = None;
                app.local_git.clone_dest_pending = Some(dest.clone());
                app.worker.send(Command::LocalGitClone { url, dest });
            }
        });
        if let Some(info) = &app.local_git.info {
            ui.add_space(4.0);
            let mut summary = tr_fmt!(
                "On branch {} · {} changed file(s) · remotes: {}",
                info.branch,
                info.changed_files,
                if info.remotes.is_empty() {
                    "none".to_owned()
                } else {
                    info.remotes.join(", ")
                }
            );
            if let Some(operation) = &info.operation {
                summary = tr_fmt!("{} · {} in progress", summary, operation);
            }
            if info.conflicts > 0 {
                summary = tr_fmt!("{} · {} conflict(s)", summary, info.conflicts);
            }
            ui.label(RichText::new(summary).small().color(if info.conflicts > 0 {
                p.danger
            } else if info.dirty || info.operation.is_some() {
                p.warning
            } else {
                p.muted
            }));
        }
        if let Some(result) = app.local_git.result.clone() {
            ui.add_space(4.0);
            match result {
                Ok(message) => {
                    ui.label(RichText::new(message).small().color(p.success));
                }
                Err(error) => {
                    status_line(ui, p, &error, true);
                }
            }
        }
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(tr_fmt!("Changed files ({})", app.local_git.changes.len()))
                    .small()
                    .strong()
                    .color(p.muted),
            );
            if app.local_git.changes_loading {
                ui.spinner();
            }
            if ui
                .add_enabled(
                    !app.local_git.diff_loading,
                    subtle_button(p, tr("Diff unstaged")),
                )
                .clicked()
            {
                let path = app.local_git.path.trim().to_owned();
                if !path.is_empty() {
                    app.local_git.diff_file = None;
                    app.local_git.diff_loading = true;
                    app.worker.send(Command::LocalGitDiff {
                        path,
                        staged: false,
                    });
                }
            }
            if ui
                .add_enabled(
                    !app.local_git.diff_loading,
                    subtle_button(p, tr("Diff staged")),
                )
                .clicked()
            {
                let path = app.local_git.path.trim().to_owned();
                if !path.is_empty() {
                    app.local_git.diff_file = None;
                    app.local_git.diff_loading = true;
                    app.worker
                        .send(Command::LocalGitDiff { path, staged: true });
                }
            }
            if ui
                .add_enabled(
                    !app.local_git.busy && !app.local_git.changes.is_empty(),
                    subtle_button(p, tr("Stage all")),
                )
                .clicked()
            {
                app.local_git_command(|path| Command::LocalGitStage {
                    path: path.to_owned(),
                    file: None,
                });
            }
            if ui
                .add_enabled(
                    !app.local_git.busy && !app.local_git.changes.is_empty(),
                    subtle_button(p, tr("Unstage all")),
                )
                .clicked()
            {
                app.local_git_command(|path| Command::LocalGitUnstage {
                    path: path.to_owned(),
                    file: None,
                });
            }
            if app.local_git.changes.is_empty() {
            } else if app.local_git.confirm_discard_all {
                if icons::icon_button(ui, p, icons::Icon::Close, tr("Cancel")).clicked() {
                    app.local_git.confirm_discard_all = false;
                }
                if ui
                    .add_enabled_ui(!app.local_git.busy, |ui| {
                        icons::icon_button_colored(
                            ui,
                            p,
                            icons::Icon::Trash,
                            tr("Confirm discard all"),
                            p.danger,
                        )
                    })
                    .inner
                    .clicked()
                {
                    app.local_git.confirm_discard_all = false;
                    app.local_git_command(|path| Command::LocalGitDiscardAll {
                        path: path.to_owned(),
                    });
                }
            } else if ui
                .add_enabled_ui(!app.local_git.busy, |ui| {
                    icons::icon_button_colored(
                        ui,
                        p,
                        icons::Icon::Trash,
                        tr("Discard all changes"),
                        p.danger,
                    )
                })
                .inner
                .clicked()
            {
                app.local_git.confirm_discard_all = true;
            }
        });
        let changes = app.local_git.changes.clone();
        let operation = app
            .local_git
            .info
            .as_ref()
            .and_then(|info| info.operation.clone());
        let has_conflicts = changes.iter().any(LocalChangedFile::is_conflict);
        if let Some(operation) = operation.as_deref() {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                super::widgets::badge(
                    ui,
                    p,
                    &tr_fmt!("{} in progress", operation),
                    p.gold_soft,
                    p.warning,
                );
                if operation == "merge" {
                    if icons::labeled_button(
                        ui,
                        p,
                        icons::Icon::Play,
                        tr("Continue merge"),
                        tr("Continue the in-progress merge after staging resolved files"),
                    )
                    .clicked()
                    {
                        app.local_git_command(|path| Command::LocalGitMergeContinue {
                            path: path.to_owned(),
                        });
                    }
                    if icons::labeled_button(
                        ui,
                        p,
                        icons::Icon::Close,
                        tr("Abort merge"),
                        tr("Abort the in-progress merge"),
                    )
                    .clicked()
                    {
                        app.local_git_command(|path| Command::LocalGitMergeAbort {
                            path: path.to_owned(),
                        });
                    }
                } else if operation == "rebase" {
                    if icons::labeled_button(
                        ui,
                        p,
                        icons::Icon::Play,
                        tr("Continue rebase"),
                        tr("Continue the in-progress rebase after staging resolved files"),
                    )
                    .clicked()
                    {
                        app.local_git_command(|path| Command::LocalGitRebaseContinue {
                            path: path.to_owned(),
                        });
                    }
                    if icons::labeled_button(
                        ui,
                        p,
                        icons::Icon::Close,
                        tr("Abort rebase"),
                        tr("Abort the in-progress rebase"),
                    )
                    .clicked()
                    {
                        app.local_git_command(|path| Command::LocalGitRebaseAbort {
                            path: path.to_owned(),
                        });
                    }
                }
            });
        }
        if has_conflicts {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(tr(
                        "Conflicts detected. Resolve them in your editor, then stage each resolved file.",
                    ))
                    .small()
                    .color(p.danger),
                );
                if let Some(conflict) = changes.iter().find(|change| change.is_conflict()) {
                    let repo_path = app.local_git.path.trim().to_owned();
                    if !repo_path.is_empty()
                        && icons::labeled_button(
                            ui,
                            p,
                            icons::Icon::External,
                            tr("Open conflict"),
                            tr("Open the first conflicted file in the default editor"),
                        )
                        .clicked()
                    {
                        let full = std::path::Path::new(&repo_path).join(&conflict.path);
                        if let Err(err) = open::that(&full) {
                            app.set_status(tr_fmt!("Could not open file: {}", err), true);
                        }
                    }
                }
            });
        }
        if changes.is_empty() {
            ui.label(
                RichText::new(tr("No local changes in the working tree."))
                    .small()
                    .color(p.muted),
            );
        }
        for change in &changes {
            ui.horizontal_wrapped(|ui| {
                let index = change.index_status.trim();
                let worktree = change.worktree_status.trim();
                let status_text = match (index.is_empty(), worktree.is_empty()) {
                    (false, false) => format!("{index}/{worktree}"),
                    (false, true) => index.to_owned(),
                    (true, false) => worktree.to_owned(),
                    (true, true) => "?".to_owned(),
                };
                if change.is_conflict() {
                    super::widgets::badge(ui, p, &status_text, p.danger_soft, p.danger);
                    super::widgets::badge(ui, p, tr("conflict"), p.danger_soft, p.danger);
                } else {
                    super::widgets::badge(ui, p, &status_text, p.canvas, p.muted);
                }
                if super::widgets::clickable_name(ui, p, &change.path, true)
                    .on_hover_text(tr("Show diff for this file"))
                    .clicked()
                {
                    let path = app.local_git.path.trim().to_owned();
                    if !path.is_empty() {
                        let staged = !index.is_empty() && worktree.is_empty();
                        app.local_git.diff_file = Some(change.path.clone());
                        app.local_git.diff_loading = true;
                        app.worker.send(Command::LocalGitDiff { path, staged });
                    }
                }
                if icons::icon_button(
                    ui,
                    p,
                    icons::Icon::External,
                    tr("Open file in the default editor"),
                )
                .clicked()
                {
                    let repo_path = app.local_git.path.trim();
                    if !repo_path.is_empty() {
                        let full = std::path::Path::new(repo_path).join(&change.path);
                        if let Err(err) = open::that(&full) {
                            app.set_status(tr_fmt!("Could not open file: {}", err), true);
                        }
                    }
                }
                let can_stage = !worktree.is_empty()
                    || change.index_status == "?"
                    || change.worktree_status == "?";
                if can_stage
                    && ui
                        .add_enabled(!app.local_git.busy, subtle_button(p, tr("Stage")))
                        .clicked()
                {
                    let file = change.path.clone();
                    app.local_git_command(|path| Command::LocalGitStage {
                        path: path.to_owned(),
                        file: Some(file.clone()),
                    });
                }
                if !index.is_empty()
                    && index != "?"
                    && ui
                        .add_enabled(!app.local_git.busy, subtle_button(p, tr("Unstage")))
                        .clicked()
                {
                    let file = change.path.clone();
                    app.local_git_command(|path| Command::LocalGitUnstage {
                        path: path.to_owned(),
                        file: Some(file.clone()),
                    });
                }
                let can_discard = !change.is_conflict()
                    && (!worktree.is_empty() && worktree != "?" || change.is_untracked());
                if can_discard {
                    let confirming =
                        app.local_git.confirm_discard.as_deref() == Some(change.path.as_str());
                    let label = if confirming {
                        tr("Confirm discard")
                    } else {
                        tr("Discard")
                    };
                    if ui
                        .add_enabled(!app.local_git.busy, subtle_button(p, label))
                        .on_hover_text(tr(
                            "Discard worktree changes for this file (cannot be undone)",
                        ))
                        .clicked()
                    {
                        if confirming {
                            let file = change.path.clone();
                            let untracked = change.is_untracked();
                            app.local_git.confirm_discard = None;
                            app.local_git_command(|path| Command::LocalGitDiscard {
                                path: path.to_owned(),
                                file: file.clone(),
                                untracked,
                            });
                        } else {
                            app.local_git.confirm_discard = Some(change.path.clone());
                        }
                    }
                }
            });
        }
        if let Some((title, text)) = app.local_git.diff.clone() {
            let diff_file = app.local_git.diff_file.clone();
            let diff_staged = app.local_git.diff_staged;
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(&title).small().strong().color(p.muted));
                if icons::icon_button(ui, p, icons::Icon::Close, tr("Close")).clicked() {
                    app.local_git.diff = None;
                    app.local_git.diff_file = None;
                }
            });
            let (header, hunks) = if diff_file.is_some() && !diff_staged {
                crate::git::split_diff_hunks(&text)
            } else {
                (text.clone(), Vec::new())
            };
            egui::Frame::default()
                .fill(p.field_bg)
                .stroke(egui::Stroke::new(1.0, p.border))
                .corner_radius(8.0)
                .inner_margin(egui::Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_max_width(ui.available_width());
                    if !header.trim().is_empty() {
                        ui.add(
                            egui::Label::new(
                                RichText::new(header.trim_end())
                                    .monospace()
                                    .small()
                                    .color(p.muted),
                            )
                            .selectable(true),
                        );
                    }
                    if hunks.is_empty() && header.trim().is_empty() {
                        ui.add(
                            egui::Label::new(RichText::new(text).monospace().small().color(p.text))
                                .selectable(true),
                        );
                    }
                    egui::ScrollArea::both()
                        .id_salt("local_git_diff")
                        .max_height(320.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            for (index, hunk) in hunks.iter().enumerate() {
                                ui.horizontal(|ui| {
                                    let first = hunk.lines().next().unwrap_or_default();
                                    ui.label(
                                        RichText::new(first)
                                            .monospace()
                                            .small()
                                            .color(p.brand_strong),
                                    );
                                    if let Some(file) = &diff_file
                                        && icons::labeled_button(
                                            ui,
                                            p,
                                            icons::Icon::Plus,
                                            tr("Stage hunk"),
                                            tr("Stage only this hunk of the file"),
                                        )
                                        .clicked()
                                    {
                                        let file = file.clone();
                                        app.local_git_command(|path| Command::LocalGitStageHunk {
                                            path: path.to_owned(),
                                            file: file.clone(),
                                            hunk_index: index,
                                        });
                                    }
                                });
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(hunk.trim_end())
                                            .monospace()
                                            .small()
                                            .color(p.text),
                                    )
                                    .selectable(true),
                                );
                                ui.add_space(4.0);
                            }
                        });
                });
        }
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(tr("Recent commits"))
                    .small()
                    .strong()
                    .color(p.muted),
            );
            if app.local_git.commits_loading {
                ui.spinner();
            }
            if ui
                .add_enabled(!app.local_git.busy, subtle_button(p, tr("Refresh")))
                .clicked()
            {
                app.request_local_git_log();
            }
        });
        let commits = app.local_git.commits.clone();
        if commits.is_empty() {
            ui.label(
                RichText::new(tr("No commits in this repository yet."))
                    .small()
                    .color(p.muted),
            );
        }
        for commit in &commits {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(&commit.sha)
                        .monospace()
                        .small()
                        .color(p.brand_strong),
                );
                if super::widgets::clickable_name(ui, p, &commit.summary, false)
                    .on_hover_text(tr("Show local commit diff"))
                    .clicked()
                {
                    let path = app.local_git.path.trim().to_owned();
                    if !path.is_empty() {
                        app.local_git.commit_diff_loading = true;
                        app.worker.send(Command::LocalGitShowCommit {
                            path,
                            sha: commit.sha.clone(),
                        });
                    }
                }
                ui.label(
                    RichText::new(tr_fmt!("by {}", commit.author))
                        .small()
                        .color(p.muted),
                );
                if let Some(date) = commit.date {
                    ui.label(
                        RichText::new(date.format("%Y-%m-%d").to_string())
                            .small()
                            .color(p.muted),
                    );
                }
                if app.local_git.commit_diff_loading {
                    ui.spinner();
                }
            });
        }
        if !commits.is_empty()
            && commits.len() >= app.local_git.log_limit
            && ui
                .add_enabled(
                    !app.local_git.busy && !app.local_git.commits_loading,
                    subtle_button(p, tr("Load more commits")),
                )
                .clicked()
        {
            app.local_git.log_limit = app.local_git.log_limit.saturating_add(20);
            app.request_local_git_log();
        }
        if let Some((sha, text)) = app.local_git.selected_commit.clone() {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(tr_fmt!("Local commit {}", sha))
                        .small()
                        .strong()
                        .color(p.muted),
                );
                if icons::icon_button(ui, p, icons::Icon::Close, tr("Close")).clicked() {
                    app.local_git.selected_commit = None;
                }
            });
            egui::Frame::default()
                .fill(p.field_bg)
                .stroke(egui::Stroke::new(1.0, p.border))
                .corner_radius(8.0)
                .inner_margin(egui::Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_max_width(ui.available_width());
                    egui::ScrollArea::both()
                        .id_salt("local_git_commit_diff")
                        .max_height(320.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(text).monospace().small().color(p.text),
                                )
                                .selectable(true),
                            );
                        });
                });
        }
    });
}
