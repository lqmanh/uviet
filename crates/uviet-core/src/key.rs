#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// A printable character, already carrying Shift/Caps Lock case.
    Char(char),
    Backspace,
    Escape,
    Return,
    /// Every key that only ends the composition: caret movement, Tab,
    /// Forward Delete, function keys, and events with no single
    /// character. Split back into named variants when one of them gains
    /// behavior of its own.
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyEvent {
    pub key: Key,
    /// A system shortcut chord is held (the adapter decides which
    /// modifiers form one); the key is meant for the client.
    pub chord: bool,
}

impl KeyEvent {
    pub fn new(key: Key) -> Self {
        Self { key, chord: false }
    }

    pub fn char(ch: char) -> Self {
        Self::new(Key::Char(ch))
    }
}
