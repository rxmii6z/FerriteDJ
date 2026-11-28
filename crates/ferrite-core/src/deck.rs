//! A single playback deck: transport, cue point, pitch and channel volume.
//!
//! A `Deck` lives on the audio thread and must never allocate or block while
//! rendering.

use std::sync::Arc;

use crate::track::Track;

/// Default pitch fader range (±8 %, the classic turntable range).
pub const DEFAULT_PITCH_RANGE: f32 = 0.08;

#[derive(Debug)]
pub struct Deck {
    track: Option<Arc<Track>>,
    /// Play head, in source frames. Fractional because of pitch/resampling.
    position: f64,
    cue: f64,
    playing: bool,
    /// Channel fader, `0.0..=1.0`.
    volume: f32,
    /// Relative speed change: `0.0` is normal speed, `0.08` is +8 %.
    pitch: f32,
}

impl Default for Deck {
    fn default() -> Self {
        Self {
            track: None,
            position: 0.0,
            cue: 0.0,
            playing: false,
            volume: 1.0,
            pitch: 0.0,
        }
    }
}

impl Deck {
    /// Loads a new track, stopping playback. Returns the previous track so the
    /// caller can free it outside the audio thread.
    pub fn load(&mut self, track: Arc<Track>) -> Option<Arc<Track>> {
        self.playing = false;
        self.position = 0.0;
        self.cue = 0.0;
        self.track.replace(track)
    }

    /// Ejects the current track. Returns it so it can be freed elsewhere.
    pub fn unload(&mut self) -> Option<Arc<Track>> {
        self.playing = false;
        self.position = 0.0;
        self.cue = 0.0;
        self.track.take()
    }

    pub fn track(&self) -> Option<&Arc<Track>> {
        self.track.as_ref()
    }

    pub fn is_playing(&self) -> bool {
        self.playing
    }

    pub fn play(&mut self) {
        if let Some(track) = &self.track {
            // Restart from the cue point when playing from the very end.
            if self.position >= track.frames() as f64 {
                self.position = self.cue;
            }
            self.playing = true;
        }
    }

    pub fn pause(&mut self) {
        self.playing = false;
    }

    pub fn toggle_play(&mut self) {
        if self.playing {
            self.pause();
        } else {
            self.play();
        }
    }

    /// CDJ-style cue button: while playing, jump back to the cue point and
    /// stop; while paused, set the cue point at the current position.
    pub fn cue(&mut self) {
        if self.track.is_none() {
            return;
        }
        if self.playing {
            self.playing = false;
            self.position = self.cue;
        } else {
            self.cue = self.position;
        }
    }

    /// Moves the play head to `seconds` from the start of the track.
    pub fn seek_secs(&mut self, seconds: f64) {
        if let Some(track) = &self.track {
            let frame = seconds.max(0.0) * f64::from(track.sample_rate());
            self.position = frame.min(track.frames() as f64);
        }
    }

    /// Play head position, in seconds.
    pub fn position_secs(&self) -> f64 {
        self.track
            .as_ref()
            .map_or(0.0, |t| self.position / f64::from(t.sample_rate()))
    }

    /// Cue point, in seconds.
    pub fn cue_secs(&self) -> f64 {
        self.track
            .as_ref()
            .map_or(0.0, |t| self.cue / f64::from(t.sample_rate()))
    }

    pub fn volume(&self) -> f32 {
        self.volume
    }

    pub fn set_volume(&mut self, volume: f32) {
        self.volume = volume.clamp(0.0, 1.0);
    }

    pub fn pitch(&self) -> f32 {
        self.pitch
    }

    /// Sets the relative speed change, clamped to ±50 %.
    pub fn set_pitch(&mut self, pitch: f32) {
        self.pitch = pitch.clamp(-0.5, 0.5);
    }

