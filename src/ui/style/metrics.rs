//! Layout dimensions shared across views: panel sizes, row heights, artwork sizes.

/// Initial and minimum window size.
pub const WINDOW_SIZE: [f32; 2] = [1180.0, 760.0];
pub const MIN_WINDOW_SIZE: [f32; 2] = [760.0, 480.0];

/// Room for the window's buttons over the content: macOS's traffic lights, or the
/// ones dust draws on Windows (`ui::titlebar`).
pub const TOP_INSET: f32 = if cfg!(any(target_os = "macos", windows)) { 34.0 } else { 14.0 };
/// One of the window buttons drawn on Windows, as wide as the system's; its icon.
pub const WINDOW_BUTTON: f32 = 46.0;
pub const WINDOW_BUTTON_ICON: f32 = 14.0;

// Mini player
pub const MINI_PLAYER_ART: f32 = 52.0;
/// A borderless strip; it can be made narrower or wider, not taller.
pub const MINI_PLAYER_SIZE: [f32; 2] = [480.0, 72.0];
pub const MINI_PLAYER_MIN_WIDTH: f32 = 300.0;
pub const MINI_PLAYER_MAX_WIDTH: f32 = 720.0;
/// Below this width the strip shows only the cover, title, times and play.
pub const MINI_PLAYER_COMPACT: f32 = 400.0;

// Panels
pub const SIDEBAR_WIDTH: f32 = 248.0;
pub const QUEUE_WIDTH: f32 = 340.0;
pub const PLAYER_BAR_HEIGHT: f32 = 84.0;
/// Horizontal padding of the main content area.
pub const CONTENT_MARGIN: i8 = 36;
/// Below this window width the panels narrow (with the right one open), to leave
/// the page room.
pub const COMPACT_WINDOW: f32 = 1280.0;
pub const SIDEBAR_COMPACT: f32 = 212.0;
pub const QUEUE_COMPACT: f32 = 300.0;
pub const CONTENT_MARGIN_COMPACT: i8 = 24;
pub const SEARCH_FIELD: [f32; 2] = [360.0, 38.0];

// Rows
pub const TRACK_ROW: f32 = 52.0;
/// Compact rows: an album's tracks, an artist's popular ones.
pub const ALBUM_ROW: f32 = 40.0;
pub const POPULAR_ROW: f32 = 46.0;
pub const QUEUE_ROW: f32 = 52.0;
pub const SIDEBAR_PLAYLIST_ROW: f32 = 32.0;
pub const NAV_ROW: f32 = 32.0;
pub const ACCOUNT_CARD: f32 = 50.0;

// Artwork (points on screen)
pub const TRACK_ART: f32 = 40.0;
pub const LIST_ART: f32 = 36.0;
/// Playlist artwork in the sidebar.
pub const SIDEBAR_ART: f32 = 18.0;
pub const NOW_PLAYING_ART: f32 = 56.0;
pub const HEADER_ART: f32 = 200.0;
/// A list's artwork when the page is narrow.
pub const HEADER_ART_SMALL: f32 = 140.0;
pub const HOME_CARD: f32 = 168.0;
/// Title and subtitle under a card's artwork.
pub const CARD_TEXT: f32 = 50.0;
pub const GRID_CARD: f32 = 176.0;
pub const LOGO: f32 = 112.0;

// Artwork (pixels requested from the CDN: ~2x the on-screen size for Retina)
pub const THUMB_PX: u32 = 80;
pub const NOW_PLAYING_PX: u32 = 112;
/// The full-screen player's cover, px.
pub const STAGE_PX: u32 = 1000;
pub const HEADER_PX: u32 = 400;
pub const HOME_CARD_PX: u32 = 336;
pub const GRID_CARD_PX: u32 = 352;

/// Corner radii: small and crisp.
pub mod radius {
    /// Thin bars: slider tracks, the equalizer, a card's progress line.
    pub const BAR: u8 = 1;
    /// A slider's knob, a toast's colour stripe.
    pub const KNOB: u8 = 2;
    /// Small thumbnails, tags.
    pub const THUMB: u8 = 4;
    /// The lit segment of a segmented control, small chips on cards.
    pub const SEGMENT: u8 = 5;
    /// Hoverable list rows.
    pub const ROW: u8 = 6;
    /// Artwork cards, collection headers.
    pub const CARD: u8 = 6;
    /// Buttons, fields, menu rows, selected nav items.
    pub const CONTROL: u8 = 8;
    /// Cards in the sidebar and on the home page.
    pub const PANEL: u8 = 10;
    /// Popover menus.
    pub const POPOVER: u8 = 10;
}
