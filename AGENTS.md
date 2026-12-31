# AGENTS.md

Instructions and reference notes for AI agents and human contributors working
in this repository.

## Language

All source code, identifiers, comments, documentation, commit messages, and UI
strings are written in **English**. Do not introduce Russian or other
non-English text into tracked files.

## Project rules

1. **Forge neutrality.** Core types in `src/model.rs` and the UI must never
   depend on GitHub- or Codeberg-specific JSON shapes. Put every API quirk in
   `src/forge/<backend>.rs` behind `ForgeAdapter`.
2. **Extensibility first.** `ForgeKind` is an extensible identifier with named
   constants, not an exhaustive `enum`. New backends register with
   `ForgeRegistry` without editing existing adapters or views.
3. **No blocking I/O on the GUI thread.** UI code sends `Command` values to
   `worker.rs` and reacts to `Event` values. Network calls, streaming downloads
   and keyring access belong in the worker.
4. **Secrets stay out of config files.** Tokens go through `storage::TokenStore`.
   `accounts.json` holds only non-secret metadata.
5. **Palette discipline.** Use `theme::Palette` for every color. Do not scatter
   raw `Color32` literals in UI modules. Follow [DESIGN.md](DESIGN.md).
6. **Small, compiling commits.** Each commit should build and pass
   `cargo test`. Prefer `cargo fmt` and `cargo clippy` before committing.
   Keep commits small and single-purpose: one feature, fix, or refactor per
   commit (split a large feature into independently compiling steps, and keep
   docs/formatting/cleanup in their own commits). Avoid mega-commits that mix
   several unrelated features.

## Verification checklist

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
```

## Scope for now

Ship the **GitHub**, **Codeberg/Forgejo**, generic **Gitea** (Forgejo-family
implementation with its own kind and default host) and **GitLab** adapters.
Design interfaces so other backends can be added later, but do not add
half-finished adapters ahead of the core features.

## Running and configuration

```bash
cargo run --release
```

- `JIGIT_DISABLE_TRAY=1` disables the system tray service (used by the headless
  UI smoke test and useful in sessions without a StatusNotifier host).
- `./scripts/install-desktop.sh` installs `target/release/jigit` to
  `~/.local/bin`, `assets/jigit.desktop` to `~/.local/share/applications` and
  the hicolor icons to `~/.local/share/icons/hicolor` so Wayland compositors
  show the Jigit icon and launch entry. The binary also sets
  `ViewportBuilder::with_app_id("jigit")` and the X11 window icon from
  `icon::rgba(32)`.
- `JIGIT_CONFIG_DIR=/some/folder` redirects `accounts.json`, the token
  fallback file (`tokens.local.json`), and workspace snapshots
  (`cache/<account>.json`) to a custom directory. Used by portable installs and
  tests.
- `JIGIT_UI_SNAPSHOT_DIR=/some/folder` makes `tests/ui_smoke.rs` save PNG
  previews of every view (no GPU required).
- The first launch with no accounts and demo disabled shows the onboarding
  screen; the built-in demo workspace works offline through `demo.rs`.
- The GUI thread never performs network I/O. `worker.rs` runs commands as
  independent tasks on a **single-threaded** Tokio runtime and wakes egui after
  every event. Blocking keyring operations use Tokio's blocking pool. Large
  release downloads use a separate HTTP client without a total-request timeout
  and stream to disk (`tokio::fs`).

## Accounts and authentication

- Accounts are keyed by forge kind, host and username, so GitHub and
  Codeberg/Forgejo (including custom hosts) coexist cleanly.
- Tokens live in the OS keyring when available; otherwise in a `0600` fallback
  file. They are never written to `accounts.json`.
- **GitHub PAT:** classic PAT with `repo`, `read:user`, `notifications`
  (`public_repo` instead of `repo` for public-only). Fine-grained PATs work for
  repositories/issues/PRs, but GitHub's Notifications API rejects them; Jigit
  syncs repositories and shows a clear warning via `notification_warning`.
- **Codeberg PAT:** `read:user`, `read:repository`, `read:notification`, and
  `write:issue` / `write:pull` for write actions.
- **OAuth:** GitHub Device Authorization Flow; Forgejo/Codeberg Authorization
  Code + PKCE with a loopback listener (default
  `http://127.0.0.1:53682/callback`). Both require an OAuth app client ID you
  register; no client secret is stored. Forgejo refresh tokens live in
  `TokenStore` (`<account>#oauth_refresh`), the client ID and expiry live in
  account metadata, and `Command::RefreshOAuthToken` refreshes expired tokens
  automatically before sync. The worker deletes the refresh token together
  with the account.
- **Token scopes:** GitHub `verify` captures classic PAT scopes from
  `X-OAuth-Scopes`; the Accounts page lists them and warns about missing
  `repo`/`public_repo`, `read:user` or `notifications`. Fine-grained PATs omit
  the header and are not flagged. GitLab uses bearer tokens; issues and merge
  requests share numeric IIDs, so the adapter remembers seen MR IIDs to route
  comments/labels/assignees to the right endpoint.

## UI map