    /// Renders this deck into `out` (interleaved stereo), *adding* to what is
    /// already there, scaled by `gain` (crossfader) and the channel volume.
    ///
    /// Pitch changes the playback speed (and therefore the musical key, like a
    /// turntable). Resampling uses linear interpolation, which is good enough
    /// for a first version.
    pub fn render_add(&mut self, out: &mut [f32], output_rate: u32, gain: f32) {
        let Some(track) = &self.track else { return };
        if !self.playing {
            return;
        }

        let end = track.frames() as f64;
        let step =
            f64::from(track.sample_rate()) / f64::from(output_rate) * (1.0 + f64::from(self.pitch));
        let gain = gain * self.volume;

        for frame in out.as_chunks_mut::<2>().0 {
            if self.position >= end {
                self.position = end;
                self.playing = false;
                break;
            }
            let index = self.position as usize;
            let frac = (self.position - index as f64) as f32;
            let (l0, r0) = track.frame(index);
            let (l1, r1) = track.frame(index + 1);
            frame[0] += (l0 + (l1 - l0) * frac) * gain;
            frame[1] += (r0 + (r1 - r0) * frac) * gain;
            self.position += step;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn constant_track(frames: usize, rate: u32, value: f32) -> Arc<Track> {
        Arc::new(Track::from_stereo(vec![value; frames * 2], rate, "test"))
    }

    #[test]
    fn paused_deck_is_silent() {
        let mut deck = Deck::default();
        deck.load(constant_track(100, 100, 0.5));
        let mut out = vec![0.0; 20];
        deck.render_add(&mut out, 100, 1.0);
        assert!(out.iter().all(|&s| s == 0.0));
    }

    #[test]
    fn playing_advances_and_outputs_audio() {
        let mut deck = Deck::default();
        deck.load(constant_track(100, 100, 0.5));
        deck.play();
        let mut out = vec![0.0; 20];
        deck.render_add(&mut out, 100, 1.0);
        assert!(out.iter().all(|&s| (s - 0.5).abs() < 1e-6));
        assert!((deck.position_secs() - 0.1).abs() < 1e-9);
    }

    #[test]
    fn pitch_changes_speed() {
        let mut deck = Deck::default();
        deck.load(constant_track(1000, 100, 0.5));
        deck.set_pitch(0.5);
        deck.play();
        let mut out = vec![0.0; 200]; // 100 output frames
        deck.render_add(&mut out, 100, 1.0);
        assert!((deck.position_secs() - 1.5).abs() < 1e-9);
    }

    #[test]
    fn resamples_to_output_rate() {
        let mut deck = Deck::default();
        deck.load(constant_track(48_000, 48_000, 0.5));
        deck.play();
        let mut out = vec![0.0; 44_100 * 2];
        deck.render_add(&mut out, 44_100, 1.0);
        assert!((deck.position_secs() - 1.0).abs() < 1e-6);
    }

    #[test]
    fn stops_at_end_of_track() {
        let mut deck = Deck::default();
        deck.load(constant_track(10, 100, 0.5));
        deck.play();
        let mut out = vec![0.0; 40];
        deck.render_add(&mut out, 100, 1.0);
        assert!(!deck.is_playing());
        assert_eq!(out[19], 0.5);
        assert_eq!(out[20], 0.0);
    }

    #[test]
    fn cue_sets_then_returns() {
        let mut deck = Deck::default();
        deck.load(constant_track(1000, 100, 0.5));
        deck.seek_secs(2.0);
        deck.cue(); // paused: set cue at 2 s
        assert!((deck.cue_secs() - 2.0).abs() < 1e-9);

        deck.play();
        let mut out = vec![0.0; 200];
        deck.render_add(&mut out, 100, 1.0);
        assert!(deck.position_secs() > 2.0);

        deck.cue(); // playing: back to cue and stop
        assert!(!deck.is_playing());
        assert!((deck.position_secs() - 2.0).abs() < 1e-9);
    }

    #[test]
    fn volume_and_gain_scale_output() {
        let mut deck = Deck::default();
        deck.load(constant_track(100, 100, 1.0));
        deck.set_volume(0.5);
        deck.play();
        let mut out = vec![0.0; 2];
        deck.render_add(&mut out, 100, 0.5);
        assert!((out[0] - 0.25).abs() < 1e-6);
    }
}
