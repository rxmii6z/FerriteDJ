//! Audio effects for deck slots, the master and the colour-FX knob.
//!
//! Effects are created on the UI thread (they allocate their delay lines
//! there) and handed to the audio thread inside a [`Command`]. Processing
//! never allocates.
//!
//! [`Command`]: crate::processor::Command

use std::f32::consts::TAU;

/// What an effect needs to know about the deck it runs on.
#[derive(Debug, Clone, Copy)]
pub struct FxContext {
    pub sample_rate: u32,
    /// Length of one beat at the current tempo, if the track has a grid.
    pub beat_secs: Option<f64>,
}

impl FxContext {
    /// Beat length, falling back to 120 BPM for beatless material.
    fn beat(&self) -> f64 {
        self.beat_secs.unwrap_or(0.5)
    }
}

pub trait AudioEffect: Send + std::fmt::Debug {
    fn kind(&self) -> EffectKind;
    /// Sets parameter `index` (0 or 1) to `value` in `0.0..=1.0`.
    fn set_param(&mut self, index: usize, value: f32);
    /// Processes interleaved stereo in place.
    fn process(&mut self, buf: &mut [f32], ctx: &FxContext);
    /// Clears internal state (delay lines, envelopes).
    fn reset(&mut self);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EffectKind {
    Echo,
    Reverb,
    Flanger,
    Phaser,
    Cut,
    Distortion,
    Bitcrusher,
    Noise,
}

impl EffectKind {
    pub const ALL: [EffectKind; 8] = [
        EffectKind::Echo,
        EffectKind::Reverb,
        EffectKind::Flanger,
        EffectKind::Phaser,
        EffectKind::Cut,
        EffectKind::Distortion,
        EffectKind::Bitcrusher,
        EffectKind::Noise,
    ];

    pub fn name(self) -> &'static str {
        match self {
            EffectKind::Echo => "Echo",
            EffectKind::Reverb => "Reverb",
            EffectKind::Flanger => "Flanger",
            EffectKind::Phaser => "Phaser",
            EffectKind::Cut => "Cut",
            EffectKind::Distortion => "Distortion",
            EffectKind::Bitcrusher => "Bitcrusher",
            EffectKind::Noise => "Noise",
        }
    }

    /// Labels of the two parameters.
    pub fn param_names(self) -> [&'static str; 2] {
        match self {
            EffectKind::Echo => ["MIX", "BEATS"],
            EffectKind::Reverb => ["MIX", "SIZE"],
            EffectKind::Flanger | EffectKind::Phaser => ["MIX", "RATE"],
            EffectKind::Cut => ["DEPTH", "BEATS"],
            EffectKind::Distortion => ["DRIVE", "TONE"],
            EffectKind::Bitcrusher => ["CRUSH", "MIX"],
            EffectKind::Noise => ["LEVEL", "SWEEP"],
        }
    }

    /// Default parameter values.
    pub fn defaults(self) -> [f32; 2] {
        match self {
            EffectKind::Echo => [0.5, 0.5],
            EffectKind::Reverb => [0.4, 0.6],
            EffectKind::Flanger | EffectKind::Phaser => [0.6, 0.5],
            EffectKind::Cut => [1.0, 0.5],
            EffectKind::Distortion => [0.5, 0.6],
            EffectKind::Bitcrusher => [0.5, 1.0],
            EffectKind::Noise => [0.4, 0.5],
        }
    }

    /// Builds the effect for `sample_rate`. Allocates: call off the audio thread.
    pub fn create(self, sample_rate: u32) -> Box<dyn AudioEffect> {
        let mut fx: Box<dyn AudioEffect> = match self {
            EffectKind::Echo => Box::new(Echo::new(sample_rate)),
            EffectKind::Reverb => Box::new(Reverb::new(sample_rate)),
            EffectKind::Flanger => Box::new(Flanger::new(sample_rate)),
            EffectKind::Phaser => Box::new(Phaser::default()),
            EffectKind::Cut => Box::new(Cut::default()),
            EffectKind::Distortion => Box::new(Distortion::default()),
            EffectKind::Bitcrusher => Box::new(Bitcrusher::default()),
            EffectKind::Noise => Box::new(Noise::default()),
        };
        let [a, b] = self.defaults();
        fx.set_param(0, a);
        fx.set_param(1, b);
        fx.reset();
        fx
    }
}

