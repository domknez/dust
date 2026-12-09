//! Windows' taskbar: previous, play/pause and next buttons under the window's
//! thumbnail, like a media player's. The glyphs are drawn here (shape coverage,
//! anti-aliased) in the colour the taskbar's theme calls for.

use crate::player::{State, Status};

/// The glyphs on the thumbnail buttons.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Glyph {
    Previous,
    Play,
    Pause,
    Next,
}

/// The shapes a glyph is made of, on a 16 × 16 grid.
enum Shape {
    /// Corners, in any order.
    Triangle([(f32, f32); 3]),
    /// Left, top, right, bottom.
    Rect(f32, f32, f32, f32),
}

impl Glyph {
    fn shapes(self) -> Vec<Shape> {
        let next = [Shape::Triangle([(3.0, 3.0), (10.5, 8.0), (3.0, 13.0)]), Shape::Rect(11.0, 3.0, 13.0, 13.0)];
        match self {
            Glyph::Play => vec![Shape::Triangle([(5.0, 3.0), (13.0, 8.0), (5.0, 13.0)])],
            Glyph::Pause => vec![Shape::Rect(4.0, 3.0, 7.0, 13.0), Shape::Rect(9.0, 3.0, 12.0, 13.0)],
            Glyph::Next => next.into(),
            Glyph::Previous => next.into_iter().map(Shape::mirrored).collect(),
        }
    }
}

impl Shape {
    fn contains(&self, x: f32, y: f32) -> bool {
        match *self {
            Shape::Rect(l, t, r, b) => (l..r).contains(&x) && (t..b).contains(&y),
            Shape::Triangle([a, b, c]) => {
                let side = |(x1, y1): (f32, f32), (x2, y2): (f32, f32)| (x2 - x1) * (y - y1) - (y2 - y1) * (x - x1);
                let (d1, d2, d3) = (side(a, b), side(b, c), side(c, a));
                let negative = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
                let positive = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
                !(negative && positive)
            }
        }
    }

    /// Flipped left to right.
    fn mirrored(self) -> Shape {
        let flip = |(x, y): (f32, f32)| (16.0 - x, y);
        match self {
            Shape::Triangle([a, b, c]) => Shape::Triangle([flip(a), flip(b), flip(c)]),
            Shape::Rect(l, t, r, b) => Shape::Rect(16.0 - r, t, 16.0 - l, b),
        }
    }
}

/// Samples per pixel side when working out how much of a pixel a glyph covers.
const SAMPLES: usize = 4;

/// `glyph` as `size` × `size` BGRA pixels, top row first: `rgb` where the glyph is,
/// its edges partly see-through, transparent elsewhere (straight alpha, as icons have).
pub fn glyph_pixels(glyph: Glyph, size: usize, rgb: [u8; 3]) -> Vec<u8> {
    let shapes = glyph.shapes();
    let scale = 16.0 / size as f32;
    let mut out = Vec::with_capacity(size * size * 4);
    for py in 0..size {
        for px in 0..size {
            let mut covered = 0;
            for sy in 0..SAMPLES {
                for sx in 0..SAMPLES {
                    let x = (px as f32 + (sx as f32 + 0.5) / SAMPLES as f32) * scale;
                    let y = (py as f32 + (sy as f32 + 0.5) / SAMPLES as f32) * scale;
                    if shapes.iter().any(|s| s.contains(x, y)) {
                        covered += 1;
                    }
                }
            }
            let alpha = (covered * 255 / (SAMPLES * SAMPLES)) as u8;
            let [r, g, b] = if alpha == 0 { [0; 3] } else { rgb };
            out.extend_from_slice(&[b, g, r, alpha]);
        }
    }
    out
}

/// What the buttons show: playing (so the middle one pauses), and whether there is
/// a track for previous and next to move from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Buttons {
    pub playing: bool,
    pub has_track: bool,
}

impl Buttons {
    pub fn of(st: &Status) -> Self {
        // Loading counts as playing, so the button doesn't flicker between tracks.
        Self { playing: matches!(st.state, State::Playing | State::Loading), has_track: st.track.is_some() }
    }
}

#[cfg(windows)]
pub use win::Taskbar;

/// Nothing to do away from Windows.
#[cfg(not(windows))]
pub struct Taskbar;

#[cfg(not(windows))]
impl Taskbar {
    pub fn start(_: &eframe::CreationContext<'_>, _: crate::player::PlayerHandle) -> Option<Self> {
        None
    }

    pub fn update(&mut self, _: &Status) {}
}

