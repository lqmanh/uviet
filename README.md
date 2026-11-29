# UViet

UViet is a Vietnamese input method for macOS powered by [uvie-rs](https://github.com/uvie-project/uvie-rs).

## Development

The Rust toolchain is pinned in `rust-toolchain.toml`. Useful workspace commands are:

```sh
cargo metadata
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Rune is pinned to a development revision together with its required transitive patches. To install its matching CLI and verify the setup:

```sh
cargo install --git https://github.com/anomalyco/rune --rev a32e89e770f8c8b82bc679b4683426a8fd020544 rune-cli
rune doctor
rune check
```

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for the architectural boundaries and invariants.
