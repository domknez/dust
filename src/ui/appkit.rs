//! The few things dust asks of macOS's AppKit itself, which winit and egui have no
//! way to: hiding, the window's saved place, the Dock icon's menu, files and links
//! opened with dust, whether to hold still. All on the main thread (the UI's), and
//! nothing elsewhere than macOS.

#[cfg(target_os = "macos")]
mod mac {
    use crate::ui::opened::Opened;
    use block2::RcBlock;
    use eframe::egui;
    use objc2::ffi::class_addMethod;
    use objc2::msg_send;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
    use objc2_foundation::NSString;
    use std::collections::VecDeque;
    use std::ffi::{CStr, c_char};
    use std::ptr::NonNull;
    use std::sync::atomic::{AtomicPtr, Ordering};
    use std::sync::{Mutex, OnceLock, PoisonError};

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

    /// "Reduce motion" is on in System Settings → Accessibility.
    pub fn reduce_motion() -> bool {
        let Some(class) = AnyClass::get(c"NSWorkspace") else { return false };
        // SAFETY: plain AppKit messages with the types AppKit declares.
        let reduce: Bool = unsafe {
            let workspace: *mut AnyObject = msg_send![class, sharedWorkspace];
            msg_send![workspace, accessibilityDisplayShouldReduceMotion]
        };
        reduce.as_bool()
    }

    static DOCK_MENU: AtomicPtr<AnyObject> = AtomicPtr::new(std::ptr::null_mut());

