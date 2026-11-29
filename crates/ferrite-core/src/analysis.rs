//! Track analysis: detailed waveform and tempo (BPM) detection.
//!
//! Everything here runs off the audio thread, when a track is created.

/// Resolution of the detailed (zoomed) waveform, in points per second.
pub const DETAIL_RATE: f64 = 200.0;

/// Tempo range the detector reports. Tracks outside it are folded in by
/// halving or doubling (e.g. 174 BPM drum & bass reads as 87).
pub const MIN_BPM: f64 = 80.0;
pub const MAX_BPM: f64 = 160.0;

/// One point of the detailed waveform: peak amplitude of the low (bass) band
/// and of everything above it, both in `0.0..=1.0`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct WavePoint {
    pub low: f32,
    pub high: f32,
}

/// Detected tempo and beat grid.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BeatGrid {
    pub bpm: f64,
    /// Position of the first beat, in seconds.
    pub first_beat_secs: f64,
}

impl BeatGrid {
    /// Length of one beat, in seconds.
    pub fn beat_secs(&self) -> f64 {
        60.0 / self.bpm
    }

    /// Time of the closest beat at or before `secs`.
    pub fn beat_at_or_before(&self, secs: f64) -> f64 {
        let beats = ((secs - self.first_beat_secs) / self.beat_secs()).floor();
        self.first_beat_secs + beats * self.beat_secs()
    }
}

/// Loudness the auto gain aims for (RMS, dBFS).
pub const TARGET_RMS_DB: f32 = -12.0;

/// Level below which audio counts as silence (≈ −40 dBFS).
const SILENCE: f32 = 0.01;

/// Output of [`analyze`].
pub struct Analysis {
    pub detail: Vec<WavePoint>,
    pub grid: Option<BeatGrid>,
    pub key: Option<crate::key::MusicalKey>,
    /// Gain that brings the track to [`TARGET_RMS_DB`], clamped to ±12 dB.
    pub gain_db: f32,
    /// First and last audible moments, in seconds.
    pub audible: (f64, f64),
}

/// Computes the detailed waveform and the beat grid of interleaved stereo audio.
pub fn analyze(stereo: &[f32], sample_rate: u32) -> Analysis {
    let rate = f64::from(sample_rate);
    let frames = stereo.len() / 2;
    let bucket = ((rate / DETAIL_RATE).round() as usize).max(1);
    let env_rate = rate / bucket as f64;

    // One-pole low-pass at ~150 Hz splits kick/bass from the rest.
    let alpha = 1.0 - (-std::f64::consts::TAU * 150.0 / rate).exp() as f32;
    let mut lp = 0.0_f32;

    let mut detail = Vec::with_capacity(frames / bucket + 1);
    let mut low_energy = Vec::with_capacity(frames / bucket + 1);
    let mut sum_squares = 0.0_f64;
    let mut first_loud: Option<usize> = None;
    let mut last_loud = 0;

    for (index, chunk) in stereo.chunks(bucket * 2).enumerate() {
        let mut point = WavePoint::default();
        let mut energy = 0.0_f32;
        let mut peak = 0.0_f32;
        for frame in chunk.as_chunks::<2>().0 {
            let mono = (frame[0] + frame[1]) * 0.5;
            sum_squares += f64::from(frame[0] * frame[0] + frame[1] * frame[1]);
            peak = peak.max(frame[0].abs()).max(frame[1].abs());
            lp += alpha * (mono - lp);
            let high = mono - lp;
            point.low = point.low.max(lp.abs());
            point.high = point.high.max(high.abs());
            energy += lp * lp;
        }
        if peak > SILENCE {
            first_loud.get_or_insert(index);
            last_loud = index + 1;
        }
        point.low = point.low.min(1.0);
        point.high = point.high.min(1.0);
        detail.push(point);
        low_energy.push((energy / (chunk.len() / 2).max(1) as f32).sqrt());
    }

    // Onset strength: positive change of the low-band energy (kicks).
    let onset: Vec<f32> = std::iter::once(0.0)
        .chain(low_energy.windows(2).map(|w| (w[1] - w[0]).max(0.0)))
        .collect();

    let rms = (sum_squares / (frames.max(1) * 2) as f64).sqrt() as f32;
    let gain_db = if rms > 1e-5 {
        (TARGET_RMS_DB - 20.0 * rms.log10()).clamp(-12.0, 12.0)
    } else {
        0.0
    };
    let to_secs = |i: usize| (i * bucket).min(frames) as f64 / rate;
    let audible = match first_loud {
        Some(first) => (to_secs(first), to_secs(last_loud)),
        None => (0.0, frames as f64 / rate),
    };

    Analysis {
        detail,
        grid: detect_beat_grid(&onset, env_rate),
        key: crate::key::detect_key(stereo, sample_rate),
        gain_db,
        audible,
    }
}

