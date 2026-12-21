# Changelog

All notable changes to this project are documented here.
The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project
follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html); see `VERSIONING.md`.

## [Unreleased]

## [0.3.0] - 2026-12-21

### Added
- **Dual-mode client.** `api::Client` picks `Mode::App` or `Mode::Dev` once at startup from
  whatever is in `tokens.json`. App mode is the Flutter app's API at `/api/*` + `/auth/*`
  with Bearer tokens and the three `X-Client-*` headers the 2.5.0 APK stamps on every
  request. Dev mode is the developer API at `/api/v1/*` with `X-API-Key`.
- `flq login <user>` (app mode) and `flq key` (dev mode), each the only entry point for
  its mode. `flq whoami` prints the active mode, and in dev mode also the key's name,
  scopes and expiry.
- `flq daily [--date]` and `D` in the TUI: the quote of the day.
- `E` in the TUI edits a quote you added.
- `src/app_login.rs` owns the three `X-Client-*` header values (identifying as the 2.5.0
  APK) and the `/auth/login` + `/auth/register` HTTP calls.

### Changed
- **Breaking:** `tokens.json` schema. App mode now writes `access_token` / `refresh_token`
  (0.2 wrote `access` / `refresh`); old field names are still accepted via `serde(alias)`,
  so no manual migration is needed. Dev mode writes `api_key` instead.
- Model parsing is lenient about both the app's shape (`can_edit`, `creator_username`,
  `phrase_count`) and the v1 shape (`mine`, `added_by.username`, `quote_count`) on the
  same `Quote` / `Comment` / `Author` struct.
- `config.toml`: `api` is the app base (`https://quotes.fiatlinux.it/api`); dev mode adds
  `/v1` on the fly. A legacy `/api/v1` base from 0.3-preview files is trimmed back on load.

### Developer API caveats (dev mode)
- No recap, no notifications, no mutes, no destructive quote/author/comment ops, no pin or
  profile layout, no avatar upload, no register, no change-password, no sessions, no
  health, no users, no usage telemetry. Those features refuse with a clear "only available
  with `flq login`" message - switch modes with `flq logout` + `flq login`.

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

[Unreleased]: https://github.com/luridamerda/flq/compare/v0.3.0...HEAD
[0.3.0]: https://github.com/luridamerda/flq/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/luridamerda/flq/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/luridamerda/flq/releases/tag/v0.1.0
