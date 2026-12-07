//! Reverse conversion from visible Vietnamese text to canonical keystrokes.
//!
//! The input method uses this to prime a session with text that is already
//! in the client (the caret moved into a word, or a controller activated
//! with text around it), so the next key edits that word instead of
//! starting a new one. Only NFC precomposed text is supported.
//!
//! The decomposition mirrors `uvie`'s private
//! `decompose_vietnamese_char`; remove this copy when it moves upstream.

use uvie::InputMethod;

/// A Vietnamese modifier carried by a base letter.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Modifier {
    Circumflex,
    Breve,
    Horn,
    Stroke,
}

/// A Vietnamese tone mark.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tone {
    Acute,
    Grave,
    Hook,
    Tilde,
    Dot,
}

#[derive(Clone, Copy)]
struct Decoded {
    base: char,
    modifier: Option<Modifier>,
    tone: Option<Tone>,
}

#[derive(Clone, Copy)]
enum Item {
    /// Plain ASCII alphanumerics pass through as they are.
    Ascii(char),
    Vietnamese(Decoded),
}

/// Base letters with their modifiers; tones are tracked separately.
type Spelling = Vec<(char, Option<Modifier>)>;

/// The canonical keystrokes that produce `text`, or `None` when the text
/// cannot be replayed: empty text, non-Vietnamese characters, combining
/// sequences, or more than one tone.
///
/// Modifiers sit next to their base letter, a run of horn vowels shares one
/// horn key, and the tone key goes last: `được` becomes `dduowcj` in Telex
/// and `d9uo7c5` in VNI.
pub(crate) fn keystrokes(text: &str, method: InputMethod) -> Option<String> {
    keystrokes_with(text, method, false)
}

/// The same text with one horn key per vowel. The shared horn key replays
/// an open `ươ` as `uơ` (a valid rhyme, as in thuở), so seeding `đượ`
/// needs the per-vowel spelling.
pub(crate) fn keystrokes_per_vowel_horn(text: &str, method: InputMethod) -> Option<String> {
    keystrokes_with(text, method, true)
}

fn keystrokes_with(text: &str, method: InputMethod, per_vowel_horn: bool) -> Option<String> {
    if text.is_empty() {
        return None;
    }
    let mut items = Vec::with_capacity(text.chars().count());
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() {
            items.push(Item::Ascii(ch));
        } else {
            items.push(Item::Vietnamese(decode(ch)?));
        }
    }

    let mut keys = String::with_capacity(text.len() + 4);
    let mut tone = None;
    let mut i = 0;
    while i < items.len() {
        match items[i] {
            Item::Ascii(ch) => {
                keys.push(ch);
                i += 1;
            }
            Item::Vietnamese(Decoded {
                base,
                modifier,
                tone: char_tone,
            }) => {
                if let Some(char_tone) = char_tone
                    && tone.replace(char_tone).is_some()
                {
                    return None;
                }
                keys.push(base);
                match modifier {
                    Some(Modifier::Horn) => {
                        if per_vowel_horn {
                            keys.push(modifier_key(Modifier::Horn, base, method));
                        }
                        let mut j = i + 1;
                        while let Some(&Item::Vietnamese(Decoded {
                            base: next_base,
                            modifier: Some(Modifier::Horn),
                            tone: next_tone,
                        })) = items.get(j)
                        {
                            if let Some(next_tone) = next_tone
                                && tone.replace(next_tone).is_some()
                            {
                                return None;
                            }
                            keys.push(next_base);
                            if per_vowel_horn {
                                keys.push(modifier_key(Modifier::Horn, next_base, method));
                            }
                            j += 1;
                        }
                        if !per_vowel_horn {
                            keys.push(modifier_key(Modifier::Horn, base, method));
                        }
                        i = j;
                    }
                    Some(other) => {
                        keys.push(modifier_key(other, base, method));
                        i += 1;
                    }
                    None => i += 1,
                }
            }
        }
    }
    if let Some(tone) = tone {
        keys.push(tone_key(tone, method));
    }
    Some(keys)
}

/// Whether `a` and `b` are the same spelling with the same tone, differing
/// only in which vowel carries it. Either orthographic convention is a
/// valid seed: the next key re-renders in the configured one.
pub(crate) fn same_spelling_with_tone_moved(a: &str, b: &str) -> bool {
    let Some((spell_a, tone_a)) = spell_and_tone(a) else {
        return false;
    };
    let Some((spell_b, tone_b)) = spell_and_tone(b) else {
        return false;
    };
    spell_a == spell_b && tone_a == tone_b
}

