//! Musical key: detection, notation (musical and Camelot) and harmonic
//! compatibility.
//!
//! Detection builds a chromagram (energy per pitch class) with Goertzel
//! filters tuned to the notes of four octaves, then correlates it with the
//! Krumhansl–Kessler major and minor key profiles.

use std::fmt;

const NOTE_NAMES: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];

/// Krumhansl–Kessler probe-tone profiles, starting on the tonic.
const MAJOR_PROFILE: [f32; 12] = [
    6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88,
];
const MINOR_PROFILE: [f32; 12] = [
    6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17,
];

/// A musical key: tonic pitch class (0 = C … 11 = B) and mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MusicalKey {
    pub tonic: u8,
    pub minor: bool,
}

/// How two keys relate for harmonic mixing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyMatch {
    /// Same key.
    Same,
    /// Adjacent on the Camelot wheel, or relative major/minor.
    Compatible,
    /// Clashing keys.
    Clash,
}

impl MusicalKey {
    pub fn new(tonic: u8, minor: bool) -> Self {
        Self {
            tonic: tonic % 12,
            minor,
        }
    }

    /// Musical name, e.g. `"A#m"` or `"F"`.
    pub fn name(self) -> String {
        format!(
            "{}{}",
            NOTE_NAMES[usize::from(self.tonic)],
            if self.minor { "m" } else { "" }
        )
    }

    /// Camelot wheel number (1–12).
    pub fn camelot_number(self) -> u8 {
        // Minor keys share the number of their relative major.
        let major_tonic = if self.minor {
            (self.tonic + 3) % 12
        } else {
            self.tonic
        };
        (major_tonic * 7 % 12 + 7) % 12 + 1
    }

    /// Camelot notation, e.g. `"8A"` (A minor) or `"8B"` (C major).
    pub fn camelot(self) -> String {
        format!(
            "{}{}",
            self.camelot_number(),
            if self.minor { 'A' } else { 'B' }
        )
    }

    /// Key after a pitch change of `semitones`.
    pub fn shifted(self, semitones: i32) -> Self {
        Self::new(
            (i32::from(self.tonic) + semitones).rem_euclid(12) as u8,
            self.minor,
        )
    }

    /// Key of a track played `ratio` times faster without key lock.
    pub fn at_speed(self, ratio: f64) -> Self {
        if ratio <= 0.0 {
            return self;
        }
        self.shifted((12.0 * ratio.log2()).round() as i32)
    }

    /// Harmonic relation between two keys (Camelot rules).
    pub fn matches(self, other: Self) -> KeyMatch {
        if self == other {
            return KeyMatch::Same;
        }
        let a = i32::from(self.camelot_number());
        let b = i32::from(other.camelot_number());
        let distance = (a - b).rem_euclid(12).min((b - a).rem_euclid(12));
        if (self.minor == other.minor && distance == 1) || (self.minor != other.minor && a == b) {
            KeyMatch::Compatible
        } else {
            KeyMatch::Clash
        }
    }

    /// Parses keys written by DJ tools and taggers: `"8A"`, `"12B"`,
    /// `"Am"`, `"A min"`, `"Bb"`, `"F#m"`, `"Ebminor"`, `"C major"`.
    pub fn parse(text: &str) -> Option<Self> {
        let t = text.trim();
        if t.is_empty() {
            return None;
        }
        // Camelot.
        let upper = t.to_ascii_uppercase();
        if let Some(letter) = upper.chars().last()
            && (letter == 'A' || letter == 'B')
            && let Ok(n) = upper[..upper.len() - 1].trim().parse::<u8>()
            && (1..=12).contains(&n)
        {
            let minor = letter == 'A';
            let major_tonic =
                (0..12u8).find(|&pc| MusicalKey::new(pc, false).camelot_number() == n)?;
            let tonic = if minor {
                (major_tonic + 9) % 12
            } else {
                major_tonic
            };
            return Some(Self::new(tonic, minor));
        }
        // Musical notation.
        let mut chars = t.chars();
        let letter = chars.next()?.to_ascii_uppercase();
        let mut tonic: i32 = match letter {
            'C' => 0,
            'D' => 2,
            'E' => 4,
            'F' => 5,
            'G' => 7,
            'A' => 9,
            'B' => 11,
            _ => return None,
        };
        let rest: String = chars.collect();
        let mut rest = rest.trim_start();
        if let Some(r) = rest.strip_prefix('#').or_else(|| rest.strip_prefix('♯')) {
            tonic += 1;
            rest = r;
        } else if let Some(r) = rest.strip_prefix('b').or_else(|| rest.strip_prefix('♭')) {
            tonic -= 1;
            rest = r;
        }
        let rest = rest.trim().to_ascii_lowercase();
        let minor = match rest.as_str() {
            "" | "maj" | "major" | "dur" => false,
            "m" | "min" | "minor" | "moll" => true,
            _ => return None,
        };
        Some(Self::new(tonic.rem_euclid(12) as u8, minor))
    }
}

