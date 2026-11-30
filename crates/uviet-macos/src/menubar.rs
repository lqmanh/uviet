//! The menu bar language icon: a status item drawn by this process (it is
//! the one always running), whose menu switches the language and opens
//! the UViet app.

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
use objc2_foundation::{NSBundle, NSString};

use crate::controller::{is_english, set_english};

thread_local! {
    /// The status item's command target, set once from the main thread;
    /// every menu action and IMK callback that reads it runs there.
    static COMMANDS: OnceCell<Retained<MenuCommands>> = const { OnceCell::new() };
}

struct Ivars {
    button: Retained<NSStatusBarButton>,
    vi_item: Retained<NSMenuItem>,
    en_item: Retained<NSMenuItem>,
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
    }
);

impl MenuCommands {
    fn new(
        button: Retained<NSStatusBarButton>,
        vi_item: Retained<NSMenuItem>,
        en_item: Retained<NSMenuItem>,
        icon_vi: Retained<NSImage>,
        icon_en: Retained<NSImage>,
    ) -> Retained<Self> {
        // SAFETY: a plain NSObject alloc on the class this macro registers.
        let this: Allocated<Self> = unsafe { msg_send![MenuCommands::class(), alloc] };
        let this = this.set_ivars(Ivars {
            button,
            vi_item,
            en_item,
            icon_vi,
            icon_en,
        });
        // SAFETY: a plain NSObject initializer on a fully allocated
        // instance.
        unsafe { msg_send![super(this), init] }
    }

    /// Point the icon and the menu checkmarks at the current language.
    fn refresh(&self) {
        let ivars = self.ivars();
        let (icon, on, off) = if is_english() {
            (&ivars.icon_en, &ivars.en_item, &ivars.vi_item)
        } else {
            (&ivars.icon_vi, &ivars.vi_item, &ivars.en_item)
        };
        ivars.button.setImage(Some(icon));
        on.setState(NSControlStateValueOn);
        off.setState(NSControlStateValueOff);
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
    let button = item.button(mtm).expect("the status item has a button");

    let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str("UViet"));
    let vi_item = menu_item(mtm, &menu, "Vietnamese", sel!(selectVietnamese:));
    let en_item = menu_item(mtm, &menu, "English", sel!(selectEnglish:));
    menu.addItem(&NSMenuItem::separatorItem(mtm));
    let open_item = menu_item(mtm, &menu, "Open UViet…", sel!(openApp:));

    let commands = MenuCommands::new(button, vi_item.clone(), en_item.clone(), icon_vi, icon_en);
    let target: Retained<AnyObject> = commands.clone().into();
    // SAFETY: `commands` lives in the thread-local cell below for the
    // process lifetime, so the unsafe-unretained menu targets stay valid.
    unsafe {
        vi_item.setTarget(Some(&target));
        en_item.setTarget(Some(&target));
        open_item.setTarget(Some(&target));
        item.setMenu(Some(&menu));
    }

    // The status bar keeps no strong reference to the item, so it lives as
    // long as the process; the command target, which the menu holds
    // unretained, lives in the thread-local cell.
    Retained::into_raw(item);
    COMMANDS.with(|cell| {
        cell.set(commands)
            .unwrap_or_else(|_| panic!("menu bar set up twice"));
    });
    refresh();
}

/// Add a menu item running `action` to `menu` and return it.
fn menu_item(
    mtm: MainThreadMarker,
    menu: &NSMenu,
    title: &str,
    action: Sel,
) -> Retained<NSMenuItem> {
    // SAFETY: the selector exists on MenuCommands, and the title is
    // display-only.
    unsafe {
        let item = NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(title),
            Some(action),
            &NSString::new(),
        );
        menu.addItem(&item);
        item
    }
}

/// Point the icon and the checkmarks at the current language; a no-op
/// until the status item exists.
pub fn refresh() {
    COMMANDS.with(|cell| {
        if let Some(commands) = cell.get() {
            commands.refresh();
        }
    });
}
