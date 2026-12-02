//! Sound processing between the decoder and the output, on interleaved stereo i16
//! at [`RATE`](crate::output::RATE):
//!
//! - [`stretch`]: faster or slower at the same pitch (podcasts)
//! - [`eq`]: the equalizer
//! - [`crossfade`]: blending the end of one track into the start of the next

pub mod eq;
pub mod stretch;

/// Mix `old` into `new` over a crossfade, frame by frame: `new` fades in and `old`
/// out, keeping the loudness even (equal power). `done` and `total` are frames of
/// the fade: how far in `new` starts, and how long it lasts. Past what `old` has,
/// `new` plays alone.
pub fn crossfade(new: &mut [i16], old: &[i16], done: usize, total: usize) {
    for (i, frame) in new.chunks_exact_mut(2).enumerate() {
        let (fade_in, fade_out) = gains(done + i, total);
        for (ch, sample) in frame.iter_mut().enumerate() {
            let old = old.get(i * 2 + ch).copied().map_or(0.0, f32::from);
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
        crossfade(&mut new, &[2000; 4], 50, 100);
        let half = std::f32::consts::FRAC_1_SQRT_2;
        assert_eq!(new[0], (1000.0 * half + 2000.0 * half).round() as i16);
        assert_eq!(new[4], (1000.0 * gains(52, 100).0).round() as i16, "past the old track's end, the new alone");

        let mut loud = vec![30_000; 2];
        crossfade(&mut loud, &[30_000; 2], 50, 100);
        assert!(loud[0] > 30_000 && loud[0] < i16::MAX, "rounded off below full scale: {}", loud[0]);
    }
}
