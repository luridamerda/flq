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

```sh
flq login <user>   # without logging in you only see a 50-quote preview
flq                # the TUI. Press ? for every shortcut, : for the command palette
flq card           # one quote, printed instantly. Nice in your .bashrc / config.fish
```

Everything in the TUI is also a command: `flq --help`, and add `--json` if you want to script it.

## Good to know

- **Themes:** press `T` in the TUI, or set `theme` in `~/.config/flq/config.toml` (`terminal`, `purple`, `light`, `mono`).
- **Images:** real pictures in kitty, WezTerm, Ghostty, foot, Konsole and iTerm2. Everywhere else (Alacritty, for one) you get a high-res glyph rendering instead.
- **`flq card`** keeps a small queue of quotes on disk, so it never waits for the network and never repeats one. `flq card --help` has the styles.

## License

[MIT](LICENSE)
