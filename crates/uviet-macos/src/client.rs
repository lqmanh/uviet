//! `objc2-input-method-kit` does not bind the `IMKTextInput` protocol, so
//! the messages are sent to the client object directly. This is the only
//! place where text crosses into UTF-16, the unit the protocol's ranges
//! use.

use objc2::msg_send;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{NSMarkedClauseSegmentAttributeName, NSUnderlineStyleAttributeName};
use objc2_foundation::{
    NSAttributedString, NSDictionary, NSNotFound, NSNumber, NSRange, NSString, NSUInteger,
};
use uviet_core::Edit;

/// Apply the session's edits to the client in order.
pub(super) fn apply_edits(client: &AnyObject, edits: &[Edit]) {
    for edit in edits {
        match edit {
            Edit::CommitText(text) => insert_text(client, text),
            Edit::SetComposition(shown) => set_marked_text(client, shown),
        }
    }
}

/// Insert final text at the current composition. `NSNotFound` as the
/// replacement range tells the client to replace whatever marked range it
/// is showing for this session.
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

/// Show `text` as marked text with the caret at its end; an empty string
/// clears the marked range. The attributed string carries
/// `underlineStyle: none`, so the composition renders as plain text
/// instead of the client's default underline.
fn set_marked_text(client: &AnyObject, text: &str) {
    let string = NSString::from_str(text);
    let caret = string.len_utf16() as NSUInteger;
    // SAFETY: AppKit is linked, so it exports the attribute-name constants.
    let keys = unsafe {
        [
            NSUnderlineStyleAttributeName,
            NSMarkedClauseSegmentAttributeName,
        ]
    };
    let zero: Retained<AnyObject> = NSNumber::new_isize(0).into();
    let values = [&*zero, &*zero];
    // SAFETY: NSNumber objects are valid values for both attribute keys.
    let marked = unsafe {
        NSAttributedString::new_with_attributes(&string, &NSDictionary::from_slices(&keys, &values))
    };
    // SAFETY: `client` is the IMKTextInput-conforming object InputMethodKit
    // passed to the controller, so it responds to
    // `setMarkedText:selectionRange:replacementRange:` with an
    // NSAttributedString and two NSRanges.
    unsafe {
        msg_send![
            client,
            setMarkedText: &*marked,
            selectionRange: NSRange::new(caret, 0),
            replacementRange: not_found_range(),
        ]
    }
}

fn not_found_range() -> NSRange {
    NSRange::new(NSNotFound as NSUInteger, 0)
}
