//! Colours: "Graphite". A near-black charcoal dark and a soft warm-grey light, both
//! deliberately avoiding pure black and pure white, with one accent the listener
//! picks (lime unless they pick another).

use eframe::egui::{self, Color32};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: Color32,
    pub sidebar: Color32,
    pub bar: Color32,
    /// Cards, fields and other raised areas.
    pub surface: Color32,
    pub hover: Color32,
    /// Hairlines between areas.
    pub line: Color32,
    /// Outlines of secondary buttons and fields.
    pub border: Color32,
    pub text: Color32,
    pub dim: Color32,
    pub faint: Color32,
    /// Accent for text, icons and strokes.
    pub accent: Color32,
    /// Accent as a fill (primary buttons, tags), with `on_accent` on top.
    pub accent_fill: Color32,
    pub on_accent: Color32,
    pub danger: Color32,
    /// Hover/pressed fills for secondary buttons.
    pub raised: Color32,
    pub pressed: Color32,
    /// Tile for the Loved collection, which has no artwork.
    pub tile_loved: Color32,
    /// Veil drawn over artwork on hover.
    pub veil: Color32,
}

impl Palette {
    /// The accent fill under the pointer: a little lighter.
    pub fn accent_hover(&self) -> Color32 {
        self.accent_fill.lerp_to_gamma(Color32::WHITE, 0.3)
    }
}

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// The lime of the dark theme, also the fill of primary buttons in both.
const LIME: Color32 = rgb(0xc6, 0xf3, 0x6b);
/// Text on lime.
const ON_LIME: Color32 = rgb(0x1a, 0x1f, 0x0a);

const DARK: Palette = Palette {
    bg: rgb(0x16, 0x17, 0x18),
    sidebar: rgb(0x13, 0x14, 0x15),
    bar: rgb(0x13, 0x14, 0x15),
    surface: rgb(0x1c, 0x1d, 0x1f),
    hover: rgb(0x1f, 0x20, 0x22),
    line: rgb(0x2a, 0x2c, 0x2f),
    border: rgb(0x34, 0x36, 0x3a),
    text: rgb(0xe6, 0xe6, 0xe3),
    dim: rgb(0x9c, 0x9e, 0xa3),
    faint: rgb(0x75, 0x78, 0x80),
    accent: LIME,
    accent_fill: LIME,
    on_accent: ON_LIME,
    danger: rgb(0xf2, 0x70, 0x4c),
    raised: rgb(0x2a, 0x2c, 0x2f),
    pressed: rgb(0x3a, 0x3c, 0x40),
    tile_loved: rgb(0x5b, 0x4b, 0xc9),
    veil: Color32::from_black_alpha(70),
};

const LIGHT: Palette = Palette {
    bg: rgb(0xec, 0xec, 0xe8),
    sidebar: rgb(0xe4, 0xe4, 0xdf),
    bar: rgb(0xe4, 0xe4, 0xdf),
    surface: rgb(0xf3, 0xf3, 0xef),
    hover: rgb(0xe2, 0xe2, 0xdd),
    line: rgb(0xd3, 0xd3, 0xcd),
    border: rgb(0xc4, 0xc4, 0xbd),
    text: rgb(0x1c, 0x1d, 0x1f),
    dim: rgb(0x5e, 0x60, 0x64),
    faint: rgb(0x85, 0x87, 0x8b),
    // Olive for text and icons on the grey (5:1); buttons keep the lime fill.
    accent: rgb(0x4c, 0x6a, 0x0a),
    accent_fill: LIME,
    on_accent: ON_LIME,
    danger: rgb(0xc2, 0x41, 0x2a),
    raised: rgb(0xda, 0xda, 0xd4),
    pressed: rgb(0xcf, 0xcf, 0xc8),
    tile_loved: rgb(0x6f, 0x5f, 0xd6),
    veil: Color32::from_black_alpha(40),
};

/// The colour that marks what's playing, what's picked and the main buttons.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Accent {
    Lime,
    Mint,
    Sky,
    Violet,
    Rose,
    Amber,
}

/// An accent in one theme: for text, icons and strokes; as a fill; and text on the fill.
struct Tint {
    accent: Color32,
    fill: Color32,
    on_fill: Color32,
}

/// An accent for the dark theme: one colour for strokes and fills alike.
const fn bright(fill: Color32, on_fill: Color32) -> Tint {
    Tint { accent: fill, fill, on_fill }
}

/// An accent for the light theme: a deeper shade for text and icons on the grey
/// (at least 4.5:1), the bright fill for buttons.
const fn deep(accent: Color32, fill: Color32, on_fill: Color32) -> Tint {
    Tint { accent, fill, on_fill }
}

impl Accent {
    pub const ALL: [Accent; 6] = [Accent::Lime, Accent::Mint, Accent::Sky, Accent::Violet, Accent::Rose, Accent::Amber];

