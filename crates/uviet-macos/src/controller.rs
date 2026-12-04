use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

use objc2::rc::{Allocated, Retained};
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, define_class, msg_send};
use objc2_app_kit::{NSEvent, NSEventMask, NSEventType};
use objc2_foundation::{NSRange, NSUInteger};
use objc2_input_method_kit::{IMKInputController, IMKServer};
use uviet_core::{Disposition, Edit, Key, KeyEvent, Outcome, Session, Settings};

use crate::client::{
    apply_edits, bundle_identifier, client_state, has_text_at_start, not_found_range, read_prefix,
    recorded_text_before, replace_range, selected_range, text_range,
};
use crate::event::{map_event, toggle_chord};
use crate::recording as mac_recording;
use uviet_core::recording::{self, BoundaryEvent, FallbackReason};

/// The language is global, shared by every client: English passes every
/// key through, Vietnamese composes.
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

    /// Apps that reported caret 0 after UViet wrote text, so their views
    /// cannot take direct edits at the caret. Never cleared: one app can
    /// host both a terminal and normal fields, and the flag only affects
    /// words starting at caret 0.
    static STUCK_CARETS: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
}

fn mark_caret_stuck(app: Option<&str>) {
    if let Some(app) = app {
        STUCK_CARETS.with(|apps| {
            apps.borrow_mut().insert(app.to_owned());
        });
    }
}

