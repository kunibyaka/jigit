//! Account management and registered forge adapters.

use super::JigitApp;
use super::icons;
use super::widgets::{badge, card};
use crate::i18n::tr;
use crate::model::ForgeKind;
use crate::theme::{Palette, primary_button, subtle_button};
use crate::tr_fmt;
use crate::worker::Command;
use egui::RichText;
use std::collections::HashMap;

#[derive(Clone, Debug)]
pub struct AccountForm {
    pub forge: ForgeKind,
    pub host: String,
    pub token: String,
    pub token_visible: bool,
    pub oauth_client_id: String,
    pub oauth_redirect_port: String,
    pub oauth_pending: bool,
    pub device_code: Option<crate::oauth::DeviceCodeInfo>,
    pub oauth_url: Option<String>,
    pub add_open: bool,
    pub checking: Vec<String>,
    pub check_errors: HashMap<String, String>,
}

impl Default for AccountForm {
    fn default() -> Self {
        Self {
            forge: ForgeKind::GITHUB.into(),
            host: "github.com".into(),
            token: String::new(),
            token_visible: false,
            oauth_client_id: String::new(),
            oauth_redirect_port: "53682".into(),
            oauth_pending: false,
            device_code: None,
            oauth_url: None,
            add_open: false,
            checking: Vec::new(),
            check_errors: HashMap::new(),
        }
    }
}

