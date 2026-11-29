use objc2_app_kit::{NSEvent, NSEventModifierFlags};
use uviet_core::{Key, KeyEvent};

pub(super) fn map_event(event: &NSEvent) -> KeyEvent {
    let flags = event.modifierFlags();
    let chord = flags.intersects(
        NSEventModifierFlags::Command
            | NSEventModifierFlags::Control
            | NSEventModifierFlags::Option,
    );
    let key = match event.keyCode() {
        51 => Key::Backspace,
        53 => Key::Escape,
        36 | 76 => Key::Return,
        // Everything else is classified by its character: movement and
        // function keys carry non-ASCII function-key characters (or none),
        // which the session already treats as end-of-word.
        _ => match single_character(event) {
            Some(ch) => Key::Char(ch),
            None => Key::Other,
        },
    };
    KeyEvent { key, chord }
}

fn single_character(event: &NSEvent) -> Option<char> {
    let characters = event.characters()?;
    match characters.len_utf16() {
        0 => None,
        // A one-unit string cannot hold a surrogate pair, so the single
        // unit is the whole character.
        1 => char::from_u32(characters.characterAtIndex(0) as u32),
        _ => None,
    }
}
