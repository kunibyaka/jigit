//! Async bridge between the egui UI thread and forge HTTP / keyring calls.
//!
//! UI code only sends [`Command`] values and drains [`Event`] values; no
//! blocking network or keyring I/O ever happens inside `eframe::App::ui`.

use crate::forge::{ForgeError, ForgeRegistry, http_client};
use crate::model::{Account, ForgeKind, Issue, PullRequest, Workspace};
use crate::storage::TokenStore;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

#[derive(Debug)]
pub enum Command {
    VerifyAccount {
        forge: ForgeKind,
        host: String,
        token: String,
    },
    LoadWorkspace {
        account: Account,
    },
    CreateIssue {
        account: Account,
        repo: String,
        title: String,
        body: String,
    },
    CreatePullRequest {
        account: Account,
        repo: String,
        title: String,
        body: String,
        head: String,
        base: String,
        draft: bool,
    },
    MarkNotificationRead {
        account: Account,
        notification_id: String,
    },
    DeleteAccount {
        account_id: String,
    },
}

#[derive(Debug)]
pub enum Event {
    AccountVerified(Result<Account, String>),
    WorkspaceLoaded {
        account_id: String,
        result: Result<Workspace, String>,
    },
    IssueCreated(Result<Issue, String>),
    PullRequestCreated(Result<PullRequest, String>),
    NotificationMarked {
        account_id: String,
        notification_id: String,
        result: Result<(), String>,
    },
    AccountDeleted {
        account_id: String,
        result: Result<(), String>,
    },
}

pub struct Worker {
    tx: Sender<Command>,
    rx: Receiver<Event>,
}

impl Worker {
    pub fn spawn(registry: ForgeRegistry) -> Self {
        let (tx, cmd_rx) = mpsc::channel::<Command>();
        let (event_tx, rx) = mpsc::channel::<Event>();

        thread::Builder::new()
            .name("jigit-worker".into())
            .spawn(move || {
                let runtime = match tokio::runtime::Builder::new_multi_thread()
                    .enable_all()
                    .build()
                {
                    Ok(rt) => rt,
                    Err(err) => {
                        eprintln!("jigit: failed to start async runtime: {err}");
                        return;
                    }
                };
                let tokens = TokenStore::new();

                for command in cmd_rx {
                    let event = runtime.block_on(handle(command, &registry, &tokens));
                    if event_tx.send(event).is_err() {
                        break;
                    }
                }
            })
            .expect("spawn jigit worker thread");

        Self { tx, rx }
    }

    pub fn send(&self, command: Command) {
        let _ = self.tx.send(command);
    }

    pub fn drain(&self) -> Vec<Event> {
        self.rx.try_iter().collect()
    }
}

fn token_for(tokens: &TokenStore, account_id: &str) -> Result<String, ForgeError> {
    tokens.get(account_id).ok_or_else(|| {
        ForgeError::Unsupported("token not found in keyring for this account".to_owned())
    })
}

async fn handle(command: Command, registry: &ForgeRegistry, tokens: &TokenStore) -> Event {
    let http = match http_client() {
        Ok(client) => client,
        Err(err) => return error_for(command, err.to_string()),
    };

    match command {
        Command::VerifyAccount { forge, host, token } => {
            let result = async {
                let adapter = registry.adapter_for(&forge)?;
                let user = adapter.verify(&http, &host, &token).await?;
                let account = Account::from_remote(forge, host, user);
                tokens
                    .set(&account.id, &token)
                    .map_err(|e| ForgeError::Unsupported(format!("token storage failed: {e}")))?;
                Ok::<_, ForgeError>(account)
            }
            .await;
            Event::AccountVerified(result.map_err(|e| e.to_string()))
        }
        Command::LoadWorkspace { account } => {
            let result = async {
                let token = token_for(tokens, &account.id)?;
                let adapter = registry.adapter_for(&account.forge)?;
                let repos = adapter.list_repos(&http, &account, &token).await?;
                let notifications = if adapter.capabilities().notifications {
                    adapter
                        .list_notifications(&http, &account, &token)
                        .await
                        .unwrap_or_default()
                } else {
                    Vec::new()
                };
                Ok::<_, ForgeError>(Workspace {
                    repos,
                    notifications,
                })
            }
            .await;
            Event::WorkspaceLoaded {
                account_id: account.id,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::CreateIssue {
            account,
            repo,
            title,
            body,
        } => {
            let result = async {
                let token = token_for(tokens, &account.id)?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .create_issue(&http, &account, &token, &repo, &title, &body)
                    .await
            }
            .await;
            Event::IssueCreated(result.map_err(|e| e.to_string()))
        }
        Command::CreatePullRequest {
            account,
            repo,
            title,
            body,
            head,
            base,
            draft,
        } => {
            let result = async {
                let token = token_for(tokens, &account.id)?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .create_pull_request(
                        &http, &account, &token, &repo, &title, &body, &head, &base, draft,
                    )
                    .await
            }
            .await;
            Event::PullRequestCreated(result.map_err(|e| e.to_string()))
        }
        Command::MarkNotificationRead {
            account,
            notification_id,
        } => {
            let result = async {
                let token = token_for(tokens, &account.id)?;
                let adapter = registry.adapter_for(&account.forge)?;
                adapter
                    .mark_notification_read(&http, &account, &token, &notification_id)
                    .await
            }
            .await;
            Event::NotificationMarked {
                account_id: account.id,
                notification_id,
                result: result.map_err(|e| e.to_string()),
            }
        }
        Command::DeleteAccount { account_id } => {
            let result = tokens.delete(&account_id).map_err(|e| e.to_string());
            Event::AccountDeleted { account_id, result }
        }
    }
}

fn error_for(command: Command, message: String) -> Event {
    match command {
        Command::VerifyAccount { .. } => Event::AccountVerified(Err(message)),
        Command::LoadWorkspace { account } => Event::WorkspaceLoaded {
            account_id: account.id,
            result: Err(message),
        },
        Command::CreateIssue { .. } => Event::IssueCreated(Err(message)),
        Command::CreatePullRequest { .. } => Event::PullRequestCreated(Err(message)),
        Command::MarkNotificationRead {
            account,
            notification_id,
        } => Event::NotificationMarked {
            account_id: account.id,
            notification_id,
            result: Err(message),
        },
        Command::DeleteAccount { account_id } => Event::AccountDeleted {
            account_id,
            result: Err(message),
        },
    }
}
