//! Installing, updating and uninstalling the input method. The app is the
//! only place these steps live: `cargo xtask install` drives this module
//! through the app's CLI mode.

use std::path::{Path, PathBuf};
use std::process::Command;

pub(super) enum Status {
    NotInstalled,
    Unbundled,
    UpToDate,
    /// The installed version differs from this app's bundled one.
    Mismatch(String),
}

/// The installed input method, or None without a home directory.
fn installed_app() -> Option<PathBuf> {
    std::env::home_dir().map(|home| home.join("Library/Input Methods/UVietIM.app"))
}

/// The input method embedded in this app bundle, None when run unbundled
/// (`cargo run -p uviet-ui`), where there is nothing to install.
fn embedded_app() -> Option<PathBuf> {
    let contents = std::env::current_exe()
        .ok()?
        .parent()?
        .parent()?
        .to_path_buf();
    let app = contents.join("InputMethods/UVietIM.app");
    app.is_dir().then_some(app)
}

fn version_of(app: &Path) -> Option<String> {
    let plist = app.join("Contents/Info.plist");
    let output = Command::new("plutil")
        .args(["-extract", "CFBundleShortVersionString", "raw", "-o", "-"])
        .arg(&plist)
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

pub(super) fn status() -> Status {
    let Some(installed) = installed_app() else {
        return Status::Unbundled;
    };
    let Some(embedded) = embedded_app() else {
        return Status::Unbundled;
    };
    let Some(installed_version) = version_of(&installed) else {
        return Status::NotInstalled;
    };
    let bundled_version = version_of(&embedded).unwrap_or_default();
    if installed_version == bundled_version {
        Status::UpToDate
    } else {
        Status::Mismatch(installed_version)
    }
}

/// A running instance keeps the old bundle open. Match any executable in
/// the bundle's `MacOS` directory so every one counts.
fn stop_running() {
    if let Some(installed) = installed_app() {
        let _ = Command::new("pkill")
            .arg("-f")
            .arg(installed.join("Contents/MacOS"))
            .status();
    }
}

/// Copy the embedded input method into `~/Library/Input Methods`, then
/// register it so System Settings lists it right away. The caller opens
/// System Settings if the user needs to add it.
pub(super) fn install() -> Result<String, String> {
    let embedded = embedded_app().ok_or("run unbundled: no input method to install")?;
    let installed = installed_app().ok_or("no home directory")?;
    let updating = installed.exists();
    stop_running();
    if updating {
        std::fs::remove_dir_all(&installed).map_err(|e| format!("removing the old bundle: {e}"))?;
    }
    std::fs::create_dir_all(installed.parent().expect("Input Methods has a parent"))
        .map_err(|e| format!("creating the Input Methods directory: {e}"))?;
    run_ok(Command::new("ditto").arg(&embedded).arg(&installed))
        .map_err(|e| format!("copying the input method: {e}"))?;
    // The download quarantine follows the bundle into place; a quarantined
    // input method is silently ignored.
    let _ = Command::new("xattr")
        .args(["-dr", "com.apple.quarantine"])
        .arg(&installed)
        .status();
    register_input_source(&installed);
    Ok("installed".into())
}

/// Open the Keyboard pane, where the user adds the input source.
pub(super) fn open_system_settings() {
    let _ = Command::new("open")
        .arg("x-apple.systempreferences:com.apple.Keyboard-Settings.extension")
        .status();
}

/// Open the bundled notices with the default app.
pub(super) fn open_acknowledgments() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let Some(contents) = exe.parent().and_then(|path| path.parent()) else {
        return;
    };
    let _ = Command::new("open")
        .arg(contents.join("Resources/Acknowledgments.txt"))
        .status();
}

pub(super) fn uninstall() -> Result<String, String> {
    let Some(installed) = installed_app() else {
        return Ok("nothing installed".into());
    };
    stop_running();
    if installed.exists() {
        std::fs::remove_dir_all(&installed).map_err(|e| format!("removing the bundle: {e}"))?;
    }
    Ok("removed".into())
}

fn run_ok(command: &mut Command) -> Result<(), String> {
    let output = command
        .output()
        .map_err(|e| format!("running {}: {e}", command.get_program().to_string_lossy()))?;
    if output.status.success() {
        return Ok(());
    }
    Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
}

/// `TISRegisterInputSource` lists a new or moved bundle in System Settings
/// right away; no command-line tool does this.
fn register_input_source(app: &Path) {
    use std::ffi::c_void;

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFURLCreateFromFileSystemRepresentation(
            allocator: *const c_void,
            path: *const u8,
            length: isize,
            is_directory: bool,
        ) -> *const c_void;
        fn CFRelease(cf: *const c_void);
    }
    #[link(name = "Carbon", kind = "framework")]
    unsafe extern "C" {
        fn TISRegisterInputSource(location: *const c_void) -> i32;
    }

    let bytes = app.as_os_str().as_encoded_bytes();
    // SAFETY: `bytes` outlives the call, and its length is passed with it.
    let url = unsafe {
        CFURLCreateFromFileSystemRepresentation(
            std::ptr::null(),
            bytes.as_ptr(),
            bytes.len() as isize,
            true,
        )
    };
    // SAFETY: `url` is a valid CFURL created above.
    let _ = unsafe { TISRegisterInputSource(url) };
    // SAFETY: releases the single reference created above.
    unsafe { CFRelease(url) };
}
