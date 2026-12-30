//! The window's title bar (how the window is made, in `ui::run`).
//!
//! On Windows dust draws its own over the content, with [`show`]: a strip that moves
//! the window, and its three buttons. The system still snaps, shadows and animates
//! the window; what it no longer does without a frame of its own, resizing at the
//! edges, is in [`start`].
//!
//! On macOS it's see-through, under the content, with the traffic lights over the
//! sidebar. Coming back from borderless (the mini player) or out of full screen, winit
//! gives the window a plain title bar of its own; [`keep_under_content`] puts it
//! back the way it was.

use super::style::icons::{self, Icon};
use super::style::{colors, metrics};
use super::widgets;
use eframe::egui::{self, Color32, CornerRadius, Rect, Sense, Ui, Vec2, ViewportCommand, pos2, vec2};

/// Whether dust draws the title bar, in place of the system's.
pub const OWN: bool = cfg!(windows);

/// Draw the title bar (where it's dust's [`OWN`]). Call before anything else is drawn,
/// so that whatever is over it wins the pointer. `resizable`: the window can be maximized.
pub fn show(ui: &mut Ui, resizable: bool) {
    let ctx = ui.ctx().clone();
    let maximized = ctx.input(|i| i.viewport().maximized == Some(true));
    let window = ctx.content_rect();
    let bar = Rect::from_min_size(window.min, vec2(window.width(), metrics::TOP_INSET));
    // Not focusable, as it's no control.
    let strip = ui.interact(bar, ui.scope_id().with("title-bar"), Sense::CLICK | Sense::DRAG);
    if resizable && strip.double_clicked() {
        ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
    } else if strip.drag_started_by(egui::PointerButton::Primary) {
        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
    }
    // Over dialogs too, which would otherwise keep the window from being closed.
    egui::Area::new(egui::Id::unique("window-buttons"))
        .order(egui::Order::Tooltip)
        .fixed_pos(pos2(window.right() - if resizable { 3.0 } else { 2.0 } * metrics::WINDOW_BUTTON, window.top()))
        .fade_in(false)
        .show(&ctx, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            ui.horizontal(|ui| {
                if window_button(ui, Icon::Minimize, "Minimize") {
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                }
                let (icon, hint) = if maximized { (Icon::Restore, "Restore") } else { (Icon::Maximize, "Maximize") };
                if resizable && window_button(ui, icon, hint) {
                    ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
                }
                if window_button(ui, Icon::Close, "Close") {
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            });
        });
}

/// One of the window's buttons; whether it was clicked. Like the system's, it can't
/// be reached with Tab.
fn window_button(ui: &mut Ui, icon: Icon, hint: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(metrics::WINDOW_BUTTON, metrics::TOP_INSET), Sense::CLICK);
    widgets::button_named(&resp, "");
    let p = colors();
    let color = match (resp.hovered(), icon) {
        (false, _) => p.dim,
        (true, Icon::Close) => {
            ui.painter().rect_filled(rect, CornerRadius::ZERO, p.danger);
            Color32::WHITE
        }
        (true, _) => {
            ui.painter().rect_filled(rect, CornerRadius::ZERO, p.raised);
            p.text
        }
    };
    icons::paint(ui.painter(), Rect::from_center_size(rect.center(), Vec2::splat(metrics::WINDOW_BUTTON_ICON)), icon, color);
    resp.on_hover_text(hint).clicked()
}

/// Which edges of a `width` × `height` window the point is on, `band` deep: -1 for
/// left or top, 1 for right or bottom, 0 for neither. Corners reach further along
/// the edges, to be easier to grab.
#[cfg_attr(not(windows), allow(dead_code))]
fn edges(x: i32, y: i32, width: i32, height: i32, band: i32) -> (i32, i32) {
    let side = |at: i32, len: i32, band: i32| i32::from(at >= len - band) - i32::from(at < band);
    match (side(x, width, band), side(y, height, band)) {
        (0, 0) => (0, 0),
        (0, v) => (side(x, width, 3 * band), v),
        (h, _) => (h, side(y, height, 3 * band)),
    }
}

