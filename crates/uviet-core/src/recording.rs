//! Host-neutral recent-key buffer for debug recordings: one JSON line per
//! key or session boundary, kept in memory until the menu saves it.
//!
//! Platforms translate their client APIs into [`ClientState`] /
//! [`TextRange`] and call the hooks; this module never touches a platform
//! API. Every function must run on the same (main) thread, so the state is
//! thread-local.
//!
//! The format is version 1; text offsets are UTF-16 code units, as the
//! client reports them.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

use serde::{Serialize, Serializer};

use crate::{Key, Settings};

thread_local! {
    /// The active recent-key buffer; every hook runs on the platform's one
    /// thread.
    static RECENT_KEYS: RefCell<Option<RecentKeys>> = const { RefCell::new(None) };
}

/// A text range in UTF-16 code units, as the client reports it, serialized
/// as `[start, length]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextRange {
    pub start: usize,
    pub length: usize,
}

impl Serialize for TextRange {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        (self.start, self.length).serialize(serializer)
    }
}

/// The client's state around a key, as the platform read it.
#[derive(Default, Serialize)]
pub struct ClientState {
    /// The selection in UTF-16 code units.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selection: Option<TextRange>,
    /// The composition range in UTF-16 code units.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub composition: Option<TextRange>,
    /// Up to 32 UTF-16 code units of text before the caret.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text_before: Option<String>,
}

impl ClientState {
    fn is_empty(&self) -> bool {
        self.selection.is_none() && self.composition.is_none() && self.text_before.is_none()
    }
}

/// How the host rendered a key.
#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Render {
    Direct,
    Composition,
}

/// Why direct rendering was attempted and gave up for this key.
#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FallbackReason {
    CaretUnavailable,
    CaretUntrusted,
    PrefixUnreadable,
}

/// A session boundary, recorded without a key record.
#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BoundaryEvent {
    Activate,
    Deactivate,
    Commit,
    Click,
    LanguageToggle,
    EnglishPassthrough,
    Shortcut,
}

/// One edit the host sent to the client.
#[derive(Serialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum EditRecord {
    Insert {
        text: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        replace: Option<TextRange>,
    },
    Compose {
        text: String,
    },
}

/// One JSON line, discriminated by `kind`.
#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Record<'a> {
    Header {
        format: u32,
        started: &'a str,
        uviet: &'a str,
        uvie: EngineInfo,
        os: OsInfo<'a>,
        settings: &'a Settings,
    },
    Key(KeyRecord),
    Settings {
        t: u64,
        settings: &'a Settings,
    },
    Boundary {
        t: u64,
        event: BoundaryEvent,
        #[serde(skip_serializing_if = "Option::is_none")]
        committed: Option<String>,
    },
    Panic {
        t: u64,
        #[serde(skip_serializing_if = "Option::is_none")]
        message: Option<String>,
    },
}

/// The key line, filled in as the key is handled.
#[derive(Serialize)]
struct KeyRecord {
    t: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    app: Option<String>,
    key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    before: Option<Before>,
    render: Render,
    #[serde(skip_serializing_if = "Option::is_none")]
    fallback: Option<FallbackReason>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    edits: Vec<EditRecord>,
    #[serde(skip_serializing_if = "Option::is_none")]
    after: Option<ClientState>,
    engine: Engine,
    consumed: bool,
}

#[derive(Default, Serialize)]
struct Before {
    #[serde(skip_serializing_if = "Option::is_none")]
    selection: Option<TextRange>,
    #[serde(skip_serializing_if = "Option::is_none")]
    prefix: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    text_before: Option<String>,
}

#[derive(Serialize)]
struct Engine {
    raw: String,
    shown: String,
}

#[derive(Serialize)]
struct EngineInfo {
    version: &'static str,
    source: &'static str,
}

#[derive(Serialize)]
struct OsInfo<'a> {
    name: &'a str,
    version: &'a str,
}

struct BufferedLine {
    key: bool,
    text: String,
}

struct RecentKeys {
    limit: usize,
    lines: VecDeque<BufferedLine>,
    keys: usize,
    started: Instant,
    started_wall: String,
    pending: Option<KeyRecord>,
}

/// The directory recordings are written to, under the state directory.
pub fn directory() -> Option<PathBuf> {
    Settings::state_dir().map(|dir| dir.join("recordings"))
}

/// Apply the developer settings to the buffer, emptying it when buffering
/// turns off. `started` is called only when a new buffer starts.
pub fn configure(settings: &Settings, started: impl FnOnce() -> String) {
    let limit = settings
        .developer
        .recent_keys
        .filter(|_| settings.developer.enabled)
        .map(|keys| keys as usize);
    RECENT_KEYS.with(|cell| {
        let mut slot = cell.borrow_mut();
        match limit {
            Some(limit) => match slot.as_mut() {
                Some(buffer) => buffer.set_limit(limit),
                None => *slot = Some(RecentKeys::new(limit, started())),
            },
            None => *slot = None,
        }
    });
}

