use std::cell::{Cell, RefCell};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};

use objc2::rc::{Allocated, Retained};
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, define_class, msg_send};
use objc2_app_kit::{NSEvent, NSEventMask, NSEventType};
use objc2_foundation::NSUInteger;
use objc2_input_method_kit::{IMKInputController, IMKServer};
use uviet_core::{Config, Disposition, Edit, Outcome, Session};

use crate::client::apply_edits;
use crate::event::{map_event, toggle_chord};

/// The daily-driver combo until slice 3's settings transport: Telex with
/// modern orthography and the English dictionary override.
fn config() -> Config {
    Config {
        modern_orthography: true,
        ..Config::default()
    }
}

/// The language is global, shared by every client: English passes every
/// key through, Vietnamese composes. Per-app memory replaces it in slice 4.
static ENGLISH: AtomicBool = AtomicBool::new(false);

pub struct Ivars {
    session: RefCell<Session>,
    /// Both chord modifiers are held and no key has intervened since.
    chord_armed: Cell<bool>,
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
            let this = this.set_ivars(Ivars {
                session: RefCell::new(Session::new(config())),
                chord_armed: Cell::new(false),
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

        #[unsafe(method(commitComposition:))]
        fn commit_composition(&self, sender: Option<&AnyObject>) {
            // This method owns the commit entirely, so super is not called.
            self.finish_with_client(sender);
        }

        #[unsafe(method(deactivateServer:))]
        fn deactivate_server(&self, sender: Option<&AnyObject>) {
            self.finish_with_client(sender);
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
                // track: commit whatever is shown, then let the click land.
                self.finish_with_client(Some(client));
                false
            }
            _ => false,
        }
    }

    fn handle_key(&self, event: &NSEvent, client: &AnyObject) -> bool {
        self.guarded(Some(client), false, || {
            let outcome = {
                let mut session = self.ivars().session.borrow_mut();
                if ENGLISH.load(Ordering::Relaxed) {
                    session.finish()
                } else {
                    session.handle(map_event(event))
                }
            };
            apply_edits(client, &outcome.edits);
            outcome.disposition == Disposition::Consume
        })
    }

    /// Releasing Control+Shift alone flips the language, committing any
    /// live composition first.
    fn handle_flags_changed(&self, event: &NSEvent, client: &AnyObject) {
        let armed = self.ivars().chord_armed.get();
        let (armed, toggle) = toggle_chord(armed, event.modifierFlags());
        self.ivars().chord_armed.set(armed);
        if toggle {
            self.toggle_language(client);
        }
    }

    /// Commits the live composition as shown, so it never gets
    /// reinterpreted under the other language.
    fn toggle_language(&self, client: &AnyObject) {
        ENGLISH.fetch_xor(true, Ordering::Relaxed);
        self.finish_with_client(Some(client));
    }

    fn finish_with_client(&self, client: Option<&AnyObject>) {
        self.guarded(client, (), || {
            let outcome: Outcome = self.ivars().session.borrow_mut().finish();
            if let Some(client) = client {
                apply_edits(client, &outcome.edits);
            }
        });
    }

    /// Every IMK entry point runs through this: a Rust panic must never
    /// unwind into Objective-C. On panic the session is discarded, the
    /// client's stale marked range is cleared best effort, and `default`
    /// is returned (the key passes through, the session ends).
    fn guarded<T>(&self, client: Option<&AnyObject>, default: T, body: impl FnOnce() -> T) -> T {
        match catch_unwind(AssertUnwindSafe(body)) {
            Ok(value) => value,
            Err(_) => {
                self.ivars().session.borrow_mut().reset();
                if let Some(client) = client {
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
