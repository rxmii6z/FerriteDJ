//! In-memory representation of a decoded track.

use std::path::PathBuf;

use crate::analysis::{self, BeatGrid, WavePoint};
use crate::key::MusicalKey;

/// Number of points in the overview waveform computed for every track.
pub const WAVEFORM_POINTS: usize = 1024;

/// A fully decoded track, held in memory as interleaved stereo `f32` samples.
///
/// Tracks are shared between the UI and the audio thread through an `Arc`,
/// so they are immutable once created.
#[derive(Debug)]
pub struct Track {
    /// Interleaved stereo samples (`L, R, L, R, ...`) in the range `[-1.0, 1.0]`.
    samples: Vec<f32>,
    /// Native sample rate of the decoded audio, in Hz.
    sample_rate: u32,
    /// Human readable title (currently derived from the file name).
    pub title: String,
    /// Artist, when known.
    pub artist: Option<String>,
    /// Where the track was loaded from, if it comes from a file.
    pub path: Option<PathBuf>,
    /// Peak amplitude per bucket, `WAVEFORM_POINTS` values in `[0.0, 1.0]`.
    waveform: Vec<f32>,
    /// Zoomed waveform, `analysis::DETAIL_RATE` points per second.
    detail: Vec<WavePoint>,
    /// Detected tempo and beat grid.
    grid: Option<BeatGrid>,
    /// Detected (or tagged) musical key.
    pub key: Option<MusicalKey>,
    /// Auto-gain correction, in dB.
    pub gain_db: f32,
    /// First and last audible moments, in seconds.
    audible: (f64, f64),
}

impl Track {
    /// Builds a track from interleaved stereo samples.
    ///
    /// # Panics
    ///
    /// Panics if `samples.len()` is odd or `sample_rate` is zero.
    pub fn from_stereo(samples: Vec<f32>, sample_rate: u32, title: impl Into<String>) -> Self {
        assert!(
            samples.len().is_multiple_of(2),
            "stereo samples must come in pairs"
        );
        assert!(sample_rate > 0, "sample rate must be positive");
        let waveform = compute_waveform(&samples, WAVEFORM_POINTS);
        let analysis = analysis::analyze(&samples, sample_rate);
        Self {
            samples,
            sample_rate,
            title: title.into(),
            artist: None,
            path: None,
            waveform,
            detail: analysis.detail,
            grid: analysis.grid,
            key: analysis.key,
            gain_db: analysis.gain_db,
            audible: analysis.audible,
        }
    }

    /// Interleaved stereo samples.
    pub fn samples(&self) -> &[f32] {
        &self.samples
    }

    /// Native sample rate, in Hz.
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Number of stereo frames.
    pub fn frames(&self) -> usize {
        self.samples.len() / 2
    }

    /// Duration in seconds.
    pub fn duration_secs(&self) -> f64 {
        self.frames() as f64 / f64::from(self.sample_rate)
    }

    /// Overview waveform: one peak value per bucket, in `[0.0, 1.0]`.
    pub fn waveform(&self) -> &[f32] {
        &self.waveform
    }

    /// Zoomed waveform, [`analysis::DETAIL_RATE`] points per second.
    pub fn detail(&self) -> &[WavePoint] {
        &self.detail
    }

    /// Detected beat grid, if the track has a clear tempo.
    pub fn beat_grid(&self) -> Option<BeatGrid> {
        self.grid
    }

    /// Replaces the beat grid (e.g. with one saved in the library).
    pub fn set_beat_grid(&mut self, grid: Option<BeatGrid>) {
        self.grid = grid;
    }

    /// First and last audible moments, in seconds (silence trimmed).
    pub fn audible_secs(&self) -> (f64, f64) {
        self.audible
    }

    /// Detected tempo at normal speed.
    pub fn bpm(&self) -> Option<f64> {
        self.grid.map(|g| g.bpm)
    }

    /// Returns the stereo frame at `index`, or silence past the end.
    #[inline]
    pub(crate) fn frame(&self, index: usize) -> (f32, f32) {
        match self.samples.get(index * 2..index * 2 + 2) {
            Some(&[l, r]) => (l, r),
            _ => (0.0, 0.0),
        }
    }
}

/// Splits the track into `points` buckets and keeps the peak of each one.
fn compute_waveform(samples: &[f32], points: usize) -> Vec<f32> {
    let frames = samples.len() / 2;
    if frames == 0 || points == 0 {
        return vec![0.0; points];
    }
    (0..points)
        .map(|i| {
            let start = i * frames / points;
            let end = ((i + 1) * frames / points).max(start + 1).min(frames);
            samples[start * 2..end * 2]
                .iter()
                .fold(0.0_f32, |peak, s| peak.max(s.abs()))
                .min(1.0)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duration_and_frames() {
        let track = Track::from_stereo(vec![0.0; 44_100 * 2], 44_100, "silence");
        assert_eq!(track.frames(), 44_100);
        assert!((track.duration_secs() - 1.0).abs() < 1e-9);
    }

    #[test]
    fn waveform_tracks_peaks() {
        // First half silent, second half at full scale.
        let mut samples = vec![0.0; 2000];
        samples.extend(std::iter::repeat_n(0.8, 2000));
        let track = Track::from_stereo(samples, 1000, "half");
        let wf = track.waveform();
        assert_eq!(wf.len(), WAVEFORM_POINTS);
        assert_eq!(wf[0], 0.0);
        assert!((wf[WAVEFORM_POINTS - 1] - 0.8).abs() < 1e-6);
    }

    #[test]
    fn frame_past_end_is_silent() {
        let track = Track::from_stereo(vec![0.5, -0.5], 48_000, "one");
        assert_eq!(track.frame(0), (0.5, -0.5));
        assert_eq!(track.frame(1), (0.0, 0.0));
    }
}
