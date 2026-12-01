//! Strings go through rune-i18n so a Vietnamese translation can follow
//! without touching code.

use std::fmt::Display;

use rune_i18n::{I18n, Key};

include!(concat!(env!("OUT_DIR"), "/i18n.rs"));

static I18N: I18n = I18n::new(&CATALOG);

pub(super) const TITLE: Key = Key::named(KEYS, "app.title");
pub(super) const TAGLINE: Key = Key::named(KEYS, "app.tagline");

pub(super) const TYPING_SECTION: Key = Key::named(KEYS, "typing.section");
pub(super) const TYPING_METHOD: Key = Key::named(KEYS, "typing.method");
pub(super) const TYPING_ORTHOGRAPHY: Key = Key::named(KEYS, "typing.orthography");
pub(super) const TYPING_ORTHOGRAPHY_HINT: Key = Key::named(KEYS, "typing.orthographyHint");
pub(super) const TYPING_ENGLISH_OVERRIDE: Key = Key::named(KEYS, "typing.englishOverride");
pub(super) const TYPING_ENGLISH_OVERRIDE_HINT: Key = Key::named(KEYS, "typing.englishOverrideHint");
pub(super) const TYPING_QUICK_START: Key = Key::named(KEYS, "typing.quickStart");
pub(super) const TYPING_QUICK_START_HINT: Key = Key::named(KEYS, "typing.quickStartHint");
pub(super) const TYPING_QUICK_TELEX: Key = Key::named(KEYS, "typing.quickTelex");
pub(super) const TYPING_QUICK_TELEX_HINT: Key = Key::named(KEYS, "typing.quickTelexHint");
pub(super) const TYPING_RELAXED_CODA: Key = Key::named(KEYS, "typing.relaxedCoda");
pub(super) const TYPING_RELAXED_CODA_HINT: Key = Key::named(KEYS, "typing.relaxedCodaHint");
pub(super) const TYPING_SHORTCUT: Key = Key::named(KEYS, "typing.shortcut");
pub(super) const TYPING_SHORTCUT_HINT: Key = Key::named(KEYS, "typing.shortcutHint");

pub(super) const IM_SECTION: Key = Key::named(KEYS, "im.section");
pub(super) const IM_INSTALL: Key = Key::named(KEYS, "im.install");
pub(super) const IM_UNINSTALL: Key = Key::named(KEYS, "im.uninstall");
pub(super) const IM_INSTALLED: Key = Key::named(KEYS, "im.installed");
pub(super) const IM_UPDATE: Key = Key::named(KEYS, "im.update");
pub(super) const IM_UPDATE_BUTTON: Key = Key::named(KEYS, "im.updateButton");
pub(super) const IM_NOT_INSTALLED: Key = Key::named(KEYS, "im.notInstalled");
pub(super) const IM_UNBUNDLED: Key = Key::named(KEYS, "im.unbundled");
pub(super) const IM_INVALID: Key = Key::named(KEYS, "im.invalid");
pub(super) const IM_RESET: Key = Key::named(KEYS, "im.reset");
pub(super) const IM_OPEN_SETTINGS: Key = Key::named(KEYS, "im.openSettings");

pub(super) const INTERFACE_SECTION: Key = Key::named(KEYS, "interface.section");
pub(super) const INTERFACE_THEME: Key = Key::named(KEYS, "interface.theme");
pub(super) const INTERFACE_LANGUAGE: Key = Key::named(KEYS, "interface.language");

pub(super) const THEME_SYSTEM: Key = Key::named(KEYS, "theme.system");
pub(super) const THEME_LIGHT: Key = Key::named(KEYS, "theme.light");
pub(super) const THEME_DARK: Key = Key::named(KEYS, "theme.dark");

pub(super) const ERROR_DETAILS: Key = Key::named(KEYS, "error.details");
pub(super) const ERROR_INSTALL: Key = Key::named(KEYS, "error.install");
pub(super) const ERROR_SAVE: Key = Key::named(KEYS, "error.save");
pub(super) const ERROR_UNINSTALL: Key = Key::named(KEYS, "error.uninstall");

pub(super) const TOAST_INSTALLED: Key = Key::named(KEYS, "toast.installed");
pub(super) const TOAST_INSTALLED_HINT: Key = Key::named(KEYS, "toast.installedHint");

pub(super) fn tr(key: Key) -> &'static str {
    I18N.text(key)
}

pub(super) fn format(key: Key, args: &[(&str, &dyn Display)]) -> String {
    I18N.format(key, args)
}

/// The catalog's locales, in picker order.
pub(super) fn locales() -> &'static [rune_i18n::LocaleInfo] {
    I18N.locales()
}

/// The catalog locale for an id, when the catalog has it.
pub(super) fn locale(id: &str) -> Option<&'static rune_i18n::LocaleInfo> {
    I18N.locales().iter().find(|locale| locale.id() == id)
}

/// The catalog locale behind a picker label, when the catalog has it.
pub(super) fn locale_for_label(label: &str) -> Option<&'static rune_i18n::LocaleInfo> {
    I18N.locales().iter().find(|locale| locale.label() == label)
}

/// Switch the app's messages to `id`; an id the catalog doesn't have is ignored.
pub(super) fn set_language(id: &str) {
    if let Some(index) = I18N.find_locale(id) {
        I18N.set_locale(index);
    }
}
