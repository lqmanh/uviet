//! Simulated-typing tests against a fake marked-text client. Expectations
//! are locked to the uvie 3.1.6 engine behavior, ported lean from
//! uvie-mac's `EngineTypingTests` and uvie-host's behavior tests.

use crate::key::{Key, KeyEvent};
use crate::outcome::{Disposition, Edit, Outcome};
use crate::{Config, Session};
use uvie::InputMethod;

/// A minimal marked-text client: final text plus a live marked range.
struct Screen {
    text: String,
    marked: String,
}

impl Screen {
    fn new() -> Self {
        Self {
            text: String::new(),
            marked: String::new(),
        }
    }

    fn apply(&mut self, outcome: &Outcome, key: KeyEvent) -> bool {
        for edit in &outcome.edits {
            match edit {
                Edit::CommitText(final_text) => {
                    self.marked.clear();
                    self.text.push_str(final_text);
                }
                Edit::SetComposition(shown) => self.marked = shown.clone(),
            }
        }
        if outcome.disposition == Disposition::Pass {
            match key.key {
                Key::Char(ch) => self.text.push(ch),
                Key::Return => self.text.push('\n'),
                _ => {}
            }
        }
        outcome.disposition == Disposition::Consume
    }

    fn type_text(&mut self, session: &mut Session, text: &str) {
        for ch in text.chars() {
            let key = KeyEvent::char(ch);
            let outcome = session.handle(key);
            self.apply(&outcome, key);
        }
    }
}

/// Type `text` into an existing session and return the reconstructed screen
/// (final text plus whatever is still marked).
fn feed(session: &mut Session, text: &str) -> String {
    let mut screen = Screen::new();
    screen.type_text(session, text);
    screen.text + &screen.marked
}

/// Type `text` through a fresh session configured with `config`.
fn check(config: Config, text: &str) -> String {
    let mut session = Session::new(config);
    feed(&mut session, text)
}

fn config(method: InputMethod) -> Config {
    Config {
        method,
        ..Config::default()
    }
}

fn assert_consumed(outcome: &Outcome) {
    assert_eq!(
        outcome.disposition,
        Disposition::Consume,
        "key not consumed"
    );
}

fn assert_passed(outcome: &Outcome) {
    assert_eq!(outcome.disposition, Disposition::Pass, "key not passed");
}

#[test]
fn telex_tones_and_modifiers() {
    for (typed, expected) in [
        ("vieetj", "việt"),
        ("chaof", "chào"),
        ("dduowjc", "được"),
        ("tieengs", "tiếng"),
        ("nguowif", "người"),
        ("aa", "â"),
        ("ddang", "đang"),
        ("AS", "Á"),
        ("TIEENGS", "TIẾNG"),
    ] {
        assert_eq!(check(Config::default(), typed), expected);
    }
}

#[test]
fn vni_and_simple_telex() {
    for (typed, expected) in [
        ("a1", "á"),
        ("tieng61", "tiếng"),
        ("d9u7o7c5", "được"),
        ("a66", "a6"),
    ] {
        assert_eq!(check(config(InputMethod::Vni), typed), expected);
    }
    for (typed, expected) in [("as", "á"), ("aa", "â"), ("vieejt", "việt")] {
        assert_eq!(check(config(InputMethod::SimpleTelex), typed), expected);
    }
}

#[test]
fn modern_orthography_tone_placement() {
    assert_eq!(
        check(
            Config {
                modern_orthography: true,
                ..Config::default()
            },
            "hoaf"
        ),
        "hoà"
    );
    assert_eq!(check(Config::default(), "hoaf"), "hòa");
}

#[test]
fn english_override_types_literally() {
    for word in ["ghost", "book", "system"] {
        let mut s = Session::new(Config::default());
        assert_eq!(feed(&mut s, word), word);
        assert!(
            s.is_composing(),
            "{word}: the engine owns the literal word on screen"
        );
    }
}

#[test]
fn space_commits_the_word_and_passes_through() {
    assert_eq!(check(Config::default(), "vieetj "), "việt ");
    assert_eq!(check(Config::default(), "vieetj."), "việt.");
    let mut s = Session::new(Config::default());
    let outcome = s.handle(KeyEvent::char(' '));
    assert!(!s.is_composing());
    assert!(outcome.edits.is_empty(), "an idle boundary injects nothing");
}

#[test]
fn vcv_split_word_commits_whole_shown_word() {
    assert_eq!(check(Config::default(), "neebo"), "nêbo");
    // A glued multi-syllable token is never a single Vietnamese word, so
    // the engine's commit rule restores the literal keystrokes (locked
    // uvie 3.1.6 behavior; the composing render stays "nêbo").
    assert_eq!(check(Config::default(), "neebo "), "neebo ");
}

#[test]
fn return_commits_with_newline_boundary_and_passes() {
    let mut s = Session::new(Config::default());
    let mut screen = Screen::new();
    screen.type_text(&mut s, "vieetj");
    let key = KeyEvent::new(Key::Return);
    let outcome = s.handle(key);
    assert_passed(&outcome);
    screen.apply(&outcome, key);
    assert_eq!(screen.text, "việt\n");
    assert!(!s.is_composing());
}

