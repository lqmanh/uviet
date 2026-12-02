//! `objc2-input-method-kit` does not bind the `IMKTextInput` protocol, so
//! the messages are sent to the client object directly. Client text is
//! read and written here; protocol ranges use UTF-16 code units.

use objc2::msg_send;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::sel;
use objc2_app_kit::NSMarkedClauseSegmentAttributeName;
use objc2_foundation::{
    NSAttributedString, NSDictionary, NSInteger, NSNotFound, NSNumber, NSRange, NSString,
    NSUInteger,
};
use uviet_core::Edit;
use uviet_core::recording::{self, ClientState, TextRange};

/// How far before the caret a direct-mode read looks for the word prefix.
/// Longer words fall back to marked text rather than seed a fragment.
const MAX_PREFIX_UTF16: NSUInteger = 64;

/// How far before the caret the after-snapshot reads, in UTF-16 units.
const AFTER_TEXT_UNITS: NSUInteger = 32;

/// Apply the session's edits to the client in order.
pub(super) fn apply_edits(client: &AnyObject, edits: &[Edit]) {
    for edit in edits {
        match edit {
            Edit::CommitText(text) => replace_range(client, not_found_range(), text),
            Edit::SetComposition(shown) => set_marked_text(client, shown),
        }
    }
}

/// Whether the client responds to `selector`.
fn responds(client: &AnyObject, selector: Sel) -> bool {
    // SAFETY: `respondsToSelector:` is available on every Objective-C object
    // and only inspects its method table.
    unsafe { msg_send![client, respondsToSelector: selector] }
}

/// The client's selection when it reports a usable range.
pub(super) fn selected_range(client: &AnyObject) -> Option<NSRange> {
    if !responds(client, sel!(selectedRange)) {
        return None;
    }
    // SAFETY: the check above confirmed the client responds to
    // `selectedRange`, which returns an NSRange.
    let range: NSRange = unsafe { msg_send![client, selectedRange] };
    usable_range(range)
}

/// The client's marked range when it reports a usable one.
pub(super) fn marked_range(client: &AnyObject) -> Option<NSRange> {
    if !responds(client, sel!(markedRange)) {
        return None;
    }
    // SAFETY: the check above confirmed the client responds to
    // `markedRange`, which returns an NSRange.
    let range: NSRange = unsafe { msg_send![client, markedRange] };
    usable_range(range)
}

fn usable_range(range: NSRange) -> Option<NSRange> {
    if range.location == NSNotFound as NSUInteger || range.length == NSNotFound as NSUInteger {
        return None;
    }
    Some(range)
}

/// Convert an NSRange into the recorder's platform-neutral range.
pub(super) fn text_range(range: NSRange) -> TextRange {
    TextRange {
        start: range.location,
        length: range.length,
    }
}

/// The client's bundle identifier, when it reports one.
pub(super) fn bundle_identifier(client: &AnyObject) -> Option<String> {
    if !responds(client, sel!(bundleIdentifier)) {
        return None;
    }
    // SAFETY: the check above confirmed the client responds to
    // `bundleIdentifier`, which IMKTextInput declares as returning an NSString.
    let identifier: Option<Retained<NSString>> = unsafe { msg_send![client, bundleIdentifier] };
    identifier.map(|identifier| identifier.to_string())
}

/// Whether the client's read-back after an insert at its own caret puts the
/// caret at `expected`, right after the inserted text. Anything else means
/// the position can't be trusted: a client stuck at the field's nominal
/// caret (0), a stale report, or a field that rejected or changed the text.
/// A selection starting there is the app's inline suggestion.
pub(super) fn insert_confirmed(client: &AnyObject, expected: NSUInteger) -> bool {
    let reported = selected_range(client);
    recording::edit_readback(reported.map(text_range));
    caret_at(reported, expected)
}

fn caret_at(reported: Option<NSRange>, expected: NSUInteger) -> bool {
    reported.is_some_and(|range| range.location == expected)
}

/// Whether a word can start in place at the start of the field. Some clients
/// answer caret 0 without supporting text access; an empty field, or text
/// after the caret that can be read, shows the caret is real.
pub(super) fn writable_at_start(client: &AnyObject) -> bool {
    if !responds(client, sel!(length)) {
        return false;
    }
    // SAFETY: the check above confirmed the client responds to `length`,
    // which IMKTextInput declares as returning an NSInteger.
    let length: NSInteger = unsafe { msg_send![client, length] };
    length == 0 || text_in_range(client, NSRange::new(0, 1)).is_some()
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

/// Up to `units` UTF-16 units of text before `caret`, when the client
/// supports text access.
pub(super) fn text_before(
    client: &AnyObject,
    caret: NSUInteger,
    units: NSUInteger,
) -> Option<String> {
    let length = caret.min(units);
    if length == 0 {
        return Some(String::new());
    }
    text_in_range(client, NSRange::new(caret - length, length))
}

/// The client's state after a key, read for the recorder's `after` section.
pub(super) fn client_state(client: &AnyObject) -> ClientState {
    let selection = selected_range(client).map(text_range);
    let composition = marked_range(client).map(text_range);
    let text = selection.and_then(|range| text_before(client, range.start, AFTER_TEXT_UNITS));
    ClientState {
        selection,
        composition,
        text_before: text,
    }
}

/// Replace `range` with `text` and leave the caret after the new text. An
/// empty string deletes the range.
pub(super) fn replace_range(client: &AnyObject, range: NSRange, text: &str) {
    let replace = (range.location != NSNotFound as NSUInteger).then(|| text_range(range));
    recording::edit_insert(text, replace);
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
    if !responds(client, sel!(attributedSubstringFromRange:)) {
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
/// clears the marked range. AppKit draws marked text with its own underline;
/// clients ignore `underlineStyle`, so only the clause segment is set.
fn set_marked_text(client: &AnyObject, text: &str) {
    recording::edit_compose(text);
    let string = NSString::from_str(text);
    let caret = string.len_utf16() as NSUInteger;
    // SAFETY: AppKit is linked, so it exports the attribute-name constant.
    let keys = unsafe { [NSMarkedClauseSegmentAttributeName] };
    let zero: Retained<AnyObject> = NSNumber::new_isize(0).into();
    let values = [&*zero];
    // SAFETY: NSNumber is a valid value for the clause segment key.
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
    use super::{caret_at, prefix_in_window, prefix_read_range, trailing_word};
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
    fn an_insert_is_confirmed_only_by_the_expected_caret() {
        assert!(!caret_at(None, 6));
        // The caret right after the inserted text, or an inline suggestion
        // selected from there.
        assert!(caret_at(Some(NSRange::new(6, 0)), 6));
        assert!(caret_at(Some(NSRange::new(6, 2)), 6));
        // A nominal caret 0, a stale caret, or a rejected insert.
        assert!(!caret_at(Some(NSRange::new(0, 0)), 6));
        assert!(!caret_at(Some(NSRange::new(5, 3)), 6));
        assert!(!caret_at(Some(NSRange::new(10, 0)), 11));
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
