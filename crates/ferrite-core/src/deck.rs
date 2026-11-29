//! A single playback deck: transport, cue point, hot cues, loops, pitch and
//! channel volume.
//!
//! A `Deck` lives on the audio thread and must never allocate or block while
//! rendering.

use std::sync::Arc;

use crate::track::Track;

/// Default pitch fader range (±8 %, the classic turntable range).
pub const DEFAULT_PITCH_RANGE: f32 = 0.08;

/// Number of hot cue pads per deck.
pub const HOT_CUES: usize = 8;

/// A loop, in source frames.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Loop {
    pub start: f64,
    pub end: f64,
}

#[derive(Debug)]
pub struct Deck {
    track: Option<Arc<Track>>,
    /// Play head, in source frames. Fractional because of pitch/resampling.
    position: f64,
    cue: f64,
    hot_cues: [Option<f64>; HOT_CUES],
    /// Loop-in point waiting for a loop-out.
    loop_in: Option<f64>,
    active_loop: Option<Loop>,
    playing: bool,
    /// Channel fader, `0.0..=1.0`.
    volume: f32,
    /// Relative speed change: `0.0` is normal speed, `0.08` is +8 %.
    pitch: f32,
    /// Temporary speed offset (nudge / pitch bend), added to `pitch`.
    bend: f32,
}

impl Default for Deck {
    fn default() -> Self {
        Self {
            track: None,
            position: 0.0,
            cue: 0.0,
            hot_cues: [None; HOT_CUES],
            loop_in: None,
            active_loop: None,
            playing: false,
            volume: 1.0,
            pitch: 0.0,
            bend: 0.0,
        }
    }
}

impl Deck {
    fn reset_track_state(&mut self) {
        self.playing = false;
        self.position = 0.0;
        self.cue = 0.0;
        self.hot_cues = [None; HOT_CUES];
        self.loop_in = None;
        self.active_loop = None;
    }

    /// Loads a new track, stopping playback. Returns the previous track so the
    /// caller can free it outside the audio thread.
    pub fn load(&mut self, track: Arc<Track>) -> Option<Arc<Track>> {
        self.reset_track_state();
        // Put the cue on the first beat, like most DJ software does.
        if let Some(grid) = track.beat_grid() {
            self.cue = grid.first_beat_secs * f64::from(track.sample_rate());
            self.position = self.cue;
        }
        self.track.replace(track)
    }

