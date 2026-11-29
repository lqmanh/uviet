//! `objc2-input-method-kit` does not bind the `IMKTextInput` protocol, so
//! the messages are sent to the client object directly. This is the only
//! place where text crosses into UTF-16, the unit the protocol's ranges
//! use.

use objc2::msg_send;
use objc2::runtime::AnyObject;
use objc2_foundation::{NSNotFound, NSRange, NSString, NSUInteger};
use uviet_core::Edit;

pub(super) fn apply_edits(client: &AnyObject, edits: &[Edit]) {
    for edit in edits {
        match edit {
            Edit::CommitText(text) => insert_text(client, text),
            Edit::SetComposition(shown) => set_marked_text(client, shown),
        }
    }
}

fn insert_text(client: &AnyObject, text: &str) {
    let string = NSString::from_str(text);
    // SAFETY: `client` is the IMKTextInput-conforming object InputMethodKit
    // passed to the controller, so it responds to
    // `insertText:replacementRange:` with an NSString and an NSRange.
    unsafe {
        msg_send![
            client,
            insertText: &*string,
            replacementRange: not_found_range(),
        ]
    }
}

fn set_marked_text(client: &AnyObject, text: &str) {
    let string = NSString::from_str(text);
    let caret = string.len_utf16() as NSUInteger;
    // SAFETY: `client` is the IMKTextInput-conforming object InputMethodKit
    // passed to the controller, so it responds to
    // `setMarkedText:selectionRange:replacementRange:` with an NSString and
    // two NSRanges.
    unsafe {
        msg_send![
            client,
            setMarkedText: &*string,
            selectionRange: NSRange::new(caret, 0),
            replacementRange: not_found_range(),
        ]
    }
}

fn not_found_range() -> NSRange {
    NSRange::new(NSNotFound as NSUInteger, 0)
}