- `src/ui/mod.rs` — shell, icon-only sidebar by default (`UiPrefs.sidebar_width`,
  arrow button toggles 64/212px, drag handle on the right edge resizes within
  56–280px and shows labels at >=140px; account switcher popup, settings gear at
  the bottom), icon top bar
  (`+` create menu, refresh, search), onboarding, view routing, account
  switching, global shortcuts, Vim mode, navigation history.
- `src/ui/icons.rs` — internal line-icon set painted with egui primitives
  (no emoji/icon-font dependency) plus icon buttons, toggle buttons, icon+label
  buttons and popup menu rows with tooltips and accessibility labels.
- `src/ui/dashboard.rs` — active-account profile dashboard (edge-to-edge avatar
  cover, repo stats, activity) and aggregated **All accounts** dashboard.
- `src/ui/repos.rs` — repository list, sorting, local filtering, forge-wide
  search, and the **New repository** form; pasting a repository URL into search
  opens it directly in Jigit.
- `src/ui/palette.rs` — **Command palette** (`Ctrl+K`): fuzzy search across
  pages, compose actions, themes, accounts, repositories and quick toggles.
- `src/i18n.rs` — runtime localization (`Language::{English, Russian}` stored in
  `AppConfig.language`). UI literals call `tr("English")` and fall back to
  English when no Russian entry exists; Settings has a language switcher.
- `src/ui/repository.rs` — repository page with **Code**, **Issues**,
  **Pull requests**, **Releases** and **Commits** tabs; syntax-highlighted
  file reader with image previews and file history; Markdown README; language
  bar; commit count; commit history/diff viewer; issue/PR filters and full
  detail pages with timelines and PR Overview/Files changed/Commits tabs;
  release create/edit/delete/asset upload and downloads; star/watch/fork and
  repository delete actions.
- `src/ui/items.rs` — cross-repository Issues and Pull requests for tracked
  repositories.
- `src/ui/updates.rs` — **Last updates** for tracked repositories (metadata and
  latest commit loaded from the forge API when not in the account workspace;
  GitHub `pushed_at` is used instead of stale `updated_at`).
- `src/ui/downloads.rs` — **Downloads** tab with active speed/progress, pause
  and resume (HTTP `Range` + `.part` file), source repository/release links,
  cancellation, retry, open file/folder, clear.
- `src/ui/highlight.rs` — lightweight syntax highlighter shared by the file
  viewer and Markdown code blocks, plus a bounded FIFO cache of highlighted
  lines/code blocks keyed by theme, language and text.
- `src/ui/owner.rs` — user/organization profile page with public repositories;
  opened from repository owner, commit authors, issue/PR authors and commenters.
- `src/ui/settings.rs` — tabbed settings (Appearance, Behaviour, Shortcuts):
  themes, accent presets, text size, density (compact/comfortable/spacious),
  custom sidebar background color, language switcher (in Appearance),
  remappable shortcuts, Vim mode, refresh interval, desktop notifications, and
  a collapsed **Advanced** section for HTTP/image cache limits, proxy URL,
  download concurrency/speed limits, tray-close behavior and cache notes.
  The redundant Current palette preview card was removed.
- `src/ui/avatars.rs` — frame-aware LRU cache for avatars/Markdown images
  (raster + SVG via `resvg`/`usvg` with embedded Ubuntu/Hack fonts). Images
  used in the current frame are protected from eviction. Cache limits: 64
  entries / 32 MiB, but visible entries may temporarily exceed the cap.
- `src/ui/markdown.rs` — Markdown renderer built on `pulldown-cmark` +
  `egui::LayoutJob`: wrapped rich text, inline code chips, nested/tight lists,
  tables that fit width (with horizontal scroll fallback), task lists, quotes,
  code blocks, images/SVG, clickable links. Relative and same-repository links
  (including GitHub `/blob`/`/tree` and Codeberg `/src/branch`) navigate inside
  Jigit. Markdown files opened in the file viewer render as rich text too.
- `src/ui/users.rs` — dashboard profile slots and activity heatmap.
- `src/ui/accounts.rs` — account management with real account avatars/textures
  (fallback initials), token recheck (`Command::RecheckAccount`) with scope
  refresh, icon actions, collapsible Add account form (`AccountForm.add_open`),
  PAT/OAuth forms. Removing an OAuth account best-effort calls
  `ForgeAdapter::revoke_oauth_token` (GitLab `POST /oauth/revoke`, Forgejo
  `POST /login/oauth/revoke`; GitHub cannot revoke without a client secret).
- `src/ui/compose.rs` — create issue/PR, optional local git branch push.
- `src/ui/notifications.rs` — unified notification inbox with compact header,
  filter/forge selection in a filter-icon popup, group toggle icon, and row
  actions (open in Jigit/forge, read/unread, mute, snooze) in a `⋯` menu.
- `src/ui/widgets.rs` — shared styled widgets, including `clickable_name`
  (hover pill + underline + pointer cursor) and `full_row_button`.

## Architecture map

