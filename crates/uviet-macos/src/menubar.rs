//! The menu bar language icon: a status item drawn by this process (it is
//! the one always running), whose menu switches the language and opens
//! the UViet app. It is visible only while UViet is the selected input
//! source.

use std::cell::OnceCell;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject, Sel};
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel,
};
use objc2_app_kit::{
    NSCellImagePosition, NSColor, NSControlStateValueOff, NSControlStateValueOn, NSEvent,
    NSEventModifierFlags, NSFont, NSFontAttributeName, NSForegroundColorAttributeName, NSImage,
    NSMenu, NSMenuDelegate, NSMenuItem, NSStatusBar, NSStatusBarButton, NSStatusItem,
    NSVariableStatusItemLength, NSWorkspace, NSWorkspaceOpenConfiguration,
};
use objc2_foundation::{
    NSAttributedString, NSBundle, NSDictionary, NSDistributedNotificationCenter, NSNotification,
    NSString, NSURL,
};
use uviet_i18n::{
    MENU_ENGLISH, MENU_OPEN, MENU_RECORDING_HINT, MENU_SHOW_RECORDINGS, MENU_START_RECORDING,
    MENU_STOP_RECORDING, MENU_VIETNAMESE, tr,
};

use crate::controller::{current_settings, is_english, set_english};
use crate::recording as mac_recording;
use uviet_core::recording;

const INPUT_SOURCE_NOTIFICATION: &str =
    "com.apple.Carbon.TISNotifySelectedKeyboardInputSourceChanged";
const STATUS_ITEM_AUTOSAVE_NAME: &str = "UVietStatusItem";

thread_local! {
    /// The status item's command target, set once from the main thread;
    /// every menu action and IMK callback that reads it runs there.
    static COMMANDS: OnceCell<Retained<MenuCommands>> = const { OnceCell::new() };
}

struct Ivars {
    item: Retained<NSStatusItem>,
    button: Retained<NSStatusBarButton>,
    vi_item: Retained<NSMenuItem>,
    en_item: Retained<NSMenuItem>,
    open_item: Retained<NSMenuItem>,
    recording_separator: Retained<NSMenuItem>,
    recording_item: Retained<NSMenuItem>,
    recordings_item: Retained<NSMenuItem>,
    icon_vi: Retained<NSImage>,
    icon_en: Retained<NSImage>,
}

define_class!(
    // SAFETY:
    // - The superclass `NSObject` does not have any subclassing requirements.
    // - `MenuCommands` does not implement `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "UVietMenuCommands"]
    #[ivars = Ivars]
    struct MenuCommands;

    impl MenuCommands {
        #[unsafe(method(selectVietnamese:))]
        fn select_vietnamese(&self, _sender: Option<&AnyObject>) {
            // The next key in every session commits through finish().
            set_english(false);
        }

        #[unsafe(method(selectEnglish:))]
        fn select_english(&self, _sender: Option<&AnyObject>) {
            set_english(true);
        }

        #[unsafe(method(openApp:))]
        fn open_app(&self, _sender: Option<&AnyObject>) {
            let workspace = NSWorkspace::sharedWorkspace();
            let Some(url) = workspace.URLForApplicationWithBundleIdentifier(&NSString::from_str(
                "io.github.lqmanh.UViet",
            )) else {
                return;
            };
            let configuration = NSWorkspaceOpenConfiguration::configuration();
            // The completion handler is optional; no block is needed.
            workspace.openApplicationAtURL_configuration_completionHandler(
                &url,
                &configuration,
                None,
            );
        }

        #[unsafe(method(toggleRecording:))]
        fn toggle_recording(&self, _sender: Option<&AnyObject>) {
            if recording::is_recording() {
                recording::stop();
            } else {
                mac_recording::start(&current_settings());
            }
            self.refresh();
        }

        #[unsafe(method(showRecordings:))]
        fn show_recordings(&self, _sender: Option<&AnyObject>) {
            let Some(dir) = recording::directory() else {
                return;
            };
            // The folder exists only after the first recording; create it so
            // Finder always has something to open.
            if let Err(error) = std::fs::create_dir_all(&dir) {
                eprintln!("UViet: cannot create the recordings folder: {error}");
                return;
            }
            let path = NSString::from_str(&dir.to_string_lossy());
            NSWorkspace::sharedWorkspace().openURL(&NSURL::fileURLWithPath(&path));
        }

        #[unsafe(method(selectedInputSourceChanged:))]
        fn selected_input_source_changed(&self, _notification: Option<&NSNotification>) {
            update_visibility();
        }
    }

    unsafe impl NSObjectProtocol for MenuCommands {}

    unsafe impl NSMenuDelegate for MenuCommands {
        // Re-read the settings on every menu click: the mtime cache makes it
        // cheap, and developer mode shows the item without an app switch.
        #[allow(non_snake_case)]
        #[unsafe(method(menuNeedsUpdate:))]
        fn menuNeedsUpdate(&self, _menu: &NSMenu) {
            let settings = current_settings();
            self.show_recording_item(settings.developer_mode);
            if !settings.developer_mode && recording::is_recording() {
                recording::stop();
                self.refresh();
            }
        }

        #[allow(non_snake_case)]
        #[unsafe(method(menuWillOpen:))]
        fn menuWillOpen(&self, menu: &NSMenu) {
            let option = NSEvent::modifierFlags_class().contains(NSEventModifierFlags::Option);
            if option && recording::is_recording() {
                menu.cancelTrackingWithoutAnimation();
                recording::stop();
                self.refresh();
            }
        }
    }
);

