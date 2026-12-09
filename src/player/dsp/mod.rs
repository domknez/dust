//! Sound processing between the decoder and the output, on interleaved stereo i16
//! at [`RATE`](crate::output::RATE):
//!
//! - [`stretch`]: faster or slower at the same pitch (podcasts)
//! - [`eq`]: the equalizer
//! - [`crossfade`]: blending the end of one track into the start of the next
//! - [`level`]: evening out loudness, one track turned up or down

pub mod eq;
pub mod stretch;

/// The most a track is turned down, and up, to even out loudness (dB).
const LEVEL_RANGE: (f32, f32) = (-15.0, 6.0);

/// The factor that turns a track up or down by `db` (within [`LEVEL_RANGE`]).
pub fn level_factor(db: f32) -> f32 {
    10f32.powf(db.clamp(LEVEL_RANGE.0, LEVEL_RANGE.1) / 20.0)
}

/// Turn `samples` up or down by `factor` ([`level_factor`]); turned up, the
/// loudest peaks are rounded off rather than clipped.
pub fn level(samples: &mut [i16], factor: f32) {
    if factor == 1.0 {
        return;
    }
    for sample in samples {
        let x = f32::from(*sample) * factor;
        *sample = if factor < 1.0 { x.round() as i16 } else { limit(x) };
    }
}

/// Mix `old` into `new` over a crossfade, frame by frame: `new` fades in and `old`
/// (turned up or down by `old_level`, see [`level`]) out, keeping the loudness even
/// (equal power). `done` and `total` are frames of the fade: how far in `new`
/// starts, and how long it lasts. Past what `old` has, `new` plays alone.
pub fn crossfade(new: &mut [i16], old: &[i16], old_level: f32, done: usize, total: usize) {
    for (i, frame) in new.chunks_exact_mut(2).enumerate() {
        let (fade_in, fade_out) = gains(done + i, total);
        for (ch, sample) in frame.iter_mut().enumerate() {
            let old = old.get(i * 2 + ch).copied().map_or(0.0, f32::from) * old_level;
            *sample = limit(f32::from(*sample) * fade_in + old * fade_out);
        }
    }
}

/// Two loud tracks alike can add up past full scale mid-fade (equal power is
/// +3 dB on the same sound): round off the top instead of clipping it.
fn limit(x: f32) -> i16 {
    const KNEE: f32 = 24_000.0;
    let headroom = f32::from(i16::MAX) - KNEE;
    let y = if x.abs() <= KNEE { x } else { x.signum() * (KNEE + headroom * ((x.abs() - KNEE) / headroom).tanh()) };
    y.round() as i16
}

/// The incoming and outgoing tracks' gains `at` frames into a fade of `total`.
fn gains(at: usize, total: usize) -> (f32, f32) {
    let t = (at as f32 / total.max(1) as f32).min(1.0) * std::f32::consts::FRAC_PI_2;
    (t.sin(), t.cos())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crossfade_keeps_the_power_even_and_ends_on_the_new_track() {
        for at in [0, 10, 50, 99] {
            let (a, b) = gains(at, 100);
            assert!((a * a + b * b - 1.0).abs() < 1e-5);
        }
        assert_eq!(gains(0, 100), (0.0, 1.0));
        assert_eq!(gains(150, 100).0, 1.0);

        let mut new = vec![1000; 8];
        crossfade(&mut new, &[2000; 4], 1.0, 50, 100);
        let half = std::f32::consts::FRAC_1_SQRT_2;
        assert_eq!(new[0], (1000.0 * half + 2000.0 * half).round() as i16);
        assert_eq!(new[4], (1000.0 * gains(52, 100).0).round() as i16, "past the old track's end, the new alone");

        let mut loud = vec![30_000; 2];
        crossfade(&mut loud, &[30_000; 2], 1.0, 50, 100);
        assert!(loud[0] > 30_000 && loud[0] < i16::MAX, "rounded off below full scale: {}", loud[0]);

        let mut quiet = vec![0; 2];
        crossfade(&mut quiet, &[2000; 2], 0.5, 0, 100);
        assert_eq!(quiet[0], 1000, "the old track at its own level");
    }

    #[test]
    fn levels_turn_down_exactly_and_up_without_clipping() {
        assert!((level_factor(-6.0) - 0.501).abs() < 1e-3);
        assert_eq!((level_factor(-40.0), level_factor(20.0)), (level_factor(-15.0), level_factor(6.0)), "within the range");

        let mut down = vec![10_000, -10_000];
        level(&mut down, level_factor(-6.0));
        assert_eq!(down, vec![5012, -5012]);

        let mut up = vec![30_000, -30_000, 1000];
        level(&mut up, level_factor(6.0));
        assert!(up[0] > 24_000 && up[0] < i16::MAX && up[1] == -up[0], "rounded off: {up:?}");
        assert_eq!(up[2], 1995);

        let mut same = vec![123, -4];
        level(&mut same, 1.0);
        assert_eq!(same, vec![123, -4]);
    }
}