```
src/
  main.rs          eframe bootstrap and window icon
  lib.rs           library root
  model.rs         forge-neutral domain types + extensible ForgeKind
  shortcuts.rs     configurable key bindings, parsing, recording, matching
  forge/
    mod.rs         ForgeAdapter trait, ForgeRegistry, HTTP helpers, caches
    github.rs      GitHub REST API implementation
    codeberg.rs    Codeberg / Forgejo / Gitea REST API implementation
    gitlab.rs      GitLab REST API v4 implementation
  git.rs           local git inspection and branch push for pull requests
  oauth.rs         GitHub device flow and Forgejo PKCE + loopback callback
  storage.rs       account metadata, UI prefs + keyring token store
  demo.rs          offline sample workspace
  worker.rs        async command bridge (UI thread -> Tokio runtime)
  theme.rs         five Fjord palettes and egui Visuals
  icon.rs          shared application mark (window icon + tray ARGB pixels)
  tray.rs          Linux StatusNotifierItem system tray (ksni); no-op elsewhere
  imaging.rs       worker-side image decoding (raster + SVG) with pixel cap
  intern.rs        weak Arc<str> interner for repeated model strings
  ui/              views listed above

assets/            jigit.desktop + hicolor icon PNGs/SVG
scripts/           install-desktop.sh (installs binary, desktop entry and icons)
```

## Behaviours worth preserving

- **Pagination & networking:** GitHub `Link` pagination and Forgejo
  `page`/`limit` pagination; retries with capped backoff for 429/5xx and rate
  limits, never for plain auth failures. GitHub and Codeberg share one
  conditional-GET cache (6 MiB / 256 entries), cleared after writes.
- **Progressive loading:** repository Code page loads its directory listing,
  README and latest commit first; per-entry last commits are fetched afterwards
  through `ForgeAdapter::repo_entry_commits` (`LoadRepoEntryCommits` ->
  `RepoEntryCommitsLoaded`) and merged into `RepoBrowserState.overview`, so
  large directories render without waiting for dozens of per-file commit
  requests. File names open files/directories (no separate Open/View row
  buttons); the language bar spans full width directly above the latest-commit
  row, whose author opens the profile. Forked repositories highlight the
  `fork` badge and show a clickable `Fork of <upstream>` line under the title
  with an external link; the upstream item is no longer buried in the `⋯` menu.
  Issues/Pull requests fetch 30-item pages
  in the background and append as they arrive; Commits fetch 50-item pages with **Load more commits** and load
  compact additions/deletions stats per commit. Releases are loaded lazily only
  when the Releases tab is opened.
- **Top bar search:** the single unified search input, normally collapsed to
  the magnifier toggle; clicking it, pressing `Ctrl+F` or `/` (when no text
  field is focused) expands the input (`search_open` + animated width via
  `Context::animate_value_with_time`, 0.18 s) and requests focus. `Esc`
  collapses an empty search; an empty field also collapses on focus loss.
  Non-empty searches stay visible. The Search view has no second input or
  duplicated heading — it renders history/help/repositories buttons, filters
  and results only; the Repositories page has no in-page search input either
  (typing in the top bar filters its list locally, Enter runs unified search
  with repository hits). Duplicate in-page headings were removed from Search,
  Settings, Repositories, Accounts, Notifications, Downloads, Profile, Last
  updates and Compose; the top bar carries the current view name.
- **Dashboard & themes:** five themes (`Fjord Light`, `Fjord Dark`, `Midnight`,
  `Nord`, `Orchid`) stored in config; dark theme default. Dashboard profile
  avatar is an edge-to-edge cover without outline; All accounts mode aggregates
  accounts, repositories, stats and activity.
- **Repository page:** large underline tabs; language bar shows percentages
  with rounded caps (first/last segments reserve a full 10px cap); total commit
  count shown in header and Commits tab; fork upstream button opens parent in
  Jigit + external link; per-file last commit info with author avatars.
- **Issues / PRs:** list only until an item is clicked; full detail page shows
  author/commenter avatars, clickable profiles, comments (Markdown), labels,
  assignees, milestones, reviews and merge. Low-frequency item actions
  (labels/assignees/milestone) live in the `⋯` menu; edit/close stay visible as
  an icon + compact button. Reactions render as compact count chips with a
  smile-icon picker popup; comments load reactions lazily and use trash/close
  icons for two-click deletion. Own comments can be edited inline (GitHub
  PATCH issue comment, GitLab PUT note, Forgejo PATCH issue comment), the
  comment composer and issue/PR compose body offer Write/Preview Markdown
  tabs, `@mention` typing shows candidate suggestions from repository
  assignees, issue/PR authors, timeline actors, comment authors and reviewers
  (`mention_candidates`, `mention_token`/`mention_suggestions` in
  `repository.rs`), and unfinished comment/composer drafts persist in
  `UiPrefs.comment_drafts` / `UiPrefs.compose_draft`. PR detail tabs support
  `Alt+1`/`Alt+2`/`Alt+3` (Overview / Files changed / Commits). Repository
  Issues/Pull requests tabs render a New issue / New pull request button that
  calls `open_compose_for_repository` to prefill mode/account/repo (and base
  branch) in the composer. `compose::show` is a responsive two-column layout:
  main card has a large title input, full-width Markdown editor with
  Write/Preview tabs + formatting toolbar (`apply_markdown_action`, selection
  tracked via `ComposeForm.body_selection`), mention suggestions and a
  Create issue/Create pull request button; the right sidebar holds
  account/repository pickers for issues and PR branches/draft plus a collapsed
  **Local git** section for pull requests.
  PR check actions (refresh, logs, rerun, cancel) are icon buttons; repository
  header actions are icon toggles (track, watch, star) plus an overflow menu
  (Fork and Copy link are always present, using an `account.web_base()/full_name`
  fallback when repo metadata is unavailable; admin Settings/Delete are gated)
  and a red confirmation trash icon. Local git is a dedicated repository tab
  (`RepoPageTab::LocalGit`, `local_git::show_tab`) alongside Code / Issues /
  Pull requests / Releases / Commits instead of a collapsible footer in Code.
