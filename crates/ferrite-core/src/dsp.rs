//! Channel strip DSP: trim, 3-band EQ and a DJ-style filter knob.
//!
//! Filters are RBJ "Audio EQ Cookbook" biquads. Coefficients are recomputed
//! only when a parameter changes; that is pure arithmetic, safe on the audio
//! thread.

use std::f64::consts::TAU;

/// EQ band centre/corner frequencies, in Hz.
const LOW_FREQ: f64 = 250.0;
const MID_FREQ: f64 = 1_200.0;
const HIGH_FREQ: f64 = 3_500.0;

/// Bands of the channel EQ.
pub const EQ_LOW: usize = 0;
pub const EQ_MID: usize = 1;
pub const EQ_HIGH: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Coeffs {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
}

impl Coeffs {
    const IDENTITY: Self = Self {
        b0: 1.0,
        b1: 0.0,
        b2: 0.0,
        a1: 0.0,
        a2: 0.0,
    };

    fn normalized(b0: f64, b1: f64, b2: f64, a0: f64, a1: f64, a2: f64) -> Self {
        Self {
            b0: (b0 / a0) as f32,
            b1: (b1 / a0) as f32,
            b2: (b2 / a0) as f32,
            a1: (a1 / a0) as f32,
            a2: (a2 / a0) as f32,
        }
    }

    fn low_shelf(fs: f64, f0: f64, gain_db: f64) -> Self {
        let a = 10f64.powf(gain_db / 40.0);
        let w0 = TAU * f0 / fs;
        let (sin, cos) = w0.sin_cos();
        let alpha = sin / 2.0 * std::f64::consts::SQRT_2;
        let k = 2.0 * a.sqrt() * alpha;
        Self::normalized(
            a * ((a + 1.0) - (a - 1.0) * cos + k),
            2.0 * a * ((a - 1.0) - (a + 1.0) * cos),
            a * ((a + 1.0) - (a - 1.0) * cos - k),
            (a + 1.0) + (a - 1.0) * cos + k,
            -2.0 * ((a - 1.0) + (a + 1.0) * cos),
            (a + 1.0) + (a - 1.0) * cos - k,
        )
    }

    fn high_shelf(fs: f64, f0: f64, gain_db: f64) -> Self {
        let a = 10f64.powf(gain_db / 40.0);
        let w0 = TAU * f0 / fs;
        let (sin, cos) = w0.sin_cos();
        let alpha = sin / 2.0 * std::f64::consts::SQRT_2;
        let k = 2.0 * a.sqrt() * alpha;
        Self::normalized(
            a * ((a + 1.0) + (a - 1.0) * cos + k),
            -2.0 * a * ((a - 1.0) + (a + 1.0) * cos),
            a * ((a + 1.0) + (a - 1.0) * cos - k),
            (a + 1.0) - (a - 1.0) * cos + k,
            2.0 * ((a - 1.0) - (a + 1.0) * cos),
            (a + 1.0) - (a - 1.0) * cos - k,
        )
    }

    fn peaking(fs: f64, f0: f64, q: f64, gain_db: f64) -> Self {
        let a = 10f64.powf(gain_db / 40.0);
        let w0 = TAU * f0 / fs;
        let (sin, cos) = w0.sin_cos();
        let alpha = sin / (2.0 * q);
        Self::normalized(
            1.0 + alpha * a,
            -2.0 * cos,
            1.0 - alpha * a,
            1.0 + alpha / a,
            -2.0 * cos,
            1.0 - alpha / a,
        )
    }

    fn lowpass(fs: f64, f0: f64, q: f64) -> Self {
        let w0 = TAU * f0.min(fs * 0.45) / fs;
        let (sin, cos) = w0.sin_cos();
        let alpha = sin / (2.0 * q);
        Self::normalized(
            (1.0 - cos) / 2.0,
            1.0 - cos,
            (1.0 - cos) / 2.0,
            1.0 + alpha,
            -2.0 * cos,
            1.0 - alpha,
        )
    }