impl MenuCommands {
    fn new(mtm: MainThreadMarker, ivars: Ivars) -> Retained<Self> {
        let this = MenuCommands::alloc(mtm).set_ivars(ivars);
        // SAFETY: a plain NSObject initializer on a fully allocated
        // instance.
        unsafe { msg_send![super(this), init] }
    }

    /// Point the icon, checkmarks and titles at the current state, and the
    /// titles at the current catalog locale.
    fn refresh(&self) {
        let ivars = self.ivars();
        ivars
            .vi_item
            .setTitle(&NSString::from_str(tr(MENU_VIETNAMESE)));
        ivars
            .en_item
            .setTitle(&NSString::from_str(tr(MENU_ENGLISH)));
        ivars.open_item.setTitle(&NSString::from_str(tr(MENU_OPEN)));
        let recording_title = if recording::is_recording() {
            MENU_STOP_RECORDING
        } else {
            MENU_START_RECORDING
        };
        ivars
            .recording_item
            .setTitle(&NSString::from_str(tr(recording_title)));
        ivars
            .recordings_item
            .setTitle(&NSString::from_str(tr(MENU_SHOW_RECORDINGS)));
        let (icon, on, off) = if is_english() {
            (&ivars.icon_en, &ivars.en_item, &ivars.vi_item)
        } else {
            (&ivars.icon_vi, &ivars.vi_item, &ivars.en_item)
        };
        ivars.button.setImage(Some(icon));
        self.update_recording_indicator();
        on.setState(NSControlStateValueOn);
        off.setState(NSControlStateValueOff);
    }

    /// Show or hide the separator and the debug recording items together.
    fn show_recording_item(&self, visible: bool) {
        let ivars = self.ivars();
        ivars.recording_separator.setHidden(!visible);
        ivars.recording_item.setHidden(!visible);
        ivars.recordings_item.setHidden(!visible);
    }

    /// Draw the brand vermilion dot beside the language icon while
    /// recording; the status button keeps its template image.
    fn update_recording_indicator(&self) {
        let button = &self.ivars().button;
        if !recording::is_recording() {
            button.setAttributedTitle(&NSAttributedString::new());
            button.setToolTip(None);
            return;
        }
        button.setToolTip(Some(&NSString::from_str(tr(MENU_RECORDING_HINT))));
        // AppKit's gap between image and title is fixed, so spaces pad the dot.
        let dot = NSString::from_str(" ● ");
        let font: Retained<AnyObject> = NSFont::systemFontOfSize(10.0).into();
        // #e34234, the logo's horn color.
        let color: Retained<AnyObject> = NSColor::colorWithSRGBRed_green_blue_alpha(
            227.0 / 255.0,
            66.0 / 255.0,
            52.0 / 255.0,
            1.0,
        )
        .into();
        // SAFETY: AppKit is linked, so it exports the attribute-name
        // constants.
        let keys = unsafe { [NSFontAttributeName, NSForegroundColorAttributeName] };
        let values = [&*font, &*color];
        let attributes = NSDictionary::from_slices(&keys, &values);
        // SAFETY: both values are valid for their keys, and the initializer
        // copies them into the attributed string.
        let title = unsafe { NSAttributedString::new_with_attributes(&dot, &attributes) };
        button.setAttributedTitle(&title);
    }

    /// Show or hide the status item. The autosave name persists this state,
    /// so startup re-applies it from the selected input source below.
    fn set_visible(&self, visible: bool) {
        let item = &self.ivars().item;
        if item.isVisible() != visible {
            item.setVisible(visible);
        }
    }
}