- **Commits:** commit viewer supports metadata, stats, per-file unified diffs
  with colored `+`/`-`/`@@` lines, binary notice, truncation for huge diffs;
  author names link to profiles; Commits list shows `+additions -deletions`
  only (no inline patch). Commit rows (latest commit, Commits tab visible rows,
  file history, PR commits and commit detail header) show a small CI status dot
  from `ForgeAdapter::commit_checks` / worker `LoadCommitChecks` /
  `CommitChecksLoaded` cached under `RepositoryState.commit_checks` keyed by
  `commit_checks_key(account_id, repo, sha)` (`...::checks::sha`). Clicking the
  dot opens a popover listing each check with normalized state badge,
  description and clickable check/job name linking to the run (no separate Details button); hover summarises passed/failed/running. Demo
  mode synthesises a CI check so the dot renders offline.
- **Releases, tags & downloads:** release notes render Markdown; assets and
  source ZIP/TAR are full-width clickable rows. The Releases tab loads tags
  independently via `repo_tags` (`LoadTags` / `TagsLoaded`, state in
  `RepositoryState.tags`/`tag_loading`/`tag_errors`) and renders a **Tags**
  section above releases even when no release exists for a tag (the whole Tags
  section is hidden when there are no tags): clickable tag name opening
  `open_tag_page` (`RepositoryState.selected_tag`), short commit SHA, commit
  title/date when the forge provides them, external forge icon, and ZIP/TAR
  source downloads. Empty label/assignee/milestone/reviewer values render
  inline as `· None` instead of a separate line; issue Participants appears
  only when more than the author is involved; commit rows omit the redundant
  Full diff button because clicking the commit opens it. The in-app tag page shows metadata,
  opens the commit detail when a SHA is available, downloads archives and can
  switch the code browser to that tag (`browse_tag_files` sets
  `browser.branch` to the tag name). `go_back_in_repository` closes the tag
  page after any commit detail. GitHub uses `/repos/{owner}/{repo}/tags`,
  GitLab `/projects/:id/repository/tags`, Forgejo `/repos/{owner}/{repo}/tags`;
  demo mode derives tags from demo releases. Releases can be created, edited,
  and deleted, and local assets up to 64 MB uploaded. Downloads stream to a `.part`
  file in the system Downloads folder, support pause/resume via HTTP `Range`
  (server must answer `206 Partial Content`), unique final filenames,
  progress/speed events, cancellation (partial file removed), retry, and size
  display. GitHub assets are fetched as binaries with a single
  `Accept: application/octet-stream` header.
- **Navigation:** a single contextual **< Back** button behaves exactly like
  `Esc` / the Back shortcut everywhere. Inside a repository it walks back:
  commit diff → file → issue/PR detail → parent directory → Code tab → the view
  the repository was opened from (`return_view`). The Owner profile Back
  returns to its `return_view`.
- **Shortcuts:** defaults — `Ctrl+1..7` views (Dashboard, Repositories, Issues,
  Pull requests, Notifications, Last updates, Downloads), `Ctrl+,` Settings,
  `Ctrl+R` refresh, `Ctrl+F` search, `Ctrl+Shift+C` copy repository link,
  `Esc` back. `?` toggles the shortcut cheat sheet (`src/ui/help.rs`), rendered
  before other shortcuts while open. Every action is remappable with conflict
  detection and reset in Settings; bindings persist in `accounts.json`.
- **List navigation & diffs:** Issues/Pull requests lists (both tracked views
  and repository tabs) support `j`/`k` and arrow selection with Enter opening
  the item; the selected row is highlighted and selection positions live in
  `JigitApp.list_selection`. Diff views support unified and side-by-side modes
  (`UiPrefs.side_by_side_diff`, toggled in Settings, view headers or the
  command palette). The command palette also exposes Mark all notifications read,
  Show keyboard shortcuts, track/untrack, star/unstar, fork and copy-link
  actions for the currently open repository.