    fn highpass(fs: f64, f0: f64, q: f64) -> Self {
        let w0 = TAU * f0.min(fs * 0.45) / fs;
        let (sin, cos) = w0.sin_cos();
        let alpha = sin / (2.0 * q);
        Self::normalized(
            (1.0 + cos) / 2.0,
            -(1.0 + cos),
            (1.0 + cos) / 2.0,
            1.0 + alpha,
            -2.0 * cos,
            1.0 - alpha,
        )
    }
}

/// Stereo biquad, transposed direct form II.
#[derive(Debug, Clone, Copy)]
struct Biquad {
    c: Coeffs,
    z: [[f32; 2]; 2],
}

impl Default for Biquad {
    fn default() -> Self {
        Self {
            c: Coeffs::IDENTITY,
            z: [[0.0; 2]; 2],
        }
    }
}

impl Biquad {
    #[inline]
    fn process(&mut self, x: f32, ch: usize) -> f32 {
        let c = &self.c;
        let z = &mut self.z[ch];
        let y = c.b0 * x + z[0];
        z[0] = c.b1 * x - c.a1 * y + z[1];
        z[1] = c.b2 * x - c.a2 * y;
        y
    }

    fn reset(&mut self) {
        self.z = [[0.0; 2]; 2];
    }
}

/// Maps an EQ knob (`-1.0..=1.0`, centre = flat) to a gain in dB.
/// Fully left is close to a kill (-30 dB), fully right is +6 dB.
pub fn eq_knob_to_db(value: f32) -> f64 {
    let v = f64::from(value.clamp(-1.0, 1.0));
    if v < 0.0 { v * 30.0 } else { v * 6.0 }
}

/// Per-deck channel strip: trim → 3-band EQ → filter.
#[derive(Debug, Clone)]
pub struct ChannelStrip {
    trim_db: f32,
    eq: [f32; 3],
    filter: f32,
    sample_rate: u32,
    bands: [Biquad; 3],
    filter_stage: Biquad,
    filter_active: bool,
}

impl Default for ChannelStrip {
    fn default() -> Self {
        Self {
            trim_db: 0.0,
            eq: [0.0; 3],
            filter: 0.0,
            sample_rate: 0,
            bands: [Biquad::default(); 3],
            filter_stage: Biquad::default(),
            filter_active: false,
        }
    }
}

impl ChannelStrip {
    /// Gain trim, in dB (`-12..=12`).
    pub fn set_trim_db(&mut self, db: f32) {
        self.trim_db = db.clamp(-12.0, 12.0);
    }

    /// Sets an EQ knob (`-1.0..=1.0`) for `band` (`EQ_LOW`, `EQ_MID`, `EQ_HIGH`).
    pub fn set_eq(&mut self, band: usize, value: f32) {
        if let Some(slot) = self.eq.get_mut(band) {
            *slot = value.clamp(-1.0, 1.0);
            self.update_eq(band);
        }
    }

    /// Filter knob: negative = low-pass, positive = high-pass, 0 = off.
    pub fn set_filter(&mut self, value: f32) {
        let was_active = self.filter_active;
        self.filter = value.clamp(-1.0, 1.0);
        self.update_filter();
        if self.filter_active && !was_active {
            self.filter_stage.reset();
        }
    }

    fn update_eq(&mut self, band: usize) {
        if self.sample_rate == 0 {
            return;
        }
        let fs = f64::from(self.sample_rate);
        let db = eq_knob_to_db(self.eq[band]);
        self.bands[band].c = match band {
            EQ_LOW => Coeffs::low_shelf(fs, LOW_FREQ, db),
            EQ_MID => Coeffs::peaking(fs, MID_FREQ, 0.7, db),
            _ => Coeffs::high_shelf(fs, HIGH_FREQ, db),
        };
    }

