# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

`flq` is a Rust CLI + Ratatui TUI client for https://quotes.fiatlinux.it. There is no public API documentation: the API was reverse-engineered from the site's Flutter web bundle (`main.dart.js`), so the server is the source of truth, not any spec.

## Versioning

SemVer with a Keep-a-Changelog `CHANGELOG.md`; rules (what is a breaking change, release steps, commit style) are in `VERSIONING.md`. Add a line under `[Unreleased]` for every user-visible change.

## Commands

```sh
cargo build --release          # fast-rebuild profile (incremental, 16 CGUs); binary: target/release/flq
cargo build --profile dist     # slow, full LTO, stripped; use for the copy you install
cargo test                     # all tests (no network needed)
cargo test card::tests::       # one module; or: cargo test <test_name_substring>
cargo clippy --all-targets -- -D warnings   # keep this clean
```

Build speed is deliberate (see `[profile.*]` in `Cargo.toml`): TLS uses `rustls` + `ring`, not aws-lc (its C build cost ~25 s). Don't switch the provider back or add `aws-lc`-pulling features. The crate is one binary; tokio runs `current_thread` only.

Env overrides: `FLQ_DATA_DIR` (queue/avatar cache dir; tests set it), `XDG_CONFIG_HOME` / `XDG_DATA_HOME`. Config is `~/.config/flq/config.toml`, tokens `tokens.json` (0600) in the data dir.

## Architecture

- `main.rs` dispatches: `flq card` is handled **before** constructing `api::Client` so the hot path never initialises reqwest/rustls. Keep it that way. Everything else builds a `Client`, then goes to `tui::run` (default) or `cli::run`.
- `api.rs` — single `Client` (pooled reqwest, bearer auth, single-flight `401 → POST /refresh`). Two bases: API `…/api` and auth `accounts.fiatlinux.it/auth`. Verbs matter and were confirmed from the JS: update = `PUT`, vote = `PUT /votePhrase/{id}`, delete = `DELETE`, partial edits = `PATCH`.
- `model.rs` — deliberately lenient JSON parsing (`from_value`, fields may be missing/string/int). **All user-generated text goes through `model::clean()`** to strip control chars (terminal-escape injection). Do the same for any new text field.
- `tui/` — `app.rs` holds state and the `act()` dispatcher for every `Act`; `ui.rs` is pure drawing (`draw`), `keys.rs` the keymap, `help.rs` help/palette/tour, `mod.rs` the event loop (crossterm EventStream + mpsc `Msg` channel + 100 ms tick, redraw on demand). Network work is spawned and reports back via `Msg`; votes are optimistic with rollback.
- **`tui/keys.rs` `BINDS`/`LEADER` is the single source of truth** for key handling, the footer hint bar, the help screen and the command palette. Add or change a shortcut there only; a test fails on duplicate/shadowed bindings.
- `theme.rs` — `Theme` (`terminal` = ANSI palette, default; `purple`, `light`, `mono`). Use its style helpers, not hard-coded colours.
- `img.rs` + images — three paths: real protocol (kitty / iTerm2 / sixel, chosen in `tui::mod` by probing the terminal via ratatui-image, in `card`/`avatar show` by env-var detection only — no terminal query on the CLI), a braille-glyph truecolor renderer (the fallback; Alacritty gets this), or off. Alacritty has no image protocol; don't try to "fix" that. `prepare_avatar` downsizes/re-encodes before upload.
- `card.rs` — `flq card`. Quotes are popped from an on-disk queue (`<data_dir>/queue.json`, guarded by `File::lock`) with a bounded `seen` list so nothing repeats; when the queue drops below half, a detached `flq card --refill` (own process group) fetches one random page in the background. This disk queue is the one intentional exception to "live API only" — the TUI never caches. Warm runs are ~2 ms; keep the hot path free of network and heavy init.

## Server behaviour to know

- Logged out, `getPhrases` returns only a 50-quote preview (`locked: true`, `total_all` has the real count). The CLI/TUI surface this.
- Avatar upload (`POST /me/avatar`, multipart field `avatar`) currently answers `400 Send the picture as the multipart field 'avatar'` for every request, including curl and the web app's exact request shape; it works from the Android app. Unresolved and apparently server-side — don't spend time "fixing" the client multipart code without new evidence (e.g. a capture of Android's request). Files over ~4 MB get a 413 from nginx.
- `GET /recap` is only the **index** (`{featured_year, years}`); the data is `GET /recap/{year}`. The app shows it as ~20 "stories"; `recap.rs` (`build_slides`) mirrors the app's slide order/conditions and `tui/recap_ui.rs` draws stories + an Overview page. Many stats are absent for some accounts, so every field stays optional.
- Profile: `GET /profile/{id}` (and `/me`) carry `pinned`, `top_quotes`/`recent_quotes`/`recently_added`, `most_commented`, `quoted_with`, `stats`, and the user's `layout` (`order`/`hidden`/`hidden_tabs`, saved with `PUT /me/profileLayout`; ids in `profile.rs`). Pin = `PUT /me/pin {phrase_id}` (null unpins). Notification prefs = `GET`/`PUT /me/notificationPrefs` (the PUT body is the bare `{category: bool}` map, not wrapped). **Sessions live on the auth base**: `GET /me/sessions`, `DELETE /sessions/{id}`, `DELETE /me/sessions` (others). Pin, layout and prefs were verified live by round-tripping your own values.
- No per-quote deep links exist (`o` opens the site root).

## Testing notes

- TUI tests are `#[tokio::test]` (widgets create tasks) and render into `ratatui::backend::TestBackend`; there is an all-themes × sizes × tabs render test, so new UI must survive tiny terminals (< 40×10 shows a guard screen).
- Tests that need a data dir set `FLQ_DATA_DIR` via `std::env::set_var` (unsafe in edition 2024; only one test may own it).
- No authenticated endpoint is covered by tests; write paths (vote/add/comment payloads, avatar) were only verified against the web app's JS and a local one-shot TCP server (`api::tests`).
