//! Offline demo workspace for exploring the UI without credentials.

use crate::model::{
    Account, ActivityDay, Comment, CommitDetail, CommitDiffFile, ForgeKind, Issue, ItemState,
    Label, LanguageStat, Milestone, Notification, PullRequest, RemoteUser, Repo, RepoCommit,
    RepoEntry, RepoFile, RepoOverview, RepoReadme, RepoRelease, Review, SubjectType, UserOverview,
    UserProfile, Workspace,
};
use chrono::{Datelike, Duration, Utc};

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
            token_scopes: Vec::new(),
            oauth_client_id: None,
            oauth_expires_at: None,
        },
        Account {
            id: Account::make_id(&ForgeKind::CODEBERG.into(), "codeberg.org", "mira"),
            forge: ForgeKind::CODEBERG.into(),
            host: "codeberg.org".into(),
            username: "mira".into(),
            display_name: Some("Mira Solis".into()),
            avatar_url: None,
            created_at: now - Duration::days(21),
            token_scopes: Vec::new(),
            oauth_client_id: None,
            oauth_expires_at: None,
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
        upstream: None,
        default_branch: "main".into(),
        language: Some(language.to_owned()),
        stars,
        forks,
        open_issues,
        updated_at: Some(updated_at),
        html_url: format!("{base}/{full_name}"),
        homepage: None,
        topics: Vec::new(),
        archived: false,
        permissions: crate::model::RepoPermissions::OWNER,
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
        account_id: crate::intern::intern(&account.id),
        repo_full_name: crate::intern::intern(repo_full_name),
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
        account_id: crate::intern::intern(account_id),
        repo_full_name: crate::intern::intern(repo_full_name),
        number: 42,
        title: title.to_owned(),
        body: (!body.is_empty()).then(|| body.to_owned()),
        state: ItemState::Open,
        author: "mira".into(),
        avatar_url: None,
        labels: vec!["demo".into()],
        assignees: Vec::new(),
        milestone: None,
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
        account_id: crate::intern::intern(account_id),
        repo_full_name: crate::intern::intern(repo_full_name),
        number: 43,
        title: title.to_owned(),
        body: (!body.is_empty()).then(|| body.to_owned()),
        state: if draft {
            ItemState::Draft
        } else {
            ItemState::Open
        },
        draft,
        head: head.to_owned(),
        base: base.to_owned(),
        author: "mira".into(),
        avatar_url: None,
        labels: Vec::new(),
        assignees: Vec::new(),
        milestone: None,
        html_url: "#".into(),
        created_at: Some(Utc::now()),
    }
}

/// Sample label catalogue shared by the demo repositories.
pub fn labels_for() -> Vec<Label> {
    [
        ("bug", "d73a4a", "Something is not working"),
        ("enhancement", "a2eeef", "New feature or request"),
        ("docs", "0075ca", "Documentation"),
        ("ui", "5319e7", "Interface polish"),
        ("design", "bfd4f2", "Design tokens and layout"),
        ("reliability", "fbca04", "Retries and robustness"),
        ("triage", "f9d0c4", "Needs a decision"),
        ("ci", "0e8a16", "Continuous integration"),
        ("notes", "c5def5", "Editorial notes"),
        ("wayland", "1d76db", "Wayland specifics"),
    ]
    .into_iter()
    .map(|(name, color, description)| Label {
        name: name.to_owned(),
        color: Some(color.to_owned()),
        description: Some(description.to_owned()),
    })
    .collect()
}

pub fn assignees_for() -> Vec<String> {
    ["mira", "jules", "devon"]
        .into_iter()
        .map(str::to_owned)
        .collect()
}

pub fn milestones_for() -> Vec<Milestone> {
    vec![
        Milestone {
            id: "1".into(),
            title: "v0.5".into(),
        },
        Milestone {
            id: "2".into(),
            title: "Backlog".into(),
        },
    ]
}

