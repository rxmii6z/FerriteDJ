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

/// Maximum number of sampler pads.
pub const MAX_PADS: usize = 32;

/// How a pad reacts to presses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum PadMode {
    /// Every press restarts the sample.
    #[default]
    Stutter,
    /// A press starts the sample, the next one stops it.
    OnOff,
    /// Plays while the pad is held.
    Hold,
    /// The sample keeps running silently; holding the pad makes it audible.
    Unmute,
}

impl PadMode {
    pub const ALL: [PadMode; 4] = [
        PadMode::Stutter,
        PadMode::OnOff,
        PadMode::Hold,
        PadMode::Unmute,
    ];

    pub fn name(self) -> &'static str {
        match self {
            PadMode::Stutter => "Stutter",
            PadMode::OnOff => "On/Off",
            PadMode::Hold => "Hold",
            PadMode::Unmute => "Unmute",
        }
    }
}

#[derive(Debug, Clone)]
struct Pad {
    sample: Option<Arc<Track>>,
    mode: PadMode,
    looped: bool,
}

#[derive(Debug, Clone, Copy, Default)]
struct Voice {
    slot: usize,
    position: f64,
    active: bool,
    muted: bool,
}

#[derive(Debug)]
pub struct Sampler {
    pads: Vec<Pad>,
    voices: [Voice; MAX_VOICES],
    volume: f32,
}

impl Sampler {
    /// Creates a sampler with one pad per sample. Allocates room for
    /// [`MAX_PADS`] pads so pads can be added from the audio thread later.
    pub fn new(samples: Vec<Arc<Track>>) -> Self {
        let mut pads = Vec::with_capacity(MAX_PADS.max(samples.len()));
        pads.extend(samples.into_iter().map(|sample| Pad {
            sample: Some(sample),
            mode: PadMode::default(),
            looped: false,
        }));
        Self {
            pads,
            voices: [Voice::default(); MAX_VOICES],
            volume: 0.8,
        }
    }

    /// Sampler with the built-in synthesised kit, rendered at `sample_rate`.
    pub fn with_builtin_kit(sample_rate: u32) -> Self {
        Self::new(builtin_kit(sample_rate).into_iter().map(Arc::new).collect())
    }

    pub fn slot_count(&self) -> usize {
        self.pads.len()
    }

    pub fn set_volume(&mut self, volume: f32) {
        self.volume = volume.clamp(0.0, 1.0);
    }

    /// Puts `sample` on pad `slot` (adding the pad if it is the next free
    /// one). Returns the previous sample so it can be freed elsewhere, or the
    /// new one if the slot is out of range.
    pub fn set_slot(&mut self, slot: usize, sample: Arc<Track>) -> Option<Arc<Track>> {
        self.stop(slot);
        if let Some(pad) = self.pads.get_mut(slot) {
            pad.sample.replace(sample)
        } else if slot == self.pads.len() && self.pads.len() < self.pads.capacity() {
            self.pads.push(Pad {
                sample: Some(sample),
                mode: PadMode::default(),
                looped: false,
            });
            None
        } else {
            Some(sample)
        }
    }

    /// Empties pad `slot`, returning its sample.
    pub fn clear_slot(&mut self, slot: usize) -> Option<Arc<Track>> {
        self.stop(slot);
        self.pads.get_mut(slot)?.sample.take()
    }

    pub fn set_mode(&mut self, slot: usize, mode: PadMode) {
        if let Some(pad) = self.pads.get_mut(slot) {
            pad.mode = mode;
        }
    }

    pub fn set_looped(&mut self, slot: usize, looped: bool) {
        if let Some(pad) = self.pads.get_mut(slot) {
            pad.looped = looped;
        }
    }

    fn voice_index(&self, slot: usize) -> Option<usize> {
        self.voices.iter().position(|v| v.active && v.slot == slot)
    }

    fn start(&mut self, slot: usize) {
        let index = self
            .voice_index(slot)
            .or_else(|| self.voices.iter().position(|v| !v.active));
        if let Some(index) = index {
            self.voices[index] = Voice {
                slot,
                position: 0.0,
                active: true,
                muted: false,
            };
        }
    }

    /// Pad pressed.
    pub fn press(&mut self, slot: usize) {
        let Some(pad) = self.pads.get(slot) else {
            return;
        };
        if pad.sample.is_none() {
            return;
        }
        match pad.mode {
            PadMode::Stutter | PadMode::Hold => self.start(slot),
            PadMode::OnOff => {
                if self.voice_index(slot).is_some() {
                    self.stop(slot);
                } else {
                    self.start(slot);
                }
            }
            PadMode::Unmute => match self.voice_index(slot) {
                Some(index) => self.voices[index].muted = false,
                None => self.start(slot),
            },
        }
    }

