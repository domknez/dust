//! The window's title bar on macOS: see-through, under the content, with the
//! traffic lights over the sidebar (how the window is made, in `ui::run`).
//! Coming back from borderless (the mini player) or out of full screen, winit
//! gives the window a plain title bar of its own; [`keep_under_content`] puts it
//! back the way it was.

/// Put the title bar back under the content if it isn't there (cheap when it is:
/// one look at the window's style). Call from the UI thread with the full window
/// showing, not borderless or full screen.
#[cfg(target_os = "macos")]
pub fn keep_under_content() {
    use objc2::msg_send;
    use objc2::runtime::{AnyClass, AnyObject, Bool};

    /// `NSWindowStyleMask`'s titled and full-size content view bits.
    const TITLED: usize = 1;
    const FULL_SIZE_CONTENT_VIEW: usize = 1 << 15;
    /// `NSWindowTitleHidden`.
    const TITLE_HIDDEN: isize = 1;

    let (Some(app_class), Some(winit_window)) = (AnyClass::get(c"NSApplication"), AnyClass::get(c"WinitWindow")) else { return };
    // SAFETY: plain AppKit messages to the shared application and its windows, on
    // the main thread (the UI's), with the types AppKit declares.
    unsafe {
        let app: *mut AnyObject = msg_send![app_class, sharedApplication];
        if app.is_null() {
            return;
        }
        let windows: *mut AnyObject = msg_send![app, windows];
        if windows.is_null() {
            return;
        }
        let count: usize = msg_send![windows, count];
        for i in 0..count {
            let window: *mut AnyObject = msg_send![windows, objectAtIndex: i];
            // dust's own window only, not a file dialog.
            let ours: Bool = msg_send![window, isKindOfClass: winit_window];
            if !ours.as_bool() {
                continue;
            }
            let mask: usize = msg_send![window, styleMask];
            if mask & TITLED == 0 || mask & FULL_SIZE_CONTENT_VIEW != 0 {
                continue;
            }
            let _: () = msg_send![window, setStyleMask: mask | FULL_SIZE_CONTENT_VIEW];
            let _: () = msg_send![window, setTitlebarAppearsTransparent: Bool::YES];
            let _: () = msg_send![window, setTitleVisibility: TITLE_HIDDEN];
            // As winit does after a style change: keys keep going to the view.
            let view: *mut AnyObject = msg_send![window, contentView];
            let _: Bool = msg_send![window, makeFirstResponder: view];
            log_debug!("title bar back under the content");
        }
    }
}

#[cfg(not(target_os = "macos"))]
pub fn keep_under_content() {}
