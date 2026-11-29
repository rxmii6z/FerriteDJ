//! Independent tempo / pitch playback ("key lock", "master tempo", key shift).
//!
//! A granular overlap-add stretcher: two Hann-windowed grains overlap by
//! half. Each grain reads the source at the *pitch* rate, while new grains
//! start where the *tempo* play head currently is. Before starting a grain,
//! a short WSOLA-style search shifts its start so its waveform lines up with
//! the grain it fades into, which removes most of the phasing.
//!
//! It reads straight from the track, so it needs no buffers at all.

use crate::track::Track;

/// Grain length in seconds of output.
const GRAIN_SECS: f64 = 0.06;
/// Alignment search range in seconds of source.
const SEARCH_SECS: f64 = 0.01;

#[derive(Debug, Clone, Copy, Default)]
struct Grain {
    start: f64,
    age: usize,
    active: bool,
}

#[derive(Debug, Default)]
pub struct Stretcher {
    grains: [Grain; 2],
    counter: usize,
    grain_len: usize,
}

impl Stretcher {
    /// Forgets the running grains (after a jump, so old audio doesn't leak).
    pub fn reset(&mut self) {
        self.grains = [Grain::default(); 2];
        self.counter = 0;
    }

    /// Produces one output frame.
    ///
    /// - `position`: tempo play head, in source frames;
    /// - `pitch_step`: source frames read per output frame inside a grain
    ///   (source/output rate ratio × pitch ratio).
    pub fn next_frame(
        &mut self,
        track: &Track,
        position: f64,
        pitch_step: f64,
        output_rate: u32,
    ) -> (f32, f32) {
        let grain_len = ((GRAIN_SECS * f64::from(output_rate)) as usize).max(16) & !1;
        if grain_len != self.grain_len {
            self.grain_len = grain_len;
            self.reset();
        }
        let hop = grain_len / 2;

        if self.counter.is_multiple_of(hop) {
            let start = self.aligned_start(track, position, pitch_step, hop);
            // Replace the grain that has finished (or never started).
            let slot = if !self.grains[0].active || self.grains[0].age >= grain_len {
                0
            } else {
                1
            };
            self.grains[slot] = Grain {
                start,
                age: 0,
                active: true,
            };
        }
        self.counter = self.counter.wrapping_add(1);

        let mut out = (0.0, 0.0);
        for grain in self.grains.iter_mut().filter(|g| g.active) {
            if grain.age >= grain_len {
                grain.active = false;
                continue;
            }
            let t = grain.age as f32 / grain_len as f32;
            let window = 0.5 - 0.5 * (t * std::f32::consts::TAU).cos();
            let (l, r) = read(track, grain.start + grain.age as f64 * pitch_step);
            out.0 += l * window;
            out.1 += r * window;
            grain.age += 1;
        }
        out
    }

    /// WSOLA: picks a start near `nominal` whose waveform best continues the
    /// grain that is currently fading out.
    fn aligned_start(&self, track: &Track, nominal: f64, pitch_step: f64, hop: usize) -> f64 {
        let Some(previous) = self
            .grains
            .iter()
            .filter(|g| g.active && g.age < self.grain_len)
            .max_by_key(|g| g.age)
        else {
            return nominal;
        };
        // Where the fading grain will read during the overlap.
        let continuation = previous.start + previous.age as f64 * pitch_step;
        let search = (SEARCH_SECS * f64::from(track.sample_rate())) as i64;
        let step = 2;
        let compare_every = 4;

        let mut best = (0_i64, f32::MIN);
        let mut offset = -search;
        while offset <= search {
            let candidate = nominal + offset as f64;
            if candidate >= 0.0 {
                let mut score = 0.0;
                let mut k = 0;
                while k < hop {
                    let kk = k as f64 * pitch_step;
                    let a = mono(track, continuation + kk);
                    let b = mono(track, candidate + kk);
                    score += a * b;
                    k += compare_every;
                }
                if score > best.1 {
                    best = (offset, score);
                }
            }
            offset += step;
        }
        nominal + best.0 as f64
    }
}

#[inline]
fn read(track: &Track, pos: f64) -> (f32, f32) {
    if pos < 0.0 {
        return (0.0, 0.0);
    }
    let i = pos as usize;
    let frac = (pos - i as f64) as f32;
    let (l0, r0) = track.frame(i);
    let (l1, r1) = track.frame(i + 1);
    (l0 + (l1 - l0) * frac, r0 + (r1 - r0) * frac)
}

#[inline]
fn mono(track: &Track, pos: f64) -> f32 {
    if pos < 0.0 {
        return 0.0;
    }
    let (l, r) = track.frame(pos as usize);
    l + r
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 22_050;

    fn sine_track(freq: f64, seconds: f64) -> Track {
        let frames = (seconds * f64::from(RATE)) as usize;
        let samples = (0..frames)
            .flat_map(|i| {
                let s =
                    (i as f64 / f64::from(RATE) * freq * std::f64::consts::TAU).sin() as f32 * 0.5;
                [s, s]
            })
            .collect();
        Track::from_stereo(samples, RATE, "sine")
    }

    /// Estimated frequency of a mono signal from its zero crossings.
    fn frequency(signal: &[f32]) -> f64 {
        let crossings = signal
            .windows(2)
            .filter(|w| w[0] <= 0.0 && w[1] > 0.0)
            .count();
        crossings as f64 / (signal.len() as f64 / f64::from(RATE))
    }

    /// Runs the stretcher at `tempo` with `pitch` and returns the left channel.
    fn render(track: &Track, tempo: f64, pitch: f64, frames: usize) -> Vec<f32> {
        let mut st = Stretcher::default();
        let mut pos = 0.0;
        let mut out = Vec::with_capacity(frames);
        for _ in 0..frames {
            out.push(st.next_frame(track, pos, pitch, RATE).0);
            pos += tempo;
        }
        out
    }

    #[test]
    fn keeps_pitch_when_speeding_up() {
        let track = sine_track(440.0, 4.0);
        let out = render(&track, 1.25, 1.0, RATE as usize * 2);
        let f = frequency(&out[RATE as usize / 4..]);
        assert!((f - 440.0).abs() < 440.0 * 0.03, "frequency {f}");
    }

    #[test]
    fn shifts_pitch_without_changing_tempo() {
        let track = sine_track(440.0, 4.0);
        let up_two_semitones = 2f64.powf(2.0 / 12.0);
        let out = render(&track, 1.0, up_two_semitones, RATE as usize * 2);
        let f = frequency(&out[RATE as usize / 4..]);
        let expected = 440.0 * up_two_semitones;
        assert!((f - expected).abs() < expected * 0.03, "frequency {f}");
    }

    #[test]
    fn steady_level_at_normal_speed() {
        let track = Track::from_stereo(vec![0.5; RATE as usize * 2], RATE, "dc");
        let out = render(&track, 1.0, 1.0, RATE as usize);
        // After the first grain has faded in, overlap-add sums to the input.
        for s in &out[RATE as usize / 10..] {
            assert!((s - 0.5).abs() < 0.01, "level {s}");
        }
    }
}