    /// Pad released.
    pub fn release(&mut self, slot: usize) {
        let Some(pad) = self.pads.get(slot) else {
            return;
        };
        match pad.mode {
            PadMode::Hold => self.stop(slot),
            PadMode::Unmute => {
                if let Some(index) = self.voice_index(slot) {
                    self.voices[index].muted = true;
                }
            }
            PadMode::Stutter | PadMode::OnOff => {}
        }
    }

    /// Shorthand for a press in the pad's mode.
    pub fn trigger(&mut self, slot: usize) {
        self.press(slot);
    }

    pub fn stop(&mut self, slot: usize) {
        for voice in self.voices.iter_mut().filter(|v| v.slot == slot) {
            voice.active = false;
        }
    }

    pub fn stop_all(&mut self) {
        for voice in &mut self.voices {
            voice.active = false;
        }
    }

    /// Bit mask of the slots currently audible.
    pub fn playing_mask(&self) -> u32 {
        self.voices
            .iter()
            .filter(|v| v.active && !v.muted && v.slot < 32)
            .fold(0, |mask, v| mask | (1 << v.slot))
    }

    /// Adds the active voices to `out` (interleaved stereo).
    pub fn render_add(&mut self, out: &mut [f32], output_rate: u32) {
        for voice in self.voices.iter_mut().filter(|v| v.active) {
            let Some(pad) = self.pads.get(voice.slot) else {
                voice.active = false;
                continue;
            };
            let Some(track) = &pad.sample else {
                voice.active = false;
                continue;
            };
            let step = f64::from(track.sample_rate()) / f64::from(output_rate);
            let end = track.frames() as f64;
            let gain = if voice.muted { 0.0 } else { self.volume };
            for frame in out.as_chunks_mut::<2>().0 {
                if voice.position >= end {
                    if pad.looped && end > 0.0 {
                        voice.position %= end;
                    } else {
                        voice.active = false;
                        break;
                    }
                }
                let (l, r) = track.frame(voice.position as usize);
                frame[0] += l * gain;
                frame[1] += r * gain;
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

    fn sampler(frames: usize) -> Sampler {
        let track = Arc::new(Track::from_stereo(vec![0.5; frames * 2], 100, "t"));
        let mut sampler = Sampler::new(vec![track]);
        sampler.set_volume(1.0);
        sampler
    }

    #[test]
    fn trigger_plays_once_then_stops() {
        let mut sampler = sampler(10);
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
        let mut sampler = sampler(1000);
        sampler.trigger(0);
        sampler.trigger(0);
        sampler.trigger(7);
        assert_eq!(sampler.voices.iter().filter(|v| v.active).count(), 1);
        sampler.stop(0);
        assert_eq!(sampler.playing_mask(), 0);
    }

    #[test]
    fn pad_modes() {
        let mut s = sampler(1000);
        s.set_mode(0, PadMode::OnOff);
        s.press(0);
        s.release(0);
        assert_eq!(s.playing_mask(), 1);
        s.press(0);
        assert_eq!(s.playing_mask(), 0);

        s.set_mode(0, PadMode::Hold);
        s.press(0);
        assert_eq!(s.playing_mask(), 1);
        s.release(0);
        assert_eq!(s.playing_mask(), 0);

        s.set_mode(0, PadMode::Unmute);
        s.press(0);
        s.render_add(&mut [0.0; 20], 100);
        s.release(0);
        assert_eq!(s.playing_mask(), 0);
        let mut out = vec![0.0; 20];
        s.render_add(&mut out, 100);
        assert!(out.iter().all(|&x| x == 0.0));
        s.press(0); // unmutes the running voice where it is
        assert_eq!(s.voices[0].position, 20.0);
        assert_eq!(s.playing_mask(), 1);
    }

    #[test]
    fn looped_pads_wrap_and_slots_can_be_replaced() {
        let mut s = sampler(10);
        s.set_looped(0, true);
        s.trigger(0);
        s.render_add(&mut [0.0; 100], 100);
        assert_eq!(s.playing_mask(), 1);

        let other = Arc::new(Track::from_stereo(vec![0.25; 20], 100, "o"));
        assert!(s.set_slot(0, other.clone()).is_some());
        assert_eq!(s.playing_mask(), 0);
        assert!(s.set_slot(1, other.clone()).is_none());
        assert_eq!(s.slot_count(), 2);
        assert!(s.set_slot(5, other).is_some(), "gap slots are refused");
    }
}