/// Sample issues for a demo repository. Unknown repositories get an empty list.
pub fn issues_for(account: &Account, repo_full_name: &str) -> Vec<Issue> {
    let now = Utc::now();
    let issue =
        |number, title: &str, state, author: &str, labels: &[&str], comments, body: &str, hours| {
            let html_url = format!("{}/{repo_full_name}/issues/{number}", account.web_base());
            Issue {
                id: html_url.clone(),
                account_id: crate::intern::intern(&account.id),
                repo_full_name: crate::intern::intern(repo_full_name),
                number,
                title: title.to_owned(),
                body: (!body.is_empty()).then(|| body.to_owned()),
                state,
                author: author.to_owned(),
                avatar_url: None,
                labels: labels.iter().map(|l| (*l).to_owned()).collect(),
                assignees: Vec::new(),
                milestone: None,
                comments,
                html_url,
                created_at: Some(now - Duration::hours(hours)),
            }
        };
    match repo_full_name {
        "mira/harbor" => vec![
            issue(
                12,
                "Dark mode toggle flickers on startup",
                ItemState::Open,
                "mira",
                &["bug", "ui"],
                4,
                "The first painted frame uses the light palette before the stored theme is applied.\n\nSteps: launch with `theme = Dark` in accounts.json. Seen on Wayland and X11.",
                6,
            ),
            issue(
                9,
                "Add Prometheus exporter",
                ItemState::Open,
                "jules",
                &["enhancement"],
                7,
                "Expose the same health checks as a `/metrics` endpoint so existing dashboards can scrape Harbor.",
                38,
            ),
            issue(
                4,
                "Document systemd unit",
                ItemState::Closed,
                "mira",
                &["docs"],
                2,
                "Add a ready-to-copy unit file and note the required environment variables.",
                240,
            ),
        ],
        "mira/dotfiles" => vec![issue(
            15,
            "Wayland fractional scaling on 1.5x",
            ItemState::Open,
            "mira",
            &["wayland"],
            1,
            "Some GTK apps pick the wrong scale when `scale-monitor-framebuffer` is enabled.",
            30,
        )],
        "mira/fieldnotes" => vec![issue(
            3,
            "Collect reading list for consensus",
            ItemState::Open,
            "mira",
            &["notes"],
            0,
            "Raft, Paxos Made Live, and the Raft visualisation.",
            72,
        )],
        "acme/relay" => vec![
            issue(
                57,
                "Support webhook transport",
                ItemState::Open,
                "devon",
                &["enhancement", "transport"],
                11,
                "Add a transport that signs outgoing payloads with HMAC-SHA256 and retries on 5xx.",
                12,
            ),
            issue(
                41,
                "Retry policy for flaky upstreams",
                ItemState::Closed,
                "mira",
                &["reliability"],
                5,
                "Exponential backoff with a small jitter window.",
                96,
            ),
        ],
        "mira/fjord-ui" => vec![
            issue(
                19,
                "Docs for the Fjord color tokens",
                ItemState::Open,
                "mira",
                &["docs", "design"],
                3,
                "Document the light and dark palettes and when to use the gold accent.",
                2,
            ),
            issue(
                17,
                "Badge padding is inconsistent",
                ItemState::Open,
                "jules",
                &["bug"],
                0,
                "Short badges and long badges should share the same horizontal padding.",
                26,
            ),
        ],
        "mira/zine" => vec![issue(
            4,
            "Proofread issue 3",
            ItemState::Open,
            "mira",
            &["editorial"],
            2,
            "Check the license sidebar and the credits page.",
            120,
        )],
        "coop/commons" => vec![
            issue(
                77,
                "Weekly triage: triage queue for December",
                ItemState::Open,
                "devon",
                &["triage"],
                6,
                "Collect the open items that need a decision at the next coop meeting.",
                25,
            ),
            issue(
                70,
                "Migrate shared CI to reusable workflow",
                ItemState::Closed,
                "mira",
                &["ci"],
                8,
                "One reusable workflow with inputs for language and test command.",
                200,
            ),
        ],
        _ => Vec::new(),
    }
}