    fn update_filter(&mut self) {
        const DEAD_ZONE: f32 = 0.02;
        let v = self.filter;
        self.filter_active = v.abs() > DEAD_ZONE && self.sample_rate > 0;
        if !self.filter_active {
            return;
        }
        let fs = f64::from(self.sample_rate);
        let t = f64::from((v.abs() - DEAD_ZONE) / (1.0 - DEAD_ZONE));
        self.filter_stage.c = if v < 0.0 {
            // 20 kHz → 80 Hz, exponential sweep.
            Coeffs::lowpass(fs, 20_000.0 * (80.0f64 / 20_000.0).powf(t), 0.9)
        } else {
            // 20 Hz → 8 kHz.
            Coeffs::highpass(fs, 20.0 * (8_000.0f64 / 20.0).powf(t), 0.9)
        };
    }

    /// Processes interleaved stereo in place.
    pub fn process(&mut self, buf: &mut [f32], sample_rate: u32) {
        if sample_rate != self.sample_rate {
            self.sample_rate = sample_rate;
            for band in 0..3 {
                self.update_eq(band);
            }
            self.update_filter();
        }

        let trim = 10f32.powf(self.trim_db / 20.0);
        let eq_flat = self.eq.iter().all(|&v| v == 0.0);
        for frame in buf.as_chunks_mut::<2>().0 {
            for (ch, sample) in frame.iter_mut().enumerate() {
                let mut x = *sample * trim;
                if !eq_flat {
                    for band in &mut self.bands {
                        x = band.process(x, ch);
                    }
                }
                if self.filter_active {
                    x = self.filter_stage.process(x, ch);
                }
                *sample = x;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FS: u32 = 48_000;

    /// RMS of a sine at `freq` after going through `strip` (skipping the attack).
    fn sine_rms_through(strip: &mut ChannelStrip, freq: f64) -> f32 {
        let frames = FS as usize / 2;
        let mut buf: Vec<f32> = (0..frames)
            .flat_map(|i| {
                let s = (i as f64 / f64::from(FS) * freq * TAU).sin() as f32 * 0.5;
                [s, s]
            })
            .collect();
        strip.process(&mut buf, FS);
        let tail = &buf[buf.len() / 2..];
        (tail.iter().map(|s| s * s).sum::<f32>() / tail.len() as f32).sqrt()
    }

    const INPUT_RMS: f32 = 0.5 / std::f32::consts::SQRT_2;

    #[test]
    fn flat_strip_is_transparent() {
        let mut strip = ChannelStrip::default();
        let rms = sine_rms_through(&mut strip, 1000.0);
        assert!((rms - INPUT_RMS).abs() < 1e-3);
    }

    #[test]
    fn low_kill_removes_bass_only() {
        let mut strip = ChannelStrip::default();
        strip.set_eq(EQ_LOW, -1.0);
        assert!(sine_rms_through(&mut strip, 50.0) < INPUT_RMS * 0.1);
        let mut strip = ChannelStrip::default();
        strip.set_eq(EQ_LOW, -1.0);
        assert!(sine_rms_through(&mut strip, 8_000.0) > INPUT_RMS * 0.8);
    }

    #[test]
    fn filter_sweeps() {
        let mut lp = ChannelStrip::default();
        lp.set_filter(-1.0);
        assert!(sine_rms_through(&mut lp, 5_000.0) < INPUT_RMS * 0.05);

        let mut hp = ChannelStrip::default();
        hp.set_filter(1.0);
        assert!(sine_rms_through(&mut hp, 100.0) < INPUT_RMS * 0.05);
    }

    #[test]
    fn trim_boosts() {
        let mut strip = ChannelStrip::default();
        strip.set_trim_db(6.0);
        let rms = sine_rms_through(&mut strip, 1000.0);
        assert!((rms / INPUT_RMS - 1.995).abs() < 0.01);
    }
}
