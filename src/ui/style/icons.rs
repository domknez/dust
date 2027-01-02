//! Small vector icons painted with egui shapes. Each takes the icon's square rect.

use eframe::egui::{Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, Vec2, pos2, vec2};
use std::f32::consts::PI;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    Play,
    Pause,
    Prev,
    Next,
    Shuffle,
    /// Two arrows chasing each other: repeat the queue.
    Repeat,
    /// Repeat with a 1: repeat the current track.
    RepeatOne,
    Volume,
    Mute,
    AirPlay,
    Computer,
    Search,
    Heart,
    /// Heart outline: "not liked yet".
    HeartOutline,
    Refresh,
    Note,
    Sun,
    Moon,
    Check,
    LogOut,
    /// Gear: settings.
    Settings,
    /// A speaker cabinet: outputs in "Play on".
    Speaker,
    /// Stopwatch: the sleep timer.
    Timer,
    Queue,
    /// Speech bubble with text lines: lyrics.
    Lyrics,
    /// Small window over a big one: switch to the mini player.
    MiniPlayer,
    /// Corner brackets: back to the full window.
    Expand,
    Close,
    /// The window's buttons (Windows).
    Minimize,
    Maximize,
    Restore,
    /// Small up/down chevrons: "opens a menu".
    Chevrons,
    /// Add (playlists).
    Plus,
    /// Three dots: more actions.
    More,
    /// Bars of different heights: a streaming service (Deezer as a source).
    Streaming,
    /// Two stacked drive bays: a music server (Navidrome as a source).
    Server,
    /// A folder (local music files).
    Folder,
    /// The world: a website.
    Globe,
    /// `</>`: source code.
    Code,
    /// A page of text: a licence.
    Document,
    /// Back / forward.
    ChevronLeft,
    ChevronRight,
    /// The Crate: a box with a lid, to keep things for later.
    Crate,
    /// A box with an arrow out of its corner: opens a web page.
    External,
    /// A circle struck through: don't play this.
    Ban,
    Home,
    /// Lines with a dot before each: playlists.
    List,
    /// A record: albums.
    Disc,
    /// Head and shoulders: artists, the account.
    Person,
    /// A microphone: podcasts.
    Mic,
    Compass,
    /// A four-pointed star: picked for you.
    Sparkle,
    Calendar,
    /// Waves going out both ways: radio.
    Radio,
    Keyboard,
    /// Four squares: the parts of dust.
    Grid,
    /// An i in a circle: about.
    Info,
    /// Notifications.
    Bell,
    /// Three faders: the equalizer.
    Sliders,
    Phone,
    /// Two sheets, one over the other.
    Copy,
    /// An arrow down into a tray.
    Download,
}

fn p(r: Rect, x: f32, y: f32) -> Pos2 {
    pos2(r.left() + x * r.width(), r.top() + y * r.height())
}

fn arc(center: Pos2, radius: f32, from: f32, to: f32) -> Vec<Pos2> {
    let n = 32;
    (0..=n).map(|i| from + (to - from) * i as f32 / n as f32).map(|a| center + vec2(a.cos(), a.sin()) * radius).collect()
}

/// Crescent: a disc of radius `big` minus a disc offset towards the upper right.
/// Returns its two edges, both running from one horn to the other: the outer arc
/// of the big disc and the inner arc of the bite.
fn crescent(center: Pos2, big: f32) -> (Vec<Pos2>, Vec<Pos2>) {
    let small = big * 0.85;
    let theta = -PI / 4.0; // direction of the bite
    let d = big * 0.55; // distance between the two centres
    let dir = vec2(theta.cos(), theta.sin());
    let bite = center + dir * d;
    // Angles of the horns (where the circles cross), measured from each centre.
    let x = (d * d + big * big - small * small) / (2.0 * d);
    let alpha = (x / big).clamp(-1.0, 1.0).acos();
    let beta = ((x - d) / small).clamp(-1.0, 1.0).acos();
    let outer = arc(center, big, theta + alpha, theta + 2.0 * PI - alpha);
    // The bite's arc on the side facing the big disc's centre (through theta + PI).
    let inner = arc(bite, small, theta + beta, theta + 2.0 * PI - beta);
    (outer, inner)
}