/// Nothing to do away from Windows.
#[cfg(not(windows))]
pub fn start(_: &eframe::CreationContext<'_>) {}

#[cfg(windows)]
pub use win::start;

#[cfg(windows)]
mod win {
    use super::super::style::metrics;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows::Win32::UI::HiDpi::GetDpiForWindow;
    use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_STYLE, GetWindowLongW, GetWindowRect, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCLIENT, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT,
        HTTOPRIGHT, IsZoomed, WM_NCCALCSIZE, WM_NCDESTROY, WM_NCHITTEST, WS_CAPTION, WS_THICKFRAME,
    };

    /// The id the message handler is registered under (the taskbar buttons' is 1).
    const SUBCLASS: usize = 2;
    /// How deep the edges that resize the window are, in points.
    const BAND: i32 = 5;

    /// Watch the window's messages for what its missing frame no longer does.
    pub fn start(cc: &eframe::CreationContext<'_>) {
        let Some(hwnd) = super::super::now_playing::window_handle(cc) else { return };
        // SAFETY: called on the UI thread, which owns the window.
        if !unsafe { SetWindowSubclass(HWND(hwnd), Some(on_message), SUBCLASS, 0) }.as_bool() {
            log_warn!("the window can't be resized at its edges: its messages can't be watched");
        }
    }

    unsafe extern "system" fn on_message(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, _: usize, _: usize) -> LRESULT {
        // Full screen (winit takes the caption's style off then): all of the window is
        // content. winit would keep a line free for the shadow, or, coming from a
        // maximized window, the taskbar's room.
        if msg == WM_NCCALCSIZE && wparam.0 != 0 && style(hwnd) & WS_CAPTION.0 != WS_CAPTION.0 {
            return LRESULT(0);
        }
        if msg == WM_NCDESTROY {
            // SAFETY: the handler `start` registered, on its window.
            let _ = unsafe { RemoveWindowSubclass(hwnd, Some(on_message), SUBCLASS) };
        }
        // SAFETY: the message as it came, passed on.
        let result = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
        if msg == WM_NCHITTEST && result.0 == HTCLIENT as isize { LRESULT(hit(hwnd, lparam) as isize) } else { result }
    }

    fn style(hwnd: HWND) -> u32 {
        // SAFETY: only reads the window's style.
        unsafe { GetWindowLongW(hwnd, GWL_STYLE) as u32 }
    }

    /// What of the window the pointer is on: an edge to resize it at, or its content.
    fn hit(hwnd: HWND, at: LPARAM) -> u32 {
        let mut window = RECT::default();
        // SAFETY: only reads the window's state and place, into `window`.
        let (dpi, fixed) = unsafe {
            let fixed = style(hwnd) & WS_THICKFRAME.0 == 0 || IsZoomed(hwnd).as_bool() || GetWindowRect(hwnd, &mut window).is_err();
            (GetDpiForWindow(hwnd) as i32, fixed)
        };
        if fixed {
            return HTCLIENT;
        }
        // Signed: a screen left of or above the main one has negative coordinates.
        let (x, y) = (i32::from(at.0 as i16) - window.left, i32::from((at.0 >> 16) as i16) - window.top);
        let (width, height) = (window.right - window.left, window.bottom - window.top);
        let (h, mut v) = super::edges(x, y, width, height, BAND * dpi / 96);
        // The mini player, lower than the full window can be, only gets wider.
        if height * 96 < metrics::MINI_PLAYER_SIZE[1] as i32 * 2 * dpi {
            v = 0;
        }
        match (h, v) {
            (-1, -1) => HTTOPLEFT,
            (0, -1) => HTTOP,
            (1, -1) => HTTOPRIGHT,
            (-1, 0) => HTLEFT,
            (1, 0) => HTRIGHT,
            (-1, 1) => HTBOTTOMLEFT,
            (0, 1) => HTBOTTOM,
            (1, 1) => HTBOTTOMRIGHT,
            _ => HTCLIENT,
        }
    }
}

