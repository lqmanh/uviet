//! `objc2-input-method-kit` does not bind the `IMKTextInput` protocol, so
//! the messages are sent to the client object directly. Client text is
//! read and written here; protocol ranges use UTF-16 code units.

use objc2::msg_send;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::sel;
use objc2_app_kit::{NSMarkedClauseSegmentAttributeName, NSUnderlineStyleAttributeName};
use objc2_foundation::{
    NSAttributedString, NSDictionary, NSNotFound, NSNumber, NSRange, NSString, NSUInteger,
};
use uviet_core::Edit;

/// How far before the caret a direct-mode read looks for the word prefix.
/// Longer words fall back to marked text rather than seed a fragment.
const MAX_PREFIX_UTF16: NSUInteger = 64;

/// Apply the session's edits to the client in order.
pub(super) fn apply_edits(client: &AnyObject, edits: &[Edit]) {
    for edit in edits {
        match edit {
            Edit::CommitText(text) => replace_range(client, not_found_range(), text),
            Edit::SetComposition(shown) => set_marked_text(client, shown),
        }
    }
}

/// The client's selection when it reports a usable range.
pub(super) fn selected_range(client: &AnyObject) -> Option<NSRange> {
    // SAFETY: `client` is an Objective-C object, and `respondsToSelector:`
    // is available on every object and only inspects its method table.
    let responds: bool = unsafe { msg_send![client, respondsToSelector: sel!(selectedRange)] };
    if !responds {
        return None;
    }
    // SAFETY: the check above confirmed the client responds to
    // `selectedRange`, which returns an NSRange.
    let range: NSRange = unsafe { msg_send![client, selectedRange] };
    if range.location == NSNotFound as NSUInteger || range.length == NSNotFound as NSUInteger {
        return None;
    }
    Some(range)
}

/// The caret after inserting `inserted` characters at the client's own
/// caret. A client may keep reporting the field's nominal caret (0) when
/// it does not support text access, so a reported position before the
/// inserted text is not trusted; `fallback` keeps the next key's caret
/// check able to notice the mismatch and reseed.
pub(super) fn caret_after_insert(
    client: &AnyObject,
    inserted: NSUInteger,
    fallback: NSUInteger,
) -> NSUInteger {
    inserted_caret(selected_range(client), inserted, fallback)
}

fn inserted_caret(
    reported: Option<NSRange>,
    inserted: NSUInteger,
    fallback: NSUInteger,
) -> NSUInteger {
    reported
        .filter(|range| range.length == 0 && range.location >= inserted)
        .map_or(fallback, |range| range.location)
}

/// The range to read before `caret`, or None at the start of the field.
/// A zero-length window has nothing before it, and most apps decline that
/// read, so asking would turn the first word into marked text.
fn prefix_read_range(caret: NSUInteger) -> Option<NSRange> {
    let length = caret.min(MAX_PREFIX_UTF16);
    (length != 0).then(|| NSRange::new(caret - length, length))
}

/// Read the word prefix ending at `caret`, or `None` when the text cannot
/// be read or the word is longer than the read window.
pub(super) fn read_prefix(client: &AnyObject, caret: NSUInteger) -> Option<String> {
    let Some(range) = prefix_read_range(caret) else {
        return Some(String::new());
    };
    let chunk = text_in_range(client, range)?;
    prefix_in_window(&chunk, range.length == MAX_PREFIX_UTF16).map(str::to_owned)
}

/// Replace `range` with `text` and leave the caret after the new text. An
/// empty string deletes the range.
pub(super) fn replace_range(client: &AnyObject, range: NSRange, text: &str) {
    let string = NSString::from_str(text);
    // SAFETY: `client` is the IMKTextInput-conforming object InputMethodKit
    // passed to the controller, so it responds to
    // `insertText:replacementRange:` with an NSString and an NSRange.
    unsafe {
        msg_send![
            client,
            insertText: &*string,
            replacementRange: range,
        ]
    }
}