/// The outline of a heart, from the notch round the right side to the tip and back
/// up the left: two round lobes and straight sides that touch them.
fn heart(r: Rect) -> Vec<Pos2> {
    let (lobe, apart, height) = (0.215_f32, 0.185_f32, 0.47_f32);
    // Where the lobes cross, and where the side coming up from the tip touches one.
    let notch = -PI + (apart / lobe).acos();
    let side = height.atan2(-apart) - (lobe / height.hypot(apart)).acos();
    let right = arc(pos2(apart, 0.0), lobe, notch, side);
    let left = right.iter().rev().map(|q| pos2(-q.x, q.y));
    // The notch is on both sides: only once in the outline.
    let outline = right.iter().copied().chain([pos2(0.0, height)]).chain(left.take(right.len() - 1));
    outline.map(|q| p(r, 0.5 + q.x, 0.39 + q.y)).collect()
}

/// `pts` with their corners rounded off, starting `radius` before each corner. An open
/// path keeps its two ends.
fn rounded(pts: &[Pos2], radius: f32, closed: bool) -> Vec<Pos2> {
    const STEPS: usize = 6;
    let n = pts.len();
    let mut out = Vec::with_capacity(n * (STEPS + 1));
    for (i, &corner) in pts.iter().enumerate() {
        if !closed && (i == 0 || i == n - 1) {
            out.push(corner);
            continue;
        }
        let towards = |other: Pos2| {
            let d = other - corner;
            d * (radius / d.length()).min(0.45)
        };
        let (from, to) = (towards(pts[(i + n - 1) % n]), towards(pts[(i + 1) % n]));
        out.extend((0..=STEPS).map(|k| k as f32 / STEPS as f32).map(|t| corner + from * (1.0 - t).powi(2) + to * t.powi(2)));
    }
    out
}

/// Fill the area between two edges with matching point counts (concave shapes
/// egui can't fill as a polygon).
fn fill_between(painter: &Painter, a: &[Pos2], b: &[Pos2], color: Color32) {
    let mut mesh = Mesh::default();
    for (p, q) in a.iter().zip(b) {
        mesh.colored_vertex(*p, color);
        mesh.colored_vertex(*q, color);
    }
    for i in 0..a.len().saturating_sub(1) as u32 {
        let k = i * 2;
        mesh.add_triangle(k, k + 1, k + 2);
        mesh.add_triangle(k + 1, k + 3, k + 2);
    }
    painter.add(Shape::mesh(mesh));
}

