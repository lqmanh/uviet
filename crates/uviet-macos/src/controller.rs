use std::cell::{Cell, RefCell};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

use objc2::rc::{Allocated, Retained};
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, define_class, msg_send};
use objc2_app_kit::{NSEvent, NSEventMask, NSEventType};
use objc2_foundation::{NSRange, NSUInteger};
use objc2_input_method_kit::{IMKInputController, IMKServer};
use uviet_core::{Disposition, Edit, Key, KeyEvent, Outcome, Session, Settings};

use crate::client::{
    apply_edits, bundle_identifier, client_state, insert_confirmed, not_found_range, read_prefix,
    replace_range, selected_range, text_range, writable_at_start,
};
use crate::event::{map_event, toggle_chord};
use uviet_core::recording::{self, BoundaryEvent, FallbackReason};

/// The language is global, shared by every client: English passes every
/// key through, Vietnamese composes. Per-app memory replaces it in slice 4.
static ENGLISH: AtomicBool = AtomicBool::new(false);

pub(crate) fn is_english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

pub(crate) fn set_english(on: bool) {
    ENGLISH.store(on, Ordering::Relaxed);
    crate::menubar::refresh();
}

/// The settings file's modification time, or None while it is missing.
fn settings_mtime() -> Option<SystemTime> {
    Settings::path()
        .and_then(|path| std::fs::metadata(path).ok())
        .and_then(|metadata| metadata.modified().ok())
}

thread_local! {
    /// The last valid settings and the mtime they were read from, shared by
    /// every controller: IMK runs them all on the main thread.
    static SETTINGS: RefCell<Option<(Settings, Option<SystemTime>)>> = const { RefCell::new(None) };
}

/// The last valid settings, re-read when the file has changed. An invalid
/// file keeps them (or the defaults before any valid read) and is retried
/// next time, since its mtime isn't cached.
pub(crate) fn current_settings() -> Settings {
    SETTINGS.with(|cache| {
        let mtime = settings_mtime();
        {
            let cached = cache.borrow();
            if let Some((settings, _)) = cached.as_ref().filter(|(_, read_at)| *read_at == mtime) {
                return settings.clone();
            }
        }
        match Settings::read() {
            Ok(settings) => {
                let changed = {
                    let cached = cache.borrow();
                    cached
                        .as_ref()
                        .is_some_and(|(cached, _)| *cached != settings)
                };
                if changed {
                    recording::settings(&settings);
                }
                *cache.borrow_mut() = Some((settings.clone(), mtime));
                settings
            }
            Err(_) => {
                eprintln!("UViet: settings unreadable, keeping the last valid settings");
                cache
                    .borrow()
                    .as_ref()
                    .map_or_else(Settings::default, |(settings, _)| settings.clone())
            }
        }
    })
}

/// The text this controller wrote directly and the caret it expects after
/// that text. `None` means no direct composition is being tracked.
struct DirectState {
    prefix: String,
    caret: NSUInteger,
    /// The length of the app's inline suggestion selected at the caret.
    suggestion: NSUInteger,
    /// The caret read back after an insert was not believable, so the next
    /// key leaves the written text alone and continues in marked text.
    untrusted: bool,
}

fn utf16_len(text: &str) -> NSUInteger {
    text.encode_utf16().count()
}

fn replace_composition(client: &AnyObject, state: &mut DirectState, text: &str) {
    let length = utf16_len(&state.prefix);
    if length == 0 {
        // Nothing is tracked before the caret. Insert at the client's own
        // caret, then confirm it landed where the tracked caret says.
        let expected = state.caret + utf16_len(text);
        replace_range(client, not_found_range(), text);
        if insert_confirmed(client, expected) {
            state.caret = expected;
        } else {
            state.untrusted = true;
        }
    } else {
        let start = state.caret - length;
        // The app may have selected an inline suggestion at the caret;
        // typing over the word replaces both.
        replace_range(client, NSRange::new(start, length + state.suggestion), text);
        state.caret = start + utf16_len(text);
    }
    state.suggestion = 0;
    state.prefix = text.to_string();
}