/// Sample pull requests for a demo repository.
pub fn pulls_for(account: &Account, repo_full_name: &str) -> Vec<PullRequest> {
    let now = Utc::now();
    let pull =
        |number, title: &str, state, author: &str, head: &str, base: &str, body: &str, hours| {
            let html_url = format!("{}/{repo_full_name}/pull/{number}", account.web_base());
            PullRequest {
                id: html_url.clone(),
                account_id: crate::intern::intern(&account.id),
                repo_full_name: crate::intern::intern(repo_full_name),
                number,
                title: title.to_owned(),
                body: (!body.is_empty()).then(|| body.to_owned()),
                state,
                draft: state == ItemState::Draft,
                head: head.to_owned(),
                base: base.to_owned(),
                author: author.to_owned(),
                avatar_url: None,
                labels: Vec::new(),
                assignees: Vec::new(),
                milestone: None,
                html_url,
                created_at: Some(now - Duration::hours(hours)),
            }
        };
    match repo_full_name {
        "acme/relay" => vec![pull(
            214,
            "Adapter registry: add generic webhook transport",
            ItemState::Open,
            "devon",
            "feature/webhook-transport",
            "main",
            "Introduces a transport trait and a webhook implementation with HMAC signing.\n\n- Adds configuration for target URL and secret\n- Covers retries with the shared backoff helper",
            18,
        )],
        "mira/dotfiles" => vec![pull(
            8,
            "Fix splash ordering on Wayland",
            ItemState::Open,
            "mira",
            "fix/splash-order",
            "main",
            "Start the compositor layer before drawing the greeting.",
            48,
        )],
        "mira/harbor" => vec![pull(
            11,
            "Cache status checks for 30 seconds",
            ItemState::Merged,
            "jules",
            "perf/status-cache",
            "main",
            "Reduces duplicate probes when several clients poll the dashboard at once.",
            80,
        )],
        "mira/fjord-ui" => vec![pull(
            21,
            "Add dark palette tokens",
            ItemState::Draft,
            "mira",
            "design/dark-tokens",
            "main",
            "Draft mapping of the light tokens to the dark Fjord palette.",
            4,
        )],
        _ => Vec::new(),
    }
}

/// Sample comments for a demo issue or pull request.
pub fn comments_for(account: &Account, repo_full_name: &str, number: u64) -> Vec<Comment> {
    let now = Utc::now();
    let mut comments = Vec::new();
    let mut push = |author: &str, body: &str, hours: i64| {
        let index = comments.len() + 1;
        comments.push(Comment {
            id: format!("demo-comment:{}:{number}:{index}", account.id),
            author: author.to_owned(),
            avatar_url: None,
            body: body.to_owned(),
            created_at: Some(now - Duration::hours(hours)),
            html_url: None,
        });
    };
    match (repo_full_name, number) {
        ("mira/harbor", 12) => {
            push(
                "jules",
                "I can reproduce this on Sway when the window is restored from a saved layout.",
                5,
            );
            push(
                "mira",
                "Likely the theme is installed after the first frame is tessellated. I will move the install earlier.",
                3,
            );
        }
        ("mira/fjord-ui", 19) => push(
            "devon",
            "Could you include a table with contrast ratios for the gold accent on both panels?",
            1,
        ),
        ("acme/relay", 57) => push(
            "mira",
            "Nice start. Please document the signature header and add a replay-protection note.",
            10,
        ),
        ("acme/relay", 214) => push(
            "mira",
            "Left one question about retry ownership in the transport, otherwise this looks good.",
            6,
        ),
        _ => {}
    }
    comments
}

/// Sample submitted reviews for a demo pull request.
pub fn reviews_for(account: &Account, repo_full_name: &str, number: u64) -> Vec<Review> {
    let now = Utc::now();
    let review = |author: &str, state: &str, body: Option<&str>, hours: i64| Review {
        id: format!("demo-review:{}:{number}:{author}:{state}", account.id),
        author: author.to_owned(),
        state: state.to_owned(),
        body: body.map(str::to_owned),
        submitted_at: Some(now - Duration::hours(hours)),
    };
    match (repo_full_name, number) {
        ("acme/relay", 214) => vec![review(
            "devon",
            "CHANGES_REQUESTED",
            Some("Please add a test for slow subscribers before merging."),
            5,
        )],
        ("mira/harbor", 11) => vec![review("mira", "APPROVED", None, 20)],
        _ => Vec::new(),
    }
}

