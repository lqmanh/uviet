# Architecture

UViet separates composition policy, operating-system integration, and settings presentation so each can evolve without leaking platform concerns into the others.

## Boundaries

- `uviet-core` owns per-client composition sessions and shared domain/configuration types. It uses `uvie` directly and has no operating-system or UI dependencies.
- `uviet-macos` owns the InputMethodKit lifecycle, client-specific state, text rendering, and platform bundle integration. It does not link Rune.
- `uviet-ui` is the Rune settings application. It does not process live keyboard input or own composition state.
- `xtask` contains build and packaging automation, not production behavior.

Dependencies point toward `uviet-core`; it never depends on a platform adapter or the UI.

## Runtime

The input-method process and settings application are separate. InputMethodKit owns live composition, with independent state for each client.

The settings application never shares mutable engine state with the input method. Configuration crosses the process boundary as a versioned document whose schema and validation live in `uviet-core`. The settings application validates before publishing; the input method validates again on load, and keeps its last valid configuration when a document is invalid or has a version it does not support. A new configuration takes effect only at a session boundary, so an active composition finishes under the rules it started with. The transport between the processes is not yet decided.

Marked text is the baseline rendering path. Global keyboard interception and Accessibility text injection are not fallback mechanisms in the base architecture.

## Invariants

- Only platform adapters interact with keyboard events, text clients, selections, ranges, and focus lifecycle.
- Platform adapters translate between native text units and engine operations; `uviet-core` remains unaware of those units.
- When text or caret state changes outside the session's control, the adapter commits any marked text still shown in the client, then discards engine state. If the client has already removed or altered the marked range, the adapter discards engine state without inserting anything. Outside changes include client deactivation, `commitComposition`, mouse events in the client, and a selection or marked range that no longer matches what the session set.
- Settings changes cannot silently reinterpret an active composition under different rules.
- Rune and its runtime dependencies never enter the input-method process.
- Typed content is never logged by default.
- Alternative input paths, if introduced later, must have exclusive ownership of input for the affected client.