/// Maps a 0..1 parameter onto musical beat divisions.
pub fn beat_division(value: f32) -> f64 {
    const DIVISIONS: [f64; 7] = [0.125, 0.25, 0.5, 0.75, 1.0, 2.0, 4.0];
    let i = (value.clamp(0.0, 1.0) * (DIVISIONS.len() - 1) as f32).round() as usize;
    DIVISIONS[i]
}

/// Stereo circular delay line.
#[derive(Debug)]
struct DelayLine {
    buf: Vec<[f32; 2]>,
    write: usize,
}

impl DelayLine {
    fn new(frames: usize) -> Self {
        Self {
            buf: vec![[0.0; 2]; frames.max(2)],
            write: 0,
        }
    }

    /// Reads `delay` frames in the past (fractional, linear interpolation).
    fn read(&self, delay: f32) -> [f32; 2] {
        let len = self.buf.len();
        let delay = delay.clamp(1.0, (len - 2) as f32);
        let pos = self.write as f32 + len as f32 - delay;
        let i = pos as usize;
        let frac = pos - i as f32;
        let a = self.buf[i % len];
        let b = self.buf[(i + 1) % len];
        [a[0] + (b[0] - a[0]) * frac, a[1] + (b[1] - a[1]) * frac]
    }

    fn push(&mut self, frame: [f32; 2]) {
        self.buf[self.write] = frame;
        self.write = (self.write + 1) % self.buf.len();
    }

    fn clear(&mut self) {
        self.buf.fill([0.0; 2]);
    }
}

// ---------------------------------------------------------------- Echo

#[derive(Debug)]
pub struct Echo {
    line: DelayLine,
    mix: f32,
    division: f64,
}

impl Echo {
    fn new(rate: u32) -> Self {
        Self {
            line: DelayLine::new(rate as usize * 4),
            mix: 0.5,
            division: 0.75,
        }
    }
}

impl AudioEffect for Echo {
    fn kind(&self) -> EffectKind {
        EffectKind::Echo
    }
    fn set_param(&mut self, index: usize, value: f32) {
        match index {
            0 => self.mix = value.clamp(0.0, 1.0),
            _ => self.division = beat_division(value),
        }
    }
    fn process(&mut self, buf: &mut [f32], ctx: &FxContext) {
        let delay = (ctx.beat() * self.division * f64::from(ctx.sample_rate)) as f32;
        let feedback = 0.35 + 0.4 * self.mix;
        for frame in buf.as_chunks_mut::<2>().0 {
            let echo = self.line.read(delay);
            self.line
                .push([frame[0] + echo[0] * feedback, frame[1] + echo[1] * feedback]);
            frame[0] += echo[0] * self.mix;
            frame[1] += echo[1] * self.mix;
        }
    }
    fn reset(&mut self) {
        self.line.clear();
    }
}

// ---------------------------------------------------------------- Reverb

/// Freeverb-style reverb: parallel combs into series all-passes.
#[derive(Debug)]
pub struct Reverb {
    combs: Vec<(Vec<f32>, usize, f32)>, // (buffer, index, filter state); 4 per side
    allpasses: Vec<(Vec<f32>, usize)>,  // 2 per side
    mix: f32,
    room: f32,
}

impl Reverb {
    fn new(rate: u32) -> Self {
        let scale = rate as f32 / 44_100.0;
        let comb_lengths = [1116, 1188, 1277, 1356];
        let allpass_lengths = [556, 441];
        let mut combs = Vec::new();
        let mut allpasses = Vec::new();
        for spread in [0, 23] {
            for len in comb_lengths {
                combs.push((
                    vec![0.0; ((len + spread) as f32 * scale) as usize + 1],
                    0,
                    0.0,
                ));
            }
            for len in allpass_lengths {
                allpasses.push((vec![0.0; ((len + spread) as f32 * scale) as usize + 1], 0));
            }
        }
        Self {
            combs,
            allpasses,
            mix: 0.4,
            room: 0.6,
        }
    }
}

