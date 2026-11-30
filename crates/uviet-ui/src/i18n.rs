//! Strings go through rune-i18n so a Vietnamese translation can follow
//! without touching code.

use std::fmt::Display;

use rune_i18n::{I18n, Key};

include!(concat!(env!("OUT_DIR"), "/i18n.rs"));

static I18N: I18n = I18n::new(&CATALOG);

pub(super) const ERROR_DETAILS: Key = Key::named(KEYS, "error.details");
pub(super) const ERROR_INSTALL: Key = Key::named(KEYS, "error.install");
pub(super) const ERROR_SAVE: Key = Key::named(KEYS, "error.save");
pub(super) const ERROR_UNINSTALL: Key = Key::named(KEYS, "error.uninstall");
pub(super) const TOAST_INSTALLED: Key = Key::named(KEYS, "toast.installed");
pub(super) const TOAST_INSTALLED_HINT: Key = Key::named(KEYS, "toast.installedHint");
pub(super) const TITLE: Key = Key::named(KEYS, "app.title");
pub(super) const IM_INSTALLED: Key = Key::named(KEYS, "im.installed");
pub(super) const IM_INVALID: Key = Key::named(KEYS, "im.invalid");
pub(super) const IM_INSTALL: Key = Key::named(KEYS, "im.install");
pub(super) const IM_NOT_INSTALLED: Key = Key::named(KEYS, "im.notInstalled");
pub(super) const IM_OPEN_SETTINGS: Key = Key::named(KEYS, "im.openSettings");
pub(super) const IM_RESET: Key = Key::named(KEYS, "im.reset");
pub(super) const IM_SECTION: Key = Key::named(KEYS, "im.section");
pub(super) const IM_UNBUNDLED: Key = Key::named(KEYS, "im.unbundled");
pub(super) const IM_UNINSTALL: Key = Key::named(KEYS, "im.uninstall");
pub(super) const IM_UPDATE: Key = Key::named(KEYS, "im.update");
pub(super) const IM_UPDATE_BUTTON: Key = Key::named(KEYS, "im.updateButton");
pub(super) const OPTION_ENGLISH: Key = Key::named(KEYS, "option.english");
pub(super) const OPTION_METHOD: Key = Key::named(KEYS, "option.method");
pub(super) const OPTION_ORTHOGRAPHY: Key = Key::named(KEYS, "option.orthography");
pub(super) const OPTION_QUICK_START: Key = Key::named(KEYS, "option.quickStart");
pub(super) const OPTION_QUICK_TELEX: Key = Key::named(KEYS, "option.quickTelex");
pub(super) const OPTION_RELAXED_CODA: Key = Key::named(KEYS, "option.relaxedCoda");
pub(super) const OPTION_SHORTCUT: Key = Key::named(KEYS, "option.shortcut");
pub(super) const TYPING_SECTION: Key = Key::named(KEYS, "typing.section");

pub(super) fn tr(key: Key) -> &'static str {
    I18N.text(key)
}

pub(super) fn format(key: Key, args: &[(&str, &dyn Display)]) -> String {
    I18N.format(key, args)
}
