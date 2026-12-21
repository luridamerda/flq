# flq

A fast terminal client for [quotes.fiatlinux.it](https://quotes.fiatlinux.it).

![flq](docs/screenshot.svg)

*Sample data, purple theme.*

> [!WARNING]
> **This is mostly slop**, made for fun (and because the web UI was unusable). It works
> for me, no promises for you.

## Get it

```sh
cargo build --release          # fast rebuilds; binary lands in target/release/flq
cargo build --profile dist     # slower, fully-stripped build for the copy you install
```

## Use it

Pick a sign-in mode:

```sh
flq login <user>   # App mode (default, full feature set).
flq key            # Developer API mode if you don't need the app's bloat.
```

Everything in the TUI is also a command (`flq --help`)

## License

[MIT](LICENSE)