- **Vim mode:** opt-in in Settings; only when no text field is focused.
  `j`/`k` scroll down/up (negative/positive egui `smooth_scroll_delta.y`),
  `h`/`l` left/right, `gg` top, `G` bottom, `Ctrl+D`/`Ctrl+U` half-page,
  `Ctrl+B` page. `Ctrl+F` is reserved for the global Search shortcut (the Vim
  handler no longer consumes it) and `/` also opens/focuses the top search
  field, matching Vim's search key.
- **Tracked repositories:** stored in `UiPrefs.tracked_repos`; they power
  Issues, Pull requests, Last updates and repo cache retention. Missing repo
  metadata is fetched via `/repos/{owner}/{repo}` and cached; latest commit is
  fetched separately; Last updates shows loading/errors and **Retry failed**.
- **Repository cache retention:** only recent repositories (plus tracked ones)
  keep issues/PR/comments/reviews details; languages, commit counts, releases
  and commit diffs are cached per repo/branch and evicted with the repo.
- **File viewer & Markdown:** image files (PNG/JPEG/GIF/WebP/SVG/BMP/ICO/AVIF)
  load raw bytes through the worker and decode with `image`/`resvg`; text files
  are highlighted and capped at 1500 preview lines. `History` loads commits
  touching the current file. Markdown enables GFM (tables, task lists, alerts
  such as `> [!NOTE]`) and footnotes, renders raw `<img>` tags, and loads
  repository images with the account token so private README images work.
- **Local git & file editing:** `src/ui/local_git.rs` renders a working copy
  panel in its own repository **Local git** tab backed by `git.rs` (`changed_files`, `diff`,
  `stage`, `unstage`, `discard`, `branches`, `delete_branch`, `log`, `fetch`,
  `pull_with_mode`, `create_branch`, `clone`, `checkout`, commit via `add -A`,
  `push`) and worker `LocalGit*` commands. Clones are linked per repository in
  `UiPrefs.local_repo_links`; the panel auto-binds to the linked path, prefills
  clone URL/destination from the current repository, shows conflict markers
  (porcelain `UU` etc. and `LocalRepoInfo.conflicts`), lists branches in a
  picker, supports ff-only/merge/rebase pulls, and offers two-click discard for
  tracked and untracked files, branch deletion (`git branch -d` with a two-click
  confirmation), a recent-commits list (`git log` via `LocalGitLog`), and an
  **Open folder** action, **Commit & push**, **Discard all** (two-click) and
  clickable recent commits showing `git show` local diffs. `git.rs` also
  provides `merge_branch`/`rebase_branch` with `merge_abort`/`rebase_abort`/
  `rebase_continue`, conflict actions in the panel, per-hunk `stage_hunk`
  (unified diff hunks applied via `git apply --cached`) and paginated commit
  history (`LocalGitState.log_limit` default 20; **Load more commits** adds 20).
  `probe` resolves the branch being rebased from `.git/rebase-{merge,apply}/
  head-name` while HEAD is detached and reports `LocalRepoInfo.operation`
  (`merge`, `rebase`, `cherry-pick`, `revert`). The panel shows an in-progress
  badge with operation-specific Continue/Abort actions, offers `merge_continue`,
  and opens changed/conflict files in the default editor. `UiPrefs.local_git_path`
  remains the last-used path. The file viewer has an inline editor that commits through
  `ForgeAdapter::update_repo_file` (GitHub/Forgejo PUT contents, GitLab PUT
  repository file) using `RepoFile.sha` when available.
- **Global search, CI logs & jobs:** Enter in the top search box opens
  `View::Search` (`src/ui/search.rs`), calling `search_issues`, `search_users`
  and `search_code` (GitHub search API, GitLab `/search` with `scope=blobs` +
  `/users`, Forgejo user search; Forgejo has no global issue/code search).
  The Search view groups unified hits by kind: Repositories (from
  `search_repositories`, mapped by `repo_search_hit` in `worker.rs`), Issues,
  Pull requests, Code, and Users. `open_search_hit` opens repository hits
  directly. Search result cards show the originating account's forge name and host
  (`forge_dot` + `GitHub · github.com` / `Codeberg · codeberg.org`, falling back
  to the URL host) so multi-forge/multi-instance results are distinguishable.
  The Search view also renders multi-select instance filter chips grouped by
  `forge|host` (`GlobalSearchState.selected_instances`, empty = all); selecting
  chips filters hits locally and shows a no-results message when none match.
  `src/search_query.rs` parses `is:pr`, `is:issue`, `author:` and `repo:`
  qualifiers; a bare single-token `owner/repo` (without a dot in the repo
  segment) is treated as the `repo:` shorthand. Repo-scoped searches call
  `search_repo_items` instead of forge-wide code/user search (GitHub adds a
  `repo:` qualifier to issue search, GitLab uses project issues/MRs or project
  search, Forgejo queries repo issues with `type=issues|pulls`). Free text is
  sent to forges while qualifiers filter normalized hits locally. Recent queries persist in `UiPrefs.search_history`. Issue/PR
  hits open the exact item (`selected_item` = item URL), code hits open the
  repository file, and user hits open the profile. PR Overview lists checks and
  workflow/pipeline jobs (`pull_request_jobs`: GitHub Actions runs for the head
  SHA, GitLab latest pipeline for the source branch). **Show check logs** loads
  `pull_request_check_logs` (GitHub check-run output plus failed Actions job
  logs, GitLab failed job traces) into a scrollable monospace panel. **Rerun
  failed checks** and **Cancel running checks** call `rerun_failed_checks` /
  `cancel_checks` (GitHub Actions rerun/cancel, GitLab job retry/pipeline
  cancel); unsupported forges return an error status. While checks or jobs are
  pending and the PR Overview is open, `auto_refresh_pull_checks` reloads them
  every 30 s (and requests a repaint while pending); when a previously pending
  check set completes, `apply_pull_checks` reports pass/fail counts in the
  status line and by desktop notification. **Refresh checks** triggers the same
  reload manually, preserving prior states in `check_previous` for completion
  detection.