/// Put the title bar back under the content if it isn't there (cheap when it is:
/// one look at the window's style). Call from the UI thread with the full window
/// showing, not borderless or full screen.
#[cfg(target_os = "macos")]
pub fn keep_under_content() {
    use objc2::msg_send;
    use objc2::runtime::{AnyObject, Bool};

    /// `NSWindowStyleMask`'s titled and full-size content view bits.
    const TITLED: usize = 1;
    const FULL_SIZE_CONTENT_VIEW: usize = 1 << 15;
    /// `NSWindowTitleHidden`.
    const TITLE_HIDDEN: isize = 1;

    let Some(window) = super::appkit::window() else { return };
    // SAFETY: plain AppKit messages to dust's window, on the main thread (the UI's),
    // with the types AppKit declares.
    unsafe {
        let mask: usize = msg_send![window, styleMask];
        if mask & TITLED == 0 || mask & FULL_SIZE_CONTENT_VIEW != 0 {
            return;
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

#[cfg(not(target_os = "macos"))]
pub fn keep_under_content() {}

#[cfg(test)]
mod tests {
    use super::{edges, show};
    use crate::ui::style::metrics;
    use eframe::egui::{self, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, ViewportCommand, pos2};

    /// What the title bar of a 1000 × 600 window asks for when `at` is clicked `clicks` times.
    fn clicked(at: Pos2, clicks: usize) -> Vec<ViewportCommand> {
        let ctx = egui::Context::default();
        let mut asked = Vec::new();
        let mut frame = |events: Vec<Event>| {
            let input =
                RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, [1000.0, 600.0].into())), events, ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| show(ui, true));
            out.textures_delta.clear();
            asked.extend(out.viewport_output.into_values().flat_map(|v| v.commands));
        };
        // The buttons' area is measured first, then shown.
        frame(Vec::new());
        frame(vec![Event::PointerMoved(at)]);
        for pressed in [true, false].repeat(clicks) {
            frame(vec![Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }]);
        }
        // egui's own, at the start.
        asked.retain(|c| !matches!(c, ViewportCommand::SetTheme(_)));
        asked
    }

    #[test]
    fn the_buttons_and_a_double_click_work_the_window() {
        let button = |from_right: f32| pos2(1000.0 - (from_right - 0.5) * metrics::WINDOW_BUTTON, 10.0);
        assert_eq!(clicked(button(1.0), 1), [ViewportCommand::Close]);
        assert_eq!(clicked(button(2.0), 1), [ViewportCommand::Maximized(true)]);
        assert_eq!(clicked(button(3.0), 1), [ViewportCommand::Minimized(true)]);
        assert_eq!(clicked(pos2(300.0, 10.0), 2), [ViewportCommand::Maximized(true)]);
        assert_eq!(clicked(pos2(300.0, 10.0), 1), []);
        assert_eq!(clicked(pos2(300.0, 60.0), 2), [], "below the title bar");
    }

    #[test]
    fn edges_and_corners_resize_and_the_middle_does_not() {
        let at = |x, y| edges(x, y, 1000, 600, 5);
        assert_eq!(at(500, 300), (0, 0));
        assert_eq!((at(0, 300), at(4, 300), at(5, 300)), ((-1, 0), (-1, 0), (0, 0)));
        assert_eq!((at(999, 300), at(995, 300), at(994, 300)), ((1, 0), (1, 0), (0, 0)));
        assert_eq!((at(500, 0), at(500, 599)), ((0, -1), (0, 1)));
        assert_eq!((at(0, 0), at(999, 599)), ((-1, -1), (1, 1)));
        assert_eq!((at(12, 0), at(999, 590)), ((-1, -1), (1, 1)), "corners reach along the edges");
    }
}
