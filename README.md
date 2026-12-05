<p align="center"><img src="assets/icon/uviet.svg" width="128" alt="UViet logo"></p>

# UViet

A Vietnamese input method for macOS, powered by [uvie-rs](https://github.com/uvie-project/uvie-rs).

## Install

1. Open the downloaded DMG and drag UViet into Applications.
2. First launch: right-click UViet in Applications and choose **Open** (it isn't notarized, so Gatekeeper needs a one-time approval).
3. Click **Install** in the UViet window, then add UViet under System Settings → Keyboard → Input Sources.
4. UViet's menu bar icon switches Vietnamese and English, and so does the toggle shortcut (Control+Shift by default).

## Development

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo xtask bundle   # UVietIM.app + UViet.app under target/bundle
```

- UI dev loop: `cargo run -p uviet-ui` (Install is disabled, since there is no bundled input method).
- Input-method dev loop: `cargo xtask install` — bundles, copies UViet.app to ~/Applications and runs its install mode.
- Bundling needs [`cargo-about`](https://github.com/EmbarkStudios/cargo-about): `cargo install --locked --features cli cargo-about`.
- `cargo xtask dmg` packages the disk image; `cargo xtask uninstall` reverses an install.

Rune is pinned to a development revision, with the matching `[patch.crates-io]` entries in `Cargo.toml`.

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for boundaries and invariants.

## Next

- Per-app language selection
- Macros
- Move seeding, which rebuilds a session from a word already in the document, to uvie-rs
- Rewrite earlier words once a later word shows the sentence is English (`this is a test`, `didn't`)
- Guess each sentence's language with Apple's NaturalLanguage and pass it to uvie's context hint