- **Permissions:** `Repo.permissions: RepoPermissions { push, triage, admin }`
  is filled by adapters from GitHub `permissions` (plus owner fallback),
  GitLab `permissions.project_access/group_access` access levels (Developer+
  push/triage, Owner/admin, plus namespace-owner fallback), Forgejo
  `permissions.push/admin` (plus owner fallback), and `OWNER` in the demo.
  `JigitApp::repo_permissions` / `current_repo_permissions` expose effective
  flags with ownership/demo fallbacks. UI gates: release create/edit/delete and
  asset attach, file edit, repository deletion (admin), issue/PR edit/close
  (author or triage), labels/assignees/milestone/reviewers (triage), draft
  toggle (author or push), merge/CI rerun-cancel/Approve+Request-changes
  (push), review-thread resolve/reply (push, triage or PR author), and bulk
  close/reopen in tracked lists (author or triage per row). PR compose filters
  repositories to pushable ones.
- **Review actions & forge parity:** `delete_comment`, `comment_reactions`,
  `toggle_comment_reaction`, `pull_request_reviewers` /
  `update_pull_request_reviewers` and `set_pull_request_draft` are implemented
  for GitHub (REST + GraphQL draft mutations), GitLab (notes/award_emoji,
  reviewer IDs via `/users?username=`, Draft: title prefix) and Forgejo/Codeberg
  (comment delete, issue/comment reactions, requested reviewers; draft toggling
  and inline resolvable threads remain forge-limited). Comments show a
  two-click delete for the signed-in author and lazily loaded reaction bars.
  PR cards list reviewers with add/remove controls and a draft toggle.
- **Issue page layout:** `show_issue_detail` renders a Codeberg-inspired
  two-column layout: large title, status + opened-by line, issue description as
  a comment-style card with reactions, then a chronological feed merging
  non-comment timeline events (icon + actor) with comment cards (avatar,
  header strip with Author badge, markdown body, lazy comment reactions,
  two-click delete), followed by a comment composer. The right sidebar card
  contains Labels/Assignees/Milestone with edit toggles and inline editors,
  Participants avatars, Notifications subscribe button, Reference copy/open and
  Edit/Close-Reopen actions. Falls back to a stacked layout below ~720px.
- **Pull request page layout:** `show_pull_detail` mirrors the issue page with
  a large title/status header, two-column layout, icon tabs (Overview / Files
  changed / Commits), comment-style PR description with reactions, merged
  timeline+comment feed, composer and review section in the main column. The
  right sidebar card contains Reviewers (add/remove), Labels/Assignees/Milestone
  editors, Checks/Jobs (with logs and auto-refresh), Notifications subscription,
  Reference copy/open, Edit/Close/Reopen plus draft-toggle and merge controls.
- **Commit checks:** `commit_checks` is implemented per forge: GitHub
  `/commits/{sha}/check-runs` + `/commits/{sha}/status` (shared helper with PR
  checks), GitLab `/repository/commits/{sha}/statuses`, Forgejo
  `/commits/{sha}/status`.
- **Forge parity additions:** GitLab `issue_subscription` /
  `set_issue_subscription` and Forgejo subscription endpoints, read-only
  review threads from Forgejo pull reviews/comments with best-effort thread
  replies, Forgejo Actions runs/jobs/logs/rerun/cancel via `/actions/runs`
  with graceful degradation, `update_comment` on all adapters, and
  `update_repo_settings` on all adapters (metadata, archive, default branch,
  rename via PATCH name/path, transfer via GitHub/Forgejo `/transfer` +
  GitLab `namespace_id` lookup). GitLab project paths may contain nested
  groups (`group/subgroup/project`): `validate_project_path` /
  `split_project_path` encode the full path and split the namespace at the
  final slash. The transfer owner picker reuses `LoadRepoOwners` and falls
  back to an editable field when the owner list request fails.
- **Issue/PR depth:** detail pages load timelines lazily (GitLab builds its
  timeline from issue/MR notes); pull requests have Overview, Files changed and
  Commits tabs; draft pull requests show a Draft badge. Review threads are
  loaded from GitHub GraphQL (`reviewThreads`, resolve/unresolve mutations) and
  GitLab discussions (`resolved` query), rendered in Files changed with badges
  and Resolve/Unresolve buttons. GitHub timeline/PR files/commits/checks, Forgejo timeline/PR
  files/checks and GitLab PR commits/files/pipelines come from their REST
  endpoints; unsupported endpoints degrade to a muted message. PR Overview
  shows CI **Checks** with state badges and details links. Files changed lets
  reviewers add inline comments per file/line to the pending review; they are
  listed on the file and submitted from the review composer.
