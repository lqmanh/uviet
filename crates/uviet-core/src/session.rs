use crate::key::{Key, KeyEvent};
use crate::outcome::{Disposition, Edit, Outcome};
use uvie::diff::Diffable;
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

/// One client's composition session.
pub struct Session {
    engine: UltraFastViEngine,
    /// The current composition was primed from text that differs from its
    /// replayed keys, so the raw keys are ours rather than the user's.
    seeded: bool,
    /// What Backspace left that the engine can't reread, such as `ther`
    /// from an English `there`. It stays marked so another Backspace can
    /// still reach a word that rereads; any other key commits it first.
    pending: String,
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
        // The engine never rewrites earlier words on its own; the input
        // method re-enters one only by seeding it.
        engine.set_cross_word_rewrite(false);
        Self {
            engine,
            seeded: false,
            pending: String::new(),
        }
    }

    pub fn is_composing(&self) -> bool {
        !self.pending.is_empty() || self.engine.is_composing_diff()
    }

    /// Prime the session with text that is already in the client: replay
    /// its canonical keystrokes and require the engine to render that text,
    /// or the same spelling with its tone on another vowel. An open horn
    /// run that renders differently is retried with one horn key per vowel.
    /// Returns false and leaves the session empty when the text cannot be
    /// replayed, so a seed never half-applies.
    pub fn seed(&mut self, text: &str) -> bool {
        let method = self.engine.input_method();
        let Some(keys) = crate::seed::keystrokes(text, method) else {
            self.reset();
            return false;
        };
        if self.try_seed(text, &keys) {
            return true;
        }
        let per_vowel = crate::seed::keystrokes_per_vowel_horn(text, method);
        per_vowel.is_some_and(|per_vowel| per_vowel != keys && self.try_seed(text, &per_vowel))
    }

    /// Reset and replay `keys`; true when the engine renders `text`, with
    /// the tone on either vowel.
    fn try_seed(&mut self, text: &str, keys: &str) -> bool {
        self.reset();
        for ch in keys.chars() {
            self.engine.feed_diff(ch);
        }
        let rendered = self.engine.current_output_diff();
        if !self.is_composing()
            || (&*rendered != text && !crate::seed::same_spelling_with_tone_moved(&rendered, text))
        {
            self.engine.reset_diff();
            return false;
        }
        self.seeded = keys != text;
        true
    }

    /// Whether the engine is currently showing its literal keystrokes
    /// instead of a Vietnamese render.
    fn shows_raw_keys(&self) -> bool {
        self.is_composing()
            && raw_passthrough(
                &self.engine.word_raw_string(),
                &self.engine.current_output_diff(),
            )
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
        self.reset();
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
        self.seeded = false;
        self.pending.clear();
    }

    pub fn handle(&mut self, key: KeyEvent) -> Outcome {
        if !self.pending.is_empty() && key.key != Key::Backspace {
            let pending = std::mem::take(&mut self.pending);
            return start_composition(pending, self.handle(key));
        }
        // Chords insert or delete text the engine never sees.
        if key.chord {
            return self.finish();
        }
        let seeded_char = self.seeded && matches!(key.key, Key::Char(_));
        let before_raw = seeded_char && self.shows_raw_keys();
        let seeded_word = (seeded_char && !before_raw).then(|| self.shown());
        let outcome = match key.key {
            Key::Char(ch) => self.handle_char(ch),
            Key::Backspace => self.handle_backspace(),
            Key::Escape => self.handle_escape(),
            Key::Return => self.handle_return(),
            Key::Other => self.finish(),
        };
        if let Some(word) = seeded_word
            && self.shows_raw_keys()
            && !matches!(key.key, Key::Char(ch) if crate::seed::doubled_tone_key(&word, ch, &self.shown()))
        {
            // The engine fell back to its raw keys: commit the seeded word
            // and start a new composition with this key.
            self.reset();
            return start_composition(word, self.handle(key));
        }
        if !self.is_composing() {
            self.seeded = false;
        }
        outcome
    }

    /// The engine's shown text: empty when it is not composing.
    pub fn shown(&self) -> String {
        if !self.pending.is_empty() {
            self.pending.clone()
        } else if self.engine.is_composing_diff() {
            self.engine.current_output_diff().to_string()
        } else {
            String::new()
        }
    }

    /// The engine's raw keys, for debug recordings.
    pub fn raw_keys(&self) -> String {
        self.engine.word_raw_string().to_string()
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
        let mut rest = self.shown();
        rest.pop();
        // Reread the shorter word so the next key edits it, the same way
        // direct rendering picks up a word from the screen.
        let reread = self.seed(&rest);
        if !reread && !rest.is_empty() {
            self.pending = rest.clone();
        }
        Outcome {
            edits: vec![Edit::SetComposition(rest)],
            disposition: Disposition::Consume,
        }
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

/// Commit `word`, then apply the outcome of the key that follows it.
fn start_composition(word: String, mut outcome: Outcome) -> Outcome {
    let mut edits = Vec::with_capacity(outcome.edits.len() + 1);
    edits.push(Edit::CommitText(word));
    edits.append(&mut outcome.edits);
    Outcome {
        edits,
        disposition: outcome.disposition,
    }
}

/// Mirrors uvie's private raw-passthrough check: the shown text is the raw
/// keystrokes, with `dd` allowed to appear as `đ`.
fn raw_passthrough(raw: &str, shown: &str) -> bool {
    let mut raw = raw.chars().peekable();
    let mut shown = shown.chars();
    while let Some(ch) = raw.next() {
        if ch.eq_ignore_ascii_case(&'d')
            && raw
                .peek()
                .is_some_and(|next| next.eq_ignore_ascii_case(&'d'))
        {
            raw.next();
            match shown.next() {
                Some('đ') | Some('Đ') => continue,
                _ => return false,
            }
        }
        match shown.next() {
            Some(shown) if shown == ch => {}
            _ => return false,
        }
    }
    shown.next().is_none()
}
