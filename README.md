<p align="center"><img src="assets/icon/uviet.svg" width="128" alt="UViet logo"></p>

# UViet

A Vietnamese input method for macOS, powered by [uvie-rs](https://github.com/uvie-project/uvie-rs).

## Development

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo xtask --help   # build and packaging tasks
```

To try the input method, run `cargo xtask install`, then add UViet under System Settings > Keyboard > Input Sources. After a code change, run it again and switch input sources away and back.

The settings app uses a development revision of [Rune](https://github.com/anomalyco/rune). To check your setup, install the CLI at the revision pinned in `Cargo.toml`:

```sh
cargo install --git https://github.com/anomalyco/rune --rev <pinned-rev> rune-cli
rune doctor
rune check
```

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for boundaries and invariants.
