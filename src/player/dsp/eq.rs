//! A five-band equalizer: a low shelf, three peaks and a high shelf (the Audio EQ
//! Cookbook's biquads), with the overall level lowered by the biggest boost so a
//! boosted band doesn't clip.

use crate::output::RATE;
use std::f64::consts::PI;

/// The bands' centre (shelf corner) frequencies, Hz.
pub const BANDS: [f32; 5] = [60.0, 250.0, 1000.0, 4000.0, 12000.0];
/// How far a band goes up or down, dB.
pub const RANGE: f32 = 12.0;
/// Each band's gain, dB.
pub type Gains = [f32; 5];

/// How wide the peaks are.
const Q: f64 = 1.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Shape {
    LowShelf,
    Peak,
    HighShelf,
}

/// One band's filter coefficients, normalised (a0 = 1).
#[derive(Clone, Copy, Debug, Default)]
struct Coeffs {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
}

impl Coeffs {
    fn new(shape: Shape, freq: f32, db: f32) -> Coeffs {
        let a = 10f64.powf(f64::from(db) / 40.0);
        let w0 = 2.0 * PI * f64::from(freq) / f64::from(RATE);
        let (sin, cos) = w0.sin_cos();
        let [b0, b1, b2, a0, a1, a2] = match shape {
            Shape::Peak => {
                let alpha = sin / (2.0 * Q);
                [1.0 + alpha * a, -2.0 * cos, 1.0 - alpha * a, 1.0 + alpha / a, -2.0 * cos, 1.0 - alpha / a]
            }
            Shape::LowShelf | Shape::HighShelf => {
                // Shelf slope 1: as steep as it goes without a bump.
                let k = 2.0 * a.sqrt() * sin / 2.0 * std::f64::consts::SQRT_2;
                let (p, m) = (a + 1.0, a - 1.0);
                if shape == Shape::LowShelf {
                    [
                        a * (p - m * cos + k),
                        2.0 * a * (m - p * cos),
                        a * (p - m * cos - k),
                        p + m * cos + k,
                        -2.0 * (m + p * cos),
                        p + m * cos - k,
                    ]
                } else {
                    [
                        a * (p + m * cos + k),
                        -2.0 * a * (m + p * cos),
                        a * (p + m * cos - k),
                        p - m * cos + k,
                        2.0 * (m - p * cos),
                        p - m * cos - k,
                    ]
                }
            }
        };
        Coeffs { b0: b0 / a0, b1: b1 / a0, b2: b2 / a0, a1: a1 / a0, a2: a2 / a0 }
    }
}

/// A biquad's memory for one channel (transposed direct form II).
#[derive(Clone, Copy, Debug, Default)]
struct State {
    z1: f64,
    z2: f64,
}

impl State {
    fn run(&mut self, c: &Coeffs, x: f64) -> f64 {
        let y = c.b0 * x + self.z1;
        self.z1 = c.b1 * x - c.a1 * y + self.z2;
        self.z2 = c.b2 * x - c.a2 * y;
        y
    }
}

/// The equalizer over interleaved stereo; flat (and skipped) until given gains.
#[derive(Debug, Default)]
pub struct Equalizer {
    /// The bands that aren't flat (with which band each is), with each channel's
    /// memory.
    bands: Vec<(Coeffs, usize, [State; 2])>,
    /// The level before the bands: down by the biggest boost.
    preamp: f64,
}

impl Equalizer {
    pub fn set(&mut self, gains: Gains) {
        let shape = |i: usize| match i {
            0 => Shape::LowShelf,
            4 => Shape::HighShelf,
            _ => Shape::Peak,
        };
        // A band that stays keeps its memory: changing a gain while music plays
        // doesn't click.
        let mut before: Vec<(usize, [State; 2])> = self.bands.iter().map(|(_, i, states)| (*i, *states)).collect();
        self.bands = gains
            .iter()
            .enumerate()
            .filter(|&(_, &db)| db.abs() >= 0.05)
            .map(|(i, &db)| {
                let states = before.iter().position(|(b, _)| *b == i).map_or([State::default(); 2], |k| before.swap_remove(k).1);
                (Coeffs::new(shape(i), BANDS[i], db.clamp(-RANGE, RANGE)), i, states)
            })
            .collect();
        let boost = gains.iter().fold(0.0f32, |m, &g| m.max(g.min(RANGE)));
        self.preamp = 10f64.powf(-f64::from(boost) / 20.0);
    }

