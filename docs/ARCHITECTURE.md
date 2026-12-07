# Architecture

UViet keeps composition policy, operating-system integration and the app's UI apart, so each can evolve without leaking platform concerns into the others.

## Crates

- `uviet-core`: composition sessions and the settings schema, built directly on `uvie`. It has no OS or UI dependencies, so it stays portable and testable.
- `uviet-i18n`: the shared message catalogs, with no OS dependencies; it takes the language from the caller's settings. It uses `rune-i18n` for catalog lookup and code generation, not Rune's UI runtime.
- `uviet-macos`: the InputMethodKit input method, `UVietIM.app`.
- `uviet-ui`: the UViet app, built with Rune, for settings and installing the input method. It never handles live input.
- `xtask`: build and packaging automation.

Dependencies point toward `uviet-core`, never away from it.

## Runtime

- The input method and the UViet app are separate processes, so the UI can't disrupt typing.
- The input method runs whenever UViet is the input source, so it draws the menu bar language icon. The app runs only while open.
- macOS loads input methods only from `~/Library/Input Methods` or `/Library/Input Methods`, so the app carries the input method and installs it there.
- Each client gets its own session, so composition state never leaks between apps.
- Vietnamese and English are modes of one input method rather than separate input sources, so the input method stays active in every app and owns the switch.
- Settings live in `$XDG_CONFIG_HOME` (default `~/.config/uviet/settings.json`), validated by `uviet-core`. The app replaces the file atomically; the input method re-reads it when a client activates and when the menu opens, and an invalid file leaves the last valid settings in force.
- With Language per app on, the input method sets an app's language when that app becomes active: the fixed one from settings, otherwise the one last used there, which it keeps in `$XDG_STATE_HOME/uviet/app-languages.json`.
- Developer mode adds diagnostic tools to the app; when Recent keys is set, the input method keeps the last N key records in memory, and the menu saves them to `$XDG_STATE_HOME/uviet/recordings/` (default `~/.local/state/uviet/recordings/`) and starts a fresh buffer.
- Composition renders as plain text where the app can report and replace the text around the caret, so apps draw no composition underline. Elsewhere, such as in terminals, it renders as marked text. Global key interception and Accessibility injection aren't used, because they need extra permissions and race with apps.
- Only the latest major macOS release is supported, built with Command Line Tools rather than Xcode.

## Invariants

- Only platform adapters touch keyboard events, text clients, selections and native text units.
- `uviet-core` describes outcomes independently of rendering (text to show, text to commit, a key to pass through), so any input path can render them.
- When text or the caret changes outside the session's control, the composition ends without losing or duplicating typed text.
- The session continues a word already in the document only when it can reproduce that word, so existing text is never rewritten into something the user didn't type.
- A Rust panic never unwinds into Objective-C: the session resets and typing continues.
- Settings changes apply only at session boundaries, so an active composition never switches rules mid-word.
- Rune's UI runtime never enters the input-method process, which stays small and stable; `uviet-i18n` uses only the standalone `rune-i18n` crate.
- Typed content is never logged by default: the recent-key buffer is opt-in, stays in memory, and is saved only from the menu.
- An alternative input path, if ever added, owns input exclusively for the clients it serves.