/// The letters with their modifiers, and the sole tone if there is one.
/// Tone position is deliberately discarded.
fn spell_and_tone(text: &str) -> Option<(Spelling, Option<Tone>)> {
    let mut spell = Vec::with_capacity(text.chars().count());
    let mut tone = None;
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() {
            spell.push((ch, None));
            continue;
        }
        let decoded = decode(ch)?;
        if let Some(char_tone) = decoded.tone
            && tone.replace(char_tone).is_some()
        {
            return None;
        }
        spell.push((decoded.base, decoded.modifier));
    }
    Some((spell, tone))
}

/// Whether `shown` is `word` without its tone, followed by `key` twice: a
/// doubled tone key the engine kept as two letters, as in `bess`.
pub(crate) fn doubled_tone_key(word: &str, key: char, shown: &str) -> bool {
    let (Some((mut spell, Some(_))), Some((shown, None))) =
        (spell_and_tone(word), spell_and_tone(shown))
    else {
        return false;
    };
    spell.extend([(key, None); 2]);
    spell == shown
}

fn modifier_key(modifier: Modifier, base: char, method: InputMethod) -> char {
    match method {
        InputMethod::Telex | InputMethod::SimpleTelex => match modifier {
            Modifier::Circumflex => base.to_ascii_lowercase(),
            Modifier::Breve | Modifier::Horn => 'w',
            Modifier::Stroke => 'd',
        },
        InputMethod::Vni => match modifier {
            Modifier::Circumflex => '6',
            Modifier::Breve => '8',
            Modifier::Horn => '7',
            Modifier::Stroke => '9',
        },
    }
}

fn tone_key(tone: Tone, method: InputMethod) -> char {
    match method {
        InputMethod::Telex | InputMethod::SimpleTelex => match tone {
            Tone::Acute => 's',
            Tone::Grave => 'f',
            Tone::Hook => 'r',
            Tone::Tilde => 'x',
            Tone::Dot => 'j',
        },
        InputMethod::Vni => match tone {
            Tone::Acute => '1',
            Tone::Grave => '2',
            Tone::Hook => '3',
            Tone::Tilde => '4',
            Tone::Dot => '5',
        },
    }
}

