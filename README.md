<h1 align="center">Jigit</h1>

<p align="center">
  A native desktop client for GitHub and Codeberg — repositories, issues,<br>
  pull requests, commits and releases in one calm, fast interface.
</p>

<p align="center">
  <img src="docs/screenshot.png" alt="Jigit repository page in the Orchid theme" width="100%">
</p>

## Features

- **Multi-account workspace.** GitHub and Codeberg/Forgejo side by side, with an aggregated All accounts dashboard and quick account switching.
- **Repository browser.** Sorting, forge-wide search, and URL search: paste a repository link and open it directly in Jigit.
- **Code & README.** File tree with deferred last-commit loading, full-width language bar above the latest-commit row (clickable author), syntax-highlighted text and image viewer, file history, rendered Markdown (alerts, footnotes, images), in-app file editing with commit messages, local working copy panel (inspect, changed files/diff, stage/unstage/discard/discard all, per-hunk staging, merge/rebase with abort/continue, conflict state and open-in-editor actions, branches with deletion, paginated recent commits with local diff, commit & push, clone/fetch/pull/checkout/push via git with per-repository clone links, open-folder action and conflict hints), language breakdown and fork upstream navigation.
- **Commits & releases.** Full commit history with additions/deletions, CI status dots on commits (latest commit, Commits tab, file history, PR commits and commit detail) that open a popover with each check's state, description and clickable check name linking to the run, in-app diff viewer, total commit count, lazy-loaded releases with Markdown notes, asset downloads, a separate **Tags** section (including tags without a GitHub/GitLab/Forgejo release, with commit metadata and source ZIP/TAR downloads), an in-app tag page (metadata, view commit, browse repository files at the tag, archives, open on forge), and release create/edit/delete plus asset upload.
- **Issues & pull requests.** Search, status/label filters, progressive loading, Codeberg-style two-column issue and pull request pages (comment cards, merged activity fallback, metadata/participants/notifications/reference/actions sidebar; PR sidebar also carries reviewers, checks/jobs and merge/draft controls), detail pages with timelines, CI checks and workflow/pipeline jobs with logs, rerun/cancel, auto-refresh while pending, completion notifications, reactions on issues/PRs and comments, comment deletion and editing, Markdown Write/Preview tabs and persisted comment/composer drafts, @mention autocomplete from assignees, authors and discussion participants, conversation subscriptions, avatars, comments, labels, assignees, requested reviewers, draft toggle, milestones, reviews with inline replies/editing, resolvable review threads in the diff, merge, and pull request Files changed / Commits tabs with unified or side-by-side diff layout. Repository Issues and Pull requests tabs have a New issue / New pull request button that opens a GitHub/Codeberg-style two-column composer prefilled with the repository and default branch: a large title field, a full-width Markdown editor with Write/Preview tabs and formatting toolbar (headings, bold, italic, code, link, quote, lists, task list), submit/create button, and a right sidebar for repository/account plus PR branches and local-git push options. Tracked Issues/PR lists support saved searches, bulk close/reopen and keyboard navigation.
- **Global search.** One unified search box in the top bar (Ctrl+F or `/`) searches repositories, issues, pull requests, code and users across all connected forges when you press Enter; supports qualifiers (`is:pr`, `is:issue`, `author:`, `repo:`), bare `owner/repo` shorthand to search issues/PRs inside one repository, recent history, direct navigation to matched repositories/issues/PRs/code files, each result labelled with its source forge and instance host (e.g. GitHub · github.com, Codeberg · codeberg.org), instance filter chips (multi-select forge/host instances, All instances to reset), and filters the Repositories page locally while typing.
- **Profiles & repo actions.** Click any owner, commit author or commenter to view their profile and repositories (users and organizations). Track repositories, star/watch/fork, and create repositories (from the Repositories page, the top `+` menu or the command palette) in a personal account or organization/group namespace with optional README, .gitignore and license templates, edit repository settings (description, homepage, topics, default branch, archive/unarchive, rename and transfer with an owner picker), or delete them. GitHub, Codeberg/Forgejo, generic Gitea and GitLab are supported, including nested GitLab group paths (GitLab issue/MR subscriptions and Forgejo review threads, subscriptions and Actions jobs/logs/rerun/cancel via the API where available); write actions are permission-aware (read-only/foreign repositories hide release creation, asset upload, file editing, repository deletion, issue/PR editing, labels/assignees/milestone edits, reviewer/draft/merge controls, CI rerun/cancel and review-thread resolution); token scopes are shown (with a Check token action to refresh them), Forgejo OAuth tokens refresh automatically, and removing an OAuth account best-effort revokes its token where supported.
- **Downloads tab.** Queue with parallel limit and speed cap, live speed, progress, pause/resume, resume after restart, SHA-256 verification, cancellation, source repository/release links, retry and open-file actions.
- **Made to feel right.** Compact icon-driven interface with internal line icons, an icon-only sidebar by default (drag the right edge or use the bottom arrow to expand/collapse; labels appear when wide enough; account switcher popup, bottom settings gear), icon top bar, repository header overflow menu with Fork/Copy link (always populated, with a forge web-link fallback when repo metadata is unavailable) plus admin settings/delete, overflow menus (`⋯`) for secondary actions, reaction pickers, a dedicated **Local git** repository tab, tabbed Settings and search history in a popover. Five themes, **Ctrl+K command palette** (including current-repository actions), complete English/Russian localization, configurable UI zoom/scroll speed/system theme, accent presets, text size, compact/comfortable/spacious density and a custom sidebar background color, an animated search field that expands from the magnifier/Ctrl+F (or `/` in Vim mode) and collapses when empty, single page titles (the top bar carries the view name; inner pages avoid duplicate headings), compact inline None metadata and single-line empty states, collapsible Advanced settings, side-by-side diffs, `?` shortcut cheat sheet, remappable shortcuts, optional Vim mode, offline workspace cache, grouped notifications with mentions filter, keyboard navigation (lists and notifications), local mute/snooze/unread, open issue/PR notifications inside Jigit and desktop notification actions, **system tray** (unread count, notifications, show/refresh/downloads/settings/quit, close-to-tray), desktop entry with full icon set, configurable refresh/cache/proxy/desktop notifications, in-app update checks against GitHub Releases with verified Linux AppImage self-update, accessible controls, and secrets stored in the OS keyring.