    pub fn label(self) -> &'static str {
        match self {
            Accent::Lime => "Lime",
            Accent::Mint => "Mint",
            Accent::Sky => "Sky",
            Accent::Violet => "Violet",
            Accent::Rose => "Rose",
            Accent::Amber => "Amber",
        }
    }

    /// Stable key for the settings file.
    pub fn key(self) -> &'static str {
        match self {
            Accent::Lime => "lime",
            Accent::Mint => "mint",
            Accent::Sky => "sky",
            Accent::Violet => "violet",
            Accent::Rose => "rose",
            Accent::Amber => "amber",
        }
    }

    pub fn from_key(k: &str) -> Option<Accent> {
        Accent::ALL.into_iter().find(|a| a.key() == k)
    }

    /// The accent in the dark theme and in the light one.
    const fn tints(self) -> (Tint, Tint) {
        let (fill, on_fill, deeper) = match self {
            Accent::Lime => (LIME, ON_LIME, rgb(0x4c, 0x6a, 0x0a)),
            Accent::Mint => (rgb(0x6e, 0xe7, 0xc2), rgb(0x0b, 0x2a, 0x21), rgb(0x0b, 0x6b, 0x54)),
            Accent::Sky => (rgb(0x7c, 0xc4, 0xff), rgb(0x0b, 0x1f, 0x33), rgb(0x1a, 0x5c, 0x99)),
            Accent::Violet => (rgb(0xb9, 0xa2, 0xff), rgb(0x1e, 0x14, 0x42), rgb(0x5b, 0x3f, 0xc4)),
            Accent::Rose => (rgb(0xff, 0x8f, 0xb1), rgb(0x3a, 0x0d, 0x1c), rgb(0xa1, 0x26, 0x4f)),
            Accent::Amber => (rgb(0xff, 0xc8, 0x61), rgb(0x2e, 0x1f, 0x00), rgb(0x80, 0x53, 0x00)),
        };
        (bright(fill, on_fill), deep(deeper, fill, on_fill))
    }

    /// The fill and the text on it, as CSS (`#rrggbb`), for the remote's pages.
    pub fn css(self) -> (String, String) {
        let (dark, _) = self.tints();
        let hex = |c: Color32| format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b());
        (hex(dark.fill), hex(dark.on_fill))
    }
}

const fn tinted(base: Palette, tint: Tint) -> Palette {
    Palette { accent: tint.accent, accent_fill: tint.fill, on_accent: tint.on_fill, ..base }
}

/// Dark and light, in each accent.
const fn themes(accent: Accent) -> [Palette; 2] {
    let (dark, light) = accent.tints();
    [tinted(DARK, dark), tinted(LIGHT, light)]
}

static PALETTES: [[Palette; 2]; 6] =
    [themes(Accent::Lime), themes(Accent::Mint), themes(Accent::Sky), themes(Accent::Violet), themes(Accent::Rose), themes(Accent::Amber)];

static IS_DARK: AtomicBool = AtomicBool::new(true);
/// The accent's place in [`Accent::ALL`].
static ACCENT: AtomicU8 = AtomicU8::new(0);

/// The active palette.
pub fn colors() -> &'static Palette {
    &PALETTES[usize::from(ACCENT.load(Ordering::Relaxed))][usize::from(!is_dark())]
}

/// The accent in use.
pub fn accent() -> Accent {
    Accent::ALL[usize::from(ACCENT.load(Ordering::Relaxed))]
}

/// The accent `accent` in the theme shown now, as a fill (for its swatch).
pub fn accent_fill(accent: Accent) -> Color32 {
    let (dark, light) = accent.tints();
    if is_dark() { dark.fill } else { light.fill }
}

pub(super) fn set_accent(accent: Accent) {
    let at = Accent::ALL.iter().position(|a| *a == accent).unwrap_or(0);
    ACCENT.store(at as u8, Ordering::Relaxed);
}

pub fn is_dark() -> bool {
    IS_DARK.load(Ordering::Relaxed)
}

pub(super) fn set_dark(dark: bool) {
    IS_DARK.store(dark, Ordering::Relaxed);
}

/// The listener's appearance preference.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Appearance {
    System,
    Dark,
    Light,
}

impl Appearance {
    pub const ALL: [Appearance; 3] = [Appearance::System, Appearance::Dark, Appearance::Light];

    pub fn label(self) -> &'static str {
        match self {
            Appearance::System => "System",
            Appearance::Dark => "Dark",
            Appearance::Light => "Light",
        }
    }

    /// Stable key for the settings file.
    pub fn key(self) -> &'static str {
        match self {
            Appearance::System => "system",
            Appearance::Dark => "dark",
            Appearance::Light => "light",
        }
    }

    pub fn from_key(k: &str) -> Option<Appearance> {
        Appearance::ALL.into_iter().find(|m| m.key() == k)
    }

    /// Whether this preference currently means dark.
    pub fn is_dark(self, ctx: &egui::Context) -> bool {
        match self {
            Appearance::Dark => true,
            Appearance::Light => false,
            Appearance::System => ctx.system_theme() != Some(egui::Theme::Light),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// WCAG contrast ratio of two colours.
    fn contrast(a: Color32, b: Color32) -> f32 {
        let lum = |c: Color32| {
            let ch = |v: u8| {
                let v = f32::from(v) / 255.0;
                if v <= 0.039_28 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * ch(c.r()) + 0.7152 * ch(c.g()) + 0.0722 * ch(c.b())
        };
        let (hi, lo) = (lum(a).max(lum(b)), lum(a).min(lum(b)));
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn every_accent_reads_well_in_both_themes() {
        for (accent, [dark, light]) in Accent::ALL.into_iter().zip(&PALETTES) {
            for (theme, p) in [("dark", dark), ("light", light)] {
                assert!(contrast(p.accent, p.bg) >= 4.5, "{accent:?} text on the {theme} background");
                assert!(contrast(p.on_accent, p.accent_fill) >= 7.0, "{accent:?} text on its fill ({theme})");
            }
            assert_eq!(Accent::from_key(accent.key()), Some(accent));
        }
        assert_eq!(Accent::Lime.css(), ("#c6f36b".into(), "#1a1f0a".into()), "the remote's pages are written in lime");
    }
}