    /// Back to flat.
    pub fn clear(&mut self) {
        self.bands.clear();
    }

    /// Forget the audio heard so far (after a seek or a new track that cuts in).
    pub fn reset(&mut self) {
        for (_, _, states) in &mut self.bands {
            *states = [State::default(); 2];
        }
    }

    pub fn process(&mut self, samples: &mut [i16]) {
        if self.bands.is_empty() {
            return;
        }
        for frame in samples.chunks_exact_mut(2) {
            for (ch, sample) in frame.iter_mut().enumerate() {
                let mut x = f64::from(*sample) * self.preamp;
                for (c, _, states) in &mut self.bands {
                    x = states[ch].run(c, x);
                }
                *sample = x.round().clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i16;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A second of a stereo sine at `freq`, at a quarter of full scale.
    fn sine(freq: f32) -> Vec<i16> {
        (0..RATE as usize)
            .flat_map(|i| {
                let x = (8192.0 * (2.0 * std::f32::consts::PI * freq * i as f32 / RATE as f32).sin()) as i16;
                [x, x]
            })
            .collect()
    }

    /// The level of the second half (after the filters settle), left channel.
    fn rms(samples: &[i16]) -> f64 {
        let half = &samples[samples.len() / 2..];
        let sum: f64 = half.iter().step_by(2).map(|&s| f64::from(s).powi(2)).sum();
        (sum / (half.len() / 2) as f64).sqrt()
    }

    fn through(gains: Gains, freq: f32) -> f64 {
        let mut eq = Equalizer::default();
        eq.set(gains);
        let mut audio = sine(freq);
        eq.process(&mut audio);
        rms(&audio) / rms(&sine(freq))
    }

    fn db(ratio: f64) -> f64 {
        20.0 * ratio.log10()
    }

    #[test]
    fn flat_changes_nothing() {
        let mut eq = Equalizer::default();
        eq.set([0.0; 5]);
        let mut audio = sine(440.0);
        eq.process(&mut audio);
        assert_eq!(audio, sine(440.0));
    }

    #[test]
    fn a_band_moves_its_own_frequencies() {
        // +6 at 1 kHz, the whole lowered 6 so it can't clip: 1 kHz stays, 60 Hz goes
        // down by the 6.
        let gains = [0.0, 0.0, 6.0, 0.0, 0.0];
        assert!(db(through(gains, 1000.0)).abs() < 0.5, "{}", db(through(gains, 1000.0)));
        assert!((db(through(gains, 60.0)) + 6.0).abs() < 1.0, "{}", db(through(gains, 60.0)));
        let cut = [0.0, 0.0, 0.0, 0.0, -9.0];
        assert!(db(through(cut, 14000.0)) < -6.0, "the high shelf cuts the top");
        assert!(db(through(cut, 100.0)).abs() < 0.5, "and leaves the bass");
        let bass = [9.0, 0.0, 0.0, 0.0, 0.0];
        assert!(db(through(bass, 40.0)) > -2.0 && db(through(bass, 3000.0)) < -8.0, "the low shelf lifts the bass over the rest");
    }

    #[test]
    fn full_scale_with_every_boost_does_not_clip() {
        let mut eq = Equalizer::default();
        eq.set([RANGE; 5]);
        let mut audio: Vec<i16> = sine(1000.0).iter().map(|&s| s.saturating_mul(3)).collect();
        eq.process(&mut audio);
        assert!(audio.iter().all(|&s| s > i16::MIN && s < i16::MAX));
    }
}
