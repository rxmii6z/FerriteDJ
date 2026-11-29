//! One-shot sampler pads, with a small synthesised built-in kit so the
//! sampler is usable without shipping any audio file.

use std::f64::consts::TAU;
use std::sync::Arc;

use crate::track::Track;

/// Names of the built-in pads, in pad order.
pub const KIT_NAMES: [&str; 12] = [
    "Kick",
    "Kick Hard",
    "Snare",
    "Clap",
    "Hi-Hat",
    "Open Hat",
    "Crash",
    "Stab",
    "Pluck",
    "Bass",
    "Laser",
    "Horn",
];

/// Pad category, used by the UI for colouring.
pub fn kit_category(slot: usize) -> usize {
    match slot {
        0..=3 => 0, // drums
        4..=6 => 1, // cymbals
        _ => 2,     // synths / fx
    }
}

const MAX_VOICES: usize = 16;

#[derive(Debug, Clone, Copy, Default)]
struct Voice {
    slot: usize,
    position: f64,
    active: bool,
}

#[derive(Debug)]
pub struct Sampler {
    slots: Vec<Arc<Track>>,
    voices: [Voice; MAX_VOICES],
    volume: f32,
}

impl Sampler {
    pub fn new(slots: Vec<Arc<Track>>) -> Self {
        Self {
            slots,
            voices: [Voice::default(); MAX_VOICES],
            volume: 0.8,
        }
    }

    /// Sampler with the built-in synthesised kit, rendered at `sample_rate`.
    pub fn with_builtin_kit(sample_rate: u32) -> Self {
        Self::new(builtin_kit(sample_rate).into_iter().map(Arc::new).collect())
    }

    pub fn slot_count(&self) -> usize {
        self.slots.len()
    }

    pub fn set_volume(&mut self, volume: f32) {
        self.volume = volume.clamp(0.0, 1.0);
    }

    /// Starts (or restarts) the sample in `slot`.
    pub fn trigger(&mut self, slot: usize) {
        if slot >= self.slots.len() {
            return;
        }
        let index = self
            .voices
            .iter()
            .position(|v| v.active && v.slot == slot)
            .or_else(|| self.voices.iter().position(|v| !v.active));
        if let Some(index) = index {
            self.voices[index] = Voice {
                slot,
                position: 0.0,
                active: true,
            };
        }
    }

    pub fn stop(&mut self, slot: usize) {
        for voice in self.voices.iter_mut().filter(|v| v.slot == slot) {
            voice.active = false;
        }
    }

    /// Bit mask of the slots currently playing.
    pub fn playing_mask(&self) -> u32 {
        self.voices
            .iter()
            .filter(|v| v.active && v.slot < 32)
            .fold(0, |mask, v| mask | (1 << v.slot))
    }

    /// Adds the active voices to `out` (interleaved stereo).
    pub fn render_add(&mut self, out: &mut [f32], output_rate: u32) {
        for voice in self.voices.iter_mut().filter(|v| v.active) {
            let track = &self.slots[voice.slot];
            let step = f64::from(track.sample_rate()) / f64::from(output_rate);
            let end = track.frames() as f64;
            for frame in out.as_chunks_mut::<2>().0 {
                if voice.position >= end {
                    voice.active = false;
                    break;
                }
                let (l, r) = track.frame(voice.position as usize);
                frame[0] += l * self.volume;
                frame[1] += r * self.volume;
                voice.position += step;
            }
        }
    }
}

/// Tiny deterministic noise generator (xorshift32).
struct Noise(u32);

impl Noise {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        f64::from(self.0) / f64::from(u32::MAX) * 2.0 - 1.0
    }
}