fn text_in_range(client: &AnyObject, range: NSRange) -> Option<String> {
    // SAFETY: `client` is an Objective-C object, and `respondsToSelector:`
    // is available on every object and only inspects its method table.
    let responds: bool =
        unsafe { msg_send![client, respondsToSelector: sel!(attributedSubstringFromRange:)] };
    if !responds {
        return None;
    }
    // SAFETY: the protocol declares this method with an NSRange and an
    // NSAttributedString return; the nil check below covers unreadable
    // fields and clients that decline outside a text context.
    let attributed: Option<Retained<NSAttributedString>> =
        unsafe { msg_send![client, attributedSubstringFromRange: range] };
    attributed.map(|attributed| attributed.string().to_string())
}

/// The trailing run of word characters. Combining marks count as word
/// characters so an NFD word is read whole and then rejected by seeding,
/// instead of being sliced into a base-letter fragment.
fn trailing_word(text: &str) -> &str {
    let start = text
        .char_indices()
        .rev()
        .find(|&(_, ch)| !is_word_char(ch))
        .map_or(0, |(index, ch)| index + ch.len_utf8());
    &text[start..]
}

/// The prefix inside one read window. A full window made entirely of word
/// characters may start in the middle of a longer word, so its start is
/// unknown and it is not safe to replace.
fn prefix_in_window(chunk: &str, full_window: bool) -> Option<&str> {
    let prefix = trailing_word(chunk);
    if full_window && prefix.len() == chunk.len() && !prefix.is_empty() {
        return None;
    }
    Some(prefix)
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || is_combining_mark(ch)
}

fn is_combining_mark(ch: char) -> bool {
    matches!(
        ch as u32,
        0x0300..=0x036F
            | 0x1AB0..=0x1AFF
            | 0x1DC0..=0x1DFF
            | 0x20D0..=0x20FF
            | 0xFE20..=0xFE2F
    )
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

pub(super) fn not_found_range() -> NSRange {
    NSRange::new(NSNotFound as NSUInteger, 0)
}

#[cfg(test)]
mod tests {
    use super::{inserted_caret, prefix_in_window, prefix_read_range, trailing_word};
    use objc2_foundation::NSRange;

    #[test]
    fn trailing_word_stops_at_boundaries() {
        assert_eq!(trailing_word("xin chào"), "chào");
        assert_eq!(trailing_word("lam"), "lam");
        assert_eq!(trailing_word("lam "), "");
        assert_eq!(trailing_word(""), "");
        assert_eq!(trailing_word("(làm"), "làm");
    }

    #[test]
    fn combining_marks_stay_in_the_word() {
        assert_eq!(
            trailing_word("vie\u{0323}\u{0302}t"),
            "vie\u{0323}\u{0302}t"
        );
        assert_eq!(
            trailing_word("xin vie\u{0323}\u{0302}t"),
            "vie\u{0323}\u{0302}t"
        );
    }

    #[test]
    fn prefix_read_range_ends_at_the_caret() {
        let bounds = |caret| prefix_read_range(caret).map(|range| (range.location, range.length));
        assert_eq!(bounds(0), None);
        assert_eq!(bounds(1), Some((0, 1)));
        assert_eq!(bounds(10), Some((0, 10)));
        assert_eq!(bounds(64), Some((0, 64)));
        assert_eq!(bounds(100), Some((36, 64)));
    }

    #[test]
    fn the_caret_after_an_insert_is_read_back_when_trustworthy() {
        assert_eq!(inserted_caret(None, 1, 8), 8);
        // A client stuck at the field's nominal caret 0 is not trusted.
        assert_eq!(inserted_caret(Some(NSRange::new(0, 0)), 1, 8), 8);
        // A real caret after the inserted text is.
        assert_eq!(inserted_caret(Some(NSRange::new(6, 0)), 1, 8), 6);
        // A selection is not a caret.
        assert_eq!(inserted_caret(Some(NSRange::new(6, 2)), 1, 8), 8);
    }

    #[test]
    fn a_full_window_of_word_characters_is_too_long() {
        let word = "a".repeat(64);
        assert_eq!(prefix_in_window(&word, true), None);
        assert_eq!(prefix_in_window(&word, false), Some(word.as_str()));

        let spaced = format!(" {}", "a".repeat(63));
        assert_eq!(prefix_in_window(&spaced, true), Some(&spaced[1..]));
    }
}
