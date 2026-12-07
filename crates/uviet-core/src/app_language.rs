//! The per-app language switch, its pinned list, and the input method's
//! remembered languages.
//!
//! `settings.json` is written by the settings app and holds the switch and
//! the pinned apps. The input method owns `app-languages.json` in the state
//! directory, where it remembers each app's language.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::Settings;

/// The typing language for one app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AppLanguage {
    #[serde(rename = "vi")]
    Vietnamese,
    #[serde(rename = "en")]
    English,
}

impl AppLanguage {
    pub fn from_english(english: bool) -> Self {
        if english {
            Self::English
        } else {
            Self::Vietnamese
        }
    }

    pub fn is_english(self) -> bool {
        matches!(self, Self::English)
    }
}

/// An app pinned to one language in `settings.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PinnedApp {
    /// The app identifier, stable across launches.
    pub id: String,
    pub name: String,
    pub language: AppLanguage,
}

/// The language each app last used, keyed by app identifier.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RememberedLanguages(BTreeMap<String, AppLanguage>);

impl RememberedLanguages {
    fn path() -> Option<PathBuf> {
        Settings::state_dir().map(|dir| dir.join("app-languages.json"))
    }

    /// Read the store; a missing or invalid file is empty.
    pub fn read() -> Self {
        Self::path().map_or_else(Self::default, |path| Self::read_from(&path))
    }

    pub(crate) fn read_from(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default()
    }

    pub fn write(&self) -> std::io::Result<()> {
        match Self::path() {
            Some(path) => self.write_to(&path),
            None => Ok(()),
        }
    }

    pub(crate) fn write_to(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let raw = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        let temp = path.with_extension("json.tmp");
        std::fs::write(&temp, raw)?;
        std::fs::rename(&temp, path)?;
        Ok(())
    }

    pub fn get(&self, app_id: &str) -> Option<AppLanguage> {
        self.0.get(app_id).copied()
    }

    /// Remember `language` for `app_id`; returns whether it changed.
    pub fn set(&mut self, app_id: &str, language: AppLanguage) -> bool {
        self.0.insert(app_id.to_owned(), language) != Some(language)
    }
}

/// The language an app should use when the switch is on.
///
/// `None` when the switch is off. A pinned app always gets its pinned
/// language; another app gets the language it remembered, or `current` the
/// first time it is seen.
pub fn language_for_app(
    settings: &Settings,
    remembered: &RememberedLanguages,
    app_id: &str,
    current: AppLanguage,
) -> Option<AppLanguage> {
    if !settings.language_per_app {
        return None;
    }
    if let Some(pinned) = settings.pinned_apps.iter().find(|app| app.id == app_id) {
        return Some(pinned.language);
    }
    Some(remembered.get(app_id).unwrap_or(current))
}