    /// Ejects the current track. Returns it so it can be freed elsewhere.
    pub fn unload(&mut self) -> Option<Arc<Track>> {
        self.reset_track_state();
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

    /// Hot cue pad: jumps to the stored point and plays, or stores the
    /// current position if the pad is empty.
    pub fn hot_cue(&mut self, slot: usize) {
        if self.track.is_none() || slot >= HOT_CUES {
            return;
        }
        match self.hot_cues[slot] {
            Some(point) => {
                self.position = point;
                self.playing = true;
            }
            None => self.hot_cues[slot] = Some(self.position),
        }
    }

    pub fn delete_hot_cue(&mut self, slot: usize) {
        if let Some(cue) = self.hot_cues.get_mut(slot) {
            *cue = None;
        }
    }

    /// Hot cue position, in seconds.
    pub fn hot_cue_secs(&self, slot: usize) -> Option<f64> {
        let rate = f64::from(self.track.as_ref()?.sample_rate());
        self.hot_cues.get(slot).copied().flatten().map(|f| f / rate)
    }

    /// Marks the loop start at the current position.
    pub fn loop_in(&mut self) {
        if self.track.is_some() {
            self.loop_in = Some(self.position);
        }
    }

    /// Closes the loop started with [`Self::loop_in`] at the current position.
    /// If a loop is already running, exits it instead.
    pub fn loop_out(&mut self) {
        if self.active_loop.is_some() {
            self.active_loop = None;
            return;
        }
        if let Some(start) = self.loop_in
            && self.position > start
        {
            self.active_loop = Some(Loop {
                start,
                end: self.position,
            });
        }
    }

    /// Loops `beats` beats. Starts on the current beat when no loop is
    /// running; otherwise resizes the running loop from its start.
    pub fn auto_loop(&mut self, beats: f64) {
        let Some(track) = &self.track else { return };
        let Some(grid) = track.beat_grid() else {
            return;
        };
        let rate = f64::from(track.sample_rate());
        let length = beats * grid.beat_secs() * rate;
        let start = match self.active_loop {
            Some(lp) => lp.start,
            None => (grid.beat_at_or_before(self.position / rate) * rate).max(0.0),
        };
        self.active_loop = Some(Loop {
            start,
            end: start + length,
        });
        self.loop_in = Some(start);
    }

    pub fn exit_loop(&mut self) {
        self.active_loop = None;
    }

    /// Running loop `(start, end)`, in seconds.
    pub fn loop_secs(&self) -> Option<(f64, f64)> {
        let rate = f64::from(self.track.as_ref()?.sample_rate());
        self.active_loop.map(|lp| (lp.start / rate, lp.end / rate))
    }

    /// Moves the play head to `seconds` from the start of the track.
    pub fn seek_secs(&mut self, seconds: f64) {
        if let Some(track) = &self.track {
            let frame = seconds.max(0.0) * f64::from(track.sample_rate());
            self.position = frame.min(track.frames() as f64);
        }
    }

    /// Moves the play head by `seconds` (jog wheel).
    pub fn seek_relative(&mut self, seconds: f64) {
        let current = self.position_secs();
        self.seek_secs(current + seconds);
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

    /// Temporary speed offset used for nudging, clamped to ±20 %.
    pub fn set_bend(&mut self, bend: f32) {
        self.bend = bend.clamp(-0.2, 0.2);
    }

    /// Renders this deck into `out` (interleaved stereo), *adding* to what is
    /// already there, scaled by `gain` (crossfader) and the channel volume.
    ///
    /// Pitch changes the playback speed (and therefore the musical key, like a
    /// turntable). Resampling uses linear interpolation, which is good enough
    /// for now.
    pub fn render_add(&mut self, out: &mut [f32], output_rate: u32, gain: f32) {
        let Some(track) = &self.track else { return };
        if !self.playing {
            return;
        }

        let end = track.frames() as f64;
        let speed = 1.0 + f64::from(self.pitch) + f64::from(self.bend);
        let step = f64::from(track.sample_rate()) / f64::from(output_rate) * speed.max(0.0);
        let gain = gain * self.volume;
        let active_loop = self.active_loop.filter(|lp| lp.end > lp.start);

        for frame in out.as_chunks_mut::<2>().0 {
            if let Some(lp) = active_loop
                && self.position >= lp.end
            {
                self.position = lp.start + (self.position - lp.end) % (lp.end - lp.start);
            }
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

    #[test]
    fn hot_cue_sets_then_jumps_and_plays() {
        let mut deck = Deck::default();
        deck.load(constant_track(1000, 100, 0.5));
        deck.seek_secs(3.0);
        deck.hot_cue(2);
        assert_eq!(deck.hot_cue_secs(2), Some(3.0));
        deck.seek_secs(7.0);
        deck.hot_cue(2);
        assert!(deck.is_playing());
        assert!((deck.position_secs() - 3.0).abs() < 1e-9);
        deck.delete_hot_cue(2);
        assert_eq!(deck.hot_cue_secs(2), None);
    }

    #[test]
    fn manual_loop_wraps() {
        let mut deck = Deck::default();
        deck.load(constant_track(1000, 100, 0.5));
        deck.seek_secs(1.0);
        deck.loop_in();
        deck.seek_secs(1.5);
        deck.loop_out();
        assert_eq!(deck.loop_secs(), Some((1.0, 1.5)));
        deck.play();
        let mut out = vec![0.0; 2 * 120]; // 1.2 s of output
        deck.render_add(&mut out, 100, 1.0);
        let pos = deck.position_secs();
        assert!((1.0..1.5).contains(&pos), "position {pos} escaped the loop");
        deck.loop_out(); // second press exits
        assert_eq!(deck.loop_secs(), None);
    }

    #[test]
    fn auto_loop_needs_a_tempo() {
        let mut deck = Deck::default();
        deck.load(constant_track(1000, 100, 0.5)); // no beats, no grid
        deck.auto_loop(4.0);
        assert_eq!(deck.loop_secs(), None);
    }

    #[test]
    fn bend_and_relative_seek() {
        let mut deck = Deck::default();
        deck.load(constant_track(1000, 100, 0.5));
        deck.set_bend(0.1);
        deck.play();
        let mut out = vec![0.0; 200];
        deck.render_add(&mut out, 100, 1.0);
        // `bend` is an f32, hence the looser tolerance.
        assert!((deck.position_secs() - 1.1).abs() < 1e-5);
        deck.seek_relative(-0.6);
        assert!((deck.position_secs() - 0.5).abs() < 1e-5);
    }
}
