//! The settings document shared by the UViet app and the input method.
//! The schema lives here so both sides validate it the same way. Missing
//! fields take defaults and unknown fields are ignored.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Deserializer, Serialize};

use crate::app_language::PinnedApp;
use crate::session::Config;
use uvie::InputMethod;

/// The keyboard chord that flips Vietnamese and English.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ToggleShortcut {
    #[default]
    #[serde(rename = "control+shift")]
    ControlShift,
    #[serde(rename = "option+shift")]
    OptionShift,
    #[serde(rename = "command+shift")]
    CommandShift,
    #[serde(rename = "control+option")]
    ControlOption,
}

/// The typing method, as the document spells it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Method {
    #[default]
    #[serde(rename = "telex")]
    Telex,
    #[serde(rename = "vni")]
    Vni,
    #[serde(rename = "simple-telex")]
    SimpleTelex,
}

impl Method {
    fn engine(self) -> InputMethod {
        match self {
            Self::Telex => InputMethod::Telex,
            Self::Vni => InputMethod::Vni,
            Self::SimpleTelex => InputMethod::SimpleTelex,
        }
    }
}

/// The app's appearance. The input method ignores it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Theme {
    #[default]
    #[serde(rename = "system")]
    System,
    #[serde(rename = "light")]
    Light,
    #[serde(rename = "dark")]
    Dark,
}

pub const RECENT_KEYS_MIN: u32 = 100;
pub const RECENT_KEYS_MAX: u32 = 1_000;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Developer {
    pub enabled: bool,
    /// Number of keys to keep in memory; `None` turns the buffer off.
    #[serde(deserialize_with = "deserialize_recent_keys")]
    pub recent_keys: Option<u32>,
}

fn deserialize_recent_keys<'de, D>(deserializer: D) -> Result<Option<u32>, D::Error>
where
    D: Deserializer<'de>,
{
    let keys = Option::<i64>::deserialize(deserializer)?;
    Ok(keys.map(|keys| keys.clamp(i64::from(RECENT_KEYS_MIN), i64::from(RECENT_KEYS_MAX)) as u32))
}

/// The settings document. `Default` is the daily-driver config.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub input_method: Method,
    pub modern_orthography: bool,
    pub english_override: bool,
    pub quick_start: bool,
    pub quick_telex: bool,
    pub relaxed_coda: bool,
    pub toggle_shortcut: ToggleShortcut,
    pub theme: Theme,
    pub language: String,
    pub language_per_app: bool,
    pub pinned_apps: Vec<PinnedApp>,
    pub developer: Developer,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            input_method: Method::Telex,
            modern_orthography: true,
            english_override: true,
            quick_start: false,
            quick_telex: false,
            relaxed_coda: false,
            toggle_shortcut: ToggleShortcut::default(),
            theme: Theme::System,
            language: "vi".to_owned(),
            language_per_app: true,
            pinned_apps: Vec::new(),
            developer: Developer::default(),
        }
    }
}

#[derive(Debug)]
pub enum SettingsError {
    Io(std::io::Error),
    Invalid(serde_json::Error),
}

impl std::fmt::Display for SettingsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(f, "reading the settings file: {error}"),
            Self::Invalid(error) => write!(f, "parsing the settings file: {error}"),
        }
    }
}

impl Settings {
    /// The settings file under `~/.config`, or under
    /// `$XDG_CONFIG_HOME` when set.
    pub fn path() -> Option<PathBuf> {
        Self::path_with(
            std::env::var_os("XDG_CONFIG_HOME"),
            std::env::var_os("HOME"),
        )
    }

    pub fn path_with(
        config_home: Option<std::ffi::OsString>,
        home: Option<std::ffi::OsString>,
    ) -> Option<PathBuf> {
        let base = match config_home.filter(|dir| !dir.is_empty()) {
            Some(dir) => PathBuf::from(dir),
            None => PathBuf::from(home?).join(".config"),
        };
        Some(base.join("uviet").join("settings.json"))
    }

    /// The state directory under `~/.local/state`, or under
    /// `$XDG_STATE_HOME` when set.
    pub fn state_dir() -> Option<PathBuf> {
        Self::state_dir_with(std::env::var_os("XDG_STATE_HOME"), std::env::var_os("HOME"))
    }

    pub fn state_dir_with(
        state_home: Option<std::ffi::OsString>,
        home: Option<std::ffi::OsString>,
    ) -> Option<PathBuf> {
        let base = match state_home.filter(|dir| !dir.is_empty()) {
            Some(dir) => PathBuf::from(dir),
            None => PathBuf::from(home?).join(".local").join("state"),
        };
        Some(base.join("uviet"))
    }

    /// Read the settings file: a missing file is the defaults, so a fresh
    /// machine behaves like the shipped config. An unreadable or invalid
    /// file is an error the caller resolves by keeping its last valid
    /// settings.
    pub fn read() -> Result<Self, SettingsError> {
        let Some(path) = Self::path() else {
            return Ok(Self::default());
        };
        match std::fs::read_to_string(&path) {
            Ok(raw) => Self::parse(&raw).map_err(SettingsError::Invalid),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(SettingsError::Io(error)),
        }
    }

    /// Parse a document: defaults fill missing fields, unknown fields are
    /// ignored.
    pub fn parse(raw: &str) -> serde_json::Result<Self> {
        serde_json::from_str(raw)
    }

    /// Write the document to `path` atomically, so a reader never sees a
    /// half-written file; creates the directory when missing.
    pub fn write_to(&self, path: &Path) -> Result<(), SettingsError> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(SettingsError::Io)?;
        }
        let raw = serde_json::to_string_pretty(self).map_err(SettingsError::Invalid)?;
        let temp = path.with_extension("json.tmp");
        std::fs::write(&temp, raw).map_err(SettingsError::Io)?;
        std::fs::rename(&temp, path).map_err(SettingsError::Io)?;
        Ok(())
    }

    /// Write to [`Settings::path`].
    pub fn write(&self) -> Result<(), SettingsError> {
        match Self::path() {
            Some(path) => self.write_to(&path),
            None => Ok(()),
        }
    }

    /// The engine configuration this document describes.
    pub fn to_config(&self) -> Config {
        Config {
            method: self.input_method.engine(),
            quick_start: self.quick_start,
            quick_telex: self.quick_telex,
            modern_orthography: self.modern_orthography,
            relaxed_coda: self.relaxed_coda,
            english_override: self.english_override,
        }
    }
}