/// Whether this key starts a fresh word: no tracked word, or a caret that
/// moved. A selection starting at the tracked caret is the app's inline
/// suggestion, so it continues the word.
fn needs_seed(state: Option<&DirectState>, range: NSRange) -> bool {
    state.is_none_or(|state| state.caret != range.location)
}

pub struct Ivars {
    session: RefCell<Session>,
    /// Both chord modifiers are held and no key has intervened since.
    chord_armed: Cell<bool>,
    /// The settings this controller's session was built from.
    settings: RefCell<Settings>,
    direct: RefCell<Option<DirectState>>,
    /// The client app identifier for recordings. The outer `None` means it
    /// has not been read yet; it is cached per activation.
    app: RefCell<Option<Option<String>>>,
}

define_class!(
    // SAFETY:
    // - The superclass `IMKInputController` is designed for subclassing.
    // - `UVietInputController` does not implement `Drop`.
    #[unsafe(super(IMKInputController))]
    #[name = "UVietInputController"]
    #[ivars = Ivars]
    pub struct UVietInputController;

    impl UVietInputController {
        // Method bodies declared through `define_class!` cannot use early
        // `return`: the macro converts only the tail expression, so the
        // real logic lives in the helper methods below.

        // InputMethodKit allocates the controller itself, so the ivars
        // must be set before the superclass initializer runs.
        #[unsafe(method_id(initWithServer:delegate:client:))]
        fn init_with_server_delegate_client(
            this: Allocated<Self>,
            server: Option<&IMKServer>,
            delegate: Option<&AnyObject>,
            input_client: Option<&AnyObject>,
        ) -> Option<Retained<Self>> {
            let settings = current_settings();
            let this = this.set_ivars(Ivars {
                session: RefCell::new(Session::new(settings.to_config())),
                chord_armed: Cell::new(false),
                settings: RefCell::new(settings),
                direct: RefCell::new(None),
                app: RefCell::new(None),
            });
            // SAFETY: the superclass initializer is invoked on a fully
            // allocated instance with the arguments InputMethodKit passed.
            unsafe {
                msg_send![
                    super(this),
                    initWithServer: server,
                    delegate: delegate,
                    client: input_client,
                ]
            }
        }

        // The mask beyond keyDown forfeits InputMethodKit's default mouse
        // handling, so click-to-commit is dispatched in `handle_event`.
        #[unsafe(method(recognizedEvents:))]
        fn recognized_events(&self, _sender: Option<&AnyObject>) -> NSUInteger {
            (NSEventMask::KeyDown
                | NSEventMask::FlagsChanged
                | NSEventMask::LeftMouseDown)
                .bits() as NSUInteger
        }

        #[unsafe(method(handleEvent:client:))]
        fn handle_event(&self, event: Option<&NSEvent>, client: Option<&AnyObject>) -> bool {
            match (event, client) {
                (Some(event), Some(client)) => self.handle_any(event, client),
                _ => false,
            }
        }

        #[unsafe(method(activateServer:))]
        fn activate_server(&self, sender: Option<&AnyObject>) {
            // Activation is a session boundary: commit anything a previous
            // context left behind, then forget tracked text.
            self.ivars().app.replace(None);
            self.finish_with_client(sender, BoundaryEvent::Activate);
            self.reload_settings();
            // Re-apply the menu bar state in case the input-source
            // notification was missed.
            crate::menubar::update_visibility();
            // SAFETY: plain superclass call with the original arguments.
            // The activation state machine stays InputMethodKit's own.
            unsafe { msg_send![super(self), activateServer: sender] }
        }

        #[unsafe(method(commitComposition:))]
        fn commit_composition(&self, sender: Option<&AnyObject>) {
            // This method owns the commit entirely, so super is not called.
            self.finish_with_client(sender, BoundaryEvent::Commit);
        }

        #[unsafe(method(deactivateServer:))]
        fn deactivate_server(&self, sender: Option<&AnyObject>) {
            self.finish_with_client(sender, BoundaryEvent::Deactivate);
            // SAFETY: plain superclass call with the original arguments.
            // The activation state machine stays InputMethodKit's own.
            unsafe { msg_send![super(self), deactivateServer: sender] }
        }
    }
);

