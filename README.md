# Jigit

A unified desktop client for Git forges, written in Rust. Sign in to GitHub and
Codeberg side by side, browse repositories, triage notifications, and create
issues or pull requests from one interface.

The interface takes visual cues from Codeberg's clean, utilitarian web layout
while using its own **Fjord** palette (see [DESIGN.md](DESIGN.md)).

> **Status: early prototype.** The UI, theme, account storage, forge adapter
> layer, and a built-in offline demo dataset are in place. Live API calls are
> implemented for GitHub and Codeberg with personal access tokens or OAuth
> (using an OAuth app client ID you register). Inline review comments and
> additional forge adapters are on the roadmap.

## Highlights

- **One inbox for multiple forges.** Accounts are keyed by forge kind, host,
  and username so a GitHub account and a Codeberg account coexist cleanly.
- **Pluggable adapters.** The core talks to a `ForgeAdapter` trait through a
  `ForgeRegistry`; `ForgeKind` is an extensible string identifier, not a closed
  enum. Adding GitLab, Gitea, or Forgejo instances later does not require
  changing the domain model or the UI.
- **Browser sign-in.** GitHub Device Authorization Flow (enter a short code in
  the browser) and Forgejo/Codeberg Authorization Code + PKCE with a loopback
  listener. Both use an OAuth app client ID you register; no client secret is
  stored.
- **Token hygiene.** Personal access tokens are stored in the OS keyring when
  available, with a `0600` fallback file otherwise. Tokens are never written to
  `accounts.json`.
- **Full lists and patient networking.** Repository and notification lists
  follow GitHub's `Link` pagination and Forgejo's `page`/`limit` pagination.
  Rate limits (`429`, `Retry-After`, `X-RateLimit-Reset`) and transient server
  errors are retried with capped backoff; authentication failures are not.
  List pages are cached with `ETag`/`If-None-Match` and revalidated instead of
  refetched, and the cache is cleared after any write.
- **Repository drill-down.** Open any repository from the list to browse its
  issues and pull requests side by side, with state, author, labels, branch
  names, body, and a link to the forge. Read and post comments, edit the title
  or description, toggle repository labels, assign users and a milestone, close
  or reopen items, submit reviews (approve, request changes, or comment with
  optional inline file/line comments), and merge pull requests (merge commit,
  squash, or rebase) without leaving Jigit.
- **Local git for pull requests.** Point the composer at a local checkout to
  inspect the checked-out branch, uncommitted changes, and remotes; Jigit can
  push that branch to a remote before opening the pull request.
- **Keeps itself current.** Connected accounts refresh in the background every
  five minutes; unchanged pages are revalidated with cached `ETag`s instead of
  being downloaded again.
- **People and activity.** Open a user from a connected account, a repo
  author/assignee, or by typing a username to see their profile and a
  contribution-style heatmap where one cube is one day over the last year.
- **Repository sorting and search.** Filter loaded repositories instantly by
  name, description, or language, sort by recent activity, name, stars, forks,
  or open issues, and use **Search connected forges** to find public
  repositories owned by anyone on GitHub or Codeberg. The sort order and search
  text are remembered between launches.
- **Focused inbox.** Filter notifications by type and forge, search across
  repositories and notifications, and pick up where you left off — the active
  view, filters, and search text are restored on the next launch.
- **Immediate preview.** Launch with no accounts and load the built-in demo
  workspace to explore the full interface offline.

## Running

```bash
cargo run
```

```bash
cargo test
cargo fmt --check
cargo clippy --all-targets
```

Set `JIGIT_CONFIG_DIR=/some/folder` to keep `accounts.json` and the token
fallback file in a custom directory (useful for portable installs and tests).

### Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| `Ctrl+1` … `Ctrl+6` | Switch to Dashboard, Repositories, Notifications, People, Create, Accounts |
| `Ctrl+R` or `F5` | Refresh all connected accounts |
| `Ctrl+F` | Focus the search field |
| `Esc` | Go back from a repository or clear the search |

