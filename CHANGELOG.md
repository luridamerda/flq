# Changelog

All notable changes to this project are documented here.
The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project
follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html); see `VERSIONING.md`.

## [Unreleased]

## [0.2.0] - 2026-12-19

### Added
- Recap tab rebuilt to match the app: 20 "stories" in the app's order, segmented progress bar,
  optional 7 s auto-play (`p`), year switching (`[` / `]`), mouse left/right taps, plus an
  Overview page (`o`) with everything on one screen.
- Profile page rebuilt to match the app: section cards in the layout you chose, pinned quote,
  stat tiles, quotes per year, likes received, Top/Recent/Added tabs, "Often quoted with",
  author-link banner ("Are you … in the quotes?"), other users' profiles (`w` on a quote).
- Pin picker (`p` in Profile, `P` on a quote): search, sort, pin, unpin.
- Customize profile (`l`), notification settings (`n`), signed-in devices (`S`).
- CLI: `flq pin --unpin`.
- `VERSIONING.md` and this changelog.

### Fixed
- Recap showed the year index instead of the recap (`GET /recap` is only the index);
  `flq recap` now prints the real recap.
- `flq sessions` returned 404: sessions live on the auth server.
- Own profile lacked the pinned quote, stats and layout (`/me` only has the account).

## [0.1.0]

Initial release: TUI and CLI for quotes.fiatlinux.it, avatar upload and rendering, themes,
help/palette/tour, and `flq card`.

[Unreleased]: https://github.com/luridamerda/flq/compare/v0.2.0...HEAD
[0.2.0]: https://github.com/luridamerda/flq/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/luridamerda/flq/releases/tag/v0.1.0