/// Decode one precomposed Vietnamese character, preserving its case.
fn decode(c: char) -> Option<Decoded> {
    use Modifier::{Breve, Circumflex, Horn, Stroke};
    use Tone::{Acute, Dot, Grave, Hook, Tilde as TildeTone};

    let (base, modifier, tone) = match c {
        // a
        'a' | 'A' => ('a', None, None),
        'á' | 'Á' => ('a', None, Some(Acute)),
        'à' | 'À' => ('a', None, Some(Grave)),
        'ả' | 'Ả' => ('a', None, Some(Hook)),
        'ã' | 'Ã' => ('a', None, Some(TildeTone)),
        'ạ' | 'Ạ' => ('a', None, Some(Dot)),
        'â' | 'Â' => ('a', Some(Circumflex), None),
        'ấ' | 'Ấ' => ('a', Some(Circumflex), Some(Acute)),
        'ầ' | 'Ầ' => ('a', Some(Circumflex), Some(Grave)),
        'ẩ' | 'Ẩ' => ('a', Some(Circumflex), Some(Hook)),
        'ẫ' | 'Ẫ' => ('a', Some(Circumflex), Some(TildeTone)),
        'ậ' | 'Ậ' => ('a', Some(Circumflex), Some(Dot)),
        'ă' | 'Ă' => ('a', Some(Breve), None),
        'ắ' | 'Ắ' => ('a', Some(Breve), Some(Acute)),
        'ằ' | 'Ằ' => ('a', Some(Breve), Some(Grave)),
        'ẳ' | 'Ẳ' => ('a', Some(Breve), Some(Hook)),
        'ẵ' | 'Ẵ' => ('a', Some(Breve), Some(TildeTone)),
        'ặ' | 'Ặ' => ('a', Some(Breve), Some(Dot)),
        // e
        'e' | 'E' => ('e', None, None),
        'é' | 'É' => ('e', None, Some(Acute)),
        'è' | 'È' => ('e', None, Some(Grave)),
        'ẻ' | 'Ẻ' => ('e', None, Some(Hook)),
        'ẽ' | 'Ẽ' => ('e', None, Some(TildeTone)),
        'ẹ' | 'Ẹ' => ('e', None, Some(Dot)),
        'ê' | 'Ê' => ('e', Some(Circumflex), None),
        'ế' | 'Ế' => ('e', Some(Circumflex), Some(Acute)),
        'ề' | 'Ề' => ('e', Some(Circumflex), Some(Grave)),
        'ể' | 'Ể' => ('e', Some(Circumflex), Some(Hook)),
        'ễ' | 'Ễ' => ('e', Some(Circumflex), Some(TildeTone)),
        'ệ' | 'Ệ' => ('e', Some(Circumflex), Some(Dot)),
        // i
        'i' | 'I' => ('i', None, None),
        'í' | 'Í' => ('i', None, Some(Acute)),
        'ì' | 'Ì' => ('i', None, Some(Grave)),
        'ỉ' | 'Ỉ' => ('i', None, Some(Hook)),
        'ĩ' | 'Ĩ' => ('i', None, Some(TildeTone)),
        'ị' | 'Ị' => ('i', None, Some(Dot)),
        // o
        'o' | 'O' => ('o', None, None),
        'ó' | 'Ó' => ('o', None, Some(Acute)),
        'ò' | 'Ò' => ('o', None, Some(Grave)),
        'ỏ' | 'Ỏ' => ('o', None, Some(Hook)),
        'õ' | 'Õ' => ('o', None, Some(TildeTone)),
        'ọ' | 'Ọ' => ('o', None, Some(Dot)),
        'ô' | 'Ô' => ('o', Some(Circumflex), None),
        'ố' | 'Ố' => ('o', Some(Circumflex), Some(Acute)),
        'ồ' | 'Ồ' => ('o', Some(Circumflex), Some(Grave)),
        'ổ' | 'Ổ' => ('o', Some(Circumflex), Some(Hook)),
        'ỗ' | 'Ỗ' => ('o', Some(Circumflex), Some(TildeTone)),
        'ộ' | 'Ộ' => ('o', Some(Circumflex), Some(Dot)),
        'ơ' | 'Ơ' => ('o', Some(Horn), None),
        'ớ' | 'Ớ' => ('o', Some(Horn), Some(Acute)),
        'ờ' | 'Ờ' => ('o', Some(Horn), Some(Grave)),
        'ở' | 'Ở' => ('o', Some(Horn), Some(Hook)),
        'ỡ' | 'Ỡ' => ('o', Some(Horn), Some(TildeTone)),
        'ợ' | 'Ợ' => ('o', Some(Horn), Some(Dot)),
        // u
        'u' | 'U' => ('u', None, None),
        'ú' | 'Ú' => ('u', None, Some(Acute)),
        'ù' | 'Ù' => ('u', None, Some(Grave)),
        'ủ' | 'Ủ' => ('u', None, Some(Hook)),
        'ũ' | 'Ũ' => ('u', None, Some(TildeTone)),
        'ụ' | 'Ụ' => ('u', None, Some(Dot)),
        'ư' | 'Ư' => ('u', Some(Horn), None),
        'ứ' | 'Ứ' => ('u', Some(Horn), Some(Acute)),
        'ừ' | 'Ừ' => ('u', Some(Horn), Some(Grave)),
        'ử' | 'Ử' => ('u', Some(Horn), Some(Hook)),
        'ữ' | 'Ữ' => ('u', Some(Horn), Some(TildeTone)),
        'ự' | 'Ự' => ('u', Some(Horn), Some(Dot)),
        // y
        'y' | 'Y' => ('y', None, None),
        'ý' | 'Ý' => ('y', None, Some(Acute)),
        'ỳ' | 'Ỳ' => ('y', None, Some(Grave)),
        'ỷ' | 'Ỷ' => ('y', None, Some(Hook)),
        'ỹ' | 'Ỹ' => ('y', None, Some(TildeTone)),
        'ỵ' | 'Ỵ' => ('y', None, Some(Dot)),
        // d with stroke
        'đ' | 'Đ' => ('d', Some(Stroke), None),
        _ => return None,
    };
    let base = if c.is_uppercase() {
        base.to_ascii_uppercase()
    } else {
        base
    };
    Some(Decoded {
        base,
        modifier,
        tone,
    })
}
