# AGENTS.md

Instructions for AI agents and human contributors working in this repository.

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
   `worker.rs` and reacts to `Event` values. Network calls and keyring access
   belong in the worker.
4. **Secrets stay out of config files.** Tokens go through `storage::TokenStore`.
   `accounts.json` holds only non-secret metadata.
5. **Palette discipline.** Use `theme::Palette` for every color. Do not scatter
   raw `Color32` literals in UI modules. Follow [DESIGN.md](DESIGN.md).
6. **Small, compiling commits.** Each commit should build and pass
   `cargo test`. Prefer `cargo fmt` and `cargo clippy` before committing.

## Verification checklist

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build
```

## Scope for now

Implement only the **GitHub** and **Codeberg** adapters. Design interfaces so
that generic Forgejo/Gitea, GitLab, or other backends can be added later, but
do not add half-finished adapters ahead of the core features.