/// Renders the built-in kit at `rate`.
pub fn builtin_kit(rate: u32) -> Vec<Track> {
    let fs = f64::from(rate);
    let render = |seconds: f64, f: &mut dyn FnMut(f64) -> f64| -> Vec<f32> {
        let frames = (seconds * fs) as usize;
        let mut out = Vec::with_capacity(frames * 2);
        for i in 0..frames {
            let s = (f(i as f64 / fs) * 0.9).clamp(-1.0, 1.0) as f32;
            out.push(s);
            out.push(s);
        }
        out
    };

    let mut noise = Noise(0x1234_5678);
    let kick = |t: f64, punch: f64, phase: &mut f64| {
        // Pitch sweeps down from ~150 Hz to 45 Hz.
        let freq = 45.0 + 105.0 * (-t * 30.0).exp();
        *phase += TAU * freq / fs;
        let body = phase.sin() * (-t * 7.0).exp();
        (body * punch).tanh()
    };
    let mut phase = 0.0;
    let kick_soft = render(0.5, &mut |t| kick(t, 1.2, &mut phase));
    let mut phase = 0.0;
    let kick_hard = render(0.5, &mut |t| kick(t, 3.0, &mut phase));

    let snare = render(0.35, &mut |t| {
        let tone = (t * 190.0 * TAU).sin() * (-t * 25.0).exp() * 0.6;
        let rattle = noise.next() * (-t * 14.0).exp() * 0.7;
        tone + rattle
    });
    let clap = render(0.4, &mut |t| {
        // Three quick bursts then a tail, like hands clapping together.
        let bursts = [0.0, 0.012, 0.024]
            .iter()
            .map(|&s| {
                if t >= s {
                    (-(t - s) * 180.0).exp()
                } else {
                    0.0
                }
            })
            .sum::<f64>();
        let tail = (-t * 12.0).exp() * 0.5;
        noise.next() * (bursts + tail) * 0.7
    });
    // A crude high-pass: difference of consecutive noise values.
    let mut prev = 0.0;
    let mut hat = |t: f64, decay: f64| {
        let n = noise.next();
        let hp = n - prev;
        prev = n;
        hp * 0.4 * (-t * decay).exp()
    };
    let hihat = render(0.12, &mut |t| hat(t, 45.0));
    let open_hat = render(0.6, &mut |t| hat(t, 6.0));
    let crash = render(2.0, &mut |t| hat(t, 1.6) * 0.9);

    let chord = |t: f64, freqs: &[f64], decay: f64| -> f64 {
        let saw = |f: f64| 2.0 * ((t * f) % 1.0) - 1.0;
        freqs.iter().map(|&f| saw(f) + saw(f * 1.004)).sum::<f64>() / (freqs.len() as f64 * 2.0)
            * (-t * decay).exp()
    };
    // A minor chord, then a pluck an octave up.
    let stab = render(0.6, &mut |t| chord(t, &[220.0, 261.63, 329.63], 5.0) * 0.8);
    let pluck = render(0.4, &mut |t| chord(t, &[440.0, 659.25], 12.0) * 0.8);
    let bass = render(0.6, &mut |t| {
        let s = (t * 55.0 * TAU).sin() + 0.3 * (t * 110.0 * TAU).sin();
        (s * 1.5).tanh() * (-t * 3.0).exp()
    });
    let mut laser_phase = 0.0;
    let laser = render(0.5, &mut |t| {
        let freq = 3000.0 * (-t * 8.0).exp() + 100.0;
        laser_phase += TAU * freq / fs;
        laser_phase.sin().signum() * 0.35 * (-t * 4.0).exp()
    });
    let horn = render(1.2, &mut |t| {
        let vibrato = 1.0 + 0.01 * (t * 6.0 * TAU).sin();
        let env = (t * 30.0).min(1.0)
            * if t > 0.9 {
                (-(t - 0.9) * 15.0).exp()
            } else {
                1.0
            };
        chord(t * vibrato, &[311.13, 466.16], 0.0) * env * 0.9
    });

    [
        kick_soft, kick_hard, snare, clap, hihat, open_hat, crash, stab, pluck, bass, laser, horn,
    ]
    .into_iter()
    .zip(KIT_NAMES)
    .map(|(samples, name)| Track::from_stereo(samples, rate, name))
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kit_has_every_pad_and_sound() {
        let kit = builtin_kit(22_050);
        assert_eq!(kit.len(), KIT_NAMES.len());
        for track in &kit {
            let peak = track.samples().iter().fold(0.0_f32, |p, s| p.max(s.abs()));
            assert!(peak > 0.05, "{} is silent", track.title);
            assert!(peak <= 1.0, "{} clips", track.title);
        }
    }

    #[test]
    fn trigger_plays_once_then_stops() {
        let track = Arc::new(Track::from_stereo(vec![0.5; 20], 100, "t"));
        let mut sampler = Sampler::new(vec![track]);
        sampler.set_volume(1.0);
        sampler.trigger(0);
        assert_eq!(sampler.playing_mask(), 1);

        let mut out = vec![0.0; 40];
        sampler.render_add(&mut out, 100);
        assert_eq!(out[0], 0.5);
        assert_eq!(out[30], 0.0);
        assert_eq!(sampler.playing_mask(), 0);
    }

    #[test]
    fn retrigger_reuses_voice_and_invalid_slot_is_ignored() {
        let track = Arc::new(Track::from_stereo(vec![0.5; 2000], 100, "t"));
        let mut sampler = Sampler::new(vec![track]);
        sampler.trigger(0);
        sampler.trigger(0);
        sampler.trigger(7);
        assert_eq!(sampler.voices.iter().filter(|v| v.active).count(), 1);
        sampler.stop(0);
        assert_eq!(sampler.playing_mask(), 0);
    }
}