pub fn show(app: &mut JigitApp, ui: &mut egui::Ui, p: &Palette) {
    let kinds = app.registry.kinds();
    ui.label(RichText::new(tr("Accounts")).heading().color(p.text));
    ui.label(
        RichText::new(tr(
            "Tokens are stored in your OS keyring, never in accounts.json.",
        ))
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
            Some(&tr_fmt!("{} account(s)", accounts.len())),
        );
        ui.add_space(6.0);
        if accounts.is_empty() {
            ui.label(RichText::new(tr("No personal access tokens configured yet.")).color(p.muted));
        }
        for (idx, account) in accounts.iter().enumerate() {
            if idx > 0 {
                ui.separator();
            }
            let checking = app.account_form.checking.contains(&account.id);
            let check_error = app.account_form.check_errors.get(&account.id).cloned();
            ui.horizontal(|ui| {
                app.ensure_avatar(account.avatar_url.as_deref());
                let texture = app.avatar_texture(account.avatar_url.as_deref());
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(34.0, 34.0), egui::Sense::hover());
                super::avatars::paint_avatar(
                    ui,
                    rect,
                    p,
                    &account.initials(),
                    &account.forge,
                    texture.as_ref(),
                    7.0,
                    13.0,
                );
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
                        RichText::new(tr_fmt!("@{} · {}", account.username, account.host))
                            .small()
                            .color(p.muted),
                    );
                    if !account.token_scopes.is_empty() {
                        let missing = missing_token_scopes(account);
                        let text = if missing.is_empty() {
                            tr_fmt!("Scopes: {}", account.token_scopes.join(", "))
                        } else {
                            tr_fmt!(
                                "Scopes: {} · missing: {}",
                                account.token_scopes.join(", "),
                                missing.join(", ")
                            )
                        };
                        ui.label(RichText::new(text).small().color(if missing.is_empty() {
                            p.muted
                        } else {
                            p.warning
                        }));
                    }
                    if let Some(expires) = account.oauth_expires_at {
                        ui.label(
                            RichText::new(tr_fmt!(
                                "OAuth token expires {}",
                                expires.format("%Y-%m-%d %H:%M UTC")
                            ))
                            .small()
                            .color(p.muted),
                        );
                    }
                    if let Some(error) = &check_error {
                        ui.label(
                            RichText::new(tr_fmt!("Token check failed: {}", error))
                                .small()
                                .color(p.danger),
                        );
                    }
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icons::icon_button_colored(
                        ui,
                        p,
                        icons::Icon::Trash,
                        tr("Remove account"),
                        p.danger,
                    )
                    .clicked()
                    {
                        app.remove_account(&account.id);
                    }
                    if icons::icon_button(ui, p, icons::Icon::Refresh, tr("Refresh account"))
                        .clicked()
                    {
                        app.refresh_account(account);
                    }
                    if checking {
                        ui.spinner();
                    } else if icons::icon_button(
                        ui,
                        p,
                        icons::Icon::Check,
                        tr("Check token and refresh scopes"),
                    )
                    .clicked()
                    {
                        app.account_form.checking.push(account.id.clone());
                        app.account_form.check_errors.remove(&account.id);
                        app.worker.send(Command::RecheckAccount {
                            account: account.clone(),
                        });
                        app.set_status(tr("Checking token..."), false);
                    }
                });
            });
        }
        if app.config.demo_enabled {
            ui.separator();
            ui.horizontal(|ui| {
                badge(ui, p, tr("DEMO"), p.gold_soft, p.warning);
                ui.label(
                    RichText::new(tr(
                        "Offline sample workspace with GitHub + Codeberg accounts",
                    ))
                    .small()
                    .color(p.muted),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(subtle_button(p, tr("Unload demo"))).clicked() {
                        app.disable_demo();
                    }
                });
            });
        }
    });
    ui.add_space(10.0);

    if !app.account_form.add_open {
        if icons::labeled_button(
            ui,
            p,
            icons::Icon::Plus,
            tr("Add account"),
            tr("Connect another forge account"),
        )
        .clicked()
        {
            app.account_form.add_open = true;
        }
        ui.add_space(10.0);
    } else {
        // Add account form.
        card(ui, p, |ui| {
            ui.horizontal(|ui| {
                super::widgets::section_title(ui, p, tr("Add an account"), None);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icons::icon_button(ui, p, icons::Icon::Close, tr("Cancel")).clicked() {
                        app.account_form.add_open = false;
                    }
                });
            });
            ui.add_space(6.0);

            let previous_forge = app.account_form.forge.clone();
            let previous_default_host = app.adapter_default_host().to_owned();
            let current_label = app.adapter_label(&app.account_form.forge);
            ui.horizontal(|ui| {
                egui::ComboBox::new(
                    "account_forge",
                    RichText::new(tr("Forge")).small().strong().color(p.muted),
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
            if app.account_form.forge != previous_forge {
                let host = app.account_form.host.trim();
                if host.is_empty() || host == previous_default_host {
                    app.account_form.host = app.adapter_default_host().to_owned();
                }
                app.account_form.oauth_pending = false;
                app.account_form.device_code = None;
                app.account_form.oauth_url = None;
            }

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let label = ui.label(RichText::new(tr("Host")).small().strong().color(p.muted));
                ui.text_edit_singleline(&mut app.account_form.host)
                    .labelled_by(label.id);
            });
            let normalized_host =
                crate::forge::normalize_host(&app.account_form.host, app.adapter_default_host());
            let mismatch =
                app.host_belongs_to_other_forge(&app.account_form.forge, &normalized_host);
            if let Some(other) = &mismatch {
                let other_label = app.adapter_label(other);
                let selected_label = app.adapter_label(&app.account_form.forge);
                ui.label(
                RichText::new(format!(
                    "{normalized_host} belongs to the {other_label} adapter, not {selected_label}. \
                     Select {other_label} as Forge or change Host."
                ))
                .small()
                .color(p.danger),
            );
            }

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let label = ui.label(RichText::new(tr("Token")).small().strong().color(p.muted));
                let mut edit = egui::TextEdit::singleline(&mut app.account_form.token)
                    .password(!app.account_form.token_visible)
                    .hint_text(tr("ghp_… or a Codeberg token"));
                edit = edit.desired_width(ui.available_width() - 90.0);
                ui.add(edit).labelled_by(label.id);
                ui.checkbox(&mut app.account_form.token_visible, "Show");
            });

            ui.add_space(6.0);
            ui.label(
            RichText::new(
                "GitHub: classic PAT with repo, read:user and notifications (fine-grained PATs work for repos/issues/PRs but GitHub does not allow them to read notifications). \
                 Codeberg: token with read:user, read:repository, read:notification and write scopes.",
            )
            .small()
            .color(p.muted),
        );
            ui.add_space(8.0);

            let ready = !app.account_form.token.trim().is_empty() && mismatch.is_none();
            if ui
                .add_enabled(ready, primary_button(p, tr("Verify & save")))
                .clicked()
            {
                app.verify_account_form();
            }

            let caps = app.adapter_capabilities(&app.account_form.forge.clone());
            if caps.oauth_device_flow || caps.oauth_pkce {
                ui.add_space(12.0);
                ui.separator();
                ui.add_space(8.0);
                ui.label(
                    RichText::new(tr("Or sign in through the browser"))
                        .strong()
                        .color(p.text),
                );
                ui.label(
                    RichText::new(
                        "Register an OAuth app with the forge and paste its client ID. \
                     No client secret is required or stored.",
                    )
                    .small()
                    .color(p.muted),
                );
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let label = ui.label(
                        RichText::new(tr("OAuth client ID"))
                            .small()
                            .strong()
                            .color(p.muted),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut app.account_form.oauth_client_id)
                            .hint_text(tr("client ID from your OAuth app"))
                            .desired_width(320.0),
                    )
                    .labelled_by(label.id);
                });
                if caps.oauth_pkce {
                    ui.horizontal(|ui| {
                        let label = ui.label(
                            RichText::new(tr("Loopback redirect port"))
                                .small()
                                .strong()
                                .color(p.muted),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut app.account_form.oauth_redirect_port)
                                .desired_width(90.0),
                        )
                        .labelled_by(label.id);
                    });
                    let port_valid = app
                        .account_form
                        .oauth_redirect_port
                        .trim()
                        .parse::<u16>()
                        .is_ok_and(|port| port > 0);
                    if port_valid {
                        ui.label(
                            RichText::new(tr_fmt!(
                                "Register redirect URI: http://127.0.0.1:{}/callback",
                                app.account_form.oauth_redirect_port.trim()
                            ))
                            .small()
                            .color(p.muted),
                        );
                    } else {
                        ui.label(
                            RichText::new(tr("Enter a port between 1 and 65535."))
                                .small()
                                .color(p.danger),
                        );
                    }
                }
                ui.add_space(6.0);

                let client_ready = !app.account_form.oauth_client_id.trim().is_empty();
                if caps.oauth_device_flow {
                    let waiting =
                        app.account_form.oauth_pending && app.account_form.device_code.is_some();
                    let label = if waiting {
                        "Waiting for authorization..."
                    } else {
                        "Sign in with device code"
                    };
                    if ui
                        .add_enabled(
                            client_ready && !app.account_form.oauth_pending,
                            primary_button(p, label),
                        )
                        .clicked()
                    {
                        let client_id = app.account_form.oauth_client_id.trim().to_owned();
                        if let Some(host) = app.form_host_or_status() {
                            app.account_form.host = host.clone();
                            app.account_form.oauth_pending = true;
                            app.account_form.device_code = None;
                            app.account_form.oauth_url = None;
                            app.worker
                                .send(Command::GithubDeviceLogin { client_id, host });
                            app.set_status(tr("Requesting device code..."), false);
                        }
                    }
                    if let Some(info) = &app.account_form.device_code {
                        let info = info.clone();
                        ui.add_space(8.0);
                        egui::Frame::default()
                            .fill(p.brand_soft)
                            .corner_radius(5.0)
                            .inner_margin(egui::Margin::symmetric(12, 10))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(tr("Enter this code on GitHub:"))
                                        .small()
                                        .color(p.brand_strong),
                                );
                                ui.label(
                                    RichText::new(&info.user_code)
                                        .heading()
                                        .strong()
                                        .color(p.brand_strong),
                                );
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(&info.verification_uri)
                                            .small()
                                            .color(p.brand_strong),
                                    );
                                    if ui.button(tr("Open page")).clicked() {
                                        let _ = open::that(&info.verification_uri);
                                    }
                                });
                                ui.label(
                                    RichText::new(tr("Waiting for authorization..."))
                                        .small()
                                        .color(p.muted),
                                );
                            });
                    }
                }

                if caps.oauth_pkce {
                    let port = app
                        .account_form
                        .oauth_redirect_port
                        .trim()
                        .parse::<u16>()
                        .ok()
                        .filter(|port| *port > 0);
                    let waiting =
                        app.account_form.oauth_pending && app.account_form.oauth_url.is_some();
                    let label = if waiting {
                        "Waiting for browser..."
                    } else {
                        "Sign in through browser"
                    };
                    if ui
                        .add_enabled(
                            client_ready && port.is_some() && !app.account_form.oauth_pending,
                            primary_button(p, label),
                        )
                        .clicked()
                        && let Some(port) = port
                    {
                        let client_id = app.account_form.oauth_client_id.trim().to_owned();
                        if let Some(host) = app.form_host_or_status() {
                            app.account_form.host = host.clone();
                            app.account_form.oauth_pending = true;
                            app.account_form.device_code = None;
                            app.account_form.oauth_url = None;
                            app.worker.send(Command::ForgejoPkceLogin {
                                client_id,
                                host,
                                port,
                            });
                            app.set_status(tr("Waiting for browser authorization..."), false);
                        }
                    }
                    if let Some(url) = app.account_form.oauth_url.clone() {
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if ui.add(subtle_button(p, tr("Open browser again"))).clicked() {
                                let _ = open::that(&url);
                            }
                            ui.label(
                                RichText::new(tr(
                                    "Finish authorization in the browser, then return here.",
                                ))
                                .small()
                                .color(p.muted),
                            );
                        });
                        ui.label(RichText::new(&url).small().color(p.brand_strong));
                    }
                }
            }

            ui.add_space(10.0);
            if !app.config.demo_enabled
                && ui
                    .add(subtle_button(p, tr("Load demo workspace")))
                    .clicked()
            {
                app.enable_demo();
            }
        });
    }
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
                        RichText::new(tr_fmt!(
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
            RichText::new(tr(
                "New backends implement ForgeAdapter and register with ForgeRegistry.",
            ))
            .small()
            .color(p.muted),
        );
    });
}

