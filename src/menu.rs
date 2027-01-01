//! The Mac app menu. winit builds a default one whose About opens AppKit's own panel, whose Quit ends Flint without
//! asking, and which names the app after the executable ("flint"). `install` points those items at Flint and adds
//! Check for Updates… and Settings…. A choice waits in `CHOSEN` until the next frame takes it.

use std::sync::{Mutex, OnceLock};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, Sel};
use objc2::{ClassType, DeclaredClass, declare_class, msg_send_id, mutability, sel};
use objc2_app_kit::{NSApplication, NSMenuItem};
use objc2_foundation::{MainThreadMarker, NSString};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    About,
    CheckForUpdates,
    Settings,
    Quit,
}

static CHOSEN: Mutex<Option<Command>> = Mutex::new(None);
static WINDOW: OnceLock<egui::Context> = OnceLock::new();

/// The menu item chosen since the last call.
pub fn take() -> Option<Command> {
    CHOSEN.lock().ok()?.take()
}

fn choose(command: Command) {
    if let Ok(mut chosen) = CHOSEN.lock() {
        *chosen = Some(command);
    }
    if let Some(ctx) = WINDOW.get() {
        ctx.request_repaint();
    }
}

declare_class!(
    struct MenuTarget;

    // SAFETY: NSObject has no rules for its subclasses, and MenuTarget has no Drop.
    unsafe impl ClassType for MenuTarget {
        type Super = NSObject;
        type Mutability = mutability::MainThreadOnly;
        const NAME: &'static str = "FlintMenuTarget";
    }

    impl DeclaredClass for MenuTarget {}

    unsafe impl MenuTarget {
        #[method(flintAbout:)]
        fn about(&self, _sender: Option<&AnyObject>) {
            choose(Command::About);
        }

        #[method(flintCheckForUpdates:)]
        fn check_for_updates(&self, _sender: Option<&AnyObject>) {
            choose(Command::CheckForUpdates);
        }

        #[method(flintSettings:)]
        fn settings(&self, _sender: Option<&AnyObject>) {
            choose(Command::Settings);
        }

        #[method(flintQuit:)]
        fn quit(&self, _sender: Option<&AnyObject>) {
            choose(Command::Quit);
        }
    }
);

impl MenuTarget {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = mtm.alloc::<MenuTarget>().set_ivars(());
        // SAFETY: NSObject's init takes nothing and is always there.
        unsafe { msg_send_id![super(this), init] }
    }
}

/// Change the default menu. False while it does not exist yet: call it again in the next frame.
pub fn install(ctx: &egui::Context) -> bool {
    let Some(mtm) = MainThreadMarker::new() else { return false };
    let app = NSApplication::sharedApplication(mtm);
    // SAFETY: on the main thread, and only the app's own menu is read and changed.
    unsafe {
        let Some(menu) = app.mainMenu() else { return false };
        let Some(app_menu) = menu.itemAtIndex(0).and_then(|item| item.submenu()) else { return false };
        let _ = WINDOW.set(ctx.clone());
        let target = MenuTarget::new(mtm);
        let point = |item: &NSMenuItem, title: &str, action: Sel, key: &str| {
            item.setTitle(&NSString::from_str(title));
            item.setTarget(Some(&target));
            item.setAction(Some(action));
            item.setKeyEquivalent(&NSString::from_str(key));
        };

        for item in app_menu.itemArray().iter() {
            let action = item.action();
            if action == Some(sel!(orderFrontStandardAboutPanel:)) {
                point(item, "About Flint", sel!(flintAbout:), "");
            } else if action == Some(sel!(hide:)) {
                item.setTitle(&NSString::from_str("Hide Flint"));
            } else if action == Some(sel!(terminate:)) {
                // ⌘Q comes here too, so the menu and the key both ask first.
                point(item, "Quit Flint", sel!(flintQuit:), "q");
            }
        }
        let check = NSMenuItem::new(mtm);
        point(&check, "Check for Updates…", sel!(flintCheckForUpdates:), "");
        let settings = NSMenuItem::new(mtm);
        point(&settings, "Settings…", sel!(flintSettings:), ",");
        // About, Check for Updates…, a line, Settings…, then the line and the items winit put there.
        app_menu.insertItem_atIndex(&check, 1);
        app_menu.insertItem_atIndex(&NSMenuItem::separatorItem(mtm), 2);
        app_menu.insertItem_atIndex(&settings, 3);
        // Menu items do not keep their target alive, and this one lives as long as the app.
        std::mem::forget(target);
    }
    true
}