#[test]
fn backspace_edits_the_composing_word() {
    let mut s = Session::new(Config::default());
    let mut screen = Screen::new();
    screen.type_text(&mut s, "vie");
    let key = KeyEvent::new(Key::Backspace);
    let outcome = s.handle(key);
    assert_consumed(&outcome);
    screen.apply(&outcome, key);
    assert_eq!(screen.marked, "vi");
}

#[test]
fn backspace_drains_invisible_raw_keys() {
    // "aow" renders "ao": the 'w' produced no glyph, so the first
    // Backspace must keep draining until the visible word changes.
    let mut s = Session::new(Config::default());
    let mut screen = Screen::new();
    screen.type_text(&mut s, "aow");
    assert_eq!(screen.marked, "ao");

    let key = KeyEvent::new(Key::Backspace);
    let outcome = s.handle(key);
    assert_consumed(&outcome);
    screen.apply(&outcome, key);
    assert_eq!(screen.marked, "a");
}

#[test]
fn backspace_when_not_composing_passes_through() {
    let mut s = Session::new(Config::default());
    let key = KeyEvent::new(Key::Backspace);
    let outcome = s.handle(key);
    assert_passed(&outcome);
    assert!(outcome.edits.is_empty(), "no synthetic edits: {outcome:?}");
}

#[test]
fn escape_restores_the_literal_keystrokes() {
    let mut s = Session::new(Config::default());
    let mut screen = Screen::new();
    screen.type_text(&mut s, "vieet");
    assert_eq!(screen.marked, "viêt");

    let key = KeyEvent::new(Key::Escape);
    let outcome = s.handle(key);
    assert_consumed(&outcome);
    screen.apply(&outcome, key);
    assert_eq!(screen.text, "vieet");
    assert_eq!(screen.marked, "");
    assert!(!s.is_composing());
}

#[test]
fn escape_restores_whole_word_after_syllable_split() {
    // "bister" renders "bítẻ" after a V-C-V split; Escape must restore
    // the WHOLE raw word.
    let mut s = Session::new(Config::default());
    let mut screen = Screen::new();
    screen.type_text(&mut s, "bister");
    let key = KeyEvent::new(Key::Escape);
    let outcome = s.handle(key);
    assert_consumed(&outcome);
    screen.apply(&outcome, key);
    assert_eq!(screen.text, "bister");
}

#[test]
fn escape_passes_through_when_nothing_to_restore() {
    // "abc" renders literally - nothing to restore.
    let mut s = Session::new(Config::default());
    let mut screen = Screen::new();
    screen.type_text(&mut s, "abc");
    let key = KeyEvent::new(Key::Escape);
    let outcome = s.handle(key);
    assert_passed(&outcome);
    screen.apply(&outcome, key);
    assert_eq!(screen.text, "abc");
    assert!(!s.is_composing());

    let outcome = s.handle(key);
    assert_passed(&outcome);
    assert!(outcome.edits.is_empty());
}

#[test]
fn finish_commits_the_shown_composition_as_is() {
    let mut s = Session::new(Config::default());
    for ch in "vieet".chars() {
        s.handle(KeyEvent::char(ch));
    }
    let outcome = s.finish();
    assert_eq!(
        outcome.edits,
        vec![Edit::CommitText("viêt".to_string())],
        "a forced finish commits exactly what was shown"
    );
    assert!(!s.is_composing());

    let outcome = s.finish();
    assert!(outcome.edits.is_empty());
}

#[test]
fn chords_commit_as_shown_and_pass() {
    let mut s = Session::new(Config::default());
    let mut screen = Screen::new();
    screen.type_text(&mut s, "vie");
    let key = KeyEvent {
        key: Key::Char('a'),
        chord: true,
    };
    let outcome = s.handle(key);
    assert_passed(&outcome);
    assert_eq!(
        outcome.edits,
        vec![Edit::CommitText("vie".to_string())],
        "the word is committed as shown, not re-transformed"
    );
    screen.apply(&outcome, key);
    assert!(!s.is_composing());
}

#[test]
fn unhandled_keys_finish_and_pass() {
    // '\t' and '\u{F702}' cover how event.rs classifies Tab and arrow
    // keys after the keycode table was dropped: control characters and
    // function-key characters arrive as plain Char keys.
    for key in [
        Key::Other,
        Key::Char('é'),
        Key::Char('\t'),
        Key::Char('\u{F702}'),
    ] {
        let mut s = Session::new(Config::default());
        let mut screen = Screen::new();
        screen.type_text(&mut s, "vie");
        let key = KeyEvent::new(key);
        let outcome = s.handle(key);
        assert_eq!(outcome.disposition, Disposition::Pass, "{key:?}");
        assert_eq!(
            outcome.edits,
            vec![Edit::CommitText("vie".to_string())],
            "{key:?}"
        );
        assert!(!s.is_composing(), "{key:?}");
    }
}