impl AudioEffect for Reverb {
    fn kind(&self) -> EffectKind {
        EffectKind::Reverb
    }
    fn set_param(&mut self, index: usize, value: f32) {
        match index {
            0 => self.mix = value.clamp(0.0, 1.0),
            _ => self.room = value.clamp(0.0, 1.0),
        }
    }
    fn process(&mut self, buf: &mut [f32], _ctx: &FxContext) {
        let feedback = 0.7 + 0.28 * self.room;
        let damp = 0.3;
        for frame in buf.as_chunks_mut::<2>().0 {
            let input = (frame[0] + frame[1]) * 0.15;
            for side in 0..2 {
                let mut out = 0.0;
                for (b, i, filt) in &mut self.combs[side * 4..side * 4 + 4] {
                    let y = b[*i];
                    *filt = y * (1.0 - damp) + *filt * damp;
                    b[*i] = input + *filt * feedback;
                    *i = (*i + 1) % b.len();
                    out += y;
                }
                for (b, i) in &mut self.allpasses[side * 2..side * 2 + 2] {
                    let delayed = b[*i];
                    b[*i] = out + delayed * 0.5;
                    *i = (*i + 1) % b.len();
                    out = delayed - out;
                }
                frame[side] += out * self.mix;
            }
        }
    }
    fn reset(&mut self) {
        for (b, _, f) in &mut self.combs {
            b.fill(0.0);
            *f = 0.0;
        }
        for (b, _) in &mut self.allpasses {
            b.fill(0.0);
        }
    }
}

// ---------------------------------------------------------------- Flanger

#[derive(Debug)]
pub struct Flanger {
    line: DelayLine,
    phase: f64,
    mix: f32,
    rate: f32,
}

impl Flanger {
    fn new(rate: u32) -> Self {
        Self {
            line: DelayLine::new(rate as usize / 50),
            phase: 0.0,
            mix: 0.6,
            rate: 0.5,
        }
    }
}

impl AudioEffect for Flanger {
    fn kind(&self) -> EffectKind {
        EffectKind::Flanger
    }
    fn set_param(&mut self, index: usize, value: f32) {
        match index {
            0 => self.mix = value.clamp(0.0, 1.0),
            _ => self.rate = value.clamp(0.0, 1.0),
        }
    }
    fn process(&mut self, buf: &mut [f32], ctx: &FxContext) {
        let fs = f64::from(ctx.sample_rate);
        // One sweep every 1..16 beats.
        let period = ctx.beat() * f64::from(16.0 - self.rate * 15.0);
        let inc = 1.0 / (period * fs);
        let (min_d, max_d) = (0.0005 * fs as f32, 0.006 * fs as f32);
        for frame in buf.as_chunks_mut::<2>().0 {
            let lfo = 0.5 - 0.5 * (self.phase as f32 * TAU).cos();
            let delayed = self.line.read(min_d + (max_d - min_d) * lfo);
            self.line
                .push([frame[0] + delayed[0] * 0.6, frame[1] + delayed[1] * 0.6]);
            frame[0] = frame[0] * (1.0 - self.mix * 0.5) + delayed[0] * self.mix * 0.7;
            frame[1] = frame[1] * (1.0 - self.mix * 0.5) + delayed[1] * self.mix * 0.7;
            self.phase = (self.phase + inc) % 1.0;
        }
    }
    fn reset(&mut self) {
        self.line.clear();
    }
}

// ---------------------------------------------------------------- Phaser

#[derive(Debug, Default)]
pub struct Phaser {
    stages: [[f32; 2]; 6],
    phase: f64,
    mix: f32,
    rate: f32,
    feedback: [f32; 2],
}

impl AudioEffect for Phaser {
    fn kind(&self) -> EffectKind {
        EffectKind::Phaser
    }
    fn set_param(&mut self, index: usize, value: f32) {
        match index {
            0 => self.mix = value.clamp(0.0, 1.0),
            _ => self.rate = value.clamp(0.0, 1.0),
        }
    }
    fn process(&mut self, buf: &mut [f32], ctx: &FxContext) {
        let fs = f64::from(ctx.sample_rate);
        let period = ctx.beat() * f64::from(16.0 - self.rate * 15.0);
        let inc = 1.0 / (period * fs);
        for frame in buf.as_chunks_mut::<2>().0 {
            let lfo = 0.5 - 0.5 * (self.phase as f32 * TAU).cos();
            // All-pass corner sweeps 200 Hz .. 3 kHz.
            let fc = 200.0 * 15f32.powf(lfo);
            let t = (std::f32::consts::PI * fc / ctx.sample_rate as f32).tan();
            let a = (t - 1.0) / (t + 1.0);
            for (ch, sample) in frame.iter_mut().enumerate() {
                let mut x = *sample + self.feedback[ch] * 0.5;
                for stage in &mut self.stages {
                    let y = a * x + stage[ch];
                    stage[ch] = x - a * y;
                    x = y;
                }
                self.feedback[ch] = x;
                *sample = *sample * (1.0 - self.mix * 0.5) + x * self.mix * 0.5;
            }
            self.phase = (self.phase + inc) % 1.0;
        }
    }
    fn reset(&mut self) {
        self.stages = [[0.0; 2]; 6];
        self.feedback = [0.0; 2];
    }
}