fn hash_str(text: &str) -> u64 {
    let mut hash = 0xcbf29ce484222325_u64;
    for byte in text.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

/// Deterministic demo profile and a year of activity cubes.
pub fn user_overview(account: &Account, username: &str) -> UserOverview {
    let username = username.trim().trim_start_matches('@');
    let name = match username.to_ascii_lowercase().as_str() {
        "mira" => Some("Mira Solis".to_owned()),
        "jules" => Some("Jules Park".to_owned()),
        "devon" => Some("Devon Lane".to_owned()),
        _ => None,
    };
    let seed = hash_str(username);
    let now = Utc::now();
    let profile = UserProfile {
        login: username.to_owned(),
        name,
        bio: Some(format!(
            "Building open tools on {} — **demo profile**.\n\n[Profile guide](https://example.org) · ![Demo badge](https://example.org/badge.svg)",
            account.forge
        )),
        avatar_url: None,
        html_url: format!("{}/{username}", account.web_base()),
        public_repos: 5 + seed % 28,
        followers: 12 + (seed >> 8) % 180,
        following: 3 + (seed >> 16) % 60,
        created_at: Some(now - Duration::days(420 + (seed % 1400) as i64)),
    };
    let today = now.date_naive();
    let start = today - Duration::days(370);
    let mut activity = Vec::with_capacity(371);
    for offset in 0..371 {
        let date = start + Duration::days(offset);
        let weekday = date.weekday().num_days_from_monday();
        let weekend = weekday >= 5;
        let cell = hash_str(&format!("{username}:{date}"));
        let quiet_chance = if weekend { 55 } else { 32 };
        let count = if cell % 100 < quiet_chance {
            0
        } else {
            1 + (cell % 13) as u32 + if cell % 23 == 0 { 10 } else { 0 }
        };
        activity.push(ActivityDay { date, count });
    }
    UserOverview { profile, activity }
}

/// Deterministic demo repository browser data for one branch/path.
pub fn repo_overview(
    account: &Account,
    repo_full_name: &str,
    branch: &str,
    path: &str,
) -> RepoOverview {
    let now = Utc::now();
    let branch = if branch.trim().is_empty() {
        "main".to_owned()
    } else {
        branch.trim().to_owned()
    };
    let path = path.trim_matches('/').to_owned();
    let mut branches = vec!["main".to_owned(), "feature/docs".to_owned()];
    if !branches.iter().any(|name| name == &branch) {
        branches.insert(0, branch.clone());
    }
    let base = format!(
        "{}/{repo_full_name}/src/branch/{branch}",
        account.web_base()
    );
    let entry = |name: &str, is_dir: bool, size: u64| {
        let entry_path = if path.is_empty() {
            name.to_owned()
        } else {
            format!("{path}/{name}")
        };
        RepoEntry {
            name: name.to_owned(),
            html_url: Some(format!("{base}/{entry_path}")),
            path: entry_path,
            is_dir,
            size: (!is_dir).then_some(size),
            last_commit: None,
        }
    };
    let mut entries = match path.as_str() {
        "" => vec![
            entry("src", true, 0),
            entry("docs", true, 0),
            entry("README.md", false, 2048),
            entry("LICENSE", false, 1070),
            entry("Cargo.toml", false, 640),
            entry(".gitignore", false, 84),
        ],
        "src" => vec![entry("main.rs", false, 1420), entry("lib.rs", false, 3860)],
        "docs" => vec![entry("guide.md", false, 2730)],
        _ => Vec::new(),
    };
    let readme = if path.is_empty() {
        Some(RepoReadme {
            path: "README.md".into(),
            content: format!(
                "# {repo_full_name}\n\nA demo repository on {}.\n\n## Getting started\n\n- Browse the files in `src/`\n- Open an issue or pull request from the tabs above\n- Track this repository to follow its issues and pull requests\n\n## Project layout\n\n| Path | Purpose |\n| --- | --- |\n| `src/main.rs` | Application entry point |\n| `docs/` | Guides and notes |\n\n> Tip: open **Settings** to change themes and keyboard shortcuts.\n",
                account.forge
            ),
            html_url: Some(format!("{base}/README.md")),
        })
    } else {
        None
    };
    let commit = |sha: &str, message: &str, author: &str, hours: i64| RepoCommit {
        sha: sha.to_owned(),
        message: message.to_owned(),
        author: author.to_owned(),
        avatar_url: None,
        date: Some(now - Duration::hours(hours)),
        html_url: Some(format!(
            "{}/{repo_full_name}/commit/{sha}",
            account.web_base()
        )),
    };
    let commits = vec![
        commit(
            "7f3a1c9e5b2d4f60a8c1e2d3b4f5a6c7d8e9f0a1",
            "Update documentation and examples",
            "mira",
            4,
        ),
        commit(
            "3c2b1a0f9e8d7c6b5a4938271605f4e3d2c1b0a9",
            "Handle edge cases in the request worker",
            "jules",
            28,
        ),
        commit(
            "9a8b7c6d5e4f3a2b1c0d9e8f7a6b5c4d3e2f1a0b",
            "Initial commit",
            "mira",
            240,
        ),
    ];
    for (index, entry) in entries.iter_mut().enumerate() {
        entry.last_commit = Some(commits[index % commits.len()].clone());
    }
    let releases = vec![
        RepoRelease {
            id: "demo-release-1".into(),
            tag: "v0.4.0".into(),
            name: "v0.4.0".into(),
            body: Some(
                "## Highlights\n\n- Small fixes and a refreshed interface.\n- Read the updated [README](README.md) or browse `src/main.rs`.\n- **Note:** relative links in release notes open inside Jigit.\n".into(),
            ),
            published_at: Some(now - Duration::days(6)),
            html_url: Some(format!("{}/{repo_full_name}/releases", account.web_base())),
            prerelease: false,
            assets: vec![crate::model::ReleaseAsset {
                name: "acme-relay-v0.4.0.tar.gz".into(),
                size: 1_820_000,
                download_count: Some(128),
                download_url: format!(
                    "{}/{repo_full_name}/releases/download/v0.4.0/acme-relay-v0.4.0.tar.gz",
                    account.web_base()
                ),
                digest: None,
            }],
            source_zip: None,
            source_tar: None,
        },
        RepoRelease {
            id: "demo-release-2".into(),
            tag: "v0.3.0".into(),
            name: "v0.3.0".into(),
            body: Some("First public preview.".into()),
            published_at: Some(now - Duration::days(40)),
            html_url: Some(format!("{}/{repo_full_name}/releases", account.web_base())),
            prerelease: false,
            assets: Vec::new(),
            source_zip: None,
            source_tar: None,
        },
    ];
    RepoOverview {
        branch,
        branches,
        path,
        entries,
        readme,
        commits,
        releases,
        upstream: None,
    }
}

/// Deterministic demo file contents for the in-app file reader.
pub fn repo_file(account: &Account, repo_full_name: &str, branch: &str, path: &str) -> RepoFile {
    let path = path.trim_matches('/');
    let content = match path {
        "README.md" => format!(
            "# {repo_full_name}\n\nA demo repository on {}.\n\n## Getting started\n\n- Browse the files in `src/`\n- Click any file to read it here\n- Open an issue or pull request from the tabs above\n",
            account.forge
        ),
        "src/main.rs" => "use jigit::ui;\n\nfn main() {\n    let mode = std::env::args().nth(1);\n    match mode.as_deref() {\n        Some(\"demo\") => ui::run_demo(),\n        _ => ui::run(),\n    }\n}\n".to_owned(),
        "src/lib.rs" => "//! Demo library crate.\n\npub fn greet(name: &str) -> String {\n    format!(\"Hello, {name}!\")\n}\n\n#[cfg(test)]\nmod tests {\n    use super::*;\n\n    #[test]\n    fn greets() {\n        assert_eq!(greet(\"Fjord\"), \"Hello, Fjord!\");\n    }\n}\n".to_owned(),
        "docs/guide.md" => "# Guide\n\n1. Pick a repository.\n2. Browse its files.\n3. Open a file to read it in Jigit.\n".to_owned(),
        "LICENSE" => "MIT License\n\nCopyright (c) demo contributors\n\nPermission is hereby granted, free of charge, to any person obtaining a copy...\n".to_owned(),
        "Cargo.toml" => "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\neframe = \"0.38\"\negui = \"0.38\"\n".to_owned(),
        ".gitignore" => "/target\n.env\n".to_owned(),
        _ => format!("Demo file {path}\n\nThis is placeholder text shown by the offline demo workspace.\n"),
    };
    RepoFile {
        path: path.to_owned(),
        size: Some(content.len() as u64),
        content: Some(content.into()),
        html_url: Some(format!(
            "{}/{repo_full_name}/src/branch/{branch}/{path}",
            account.web_base()
        )),
        sha: Some("demo-sha".into()),
    }
}

/// Demo commit history page for the repository Activity tab.
pub fn repo_commits(
    account: &Account,
    repo_full_name: &str,
    branch: &str,
    page: u32,
    per_page: usize,
) -> Vec<RepoCommit> {
    if page > 1 {
        return Vec::new();
    }
    repo_overview(account, repo_full_name, branch, "")
        .commits
        .into_iter()
        .take(per_page)
        .collect()
}

/// Demo language breakdown used by the repository header bar.
pub fn repo_languages(repo_full_name: &str) -> Vec<LanguageStat> {
    let pairs: &[(&str, u64)] = if repo_full_name.ends_with("dotfiles") {
        &[("Nix", 74_200), ("Shell", 16_800), ("Markdown", 6_400)]
    } else {
        &[
            ("Rust", 148_000),
            ("Shell", 22_000),
            ("TOML", 9_500),
            ("Markdown", 8_100),
            ("Nix", 4_300),
        ]
    };
    pairs
        .iter()
        .map(|(name, bytes)| LanguageStat {
            name: (*name).to_owned(),
            bytes: *bytes,
        })
        .collect()
}

/// Demo commit diff shown by the in-app commit viewer.
pub fn commit_detail(account: &Account, repo_full_name: &str, sha: &str) -> CommitDetail {
    let now = Utc::now();
    let files = vec![
        CommitDiffFile {
            path: "README.md".into(),
            previous_path: None,
            status: "modified".into(),
            additions: 7,
            deletions: 2,
            patch: Some(
                "@@ -10,8 +10,13 @@\n ## Getting started\n \n-- Browse the files in `src/`\n-- Open an issue or pull request from the tabs above\n+- Click any file to read it right inside Jigit\n+- Open a commit to inspect its diff without leaving the app\n+- Switch themes in Settings\n \n ## Development\n \n Run the test suite with `cargo test`.".into(),
            ),
        },
        CommitDiffFile {
            path: "src/main.rs".into(),
            previous_path: None,
            status: "modified".into(),
            additions: 5,
            deletions: 1,
            patch: Some(
                "@@ -1,6 +1,10 @@\n use jigit::ui;\n \n fn main() {\n-    let mode = std::env::args().nth(1);\n+    let mode = std::env::args().nth(1);\n+    let verbose = std::env::args().any(|arg| arg == \"--verbose\");\n+    if verbose {\n+        eprintln!(\"starting jigit\");\n+    }\n     match mode.as_deref() {\n         Some(\"demo\") => ui::run_demo(),\n         _ => ui::run(),\n     }\n }".into(),
            ),
        },
        CommitDiffFile {
            path: "assets/banner.png".into(),
            previous_path: None,
            status: "added".into(),
            additions: 0,
            deletions: 0,
            patch: None,
        },
    ];
    CommitDetail {
        sha: sha.to_owned(),
        message: "Update documentation and examples\n\nClarify the in-app file reader and document the theme picker.".into(),
        author: "mira".into(),
        avatar_url: None,
        date: Some(now - Duration::hours(4)),
        html_url: Some(format!(
            "{}/{repo_full_name}/commit/{sha}",
            account.web_base()
        )),
        additions: files.iter().map(|file| file.additions).sum(),
        deletions: files.iter().map(|file| file.deletions).sum(),
        files,
    }
}

pub fn demo_remote_user() -> RemoteUser {
    RemoteUser {
        username: "mira".into(),
        display_name: Some("Mira Solis".into()),
        avatar_url: None,
        token_scopes: Vec::new(),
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
        let gh = &accounts()[0];
        assert!(!issues_for(gh, "mira/harbor").is_empty());
        assert!(!pulls_for(gh, "acme/relay").is_empty());
        assert!(issues_for(gh, "unknown/repo").is_empty());
    }
}
