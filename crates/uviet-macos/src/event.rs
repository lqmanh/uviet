use objc2_app_kit::{NSEvent, NSEventModifierFlags};
use uviet_core::{Key, KeyEvent, ToggleShortcut};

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

/// The modifiers of the configured toggle chord.
fn chord_flags(shortcut: ToggleShortcut) -> NSEventModifierFlags {
    use NSEventModifierFlags as Flags;
    match shortcut {
        ToggleShortcut::ControlShift => Flags::Control | Flags::Shift,
        ToggleShortcut::OptionShift => Flags::Option | Flags::Shift,
        ToggleShortcut::CommandShift => Flags::Command | Flags::Shift,
        ToggleShortcut::ControlOption => Flags::Control | Flags::Option,
    }
}

/// One step of the language toggle: given the configured chord, whether it
/// is armed and the modifiers now held, returns whether it stays armed and
/// whether to toggle. Caps Lock and Fn are ignored, so their state never
/// breaks the chord. Any other modifier joining disarms it, because system
/// shortcuts like Command+Control+Shift+4 never deliver a keyDown that
/// would.
pub(super) fn toggle_chord(
    shortcut: ToggleShortcut,
    armed: bool,
    flags: NSEventModifierFlags,
) -> (bool, bool) {
    let chord = chord_flags(shortcut);
    let held = flags.intersection(
        NSEventModifierFlags::Control
            | NSEventModifierFlags::Shift
            | NSEventModifierFlags::Command
            | NSEventModifierFlags::Option,
    );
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
    use uviet_core::ToggleShortcut as Shortcut;

    /// Feeds modifier states through the chord and reports each toggle.
    fn run(shortcut: Shortcut, states: &[Flags]) -> Vec<bool> {
        let mut armed = false;
        states
            .iter()
            .map(|&flags| {
                let (next, toggle) = toggle_chord(shortcut, armed, flags);
                armed = next;
                toggle
            })
            .collect()
    }

    const NONE: Flags = Flags::empty();
    const CTRL: Flags = Flags::Control;
    const SHIFT: Flags = Flags::Shift;
    const OPTION: Flags = Flags::Option;
    const COMMAND: Flags = Flags::Command;

    fn chord_of(shortcut: Shortcut) -> Flags {
        match shortcut {
            Shortcut::ControlShift => CTRL | SHIFT,
            Shortcut::OptionShift => OPTION | SHIFT,
            Shortcut::CommandShift => COMMAND | SHIFT,
            Shortcut::ControlOption => CTRL | OPTION,
        }
    }

    #[test]
    fn releasing_the_chord_toggles_once() {
        let both = CTRL | SHIFT;
        assert_eq!(
            run(Shortcut::ControlShift, &[CTRL, both, CTRL, NONE]),
            [false, false, false, true]
        );
        assert_eq!(
            run(Shortcut::ControlShift, &[SHIFT, both, SHIFT, NONE]),
            [false, false, false, true]
        );
        assert_eq!(run(Shortcut::ControlShift, &[both, NONE]), [false, true]);
    }

    #[test]
    fn caps_lock_and_fn_do_not_matter() {
        let extra = Flags::CapsLock | Flags::Function;
        let both = CTRL | SHIFT | extra;
        assert_eq!(run(Shortcut::ControlShift, &[both, extra]), [false, true]);
    }

    #[test]
    fn another_modifier_disarms() {
        let both = CTRL | SHIFT;
        let with_command = both | COMMAND;
        assert_eq!(
            run(
                Shortcut::ControlShift,
                &[both, with_command, both - SHIFT, NONE]
            ),
            [false; 4]
        );
        assert_eq!(
            run(Shortcut::ControlShift, &[both, both | OPTION, NONE]),
            [false; 3]
        );
    }

    #[test]
    fn a_single_modifier_never_toggles() {
        assert_eq!(
            run(Shortcut::ControlShift, &[CTRL, NONE, SHIFT, NONE]),
            [false; 4]
        );
    }

    #[test]
    fn every_chord_toggles_and_disarms_on_its_own_modifiers() {
        for shortcut in [
            Shortcut::ControlShift,
            Shortcut::OptionShift,
            Shortcut::CommandShift,
            Shortcut::ControlOption,
        ] {
            let chord = chord_of(shortcut);
            // Pressing the pair arms, releasing toggles.
            assert_eq!(run(shortcut, &[chord, NONE]), [false, true], "{shortcut:?}");
            // Caps Lock and Fn never break it.
            assert_eq!(
                run(shortcut, &[chord | Flags::CapsLock | Flags::Function, NONE]),
                [false, true],
                "{shortcut:?}"
            );
            // A modifier outside the chord disarms.
            let other = match shortcut {
                Shortcut::ControlShift => COMMAND,
                Shortcut::OptionShift => CTRL,
                Shortcut::CommandShift => OPTION,
                Shortcut::ControlOption => SHIFT,
            };
            assert_eq!(
                run(shortcut, &[chord, chord | other, NONE]),
                [false; 3],
                "{shortcut:?}"
            );
        }
    }
}
