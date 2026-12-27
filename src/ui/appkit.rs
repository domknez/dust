//! The few things dust asks of macOS's AppKit itself, which winit and egui have no
//! way to: hiding, the window's saved place, the Dock icon's menu. All on the main
//! thread (the UI's), and nothing elsewhere than macOS.

#[cfg(target_os = "macos")]
mod mac {
    use objc2::ffi::class_addMethod;
    use objc2::msg_send;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
    use objc2_foundation::NSString;
    use std::ffi::CStr;
    use std::sync::atomic::{AtomicPtr, Ordering};

    /// The shared application; None before it's there.
    fn app() -> Option<*mut AnyObject> {
        let class = AnyClass::get(c"NSApplication")?;
        // SAFETY: a plain AppKit message with the types AppKit declares.
        let app: *mut AnyObject = unsafe { msg_send![class, sharedApplication] };
        (!app.is_null()).then_some(app)
    }

    /// `window` is dust's own, not a file dialog or About.
    fn is_ours(window: *mut AnyObject) -> bool {
        let Some(winit_window) = AnyClass::get(c"WinitWindow") else { return false };
        // SAFETY: as in `app`; a null window answers no.
        let ours: Bool = unsafe { msg_send![window, isKindOfClass: winit_window] };
        ours.as_bool()
    }

    /// dust's window, on screen or not.
    pub fn window() -> Option<*mut AnyObject> {
        let app = app()?;
        // SAFETY: plain AppKit messages to the shared application and its list of
        // windows, on the main thread, with the types AppKit declares.
        unsafe {
            let windows: *mut AnyObject = msg_send![app, windows];
            let count: usize = msg_send![windows, count];
            (0..count).map(|i| msg_send![windows, objectAtIndex: i]).find(|w| is_ours(*w))
        }
    }

    /// Send `action` to the window with the keyboard if it's one of the system's;
    /// false when it's dust's own, or there is none.
    pub fn send_to_system_window(action: &CStr) -> bool {
        let Some(app) = app() else { return false };
        // SAFETY: plain AppKit messages to the shared application, on the main
        // thread (menus are picked there), with the types AppKit declares.
        unsafe {
            let window: *mut AnyObject = msg_send![app, keyWindow];
            if window.is_null() || is_ours(window) {
                return false;
            }
            let nil: *mut AnyObject = std::ptr::null_mut();
            let _: Bool = msg_send![app, sendAction: Sel::register(action), to: nil, from: nil];
        }
        true
    }

    /// Hide dust, as ⌘H does: the music plays on, and the Dock icon brings it back.
    pub fn hide_app() {
        let Some(app) = app() else { return };
        let nil: *mut AnyObject = std::ptr::null_mut();
        // SAFETY: a plain AppKit message on the main thread.
        let _: () = unsafe { msg_send![app, hide: nil] };
    }

    /// What the window's place is saved as, in the app's defaults.
    const PLACE: &str = "main";

    /// Keep the window's place and size for the next start.
    pub fn save_place() {
        let Some(window) = window() else { return };
        // SAFETY: a plain AppKit message to dust's window, on the main thread.
        let _: () = unsafe { msg_send![window, saveFrameUsingName: &*NSString::from_str(PLACE)] };
    }

    /// Put the window where [`save_place`] left it, if it did. AppKit moves it onto
    /// a screen that's there when the one it was on is gone.
    pub fn restore_place() {
        let Some(window) = window() else { return };
        // SAFETY: as in `save_place`.
        let _: Bool = unsafe { msg_send![window, setFrameUsingName: &*NSString::from_str(PLACE)] };
    }

    static DOCK_MENU: AtomicPtr<AnyObject> = AtomicPtr::new(std::ptr::null_mut());

    type Answer = extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject) -> *mut AnyObject;

    extern "C-unwind" fn dock_menu(_: *mut AnyObject, _: Sel, _: *mut AnyObject) -> *mut AnyObject {
        DOCK_MENU.load(Ordering::Relaxed)
    }

    /// Show `menu` (an NSMenu) over the Dock icon's own rows, for as long as dust
    /// runs. macOS asks the application's delegate for it, which is winit's and has
    /// no answer: it's given one.
    pub fn set_dock_menu(menu: *mut AnyObject) {
        let Some(app) = app() else { return };
        // SAFETY: `menu` is a live object, kept for good. The method added is one
        // winit's delegate doesn't have (or nothing is added), with the signature
        // AppKit declares: an object and a selector, taking and returning an object.
        unsafe {
            let delegate: *mut AnyObject = msg_send![app, delegate];
            let (Some(delegate), Some(menu)) = (delegate.as_ref(), Retained::retain(menu)) else { return };
            DOCK_MENU.store(Retained::into_raw(menu), Ordering::Relaxed);
            let class = std::ptr::from_ref(delegate.class()).cast_mut();
            let added = class_addMethod(
                class,
                Sel::register(c"applicationDockMenu:"),
                std::mem::transmute::<Answer, Imp>(dock_menu),
                c"@@:@".as_ptr(),
            );
            if !added.as_bool() {
                log_warn!("no Dock menu: the application's delegate has its own");
            }
        }
    }
}

#[cfg(target_os = "macos")]
pub use mac::*;

#[cfg(not(target_os = "macos"))]
mod none {
    pub fn send_to_system_window(_: &std::ffi::CStr) -> bool {
        false
    }

    pub fn hide_app() {}

    pub fn save_place() {}

    pub fn restore_place() {}
}

#[cfg(not(target_os = "macos"))]
pub use none::*;