/// Icons are mostly seen at 11 to 18 points, so each is a few strokes of one weight,
/// with round ends and room between them.
pub fn paint(painter: &Painter, r: Rect, icon: Icon, color: Color32) {
    let w = r.width();
    let stroke = Stroke::new((w * 0.09).max(1.4), color);
    let dot = |x: f32, y: f32, radius: f32| {
        painter.circle_filled(p(r, x, y), w * radius, color);
    };
    let ring = |x: f32, y: f32, radius: f32| {
        painter.circle_stroke(p(r, x, y), w * radius, stroke);
    };
    // An open line with round ends: a little under half its width, as egui's small discs
    // come out wider than its lines.
    let open = |pts: Vec<Pos2>| {
        for end in [pts[0], pts[pts.len() - 1]] {
            painter.circle_filled(end, stroke.width * 0.42, color);
        }
        painter.add(Shape::line(pts, stroke));
    };
    let at = |pts: &[(f32, f32)]| pts.iter().map(|&(x, y)| p(r, x, y)).collect::<Vec<_>>();
    // Through these points, with a slight round at each corner; `bend` a wider one.
    let line = |pts: &[(f32, f32)]| open(rounded(&at(pts), w * 0.03, false));
    let bend = |pts: &[(f32, f32)], radius: f32| open(rounded(&at(pts), w * radius, false));
    let outline = |pts: &[(f32, f32)], radius: f32| {
        painter.add(Shape::closed_line(rounded(&at(pts), w * radius, true), stroke));
    };
    let frame = |x0: f32, y0: f32, x1: f32, y1: f32| outline(&[(x0, y0), (x1, y0), (x1, y1), (x0, y1)], 0.12);
    // Filled, convex.
    let solid = |pts: &[(f32, f32)]| {
        painter.add(Shape::convex_polygon(rounded(&at(pts), w * 0.06, true), color, Stroke::NONE));
    };
    let block = |x0: f32, y0: f32, x1: f32, y1: f32| {
        painter.rect_filled(Rect::from_min_max(p(r, x0, y0), p(r, x1, y1)), w * 0.05, color);
    };
    match icon {
        Icon::Play => solid(&[(0.24, 0.1), (0.88, 0.5), (0.24, 0.9)]),
        Icon::Pause => {
            block(0.2, 0.15, 0.41, 0.85);
            block(0.59, 0.15, 0.8, 0.85);
        }
        Icon::Prev => {
            block(0.14, 0.18, 0.25, 0.82);
            solid(&[(0.3, 0.5), (0.88, 0.15), (0.88, 0.85)]);
        }
        Icon::Next => {
            block(0.75, 0.18, 0.86, 0.82);
            solid(&[(0.12, 0.15), (0.7, 0.5), (0.12, 0.85)]);
        }
        Icon::Shuffle => {
            // One path passes over the other, which breaks off at the crossing.
            bend(&[(0.08, 0.74), (0.27, 0.74), (0.61, 0.26), (0.9, 0.26)], 0.14);
            bend(&[(0.08, 0.26), (0.27, 0.26), (0.36, 0.38)], 0.1);
            bend(&[(0.52, 0.62), (0.61, 0.74), (0.9, 0.74)], 0.1);
            line(&[(0.77, 0.12), (0.91, 0.26), (0.77, 0.4)]);
            line(&[(0.77, 0.6), (0.91, 0.74), (0.77, 0.88)]);
        }
        Icon::Repeat | Icon::RepeatOne => {
            bend(&[(0.12, 0.47), (0.12, 0.25), (0.88, 0.25)], 0.18);
            line(&[(0.73, 0.1), (0.88, 0.25), (0.73, 0.4)]);
            bend(&[(0.88, 0.53), (0.88, 0.75), (0.12, 0.75)], 0.18);
            line(&[(0.27, 0.6), (0.12, 0.75), (0.27, 0.9)]);
            if icon == Icon::RepeatOne {
                line(&[(0.45, 0.43), (0.52, 0.39), (0.52, 0.61)]);
            }
        }
        Icon::Volume | Icon::Mute => {
            block(0.08, 0.36, 0.32, 0.64);
            solid(&[(0.22, 0.4), (0.5, 0.14), (0.5, 0.86), (0.22, 0.6)]);
            if icon == Icon::Mute {
                line(&[(0.66, 0.38), (0.9, 0.62)]);
                line(&[(0.9, 0.38), (0.66, 0.62)]);
            } else {
                let c = p(r, 0.46, 0.5);
                open(arc(c, w * 0.23, -0.7, 0.7));
                open(arc(c, w * 0.43, -0.8, 0.8));
            }
        }
        Icon::AirPlay => {
            bend(&[(0.2, 0.7), (0.1, 0.7), (0.1, 0.16), (0.9, 0.16), (0.9, 0.7), (0.8, 0.7)], 0.09);
            solid(&[(0.5, 0.52), (0.77, 0.9), (0.23, 0.9)]);
        }
        Icon::Computer => {
            frame(0.17, 0.18, 0.83, 0.64);
            line(&[(0.08, 0.82), (0.92, 0.82)]);
        }
        Icon::Search => {
            ring(0.43, 0.43, 0.29);
            line(&[(0.65, 0.65), (0.87, 0.87)]);
        }
        Icon::Heart | Icon::HeartOutline => {
            let edge = heart(r);
            if icon == Icon::Heart {
                // From the edge in to the middle line, which starts at the notch.
                let around: Vec<Pos2> = edge.iter().chain(&edge[..1]).copied().collect();
                let middle: Vec<Pos2> = around.iter().map(|q| pos2(edge[0].x, q.y.max(edge[0].y))).collect();
                fill_between(painter, &around, &middle, color);
            }
            painter.add(Shape::closed_line(edge, stroke));
        }
        Icon::Refresh => {
            let mut turn = arc(p(r, 0.5, 0.5), w * 0.36, 0.2, PI * 1.75);
            turn.push(p(r, 0.88, 0.36));
            open(turn);
            line(&[(0.88, 0.12), (0.88, 0.36), (0.64, 0.36)]);
        }
        Icon::Sun => {
            dot(0.5, 0.5, 0.18);
            for k in 0..8 {
                let (y, x) = (k as f32 * PI / 4.0).sin_cos();
                line(&[(0.5 + x * 0.33, 0.5 + y * 0.33), (0.5 + x * 0.42, 0.5 + y * 0.42)]);
            }
        }
        Icon::Moon => {
            let (outer, inner) = crescent(p(r, 0.5, 0.5), w * 0.38);
            fill_between(painter, &outer, &inner, color);
            // The fill alone has jagged edges.
            for edge in [outer, inner] {
                painter.add(Shape::line(edge, Stroke::new(w * 0.05, color)));
            }
        }
        Icon::Check => line(&[(0.16, 0.52), (0.4, 0.76), (0.84, 0.28)]),
        Icon::LogOut => {
            bend(&[(0.42, 0.14), (0.14, 0.14), (0.14, 0.86), (0.42, 0.86)], 0.12);
            line(&[(0.4, 0.5), (0.88, 0.5)]);
            line(&[(0.7, 0.32), (0.88, 0.5), (0.7, 0.68)]);
        }
        Icon::Queue => {
            line(&[(0.1, 0.2), (0.9, 0.2)]);
            line(&[(0.1, 0.5), (0.48, 0.5)]);
            line(&[(0.1, 0.8), (0.48, 0.8)]);
            solid(&[(0.63, 0.42), (0.96, 0.65), (0.63, 0.88)]);
        }
        Icon::Settings => {
            let c = r.center();
            let thick = Stroke::new(w * 0.14, color);
            painter.circle_stroke(c, w * 0.23, thick);
            for k in 0..8 {
                let d = Vec2::angled(k as f32 * PI / 4.0) * w;
                painter.line_segment([c + d * 0.27, c + d * 0.44], thick);
            }
        }
        Icon::Speaker => {
            frame(0.2, 0.08, 0.8, 0.92);
            dot(0.5, 0.63, 0.15);
            dot(0.5, 0.3, 0.065);
        }
        Icon::Streaming => {
            for (x, top) in [(0.08, 0.54), (0.315, 0.14), (0.55, 0.38), (0.785, 0.26)] {
                block(x, top, x + 0.135, 0.86);
            }
        }
        Icon::Server => {
            for top in [0.12, 0.57] {
                frame(0.1, top, 0.9, top + 0.31);
                dot(0.28, top + 0.155, 0.06);
            }
        }
        Icon::Folder => outline(&[(0.1, 0.19), (0.39, 0.19), (0.49, 0.32), (0.9, 0.32), (0.9, 0.82), (0.1, 0.82)], 0.08),
        Icon::Globe => {
            ring(0.5, 0.5, 0.4);
            line(&[(0.1, 0.5), (0.9, 0.5)]);
            // A meridian: a narrow ellipse through the poles.
            let meridian = arc(Pos2::ZERO, 1.0, 0.0, 2.0 * PI);
            painter
                .add(Shape::closed_line(meridian[1..].iter().map(|q| p(r, 0.5 + q.x * 0.17, 0.5 + q.y * 0.4)).collect::<Vec<_>>(), stroke));
        }
        Icon::Code => {
            line(&[(0.3, 0.26), (0.08, 0.5), (0.3, 0.74)]);
            line(&[(0.7, 0.26), (0.92, 0.5), (0.7, 0.74)]);
            line(&[(0.57, 0.18), (0.43, 0.82)]);
        }
        Icon::Document => {
            outline(&[(0.18, 0.08), (0.58, 0.08), (0.82, 0.32), (0.82, 0.92), (0.18, 0.92)], 0.08);
            line(&[(0.36, 0.5), (0.64, 0.5)]);
            line(&[(0.36, 0.7), (0.64, 0.7)]);
        }
        Icon::Timer => {
            ring(0.5, 0.57, 0.35);
            line(&[(0.4, 0.06), (0.6, 0.06)]);
            line(&[(0.5, 0.57), (0.63, 0.44)]);
        }
        Icon::Lyrics => {
            // A bubble with its tail at the lower left.
            outline(&[(0.08, 0.12), (0.92, 0.12), (0.92, 0.72), (0.42, 0.72), (0.22, 0.92), (0.22, 0.72), (0.08, 0.72)], 0.08);
            line(&[(0.28, 0.33), (0.72, 0.33)]);
            line(&[(0.28, 0.52), (0.55, 0.52)]);
        }
        Icon::MiniPlayer => {
            frame(0.08, 0.16, 0.92, 0.84);
            block(0.48, 0.48, 0.77, 0.69);
        }
        Icon::Expand => {
            for (x, y) in [(0.14, 0.14), (0.86, 0.14), (0.14, 0.86), (0.86, 0.86)] {
                let inwards = |v: f32| if v < 0.5 { v + 0.24 } else { v - 0.24 };
                bend(&[(x, inwards(y)), (x, y), (inwards(x), y)], 0.1);
            }
        }
        Icon::Ban => {
            ring(0.5, 0.5, 0.38);
            line(&[(0.24, 0.24), (0.76, 0.76)]);
        }
        Icon::Close => {
            line(&[(0.22, 0.22), (0.78, 0.78)]);
            line(&[(0.78, 0.22), (0.22, 0.78)]);
        }
        Icon::Minimize => line(&[(0.18, 0.5), (0.82, 0.5)]),
        Icon::Maximize => line(&[(0.2, 0.2), (0.8, 0.2), (0.8, 0.8), (0.2, 0.8), (0.2, 0.2)]),
        // A window with another's corner behind it.
        Icon::Restore => {
            line(&[(0.18, 0.36), (0.64, 0.36), (0.64, 0.82), (0.18, 0.82), (0.18, 0.36)]);
            line(&[(0.36, 0.36), (0.36, 0.18), (0.82, 0.18), (0.82, 0.64), (0.64, 0.64)]);
        }
        Icon::Plus => {
            line(&[(0.5, 0.17), (0.5, 0.83)]);
            line(&[(0.17, 0.5), (0.83, 0.5)]);
        }
        Icon::More => {
            for x in [0.17, 0.5, 0.83] {
                dot(x, 0.5, 0.095);
            }
        }
        Icon::ChevronLeft => line(&[(0.62, 0.2), (0.32, 0.5), (0.62, 0.8)]),
        Icon::ChevronRight => line(&[(0.38, 0.2), (0.68, 0.5), (0.38, 0.8)]),
        Icon::Chevrons => {
            line(&[(0.27, 0.38), (0.5, 0.15), (0.73, 0.38)]);
            line(&[(0.27, 0.62), (0.5, 0.85), (0.73, 0.62)]);
        }
        Icon::Crate => {
            // A box with its lid on and a handle.
            outline(&[(0.08, 0.13), (0.92, 0.13), (0.92, 0.37), (0.08, 0.37)], 0.06);
            bend(&[(0.16, 0.37), (0.16, 0.87), (0.84, 0.87), (0.84, 0.37)], 0.1);
            line(&[(0.39, 0.59), (0.61, 0.59)]);
        }
        Icon::External => {
            // The box, open at the top right where the arrow leaves it.
            bend(&[(0.42, 0.2), (0.14, 0.2), (0.14, 0.86), (0.8, 0.86), (0.8, 0.58)], 0.1);
            line(&[(0.48, 0.52), (0.88, 0.12)]);
            line(&[(0.6, 0.12), (0.88, 0.12), (0.88, 0.4)]);
        }
        Icon::Home => {
            outline(&[(0.5, 0.1), (0.89, 0.43), (0.89, 0.89), (0.11, 0.89), (0.11, 0.43)], 0.07);
            line(&[(0.5, 0.64), (0.5, 0.86)]);
        }
        Icon::List => {
            for y in [0.2, 0.5, 0.8] {
                dot(0.13, y, 0.07);
                line(&[(0.36, y), (0.9, y)]);
            }
        }
        Icon::Disc => {
            ring(0.5, 0.5, 0.4);
            dot(0.5, 0.5, 0.12);
        }
        Icon::Person => {
            ring(0.5, 0.29, 0.19);
            open(arc(p(r, 0.5, 0.91), w * 0.35, PI, 2.0 * PI));
        }
        Icon::Mic => {
            frame(0.34, 0.07, 0.66, 0.59);
            open(arc(p(r, 0.5, 0.45), w * 0.33, 0.0, PI));
            line(&[(0.5, 0.78), (0.5, 0.93)]);
        }
        Icon::Compass => {
            ring(0.5, 0.5, 0.4);
            solid(&[(0.69, 0.31), (0.57, 0.57), (0.31, 0.69), (0.43, 0.43)]);
        }
        Icon::Sparkle => {
            outline(&[(0.5, 0.06), (0.62, 0.38), (0.94, 0.5), (0.62, 0.62), (0.5, 0.94), (0.38, 0.62), (0.06, 0.5), (0.38, 0.38)], 0.05)
        }
        Icon::Calendar => {
            frame(0.12, 0.18, 0.88, 0.89);
            line(&[(0.14, 0.43), (0.86, 0.43)]);
            line(&[(0.34, 0.08), (0.34, 0.25)]);
            line(&[(0.66, 0.08), (0.66, 0.25)]);
        }
        Icon::Radio => {
            dot(0.5, 0.5, 0.1);
            for side in [0.0, PI] {
                open(arc(r.center(), w * 0.25, side - 0.8, side + 0.8));
                open(arc(r.center(), w * 0.44, side - 0.8, side + 0.8));
            }
        }
        Icon::Keyboard => {
            frame(0.06, 0.2, 0.94, 0.8);
            for x in [0.27, 0.5, 0.73] {
                dot(x, 0.42, 0.055);
            }
            line(&[(0.34, 0.61), (0.66, 0.61)]);
        }
        Icon::Grid => {
            for (x, y) in [(0.11, 0.11), (0.58, 0.11), (0.11, 0.58), (0.58, 0.58)] {
                frame(x, y, x + 0.31, y + 0.31);
            }
        }
        Icon::Bell => {
            outline(&[(0.5, 0.1), (0.76, 0.24), (0.78, 0.55), (0.9, 0.74), (0.1, 0.74), (0.22, 0.55), (0.24, 0.24)], 0.12);
            line(&[(0.42, 0.91), (0.58, 0.91)]);
        }
        Icon::Sliders => {
            for (x, y) in [(0.2, 0.64), (0.5, 0.32), (0.8, 0.56)] {
                line(&[(x, 0.1), (x, 0.9)]);
                dot(x, y, 0.11);
            }
        }
        Icon::Phone => {
            frame(0.24, 0.06, 0.76, 0.94);
            line(&[(0.44, 0.78), (0.56, 0.78)]);
        }
        Icon::Copy => {
            frame(0.34, 0.34, 0.9, 0.9);
            bend(&[(0.2, 0.66), (0.1, 0.66), (0.1, 0.1), (0.66, 0.1), (0.66, 0.2)], 0.1);
        }
        Icon::Download => {
            line(&[(0.5, 0.1), (0.5, 0.62)]);
            line(&[(0.28, 0.42), (0.5, 0.64), (0.72, 0.42)]);
            line(&[(0.12, 0.7), (0.12, 0.89), (0.88, 0.89), (0.88, 0.7)]);
        }
        Icon::Info => {
            ring(0.5, 0.5, 0.4);
            line(&[(0.5, 0.48), (0.5, 0.7)]);
            dot(0.5, 0.3, 0.06);
        }
        Icon::Note => {
            dot(0.25, 0.77, 0.15);
            dot(0.73, 0.69, 0.15);
            line(&[(0.355, 0.77), (0.355, 0.2), (0.835, 0.12), (0.835, 0.69)]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heart_outline_never_doubles_back() {
        // A turn close to 180° is drawn as a long spike out of the line.
        let edge = heart(Rect::from_min_size(Pos2::ZERO, vec2(16.0, 16.0)));
        let n = edge.len();
        for i in 0..n {
            let (before, at, after) = (edge[(i + n - 1) % n], edge[i], edge[(i + 1) % n]);
            assert!((at - before).length() > 0.05, "points {i} and the one before coincide");
            assert!((at - before).normalized().dot((after - at).normalized()) > -0.5, "a spike at point {i}");
        }
    }

    #[test]
    fn rounded_paths_keep_their_ends_and_cut_corners() {
        let corner = [pos2(0.0, 0.0), pos2(10.0, 0.0), pos2(10.0, 10.0)];
        let open = rounded(&corner, 2.0, false);
        assert_eq!((open[0], open[open.len() - 1]), (corner[0], corner[2]));
        assert!(!open.contains(&corner[1]));
        assert!(rounded(&corner, 2.0, true).iter().all(|q| !corner.contains(q)));
        // A radius longer than the sides still stays within them.
        assert!(rounded(&corner, 99.0, false).iter().all(|q| (0.0..=10.0).contains(&q.x) && (0.0..=10.0).contains(&q.y)));
    }

    #[test]
    fn crescent_edges_meet_at_the_horns() {
        let c = pos2(0.0, 0.0);
        let (outer, inner) = crescent(c, 10.0);
        assert_eq!(outer.len(), inner.len());
        for (a, b) in [(outer[0], inner[0]), (*outer.last().unwrap(), *inner.last().unwrap())] {
            assert!((a - b).length() < 0.01, "horns {a:?} and {b:?} don't meet");
        }
        // The inner edge stays inside the disc: it's the bite, not its far side.
        assert!(inner.iter().all(|p| (*p - c).length() <= 10.01));
        // The lit part faces away from the bite (lower left).
        let mid = outer[outer.len() / 2];
        assert!(mid.x < 0.0 && mid.y > 0.0);
    }
}