// ---------------------------------------------------------------- Cut

/// Rhythmic gate ("transformer"): chops the sound on a beat division.
#[derive(Debug, Default)]
pub struct Cut {
    depth: f32,
    division: f64,
    phase: f64,
    gain: f32,
}

impl AudioEffect for Cut {
    fn kind(&self) -> EffectKind {
        EffectKind::Cut
    }
    fn set_param(&mut self, index: usize, value: f32) {
        match index {
            0 => self.depth = value.clamp(0.0, 1.0),
            _ => self.division = beat_division(value * 0.67), // up to 1 beat
        }
    }
    fn process(&mut self, buf: &mut [f32], ctx: &FxContext) {
        let period = ctx.beat() * self.division.max(0.125) * f64::from(ctx.sample_rate);
        let inc = 1.0 / period;
        // ~2 ms smoothing so the gate doesn't click.
        let smooth = 1.0 - (-1.0 / (0.002 * ctx.sample_rate as f32)).exp();
        for frame in buf.as_chunks_mut::<2>().0 {
            let target = if self.phase < 0.5 {
                1.0
            } else {
                1.0 - self.depth
            };
            self.gain += (target - self.gain) * smooth;
            frame[0] *= self.gain;
            frame[1] *= self.gain;
            self.phase = (self.phase + inc) % 1.0;
        }
    }
    fn reset(&mut self) {
        self.phase = 0.0;
        self.gain = 1.0;
    }
}

// ---------------------------------------------------------------- Distortion

#[derive(Debug, Default)]
pub struct Distortion {
    drive: f32,
    tone: f32,
    lp: [f32; 2],
}

impl AudioEffect for Distortion {
    fn kind(&self) -> EffectKind {
        EffectKind::Distortion
    }
    fn set_param(&mut self, index: usize, value: f32) {
        match index {
            0 => self.drive = value.clamp(0.0, 1.0),
            _ => self.tone = value.clamp(0.0, 1.0),
        }
    }
    fn process(&mut self, buf: &mut [f32], ctx: &FxContext) {
        let gain = 1.0 + self.drive * 30.0;
        let makeup = 1.0 / (1.0 + self.drive * 3.0);
        let fc = 800.0 + self.tone * 12_000.0;
        let alpha = 1.0 - (-TAU * fc / ctx.sample_rate as f32).exp();
        for frame in buf.as_chunks_mut::<2>().0 {
            for (ch, sample) in frame.iter_mut().enumerate() {
                let shaped = (*sample * gain).tanh() * makeup;
                self.lp[ch] += alpha * (shaped - self.lp[ch]);
                *sample = self.lp[ch];
            }
        }
    }
    fn reset(&mut self) {
        self.lp = [0.0; 2];
    }
}

// ---------------------------------------------------------------- Bitcrusher

#[derive(Debug, Default)]
pub struct Bitcrusher {
    crush: f32,
    mix: f32,
    hold: [f32; 2],
    counter: f32,
}

impl AudioEffect for Bitcrusher {
    fn kind(&self) -> EffectKind {
        EffectKind::Bitcrusher
    }
    fn set_param(&mut self, index: usize, value: f32) {
        match index {
            0 => self.crush = value.clamp(0.0, 1.0),
            _ => self.mix = value.clamp(0.0, 1.0),
        }
    }
    fn process(&mut self, buf: &mut [f32], _ctx: &FxContext) {
        let bits = 16.0 - self.crush * 13.0; // 16 → 3 bits
        let levels = 2f32.powf(bits);
        let downsample = 1.0 + self.crush * 24.0;
        for frame in buf.as_chunks_mut::<2>().0 {
            self.counter += 1.0;
            if self.counter >= downsample {
                self.counter -= downsample;
                for ch in 0..2 {
                    self.hold[ch] = (frame[ch] * levels).round() / levels;
                }
            }
            for ch in 0..2 {
                frame[ch] = frame[ch] * (1.0 - self.mix) + self.hold[ch] * self.mix;
            }
        }
    }
    fn reset(&mut self) {
        self.hold = [0.0; 2];
        self.counter = 0.0;
    }
}