pub fn is_buffering() -> bool {
    RECENT_KEYS.with(|cell| cell.borrow().is_some())
}

pub fn has_records() -> bool {
    RECENT_KEYS.with(|cell| {
        cell.borrow()
            .as_ref()
            .is_some_and(|buffer| !buffer.lines.is_empty())
    })
}

/// Save the buffered keys to a new file, then restart at `next_started`.
pub fn save(
    file_stem: &str,
    uviet_version: &str,
    os_name: &str,
    os_version: &str,
    settings: &Settings,
    next_started: impl FnOnce() -> String,
) -> io::Result<PathBuf> {
    let Some(dir) = directory() else {
        return Err(io::Error::other("no home directory"));
    };
    RECENT_KEYS.with(|cell| {
        let mut slot = cell.borrow_mut();
        let Some(buffer) = slot.as_mut() else {
            return Err(io::Error::other("recent keys are off"));
        };
        let (file, path) = create_file(&dir, file_stem)?;
        let mut file = BufWriter::new(file);
        write_record(
            &mut file,
            &Record::Header {
                format: 1,
                started: &buffer.started_wall,
                uviet: uviet_version,
                uvie: EngineInfo {
                    version: env!("UVIE_VERSION"),
                    source: env!("UVIE_SOURCE"),
                },
                os: OsInfo {
                    name: os_name,
                    version: os_version,
                },
                settings,
            },
        )?;
        for line in &buffer.lines {
            file.write_all(line.text.as_bytes())?;
            file.write_all(b"\n")?;
        }
        file.flush()?;
        buffer.lines.clear();
        buffer.keys = 0;
        buffer.pending = None;
        buffer.started = Instant::now();
        buffer.started_wall = next_started();
        Ok(path)
    })
}

/// Open the key record. It performs no client reads of its own.
pub fn begin_key(key: Key) {
    with_buffer(|buffer| {
        buffer.pending = Some(KeyRecord {
            t: 0,
            app: None,
            key: key_name(key),
            before: None,
            render: Render::Direct,
            fallback: None,
            edits: Vec::new(),
            after: None,
            engine: Engine {
                raw: String::new(),
                shown: String::new(),
            },
            consumed: false,
        });
    });
}

/// Note the selection the controller read before handling the key.
pub fn note_before_selection(selection: TextRange) {
    with_pending(|record| {
        record.before.get_or_insert_with(Before::default).selection = Some(selection);
    });
}

/// Note the text before the caret when the key arrived.
pub fn note_before_text(text: &str) {
    with_pending(|record| {
        record
            .before
            .get_or_insert_with(Before::default)
            .text_before = Some(text.to_owned());
    });
}

/// Note the prefix the controller read while seeding.
pub fn note_prefix(prefix: &str) {
    with_pending(|record| {
        record.before.get_or_insert_with(Before::default).prefix = Some(prefix.to_owned());
    });
}

pub fn mark_composition() {
    mark(Render::Composition, None);
}

/// A direct attempt fell back to composition for this key.
pub fn mark_fallback(reason: FallbackReason) {
    mark(Render::Composition, Some(reason));
}

fn mark(render: Render, fallback: Option<FallbackReason>) {
    with_pending(|record| {
        record.render = render;
        record.fallback = fallback;
    });
}

/// Record an insert into the document. `replace` is `None` when the text
/// goes to the client's own caret or selection.
pub fn edit_insert(text: &str, replace: Option<TextRange>) {
    with_pending(|record| {
        record.edits.push(EditRecord::Insert {
            text: text.to_owned(),
            replace,
        });
    });
}

/// Record a composition update; an empty string clears it.
pub fn edit_compose(text: &str) {
    with_pending(|record| {
        record.edits.push(EditRecord::Compose {
            text: text.to_owned(),
        });
    });
}

/// Close the key record. `after` is only serialized when the key was
/// consumed, because the client applies unconsumed keys afterwards.
pub fn end_key(
    app: Option<String>,
    consumed: bool,
    raw: String,
    shown: String,
    after: Option<ClientState>,
) {
    with_buffer(|buffer| {
        let Some(mut record) = buffer.pending.take() else {
            return;
        };
        record.t = buffer.elapsed_ms();
        record.app = app;
        record.engine = Engine { raw, shown };
        record.consumed = consumed;
        record.after = if consumed {
            after.filter(|state| !state.is_empty())
        } else {
            None
        };
        buffer.push(&Record::Key(record));
    });
}

/// Record a settings change while buffering.
pub fn settings(settings: &Settings) {
    with_buffer(|buffer| {
        let t = buffer.elapsed_ms();
        buffer.push(&Record::Settings { t, settings });
    });
}

/// Record a session boundary, with the text the session committed.
pub fn boundary(event: BoundaryEvent, committed: Option<&str>) {
    with_buffer(|buffer| {
        buffer.pending = None;
        let t = buffer.elapsed_ms();
        buffer.push(&Record::Boundary {
            t,
            event,
            committed: committed.map(str::to_owned),
        });
    });
}

