//! The macOS input-method adapter: InputMethodKit lifecycle and the
//! per-client controller.

#![cfg(target_os = "macos")]

mod client;
mod controller;
mod event;
mod input_source;
pub mod menubar;
mod recording;

pub use controller::UVietInputController;

#[cfg(test)]
mod tests {
    use super::UVietInputController;
    use objc2::ClassType;

    const TEMPLATE: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../platform/macos/UVietIM-Info.plist"
    );

    #[test]
    fn controller_class_name_matches_the_bundle_template() {
        // InputMethodKit instantiates the controller by this plist key,
        // so the registered class name must appear there verbatim.
        let name = UVietInputController::class()
            .name()
            .to_str()
            .expect("utf-8 class name")
            .to_string();
        let plist = std::fs::read_to_string(TEMPLATE).expect("bundle template to exist");
        assert!(
            plist.contains(&format!("<string>{name}</string>")),
            "InputMethodServerControllerClass must name the registered class"
        );
    }
}
