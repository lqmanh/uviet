//! Shared messages for the UViet app and input method.
//!
//! Catalogs are generated at build time from the JSON files under `i18n/`;
//! callers choose the locale from their own settings.

use std::fmt::Display;

use rune_i18n::{I18n, Key};

include!(concat!(env!("OUT_DIR"), "/i18n.rs"));

static I18N: I18n = I18n::new(&CATALOG);

pub const TITLE: Key = Key::named(KEYS, "app.title");
pub const TAGLINE: Key = Key::named(KEYS, "app.tagline");

pub const GENERAL_SECTION: Key = Key::named(KEYS, "general.section");
pub const GENERAL_TYPING_METHOD: Key = Key::named(KEYS, "general.typingMethod");
pub const GENERAL_ORTHOGRAPHY: Key = Key::named(KEYS, "general.orthography");
pub const GENERAL_ORTHOGRAPHY_HINT: Key = Key::named(KEYS, "general.orthographyHint");
pub const GENERAL_ENGLISH_OVERRIDE: Key = Key::named(KEYS, "general.englishOverride");
pub const GENERAL_ENGLISH_OVERRIDE_HINT: Key = Key::named(KEYS, "general.englishOverrideHint");
pub const GENERAL_QUICK_START: Key = Key::named(KEYS, "general.quickStart");
pub const GENERAL_QUICK_START_HINT: Key = Key::named(KEYS, "general.quickStartHint");
pub const GENERAL_QUICK_TELEX: Key = Key::named(KEYS, "general.quickTelex");
pub const GENERAL_QUICK_TELEX_HINT: Key = Key::named(KEYS, "general.quickTelexHint");
pub const GENERAL_RELAXED_CODA: Key = Key::named(KEYS, "general.relaxedCoda");
pub const GENERAL_RELAXED_CODA_HINT: Key = Key::named(KEYS, "general.relaxedCodaHint");
pub const GENERAL_SHORTCUT: Key = Key::named(KEYS, "general.shortcut");
pub const GENERAL_SHORTCUT_HINT: Key = Key::named(KEYS, "general.shortcutHint");

pub const IM_SECTION: Key = Key::named(KEYS, "im.section");
pub const IM_INSTALL: Key = Key::named(KEYS, "im.install");
pub const IM_UNINSTALL: Key = Key::named(KEYS, "im.uninstall");
pub const IM_INSTALLED: Key = Key::named(KEYS, "im.installed");
pub const IM_UPDATE: Key = Key::named(KEYS, "im.update");
pub const IM_UPDATE_BUTTON: Key = Key::named(KEYS, "im.updateButton");
pub const IM_NOT_INSTALLED: Key = Key::named(KEYS, "im.notInstalled");
pub const IM_UNBUNDLED: Key = Key::named(KEYS, "im.unbundled");
pub const IM_INVALID: Key = Key::named(KEYS, "im.invalid");
pub const IM_RESET: Key = Key::named(KEYS, "im.reset");
pub const IM_OPEN_SETTINGS: Key = Key::named(KEYS, "im.openSettings");

pub const INTERFACE_SECTION: Key = Key::named(KEYS, "interface.section");
pub const INTERFACE_THEME: Key = Key::named(KEYS, "interface.theme");
pub const INTERFACE_LANGUAGE: Key = Key::named(KEYS, "interface.language");

pub const ADVANCED_SECTION: Key = Key::named(KEYS, "advanced.section");
pub const ADVANCED_DEVELOPER_MODE: Key = Key::named(KEYS, "advanced.developerMode");
pub const ADVANCED_DEVELOPER_MODE_HINT: Key = Key::named(KEYS, "advanced.developerModeHint");
pub const ADVANCED_RECENT_KEYS: Key = Key::named(KEYS, "advanced.recentKeys");
pub const ADVANCED_RECENT_KEYS_HINT: Key = Key::named(KEYS, "advanced.recentKeysHint");
pub const ADVANCED_RECENT_KEYS_OFF: Key = Key::named(KEYS, "advanced.recentKeysOff");

pub const THEME_SYSTEM: Key = Key::named(KEYS, "theme.system");
pub const THEME_LIGHT: Key = Key::named(KEYS, "theme.light");
pub const THEME_DARK: Key = Key::named(KEYS, "theme.dark");

pub const ERROR_DETAILS: Key = Key::named(KEYS, "error.details");
pub const ERROR_INSTALL: Key = Key::named(KEYS, "error.install");
pub const ERROR_SAVE: Key = Key::named(KEYS, "error.save");
pub const ERROR_UNINSTALL: Key = Key::named(KEYS, "error.uninstall");

pub const TOAST_INSTALLED: Key = Key::named(KEYS, "toast.installed");
pub const TOAST_INSTALLED_HINT: Key = Key::named(KEYS, "toast.installedHint");

pub const MENU_VIETNAMESE: Key = Key::named(KEYS, "menu.vietnamese");
pub const MENU_ENGLISH: Key = Key::named(KEYS, "menu.english");
pub const MENU_OPEN: Key = Key::named(KEYS, "menu.open");
pub const MENU_SAVE_RECENT_KEYS: Key = Key::named(KEYS, "menu.saveRecentKeys");
pub const MENU_SHOW_RECORDINGS: Key = Key::named(KEYS, "menu.showRecordings");

pub fn tr(key: Key) -> &'static str {
    I18N.text(key)
}

pub fn format(key: Key, args: &[(&str, &dyn Display)]) -> String {
    I18N.format(key, args)
}

/// The catalog's locales, in picker order.
pub fn locales() -> &'static [rune_i18n::LocaleInfo] {
    I18N.locales()
}

/// The catalog locale for an id, when the catalog has it.
pub fn locale(id: &str) -> Option<&'static rune_i18n::LocaleInfo> {
    I18N.locales().iter().find(|locale| locale.id() == id)
}

/// The catalog locale behind a picker label, when the catalog has it.
pub fn locale_for_label(label: &str) -> Option<&'static rune_i18n::LocaleInfo> {
    I18N.locales().iter().find(|locale| locale.label() == label)
}

/// Switch the messages to `id`; an id the catalog doesn't have is ignored.
pub fn set_language(id: &str) {
    if let Some(index) = I18N.find_locale(id) {
        I18N.set_locale(index);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::Path;

    fn keys(locale: &str) -> BTreeSet<String> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("i18n/app/{locale}.json"));
        let raw = std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("reading {}: {error}", path.display()));
        let json: serde_json::Value = serde_json::from_str(&raw)
            .unwrap_or_else(|error| panic!("parsing {}: {error}", path.display()));
        json.as_object()
            .unwrap_or_else(|| panic!("{} is not a JSON object", path.display()))
            .keys()
            .cloned()
            .collect()
    }

    #[test]
    fn every_locale_has_the_same_keys() {
        let source = keys("en");
        for locale in super::locales() {
            assert_eq!(
                keys(locale.id()),
                source,
                "locale {} does not match en.json",
                locale.id()
            );
        }
    }
}
