//! Local working copy panel: inspect, pull, checkout, commit and push via git.

use super::JigitApp;
use super::widgets::{card, section_title, status_line};
use crate::git::LocalRepoInfo;
use crate::i18n::tr;
use crate::theme::{Palette, primary_button, subtle_button};
use crate::tr_fmt;
use crate::worker::Command;
use egui::RichText;

#[derive(Default)]
pub struct LocalGitState {
    pub path: String,
    pub remote: String,
    pub branch: String,
    pub commit_message: String,
    pub busy: bool,
    pub info: Option<LocalRepoInfo>,
    pub result: Option<Result<String, String>>,
}

impl LocalGitState {
    pub fn new(path: String) -> Self {
        Self {
            path,
            remote: "origin".into(),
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
        if let Some(info) = info {
            if self.local_git.branch.trim().is_empty() {
                self.local_git.branch = info.branch.clone();
            }
            self.local_git.info = Some(info);
        }
        match &result {
            Ok(message) => self.set_status(message.clone(), false),
            Err(err) => self.set_status(format!("Local git: {err}"), true),
        }
        self.local_git.result = Some(result);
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
        self.config.ui.local_git_path = path.clone();
        self.save_config();
        self.worker.send(command(&path));
    }
}

pub fn show(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette) {
    ui.add_space(12.0);
    section_title(
        ui,
        p,
        tr("Local working copy"),
        Some(tr("inspect, pull, checkout, commit and push with git")),
    );
    ui.add_space(6.0);
    card(ui, p, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            let label = ui.label(RichText::new(tr("Path")).small().strong().color(p.muted));
            ui.add(
                egui::TextEdit::singleline(&mut app.local_git.path)
                    .hint_text("/path/to/repository")
                    .desired_width(360.0),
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
                .add_enabled(!app.local_git.busy, subtle_button(p, tr("Pull")))
                .on_hover_text(tr("git pull --ff-only"))
                .clicked()
            {
                app.local_git_command(|path| Command::LocalGitPull {
                    path: path.to_owned(),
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
            if app.local_git.busy {
                ui.spinner();
            }
        });
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            let label = ui.label(RichText::new(tr("Branch")).small().strong().color(p.muted));
            ui.add(
                egui::TextEdit::singleline(&mut app.local_git.branch)
                    .hint_text("main")
                    .desired_width(150.0),
            )
            .labelled_by(label.id);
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
            let label = ui.label(RichText::new(tr("Remote")).small().strong().color(p.muted));
            ui.add(
                egui::TextEdit::singleline(&mut app.local_git.remote)
                    .hint_text("origin")
                    .desired_width(110.0),
            )
            .labelled_by(label.id);
            let label = ui.label(
                RichText::new(tr("Commit message"))
                    .small()
                    .strong()
                    .color(p.muted),
            );
            ui.add(
                egui::TextEdit::singleline(&mut app.local_git.commit_message)
                    .hint_text(tr("Describe your change..."))
                    .desired_width(300.0),
            )
            .labelled_by(label.id);
            if ui
                .add_enabled(
                    !app.local_git.busy && !app.local_git.commit_message.trim().is_empty(),
                    primary_button(p, tr("Commit")),
                )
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
        });
        if let Some(info) = &app.local_git.info {
            ui.add_space(4.0);
            ui.label(
                RichText::new(tr_fmt!(
                    "On branch {} · {} changed file(s) · remotes: {}",
                    info.branch,
                    info.changed_files,
                    if info.remotes.is_empty() {
                        "none".to_owned()
                    } else {
                        info.remotes.join(", ")
                    }
                ))
                .small()
                .color(if info.dirty { p.warning } else { p.muted }),
            );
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
    });
}