    type Answer = extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject) -> *mut AnyObject;

    extern "C-unwind" fn dock_menu(_: *mut AnyObject, _: Sel, _: *mut AnyObject) -> *mut AnyObject {
        DOCK_MENU.load(Ordering::Relaxed)
    }

    /// Have the application's delegate, which is winit's, answer `question` with
    /// `answer`; false if it has an answer of its own, or there is no delegate.
    ///
    /// # Safety
    /// `answer` is a function of the types AppKit declares for `question`, which
    /// `types` encodes.
    unsafe fn add_answer(question: &CStr, answer: Imp, types: *const c_char) -> bool {
        let Some(app) = app() else { return false };
        // SAFETY: a plain AppKit message; the class outlives the app, and the rest
        // is the caller's to keep.
        unsafe {
            let delegate: *mut AnyObject = msg_send![app, delegate];
            let Some(delegate) = delegate.as_ref() else { return false };
            let class = std::ptr::from_ref(delegate.class()).cast_mut();
            class_addMethod(class, Sel::register(question), answer, types).as_bool()
        }
    }

    /// Show `menu` (an NSMenu) over the Dock icon's own rows, for as long as dust
    /// runs.
    pub fn set_dock_menu(menu: *mut AnyObject) {
        // SAFETY: `menu` is a live object, kept for good; the method takes an object
        // and returns one.
        let added = unsafe {
            let Some(menu) = Retained::retain(menu) else { return };
            DOCK_MENU.store(Retained::into_raw(menu), Ordering::Relaxed);
            add_answer(c"applicationDockMenu:", std::mem::transmute::<Answer, Imp>(dock_menu), c"@@:@".as_ptr())
        };
        if !added {
            log_warn!("no Dock menu: the application's delegate has its own");
        }
    }

    /// What the system asked dust to open, until [`next_opened`] takes it.
    static OPENED: Mutex<VecDeque<Opened>> = Mutex::new(VecDeque::new());
    /// The window to wake up for it, once there is one.
    static WAKE: OnceLock<egui::Context> = OnceLock::new();

    type Open = extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, *mut AnyObject);

    fn opened(what: Vec<Opened>) {
        log_debug!("asked to open {what:?}");
        OPENED.lock().unwrap_or_else(PoisonError::into_inner).extend(what);
        if let Some(ctx) = WAKE.get() {
            ctx.request_repaint();
        }
    }

    /// `application:openURLs:`, for files.
    extern "C-unwind" fn open_files(_: *mut AnyObject, _: Sel, _: *mut AnyObject, urls: *mut AnyObject) {
        // SAFETY: plain Foundation messages to the array of NSURLs AppKit passes,
        // valid for the call.
        let paths = unsafe {
            let count: usize = msg_send![urls, count];
            (0..count).filter_map(|i| {
                let url: *mut AnyObject = msg_send![urls, objectAtIndex: i];
                let path: Option<Retained<NSString>> = msg_send![url, path];
                path.map(|path| Opened::File(path.to_string().into()))
            })
        };
        opened(paths.collect());
    }

    /// The "get URL" Apple event, for links.
    extern "C-unwind" fn open_link(_: *mut AnyObject, _: Sel, event: *mut AnyObject, _: *mut AnyObject) {
        // SAFETY: plain Foundation messages to the NSAppleEventDescriptor passed,
        // valid for the call; one without a link gives nil, which answers nil.
        let link: Option<Retained<NSString>> = unsafe {
            let direct: *mut AnyObject = msg_send![event, paramDescriptorForKeyword: DIRECT_OBJECT];
            msg_send![direct, stringValue]
        };
        opened(link.map(|link| Opened::Link(link.to_string())).into_iter().collect());
    }

    /// `kInternetEventClass` and `kAEGetURL`, which are the same, and
    /// `keyDirectObject`.
    const GET_URL: u32 = u32::from_be_bytes(*b"GURL");
    const DIRECT_OBJECT: u32 = u32::from_be_bytes(*b"----");

    /// Have the application's delegate take files and links. AppKit gives it files
    /// by the method for them, but links only when the method was there from the
    /// start: their event is asked for by name.
    fn take_files_and_links() {
        const OPEN_LINK: &CStr = c"dustOpenLink:withReply:";
        let types = c"v@:@@".as_ptr();
        // SAFETY: both methods take two objects and return nothing; then plain
        // messages with the types AppKit and Foundation declare. The delegate lives
        // as long as the app.
        let taken = unsafe {
            add_answer(c"application:openURLs:", std::mem::transmute::<Open, Imp>(open_files), types)
                && add_answer(OPEN_LINK, std::mem::transmute::<Open, Imp>(open_link), types)
                && app().zip(AnyClass::get(c"NSAppleEventManager")).is_some_and(|(app, class)| {
                    let delegate: *mut AnyObject = msg_send![app, delegate];
                    let events: *mut AnyObject = msg_send![class, sharedAppleEventManager];
                    let _: () = msg_send![
                        events,
                        setEventHandler: delegate,
                        andSelector: Sel::register(OPEN_LINK),
                        forEventClass: GET_URL,
                        andEventID: GET_URL
                    ];
                    true
                })
        };
        if !taken {
            log_warn!("dust can't take files or links the system opens with it");
        }
    }

    /// Take the files and links the system opens with dust. Call before the event
    /// loop runs: what dust was started to open comes before its window does, when
    /// winit's delegate is there but no code of dust's has run yet.
    pub fn accept_opened() {
        let ready = RcBlock::new(|_: NonNull<AnyObject>| take_files_and_links());
        let Some(class) = AnyClass::get(c"NSNotificationCenter") else { return };
        let name = NSString::from_str("NSApplicationWillFinishLaunchingNotification");
        let nil: *mut AnyObject = std::ptr::null_mut();
        // SAFETY: plain Foundation messages with the types it declares; the center
        // keeps the block, which runs on the thread that posts: the main one.
        unsafe {
            let center: *mut AnyObject = msg_send![class, defaultCenter];
            let _: *mut AnyObject = msg_send![center, addObserverForName: &*name, object: nil, queue: nil, usingBlock: &*ready];
        }
    }

    /// Wake `ctx` when there's something to open.
    pub fn wake_for_opened(ctx: &egui::Context) {
        let _ = WAKE.set(ctx.clone());
    }

    /// The next thing the system asked dust to open.
    pub fn next_opened() -> Option<Opened> {
        OPENED.lock().unwrap_or_else(PoisonError::into_inner).pop_front()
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

    pub fn reduce_motion() -> bool {
        false
    }

    pub fn accept_opened() {}

    pub fn wake_for_opened(_: &eframe::egui::Context) {}

    pub fn next_opened() -> Option<crate::ui::opened::Opened> {
        None
    }
}

#[cfg(not(target_os = "macos"))]
pub use none::*;
