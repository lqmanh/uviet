# Architecture

UViet keeps composition policy, operating-system integration and the settings UI apart, so each can evolve without leaking platform concerns into the others.

## Crates

- `uviet-core`: composition sessions and shared configuration, built directly on `uvie`. It has no OS or UI dependencies, so it stays portable and testable.
- `uviet-macos`: the InputMethodKit input method.
- `uviet-ui`: the Rune settings app. It never handles live input.
- `xtask`: build and packaging automation.

Dependencies point toward `uviet-core`, never away from it.

## Runtime

- The input method and the settings app are separate processes, so the UI can't disrupt typing.
- Each client gets its own session, so composition state never leaks between apps.
- Vietnamese and English are modes of one input method rather than separate input sources. The input method stays active in every app, so it can remember the mode per app.
- Settings cross the process boundary as a versioned document validated by `uviet-core` on both sides. An invalid or unsupported document is ignored in favor of the last valid one. The transport isn't decided yet.
- Composition renders as marked text. Global key interception and Accessibility injection aren't used, because they need extra permissions and race with apps.

## Invariants

- Only platform adapters touch keyboard events, text clients, selections and native text units.
- `uviet-core` describes outcomes independently of rendering (text to show, text to commit, a key to pass through), so any input path can render them.
- When text or the caret changes outside the session's control, visible marked text is committed, then the session resets. If the client already changed the marked range, the session just resets. Typed text is never lost or duplicated.
- Settings changes apply only at session boundaries, so an active composition never switches rules mid-word.
- Rune never enters the input-method process, which stays small and stable.
- Typed content is never logged by default.
- An alternative input path, if ever added, owns input exclusively for the clients it serves.
