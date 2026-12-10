//! Small vector icons painted with egui shapes. Each takes the icon's square rect.

use eframe::egui::{Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};
use std::f32::consts::{FRAC_PI_2, PI};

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
    /// The Crate: an open box with records in it.
    Crate,
    /// A box with an arrow out of its corner: opens a web page.
    External,
    /// A circle struck through: don't play this.
    Ban,
}

fn p(r: Rect, x: f32, y: f32) -> Pos2 {
    pos2(r.left() + x * r.width(), r.top() + y * r.height())
}

fn arc(center: Pos2, radius: f32, from: f32, to: f32) -> Vec<Pos2> {
    let n = 16;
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

pub fn paint(painter: &Painter, r: Rect, icon: Icon, color: Color32) {
    let w = r.width();
    let stroke = Stroke::new((w * 0.09).max(1.4), color);
    let line = |a: Pos2, b: Pos2| painter.line_segment([a, b], stroke);
    let poly = |pts: Vec<Pos2>| painter.add(Shape::convex_polygon(pts, color, Stroke::NONE));
    match icon {
        Icon::Play => {
            poly(vec![p(r, 0.26, 0.14), p(r, 0.86, 0.5), p(r, 0.26, 0.86)]);
        }
        Icon::Pause => {
            painter.rect_filled(Rect::from_min_max(p(r, 0.22, 0.16), p(r, 0.42, 0.84)), 1.5, color);
            painter.rect_filled(Rect::from_min_max(p(r, 0.58, 0.16), p(r, 0.78, 0.84)), 1.5, color);
        }
        Icon::Prev | Icon::Next => {
            let flip = |x: f32| if icon == Icon::Next { 1.0 - x } else { x };
            painter.rect_filled(Rect::from_two_pos(p(r, flip(0.18), 0.2), p(r, flip(0.28), 0.8)), 1.0, color);
            poly(if icon == Icon::Next {
                vec![p(r, flip(0.86), 0.2), p(r, flip(0.3), 0.5), p(r, flip(0.86), 0.8)]
            } else {
                vec![p(r, 0.3, 0.5), p(r, 0.86, 0.2), p(r, 0.86, 0.8)]
            });
        }
        Icon::Shuffle => {
            line(p(r, 0.12, 0.3), p(r, 0.35, 0.3));
            line(p(r, 0.35, 0.3), p(r, 0.62, 0.7));
            line(p(r, 0.62, 0.7), p(r, 0.86, 0.7));
            line(p(r, 0.12, 0.7), p(r, 0.35, 0.7));
            line(p(r, 0.35, 0.7), p(r, 0.62, 0.3));
            line(p(r, 0.62, 0.3), p(r, 0.86, 0.3));
            for y in [0.3, 0.7] {
                line(p(r, 0.76, y - 0.1), p(r, 0.88, y));
                line(p(r, 0.76, y + 0.1), p(r, 0.88, y));
            }
        }
        Icon::Repeat | Icon::RepeatOne => {
            painter.add(Shape::line(vec![p(r, 0.14, 0.6), p(r, 0.14, 0.32), p(r, 0.84, 0.32)], stroke));
            line(p(r, 0.74, 0.22), p(r, 0.85, 0.32));
            line(p(r, 0.74, 0.42), p(r, 0.85, 0.32));
            painter.add(Shape::line(vec![p(r, 0.86, 0.4), p(r, 0.86, 0.68), p(r, 0.16, 0.68)], stroke));
            line(p(r, 0.26, 0.58), p(r, 0.15, 0.68));
            line(p(r, 0.26, 0.78), p(r, 0.15, 0.68));
            if icon == Icon::RepeatOne {
                let font = eframe::egui::FontId::proportional(w * 0.34);
                painter.text(p(r, 0.5, 0.5), eframe::egui::Align2::CENTER_CENTER, "1", font, color);
            }
        }
        Icon::Volume | Icon::Mute => {
            poly(vec![p(r, 0.12, 0.38), p(r, 0.28, 0.38), p(r, 0.5, 0.18), p(r, 0.5, 0.82), p(r, 0.28, 0.62), p(r, 0.12, 0.62)]);
            if icon == Icon::Mute {
                line(p(r, 0.62, 0.36), p(r, 0.88, 0.64));
                line(p(r, 0.88, 0.36), p(r, 0.62, 0.64));
            } else {
                let c = p(r, 0.5, 0.5);
                painter.add(Shape::line(arc(c, w * 0.18, -0.9, 0.9), stroke));
                painter.add(Shape::line(arc(c, w * 0.34, -0.9, 0.9), stroke));
            }
        }
        Icon::AirPlay => {
            let s = Stroke::new(stroke.width, color);
            painter.add(Shape::line(
                vec![p(r, 0.3, 0.68), p(r, 0.12, 0.68), p(r, 0.12, 0.16), p(r, 0.88, 0.16), p(r, 0.88, 0.68), p(r, 0.7, 0.68)],
                s,
            ));
            poly(vec![p(r, 0.5, 0.56), p(r, 0.76, 0.88), p(r, 0.24, 0.88)]);
        }
        Icon::Computer => {
            painter.rect_stroke(Rect::from_min_max(p(r, 0.18, 0.2), p(r, 0.82, 0.66)), 2.0, stroke, eframe::egui::StrokeKind::Middle);
            line(p(r, 0.06, 0.8), p(r, 0.94, 0.8));
        }
        Icon::Search => {
            painter.circle_stroke(p(r, 0.43, 0.43), w * 0.26, stroke);
            line(p(r, 0.62, 0.62), p(r, 0.86, 0.86));
        }
        Icon::Heart => {
            let rr = w * 0.2;
            painter.circle_filled(p(r, 0.33, 0.38), rr, color);
            painter.circle_filled(p(r, 0.67, 0.38), rr, color);
            poly(vec![p(r, 0.15, 0.46), p(r, 0.85, 0.46), p(r, 0.5, 0.86)]);
        }
        Icon::HeartOutline => {
            // The classic heart curve, scaled into the icon square.
            let pts: Vec<Pos2> = (0..48)
                .map(|i| {
                    let t = i as f32 / 48.0 * 2.0 * PI;
                    let x = 16.0 * t.sin().powi(3);
                    let y = 13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos();
                    p(r, 0.5 + x / 36.0, 0.47 - y / 36.0)
                })
                .collect();
            painter.add(Shape::closed_line(pts, Stroke::new((w * 0.08).max(1.3), color)));
        }
        Icon::Refresh => {
            let c = p(r, 0.5, 0.5);
            painter.add(Shape::line(arc(c, w * 0.32, -FRAC_PI_2 + 0.5, PI * 1.5 - 0.2), stroke));
            let tip = c + vec2((-FRAC_PI_2 + 0.5_f32).cos(), (-FRAC_PI_2 + 0.5_f32).sin()) * w * 0.32;
            poly(vec![tip + vec2(-w * 0.16, -w * 0.08), tip + vec2(w * 0.1, -w * 0.1), tip + vec2(-w * 0.02, w * 0.14)]);
        }
        Icon::Sun => {
            let c = p(r, 0.5, 0.5);
            painter.circle_filled(c, w * 0.17, color);
            for k in 0..8 {
                let a = k as f32 * PI / 4.0;
                let d = vec2(a.cos(), a.sin());
                line(c + d * w * 0.3, c + d * w * 0.42);
            }
        }
        Icon::Moon => {
            let (outer, inner) = crescent(p(r, 0.5, 0.5), w * 0.38);
            fill_between(painter, &outer, &inner, color);
        }
        Icon::Check => {
            painter.add(Shape::line(vec![p(r, 0.18, 0.52), p(r, 0.4, 0.74), p(r, 0.84, 0.28)], stroke));
        }
        Icon::LogOut => {
            let s = Stroke::new(stroke.width, color);
            painter.add(Shape::line(vec![p(r, 0.5, 0.14), p(r, 0.16, 0.14), p(r, 0.16, 0.86), p(r, 0.5, 0.86)], s));
            line(p(r, 0.4, 0.5), p(r, 0.88, 0.5));
            line(p(r, 0.72, 0.34), p(r, 0.88, 0.5));
            line(p(r, 0.72, 0.66), p(r, 0.88, 0.5));
        }
        Icon::Queue => {
            for y in [0.24, 0.44, 0.64] {
                line(p(r, 0.12, y), p(r, 0.62, y));
            }
            line(p(r, 0.12, 0.84), p(r, 0.46, 0.84));
            poly(vec![p(r, 0.66, 0.6), p(r, 0.92, 0.76), p(r, 0.66, 0.92)]);
        }
        Icon::Settings => {
            let c = r.center();
            let s = Stroke::new(stroke.width, color);
            painter.circle_stroke(c, w * 0.26, s);
            painter.circle_stroke(c, w * 0.09, s);
            for i in 0..8 {
                let a = i as f32 * PI / 4.0;
                let d = vec2(a.cos(), a.sin());
                line(c + d * w * 0.3, c + d * w * 0.42);
            }
        }
        Icon::Speaker => {
            let s = Stroke::new(stroke.width * 0.85, color);
            painter.rect_stroke(Rect::from_min_max(p(r, 0.24, 0.1), p(r, 0.76, 0.9)), w * 0.1, s, eframe::egui::StrokeKind::Middle);
            painter.circle_stroke(p(r, 0.5, 0.6), w * 0.14, s);
            painter.circle_filled(p(r, 0.5, 0.28), w * 0.05, color);
        }
        Icon::Streaming => {
            for (x, top) in [(0.14, 0.62), (0.32, 0.4), (0.5, 0.18), (0.68, 0.46), (0.86, 0.3)] {
                painter.rect_filled(Rect::from_min_max(p(r, x - 0.06, top), p(r, x + 0.06, 0.86)), 1.0, color);
            }
        }
        Icon::Server => {
            let s = Stroke::new(stroke.width * 0.85, color);
            for (top, bottom) in [(0.14, 0.46), (0.54, 0.86)] {
                let bay = Rect::from_min_max(p(r, 0.12, top), p(r, 0.88, bottom));
                painter.rect_stroke(bay, w * 0.08, s, eframe::egui::StrokeKind::Middle);
                painter.circle_filled(p(r, 0.26, (top + bottom) / 2.0), w * 0.05, color);
                line(p(r, 0.46, (top + bottom) / 2.0), p(r, 0.74, (top + bottom) / 2.0));
            }
        }
        Icon::Folder => {
            // A folder with its tab at the upper left.
            let outline =
                vec![p(r, 0.1, 0.24), p(r, 0.4, 0.24), p(r, 0.5, 0.34), p(r, 0.9, 0.34), p(r, 0.9, 0.82), p(r, 0.1, 0.82), p(r, 0.1, 0.24)];
            painter.add(Shape::line(outline, Stroke::new(stroke.width, color)));
            line(p(r, 0.1, 0.44), p(r, 0.9, 0.44));
        }
        Icon::Globe => {
            let c = p(r, 0.5, 0.5);
            painter.circle_stroke(c, w * 0.36, stroke);
            line(p(r, 0.14, 0.5), p(r, 0.86, 0.5));
            // A meridian: a narrow ellipse through the poles.
            let meridian: Vec<_> = (0..=24)
                .map(|i| {
                    let t = std::f32::consts::TAU * i as f32 / 24.0;
                    c + vec2(t.cos() * w * 0.15, t.sin() * w * 0.36)
                })
                .collect();
            painter.add(Shape::line(meridian, Stroke::new(stroke.width, color)));
        }
        Icon::Code => {
            line(p(r, 0.34, 0.28), p(r, 0.12, 0.5));
            line(p(r, 0.12, 0.5), p(r, 0.34, 0.72));
            line(p(r, 0.66, 0.28), p(r, 0.88, 0.5));
            line(p(r, 0.88, 0.5), p(r, 0.66, 0.72));
            line(p(r, 0.56, 0.2), p(r, 0.44, 0.8));
        }
        Icon::Document => {
            let outline = vec![p(r, 0.24, 0.1), p(r, 0.6, 0.1), p(r, 0.78, 0.28), p(r, 0.78, 0.9), p(r, 0.24, 0.9), p(r, 0.24, 0.1)];
            painter.add(Shape::line(outline, Stroke::new(stroke.width, color)));
            for y in [0.46, 0.6, 0.74] {
                line(p(r, 0.36, y), p(r, 0.66, y));
            }
        }
        Icon::Timer => {
            let c = p(r, 0.5, 0.56);
            painter.circle_stroke(c, w * 0.34, stroke);
            line(p(r, 0.42, 0.08), p(r, 0.58, 0.08));
            line(p(r, 0.5, 0.08), p(r, 0.5, 0.2));
            line(c, c + vec2(0.0, -w * 0.2));
            line(c, c + vec2(w * 0.14, w * 0.06));
        }
        Icon::Lyrics => {
            let s = Stroke::new(stroke.width, color);
            let (l, t, rt, b) = (0.12, 0.16, 0.88, 0.7);
            // Bubble with a tail at the lower left.
            painter.add(Shape::line(
                vec![p(r, 0.36, b), p(r, rt, b), p(r, rt, t), p(r, l, t), p(r, l, b), p(r, 0.2, b), p(r, 0.2, 0.88), p(r, 0.36, b)],
                s,
            ));
            line(p(r, 0.28, 0.35), p(r, 0.72, 0.35));
            line(p(r, 0.28, 0.51), p(r, 0.58, 0.51));
        }
        Icon::MiniPlayer => {
            let thin = Stroke::new(stroke.width * 0.8, color);
            painter.rect_stroke(Rect::from_min_max(p(r, 0.1, 0.18), p(r, 0.9, 0.82)), 2.0, thin, eframe::egui::StrokeKind::Middle);
            painter.rect_filled(Rect::from_min_max(p(r, 0.48, 0.5), p(r, 0.8, 0.72)), 1.0, color);
        }
        Icon::Expand => {
            let s = Stroke::new(stroke.width, color);
            for (x, y, dx, dy) in [(0.16, 0.16, 1.0, 1.0), (0.84, 0.16, -1.0, 1.0), (0.16, 0.84, 1.0, -1.0), (0.84, 0.84, -1.0, -1.0)] {
                let corner = p(r, x, y);
                painter.add(Shape::line(vec![corner + vec2(0.0, dy * w * 0.24), corner, corner + vec2(dx * w * 0.24, 0.0)], s));
            }
        }
        Icon::Ban => {
            painter.circle_stroke(p(r, 0.5, 0.5), w * 0.36, stroke);
            line(p(r, 0.25, 0.25), p(r, 0.75, 0.75));
        }
        Icon::Close => {
            line(p(r, 0.22, 0.22), p(r, 0.78, 0.78));
            line(p(r, 0.78, 0.22), p(r, 0.22, 0.78));
        }
        Icon::Plus => {
            line(p(r, 0.5, 0.2), p(r, 0.5, 0.8));
            line(p(r, 0.2, 0.5), p(r, 0.8, 0.5));
        }
        Icon::More => {
            for x in [0.2, 0.5, 0.8] {
                painter.circle_filled(p(r, x, 0.5), w * 0.09, color);
            }
        }
        Icon::ChevronLeft | Icon::ChevronRight => {
            let flip = |x: f32| if icon == Icon::ChevronRight { 1.0 - x } else { x };
            let s = Stroke::new(stroke.width * 1.1, color);
            painter.add(Shape::line(vec![p(r, flip(0.62), 0.2), p(r, flip(0.32), 0.5), p(r, flip(0.62), 0.8)], s));
        }
        Icon::Chevrons => {
            let s = Stroke::new(stroke.width, color);
            painter.add(Shape::line(vec![p(r, 0.28, 0.4), p(r, 0.5, 0.2), p(r, 0.72, 0.4)], s));
            painter.add(Shape::line(vec![p(r, 0.28, 0.6), p(r, 0.5, 0.8), p(r, 0.72, 0.6)], s));
        }
        Icon::Crate => {
            line(p(r, 0.1, 0.44), p(r, 0.9, 0.44));
            line(p(r, 0.16, 0.44), p(r, 0.16, 0.86));
            line(p(r, 0.84, 0.44), p(r, 0.84, 0.86));
            line(p(r, 0.16, 0.86), p(r, 0.84, 0.86));
            line(p(r, 0.16, 0.65), p(r, 0.84, 0.65));
            line(p(r, 0.38, 0.14), p(r, 0.38, 0.44));
            line(p(r, 0.58, 0.22), p(r, 0.58, 0.44));
        }
        Icon::External => {
            // The box, open at the top right where the arrow leaves it.
            line(p(r, 0.46, 0.2), p(r, 0.2, 0.2));
            line(p(r, 0.2, 0.2), p(r, 0.2, 0.8));
            line(p(r, 0.2, 0.8), p(r, 0.8, 0.8));
            line(p(r, 0.8, 0.8), p(r, 0.8, 0.54));
            line(p(r, 0.5, 0.5), p(r, 0.84, 0.16));
            line(p(r, 0.58, 0.16), p(r, 0.84, 0.16));
            line(p(r, 0.84, 0.16), p(r, 0.84, 0.42));
        }
        Icon::Note => {
            painter.circle_filled(p(r, 0.36, 0.72), w * 0.13, color);
            line(p(r, 0.47, 0.72), p(r, 0.47, 0.2));
            line(p(r, 0.47, 0.2), p(r, 0.74, 0.28));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