- **Repo actions & offline cache:** star/watch/fork and repository
  create/update-settings/delete are adapter methods callable from the
  Repositories/Repository pages (`CreateRepoRequest` carries owner namespace +
  README/.gitignore/license options; `list_repo_owners` fills the
  organization/group picker; `RepoSettingsUpdate` carries description,
  homepage, topics, archive, default branch, new name and new owner);
  `JigitApp::open_new_repository_form` exposes creation from the top `+` menu
  and command palette, and the repository overflow menu opens the inline
  settings form with rename/transfer fields and an organization/group owner
  picker. Renaming updates selection, tracked repo config/cache and local
  clone links. Demo mode mutates local state instead of network. Successful workspaces are saved to
  `cache/<account>.json` and loaded on the next launch before the background
  refresh finishes.
- **Scrolling & appearance:** `AppConfig.scroll_speed` (default 64, range
  30–200 pt per wheel notch), `scroll_acceleration` (default on; accelerates
  repeated wheel notches up to 2.5× and touchpad flick velocity up to 2×),
  `ui_zoom` (0.8–1.4 via `Context::set_zoom_factor`),
  `follow_system_theme` (uses `Context::system_theme`), `accent`
  (`theme::Accent` presets applied on top of any palette), `font_scale`
  (0.85–1.25 text multiplier) and `density` (`theme::Density` spacing) are
  applied in `JigitApp::ui` / `raw_input_hook` / `theme::install`.
  `UiPrefs.sidebar_color` optionally repaints the sidebar with automatic
  contrasting text. `raw_input_hook` scales touchpad
  `MouseWheelUnit::Point` events by `scroll_speed / 64`, while egui scales
  `Line` events via `InputOptions::line_scroll_speed`; both receive the
  acceleration multiplier. Settings exposes sliders/checkboxes for all of them.
- **Localization:** every static UI literal is wrapped in `i18n::tr`;
  `tr_fmt!` (defined in `src/i18n.rs`) provides generated arms for translated
  `format!` templates and falls back to plain `format!`. Named captures in
  zero-argument `tr_fmt!` calls were converted to positional arguments so macro
  hygiene does not hide caller variables. Enum label methods (`ItemStatusFilter`,
  `ItemSort`, `RepoSort`, `NotificationFilter`, etc.) call `tr`. Language is
  stored in `AppConfig.language` and switched from Settings.
- **System tray:** `tray::TrayHandle` starts a `ksni` blocking StatusNotifierItem
  service with the 64px mountain icon, unread tooltip/title, click-to-show and a
  menu (Show, unread status, Mark all read, Refresh all accounts, Downloads,
  Settings, Quit). Callbacks enqueue `TrayAction` values and call the egui wake
  callback; `JigitApp::ui` drains them. `AppConfig.close_to_tray` (default false; opt-in in Settings)
  cancels window close and hides the window while the tray is active; an
  explicit enabled value hides on every compositor close request (window button
  or `Win+Q`); quitting
  from the tray sets `quitting_via_tray` so the close proceeds. `on_exit` shuts
  the tray service down. The tray is a no-op outside Linux and when
  `JIGIT_DISABLE_TRAY` is set. On niri, `main` clears `WAYLAND_DISPLAY` at
  startup (when `DISPLAY` exists) so winit uses XWayland, where unmapping the
  window actually hides it; `JIGIT_NATIVE_WAYLAND=1` opts out.
- **Notifications:** optional grouping by repository (`UiPrefs.notification_grouped`,
  default on) with unread counts and **Mark group read**; **Mentions** filter
  matches `reason` containing `mention` (Forgejo notifications parse `reason`
  when present); the window title shows the unread notification count.
  Keyboard navigation (when no text field is focused): `j`/`k` or arrow keys
  select, `Enter` opens and marks read, `m` marks the selection read, `u` marks
  it unread locally (`UiPrefs.locally_unread_notifications`, applied in
  `combined_notifications`), `s` snoozes 1 hour (`Shift+S` 1 day), `x` toggles
  muting the selected repository. The **More** row menu also marks unread,
  mutes/unmutes repositories or individual threads and snoozes 1
  hour/day/week. Mute lists and snooze expiries persist in `UiPrefs`
  (`muted_notification_repos`, `muted_notification_threads`,
  `snoozed_notifications`); hidden items are excluded from unread counts and
  lists until **Show hidden** is toggled. Issue/PR notifications open directly
  in Jigit (`open_repository_at` with the notification URL as the selected
  item) via Enter, the **More → Open in Jigit** action, and the desktop Open
  action; other notifications and the row **Open** button use the external
  browser. The tray menu has a Notifications entry, and desktop notifications
  use `notify-send --wait -A` actions (Open / Mark read) whose results are
  polled on the GUI thread through an mpsc channel.
  Tracked Issues/Pull requests have pin-able **saved searches**
  (`UiPrefs.saved_searches`) and checkbox selection with bulk close/reopen
  actions (`JigitApp::item_selection`).