impl JigitApp {
    /// Normalized host for the current form, or `None` after showing a clear
    /// status error when the host belongs to a different adapter.
    fn form_host_or_status(&mut self) -> Option<String> {
        let host =
            crate::forge::normalize_host(&self.account_form.host, self.adapter_default_host());
        if let Some(owner) = self.host_belongs_to_other_forge(&self.account_form.forge, &host) {
            let owner_label = self.adapter_label(&owner);
            let selected = self.adapter_label(&self.account_form.forge);
            self.set_status(
                format!(
                    "Host {host} belongs to the {owner_label} adapter, not {selected}. \
                     Select {owner_label} as Forge or change Host."
                ),
                true,
            );
            return None;
        }
        Some(host)
    }

    pub fn verify_account_form(&mut self) {
        let Some(host) = self.form_host_or_status() else {
            return;
        };
        self.account_form.host = host.clone();
        let forge = self.account_form.forge.clone();
        let token = self.account_form.token.trim().to_owned();
        self.worker
            .send(Command::VerifyAccount { forge, host, token });
        self.set_status(tr("Verifying token..."), false);
    }
}

fn yes(value: bool) -> &'static str {
    if value { "yes" } else { "no" }
}

/// Human-readable scopes required for full functionality that a GitHub token
/// does not currently advertise. Empty when the token is fine-grained (scopes
/// unknown) or has everything.
fn missing_token_scopes(account: &crate::model::Account) -> Vec<&'static str> {
    if account.forge != crate::model::ForgeKind::GITHUB || account.token_scopes.is_empty() {
        return Vec::new();
    }
    let has = |scope: &str| {
        account
            .token_scopes
            .iter()
            .any(|value| value.eq_ignore_ascii_case(scope))
    };
    let mut missing = Vec::new();
    if !has("repo") && !has("public_repo") {
        missing.push("repo");
    }
    if !has("read:user") && !has("user") {
        missing.push("read:user");
    }
    if !has("notifications") {
        missing.push("notifications");
    }
    missing
}
