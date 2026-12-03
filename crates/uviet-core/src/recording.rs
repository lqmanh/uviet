//! Host-neutral debug recordings: one JSON line per key or session
//! boundary, flushed as it is written so a crash keeps the records up to
//! the last event.
//!
//! The recording state and the file writer live here. Platforms translate
//! their client APIs into [`ClientState`] / [`TextRange`] and call the hooks;
//! this module never touches a platform API. Every function must run on the
//! same (main) thread, so the state is thread-local.
//!
//! The format is version 1; text offsets are UTF-16 code units, as the
//! client reports them.

use std::cell::{Cell, RefCell};
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

use serde::{Serialize, Serializer};

use crate::{Key, Settings};

thread_local! {
    /// The active recording; every hook runs on the platform's one thread.
    static RECORDING: RefCell<Option<Recording>> = const { RefCell::new(None) };
    /// The platform's hook for a recording stopped by a write error, so it
    /// can update its own UI.
    static ERROR_HANDLER: Cell<Option<fn()>> = const { Cell::new(None) };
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
    StartUnverified,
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
        /// The selection the client reported after an insert at its own
        /// caret: outer `None` omits the field, inner `None` is `null`.
        #[serde(skip_serializing_if = "Option::is_none")]
        readback: Option<Option<TextRange>>,
    },
    Compose {
        text: String,
    },
}

/// One JSON line. `kind` is the serializer tag.
#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Record<'a> {
    Header {
        format: u32,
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

struct Recording {
    file: File,
    started: Instant,
    pending: Option<KeyRecord>,
}

/// The directory recordings are written to, under the state directory.
pub fn directory() -> Option<PathBuf> {
    Settings::state_dir().map(|dir| dir.join("recordings"))
}

/// Set the platform's hook for a recording stopped by a write error.
pub fn set_error_handler(handler: fn()) {
    ERROR_HANDLER.with(|cell| cell.set(Some(handler)));
}

/// Start a recording in the state directory. `file_stem` names the file;
/// the platform supplies it from its own local clock. A failure leaves
/// recording off and is reported on stderr.
pub fn start(
    file_stem: &str,
    uviet_version: &str,
    os_name: &str,
    os_version: &str,
    settings: &Settings,
) {
    RECORDING.with(|cell| {
        let mut slot = cell.borrow_mut();
        if slot.is_some() {
            return;
        }
        let Some(dir) = directory() else {
            eprintln!("UViet: cannot start recording: no home directory");
            return;
        };
        match Recording::create(
            &dir,
            file_stem,
            uviet_version,
            os_name,
            os_version,
            settings,
        ) {
            Ok(recording) => *slot = Some(recording),
            Err(error) => eprintln!("UViet: cannot start recording: {error}"),
        }
    });
}

pub fn stop() {
    RECORDING.with(|cell| {
        cell.borrow_mut().take();
    });
}

pub fn is_recording() -> bool {
    RECORDING.with(|cell| cell.borrow().is_some())
}

/// Open the key record. It performs no client reads of its own.
pub fn begin_key(key: Key) {
    with_recording(|recording| {
        recording.pending = Some(KeyRecord {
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
        Ok(())
    });
}

/// Note the selection the controller read before handling the key.
pub fn note_before_selection(selection: TextRange) {
    with_pending(|record| {
        record.before.get_or_insert_with(Before::default).selection = Some(selection);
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
            readback: None,
        });
    });
}

/// Attach the selection the client reported after an insert at its own
/// caret. `None` is written as `null`.
pub fn edit_readback(selection: Option<TextRange>) {
    with_pending(|record| {
        if let Some(EditRecord::Insert { readback, .. }) = record.edits.last_mut() {
            *readback = Some(selection);
        }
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
    with_recording(|recording| {
        let Some(mut record) = recording.pending.take() else {
            return Ok(());
        };
        record.t = recording.elapsed_ms();
        record.app = app;
        record.engine = Engine { raw, shown };
        record.consumed = consumed;
        record.after = if consumed {
            after.filter(|state| !state.is_empty())
        } else {
            None
        };
        recording.write_record(&Record::Key(record))
    });
}

/// Record a settings change while recording.
pub fn settings(settings: &Settings) {
    with_recording(|recording| {
        let t = recording.elapsed_ms();
        recording.write_record(&Record::Settings { t, settings })
    });
}

/// Record a session boundary, with the text the session committed.
pub fn boundary(event: BoundaryEvent, committed: Option<&str>) {
    with_recording(|recording| {
        recording.pending = None;
        let t = recording.elapsed_ms();
        recording.write_record(&Record::Boundary {
            t,
            event,
            committed: committed.map(str::to_owned),
        })
    });
}

/// Record a panic caught by the host, dropping any half-built key record.
pub fn record_panic(message: Option<String>) {
    with_recording(|recording| {
        recording.pending = None;
        let t = recording.elapsed_ms();
        recording.write_record(&Record::Panic { t, message })
    });
}

fn with_pending(body: impl FnOnce(&mut KeyRecord)) {
    with_recording(|recording| {
        if let Some(record) = &mut recording.pending {
            body(record);
        }
        Ok(())
    });
}

fn with_recording(body: impl FnOnce(&mut Recording) -> io::Result<()>) {
    let failed = RECORDING.with(|cell| {
        let mut slot = cell.borrow_mut();
        let Some(recording) = slot.as_mut() else {
            return false;
        };
        match body(recording) {
            Ok(()) => false,
            Err(error) => {
                eprintln!("UViet: recording stopped: {error}");
                *slot = None;
                true
            }
        }
    });
    if failed {
        ERROR_HANDLER.with(|cell| {
            if let Some(handler) = cell.get() {
                handler();
            }
        });
    }
}

impl Recording {
    fn create(
        dir: &Path,
        file_stem: &str,
        uviet_version: &str,
        os_name: &str,
        os_version: &str,
        settings: &Settings,
    ) -> io::Result<Self> {
        let file = create_file(dir, file_stem)?;
        let mut recording = Self {
            file,
            started: Instant::now(),
            pending: None,
        };
        recording.write_record(&Record::Header {
            format: 1,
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
        })?;
        Ok(recording)
    }

    fn elapsed_ms(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }

    fn write_record<T: Serialize>(&mut self, record: &T) -> io::Result<()> {
        serde_json::to_writer(&mut self.file, record).map_err(io::Error::other)?;
        self.file.write_all(b"\n")?;
        self.file.flush()
    }
}

fn create_file(dir: &Path, stem: &str) -> io::Result<File> {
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
            Ok(file) => return Ok(file),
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