/// Estimates the tempo from an onset envelope sampled at `env_rate` Hz.
pub fn detect_beat_grid(onset: &[f32], env_rate: f64) -> Option<BeatGrid> {
    // Need a few seconds of material to say anything meaningful.
    if onset.len() < (env_rate * 6.0) as usize {
        return None;
    }

    // Analyse at most 90 s from the middle of the track: intros and outros
    // are often beatless.
    let max_len = (env_rate * 90.0) as usize;
    let start = onset.len().saturating_sub(max_len) / 2;
    let window = &onset[start..(start + max_len).min(onset.len())];

    let mean = window.iter().sum::<f32>() / window.len() as f32;
    if mean <= 1e-6 {
        return None;
    }

    let score = |bpm: f64| comb_score(window, 60.0 * env_rate / bpm);

    // Coarse search, then refine around the best candidate.
    let mut best = (MIN_BPM, f64::MIN);
    let mut bpm = MIN_BPM;
    while bpm <= MAX_BPM {
        let s = score(bpm);
        if s > best.1 {
            best = (bpm, s);
        }
        bpm += 0.25;
    }
    let coarse = best.0;
    let mut bpm = coarse - 0.3;
    while bpm <= coarse + 0.3 {
        let s = score(bpm);
        if s > best.1 {
            best = (bpm, s);
        }
        bpm += 0.01;
    }

    // Peak must clearly stand out from the envelope's background level.
    if best.1 < (mean * mean) as f64 * 1.2 {
        return None;
    }

    let mut bpm = best.0;
    // Most dance music sits on an integer tempo.
    if (bpm - bpm.round()).abs() < 0.15 {
        bpm = bpm.round();
    } else {
        bpm = (bpm * 100.0).round() / 100.0;
    }

    let first_beat_secs = find_phase(onset, 60.0 * env_rate / bpm) / env_rate;
    Some(BeatGrid {
        bpm,
        first_beat_secs,
    })
}

/// Autocorrelation at the beat period and its first multiples.
fn comb_score(onset: &[f32], period: f64) -> f64 {
    // Long lags (8, 16 beats) are what make the estimate precise: an error
    // of 0.1 BPM shifts the 16th beat far more than the first one.
    const MULTIPLES: [(f64, f64); 6] = [
        (1.0, 1.0),
        (2.0, 0.8),
        (3.0, 0.5),
        (4.0, 0.7),
        (8.0, 0.6),
        (16.0, 0.5),
    ];
    MULTIPLES
        .iter()
        .map(|&(k, w)| w * autocorrelation(onset, period * k))
        .sum::<f64>()
        / MULTIPLES.iter().map(|m| m.1).sum::<f64>()
}

/// Mean of `o[n] * o[n + lag]` with a fractional `lag` (linear interpolation).
fn autocorrelation(onset: &[f32], lag: f64) -> f64 {
    let whole = lag.floor() as usize;
    let frac = (lag - whole as f64) as f32;
    if whole + 1 >= onset.len() {
        return 0.0;
    }
    let count = onset.len() - whole - 1;
    let sum: f64 = (0..count)
        .map(|n| {
            let shifted = onset[n + whole] * (1.0 - frac) + onset[n + whole + 1] * frac;
            f64::from(onset[n] * shifted)
        })
        .sum();
    sum / count as f64
}

/// Finds the offset (in envelope samples) of the beat grid within one period.
fn find_phase(onset: &[f32], period: f64) -> f64 {
    let steps = period.ceil() as usize;
    let mut best = (0.0, f32::MIN);
    for step in 0..steps {
        let phase = step as f64;
        let mut sum = 0.0;
        let mut t = phase;
        while (t as usize) < onset.len() {
            sum += onset[t as usize];
            t += period;
        }
        if sum > best.1 {
            best = (phase, sum);
        }
    }
    // The detected onset is a little late compared to the actual attack.
    let phase = best.0 - 1.0;
    // A phase right at the end of the period is really a beat at 0.
    if phase > period - 3.0 || phase < 0.0 {
        0.0
    } else {
        phase
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Synthesises a kick drum pattern at `bpm`, starting `offset` seconds in.
    fn kick_track(bpm: f64, seconds: f64, offset: f64, rate: u32) -> Vec<f32> {
        let frames = (seconds * f64::from(rate)) as usize;
        let beat = 60.0 / bpm;
        let mut out = Vec::with_capacity(frames * 2);
        for i in 0..frames {
            let t = i as f64 / f64::from(rate);
            let since = if t >= offset {
                (t - offset) % beat
            } else {
                1e9
            };
            let env = (-since * 25.0).exp();
            let kick = (since * 55.0 * std::f64::consts::TAU).sin() * env;
            // Some steady hi-frequency content that must not confuse the detector.
            let hiss = (t * 7000.0 * std::f64::consts::TAU).sin() * 0.05;
            let s = (kick * 0.8 + hiss) as f32;
            out.push(s);
            out.push(s);
        }
        out
    }

    #[test]
    fn detects_128_bpm() {
        let audio = kick_track(128.0, 30.0, 0.25, 22_050);
        let grid = analyze(&audio, 22_050).grid.expect("tempo should be found");
        assert!((grid.bpm - 128.0).abs() < 0.05, "got {}", grid.bpm);
        assert!(
            (grid.first_beat_secs - 0.25).abs() < 0.03,
            "first beat at {}",
            grid.first_beat_secs
        );
    }

    #[test]
    fn detects_non_integer_tempo() {
        let audio = kick_track(97.5, 30.0, 0.0, 22_050);
        let grid = analyze(&audio, 22_050).grid.expect("tempo should be found");
        assert!((grid.bpm - 97.5).abs() < 0.1, "got {}", grid.bpm);
    }

    #[test]
    fn silence_has_no_tempo() {
        let audio = vec![0.0; 22_050 * 2 * 10];
        assert!(analyze(&audio, 22_050).grid.is_none());
    }

    #[test]
    fn detail_resolution() {
        let audio = vec![0.0; 44_100 * 2];
        let detail = analyze(&audio, 44_100).detail;
        assert!((detail.len() as f64 - DETAIL_RATE).abs() <= 1.0);
    }

    #[test]
    fn beat_grid_math() {
        let grid = BeatGrid {
            bpm: 120.0,
            first_beat_secs: 0.1,
        };
        assert!((grid.beat_secs() - 0.5).abs() < 1e-12);
        assert!((grid.beat_at_or_before(1.35) - 1.1).abs() < 1e-9);
    }
}
