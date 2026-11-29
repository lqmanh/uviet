use std::cell::RefCell;
use std::panic::{AssertUnwindSafe, catch_unwind};

use objc2::rc::{Allocated, Retained};
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, define_class, msg_send};
use objc2_app_kit::{NSEvent, NSEventMask};
use objc2_foundation::NSUInteger;
use objc2_input_method_kit::{IMKInputController, IMKServer};
use uviet_core::{Config, Disposition, Edit, Outcome, Session};

use crate::client::apply_edits;
use crate::event::map_event;

pub struct Ivars {
    session: RefCell<Session>,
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
                session: RefCell::new(Session::new(Config::default())),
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

        #[unsafe(method(recognizedEvents:))]
        fn recognized_events(&self, _sender: Option<&AnyObject>) -> NSUInteger {
            NSEventMask::KeyDown.bits() as NSUInteger
        }

        #[unsafe(method(handleEvent:client:))]
        fn handle_event(&self, event: Option<&NSEvent>, client: Option<&AnyObject>) -> bool {
            match (event, client) {
                (Some(event), Some(client)) => self.handle_key(event, client),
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
    fn handle_key(&self, event: &NSEvent, client: &AnyObject) -> bool {
        self.guarded(Some(client), false, || {
            let outcome = self.ivars().session.borrow_mut().handle(map_event(event));
            apply_edits(client, &outcome.edits);
            outcome.disposition == Disposition::Consume
        })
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
