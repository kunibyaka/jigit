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
- **Code & README.** File tree with last-commit info, syntax-highlighted text and image viewer, file history, rendered Markdown (alerts, footnotes, images), in-app file editing with commit messages, local working copy panel (inspect, changed files/diff, stage/unstage, branch create, clone, pull, checkout, commit, push via git), language breakdown and fork upstream navigation.
- **Commits & releases.** Full commit history with additions/deletions, in-app diff viewer, total commit count, lazy-loaded releases with Markdown notes, asset downloads, and release create/edit/delete plus asset upload.
- **Issues & pull requests.** Search, status/label filters, progressive loading, detail pages with timelines, CI checks and workflow/pipeline jobs with logs, rerun and cancel, reactions, conversation subscriptions, avatars, comments, labels, assignees, milestones, reviews with inline replies/editing, resolvable review threads in the diff, merge, and pull request Files changed / Commits tabs. Tracked Issues/PR lists support saved searches and bulk close/reopen.
- **Global search.** Search issues, pull requests and users across all connected forges (Enter in the top search box).
- **Profiles & repo actions.** Click any owner, commit author or commenter to view their profile and repositories (users and organizations). Track repositories, star/watch/fork, and create or delete repositories. GitHub, Codeberg/Forgejo, generic Gitea and GitLab are supported; token scopes are shown and Forgejo OAuth tokens refresh automatically.
- **Downloads tab.** Queue with parallel limit and speed cap, live speed, progress, pause/resume, resume after restart, SHA-256 verification, cancellation, source repository/release links, retry and open-file actions.
- **Made to feel right.** Five themes, **Ctrl+K command palette**, complete English/Russian localization, configurable UI zoom/scroll speed/system theme, remappable shortcuts, optional Vim mode, offline workspace cache, grouped notifications with mentions filter, keyboard navigation, local mute/snooze, **system tray** (unread count, show/refresh/downloads/settings/quit, close-to-tray), desktop entry with full icon set, configurable refresh/cache/proxy/desktop notifications, accessible controls, and secrets stored in the OS keyring.

## Run

```bash
cargo run --release
```

To install Jigit with its desktop entry and icon (Linux, per-user):

```bash
./scripts/install-desktop.sh
```

Set `JIGIT_CONFIG_DIR=/some/folder` to keep configuration and fallback tokens in a custom directory.

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

## License

MIT
