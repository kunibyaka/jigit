//! Account management and registered forge adapters.

use super::JigitApp;
use super::widgets::{avatar, badge, card};
use crate::model::ForgeKind;
use crate::theme::{Palette, primary_button, subtle_button};
use crate::worker::Command;
use egui::RichText;

#[derive(Clone, Debug)]
pub struct AccountForm {
    pub forge: ForgeKind,
    pub host: String,
    pub token: String,
    pub token_visible: bool,
}

impl Default for AccountForm {
    fn default() -> Self {
        Self {
            forge: ForgeKind::GITHUB.into(),
            host: "github.com".into(),
            token: String::new(),
            token_visible: false,
        }
    }
}

pub fn show(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette) {
    let kinds = app.registry.kinds();
    ui.label(RichText::new("Accounts").heading().color(p.text));
    ui.label(
        RichText::new("Tokens are stored in your OS keyring, never in accounts.json.")
            .color(p.muted),
    );
    ui.add_space(10.0);

    // Connected accounts.
    let accounts = app.config.accounts.clone();
    card(ui, p, |ui| {
        super::widgets::section_title(
            ui,
            p,
            "Connected",
            Some(&format!("{} account(s)", accounts.len())),
        );
        ui.add_space(6.0);
        if accounts.is_empty() {
            ui.label(RichText::new("No personal access tokens configured yet.").color(p.muted));
        }
        for (idx, account) in accounts.iter().enumerate() {
            if idx > 0 {
                ui.separator();
            }
            ui.horizontal(|ui| {
                avatar(ui, p, &account.initials(), &account.forge);
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(account.label()).strong().color(p.text));
                        badge(
                            ui,
                            p,
                            &app.adapter_label(&account.forge),
                            p.brand_soft,
                            p.brand_strong,
                        );
                    });
                    ui.label(
                        RichText::new(format!("@{} · {}", account.username, account.host))
                            .small()
                            .color(p.muted),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .button(RichText::new("Remove").small().color(p.danger))
                        .clicked()
                    {
                        app.remove_account(&account.id);
                    }
                    if ui
                        .button(RichText::new("Refresh").small().color(p.brand_strong))
                        .clicked()
                    {
                        app.refresh_account(account);
                    }
                });
            });
        }
        if app.config.demo_enabled {
            ui.separator();
            ui.horizontal(|ui| {
                badge(ui, p, "DEMO", p.gold_soft, p.warning);
                ui.label(
                    RichText::new("Offline sample workspace with GitHub + Codeberg accounts")
                        .small()
                        .color(p.muted),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(subtle_button(p, "Unload demo")).clicked() {
                        app.disable_demo();
                    }
                });
            });
        }
    });
    ui.add_space(14.0);

    // Add account form.
    card(ui, p, |ui| {
        super::widgets::section_title(ui, p, "Add an account", Some("personal access token"));
        ui.add_space(6.0);

        let current_label = app.adapter_label(&app.account_form.forge);
        ui.horizontal(|ui| {
            egui::ComboBox::new(
                "account_forge",
                RichText::new("Forge").small().strong().color(p.muted),
            )
            .selected_text(current_label)
            .show_ui(ui, |ui| {
                for kind in &kinds {
                    let label = app.adapter_label(&ForgeKind::new(kind.clone()));
                    ui.selectable_value(
                        &mut app.account_form.forge,
                        ForgeKind::new(kind.clone()),
                        label,
                    );
                }
            });
        });

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let label = ui.label(RichText::new("Host").small().strong().color(p.muted));
            ui.text_edit_singleline(&mut app.account_form.host)
                .labelled_by(label.id);
        });

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let label = ui.label(RichText::new("Token").small().strong().color(p.muted));
            let mut edit = egui::TextEdit::singleline(&mut app.account_form.token)
                .password(!app.account_form.token_visible)
                .hint_text("ghp_… or a Codeberg token");
            edit = edit.desired_width(ui.available_width() - 90.0);
            ui.add(edit).labelled_by(label.id);
            ui.checkbox(&mut app.account_form.token_visible, "Show");
        });

        ui.add_space(6.0);
        ui.label(
            RichText::new(
                "GitHub: fine-grained PAT with metadata, issues and pull requests access. \
                 Codeberg: token with read:user, read:repository, read:notification and write scopes.",
            )
            .small()
            .color(p.muted),
        );
        ui.add_space(8.0);

        let ready = !app.account_form.token.trim().is_empty();
        if ui
            .add_enabled(ready, primary_button(p, "Verify & save"))
            .clicked()
        {
            let host =
                crate::forge::normalize_host(&app.account_form.host, app.adapter_default_host());
            app.account_form.host = host.clone();
            app.worker.send(Command::VerifyAccount {
                forge: app.account_form.forge.clone(),
                host,
                token: app.account_form.token.trim().to_owned(),
            });
            app.set_status("Verifying token...", false);
        }
        if !app.config.demo_enabled && ui.add(subtle_button(p, "Load demo workspace")).clicked() {
            app.enable_demo();
        }
    });
    ui.add_space(14.0);

    // Registered adapters: the extension point for future forges.
    card(ui, p, |ui| {
        super::widgets::section_title(
            ui,
            p,
            "Registered adapters",
            Some("pluggable backend layer"),
        );
        ui.add_space(6.0);
        for kind in &kinds {
            let kind = ForgeKind::new(kind.clone());
            let caps = app.adapter_capabilities(&kind);
            ui.horizontal(|ui| {
                super::widgets::forge_dot(ui, p, &kind);
                ui.label(
                    RichText::new(app.adapter_label(&kind))
                        .strong()
                        .color(p.text),
                );
                ui.label(RichText::new(kind.as_str()).small().color(p.muted));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let oauth = if caps.oauth_device_flow {
                        "device flow"
                    } else if caps.oauth_pkce {
                        "PKCE"
                    } else {
                        "token only"
                    };
                    ui.label(
                        RichText::new(format!(
                            "notifications: {} · issues: {} · PRs: {} · OAuth: {oauth}",
                            yes(caps.notifications),
                            yes(caps.create_issue),
                            yes(caps.create_pull_request),
                        ))
                        .small()
                        .color(p.muted),
                    );
                });
            });
        }
        ui.add_space(4.0);
        ui.label(
            RichText::new("New backends implement ForgeAdapter and register with ForgeRegistry.")
                .small()
                .color(p.muted),
        );
    });
}

fn yes(value: bool) -> &'static str {
    if value { "yes" } else { "no" }
}
