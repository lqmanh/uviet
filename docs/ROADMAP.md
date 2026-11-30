# UViet roadmap

Each slice ships usable behavior on its own. Architectural boundaries and invariants live in [docs/ARCHITECTURE.md](ARCHITECTURE.md); this file records what each slice delivers and the decisions carried forward.

## 1 — Input-method walking skeleton (complete)

The thinnest end-to-end path: select UViet as an input source, type Telex, see the word as marked text, and have it committed correctly.

Decisions carried forward:

- The engine is uvie `=3.1.6` used directly; uvie-mac and uvie-host are behavioral references only, never dependencies.
- One composition session per IMK client, held on the controller; there is no process-global engine.
- Marked text is the baseline rendering path. Global keyboard interception and Accessibility text injection are not fallbacks.
- Committed text is immutable in this host, so the engine runs with cross-word rewrites disabled.
- Outside changes (client deactivation, `commitComposition`) commit the shown text exactly as rendered, then reset the session. A Rust panic never unwinds into Objective-C: guarded recovery resets the session and clears the client's marked range.
- Keys classify by their character; only Backspace, Escape and Return are mapped by key code.
- The bundle identity `io.github.lqmanh.inputmethod.UViet` lives in the plist template, the single source the runtime and xtask read; a test pins the registered controller class name to it.
- The controller class is registered explicitly at process start: objc2 registers `define_class!` classes lazily, and the binary only links them through that call.
- Settings are hard-coded: Telex with the English dictionary override on, every other engine option off.
- The manual per-app compatibility matrix was dropped; application compatibility moves to slice 4 as an automated harness.
- Platform support: the latest major macOS release only, built with Command Line Tools, without Xcode.

## 2 — Daily-driver input method

The engine runs the daily-driver combo, hard-coded until slice 3's settings transport: Telex with modern orthography and the English dictionary override on, quick-start, quick-Telex and relaxed coda off. Compositions render as plain marked text — no underline. One input source with a static menu icon; Control+Shift, pressed and released without any other key, flips the process-wide language — one value shared by every client session — committing a live composition first. Per-app language memory replaces the global in slice 4, built in the IM rather than inherited from the OS.

## 3 — Settings

A versioned settings document whose schema and validation live in uviet-core, transported to the input-method process; the Rune settings application; input-method installation managed from the app. A new configuration takes effect only at a session boundary. The input method also draws the menu bar language icon itself (`menubar-vi.tiff` / `menubar-en.tiff`, switching with the language) — it is the process that is always running — and its menu opens the Rune settings app.

## 4 — Application compatibility and parity

An automated harness drives real applications through the typing script — compose, edit, restore, commit, click away mid-word, switch apps mid-word, shortcuts, English — and records lost, duplicated or misplaced characters. Before building per-app workarounds, survey uvie-mac's fallback and excluded-app lists and other Vietnamese input methods (EVKey, GoTiengViet, UniKey) for the applications that historically need them. The survey informs the per-app workarounds; already committed here: per-app language memory, IM-managed (the session restores its language when a client activates). The findings decide the rest: guarded direct replacement, editing recently committed words, and macros.