fn caret_is_stuck(app: Option<&str>) -> bool {
    app.is_some_and(|app| STUCK_CARETS.with(|apps| apps.borrow().contains(app)))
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
                recording::configure(&settings, mac_recording::timestamp);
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

/// A directly rendered word. UViet's record is authoritative while the app
/// may still be applying its edits late.
struct DirectState {
    /// The text UViet last wrote, ending at `caret`; empty before the first
    /// insert and after a boundary.
    text: String,
    /// The caret once every edit has been applied.
    caret: NSUInteger,
    /// Carets UViet produced that the app may still report while it applies
    /// edits late, oldest first.
    pending: Vec<NSUInteger>,
    /// Keys since the caret last reached `caret`.
    lag: u32,
    /// The length of the selection at the caret, an app's inline suggestion
    /// or the user's own, which the next edit replaces.
    suggestion: NSUInteger,
    /// When `caret` last moved.
    advanced_at: Instant,
}

/// How many keys the app may stay behind before its caret is unreliable.
const MAX_LAGGING_KEYS: u32 = 3;

/// How long a pending caret still means the app is catching up. Apps apply
/// edits within milliseconds; later, keys UViet never saw moved it there
/// (Terminal's arrows), or the app dropped part of an edit.
const CATCH_UP_WINDOW: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CaretPosition {
    /// The caret is where every edit should leave it.
    InSync,
    /// The caret is one UViet produced while the app was still applying an
    /// earlier edit.
    Behind,
    /// The caret is somewhere UViet did not put it.
    Elsewhere,
}

impl DirectState {
    /// Note an edit or passed-through key ending at `caret`.
    fn advance(&mut self, caret: NSUInteger) {
        if self.pending.last() != Some(&self.caret) {
            self.pending.push(self.caret);
        }
        self.caret = caret;
        self.advanced_at = Instant::now();
    }

    fn position(&self, caret: NSUInteger, now: Instant) -> CaretPosition {
        if caret == self.caret {
            CaretPosition::InSync
        } else if self.pending.contains(&caret)
            && now.duration_since(self.advanced_at) < CATCH_UP_WINDOW
        {
            CaretPosition::Behind
        } else {
            CaretPosition::Elsewhere
        }
    }

    /// Rebase the tracked word at `caret` when `prefix` still ends with it.
    fn rebase(&mut self, prefix: &str, caret: NSUInteger, suggestion: NSUInteger) -> bool {
        if !prefix.ends_with(&self.text) {
            return false;
        }
        self.caret = caret;
        self.pending.clear();
        self.lag = 0;
        self.suggestion = suggestion;
        true
    }
}

fn utf16_len(text: &str) -> NSUInteger {
    text.encode_utf16().count()
}

/// The byte length of the longest common prefix of `a` and `b`, on a
/// character boundary of both.
fn common_prefix_len(a: &str, b: &str) -> usize {
    a.chars()
        .zip(b.chars())
        .take_while(|(x, y)| x == y)
        .map(|(ch, _)| ch.len_utf8())
        .sum()
}

fn rebase_to_prefix(
    client: &AnyObject,
    state: &mut DirectState,
    caret: NSUInteger,
    suggestion: NSUInteger,
) -> bool {
    read_prefix(client, caret).is_some_and(|prefix| state.rebase(&prefix, caret, suggestion))
}

fn replace_composition(client: &AnyObject, state: &mut DirectState, text: &str) {
    if state.text.is_empty() {
        // An insert at the client's own caret also replaces a selection. By
        // the time it is applied, earlier passed-through keys have been.
        let expected = state.caret + utf16_len(text);
        replace_range(client, not_found_range(), text);
        state.advance(expected);
    } else {
        // Some editors drop replacements that begin at the start of their text
        // (x.com in Zen), so leave the unchanged start and rewrite the tail to
        // move the caret to the word's end.
        let kept = common_prefix_len(&state.text, text);
        let old_tail = &state.text[kept..];
        let new_tail = &text[kept..];
        let at = state.caret - utf16_len(old_tail);
        // Text may be selected at the caret (an inline suggestion, or the
        // user's selection); typing over the word replaces both.
        replace_range(
            client,
            NSRange::new(at, utf16_len(old_tail) + state.suggestion),
            new_tail,
        );
        state.advance(at + utf16_len(new_tail));
    }
    state.suggestion = 0;
    state.text = text.to_string();
}

pub struct Ivars {
    session: RefCell<Session>,
    /// Both chord modifiers are held and no key has intervened since.
    chord_armed: Cell<bool>,
    /// The settings this controller's session was built from.
    settings: RefCell<Settings>,
    direct: RefCell<Option<DirectState>>,
    /// The last key was a shortcut that may have changed the text or
    /// selection without the app reporting it yet.
    after_shortcut: Cell<bool>,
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
                after_shortcut: Cell::new(false),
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
                // Caret movement (Option or Command with an arrow) is
                // reported promptly, so a word can still be continued there.
                let moves_caret = matches!(key.key, Key::Char('\u{F700}'..='\u{F8FF}'));
                self.ivars()
                    .after_shortcut
                    .set(!is_english() && !moves_caret);
                return false;
            }
            let after_shortcut = self.ivars().after_shortcut.replace(false);
            recording::begin_key(key.key);
            // A composing session with no direct tracking is marked text.
            let marked = self.ivars().direct.borrow().is_none()
                && self.ivars().session.borrow().is_composing();
            if marked {
                recording::mark_composition();
                self.handle_marked_key(client, key)
            } else {
                self.handle_direct_key(client, key, after_shortcut)
            }
        })
    }

    /// The client app identifier, read once per activation. The buffer can
    /// turn on mid-activation, so the first key reads it then.
    fn app_identifier(&self, client: &AnyObject) -> Option<String> {
        let mut cached = self.ivars().app.borrow_mut();
        if cached.is_none() {
            *cached = Some(bundle_identifier(client));
        }
        cached.clone().flatten()
    }

    /// Finish a recorded key from the session's current state.
    fn record_key_end(&self, client: &AnyObject, consumed: bool) {
        if !recording::is_buffering() {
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

    fn handle_direct_key(&self, client: &AnyObject, key: KeyEvent, after_shortcut: bool) -> bool {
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
        let Some(range) = selected_range(client) else {
            return self.fall_back_to_marked(client, key, FallbackReason::CaretUnavailable);
        };
        let app = self.app_identifier(client);
        recording::note_before_selection(text_range(range));
        // Shows whether the screen still matches the tracked word, which the
        // caret alone can't.
        if recording::is_buffering()
            && let Some(text) = recorded_text_before(client, range.location)
        {
            recording::note_before_text(&text);
        }
        // The app still reports a caret 0 that UViet produced and shows no
        // text, so it never moved past the point a direct edit should have
        // reached. Type the rest as marked text, and remember the app so the
        // next word starts marked. Text at the start means the user moved
        // the caret there (a click before the word).
        let caret_stuck = range.length == 0
            && range.location == 0
            && self
                .ivars()
                .direct
                .borrow()
                .as_ref()
                .is_some_and(|state| state.pending.contains(&0))
            && !has_text_at_start(client);
        if caret_stuck {
            mark_caret_stuck(app.as_deref());
            return self.fall_back_to_marked(client, key, FallbackReason::CaretStuck);
        }
        let position = self
            .ivars()
            .direct
            .borrow()
            .as_ref()
            .map(|state| state.position(range.location, Instant::now()));
        // At a caret UViet didn't produce, the word continues only if the
        // screen still ends with it (the app shifted text before it, like a
        // BB mention chip). Otherwise the caret moved by keys the app never
        // passed on (Terminal's arrows and Backspace), so reseed from the
        // screen. A selection is always the user's and starts a fresh word.
        let rebased = position == Some(CaretPosition::Elsewhere)
            && range.length == 0
            && self
                .ivars()
                .direct
                .borrow_mut()
                .as_mut()
                .is_some_and(|state| {
                    !state.text.is_empty()
                        && rebase_to_prefix(client, state, range.location, range.length)
                });
        match position {
            Some(CaretPosition::InSync) => {
                let mut direct = self.ivars().direct.borrow_mut();
                if let Some(state) = direct.as_mut() {
                    state.pending.clear();
                    state.lag = 0;
                    state.suggestion = range.length;
                }
            }
            Some(CaretPosition::Behind) => {
                let too_far_behind = {
                    let mut direct = self.ivars().direct.borrow_mut();
                    direct.as_mut().is_some_and(|state| {
                        state.lag += 1;
                        state.suggestion = 0;
                        state.lag >= MAX_LAGGING_KEYS
                    })
                };
                if too_far_behind {
                    return self.fall_back_to_marked(client, key, FallbackReason::CaretUntrusted);
                }
            }
            Some(CaretPosition::Elsewhere) if rebased => {}
            _ => {
                // An app that keeps its caret at 0 cannot render a direct
                // replacement at the word's end; start it as marked text.
                if range.length == 0 && range.location == 0 && caret_is_stuck(app.as_deref()) {
                    return self.fall_back_to_marked(client, key, FallbackReason::CaretStuck);
                }
                // A new word, or one whose caret moved: reseed from the
                // screen. Typing over a selection continues the word before
                // it, as deleting the selection first would; the first edit
                // also replaces the selection, like an inline suggestion. An
                // unreadable prefix is usually a stale caret (BB's first key
                // after focus): start fresh at the app's own caret.
                //
                // After a shortcut the reported caret can be stale (Slack
                // reports the old caret after Select All until the next
                // edit), so start fresh at the app's own caret too. A
                // shortcut pressed mid-word therefore ends that word:
                // `vie`, Cmd+B, `ngs` gives `viengs`.
                let prefix = if after_shortcut {
                    None
                } else {
                    read_prefix(client, range.location)
                };
                if let Some(prefix) = &prefix {
                    recording::note_prefix(prefix);
                }
                let prefix = prefix.unwrap_or_default();
                let text = {
                    let mut session = self.ivars().session.borrow_mut();
                    if prefix.is_empty() {
                        session.reset();
                        prefix
                    } else if session.seed(&prefix) {
                        prefix
                    } else {
                        // The engine cannot replay the existing word: compose
                        // from the caret directly instead of marked text.
                        String::new()
                    }
                };
                self.ivars().direct.replace(Some(DirectState {
                    text,
                    caret: range.location,
                    pending: Vec::new(),
                    lag: 0,
                    suggestion: range.length,
                    advanced_at: Instant::now(),
                }));
            }
        }

        let outcome = self.ivars().session.borrow_mut().handle(key);
        self.apply_direct(client, &outcome, key.key);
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
    fn apply_direct(&self, client: &AnyObject, outcome: &Outcome, key: Key) {
        let mut direct = self.ivars().direct.borrow_mut();
        let Some(state) = direct.as_mut() else {
            return;
        };
        for (index, edit) in outcome.edits.iter().enumerate() {
            match edit {
                Edit::SetComposition(text) => {
                    if text != &state.text {
                        replace_composition(client, state, text);
                    }
                }
                Edit::CommitText(text) => {
                    // The tracked word is already in the document, and its
                    // spelling can differ from the engine's render (the
                    // other tone placement). Keep it unless this is the
                    // outcome's final commit.
                    let already_in_document =
                        index + 1 != outcome.edits.len() && !state.text.is_empty();
                    if !already_in_document && text != &state.text {
                        replace_composition(client, state, text);
                    }
                    state.text.clear();
                }
            }
        }
        let boundary = outcome.disposition == Disposition::Pass
            && matches!(key, Key::Char(ch) if ch == ' ' || ch.is_ascii_punctuation());
        if boundary {
            // The boundary is already in the document: keep tracking so the
            // next word starts from this position instead of stale text.
            state.advance(state.caret + 1);
            state.text.clear();
            state.suggestion = 0;
            return;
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
            recording::is_buffering() && (tracked || self.ivars().session.borrow().is_composing());
        let outcome = self.ivars().session.borrow_mut().finish();
        self.ivars().direct.replace(None);
        let mut committed = None;
        if had_marked && let Some(client) = client {
            apply_edits(client, &outcome.edits);
            if recording::is_buffering() {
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

    /// Every IMK entry point runs through this: a Rust panic must never unwind
    /// into Objective-C, so a panic discards the session and returns `default`.
    fn guarded<T>(&self, client: Option<&AnyObject>, default: T, body: impl FnOnce() -> T) -> T {
        match catch_unwind(AssertUnwindSafe(body)) {
            Ok(value) => value,
            Err(payload) => {
                if recording::is_buffering() {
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
    use std::time::Instant;

    use super::{CATCH_UP_WINDOW, CaretPosition, DirectState};
    use objc2_foundation::NSUInteger;

    fn state(caret: NSUInteger) -> DirectState {
        DirectState {
            text: String::new(),
            caret,
            pending: Vec::new(),
            lag: 0,
            suggestion: 0,
            advanced_at: Instant::now(),
        }
    }

    #[test]
    fn a_caret_is_expected_pending_or_elsewhere() {
        let mut state = state(4);
        let now = state.advanced_at;
        assert_eq!(state.position(4, now), CaretPosition::InSync);
        assert_eq!(state.position(5, now), CaretPosition::Elsewhere);
        state.pending = vec![3, 4];
        assert_eq!(state.position(3, now), CaretPosition::Behind);
        // The latest expected caret wins even when it is also pending.
        assert_eq!(state.position(4, now), CaretPosition::InSync);
        // Long after the last edit, a pending caret is no longer lag.
        let later = now + CATCH_UP_WINDOW;
        assert_eq!(state.position(3, later), CaretPosition::Elsewhere);
        assert_eq!(state.position(4, later), CaretPosition::InSync);
    }

    #[test]
    fn a_matching_prefix_rebases_the_tracked_word() {
        let mut state = state(4);
        state.text = "word".to_owned();
        state.pending = vec![3, 4];
        state.lag = 2;
        state.suggestion = 1;

        assert!(!state.rebase("wordy", 9, 0));
        assert_eq!(state.caret, 4);
        assert_eq!(state.pending, vec![3, 4]);
        assert_eq!(state.lag, 2);
        assert_eq!(state.suggestion, 1);
        assert_eq!(state.text, "word");

        assert!(state.rebase("a word", 10, 2));
        assert_eq!(state.caret, 10);
        assert!(state.pending.is_empty());
        assert_eq!(state.lag, 0);
        assert_eq!(state.suggestion, 2);
        assert_eq!(state.text, "word");

        state.text.clear();
        assert!(state.rebase("anything", 12, 0));
        assert_eq!(state.caret, 12);
    }
}
