#[cfg(target_os = "macos")]
fn main() {
    use objc2::{AnyThread, ClassType, MainThreadMarker};
    use objc2_app_kit::NSApplication;
    use objc2_foundation::{NSBundle, NSString};
    use objc2_input_method_kit::IMKServer;
    use uviet_macos::UVietInputController;

    let mtm = MainThreadMarker::new().expect("the input method must start on the main thread");
    let app = NSApplication::sharedApplication(mtm);

    // Links the controller class into this binary and registers it with
    // the Objective-C runtime: objc2 registers define_class! classes
    // lazily, and InputMethodKit looks the class up by the plist's
    // InputMethodServerControllerClass when a client connects.
    let _controller_class = UVietInputController::class();

    let bundle = NSBundle::mainBundle();
    let identifier = bundle.bundleIdentifier();
    let connection_name = bundle
        .objectForInfoDictionaryKey(&NSString::from_str("InputMethodConnectionName"))
        .and_then(|value| value.downcast::<NSString>().ok());
    // SAFETY: both arguments are read from the bundle InputMethodKit will
    // connect to; the strings are not modified across the call.
    let server = unsafe {
        IMKServer::initWithName_bundleIdentifier(
            IMKServer::alloc(),
            connection_name.as_deref(),
            identifier.as_deref(),
        )
    }
    .expect("IMKServer initialization failed");

    // `run` only returns when the process is torn down; keep the server
    // alive for the whole lifetime.
    let _server = server;

    // The menu bar text follows the saved language, so set it before the
    // status item is built.
    let settings = uviet_core::Settings::read().unwrap_or_default();
    uviet_i18n::set_language(&settings.language);

    // This process is always running, so it draws the menu bar language
    // icon.
    uviet_macos::menubar::setup(mtm);

    app.run();
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("UViet is a macOS input method; this binary does nothing here");
}