## Adding an account

1. Open **Accounts** in the sidebar and choose **GitHub** or **Codeberg**.
2. Paste a personal access token:
   - GitHub: fine-grained token with `Read access to metadata` plus the
     `Issues` and `Pull requests` scopes as needed.
   - Codeberg: token with `read:user`, `read:repository`, `read:notification`,
     and `write:issue` / `write:pull` for write actions.
3. Click **Verify & save**. Jigit calls the forge's `/user` endpoint to resolve
   your username before saving.

Alternatively, use **Or sign in through the browser**:

- **GitHub:** register an OAuth app, enable **Device Flow**, and paste its
  client ID. Jigit requests a device code, opens the verification page, and
  polls until you approve the app.
- **Codeberg / Forgejo:** register an OAuth application with PKCE and add the
  redirect URI shown in the form (default
  `http://127.0.0.1:53682/callback`). Paste the client ID and sign in; Jigit
  listens on that loopback port until the browser redirects back.

The host field defaults to `github.com` and `codeberg.org`. Selecting the
**Codeberg** adapter with a different host also works against any compatible
Forgejo instance.

## Architecture

```
src/
  main.rs          eframe bootstrap and window icon
  lib.rs           library root
  model.rs         forge-neutral domain types + extensible ForgeKind
  forge/
    mod.rs         ForgeAdapter trait, ForgeRegistry, shared HTTP helpers
    github.rs      GitHub REST API implementation
    codeberg.rs    Codeberg / Forgejo REST API implementation
  git.rs           local git inspection and branch push for pull requests
  oauth.rs         GitHub device flow and Forgejo PKCE + loopback callback
  storage.rs       account metadata + keyring token store
  demo.rs          offline sample workspace
  worker.rs        async command bridge (UI thread -> tokio runtime)
  theme.rs         Fjord palette and egui Visuals
  ui/
    mod.rs         application shell, top bar, sidebar, view routing
    widgets.rs     shared styled widgets
    dashboard.rs   overview and recent activity
    repos.rs       repository browser
    repository.rs  repository issues and pull requests with inline preview
    users.rs       user profiles and daily activity heatmap
    notifications.rs unified notification inbox
    compose.rs     create issue / pull request
    accounts.rs    account management
```

The GUI thread never performs network I/O. It sends `Command` values to
`worker.rs`, which runs each command as an independent task on a Tokio runtime
and returns `Event` values that the UI consumes on its next frame. Long-running
flows such as OAuth polling and local `git push` therefore never block other
requests.

## Roadmap

- [x] Multi-account model and pluggable forge registry
- [x] GitHub and Codeberg read/write adapters for PATs
- [x] Fjord light/dark theme and Codeberg-inspired layout
- [x] Demo workspace, repository browser, unified notifications, issue/PR composer
- [x] GitHub OAuth Device Flow and Forgejo OAuth2 Authorization Code + PKCE (with your own OAuth app client ID)
- [x] Pagination, rate-limit awareness, retry with backoff, and `ETag` page cache
- [x] Background refresh for connected accounts
- [x] Per-repository issue and pull request browser with inline preview
- [x] Issue/PR comments, title/body editing, labels, assignees, milestones, and close/reopen actions
- [x] Pull request merge with merge-commit, squash, and rebase methods
- [x] Pull request reviews (approve/request changes/comment) with inline line comments
- [x] Local git inspection and branch push before opening a PR
- [x] Keyboard shortcuts and isolated config directory override
- [x] Repository sorting, forge-wide public repository search, and user profiles with daily activity heatmap
- [x] Bulk mark-all-read (one GitHub request, per-thread Forgejo fallback)
- [ ] Additional adapters (generic Forgejo/Gitea, GitLab)

## License

MIT — see [LICENSE](LICENSE).

Jigit is an independent project and is not affiliated with Codeberg e.V. or
GitHub, Inc.