#[cfg(windows)]
mod win {
    use super::{Buttons, Glyph, glyph_pixels};
    use crate::player::{Cmd, PlayerHandle, Status};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS, DeleteObject,
    };
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx};
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
    use windows::Win32::UI::Shell::{
        DefSubclassProc, ITaskbarList3, RemoveWindowSubclass, SetWindowSubclass, THB_FLAGS, THB_ICON, THB_TOOLTIP, THBF_DISABLED,
        THBF_ENABLED, THBN_CLICKED, THUMBBUTTON, TaskbarList,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        ChangeWindowMessageFilterEx, CreateIconIndirect, DestroyIcon, HICON, ICONINFO, MSGFLT_ALLOW, RegisterWindowMessageW, SM_CXSMICON,
        WM_COMMAND, WM_NCDESTROY, WM_SETTINGCHANGE,
    };
    use windows::core::w;

    /// The buttons' ids, as clicks report them.
    const PREVIOUS: u32 = 1;
    const TOGGLE: u32 = 2;
    const NEXT: u32 = 3;
    /// The id dust's message handler is registered under.
    const SUBCLASS: usize = 1;
    /// Putting the buttons on failed for a reason other than "no taskbar button yet":
    /// try again this much later, this many times.
    const RETRY: Duration = Duration::from_secs(5);
    const RETRIES: u32 = 5;

    /// What the window's message handler shares with the UI thread.
    struct Shared {
        player: PlayerHandle,
        ctx: eframe::egui::Context,
        /// The taskbar made the window's button (at the start, or after Explorer
        /// restarted): the buttons go on it.
        add: AtomicBool,
        /// A system setting changed; the theme, and with it the glyphs' colour, may have.
        restyle: AtomicBool,
        /// The "TaskbarButtonCreated" message's number.
        created: u32,
    }

    pub struct Taskbar {
        hwnd: HWND,
        shared: &'static Shared,
        list: Option<ITaskbarList3>,
        icons: Option<Icons>,
        /// What the buttons show, once they are on.
        shown: Option<Buttons>,
        /// When to try putting the buttons on again, and how many tries are left.
        retry_at: Option<Instant>,
        retries: u32,
    }

    impl Taskbar {
        pub fn start(cc: &eframe::CreationContext<'_>, player: PlayerHandle) -> Option<Self> {
            let hwnd = HWND(super::super::now_playing::window_handle(cc)?);
            // SAFETY: plain Win32 calls on the UI thread, which owns `hwnd`; `shared`
            // is leaked, so it outlives the window and its message handler.
            unsafe {
                // winit has COM set up for drag and drop already; this only makes sure.
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                let created = RegisterWindowMessageW(w!("TaskbarButtonCreated"));
                let shared: &'static Shared = Box::leak(Box::new(Shared {
                    player,
                    ctx: cc.egui_ctx.clone(),
                    add: AtomicBool::new(true),
                    restyle: AtomicBool::new(false),
                    created,
                }));
                if !SetWindowSubclass(hwnd, Some(on_message), SUBCLASS, shared as *const Shared as usize).as_bool() {
                    log_warn!("taskbar buttons unavailable: the window's messages can't be watched");
                    return None;
                }
                // Run as administrator, dust would otherwise not hear from Explorer, which isn't.
                for msg in [created, WM_COMMAND] {
                    if let Err(e) = ChangeWindowMessageFilterEx(hwnd, msg, MSGFLT_ALLOW, None) {
                        log_debug!("taskbar message filter: {e}");
                    }
                }
                Some(Self { hwnd, shared, list: None, icons: None, shown: None, retry_at: None, retries: RETRIES })
            }
        }

        /// Keep the buttons in step with the player; cheap when nothing changed.
        pub fn update(&mut self, st: &Status) {
            let want = Buttons::of(st);
            let mut restyled = false;
            if self.shared.restyle.swap(false, Ordering::Relaxed) {
                let dark = glyph_colour() == DARK_GLYPH;
                if self.icons.as_ref().is_some_and(|icons| icons.dark != dark) {
                    self.icons = None;
                    restyled = true;
                }
            }
            let retry = self.retry_at.is_some_and(|at| Instant::now() >= at);
            if self.shared.add.swap(false, Ordering::Relaxed) || retry {
                // A new taskbar button (shown again, or Explorer restarted) has no
                // buttons yet, and wants a new list.
                self.retry_at = None;
                self.list = None;
                self.shown = None;
                if self.put_on(want) {
                    self.retries = RETRIES;
                } else if self.retries > 0 {
                    self.retries -= 1;
                    self.retry_at = Some(Instant::now() + RETRY);
                    self.shared.ctx.request_repaint_after(RETRY);
                }
            } else if self.shown.is_some_and(|shown| restyled || shown != want) {
                self.put_on(want);
            }
        }

        /// Show `want` on the buttons, adding them if they aren't on yet; whether that worked.
        fn put_on(&mut self, want: Buttons) -> bool {
            let Some(list) = self.list() else { return false };
            if self.icons.is_none() {
                self.icons = Icons::new(self.hwnd);
            }
            let Some(icons) = &self.icons else { return false };
            let buttons = buttons(icons, want);
            // SAFETY: `hwnd` is the window, `buttons` hold live icons.
            let done = unsafe {
                // Adding works once per taskbar button; after that, buttons are updated.
                match self.shown {
                    None => list.ThumbBarAddButtons(self.hwnd, &buttons).or_else(|_| list.ThumbBarUpdateButtons(self.hwnd, &buttons)),
                    Some(_) => list.ThumbBarUpdateButtons(self.hwnd, &buttons).or_else(|_| list.ThumbBarAddButtons(self.hwnd, &buttons)),
                }
            };
            match &done {
                Ok(()) => self.shown = Some(want),
                // Before the window has its taskbar button; "TaskbarButtonCreated" comes then.
                Err(e) => log_debug!("taskbar buttons: {e}"),
            }
            done.is_ok()
        }

        fn list(&mut self) -> Option<ITaskbarList3> {
            if self.list.is_none() {
                // SAFETY: COM is set up on this thread (`start`).
                let list = unsafe {
                    CoCreateInstance::<_, ITaskbarList3>(&TaskbarList, None, CLSCTX_INPROC_SERVER)
                        .and_then(|list| list.HrInit().map(|()| list))
                };
                self.list = list.inspect_err(|e| log_warn!("taskbar buttons unavailable: {e}")).ok();
            }
            self.list.clone()
        }
    }

    fn buttons(icons: &Icons, want: Buttons) -> [THUMBBUTTON; 3] {
        let button = |id, icon, tip: &str, enabled: bool| {
            let mut sz_tip = [0u16; 260];
            for (slot, unit) in sz_tip.iter_mut().zip(tip.encode_utf16()) {
                *slot = unit;
            }
            THUMBBUTTON {
                dwMask: THB_ICON | THB_TOOLTIP | THB_FLAGS,
                iId: id,
                hIcon: icon,
                szTip: sz_tip,
                dwFlags: if enabled { THBF_ENABLED } else { THBF_DISABLED },
                ..Default::default()
            }
        };
        let (toggle, tip) = if want.playing { (icons.pause, "Pause") } else { (icons.play, "Play") };
        [
            button(PREVIOUS, icons.previous, "Previous", want.has_track),
            button(TOGGLE, toggle, tip, want.has_track),
            button(NEXT, icons.next, "Next", want.has_track),
        ]
    }

    /// The window's messages, before winit's: button clicks, the taskbar button
    /// being made, theme changes.
    unsafe extern "system" fn on_message(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, _: usize, shared: usize) -> LRESULT {
        // SAFETY: `shared` is the leaked `Shared` that `start` passed.
        let shared = unsafe { &*(shared as *const Shared) };
        if msg == WM_COMMAND && (wparam.0 >> 16) as u32 & 0xffff == THBN_CLICKED {
            let cmd = match wparam.0 as u32 & 0xffff {
                PREVIOUS => Some(("previous", Cmd::Prev)),
                TOGGLE => Some(("play/pause", Cmd::Toggle)),
                NEXT => Some(("next", Cmd::Next)),
                _ => None,
            };
            if let Some((name, cmd)) = cmd {
                log_debug!("taskbar button: {name}");
                shared.player.send(cmd);
                return LRESULT(0);
            }
        } else if msg == shared.created {
            shared.add.store(true, Ordering::Relaxed);
            shared.ctx.request_repaint();
        } else if msg == WM_SETTINGCHANGE {
            shared.restyle.store(true, Ordering::Relaxed);
            shared.ctx.request_repaint();
        } else if msg == WM_NCDESTROY {
            // SAFETY: the handler `start` registered, on its window.
            let _ = unsafe { RemoveWindowSubclass(hwnd, Some(on_message), SUBCLASS) };
        }
        // SAFETY: the message as it came, passed on.
        unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
    }

    const LIGHT_GLYPH: [u8; 3] = [0xf2, 0xf2, 0xf2];
    const DARK_GLYPH: [u8; 3] = [0x1e, 0x1e, 0x1e];

    /// Light glyphs on the dark taskbar, dark ones on the light taskbar.
    fn glyph_colour() -> [u8; 3] {
        let mut light = 0u32;
        let mut size = std::mem::size_of::<u32>() as u32;
        // SAFETY: reads one DWORD into `light`, whose size `size` gives.
        let read = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
                w!("SystemUsesLightTheme"),
                RRF_RT_REG_DWORD,
                None,
                Some(&mut light as *mut u32 as *mut _),
                Some(&mut size),
            )
        };
        if read.is_ok() && light == 1 { DARK_GLYPH } else { LIGHT_GLYPH }
    }

    struct Icons {
        previous: HICON,
        play: HICON,
        pause: HICON,
        next: HICON,
        /// Drawn dark, for the light taskbar.
        dark: bool,
    }

    impl Icons {
        fn new(hwnd: HWND) -> Option<Self> {
            let colour = glyph_colour();
            // SAFETY: `hwnd` is the window.
            let size = unsafe { GetSystemMetricsForDpi(SM_CXSMICON, GetDpiForWindow(hwnd)) };
            let size = usize::try_from(size).ok().filter(|s| (8..=128).contains(s)).unwrap_or(16);
            let made: Vec<HICON> = [Glyph::Previous, Glyph::Play, Glyph::Pause, Glyph::Next]
                .into_iter()
                .map_while(|glyph| make_icon(&glyph_pixels(glyph, size, colour), size))
                .collect();
            let &[previous, play, pause, next] = made.as_slice() else {
                for icon in made {
                    // SAFETY: just made by `make_icon`, on no button.
                    let _ = unsafe { DestroyIcon(icon) };
                }
                return None;
            };
            Some(Self { previous, play, pause, next, dark: colour == DARK_GLYPH })
        }
    }

    impl Drop for Icons {
        fn drop(&mut self) {
            for icon in [self.previous, self.play, self.pause, self.next] {
                // SAFETY: made by `make_icon`, no longer on any button once replaced.
                let _ = unsafe { DestroyIcon(icon) };
            }
        }
    }

    /// An icon from `size` × `size` BGRA pixels, top row first.
    fn make_icon(pixels: &[u8], size: usize) -> Option<HICON> {
        let side = i32::try_from(size).ok()?;
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: side,
                // Negative: top row first.
                biHeight: -side,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: the section has room for `size` × `size` 32-bit pixels, which is
        // what `pixels` holds; the bitmaps are freed once the icon has copied them.
        unsafe {
            let mut bits = std::ptr::null_mut();
            let colour = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
            std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast::<u8>(), pixels.len().min(size * size * 4));
            // The alpha channel says what shows; the mask, all clear (rows padded to
            // 16 bits), lets it.
            let mask_bits = vec![0u8; size.div_ceil(16) * 2 * size];
            let mask = CreateBitmap(side, side, 1, 1, Some(mask_bits.as_ptr().cast()));
            let icon = CreateIconIndirect(&ICONINFO { fIcon: true.into(), hbmMask: mask, hbmColor: colour, ..Default::default() });
            let _ = DeleteObject(colour.into());
            let _ = DeleteObject(mask.into());
            icon.inspect_err(|e| log_debug!("taskbar icon: {e}")).ok()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alpha(pixels: &[u8], size: usize, x: usize, y: usize) -> u8 {
        pixels[(y * size + x) * 4 + 3]
    }

    #[test]
    fn glyphs_cover_their_shape_and_leave_the_rest_clear() {
        let size = 16;
        let play = glyph_pixels(Glyph::Play, size, [255, 255, 255]);
        assert_eq!(play.len(), size * size * 4);
        assert_eq!(alpha(&play, size, 7, 8), 255, "inside the triangle");
        assert_eq!(alpha(&play, size, 1, 1), 0, "the corner");
        assert_eq!(alpha(&play, size, 14, 3), 0, "right of the triangle's top");
        let pause = glyph_pixels(Glyph::Pause, size, [255, 255, 255]);
        assert_eq!(alpha(&pause, size, 5, 8), 255);
        assert_eq!(alpha(&pause, size, 8, 8), 0, "the gap between the bars");
    }

    #[test]
    fn previous_is_next_mirrored() {
        let size = 20;
        let next = glyph_pixels(Glyph::Next, size, [10, 20, 30]);
        let previous = glyph_pixels(Glyph::Previous, size, [10, 20, 30]);
        for y in 0..size {
            for x in 0..size {
                assert_eq!(alpha(&next, size, x, y), alpha(&previous, size, size - 1 - x, y), "({x}, {y})");
            }
        }
    }

    #[test]
    fn glyphs_are_bgra_in_the_given_colour_with_soft_edges() {
        let size = 24;
        let pixels = glyph_pixels(Glyph::Play, size, [10, 20, 30]);
        let inside = (12 * size + 10) * 4;
        assert_eq!(&pixels[inside..inside + 4], &[30, 20, 10, 255]);
        let partial = (0..size * size).map(|i| pixels[i * 4 + 3]).filter(|a| *a != 0 && *a != 255).count();
        assert!(partial > 0, "the slanted edges are anti-aliased");
    }

    #[test]
    fn buttons_follow_the_player() {
        let mut st = Status::default();
        assert_eq!(Buttons::of(&st), Buttons { playing: false, has_track: false });
        st.state = State::Loading;
        st.track = Some(crate::model::Track::test(1));
        assert_eq!(Buttons::of(&st), Buttons { playing: true, has_track: true });
        st.state = State::Paused;
        assert!(!Buttons::of(&st).playing);
    }
}
