# Jigit

A unified desktop client for Git forges, written in Rust. Sign in to GitHub and
Codeberg side by side, browse repositories, triage notifications, and create
issues or pull requests from one interface.

The interface takes visual cues from Codeberg's clean, utilitarian web layout
and Cinny's calm, rounded messenger surfaces while using its own **Fjord**
palettes (see [DESIGN.md](DESIGN.md)).

![Jigit repository page in the Orchid theme](docs/screenshot.png)

*Repository page in the Orchid theme — language breakdown, avatars and last commits
for every file, inline README with live SVG badges, and in-app navigation.*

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
  refetched; all adapters share one cache bounded to 6 MiB, and the cache is
  cleared after any write.
- **Cinny-inspired workspace.** Dark Fjord theme by default, a full-screen
  **Add account** call to action on first launch, a left sidebar with
  Dashboard, Repositories, Issues, Pull requests, Notifications, and Last
  updates, and clickable account buttons at the bottom with real avatars
  loaded through the worker thread and sync status dots (green connected, red
  error, gold syncing, plus an All accounts mode). Selecting an account filters
  repositories, issues, pull requests, notifications, and tracked updates to
  it. Cards, fields and buttons use soft rounded surfaces inspired by Cinny,
  while clickable repository, issue and file names highlight with an accent
  pill, underline and pointer cursor on hover so links are obvious before
  clicking. Bios, descriptions, and READMEs render Markdown (headings, links,
  wrapped rich text, inline code chips, nested lists, tables, task lists,
  quotes, code blocks, remote raster images, and SVG badges). Markdown files
  opened from the repository render as rich text too, and relative or
  same-repository links (including GitHub/Codeberg file and directory URLs)
  navigate to the file or folder inside Jigit instead of opening a browser.
  Loading states use skeletons, spinners, and an animated top progress bar.
- **Settings: themes and keybindings.** Open **Settings** in the sidebar
  (**Ctrl+,**) to switch between Fjord Light, Fjord Dark, Midnight, Nord, and
  Orchid. Each theme ships a full palette (surfaces, accent, borders, status
  colors) shown as a live preview card, and the choice is saved
  automatically. Every keyboard shortcut can be rebound in Settings by
  clicking **Change** and pressing a new combination, with conflict detection,
  per-shortcut reset, and **Reset all to defaults**.
- **Profile-style dashboard.** With an active account the main page shows an
  edge-to-edge avatar cover at the top of the profile card (no outline; it
  reaches the card edges and blends into the card like a built-in cover),
  beside a greeting, summary tiles, repositories, and the yearly activity
  heatmap. With **All accounts** it becomes an aggregated dashboard with every
  account card, all repositories from all accounts, and combined activity.
- **Codeberg-style repository page.** Every repository opens with large
  underline tabs for **Code**, **Issues**, **Pull requests**, **Releases**,
  and **Commits** (with the total commit count shown in the repository header
  and on the Commits tab), plus a language bar showing each language's
  percentage of the project with a colored breakdown and legend. Code has a branch
  selector, path breadcrumbs, a latest commit bar with the author's avatar,
  and a directory listing that shows for every file and folder its last
  commit (author avatar, message, relative date, with commit sha and full
  timestamp on hover) beside size and actions. Clicking a file opens an
  in-app file reader with line numbers, horizontal scrolling, copy, and an
  **Open on forge** fallback for binary or oversized files, so browsing text
  files does not require a browser. A contextual **< Back** button in the
  repository header walks back through commit diffs, file viewers, issue/PR
  details, parent directories, and repository tabs before returning to the
  page you opened the repository from (for example Last updates);
  **Copy link** (or `Ctrl+Shift+C`) copies the current repository URL to the
  clipboard.
- **In-app commit history and diff viewer.** The **Commits** tab lists the
  repository history with author avatars, short SHAs, messages, dates, and a
  compact `+additions -deletions` summary on every commit, loading further
  pages with **Load more commits** until the full history is loaded. Clicking a commit anywhere (latest commit bar, file table, or commit
  list) opens an in-app diff instead of a browser page: commit message, author,
  date, additions/deletions, and per-file diffs with colored `+`/`-`/`@@`
  lines, status badges, renamed-file paths, truncation notice for huge diffs,
  and a clear notice for binary or omitted patches. An **Open on forge** link
  remains available inside the viewer. Forks show an **Upstream** button that
  opens the parent repository in Jigit, plus an external link. **Issues** and
  **Pull requests** tabs show a searchable, filterable list (text search,
  status, label, and sort order) with progressive page loading in the
  background; opening an item switches to its full detail page with author
  and commenter avatars, clickable profiles, comments, labels, assignees,
  milestones, editing, and close/reopen/merge actions. Clicking a repository
  owner, commit author, issue/PR author, or commenter opens an in-app profile
  page listing their public repositories — this works for both users and
  organizations. The **Releases** tab renders Markdown release notes with
  working in-app links and lists downloadable assets plus source ZIP/TAR
  archives as full-width clickable rows, saving downloads to the system Downloads
  folder. A dedicated **Downloads** tab shows active downloads with speed,
  progress, source repository and release links, and a **Cancel download**
  button; completed files show their size with Open file / Show folder,
  failed or cancelled downloads offer Retry, and Clear finished cleans up. Track any repository to follow its issues
  and pull requests in the top-level Issues and Pull requests tabs and in
  **Last updates** (sortable by update time, name, stars, or forks; metadata
  and the latest commit for tracked repositories outside your own account list
  are fetched from the forge API and cached, with loading/error states instead
  of waiting forever; Last updates uses GitHub's `pushed_at` so recent pushes
  are not hidden by stale metadata timestamps). Inside
  items you can read and post comments, edit title/body, toggle labels, assign
  users and a milestone, close or reopen, submit reviews (approve, request
  changes, or comment with inline file/line comments), and merge pull requests.