- **Download queue:** `JigitApp::pump_download_queue` starts queued entries
  while active downloads are below `max_parallel_downloads`; `speed_limit_bps`
  throttles chunks in the worker with a cancellable sleep; digests
  (`ReleaseAsset.digest`, GitHub `digest`) are verified with streaming SHA-256
  and mismatches remove the partial file. Queued/paused entries are saved to
  `downloads.json` and restored on the next launch (`load_download_queue`).
- **Settings & notifications:** `AppConfig` stores language, refresh interval (min 30 s),
  response-cache entries/MiB (0 disables; applied at startup), optional proxy
  URL (applied at startup), and desktop notifications via `notify-send`.
- **Updates & delivery:** `src/updater.rs` checks the GitHub Releases API
  (`kunibyaka/jigit/releases/latest`, constant `DEFAULT_RELEASE_API`), selects
  an `.AppImage` asset and `SHA256SUMS`, compares semver-ish tags, and can
  download/verify/atomically replace the running AppImage (`APPIMAGE` env or
  `.AppImage` executable name). Worker commands/events are `CheckForUpdates` /
  `InstallUpdate` → `UpdateChecked` / `UpdateInstalled`; checks run on startup
  at most every 6 hours unless `JIGIT_DISABLE_UPDATE_CHECK=1` and can be
  disabled with `UiPrefs.check_updates`. Settings → Behaviour → Updates shows
  the current version, result, release notes, install/restart actions.
  `scripts/package-appimage.sh` builds a single `Jigit-<version>-<arch>.AppImage`
  plus local `SHA256SUMS` using appimagetool (`--appimage-extract-and-run`, no
  FUSE); `scripts/package-windows.ps1` builds a portable
  `Jigit-<version>-x86_64-windows.zip`; `scripts/package-macos.sh` builds
  ad-hoc-signed `Jigit.app` bundles (Info.plist, .icns generated with
  `sips`/`iconutil`) and `Jigit-<version>-<arch>.dmg` for both
  `aarch64-apple-darwin` and `x86_64-apple-darwin` (`hdiutil`).
  `.github/workflows/release.yml` runs Linux AppImage matrix on `ubuntu-latest`
  (x86_64) and `ubuntu-24.04-arm` (aarch64), Windows zip on `windows-latest`,
  and macOS DMG matrix on `macos-15-intel` for both `aarch64-apple-darwin`
  (cross-compiled) and `x86_64-apple-darwin` (the arm64 runner pool is avoided
  due to capacity queues) for `v*` tags (and workflow_dispatch artifacts),
  verifies the tag matches
  `Cargo.toml`, collects all files into one release job, generates a combined
  `SHA256SUMS`, and publishes them to the GitHub Release. Workflows use
  Node-24 action majors (`actions/checkout@v7`, `actions/upload-artifact@v7`,
  `actions/download-artifact@v8`, `softprops/action-gh-release@v3`).
  `.github/workflows/ci.yml` runs fmt, clippy and tests on push/PR with
  `actions/checkout@v7`. Windows and
  macOS currently lack the Linux tray integration and `notify-send` desktop
  notifications (tray is a portable no-op outside Linux).
- **Memory profiling:** launch the release binary with an isolated
  `JIGIT_CONFIG_DIR` containing `"demo_enabled": true` and read `VmRSS` from
  `/proc/<pid>/status`; run the `ui_smoke` test binary under a Python
  `resource.getrusage(RUSAGE_CHILDREN)` wrapper for headless peak RSS. Release
  measurements after the optimization pass: ~82–90 MB RSS across demo views
  (`libgallium` software GL ~15 MB, heap ~11 MB, release binary ~12 MB);
  `ui_smoke` peak ~107 MB (debug test binary + CPU rasterizer). Idle RSS stays
  flat over 15 s.
- **Memory/CPU optimizations:** images (avatars, Markdown, repo image previews)
  are decoded on the worker via `imaging::decode_image` with a 16 MP pixel cap
  before textures reach the GUI thread. The file viewer and commit list use
  `ScrollArea::show_rows`; lists on issues/PRs/releases/downloads/commits/owner
  pages are cloned one row at a time instead of cloning whole vectors each
  frame. `RepoOverview` and `RepoFile.content` are shared (`Arc`/`Arc<str>`),
  repeated `account_id`/`repo_full_name`/`avatar_url` values in issues, PRs,
  notifications, commits and comments are interned via `intern::intern`, and
  highlighted lines/code blocks live in a 512-entry cache. HTTP and image cache
  limits are configurable (defaults 256 pages / 6 MiB and 32 images / 16 MiB)
  and resize live from Settings; visible images are still never evicted
  mid-frame. Workspace cache snapshots are serialized on the worker and written
  without cloning the workspace; deleting an account removes its cache file.
  The release profile uses `panic = "abort"` for a smaller binary.