impl fmt::Display for MusicalKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.name())
    }
}

/// Estimates the key of interleaved stereo audio. Returns `None` for silence
/// or material too short to tell.
pub fn detect_key(stereo: &[f32], sample_rate: u32) -> Option<MusicalKey> {
    // Mono, decimated to roughly 11 kHz: notes above ~2 kHz are not needed.
    let decimation = (sample_rate / 11_025).max(1) as usize;
    let rate = f64::from(sample_rate) / decimation as f64;
    let frames = stereo.len() / 2;
    // Analyse at most two minutes from the middle of the track.
    let max_frames = (f64::from(sample_rate) * 120.0) as usize;
    let start = frames.saturating_sub(max_frames) / 2;
    let end = (start + max_frames).min(frames);
    let mono: Vec<f32> = stereo[start * 2..end * 2]
        .chunks(decimation * 2)
        .map(|c| c.iter().sum::<f32>() / c.len() as f32)
        .collect();

    const BLOCK: usize = 4096;
    if mono.len() < BLOCK * 4 {
        return None;
    }

    // Goertzel coefficients for C3 (130.8 Hz) to B6 (1975.5 Hz).
    let coefficients: Vec<(usize, f32)> = (0..48)
        .map(|i| {
            let midi = 48 + i;
            let freq = 440.0 * 2f64.powf((f64::from(midi) - 69.0) / 12.0);
            let w = std::f64::consts::TAU * freq / rate;
            ((midi % 12) as usize, (2.0 * w.cos()) as f32)
        })
        .collect();

    let window: Vec<f32> = (0..BLOCK)
        .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / BLOCK as f32).cos())
        .collect();

    let mut chroma = [0.0_f64; 12];
    for block in mono.as_chunks::<BLOCK>().0.iter().step_by(2) {
        let mut frame_chroma = [0.0_f32; 12];
        for &(pc, coeff) in &coefficients {
            let (mut s1, mut s2) = (0.0_f32, 0.0_f32);
            for (x, w) in block.iter().zip(&window) {
                let s0 = x * w + coeff * s1 - s2;
                s2 = s1;
                s1 = s0;
            }
            let power = s1 * s1 + s2 * s2 - coeff * s1 * s2;
            frame_chroma[pc] += power.max(0.0).sqrt();
        }
        // Normalise each block so loud passages don't dominate.
        let total: f32 = frame_chroma.iter().sum();
        if total > 1e-6 {
            for (c, f) in chroma.iter_mut().zip(frame_chroma) {
                *c += f64::from(f / total);
            }
        }
    }
    if chroma.iter().sum::<f64>() <= 1e-9 {
        return None;
    }

    let mut best = (MusicalKey::new(0, false), f64::MIN);
    for tonic in 0..12u8 {
        for minor in [false, true] {
            let profile = if minor {
                &MINOR_PROFILE
            } else {
                &MAJOR_PROFILE
            };
            let r = correlation(&chroma, profile, usize::from(tonic));
            if r > best.1 {
                best = (MusicalKey::new(tonic, minor), r);
            }
        }
    }
    Some(best.0)
}