- **Local git for pull requests.** Point the composer at a local checkout to
  inspect the checked-out branch, uncommitted changes, and remotes; Jigit can
  push that branch to a remote before opening the pull request.
- **Keeps itself current.** Connected accounts refresh in the background every
  five minutes; unchanged pages are revalidated with cached `ETag`s instead of
  being downloaded again.
- **Activity heatmap.** The Dashboard shows a contribution-style heatmap where
  one cube is one day over the last year, with distinct levels from quiet days
  to gold highlights; in All accounts mode activity from all accounts is
  combined.
- **Repository sorting and search.** Filter loaded repositories instantly by
  name, description, or language, sort by recent activity, name, stars, forks,
  or open issues, and use **Search connected forges** to find public
  repositories owned by anyone on GitHub or Codeberg. Pasting a repository URL
  from GitHub, Codeberg, or any connected forge host into the search field
  opens that repository directly inside Jigit. The sort order and search text
  are remembered between launches.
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

The table lists the default bindings; every one of them can be changed in
**Settings → Keyboard shortcuts** (conflicts are rejected, individual bindings
or all defaults can be restored).

| Default shortcut | Action |
| --- | --- |
| `Ctrl+1` … `Ctrl+7` | Switch to Dashboard, Repositories, Issues, Pull requests, Notifications, Last updates, Downloads |
| `Ctrl+,` | Open Settings |
| `Ctrl+R` | Refresh all connected accounts |
| `Ctrl+F` | Focus the search field |
| `Ctrl+Shift+C` | Copy the current repository link |
| `Esc` | Go back inside a repository / clear the search |

### Vim mode

Enable **Settings → Navigation → Enable Vim mode** for Vim-style scrolling
when no text field is focused: `j`/`k` down/up, `h`/`l` left/right, `gg` top,
`G` bottom, `Ctrl+D`/`Ctrl+U` half-page, and `Ctrl+F`/`Ctrl+B` page. The single
contextual **< Back** button in the repository header does the same thing as
the Back shortcut / `Esc` everywhere.

Creating issues/PRs uses **New** in the top bar; themes and keybindings live
under **Settings**, and account management is under **Manage accounts** at the
bottom of the sidebar.

## Adding an account

1. On first launch press the full-screen **Add account** button. Later, use
   **Manage accounts** at the bottom of the sidebar, then choose **GitHub** or
   **Codeberg**.
2. Paste a personal access token:
   - GitHub: **classic** PAT with `repo`, `read:user`, and `notifications`
     scopes (`public_repo` instead of `repo` for public-only access).
     Fine-grained PATs work for repositories, issues, and pull requests, but
     GitHub's Notifications API does not accept them — Jigit will sync the
     repositories and show a clear notification warning instead.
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
  theme.rs         Fjord theme palettes (five themes) and egui Visuals
  ui/
    mod.rs         application shell, top bar, sidebar, view routing
    widgets.rs     shared styled widgets
    dashboard.rs   profile dashboard (active account) and aggregated all-accounts view
    repos.rs       repository browser, sorting, and forge-wide search
    repository.rs  repository code page plus issues / PRs / releases / activity
    items.rs       cross-repository issues and pull requests for tracked repos
    updates.rs     Last updates page for tracked repositories
    avatars.rs     cached image decoding (raster + SVG) and rounded painting
    markdown.rs    lightweight Markdown renderer for bios and READMEs
    users.rs       dashboard profile state and daily activity heatmap
    notifications.rs unified notification inbox
    compose.rs     create issue / pull request
    accounts.rs    account management
    settings.rs    appearance settings and theme picker
```

The GUI thread never performs network I/O. It sends `Command` values to
`worker.rs`, which runs each command as an independent task on a single-threaded
Tokio runtime and returns `Event` values that the UI consumes on its next
frame. Blocking keyring and token operations are moved to Tokio's blocking
pool, so long-running flows such as OAuth polling and local `git push` never
block other requests. Remote avatars and Markdown images share a bounded LRU
texture cache, and repository details are kept only for a few recently viewed
or tracked repositories.

## Roadmap

- [x] Multi-account model and pluggable forge registry
- [x] GitHub and Codeberg read/write adapters for PATs
- [x] Fjord light/dark theme and Codeberg-inspired layout
- [x] Cinny-inspired rounded surfaces, hover-highlighted clickable names, and five selectable themes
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
- [x] Remappable shortcuts in Settings, copy-repository-link hotkey, and contextual repository Back navigation
- [x] Repository sorting, forge-wide public repository search, and user profiles with daily activity heatmap
- [x] Codeberg-style redesign: onboarding, clickable account switcher, profile dashboard
- [x] Repository code page with branches, files, README, releases, and commit activity
- [x] Tracked repositories with cross-repository Issues and Pull requests views
- [x] Real avatar loading, Markdown bios and READMEs, loading skeletons, and UI animations
- [x] Fork upstream navigation, wide README with SVG images, large underline repository tabs
- [x] 256px profile avatar, aggregated All accounts dashboard, and sortable Last updates page
- [x] Memory optimizations: shared bounded HTTP cache, LRU image cache, capped repository caches, single-threaded worker runtime, stripped release build
- [x] Bulk mark-all-read (one GitHub request, per-thread Forgejo fallback)
- [ ] Additional adapters (generic Forgejo/Gitea, GitLab)

## License

MIT — see [LICENSE](LICENSE).

Jigit is an independent project and is not affiliated with Codeberg e.V. or
GitHub, Inc.
