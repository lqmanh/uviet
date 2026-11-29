use crate::key::{Key, KeyEvent};
use crate::outcome::{Disposition, Edit, Outcome};
use uvie::diff::Diffable;
use uvie::syllable::MAX_WORD_LEN;
use uvie::{InputMethod, UltraFastViEngine};

/// `Default` is Telex with the English dictionary override on and every
/// other option off.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Config {
    pub method: InputMethod,
    pub quick_start: bool,
    pub quick_telex: bool,
    pub modern_orthography: bool,
    pub relaxed_coda: bool,
    pub english_override: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            method: InputMethod::Telex,
            quick_start: false,
            quick_telex: false,
            modern_orthography: false,
            relaxed_coda: false,
            english_override: true,
        }
    }
}

/// Invisible raw keys a Backspace may have to pop before the visible word
/// changes (`vieet`'s second `e`, `aow`'s `w`): never more than one word's
/// worth of raw keys, uvie's published bound.
const MAX_BACKSPACE_DRAIN: usize = MAX_WORD_LEN;

/// One client's composition session.
pub struct Session {
    engine: UltraFastViEngine,
}

impl Session {
    pub fn new(config: Config) -> Self {
        let mut engine = UltraFastViEngine::new();
        engine.set_input_method(config.method);
        engine.set_quick_start(config.quick_start);
        engine.set_quick_telex(config.quick_telex);
        engine.set_modern_orthography(config.modern_orthography);
        engine.set_relaxed_coda(config.relaxed_coda);
        engine.set_english_override(config.english_override);
        // Committed text is immutable in this host: never rewrite words
        // the session has already released to the client.
        engine.set_cross_word_rewrite(false);
        Self { engine }
    }

    pub fn is_composing(&self) -> bool {
        self.engine.is_composing_diff()
    }

    /// Commit the shown composition exactly as rendered, then reset. Used
    /// when text or caret state changes outside the session's control; the
    /// engine's commit rules never run on a forced finish.
    pub fn finish(&mut self) -> Outcome {
        let shown = self.shown();
        let mut edits = Vec::new();
        if !shown.is_empty() {
            edits.push(Edit::CommitText(shown));
        }
        self.engine.reset_diff();
        Outcome {
            edits,
            disposition: Disposition::Pass,
        }
    }

    /// Drop all session state without inserting anything. Used when the
    /// client's state can no longer be trusted (a handler panic, a marked
    /// range the client altered behind the session's back).
    pub fn reset(&mut self) {
        self.engine.reset_diff();
    }

    pub fn handle(&mut self, key: KeyEvent) -> Outcome {
        // Chords insert or delete text the engine never sees.
        if key.chord {
            return self.finish();
        }
        match key.key {
            Key::Char(ch) => self.handle_char(ch),
            Key::Backspace => self.handle_backspace(),
            Key::Escape => self.handle_escape(),
            Key::Return => self.handle_return(),
            Key::Other => self.finish(),
        }
    }

    fn shown(&self) -> String {
        if self.is_composing() {
            self.engine.current_output_diff().to_string()
        } else {
            String::new()
        }
    }

    fn handle_char(&mut self, ch: char) -> Outcome {
        if !ch.is_ascii() || (ch as u32) < 32 {
            return self.finish();
        }
        if ch.is_ascii_alphanumeric() {
            let (backspaces, output) = self.engine.feed_diff(ch);
            if backspaces == 0 && output.is_empty() && !self.is_composing() {
                return self.finish();
            }
            return self.set_composition();
        }
        self.commit_with_boundary(ch)
    }

    fn handle_backspace(&mut self) -> Outcome {
        if !self.is_composing() {
            // Nothing of ours to delete: the client deletes natively, and
            // finish() on an empty composition is exactly that bare reset.
            return self.finish();
        }
        // A raw key that renders nothing produces an empty diff, so keep
        // popping until the visible word changes or the word is gone.
        let mut diff = self.engine.backspace_diff();
        let mut drained = 0;
        while diff.0 == 0
            && diff.1.is_empty()
            && self.is_composing()
            && drained < MAX_BACKSPACE_DRAIN
        {
            diff = self.engine.backspace_diff();
            drained += 1;
        }
        if !self.is_composing() {
            return Outcome {
                edits: vec![Edit::SetComposition(String::new())],
                disposition: Disposition::Consume,
            };
        }
        self.set_composition()
    }

    fn handle_escape(&mut self) -> Outcome {
        if self.is_composing() {
            let output = self.engine.current_output_diff().to_string();
            let raw = self.engine.word_raw_string().to_string();
            // An empty raw means the word outgrew the engine's buffer and
            // cannot be restored.
            if !raw.is_empty() && raw != output {
                self.engine.reset_diff();
                return Outcome {
                    edits: vec![Edit::CommitText(raw)],
                    disposition: Disposition::Consume,
                };
            }
        }
        self.finish()
    }

    fn handle_return(&mut self) -> Outcome {
        let outcome = self.commit_with_boundary('\n');
        // No post-commit context survives a newline in this host.
        self.engine.reset_diff();
        outcome
    }

    fn set_composition(&mut self) -> Outcome {
        Outcome {
            edits: vec![Edit::SetComposition(
                self.engine.current_output_diff().to_string(),
            )],
            disposition: Disposition::Consume,
        }
    }

    /// The boundary character itself is never part of the committed text:
    /// it passes through and the client inserts it natively.
    fn commit_with_boundary(&mut self, boundary: char) -> Outcome {
        let was_composing = self.is_composing();
        let mut edits = Vec::new();
        if was_composing {
            let shown = self.shown();
            let (backspaces, suffix) = self.engine.commit_with_boundary_diff(boundary);
            let suffix = suffix.to_owned();
            let shown_len = shown.chars().count();
            if backspaces > shown_len {
                // The rewrite reaches before the shown word and the client
                // cannot reproduce it: commit what is displayed as-is.
                edits.push(Edit::CommitText(shown));
                self.engine.reset_diff();
                return Outcome {
                    edits,
                    disposition: Disposition::Pass,
                };
            }
            let kept: String = shown.chars().take(shown_len - backspaces).collect();
            edits.push(Edit::CommitText(format!("{kept}{suffix}")));
        } else {
            self.engine.commit_with_boundary_diff(boundary);
        }
        if was_composing || self.engine.trailing_gap() > 0 {
            self.engine.note_separator(boundary);
        } else {
            self.engine.reset_diff();
        }
        Outcome {
            edits,
            disposition: Disposition::Pass,
        }
    }
}
