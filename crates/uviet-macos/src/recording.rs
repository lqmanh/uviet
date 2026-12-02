//! macOS adapter for the host-neutral recorder: the file stem and the OS
//! version are the only parts that need Foundation.

use objc2_foundation::{NSBundle, NSDate, NSDateFormatter, NSProcessInfo, NSString};
use uviet_core::Settings;
use uviet_core::recording;

/// Start a recording with a local-time file stem and a macOS header.
pub(crate) fn start(settings: &Settings) {
    let formatter = NSDateFormatter::new();
    formatter.setDateFormat(Some(&NSString::from_str("yyyy-MM-dd'T'HH-mm-ss")));
    let stem = formatter.stringFromDate(&NSDate::now()).to_string();
    let version = NSProcessInfo::processInfo()
        .operatingSystemVersionString()
        .to_string();
    let app = app_version();
    recording::start(&stem, &app, "macos", &version, settings);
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
