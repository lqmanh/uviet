//! UViet core: host-neutral composition sessions, the shared
//! domain/configuration types, and the settings schema.

#![forbid(unsafe_code)]

mod app_language;
mod key;
mod outcome;
pub mod recording;
mod seed;
mod session;
mod settings;

#[cfg(test)]
mod tests;

pub use crate::app_language::{AppLanguage, PinnedApp, RememberedLanguages, language_for_app};
pub use crate::key::{Key, KeyEvent};
pub use crate::outcome::{Disposition, Edit, Outcome};
pub use crate::session::{Config, Session};
pub use crate::settings::{
    Method, RECENT_KEYS_MAX, RECENT_KEYS_MIN, Settings, SettingsError, Theme, ToggleShortcut,
};
pub use uvie::InputMethod;
