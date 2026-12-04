//! macOS adapter for the host-neutral recent-key buffer: the timestamps, the
//! file stem, and the OS version are the only parts that need Foundation.

use std::io;
use std::path::PathBuf;

use objc2_foundation::{
    NSBundle, NSDate, NSDateFormatter, NSLocale, NSProcessInfo, NSString, NSTimeZone,
};
use uviet_core::Settings;
use uviet_core::recording;

fn local_time(pattern: &str) -> String {
    let formatter = NSDateFormatter::new();
    let locale = NSLocale::localeWithLocaleIdentifier(&NSString::from_str("en_US_POSIX"));
    formatter.setLocale(Some(&locale));
    formatter.setTimeZone(Some(&NSTimeZone::localTimeZone()));
    formatter.setDateFormat(Some(&NSString::from_str(pattern)));
    formatter.stringFromDate(&NSDate::now()).to_string()
}

/// The wall-clock time a new buffer starts, as RFC 3339 local time.
pub(crate) fn timestamp() -> String {
    local_time("yyyy-MM-dd'T'HH:mm:ss.SSSxxx")
}

/// Save the buffer with a local-time file stem and a macOS header.
pub(crate) fn save_recent_keys(settings: &Settings) -> io::Result<PathBuf> {
    let stem = local_time("yyyy-MM-dd'T'HH-mm-ss");
    let version = NSProcessInfo::processInfo()
        .operatingSystemVersionString()
        .to_string();
    let app = app_version();
    recording::save(&stem, &app, "macos", &version, settings, timestamp)
}

/// The app version from the bundle, or this crate's version when unbundled.
fn app_version() -> String {
    NSBundle::mainBundle()
        .objectForInfoDictionaryKey(&NSString::from_str("CFBundleShortVersionString"))
        .and_then(|value| value.downcast::<NSString>().ok())
        .map_or_else(
            || env!("CARGO_PKG_VERSION").to_owned(),
            |version| version.to_string(),
        )
}
