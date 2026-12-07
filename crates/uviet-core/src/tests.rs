//! Simulated-typing tests against a fake marked-text client. Expectations
//! are locked to the uvie 3.1.6 engine behavior, ported lean from
//! uvie-mac's `EngineTypingTests` and uvie-host's behavior tests.

use crate::app_language::{AppLanguage, PinnedApp, RememberedLanguages, language_for_app};
use crate::key::{Key, KeyEvent};
use crate::outcome::{Disposition, Edit, Outcome};
use crate::seed::keystrokes;
use crate::settings::{Method, Settings, Theme, ToggleShortcut};
use crate::{Config, Session};
use std::path::PathBuf;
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

    /// Types `text` key by key; `\x08` is Backspace.
    fn type_text(&mut self, session: &mut Session, text: &str) {
        for ch in text.chars() {
            let key = match ch {
                '\x08' => KeyEvent::new(Key::Backspace),
                _ => KeyEvent::char(ch),
            };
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

fn seeded(config: Config, word: &str) -> Session {
    let mut session = Session::new(config);
    assert!(session.seed(word), "seed {word:?}");
    session
}

fn assert_edit(outcome: &Outcome, expected: Edit) {
    assert_eq!(outcome.edits, vec![expected]);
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
fn backspace_deletes_one_character_or_passes_through() {
    for (typed, expected) in [
        ("vie\x08", "vi"),
        // "aow" renders "ao": Backspace drops the visible "o", not the raw "w".
        ("aow\x08", "a"),
        // The rest is reread, so a tone key still edits it.
        ("vieetj\x08s", "viế"),
        ("tieengs\x08f", "tiền"),
        // "vieetjx" shows its raw keys; "vieetj" can't be reread, so it
        // stays plain and "a" starts a new word.
        ("vieetjx\x08a", "vieetja"),
        // "ther" can't be reread either, but another Backspace reaches
        // "the", which can, so the word ends as if typed fresh.
        ("there\x08\x08s", "thé"),
        // Doubling the tone key cancels the tone; the engine keeps both letters.
        ("best\x08s", "bess"),
        // "tẽt" is invalid: the reread word stays and "t" starts a new one.
        ("texn\x08t", "tẽt"),
    ] {
        let mut s = Session::new(Config::default());
        assert_eq!(feed(&mut s, typed), expected, "{typed:?}");
    }

    // Nothing composing: the key belongs to the client.
    let mut s = Session::new(Config::default());
    let outcome = s.handle(KeyEvent::new(Key::Backspace));
    assert_passed(&outcome);
    assert!(outcome.edits.is_empty(), "no synthetic edits: {outcome:?}");
}

#[test]
fn escape_restores_or_passes_through() {
    let key = KeyEvent::new(Key::Escape);

    // A Vietnamese composition restores its literal keystrokes.
    let mut s = Session::new(Config::default());
    let mut screen = Screen::new();
    screen.type_text(&mut s, "vieet");
    assert_eq!(screen.marked, "viêt");
    let outcome = s.handle(key);
    assert_consumed(&outcome);
    screen.apply(&outcome, key);
    assert_eq!(screen.text, "vieet");
    assert_eq!(screen.marked, "");
    assert!(!s.is_composing());

    // After a V-C-V split, Escape restores the whole raw word, not just
    // the last syllable: "bister" shows "bítẻ".
    let mut s = Session::new(Config::default());
    let mut screen = Screen::new();
    screen.type_text(&mut s, "bister");
    let outcome = s.handle(key);
    assert_consumed(&outcome);
    screen.apply(&outcome, key);
    assert_eq!(screen.text, "bister");

    // A literal word has nothing to restore; Escape passes through, and a
    // second press while idle injects nothing.
    let mut s = Session::new(Config::default());
    let mut screen = Screen::new();
    screen.type_text(&mut s, "abc");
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
fn settings_default_is_the_daily_driver() {
    let settings = Settings::default();
    assert_eq!(settings.input_method, Method::Telex);
    assert!(settings.modern_orthography && settings.english_override);
    assert!(!settings.quick_start && !settings.quick_telex && !settings.relaxed_coda);
    assert_eq!(settings.toggle_shortcut, ToggleShortcut::ControlShift);
    assert_eq!(settings.theme, Theme::System);
    assert_eq!(settings.language, "vi");
    assert!(settings.language_per_app && settings.pinned_apps.is_empty());
    // The daily driver reaches the engine intact.
    let config = settings.to_config();
    assert!(config.method == InputMethod::Telex);
    assert!(config.modern_orthography && config.english_override);
    let raw = serde_json::to_string(&settings).unwrap();
    assert!(raw.contains("\"control+shift\""), "{raw}");
    assert!(raw.contains("\"system\""), "{raw}");
    assert!(raw.contains("\"vi\""), "{raw}");
}

#[test]
fn settings_missing_fields_default_and_unknown_fields_are_ignored() {
    let settings = Settings::parse(
        r#"{"input_method":"simple-telex","toggle_shortcut":"option+shift","future":42}"#,
    )
    .unwrap();
    assert_eq!(settings.input_method, Method::SimpleTelex);
    assert_eq!(settings.toggle_shortcut, ToggleShortcut::OptionShift);
    assert!(settings.modern_orthography && settings.english_override);
    assert!(!settings.quick_start && !settings.quick_telex && !settings.relaxed_coda);
    assert_eq!(settings.theme, Theme::System);
    assert_eq!(settings.language, "vi");
    assert!(settings.language_per_app && settings.pinned_apps.is_empty());

    let explicit = Settings::parse(r#"{"theme":"dark","language":"en"}"#).unwrap();
    assert_eq!(explicit.theme, Theme::Dark);
    assert_eq!(explicit.language, "en");
}

#[test]
fn developer_recent_keys_parse_and_clamp() {
    let parsed = |raw: &str| Settings::parse(raw).unwrap().developer;
    let default = Settings::default().developer;
    assert!(!default.enabled);
    assert_eq!(default.recent_keys, None);

    let enabled = parsed(r#"{"developer":{"enabled":true,"recent_keys":500}}"#);
    assert!(enabled.enabled);
    assert_eq!(enabled.recent_keys, Some(500));

    assert_eq!(parsed("{}").recent_keys, None);
    assert_eq!(
        parsed(r#"{"developer":{"enabled":true}}"#).recent_keys,
        None
    );
    assert_eq!(
        parsed(r#"{"developer":{"recent_keys":null}}"#).recent_keys,
        None
    );
    assert_eq!(
        parsed(r#"{"developer":{"recent_keys":42}}"#).recent_keys,
        Some(100)
    );
    assert_eq!(
        parsed(r#"{"developer":{"recent_keys":5000}}"#).recent_keys,
        Some(1_000)
    );
    assert_eq!(
        parsed(r#"{"developer":{"recent_keys":-1}}"#).recent_keys,
        Some(100)
    );
}

#[test]
fn settings_invalid_json_is_an_error() {
    assert!(Settings::parse("{").is_err());
    assert!(Settings::parse(r#"{"input_method":"morse"}"#).is_err());
    assert!(Settings::parse(r#"{"theme":"morse"}"#).is_err());
}

#[test]
fn settings_path_follows_xdg_then_home() {
    let path = |xdg: Option<&str>, home: Option<&str>| {
        Settings::path_with(xdg.map(Into::into), home.map(Into::into))
    };
    assert_eq!(
        path(Some("/cfg"), Some("/home/me")),
        Some(PathBuf::from("/cfg/uviet/settings.json"))
    );
    assert_eq!(
        path(None, Some("/home/me")),
        Some(PathBuf::from("/home/me/.config/uviet/settings.json"))
    );
    // An empty XDG_CONFIG_HOME falls back to HOME.
    assert_eq!(
        path(Some(""), Some("/home/me")),
        Some(PathBuf::from("/home/me/.config/uviet/settings.json"))
    );
    assert_eq!(path(None, None), None);
}

#[test]
fn settings_write_creates_directories_and_reads_back() {
    let dir = std::env::temp_dir().join(format!("uviet-test-{}", std::process::id()));
    let path = dir.join("nested/settings.json");
    let settings = Settings {
        input_method: Method::Vni,
        language_per_app: false,
        pinned_apps: vec![terminal()],
        ..Settings::default()
    };
    settings.write_to(&path).unwrap();
    let read = Settings::parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(read, settings);
    assert!(
        !path.with_extension("json.tmp").exists(),
        "no temp file left behind"
    );
    std::fs::remove_dir_all(&dir).unwrap();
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
    // Other covers keys without a character; control and non-ASCII
    // characters (e.g. arrow keys' function-key characters) arrive as
    // plain Char keys.
    for key in [Key::Other, Key::Char('\t'), Key::Char('\u{F702}')] {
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

#[test]
fn reverse_keystrokes_are_canonical() {
    let telex = [
        ("làm", "lamf"),
        ("lãm", "lamx"),
        ("việt", "vieetj"),
        ("tiếng", "tieengs"),
        ("được", "dduowcj"),
        ("người", "nguowif"),
        ("ăn", "awn"),
        ("mưa", "muwa"),
        ("LÀM", "LAMf"),
        ("ĐƯỢC", "DdUOwCj"),
        ("TIẾNG", "TIEeNGs"),
        ("MƯA", "MUwA"),
        ("ĂN", "AwN"),
    ];
    for (word, expected) in telex {
        for (method, name) in [
            (InputMethod::Telex, "telex"),
            (InputMethod::SimpleTelex, "simple telex"),
        ] {
            assert_eq!(
                keystrokes(word, method).as_deref(),
                Some(expected),
                "{name} {word}"
            );
        }
    }
    let vni = [
        ("làm", "lam2"),
        ("lãm", "lam4"),
        ("việt", "vie6t5"),
        ("tiếng", "tie6ng1"),
        ("được", "d9uo7c5"),
        ("người", "nguo7i2"),
        ("ăn", "a8n"),
        ("mưa", "mu7a"),
        ("LÀM", "LAM2"),
        ("ĐƯỢC", "D9UO7C5"),
        ("TIẾNG", "TIE6NG1"),
        ("MƯA", "MU7A"),
        ("ĂN", "A8N"),
    ];
    for (word, expected) in vni {
        assert_eq!(
            keystrokes(word, InputMethod::Vni).as_deref(),
            Some(expected),
            "{word}"
        );
    }
}

#[test]
fn seed_round_trips_visible_words() {
    let words = [
        "làm", "tiếng", "được", "người", "ăn", "mưa", "ĐƯỢC", "TIẾNG",
    ];
    for (method, name) in [
        (InputMethod::Telex, "telex"),
        (InputMethod::SimpleTelex, "simple telex"),
        (InputMethod::Vni, "vni"),
    ] {
        for word in words {
            let mut session = Session::new(config(method));
            assert!(session.seed(word), "{name} {word}");
            assert!(session.is_composing(), "{name} {word}");
            let outcome = session.handle(KeyEvent::new(Key::Other));
            assert_eq!(
                outcome.edits,
                vec![Edit::CommitText(word.to_string())],
                "{name} {word}"
            );
        }
    }
}

#[test]
fn seed_then_typing_edits_the_seeded_word() {
    for (method, word, key, expected) in [
        (InputMethod::Telex, "lam", Key::Char('f'), "làm"),
        (InputMethod::Telex, "lãm", Key::Char('f'), "làm"),
        (InputMethod::Telex, "la", Key::Char('n'), "lan"),
        (InputMethod::Telex, "la", Key::Backspace, "l"),
        (InputMethod::Vni, "lãm", Key::Char('2'), "làm"),
        // The adapter seeds only the prefix ending at the caret; `x`
        // tones "hu" itself and leaves "yền" outside.
        (InputMethod::Telex, "hu", Key::Char('x'), "hũ"),
        // An open "ươ" needs one horn key per vowel to replay.
        (InputMethod::Telex, "đượ", Key::Char('s'), "đướ"),
    ] {
        let mut session = seeded(config(method), word);
        assert_edit(
            &session.handle(KeyEvent::new(key)),
            Edit::SetComposition(expected.to_string()),
        );
    }

    // A plain seeded word's keys are its text, so the guard must not fire.
    let mut session = seeded(Config::default(), "the");
    session.handle(KeyEvent::char('r'));
    assert_edit(
        &session.handle(KeyEvent::char('e')),
        Edit::SetComposition("there".to_string()),
    );
}

#[test]
fn seed_accepts_either_tone_position() {
    use crate::seed::same_spelling_with_tone_moved;

    let modern = Config {
        modern_orthography: true,
        ..Config::default()
    };
    let vni_modern = Config {
        method: InputMethod::Vni,
        modern_orthography: true,
        ..Config::default()
    };
    // Cross-convention seed; the next key re-renders in the configured way.
    for (config, word, key, expected) in [
        (modern, "hòa", Key::Char('s'), "hoá"),
        (Config::default(), "hoà", Key::Char('s'), "hóa"),
        (vni_modern, "hòa", Key::Char('1'), "hoá"),
    ] {
        let mut session = seeded(config, word);
        assert_edit(
            &session.handle(KeyEvent::new(key)),
            Edit::SetComposition(expected.to_string()),
        );
    }

    assert!(same_spelling_with_tone_moved("hòa", "hoà"));
    assert!(!same_spelling_with_tone_moved("hòa", "hỏa"));
}

#[test]
fn invalid_key_on_a_seeded_word_starts_a_new_composition() {
    for (word, key, expected) in [
        (
            "Việt",
            Key::Char('x'),
            vec![
                Edit::CommitText("Việt".to_string()),
                Edit::SetComposition("x".to_string()),
            ],
        ),
        (
            "được",
            Key::Char('x'),
            vec![
                Edit::CommitText("được".to_string()),
                Edit::SetComposition("x".to_string()),
            ],
        ),
        // The key repeats the last reread key, but it is not a tone cancel.
        (
            "tên",
            Key::Char('n'),
            vec![
                Edit::CommitText("tên".to_string()),
                Edit::SetComposition("n".to_string()),
            ],
        ),
        // A valid edit and a modifier cancel stay in the seeded composition.
        (
            "Việt",
            Key::Char('s'),
            vec![Edit::SetComposition("Viết".to_string())],
        ),
        (
            "ă",
            Key::Char('w'),
            vec![Edit::SetComposition("aw".to_string())],
        ),
        // A tone cancel keeps both letters.
        (
            "bé",
            Key::Char('s'),
            vec![Edit::SetComposition("bess".to_string())],
        ),
    ] {
        let mut session = seeded(Config::default(), word);
        assert_eq!(session.handle(KeyEvent::new(key)).edits, expected);
    }

    // The commit carries the engine's render; the direct renderer keeps
    // the document's spelling because a composition follows.
    let mut session = Session::new(Config {
        modern_orthography: true,
        ..Config::default()
    });
    assert!(session.seed("hòa"));
    assert_eq!(
        session.handle(KeyEvent::char('h')).edits,
        vec![
            Edit::CommitText("hoà".to_string()),
            Edit::SetComposition("h".to_string()),
        ]
    );

    // A word typed in this session still restores its raw keys.
    let mut session = Session::new(Config::default());
    for ch in "Vieetj".chars() {
        session.handle(KeyEvent::char(ch));
    }
    assert_edit(
        &session.handle(KeyEvent::char('x')),
        Edit::SetComposition("Vieetjx".to_string()),
    );
}

#[test]
fn seed_rejects_text_it_cannot_replay() {
    for text in ["", "việt!", "hello world", "vie\u{0323}\u{0302}t", "😀"] {
        let mut session = Session::new(Config::default());
        assert!(!session.seed(text), "{text:?}");
        assert!(!session.is_composing(), "{text:?}");
        assert_eq!(
            session.handle(KeyEvent::char('a')).edits,
            vec![Edit::SetComposition("a".to_string())],
            "a failed seed leaves the session usable: {text:?}"
        );
    }
}

fn terminal() -> PinnedApp {
    PinnedApp {
        id: "com.apple.Terminal".to_owned(),
        name: "Terminal".to_owned(),
        language: AppLanguage::English,
    }
}

#[test]
fn remembered_languages_round_trip() {
    let dir = std::env::temp_dir().join(format!("uviet-app-languages-{}", std::process::id()));
    let path = dir.join("app-languages.json");
    let mut languages = RememberedLanguages::default();

    assert_eq!(languages.get("com.apple.Terminal"), None);
    assert!(languages.set("com.apple.Terminal", AppLanguage::English));
    assert!(!languages.set("com.apple.Terminal", AppLanguage::English));

    languages.write_to(&path).unwrap();
    assert_eq!(RememberedLanguages::read_from(&path), languages);
    assert!(
        !path.with_extension("json.tmp").exists(),
        "no temp file left behind"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn language_for_app_rule() {
    use AppLanguage::{English, Vietnamese};
    let on = Settings {
        pinned_apps: vec![terminal()],
        ..Settings::default()
    };
    let off = Settings {
        language_per_app: false,
        ..on.clone()
    };
    let mut remembered = RememberedLanguages::default();
    remembered.set("com.apple.Safari", Vietnamese);
    let rule = |settings: &Settings, app_id: &str, current| {
        language_for_app(settings, &remembered, app_id, current)
    };

    // A pinned app always uses its pinned language.
    assert_eq!(rule(&on, "com.apple.Terminal", Vietnamese), Some(English));
    // An unpinned app uses its remembered language.
    assert_eq!(rule(&on, "com.apple.Safari", English), Some(Vietnamese));
    // A new app starts in the current language.
    assert_eq!(rule(&on, "com.example.New", English), Some(English));
    // The switch off leaves the global language alone.
    assert_eq!(rule(&off, "com.apple.Terminal", Vietnamese), None);
}
