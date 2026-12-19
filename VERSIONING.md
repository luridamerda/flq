# Versioning

`flq` follows [Semantic Versioning 2.0.0](https://semver.org), the way Cargo and most Rust
projects do, and keeps a [Keep a Changelog](https://keepachangelog.com) `CHANGELOG.md`
(the same pairing used by ripgrep, bat, starship and many other CLI tools).

## Version numbers

`MAJOR.MINOR.PATCH`, with the version in `Cargo.toml` as the single source of truth
(`flq --version` and the HTTP `User-Agent` read it from there).

While `MAJOR` is `0` (today) the Cargo convention applies: the **minor** number is the
breaking-change slot, the **patch** number is for everything else.

| Bump | When | Examples |
|------|------|----------|
| MAJOR (`x.0.0`) | Breaking change once `>= 1.0.0` | removed/renamed CLI command or flag, changed `--json` shape |
| MINOR (`0.x.0` while `0.y`, `1.x.0` after) | New user-visible feature (and, before 1.0, anything breaking) | new tab, new command, new key binding |
| PATCH (`0.0.x`) | Bug fix, performance, docs, internal refactor | rendering fix, API verb correction |

## What counts as the public interface

Breaking changes are judged against these, in this order of strictness:

1. **CLI**: command and flag names, exit codes, and the output of `--json` (scripts rely on it).
2. **On-disk formats**: `config.toml`, `tokens.json`, the `flq card` queue file. Changing them
   incompatibly needs a migration or a MAJOR bump.
3. **Key bindings** in `tui/keys.rs`. Rebinding a key is a MINOR change before 1.0 and MAJOR after.
4. Human-readable text output and the look of the TUI are **not** part of the interface.

The server is not ours: when the quotes API changes behaviour, adapting to it is a PATCH
(or MINOR if it exposes a new feature), never a MAJOR.

## Pre-releases

Release candidates use SemVer pre-release tags: `0.3.0-rc.1`. They are tagged but not published
as the default install.

## Changelog

- Every user-visible change adds a line under `## [Unreleased]` in `CHANGELOG.md`, in the
  commit that makes the change.
- Sections: `Added`, `Changed`, `Deprecated`, `Removed`, `Fixed`, `Security`.
- On release, `Unreleased` is renamed to the version and date (`## [0.2.0] - 2026-12-19`), a new
  empty `Unreleased` is added, and the compare links at the bottom are updated.

## Releasing

1. Move the changelog entries under the new version and date.
2. Bump `version` in `Cargo.toml`; `cargo build` refreshes `Cargo.lock`.
3. `cargo test && cargo clippy --all-targets -- -D warnings`.
4. Commit `chore(release): vX.Y.Z`, then create an annotated tag `vX.Y.Z` on that commit.
5. Build the installable binary with `cargo build --profile dist`.

Tags are `v`-prefixed and annotated; a tag is never moved once pushed. A bad release is fixed
by a new PATCH version, not by rewriting the tag.

## Commits

Headers use [Conventional Commits](https://www.conventionalcommits.org) (`feat:`, `fix:`,
`perf:`, `docs:`, `chore:`, `refactor:`, `test:`) so the bump can be read from history:
`fix` → PATCH, `feat` → MINOR, and `!` or a `BREAKING CHANGE` footer → breaking.
