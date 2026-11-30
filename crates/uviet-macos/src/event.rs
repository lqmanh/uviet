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

/// One step of the Control+Shift language toggle: given whether the chord
/// is armed and the modifiers now held, returns whether it stays armed and
/// whether to toggle. Caps Lock and Fn are ignored, so their state never
/// breaks the chord. Any other modifier joining disarms it, because system
/// shortcuts like Command+Control+Shift+4 never deliver a keyDown that
/// would.
pub(super) fn toggle_chord(armed: bool, flags: NSEventModifierFlags) -> (bool, bool) {
    let chord = NSEventModifierFlags::Control | NSEventModifierFlags::Shift;
    let held =
        flags.intersection(chord | NSEventModifierFlags::Command | NSEventModifierFlags::Option);
    if held == chord {
        (true, false)
    } else if !held.difference(chord).is_empty() {
        (false, false)
    } else if held.is_empty() {
        (false, armed)
    } else {
        // One chord key released, the other still held.
        (armed, false)
    }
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

#[cfg(test)]
mod tests {
    use super::toggle_chord;
    use objc2_app_kit::NSEventModifierFlags as Flags;

    /// Feeds modifier states through the chord and reports each toggle.
    fn run(states: &[Flags]) -> Vec<bool> {
        let mut armed = false;
        states
            .iter()
            .map(|&flags| {
                let (next, toggle) = toggle_chord(armed, flags);
                armed = next;
                toggle
            })
            .collect()
    }

    const NONE: Flags = Flags::empty();
    const CTRL: Flags = Flags::Control;
    const SHIFT: Flags = Flags::Shift;

    #[test]
    fn releasing_the_chord_toggles_once() {
        let both = CTRL.union(SHIFT);
        assert_eq!(run(&[CTRL, both, CTRL, NONE]), [false, false, false, true]);
        assert_eq!(
            run(&[SHIFT, both, SHIFT, NONE]),
            [false, false, false, true]
        );
        assert_eq!(run(&[both, NONE]), [false, true]);
    }

    #[test]
    fn caps_lock_and_fn_do_not_matter() {
        let extra = Flags::CapsLock.union(Flags::Function);
        let both = CTRL.union(SHIFT).union(extra);
        assert_eq!(run(&[both, extra]), [false, true]);
    }

    #[test]
    fn another_modifier_disarms() {
        let both = CTRL.union(SHIFT);
        let with_command = both.union(Flags::Command);
        assert_eq!(
            run(&[both, with_command, both.difference(SHIFT), NONE]),
            [false; 4]
        );
        assert_eq!(run(&[both, both.union(Flags::Option), NONE]), [false; 3]);
    }

    #[test]
    fn a_single_modifier_never_toggles() {
        assert_eq!(run(&[CTRL, NONE, SHIFT, NONE]), [false; 4]);
    }
}
