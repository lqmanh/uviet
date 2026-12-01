//! The selected keyboard input source and whether it belongs to UViet.

use std::ffi::c_void;

use objc2_foundation::{NSBundle, NSString};

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn TISCopyCurrentKeyboardInputSource() -> *mut c_void;
    fn TISGetInputSourceProperty(source: *mut c_void, key: *const c_void) -> *const c_void;
    static kTISPropertyBundleID: *const c_void;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(cf: *const c_void);
}

/// Whether the selected keyboard input source is UViet's.
pub(super) fn selected_is_uviet() -> bool {
    let Some(own) = NSBundle::mainBundle().bundleIdentifier() else {
        // Without a bundle identity, keep the menu visible rather than hide
        // it for the whole process.
        return true;
    };
    let own = own.to_string();
    current_source().is_none_or(|source| source == own)
}

fn current_source() -> Option<String> {
    // SAFETY: TISCopyCurrentKeyboardInputSource returns a +1 reference; it is
    // released below.
    let source = unsafe { TISCopyCurrentKeyboardInputSource() };
    if source.is_null() {
        return None;
    }
    // SAFETY: the source is alive and the key is a TIS property key.
    let value = unsafe { TISGetInputSourceProperty(source, kTISPropertyBundleID) };
    let id = if value.is_null() {
        None
    } else {
        // SAFETY: TIS returns a CFString, toll-free bridged to NSString and
        // owned by the input source for the duration of this call.
        Some(unsafe { &*(value as *const NSString) }.to_string())
    };
    // SAFETY: releases the reference returned by TISCopyCurrentKeyboardInputSource.
    unsafe { CFRelease(source.cast()) };
    id
}