// ---------------------------------------------------------------- Noise

/// White-noise riser/sweeper layered on top of the signal.
#[derive(Debug)]
pub struct Noise {
    level: f32,
    sweep: f32,
    seed: u32,
    hp: [f32; 2],
    prev: [f32; 2],
}

impl Default for Noise {
    fn default() -> Self {
        Self {
            level: 0.4,
            sweep: 0.5,
            seed: 0x9E37_79B9,
            hp: [0.0; 2],
            prev: [0.0; 2],
        }
    }
}

impl AudioEffect for Noise {
    fn kind(&self) -> EffectKind {
        EffectKind::Noise
    }
    fn set_param(&mut self, index: usize, value: f32) {
        match index {
            0 => self.level = value.clamp(0.0, 1.0),
            _ => self.sweep = value.clamp(0.0, 1.0),
        }
    }
    fn process(&mut self, buf: &mut [f32], ctx: &FxContext) {
        // One-pole high-pass, corner from 100 Hz to 10 kHz.
        let fc = 100.0 * 100f32.powf(self.sweep);
        let a = (-TAU * fc / ctx.sample_rate as f32).exp();
        for frame in buf.as_chunks_mut::<2>().0 {
            for ch in 0..2 {
                self.seed ^= self.seed << 13;
                self.seed ^= self.seed >> 17;
                self.seed ^= self.seed << 5;
                let white = self.seed as f32 / u32::MAX as f32 * 2.0 - 1.0;
                self.hp[ch] = a * (self.hp[ch] + white - self.prev[ch]);
                self.prev[ch] = white;
                frame[ch] += self.hp[ch] * self.level * 0.25;
            }
        }
    }
    fn reset(&mut self) {
        self.hp = [0.0; 2];
        self.prev = [0.0; 2];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CTX: FxContext = FxContext {
        sample_rate: 48_000,
        beat_secs: Some(0.5),
    };

    fn impulse(frames: usize) -> Vec<f32> {
        let mut buf = vec![0.0; frames * 2];
        buf[0] = 1.0;
        buf[1] = 1.0;
        buf
    }

    #[test]
    fn every_effect_is_finite_and_bounded() {
        for kind in EffectKind::ALL {
            let mut fx = kind.create(48_000);
            assert_eq!(fx.kind(), kind);
            let mut buf: Vec<f32> = (0..48_000)
                .flat_map(|i| {
                    let s = (i as f32 * 0.05).sin() * 0.5;
                    [s, s]
                })
                .collect();
            fx.process(&mut buf, &CTX);
            let peak = buf.iter().fold(0.0_f32, |p, s| p.max(s.abs()));
            assert!(peak.is_finite(), "{} produced NaN", kind.name());
            assert!(peak < 4.0, "{} blew up: {peak}", kind.name());
            fx.reset();
        }
    }

    #[test]
    fn echo_repeats_after_the_beat_division() {
        let mut fx = EffectKind::Echo.create(48_000);
        fx.set_param(0, 1.0);
        fx.set_param(1, beat_param(1.0)); // 1 beat = 0.5 s = 24 000 frames
        let mut buf = impulse(30_000);
        fx.process(&mut buf, &CTX);
        let echo_at = buf
            .as_chunks::<2>()
            .0
            .iter()
            .enumerate()
            .skip(10)
            .max_by(|a, b| a.1[0].abs().total_cmp(&b.1[0].abs()))
            .map(|(i, _)| i)
            .unwrap();
        assert!((echo_at as i64 - 24_000).abs() <= 2, "echo at {echo_at}");
    }

    #[test]
    fn cut_gates_on_the_beat() {
        let mut fx = EffectKind::Cut.create(48_000);
        fx.set_param(0, 1.0);
        let mut buf = vec![1.0; 48_000 * 2];
        fx.process(&mut buf, &CTX);
        let min = buf.iter().fold(1.0_f32, |m, s| m.min(*s));
        assert!(min < 0.01, "gate never closed");
    }

    /// Finds the parameter value giving `division` beats.
    fn beat_param(division: f64) -> f32 {
        (0..=100)
            .map(|i| i as f32 / 100.0)
            .find(|v| beat_division(*v) == division)
            .unwrap()
    }
}