/// Create the status item. Call once, from the main thread, before the
/// run loop starts.
pub fn setup(mtm: MainThreadMarker) {
    let bundle = NSBundle::mainBundle();
    let icon = |name: &str| {
        let path = bundle
            .pathForResource_ofType(
                Some(&NSString::from_str(name)),
                Some(&NSString::from_str("tiff")),
            )
            .unwrap_or_else(|| panic!("menu bar icon {name}.tiff missing from the bundle"));
        let image = NSImage::initWithContentsOfFile(NSImage::alloc(), &path)
            .unwrap_or_else(|| panic!("menu bar icon {name}.tiff unreadable"));
        image.setTemplate(true);
        image
    };
    let icon_vi = icon("menubar-vi");
    let icon_en = icon("menubar-en");

    let item: Retained<NSStatusItem> =
        NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
    item.setAutosaveName(Some(&NSString::from_str(STATUS_ITEM_AUTOSAVE_NAME)));
    let button = item.button(mtm).expect("the status item has a button");
    button.setImagePosition(NSCellImagePosition::ImageLeading);
    button.setImageHugsTitle(true);

    let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str("UViet"));
    let vi_item = menu_item(mtm, &menu, sel!(selectVietnamese:));
    let en_item = menu_item(mtm, &menu, sel!(selectEnglish:));
    menu.addItem(&NSMenuItem::separatorItem(mtm));
    let open_item = menu_item(mtm, &menu, sel!(openApp:));
    let recording_separator = NSMenuItem::separatorItem(mtm);
    recording_separator.setHidden(true);
    menu.addItem(&recording_separator);
    let recording_item = menu_item(mtm, &menu, sel!(toggleRecording:));
    recording_item.setHidden(true);
    let recordings_item = menu_item(mtm, &menu, sel!(showRecordings:));
    recordings_item.setHidden(true);

    let commands = MenuCommands::new(
        mtm,
        Ivars {
            item: item.clone(),
            button,
            vi_item: vi_item.clone(),
            en_item: en_item.clone(),
            open_item: open_item.clone(),
            recording_separator,
            recording_item: recording_item.clone(),
            recordings_item: recordings_item.clone(),
            icon_vi,
            icon_en,
        },
    );
    let target: Retained<AnyObject> = commands.clone().into();
    // SAFETY: `commands` lives in the thread-local cell below for the
    // process lifetime, so the unsafe-unretained menu targets stay valid.
    unsafe {
        vi_item.setTarget(Some(&target));
        en_item.setTarget(Some(&target));
        open_item.setTarget(Some(&target));
        recording_item.setTarget(Some(&target));
        recordings_item.setTarget(Some(&target));
        item.setMenu(Some(&menu));
    }
    menu.setDelegate(Some(ProtocolObject::from_ref(&*commands)));

    // The status bar keeps no strong reference to the item, so the command
    // target in the thread-local cell retains it for the process lifetime.
    COMMANDS.with(|cell| {
        cell.set(commands)
            .unwrap_or_else(|_| panic!("menu bar set up twice"));
    });
    observe_input_source(&target);
    recording::set_error_handler(refresh);
    refresh();
    update_visibility();
}

/// Re-apply the status item's visibility from the selected input source.
/// Call on input-source changes and activation; off-main calls are ignored
/// and the next activation retries.
pub fn update_visibility() {
    if MainThreadMarker::new().is_none() {
        return;
    }
    let visible = crate::input_source::selected_is_uviet();
    COMMANDS.with(|cell| {
        if let Some(commands) = cell.get() {
            commands.set_visible(visible);
        }
    });
}

/// Watch the system notification for selected-input-source changes. The
/// observer is unretained, so `COMMANDS` keeps it alive for the process.
fn observe_input_source(observer: &AnyObject) {
    let center = NSDistributedNotificationCenter::defaultCenter();
    let name = NSString::from_str(INPUT_SOURCE_NOTIFICATION);
    // SAFETY: `observer` implements selectedInputSourceChanged: and lives in
    // COMMANDS for the process lifetime; the name is a constant string.
    unsafe {
        center.addObserver_selector_name_object(
            observer,
            sel!(selectedInputSourceChanged:),
            Some(&*name),
            None,
        );
    }
}

/// Add an untitled menu item running `action` to `menu` and return it;
/// `refresh` titles it.
fn menu_item(mtm: MainThreadMarker, menu: &NSMenu, action: Sel) -> Retained<NSMenuItem> {
    // SAFETY: the selector exists on MenuCommands.
    unsafe {
        let item = NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::new(),
            Some(action),
            &NSString::new(),
        );
        menu.addItem(&item);
        item
    }
}

/// Point the icon, checkmarks and titles at the current state; a no-op
/// until the status item exists.
pub fn refresh() {
    COMMANDS.with(|cell| {
        if let Some(commands) = cell.get() {
            commands.refresh();
        }
    });
}