/// Pearson correlation between `chroma` and `profile` rotated to `tonic`.
fn correlation(chroma: &[f64; 12], profile: &[f32; 12], tonic: usize) -> f64 {
    let p = |i: usize| f64::from(profile[(i + 12 - tonic) % 12]);
    let mean_c = chroma.iter().sum::<f64>() / 12.0;
    let mean_p = profile.iter().map(|&v| f64::from(v)).sum::<f64>() / 12.0;
    let (mut num, mut dc, mut dp) = (0.0, 0.0, 0.0);
    for (i, &c) in chroma.iter().enumerate() {
        let a = c - mean_c;
        let b = p(i) - mean_p;
        num += a * b;
        dc += a * a;
        dp += b * b;
    }
    if dc <= 0.0 || dp <= 0.0 {
        return 0.0;
    }
    num / (dc * dp).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camelot_numbers() {
        assert_eq!(MusicalKey::new(0, false).camelot(), "8B"); // C
        assert_eq!(MusicalKey::new(9, true).camelot(), "8A"); // Am
        assert_eq!(MusicalKey::new(7, false).camelot(), "9B"); // G
        assert_eq!(MusicalKey::new(4, true).camelot(), "9A"); // Em
        assert_eq!(MusicalKey::new(5, false).camelot(), "7B"); // F
        assert_eq!(MusicalKey::new(11, false).camelot(), "1B"); // B
        assert_eq!(MusicalKey::new(8, true).camelot(), "1A"); // G#m
    }

    #[test]
    fn parse_round_trips() {
        for tonic in 0..12 {
            for minor in [false, true] {
                let key = MusicalKey::new(tonic, minor);
                assert_eq!(MusicalKey::parse(&key.camelot()), Some(key));
                assert_eq!(MusicalKey::parse(&key.name()), Some(key));
            }
        }
        assert_eq!(MusicalKey::parse("Bb"), Some(MusicalKey::new(10, false)));
        assert_eq!(
            MusicalKey::parse("Eb minor"),
            Some(MusicalKey::new(3, true))
        );
        assert_eq!(MusicalKey::parse("a min"), Some(MusicalKey::new(9, true)));
        assert_eq!(MusicalKey::parse("12a"), Some(MusicalKey::new(1, true)));
        assert_eq!(MusicalKey::parse("H"), None);
        assert_eq!(MusicalKey::parse(""), None);
    }

    #[test]
    fn harmonic_matching() {
        let am = MusicalKey::new(9, true);
        assert_eq!(am.matches(am), KeyMatch::Same);
        assert_eq!(am.matches(MusicalKey::new(0, false)), KeyMatch::Compatible); // 8B
        assert_eq!(am.matches(MusicalKey::new(4, true)), KeyMatch::Compatible); // 9A
        assert_eq!(am.matches(MusicalKey::new(2, true)), KeyMatch::Compatible); // 7A
        assert_eq!(am.matches(MusicalKey::new(1, false)), KeyMatch::Clash);
        // 12A and 1A are neighbours on the wheel.
        let a12 = MusicalKey::parse("12A").unwrap();
        assert_eq!(
            a12.matches(MusicalKey::parse("1A").unwrap()),
            KeyMatch::Compatible
        );
    }

    #[test]
    fn shifting_keys() {
        let c = MusicalKey::new(0, false);
        assert_eq!(c.shifted(2).name(), "D");
        assert_eq!(c.shifted(-1).name(), "B");
        assert_eq!(c.at_speed(2f64.powf(1.0 / 12.0)).name(), "C#");
        assert_eq!(c.at_speed(1.02), c);
    }

    /// Synthesises a chord progression in a key and checks detection.
    fn chord_track(chords: &[[f64; 3]], rate: u32) -> Vec<f32> {
        let secs_per_chord = 2.0;
        let mut out = Vec::new();
        for _ in 0..3 {
            for chord in chords {
                let n = (secs_per_chord * f64::from(rate)) as usize;
                for i in 0..n {
                    let t = i as f64 / f64::from(rate);
                    let s: f64 = chord
                        .iter()
                        .map(|&midi| {
                            let f = 440.0 * 2f64.powf((midi - 69.0) / 12.0);
                            (t * f * std::f64::consts::TAU).sin()
                        })
                        .sum::<f64>()
                        * 0.2;
                    out.push(s as f32);
                    out.push(s as f32);
                }
            }
        }
        out
    }

    #[test]
    fn detects_a_minor() {
        // Am – F – C – G with the tonic chord twice.
        let chords = [
            [57.0, 60.0, 64.0],
            [53.0, 57.0, 60.0],
            [57.0, 60.0, 64.0],
            [55.0, 59.0, 62.0],
            [52.0, 57.0, 60.0],
        ];
        let audio = chord_track(&chords, 22_050);
        assert_eq!(detect_key(&audio, 22_050), Some(MusicalKey::new(9, true)));
    }

    #[test]
    fn detects_g_major() {
        // G – C – D – G.
        let chords = [
            [55.0, 59.0, 62.0],
            [60.0, 64.0, 67.0],
            [62.0, 66.0, 69.0],
            [55.0, 59.0, 62.0],
        ];
        let audio = chord_track(&chords, 22_050);
        assert_eq!(detect_key(&audio, 22_050), Some(MusicalKey::new(7, false)));
    }

    #[test]
    fn silence_has_no_key() {
        assert_eq!(detect_key(&vec![0.0; 22_050 * 20], 22_050), None);
    }
}
