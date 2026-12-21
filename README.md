# flq

A fast terminal client for [quotes.fiatlinux.it](https://quotes.fiatlinux.it). Read, vote, comment and add quotes without leaving your shell.

![flq](docs/screenshot.svg)

*Sample data, purple theme.*

> [!WARNING]
> **This is mostly slop**, made for fun (and because the web UI was unusable). It works for me, no promises for you.

## Get it

```sh
cargo build --release     # binary lands in target/release/flq
```

## Use it

Two sign-in options — pick whichever fits:

```sh
flq login <user>   # app mode: username + password. Full feature set (recap, notifications,
                   # mutes, sessions, destructive ops). The same login the Android app does.
flq key            # dev mode: paste a developer API key (app: Settings → Developer).
                   # Read-and-write quotes/comments/votes/authors only; no password needed,
                   # great for CI. `FLQ_API_KEY=…` on the environment also works.

flq                # the TUI. Press ? for every shortcut, : for the command palette
flq card           # one quote, printed instantly. Nice in your .bashrc / config.fish
flq whoami         # which mode you are in, and (dev mode) the key's name/scopes/expiry
```

Everything in the TUI is also a command: `flq --help`, and add `--json` if you want to script it.

## Good to know

- **Themes:** press `T` in the TUI, or set `theme` in `~/.config/flq/config.toml` (`terminal`, `purple`, `light`, `mono`).
- **Images:** real pictures in kitty, WezTerm, Ghostty, foot, Konsole and iTerm2. Everywhere else (Alacritty, for one) you get a high-res glyph rendering instead.
- **`flq card`** keeps a small queue of quotes on disk, so it never waits for the network and never repeats one. `flq card --help` has the styles.

## License

[MIT](LICENSE)
