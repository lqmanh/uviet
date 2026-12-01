//! The menu bar language icon: a status item drawn by this process (it is
//! the one always running), whose menu switches the language and opens
//! the UViet app. It is visible only while UViet is the selected input
//! source.

use std::cell::OnceCell;

use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyObject, NSObject, Sel};
use objc2::{
    AnyThread, ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    sel,
};
use objc2_app_kit::{
    NSControlStateValueOff, NSControlStateValueOn, NSImage, NSMenu, NSMenuItem, NSStatusBar,
    NSStatusBarButton, NSStatusItem, NSVariableStatusItemLength, NSWorkspace,
    NSWorkspaceOpenConfiguration,
};
use objc2_foundation::{NSBundle, NSDistributedNotificationCenter, NSNotification, NSString};
use uviet_i18n::{MENU_ENGLISH, MENU_OPEN, MENU_VIETNAMESE, tr};

use crate::controller::{is_english, set_english};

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
    icon_vi: Retained<NSImage>,
    icon_en: Retained<NSImage>,
}

define_class!(
    // SAFETY:
    // - The superclass `NSObject` does not have any subclassing requirements.
    // - `MenuCommands` does not implement `Drop`.
    #[unsafe(super(NSObject))]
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

        #[unsafe(method(selectedInputSourceChanged:))]
        fn selected_input_source_changed(&self, _notification: Option<&NSNotification>) {
            update_visibility();
        }
    }
);

impl MenuCommands {
    fn new(
        item: Retained<NSStatusItem>,
        button: Retained<NSStatusBarButton>,
        vi_item: Retained<NSMenuItem>,
        en_item: Retained<NSMenuItem>,
        open_item: Retained<NSMenuItem>,
        icon_vi: Retained<NSImage>,
        icon_en: Retained<NSImage>,
    ) -> Retained<Self> {
        // SAFETY: a plain NSObject alloc on the class this macro registers.
        let this: Allocated<Self> = unsafe { msg_send![MenuCommands::class(), alloc] };
        let this = this.set_ivars(Ivars {
            item,
            button,
            vi_item,
            en_item,
            open_item,
            icon_vi,
            icon_en,
        });
        // SAFETY: a plain NSObject initializer on a fully allocated
        // instance.
        unsafe { msg_send![super(this), init] }
    }

    /// Point the icon and the menu checkmarks at the current language, and
    /// the titles at the current catalog locale.
    fn refresh(&self) {
        let ivars = self.ivars();
        ivars
            .vi_item
            .setTitle(&NSString::from_str(tr(MENU_VIETNAMESE)));
        ivars
            .en_item
            .setTitle(&NSString::from_str(tr(MENU_ENGLISH)));
        ivars.open_item.setTitle(&NSString::from_str(tr(MENU_OPEN)));
        let (icon, on, off) = if is_english() {
            (&ivars.icon_en, &ivars.en_item, &ivars.vi_item)
        } else {
            (&ivars.icon_vi, &ivars.vi_item, &ivars.en_item)
        };
        ivars.button.setImage(Some(icon));
        on.setState(NSControlStateValueOn);
        off.setState(NSControlStateValueOff);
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

    let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str("UViet"));
    let vi_item = menu_item(mtm, &menu, sel!(selectVietnamese:));
    let en_item = menu_item(mtm, &menu, sel!(selectEnglish:));
    menu.addItem(&NSMenuItem::separatorItem(mtm));
    let open_item = menu_item(mtm, &menu, sel!(openApp:));

    let commands = MenuCommands::new(
        item.clone(),
        button,
        vi_item.clone(),
        en_item.clone(),
        open_item.clone(),
        icon_vi,
        icon_en,
    );
    let target: Retained<AnyObject> = commands.clone().into();
    // SAFETY: `commands` lives in the thread-local cell below for the
    // process lifetime, so the unsafe-unretained menu targets stay valid.
    unsafe {
        vi_item.setTarget(Some(&target));
        en_item.setTarget(Some(&target));
        open_item.setTarget(Some(&target));
        item.setMenu(Some(&menu));
    }

    // The status bar keeps no strong reference to the item, so the command
    // target in the thread-local cell retains it for the process lifetime.
    COMMANDS.with(|cell| {
        cell.set(commands)
            .unwrap_or_else(|_| panic!("menu bar set up twice"));
    });
    observe_input_source(&target);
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