/// Record a panic caught by the host, dropping any half-built key record.
pub fn record_panic(message: Option<String>) {
    with_buffer(|buffer| {
        buffer.pending = None;
        let t = buffer.elapsed_ms();
        buffer.push(&Record::Panic { t, message });
    });
}

fn with_pending(body: impl FnOnce(&mut KeyRecord)) {
    with_buffer(|buffer| {
        if let Some(record) = &mut buffer.pending {
            body(record);
        }
    });
}

fn with_buffer(body: impl FnOnce(&mut RecentKeys)) {
    RECENT_KEYS.with(|cell| {
        if let Some(buffer) = cell.borrow_mut().as_mut() {
            body(buffer);
        }
    });
}

impl RecentKeys {
    fn new(limit: usize, started_wall: String) -> Self {
        Self {
            limit,
            lines: VecDeque::with_capacity(limit),
            keys: 0,
            started: Instant::now(),
            started_wall,
            pending: None,
        }
    }

    fn set_limit(&mut self, limit: usize) {
        self.limit = limit;
        self.trim();
    }

    fn elapsed_ms(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }

    fn push(&mut self, record: &Record<'_>) {
        let key = matches!(record, Record::Key(_));
        let Ok(text) = serde_json::to_string(record) else {
            return;
        };
        if key {
            self.keys += 1;
        }
        self.lines.push_back(BufferedLine { key, text });
        self.trim();
    }

    fn trim(&mut self) {
        while self.keys > self.limit || self.lines.len() > self.limit * 2 {
            if self.lines.pop_front().is_some_and(|line| line.key) {
                self.keys -= 1;
            }
        }
    }
}

fn write_record<T: Serialize>(file: &mut impl Write, record: &T) -> io::Result<()> {
    serde_json::to_writer(&mut *file, record).map_err(io::Error::other)?;
    file.write_all(b"\n")
}

fn create_file(dir: &Path, stem: &str) -> io::Result<(File, PathBuf)> {
    std::fs::create_dir_all(dir)?;
    for attempt in 0..100 {
        let name = match attempt {
            0 => format!("{stem}.jsonl"),
            _ => format!("{stem}-{attempt}.jsonl"),
        };
        let path = dir.join(name);
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        match options.open(&path) {
            Ok(file) => return Ok((file, path)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "no free recording name",
    ))
}

fn key_name(key: Key) -> String {
    match key {
        Key::Char(ch) => match ch {
            '\t' => "tab".to_owned(),
            '\u{F700}' => "up".to_owned(),
            '\u{F701}' => "down".to_owned(),
            '\u{F702}' => "left".to_owned(),
            '\u{F703}' => "right".to_owned(),
            '\u{F728}' => "forward_delete".to_owned(),
            '\u{F729}' => "home".to_owned(),
            '\u{F72B}' => "end".to_owned(),
            '\u{F72C}' => "page_up".to_owned(),
            '\u{F72D}' => "page_down".to_owned(),
            '\u{F700}'..='\u{F8FF}' => format!("U+{:04X}", ch as u32),
            _ => ch.to_string(),
        },
        Key::Backspace => "backspace".to_owned(),
        Key::Escape => "escape".to_owned(),
        Key::Return => "return".to_owned(),
        Key::Other => "other".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::{BoundaryEvent, Engine, KeyRecord, RecentKeys, Record, Render};

    fn contains(buffer: &RecentKeys, needle: &str) -> bool {
        buffer.lines.iter().any(|line| line.text.contains(needle))
    }

    fn key(t: u64) -> Record<'static> {
        Record::Key(KeyRecord {
            t,
            app: None,
            key: format!("k{t}"),
            before: None,
            render: Render::Direct,
            fallback: None,
            edits: Vec::new(),
            after: None,
            engine: Engine {
                raw: String::new(),
                shown: String::new(),
            },
            consumed: false,
        })
    }

    fn event(t: u64) -> Record<'static> {
        Record::Boundary {
            t,
            event: BoundaryEvent::Activate,
            committed: None,
        }
    }

    #[test]
    fn the_buffer_counts_keys_and_caps_all_records() {
        let mut buffer = RecentKeys::new(4, "start".to_owned());
        for record in [
            event(0),
            key(0),
            event(1),
            key(1),
            event(2),
            key(2),
            key(3),
            key(4),
        ] {
            buffer.push(&record);
        }
        assert_eq!(buffer.keys, 4);
        assert_eq!(buffer.lines.len(), 6);
        assert!(!contains(&buffer, "\"t\":0"));
        assert!(contains(&buffer, "\"kind\":\"boundary\",\"t\":1"));
        assert!(contains(&buffer, "\"kind\":\"key\",\"t\":1"));
        assert!(contains(&buffer, "\"kind\":\"key\",\"t\":4"));

        for t in 5..9 {
            buffer.push(&event(t));
        }
        assert_eq!(buffer.keys, 3);
        assert_eq!(buffer.lines.len(), 8);
        assert!(!contains(&buffer, "\"kind\":\"key\",\"t\":1"));
        assert!(contains(&buffer, "\"kind\":\"key\",\"t\":4"));
    }
}
