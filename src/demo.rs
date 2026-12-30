//! Offline demo workspace for exploring the UI without credentials.

use crate::model::{
    Account, ForgeKind, Issue, ItemState, Notification, PullRequest, RemoteUser, Repo, SubjectType,
    Workspace,
};
use chrono::{Duration, Utc};

pub fn accounts() -> Vec<Account> {
    let now = Utc::now();
    vec![
        Account {
            id: Account::make_id(&ForgeKind::GITHUB.into(), "github.com", "mira"),
            forge: ForgeKind::GITHUB.into(),
            host: "github.com".into(),
            username: "mira".into(),
            display_name: Some("Mira Solis".into()),
            avatar_url: None,
            created_at: now - Duration::days(40),
        },
        Account {
            id: Account::make_id(&ForgeKind::CODEBERG.into(), "codeberg.org", "mira"),
            forge: ForgeKind::CODEBERG.into(),
            host: "codeberg.org".into(),
            username: "mira".into(),
            display_name: Some("Mira Solis".into()),
            avatar_url: None,
            created_at: now - Duration::days(21),
        },
    ]
}

pub fn workspace() -> Workspace {
    let accounts = accounts();
    let gh = &accounts[0];
    let cb = &accounts[1];
    let now = Utc::now();

    let repos = vec![
        repo(
            gh,
            "mira/harbor",
            "A tiny self-hosted status dashboard",
            false,
            "Rust",
            148,
            12,
            5,
            now - Duration::hours(3),
        ),
        repo(
            gh,
            "mira/dotfiles",
            "Nix + neovim configuration for daily driving",
            false,
            "Nix",
            64,
            7,
            2,
            now - Duration::days(1),
        ),
        repo(
            gh,
            "mira/fieldnotes",
            "Notes and sketches on distributed systems",
            true,
            "Markdown",
            0,
            0,
            1,
            now - Duration::days(4),
        ),
        repo(
            gh,
            "acme/relay",
            "Event relay with pluggable transport adapters",
            false,
            "Rust",
            932,
            84,
            23,
            now - Duration::hours(9),
        ),
        repo(
            cb,
            "mira/fjord-ui",
            "Flat widget set inspired by community forges",
            false,
            "Rust",
            87,
            9,
            4,
            now - Duration::hours(5),
        ),
        repo(
            cb,
            "mira/zine",
            "Small printable zines about free software",
            false,
            "TeX",
            31,
            3,
            1,
            now - Duration::days(2),
        ),
        repo(
            cb,
            "coop/commons",
            "Shared tooling for cooperative projects",
            false,
            "Python",
            204,
            18,
            11,
            now - Duration::days(3),
        ),
    ];

    let notifications = vec![
        notification(
            gh,
            "acme/relay",
            "Adapter registry: add generic webhook transport",
            SubjectType::PullRequest,
            "review_requested",
            true,
            now - Duration::minutes(18),
            "https://github.com/acme/relay/pull/214",
        ),
        notification(
            cb,
            "mira/fjord-ui",
            "Docs for the Fjord color tokens",
            SubjectType::Issue,
            "subscribed",
            true,
            now - Duration::hours(2),
            "https://codeberg.org/mira/fjord-ui/issues/19",
        ),
        notification(
            gh,
            "mira/harbor",
            "Release v0.4.0",
            SubjectType::Release,
            "release",
            true,
            now - Duration::hours(6),
            "https://github.com/mira/harbor/releases",
        ),
        notification(
            cb,
            "coop/commons",
            "Weekly triage: triage queue for December",
            SubjectType::Issue,
            "mention",
            true,
            now - Duration::days(1),
            "https://codeberg.org/coop/commons/issues/77",
        ),
        notification(
            gh,
            "mira/dotfiles",
            "Fix splash ordering on Wayland",
            SubjectType::PullRequest,
            "comment",
            false,
            now - Duration::days(2),
            "https://github.com/mira/dotfiles/pull/8",
        ),
        notification(
            cb,
            "mira/zine",
            "Proofread issue 3",
            SubjectType::Issue,
            "subscribed",
            false,
            now - Duration::days(5),
            "https://codeberg.org/mira/zine/issues/4",
        ),
    ];

    Workspace {
        repos,
        notifications,
        warnings: Vec::new(),
    }
}

#[allow(clippy::too_many_arguments)]
fn repo(
    account: &Account,
    full_name: &str,
    description: &str,
    private: bool,
    language: &str,
    stars: u64,
    forks: u64,
    open_issues: u64,
    updated_at: chrono::DateTime<Utc>,
) -> Repo {
    let base = account.web_base();
    Repo {
        id: format!("{}:{full_name}", account.id),
        account_id: account.id.clone(),
        forge: account.forge.clone(),
        full_name: full_name.to_owned(),
        description: Some(description.to_owned()),
        private,
        fork: false,
        default_branch: "main".into(),
        language: Some(language.to_owned()),
        stars,
        forks,
        open_issues,
        updated_at: Some(updated_at),
        html_url: format!("{base}/{full_name}"),
    }
}

#[allow(clippy::too_many_arguments)]
fn notification(
    account: &Account,
    repo_full_name: &str,
    subject_title: &str,
    subject_type: SubjectType,
    reason: &str,
    unread: bool,
    updated_at: chrono::DateTime<Utc>,
    html_url: &str,
) -> Notification {
    Notification {
        id: format!("{}:{html_url}", account.id),
        account_id: account.id.clone(),
        repo_full_name: repo_full_name.to_owned(),
        subject_title: subject_title.to_owned(),
        subject_type,
        reason: reason.to_owned(),
        unread,
        html_url: html_url.to_owned(),
        updated_at: Some(updated_at),
    }
}

pub fn demo_issue(repo_full_name: &str, title: &str, body: &str, account_id: &str) -> Issue {
    Issue {
        id: format!("demo-issue:{}:{}", account_id, title),
        account_id: account_id.to_owned(),
        repo_full_name: repo_full_name.to_owned(),
        number: 42,
        title: title.to_owned(),
        body: (!body.is_empty()).then(|| body.to_owned()),
        state: ItemState::Open,
        author: "mira".into(),
        labels: vec!["demo".into()],
        comments: 0,
        html_url: "#".into(),
        created_at: Some(Utc::now()),
    }
}

pub fn demo_pull(
    repo_full_name: &str,
    title: &str,
    body: &str,
    head: &str,
    base: &str,
    draft: bool,
    account_id: &str,
) -> PullRequest {
    PullRequest {
        id: format!("demo-pr:{}:{}", account_id, title),
        account_id: account_id.to_owned(),
        repo_full_name: repo_full_name.to_owned(),
        number: 43,
        title: title.to_owned(),
        body: (!body.is_empty()).then(|| body.to_owned()),
        state: if draft {
            ItemState::Draft
        } else {
            ItemState::Open
        },
        head: head.to_owned(),
        base: base.to_owned(),
        author: "mira".into(),
        html_url: "#".into(),
        created_at: Some(Utc::now()),
    }
}

pub fn demo_remote_user() -> RemoteUser {
    RemoteUser {
        username: "mira".into(),
        display_name: Some("Mira Solis".into()),
        avatar_url: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_has_both_forges_and_unread_notifications() {
        let ws = workspace();
        assert!(ws.repos.iter().any(|r| r.forge == ForgeKind::GITHUB));
        assert!(ws.repos.iter().any(|r| r.forge == ForgeKind::CODEBERG));
        assert!(ws.notifications.iter().any(|n| n.unread));
    }
}