## Run

```bash
cargo run --release
```

To install Jigit with its desktop entry and icon (Linux, per-user):

```bash
./scripts/install-desktop.sh
```

Set `JIGIT_CONFIG_DIR=/some/folder` to keep configuration and fallback tokens in a custom directory.

## Releases

Pushing a version tag builds and publishes packages for all supported desktop platforms on GitHub Actions:

```bash
git tag v0.2.0
git push origin v0.2.0
```

The release workflow produces:

- Linux: `Jigit-<version>-x86_64.AppImage` and `Jigit-<version>-aarch64.AppImage` (single-file AppImages, built on x86_64 and arm64 runners; in-app verified self-update works when running the AppImage);
- Windows: `Jigit-<version>-x86_64-windows.zip` (portable executable);
- macOS: `Jigit-<version>-aarch64.dmg` and `Jigit-<version>-x86_64.dmg` (ad-hoc signed app bundles with drag-to-Applications layout, both built on `macos-15-intel` runners — the arm64 target is cross-compiled to avoid arm64 runner capacity queues);
- a combined `SHA256SUMS` file for all assets.

The workflow also verifies that the tag matches the version in `Cargo.toml`. You can build packages locally with `./scripts/package-appimage.sh` (Linux), `./scripts/package-macos.sh` (macOS), or `./scripts/package-windows.ps1` (Windows). In-app update checks compare against the latest GitHub Release and can verify and install the Linux AppImage from **Settings → Behaviour → Updates**.

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

## License

MIT