impl UVietInputController {
    fn handle_any(&self, event: &NSEvent, client: &AnyObject) -> bool {
        match event.r#type() {
            NSEventType::KeyDown => {
                // A real key makes the held modifiers a shortcut, not a
                // toggle chord.
                self.ivars().chord_armed.set(false);
                self.handle_key(event, client)
            }
            NSEventType::FlagsChanged => {
                self.handle_flags_changed(event, client);
                false
            }
            NSEventType::LeftMouseDown => {
                self.ivars().chord_armed.set(false);
                // The caret is about to move somewhere the session cannot
                // track: end the composition, then let the click land.
                self.finish_with_client(Some(client), BoundaryEvent::Click);
                false
            }
            _ => false,
        }
    }

    fn handle_key(&self, event: &NSEvent, client: &AnyObject) -> bool {
        self.guarded(Some(client), false, || {
            let key = map_event(event);
            // English passes every key through; chords insert or delete
            // text the engine never sees. Both end the composition instead
            // of seeding it.
            if is_english() || key.chord {
                let boundary = if is_english() {
                    BoundaryEvent::EnglishPassthrough
                } else {
                    BoundaryEvent::Shortcut
                };
                self.finish_session(Some(client), boundary);
                return false;
            }
            recording::begin_key(key.key);
            // A composing session with no direct tracking is marked text.
            let marked = self.ivars().direct.borrow().is_none()
                && self.ivars().session.borrow().is_composing();
            if marked {
                recording::mark_composition();
                self.handle_marked_key(client, key)
            } else {
                self.handle_direct_key(client, key)
            }
        })
    }

    /// The client app identifier, read once per activation. A recording can
    /// start mid-activation, so the first key reads it then.
    fn app_identifier(&self, client: &AnyObject) -> Option<String> {
        let mut cached = self.ivars().app.borrow_mut();
        if cached.is_none() {
            *cached = Some(bundle_identifier(client));
        }
        cached.clone().flatten()
    }

    /// Finish a recorded key from the session's current state.
    fn record_key_end(&self, client: &AnyObject, consumed: bool) {
        if !recording::is_recording() {
            return;
        }
        let app = self.app_identifier(client);
        let session = self.ivars().session.borrow();
        recording::end_key(
            app,
            consumed,
            session.raw_keys(),
            session.shown(),
            consumed.then(|| client_state(client)),
        );
    }

    fn handle_marked_key(&self, client: &AnyObject, key: KeyEvent) -> bool {
        let outcome = self.ivars().session.borrow_mut().handle(key);
        apply_edits(client, &outcome.edits);
        let consumed = outcome.disposition == Disposition::Consume;
        self.record_key_end(client, consumed);
        consumed
    }

    fn handle_direct_key(&self, client: &AnyObject, key: KeyEvent) -> bool {
        // Backspace always belongs to the client: Chromium apps run it
        // natively even when it is consumed, so editing the tracked word would
        // delete twice. Escape does too when nothing is tracked, since seeding
        // would rewrite the word with canonical keys.
        let tracked = self.ivars().direct.borrow().is_some();
        if key.key == Key::Backspace || (!tracked && key.key == Key::Escape) {
            self.ivars().direct.replace(None);
            self.ivars().session.borrow_mut().reset();
            self.record_key_end(client, false);
            return false;
        }
        // The caret read back after the last insert was not believable, so no
        // replacement range can be trusted. What is written stays as typed.
        if self
            .ivars()
            .direct
            .borrow()
            .as_ref()
            .is_some_and(|state| state.untrusted)
        {
            return self.fall_back_to_marked(client, key, FallbackReason::CaretUntrusted);
        }
        let Some(range) = selected_range(client) else {
            return self.fall_back_to_marked(client, key, FallbackReason::CaretUnavailable);
        };
        recording::note_before_selection(text_range(range));
        if needs_seed(self.ivars().direct.borrow().as_ref(), range) {
            if range == NSRange::new(0, 0) && !writable_at_start(client) {
                return self.fall_back_to_marked(client, key, FallbackReason::StartUnverified);
            }
            // Typing over a selection starts a fresh word: the first insert
            // replaces the selection at the client's own caret, so there is
            // no text before it to seed.
            let prefix = if range.length == 0 {
                let Some(prefix) = read_prefix(client, range.location) else {
                    return self.fall_back_to_marked(client, key, FallbackReason::PrefixUnreadable);
                };
                recording::note_prefix(&prefix);
                prefix
            } else {
                String::new()
            };
            let seeded = {
                let mut session = self.ivars().session.borrow_mut();
                if prefix.is_empty() {
                    session.reset();
                    true
                } else {
                    session.seed(&prefix)
                }
            };
            if !seeded {
                return self.fall_back_to_marked(client, key, FallbackReason::SeedRejected);
            }
            self.ivars().direct.replace(Some(DirectState {
                prefix,
                caret: range.location,
                suggestion: 0,
                untrusted: false,
            }));
        } else if let Some(state) = self.ivars().direct.borrow_mut().as_mut() {
            // A selection at the tracked caret is the app's inline
            // suggestion; the next rewrite replaces it too.
            state.suggestion = range.length;
        }

        let outcome = self.ivars().session.borrow_mut().handle(key);
        self.apply_direct(client, &outcome);
        let consumed = outcome.disposition == Disposition::Consume;
        self.record_key_end(client, consumed);
        consumed
    }

    /// Fall back to marked text for this composition. The rest of the word
    /// stays marked; the next one tries direct rendering again.
    fn fall_back_to_marked(
        &self,
        client: &AnyObject,
        key: KeyEvent,
        reason: FallbackReason,
    ) -> bool {
        recording::mark_fallback(reason);
        self.ivars().direct.replace(None);
        self.ivars().session.borrow_mut().reset();
        self.handle_marked_key(client, key)
    }

    /// Render a direct-mode outcome. Only the outcome's final commit may
    /// rewrite the tracked word and end tracking; a commit followed by more
    /// edits leaves the word as it is.
    fn apply_direct(&self, client: &AnyObject, outcome: &Outcome) {
        let mut direct = self.ivars().direct.borrow_mut();
        let Some(state) = direct.as_mut() else {
            return;
        };
        for (index, edit) in outcome.edits.iter().enumerate() {
            match edit {
                Edit::SetComposition(text) => {
                    if text != &state.prefix {
                        replace_composition(client, state, text);
                    }
                }
                Edit::CommitText(text) => {
                    // The tracked word is already in the document, and its
                    // spelling can differ from the engine's render (the
                    // other tone placement). Keep it unless this is the
                    // outcome's final commit.
                    let already_in_document =
                        index + 1 != outcome.edits.len() && !state.prefix.is_empty();
                    if !already_in_document && text != &state.prefix {
                        replace_composition(client, state, text);
                    }
                    state.prefix.clear();
                }
            }
        }
        let committed = matches!(outcome.edits.last(), Some(Edit::CommitText(_)));
        if committed || outcome.disposition == Disposition::Pass {
            *direct = None;
        }
    }

    /// Releasing the configured chord alone flips the language, committing
    /// any live composition first.
    fn handle_flags_changed(&self, event: &NSEvent, client: &AnyObject) {
        let armed = self.ivars().chord_armed.get();
        let (armed, toggle) = toggle_chord(
            self.ivars().settings.borrow().toggle_shortcut,
            armed,
            event.modifierFlags(),
        );
        self.ivars().chord_armed.set(armed);
        if toggle {
            self.toggle_language(client);
        }
    }

    /// Commits the live composition as shown, so it never gets
    /// reinterpreted under the other language.
    fn toggle_language(&self, client: &AnyObject) {
        set_english(!is_english());
        self.finish_with_client(Some(client), BoundaryEvent::LanguageToggle);
    }

    /// A client activating is a session boundary: rebuild the session when
    /// the settings differ from the ones it was built from. Comparing per
    /// controller, not per file change, lets every open app catch up.
    fn reload_settings(&self) {
        let settings = current_settings();
        if *self.ivars().settings.borrow() == settings {
            return;
        }
        if !settings.developer_mode {
            recording::stop();
        }
        uviet_i18n::set_language(&settings.language);
        self.ivars()
            .session
            .replace(Session::new(settings.to_config()));
        self.ivars().settings.replace(settings);
        self.ivars().direct.replace(None);
        crate::menubar::refresh();
    }

    /// End the composition at a session boundary. Direct text is already
    /// in the document, so only its tracking is dropped; marked text is
    /// committed exactly as shown.
    fn finish_session(&self, client: Option<&AnyObject>, boundary: BoundaryEvent) {
        let tracked = self.ivars().direct.borrow().is_some();
        let had_marked = !tracked;
        let active =
            recording::is_recording() && (tracked || self.ivars().session.borrow().is_composing());
        let outcome = self.ivars().session.borrow_mut().finish();
        self.ivars().direct.replace(None);
        let mut committed = None;
        if had_marked && let Some(client) = client {
            apply_edits(client, &outcome.edits);
            if recording::is_recording() {
                committed = outcome.edits.iter().find_map(|edit| match edit {
                    Edit::CommitText(text) if !text.is_empty() => Some(text.clone()),
                    _ => None,
                });
            }
        }
        // English and shortcut keys pass through unchanged; only record
        // them when they actually ended something.
        let end_only = matches!(
            boundary,
            BoundaryEvent::EnglishPassthrough | BoundaryEvent::Shortcut
        );
        if !end_only || active {
            recording::boundary(boundary, committed.as_deref());
        }
    }

    fn finish_with_client(&self, client: Option<&AnyObject>, boundary: BoundaryEvent) {
        self.guarded(client, (), || self.finish_session(client, boundary));
    }

    /// Every IMK entry point runs through this: a Rust panic must never
    /// unwind into Objective-C. On panic the session is discarded, any
    /// stale marked range is cleared best effort, and `default` is
    /// returned (the key passes through, the session ends).
    fn guarded<T>(&self, client: Option<&AnyObject>, default: T, body: impl FnOnce() -> T) -> T {
        match catch_unwind(AssertUnwindSafe(body)) {
            Ok(value) => value,
            Err(payload) => {
                if recording::is_recording() {
                    recording::record_panic(panic_message(payload.as_ref()));
                }
                let had_marked = self.ivars().direct.borrow().is_none();
                self.ivars().session.borrow_mut().reset();
                self.ivars().direct.replace(None);
                if had_marked && let Some(client) = client {
                    // The recovery itself stays guarded: without the
                    // clear, the marked range lingers until the next
                    // keystroke replaces it.
                    let _ = catch_unwind(AssertUnwindSafe(|| {
                        apply_edits(client, &[Edit::SetComposition(String::new())]);
                    }));
                }
                default
            }
        }
    }
}

/// The message from a caught panic, when it carries one.
fn panic_message(payload: &(dyn std::any::Any + Send)) -> Option<String> {
    payload
        .downcast_ref::<&str>()
        .map(|message| (*message).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
}

#[cfg(test)]
mod tests {
    use super::{DirectState, needs_seed};
    use objc2_foundation::{NSRange, NSUInteger};

    fn state(caret: NSUInteger) -> DirectState {
        DirectState {
            prefix: String::new(),
            caret,
            suggestion: 0,
            untrusted: false,
        }
    }

    #[test]
    fn a_moved_caret_starts_a_fresh_word() {
        assert!(needs_seed(None, NSRange::new(0, 0)));
        assert!(!needs_seed(Some(&state(4)), NSRange::new(4, 0)));
        // A selection starting at the tracked caret is the app's suggestion.
        assert!(!needs_seed(Some(&state(4)), NSRange::new(4, 2)));
        assert!(needs_seed(Some(&state(4)), NSRange::new(5, 0)));
        assert!(needs_seed(Some(&state(4)), NSRange::new(5, 2)));
    }
}
