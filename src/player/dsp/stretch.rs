//! Playing faster or slower without changing the pitch (podcasts at 1.5×), by
//! WSOLA: the audio is cut into short overlapping frames taken further apart (or
//! closer together) than they're laid down, each shifted a little to where it
//! lines up best with the one before, and blended into it.

/// A frame's length, frames (about 23 ms).
const FRAME: usize = 1024;
/// How far apart frames are laid down: half a frame, so their windows add up to 1.
const HOP: usize = FRAME / 2;
/// How far a frame may shift to line up (about 6 ms).
const SEEK: usize = 256;
/// Every how many frames the line-up compares, to keep it cheap.
const STRIDE: usize = 4;

/// The time-stretcher over interleaved stereo i16.
pub struct Stretcher {
    speed: f64,
    /// Input not yet behind us, stereo; `start` is the input frame its first is.
    input: Vec<f32>,
    start: usize,
    /// Input frames taken in so far.
    taken: usize,
    /// Where the next frame would be taken from, unshifted (input frames).
    next: f64,
    /// Where the last frame was taken from, once there is one.
    last: Option<usize>,
    /// The second half of the last frame, windowed, waiting for the next to blend
    /// into (stereo).
    tail: Vec<f32>,
    window: Vec<f32>,
}

impl Stretcher {
    pub fn new(speed: f64) -> Stretcher {
        let window = (0..FRAME).map(|i| (0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / FRAME as f64).cos()) as f32).collect();
        Stretcher { speed, input: Vec::new(), start: 0, taken: 0, next: 0.0, last: None, tail: vec![0.0; HOP * 2], window }
    }

    pub fn speed(&self) -> f64 {
        self.speed
    }

    /// Change speed from here on.
    pub fn set_speed(&mut self, speed: f64) {
        self.speed = speed;
    }

    /// Input taken in but not played out yet, in input frames: how far what comes
    /// out lags behind what went in.
    pub fn held(&self) -> usize {
        self.taken.saturating_sub(self.next as usize)
    }

    /// Forget everything (a seek, or a new track).
    pub fn reset(&mut self) {
        *self = Stretcher::new(self.speed);
    }

    /// The input has ended: put out what's held (the last frame's tail blending
    /// into the rest, as it is), and start afresh.
    pub fn finish(&mut self, out: &mut Vec<i16>) {
        let from = ((self.next as usize).max(self.start) - self.start) * 2;
        let rest = self.input.get(from..).unwrap_or_default();
        for i in 0..HOP {
            for ch in 0..2 {
                let raw = rest.get(i * 2 + ch).map_or(0.0, |x| x * self.window[i]);
                out.push((self.tail[i * 2 + ch] + raw).round().clamp(f32::from(i16::MIN), f32::from(i16::MAX)) as i16);
            }
        }
        out.extend(rest.iter().skip(HOP * 2).map(|&x| x as i16));
        self.reset();
    }

    /// Take in `samples` and replace them with what's ready to play.
    pub fn process(&mut self, samples: &mut Vec<i16>) {
        self.input.extend(samples.iter().map(|&s| f32::from(s)));
        self.taken += samples.len() / 2;
        samples.clear();
        let advance = HOP as f64 * self.speed;
        loop {
            let ideal = self.next as usize;
            // The frame that would naturally follow the last one: what to line up with.
            let natural = self.last.map(|l| l + HOP);
            let lowest = ideal.saturating_sub(SEEK).max(self.start);
            let needed = (ideal + SEEK + FRAME).max(natural.map_or(0, |n| n + FRAME));
            if self.start + self.input.len() / 2 < needed {
                break;
            }
            let at = match natural {
                Some(n) if n >= self.start => self.best_match(n, lowest, ideal + SEEK),
                _ => ideal.max(self.start),
            };
            // Lay the frame down: its first half blends into the last one's tail.
            let from = (at - self.start) * 2;
            for i in 0..HOP {
                let w = self.window[i];
                for ch in 0..2 {
                    let x = self.tail[i * 2 + ch] + self.input[from + i * 2 + ch] * w;
                    samples.push(x.round().clamp(f32::from(i16::MIN), f32::from(i16::MAX)) as i16);
                }
            }
            for i in 0..HOP {
                let w = self.window[HOP + i];
                for ch in 0..2 {
                    self.tail[i * 2 + ch] = self.input[from + (HOP + i) * 2 + ch] * w;
                }
            }
            self.last = Some(at);
            self.next += advance;
            // Drop input nothing will look at again.
            let keep_from = (self.next as usize).saturating_sub(SEEK).min(at + HOP).max(self.start);
            self.input.drain(..(keep_from - self.start) * 2);
            self.start = keep_from;
        }
    }

    /// Of the frames starting from `lowest` to `highest`, the one whose start looks
    /// most like the input at `natural` (by cross-correlation of the mono mix).
    fn best_match(&self, natural: usize, lowest: usize, highest: usize) -> usize {
        let mono = |frame: usize| {
            let i = (frame - self.start) * 2;
            self.input[i] + self.input[i + 1]
        };
        let mut best = (f32::MIN, lowest);
        for at in lowest..=highest {
            let score: f32 = (0..HOP).step_by(STRIDE).map(|i| mono(natural + i) * mono(at + i)).sum();
            if score > best.0 {
                best = (score, at);
            }
        }
        best.1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::output::RATE;

    fn sine(secs: f64, freq: f64) -> Vec<i16> {
        let frames = (secs * f64::from(RATE)) as usize;
        (0..frames)
            .flat_map(|i| {
                let x = (8000.0 * (2.0 * std::f64::consts::PI * freq * i as f64 / f64::from(RATE)).sin()) as i16;
                [x, x]
            })
            .collect()
    }

    /// Run `input` through in packets the size a decoder gives.
    fn stretch(input: &[i16], speed: f64) -> Vec<i16> {
        let mut s = Stretcher::new(speed);
        let mut out = Vec::new();
        for packet in input.chunks(1152 * 2) {
            let mut p = packet.to_vec();
            s.process(&mut p);
            out.extend(p);
        }
        out
    }

    /// Upward zero crossings per second of the left channel.
    fn pitch(samples: &[i16]) -> f64 {
        let left: Vec<i16> = samples.iter().step_by(2).copied().collect();
        // Skip the fade in at the start.
        let left = &left[FRAME..];
        let ups = left.windows(2).filter(|w| w[0] < 0 && w[1] >= 0).count();
        ups as f64 / (left.len() as f64 / f64::from(RATE))
    }

    #[test]
    fn faster_is_shorter_at_the_same_pitch() {
        let input = sine(4.0, 440.0);
        for speed in [0.75, 1.5, 2.0] {
            let out = stretch(&input, speed);
            let expected = input.len() as f64 / speed;
            assert!((out.len() as f64 - expected).abs() < expected * 0.03, "{speed}: {} vs {expected}", out.len());
            assert!((pitch(&out) - 440.0).abs() < 5.0, "{speed}: {} Hz", pitch(&out));
        }
    }

    #[test]
    fn what_is_held_back_is_counted_and_reset_forgets_it() {
        let mut s = Stretcher::new(1.5);
        let mut packet = sine(0.5, 300.0);
        let frames = packet.len() / 2;
        s.process(&mut packet);
        let out = packet.len() / 2;
        assert!(s.held() > 0 && s.held() < FRAME * 3, "{}", s.held());
        assert!(((frames - s.held()) as f64 / 1.5 - out as f64).abs() < 2.0, "what came out stands for what went in less what's held");
        let mut rest = Vec::new();
        s.finish(&mut rest);
        assert!(rest.len() / 2 >= HOP, "the end comes out");
        assert_eq!(s.held(), 0, "and nothing is held after");
        assert_eq!(s.speed(), 1.5);
    }
}
