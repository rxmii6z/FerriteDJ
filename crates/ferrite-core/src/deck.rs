//! A single playback deck: transport, cue point, hot cues, loops, pitch, key
//! lock, scratching, slip mode and channel volume.
//!
//! A `Deck` lives on the audio thread and must never allocate or block while
//! rendering.

use std::sync::Arc;

use crate::analysis::BeatGrid;
use crate::stretch::Stretcher;
use crate::track::Track;

/// Default pitch fader range (±8 %, the classic turntable range).
pub const DEFAULT_PITCH_RANGE: f32 = 0.08;

/// Number of hot cue pads per deck.
pub const HOT_CUES: usize = 8;

/// Default duration of the brake effect, in seconds.
pub const DEFAULT_BRAKE_SECS: f32 = 0.8;

/// A loop, in source frames.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Loop {
    pub start: f64,
    pub end: f64,
}

#[derive(Debug)]
pub struct Deck {
    track: Option<Arc<Track>>,
    /// Beat grid edited by the user, replacing the detected one.
    grid_override: Option<BeatGrid>,
    /// Play head, in source frames. Fractional because of pitch/resampling.
    position: f64,
    cue: f64,
    hot_cues: [Option<f64>; HOT_CUES],
    /// Loop-in point waiting for a loop-out.
    loop_in: Option<f64>,
    active_loop: Option<Loop>,
    /// Last loop that was exited (for reloop).
    last_loop: Option<Loop>,
    /// The running loop is a loop roll (ends when the pad is released).
    rolling: bool,
    playing: bool,
    /// CUE held while paused at the cue point: plays until released.
    cue_preview: bool,
    /// Channel fader, `0.0..=1.0`.
    volume: f32,
    /// Relative speed change: `0.0` is normal speed, `0.08` is +8 %.
    pitch: f32,
    /// Temporary speed offset (nudge / pitch bend), added to `pitch`.
    bend: f32,
    /// Keep the musical key when the tempo changes.
    keylock: bool,
    /// Key change in semitones.
    key_shift: f32,
    stretcher: Stretcher,
    was_stretching: bool,
    reverse: bool,
    /// Hand on the platter: target speed (1.0 = normal, negative = backwards).
    scratch: Option<f32>,
    scratch_speed: f32,
    /// Remaining speed factor while braking.
    brake: Option<f32>,
    brake_secs: f32,
    /// Slip mode: temporary actions return to where the track would be.
    slip_mode: bool,
    /// Background play head while a slip action is running.
    slip: Option<f64>,
    /// Jumps keep the beat phase.
    quantize: bool,
}

impl Default for Deck {
    fn default() -> Self {
        Self {
            track: None,
            grid_override: None,
            position: 0.0,
            cue: 0.0,
            hot_cues: [None; HOT_CUES],
            loop_in: None,
            active_loop: None,
            last_loop: None,
            rolling: false,
            playing: false,
            cue_preview: false,
            volume: 1.0,
            pitch: 0.0,
            bend: 0.0,
            keylock: false,
            key_shift: 0.0,
            stretcher: Stretcher::default(),
            was_stretching: false,
            reverse: false,
            scratch: None,
            scratch_speed: 0.0,
            brake: None,
            brake_secs: DEFAULT_BRAKE_SECS,
            slip_mode: false,
            slip: None,
            quantize: false,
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
        self.last_loop = None;
        self.rolling = false;
        self.cue_preview = false;
        self.grid_override = None;
        self.key_shift = 0.0;
        self.reverse = false;
        self.scratch = None;
        self.brake = None;
        self.slip = None;
        self.stretcher.reset();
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

    fn rate(&self) -> Option<f64> {
        self.track.as_ref().map(|t| f64::from(t.sample_rate()))
    }

    /// Beat grid in use (user override, else detected).
    pub fn grid(&self) -> Option<BeatGrid> {
        self.grid_override
            .or_else(|| self.track.as_ref().and_then(|t| t.beat_grid()))
    }

    pub fn set_grid(&mut self, grid: Option<BeatGrid>) {
        self.grid_override = grid;
    }

    /// One beat, in source frames (120 BPM if the track has no grid).
    fn beat_frames(&self) -> f64 {
        let rate = self.rate().unwrap_or(44_100.0);
        self.grid().map_or(0.5, |g| g.beat_secs()) * rate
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
            self.cue_preview = false;
            self.brake = None;
        }
    }

    pub fn pause(&mut self) {
        self.playing = false;
        self.cue_preview = false;
        self.brake = None;
    }

    pub fn toggle_play(&mut self) {
        if self.playing && self.brake.is_none() {
            self.pause();
        } else {
            self.play();
        }
    }

    /// Pauses and returns to the cue point.
    pub fn stop(&mut self) {
        self.pause();
        self.jump_to(self.cue);
    }

    /// Slows the platter down to a stop over the brake time.
    pub fn brake(&mut self) {
        if self.playing {
            self.brake = Some(1.0);
        }
    }

    pub fn set_brake_secs(&mut self, secs: f32) {
        self.brake_secs = secs.clamp(0.05, 10.0);
    }

    fn jump_to(&mut self, frame: f64) {
        self.position = frame.max(0.0);
        self.stretcher.reset();
    }

    /// CDJ-style cue press: while playing, back to the cue and pause; while
    /// paused on the cue, preview until released; while paused elsewhere,
    /// move the cue here.
    pub fn cue_down(&mut self) {
        if self.track.is_none() {
            return;
        }
        if self.playing {
            self.playing = false;
            self.brake = None;
            self.jump_to(self.cue);
        } else if (self.position - self.cue).abs() < 1.0 {
            self.cue_preview = true;
            self.playing = true;
        } else {
            self.cue = self.snap_to_beat(self.position);
            self.jump_to(self.cue);
        }
    }

    /// CUE release: ends a preview.
    pub fn cue_up(&mut self) {
        if self.cue_preview {
            self.cue_preview = false;
            self.playing = false;
            self.jump_to(self.cue);
        }
    }

    /// Single-click cue (press and release at once, no preview).
    pub fn cue(&mut self) {
        if self.track.is_none() {
            return;
        }
        if self.playing {
            self.playing = false;
            self.jump_to(self.cue);
        } else {
            self.cue = self.position;
        }
    }

    pub fn set_quantize(&mut self, on: bool) {
        self.quantize = on;
    }

    /// Nearest beat, when quantize is on.
    fn snap_to_beat(&self, frame: f64) -> f64 {
        match (self.quantize, self.grid(), self.rate()) {
            (true, Some(grid), Some(rate)) => {
                let beat = grid.beat_secs() * rate;
                let first = grid.first_beat_secs * rate;
                (first + ((frame - first) / beat).round() * beat).max(0.0)
            }
            _ => frame,
        }
    }

    /// Target of a jump while playing: with quantize on, keep the current
    /// beat phase so the mix stays on beat.
    fn quantized_target(&self, target: f64) -> f64 {
        if !(self.quantize && self.playing) {
            return target;
        }
        let (Some(grid), Some(rate)) = (self.grid(), self.rate()) else {
            return target;
        };
        let beat = grid.beat_secs() * rate;
        let first = grid.first_beat_secs * rate;
        let phase = |f: f64| ((f - first) / beat).rem_euclid(1.0);
        let mut diff = phase(self.position) - phase(target);
        if diff > 0.5 {
            diff -= 1.0;
        } else if diff < -0.5 {
            diff += 1.0;
        }
        (target + diff * beat).max(0.0)
    }

    /// Hot cue pad: jumps to the stored point and plays, or stores the
    /// current position if the pad is empty.
    pub fn hot_cue(&mut self, slot: usize) {
        if self.track.is_none() || slot >= HOT_CUES {
            return;
        }
        match self.hot_cues[slot] {
            Some(point) => {
                let target = self.quantized_target(point);
                self.jump_to(target);
                self.playing = true;
                self.cue_preview = false;
            }
            None => self.hot_cues[slot] = Some(self.snap_to_beat(self.position)),
        }
    }

    /// Sets a hot cue directly (e.g. restored from the library), in seconds.
    pub fn set_hot_cue(&mut self, slot: usize, seconds: Option<f64>) {
        let Some(rate) = self.rate() else { return };
        if let Some(cue) = self.hot_cues.get_mut(slot) {
            *cue = seconds.map(|s| s * rate);
        }
    }

    pub fn delete_hot_cue(&mut self, slot: usize) {
        if let Some(cue) = self.hot_cues.get_mut(slot) {
            *cue = None;
        }
    }

    /// Hot cue position, in seconds.
    pub fn hot_cue_secs(&self, slot: usize) -> Option<f64> {
        let rate = self.rate()?;
        self.hot_cues.get(slot).copied().flatten().map(|f| f / rate)
    }

    // ------------------------------------------------------------ slip

    pub fn set_slip_mode(&mut self, on: bool) {
        self.slip_mode = on;
        if !on {
            self.slip = None;
        }
    }

    fn begin_slip(&mut self, forced: bool) {
        if (self.slip_mode || forced) && self.slip.is_none() && self.playing {
            self.slip = Some(self.position);
        }
    }

    /// Returns to the background play head once no temporary action remains.
    fn end_slip(&mut self) {
        if self.scratch.is_some() || self.reverse || self.active_loop.is_some() {
            return;
        }
        if let Some(pos) = self.slip.take() {
            self.jump_to(pos);
        }
    }

    /// Background play head in seconds while slipping.
    pub fn slip_secs(&self) -> Option<f64> {
        Some(self.slip? / self.rate()?)
    }

    // ------------------------------------------------------------ loops

    /// Marks the loop start at the current position.
    pub fn loop_in(&mut self) {
        if self.track.is_some() {
            self.loop_in = Some(self.snap_to_beat(self.position));
        }
    }

    /// Closes the loop started with [`Self::loop_in`] at the current position.
    /// If a loop is already running, exits it instead.
    pub fn loop_out(&mut self) {
        if self.active_loop.is_some() {
            self.exit_loop();
            return;
        }
        let end = self.snap_to_beat(self.position);
        if let Some(start) = self.loop_in
            && end > start
        {
            self.begin_slip(false);
            self.active_loop = Some(Loop { start, end });
        }
    }

    /// Loops `beats` beats. Starts on the current beat when no loop is
    /// running; otherwise resizes the running loop from its start.
    pub fn auto_loop(&mut self, beats: f64) {
        let (Some(grid), Some(rate)) = (self.grid(), self.rate()) else {
            return;
        };
        let length = beats * grid.beat_secs() * rate;
        let start = match self.active_loop {
            Some(lp) => lp.start,
            None => {
                self.begin_slip(false);
                (grid.beat_at_or_before(self.position / rate) * rate).max(0.0)
            }
        };
        self.active_loop = Some(Loop {
            start,
            end: start + length,
        });
        self.loop_in = Some(start);
    }

    /// Jumps back to the start of the running loop, or re-enables the last
    /// loop that was exited.
    pub fn reloop(&mut self) {
        if let Some(lp) = self.active_loop.or(self.last_loop) {
            if self.active_loop.is_none() {
                self.begin_slip(false);
            }
            self.active_loop = Some(lp);
            self.jump_to(lp.start);
        }
    }

    pub fn exit_loop(&mut self) {
        if !self.rolling {
            self.last_loop = self.active_loop.or(self.last_loop);
        }
        self.active_loop = None;
        self.rolling = false;
        self.end_slip();
    }

    /// Moves the running loop by `beats` (keeps its length).
    pub fn move_loop(&mut self, beats: f64) {
        let delta = beats * self.beat_frames();
        if let Some(lp) = &mut self.active_loop {
            lp.start = (lp.start + delta).max(0.0);
            lp.end = (lp.end + delta).max(lp.start + 1.0);
            self.position = (self.position + delta).max(0.0);
            self.stretcher.reset();
        }
    }

    /// Loop roll: loops `beats` while held; the track keeps running
    /// underneath and resumes from there on release.
    pub fn loop_roll(&mut self, beats: f64, on: bool) {
        if on {
            let (Some(grid), Some(rate)) = (self.grid(), self.rate()) else {
                return;
            };
            if !self.playing {
                return;
            }
            self.begin_slip(true);
            let start = match self.active_loop {
                Some(lp) if self.rolling => lp.start,
                _ => grid.beat_at_or_before(self.position / rate) * rate,
            };
            self.active_loop = Some(Loop {
                start: start.max(0.0),
                end: start.max(0.0) + beats * grid.beat_secs() * rate,
            });
            self.rolling = true;
        } else if self.rolling {
            self.exit_loop();
        }
    }

    /// Running loop `(start, end)`, in seconds.
    pub fn loop_secs(&self) -> Option<(f64, f64)> {
        let rate = self.rate()?;
        self.active_loop.map(|lp| (lp.start / rate, lp.end / rate))
    }

    pub fn is_rolling(&self) -> bool {
        self.rolling
    }

    // ------------------------------------------------------------ jumps

    /// Jumps by `beats` (negative = backwards).
    pub fn beat_jump(&mut self, beats: f64) {
        if self.track.is_none() {
            return;
        }
        let delta = beats * self.beat_frames();
        if let Some(lp) = &mut self.active_loop {
            lp.start = (lp.start + delta).max(0.0);
            lp.end = (lp.end + delta).max(lp.start + 1.0);
        }
        let target = self.position + delta;
        self.jump_to(target);
    }

    /// Moves the play head to `seconds` from the start of the track.
    pub fn seek_secs(&mut self, seconds: f64) {
        if let Some(track) = &self.track {
            let frame = seconds.max(0.0) * f64::from(track.sample_rate());
            self.jump_to(frame.min(track.frames() as f64));
        }
    }

    /// Moves the play head by `seconds` (jog wheel).
    pub fn seek_relative(&mut self, seconds: f64) {
        let current = self.position_secs();
        self.seek_secs(current + seconds);
    }

    /// Play head position, in seconds.
    pub fn position_secs(&self) -> f64 {
        self.rate().map_or(0.0, |rate| self.position / rate)
    }

    /// Cue point, in seconds.
    pub fn cue_secs(&self) -> f64 {
        self.rate().map_or(0.0, |rate| self.cue / rate)
    }

    // ------------------------------------------------------------ speed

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

    pub fn keylock(&self) -> bool {
        self.keylock
    }

    pub fn key_shift(&self) -> f32 {
        self.key_shift
    }

    pub fn reverse(&self) -> bool {
        self.reverse
    }

    pub fn slip_mode(&self) -> bool {
        self.slip_mode
    }

    pub fn quantize(&self) -> bool {
        self.quantize
    }

    pub fn set_keylock(&mut self, on: bool) {
        self.keylock = on;
    }

    /// Key change in semitones, clamped to ±12.
    pub fn set_key_shift(&mut self, semitones: f32) {
        self.key_shift = semitones.clamp(-12.0, 12.0);
    }

    pub fn set_reverse(&mut self, on: bool) {
        if on && !self.reverse {
            self.begin_slip(false);
            self.reverse = true;
        } else if !on && self.reverse {
            self.reverse = false;
            self.end_slip();
        }
    }

    /// Vinyl mode: hand on the platter. `speed` is the platter speed in
    /// units of normal playback (negative = backwards). `None` releases it.
    pub fn scratch(&mut self, speed: Option<f32>) {
        match speed {
            Some(target) => {
                if self.scratch.is_none() {
                    self.begin_slip(false);
                    self.scratch_speed = if self.playing {
                        1.0 + self.pitch + self.bend
                    } else {
                        0.0
                    };
                }
                self.scratch = Some(target.clamp(-8.0, 8.0));
            }
            None => {
                if self.scratch.take().is_some() {
                    self.stretcher.reset();
                    self.end_slip();
                }
            }
        }
    }

    // ------------------------------------------------------------ render

    /// Keeps the play head inside the running loop.
    fn wrap_loop(&mut self, speed: f32) {
        if let Some(lp) = self.active_loop.filter(|lp| lp.end > lp.start) {
            let len = lp.end - lp.start;
            if speed >= 0.0 && self.position >= lp.end {
                self.position = lp.start + (self.position - lp.end) % len;
            } else if speed < 0.0 && self.position < lp.start && self.position > lp.start - len {
                self.position = lp.end - (lp.start - self.position) % len;
            }
        }
    }

    /// Renders this deck into `out` (interleaved stereo), *adding* to what is
    /// already there, scaled by `gain` (the channel fader is applied by the mixer,
    /// after the headphone cue tap).
    pub fn render_add(&mut self, out: &mut [f32], output_rate: u32, gain: f32) {
        let Some(track) = self.track.clone() else {
            return;
        };
        if !self.playing && self.scratch.is_none() {
            return;
        }

        let end = track.frames() as f64;
        let src_ratio = f64::from(track.sample_rate()) / f64::from(output_rate);
        let base_speed = 1.0 + self.pitch + self.bend;
        // Scratch speed follows the hand with ~5 ms of smoothing.
        let smoothing = 1.0 - (-1.0 / (0.005 * output_rate as f32)).exp();
        let brake_step = 1.0 / (self.brake_secs * output_rate as f32);

        let stretching = self.scratch.is_none()
            && !self.reverse
            && self.brake.is_none()
            && (self.keylock || self.key_shift != 0.0);
        if stretching && !self.was_stretching {
            self.stretcher.reset();
        }
        self.was_stretching = stretching;
        let pitch_ratio = if self.keylock {
            1.0
        } else {
            f64::from(base_speed)
        } * 2f64.powf(f64::from(self.key_shift) / 12.0);

        for frame in out.as_chunks_mut::<2>().0 {
            let speed = if let Some(target) = self.scratch {
                self.scratch_speed += (target - self.scratch_speed) * smoothing;
                self.scratch_speed
            } else {
                let mut s = base_speed;
                if let Some(b) = &mut self.brake {
                    *b -= brake_step;
                    if *b <= 0.0 {
                        self.brake = None;
                        self.playing = false;
                        break;
                    }
                    s *= *b;
                }
                if self.reverse { -s } else { s }
            };

            self.wrap_loop(speed);
            if self.position >= end && speed >= 0.0 {
                self.position = end;
                if self.scratch.is_none() {
                    self.playing = false;
                    self.cue_preview = false;
                    break;
                }
                continue;
            }
            if self.position < 0.0 {
                self.position = 0.0;
                if speed < 0.0 {
                    continue;
                }
            }

            let (l, r) = if stretching {
                self.stretcher.next_frame(
                    &track,
                    self.position,
                    src_ratio * pitch_ratio,
                    output_rate,
                )
            } else {
                let index = self.position as usize;
                let frac = (self.position - index as f64) as f32;
                let (l0, r0) = track.frame(index);
                let (l1, r1) = track.frame(index + 1);
                (l0 + (l1 - l0) * frac, r0 + (r1 - r0) * frac)
            };
            frame[0] += l * gain;
            frame[1] += r * gain;

            self.position += f64::from(speed) * src_ratio;
            self.wrap_loop(speed);
            if let Some(slip) = &mut self.slip {
                *slip += f64::from(base_speed) * src_ratio;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn constant_track(frames: usize, rate: u32, value: f32) -> Arc<Track> {
        Arc::new(Track::from_stereo(vec![value; frames * 2], rate, "test"))
    }

    /// A track whose sample value is its own frame index (to check positions).
    fn ramp_track(frames: usize, rate: u32) -> Arc<Track> {
        let samples = (0..frames).flat_map(|i| [i as f32, i as f32]).collect();
        Arc::new(Track::from_stereo(samples, rate, "ramp"))
    }

    fn grid_deck(bpm: f64) -> Deck {
        let mut deck = Deck::default();
        deck.load(constant_track(100 * 60, 100, 0.5));
        deck.set_grid(Some(BeatGrid {
            bpm,
            first_beat_secs: 0.0,
        }));
        deck
    }

    fn run(deck: &mut Deck, frames: usize) -> Vec<f32> {
        let mut out = vec![0.0; frames * 2];
        deck.render_add(&mut out, 100, 1.0);
        out
    }

    #[test]
    fn paused_deck_is_silent() {
        let mut deck = Deck::default();
        deck.load(constant_track(100, 100, 0.5));
        assert!(run(&mut deck, 10).iter().all(|&s| s == 0.0));
    }

    #[test]
    fn playing_advances_and_outputs_audio() {
        let mut deck = Deck::default();
        deck.load(constant_track(100, 100, 0.5));
        deck.play();
        let out = run(&mut deck, 10);
        assert!(out.iter().all(|&s| (s - 0.5).abs() < 1e-6));
        assert!((deck.position_secs() - 0.1).abs() < 1e-9);
    }

    #[test]
    fn pitch_changes_speed() {
        let mut deck = Deck::default();
        deck.load(constant_track(1000, 100, 0.5));
        deck.set_pitch(0.5);
        deck.play();
        run(&mut deck, 100);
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
        let out = run(&mut deck, 20);
        assert!(!deck.is_playing());
        assert_eq!(out[19], 0.5);
        assert_eq!(out[20], 0.0);
    }

    #[test]
    fn cue_sets_then_returns() {
        let mut deck = Deck::default();
        deck.load(constant_track(1000, 100, 0.5));
        deck.seek_secs(2.0);
        deck.cue();
        assert!((deck.cue_secs() - 2.0).abs() < 1e-9);
        deck.play();
        run(&mut deck, 100);
        assert!(deck.position_secs() > 2.0);
        deck.cue();
        assert!(!deck.is_playing());
        assert!((deck.position_secs() - 2.0).abs() < 1e-9);
    }

    #[test]
    fn cdj_cue_previews_while_held() {
        let mut deck = Deck::default();
        deck.load(constant_track(1000, 100, 0.5));
        deck.seek_secs(1.0);
        deck.cue_down(); // paused elsewhere: set cue
        deck.cue_up();
        assert!(!deck.is_playing());
        deck.cue_down(); // paused on cue: preview
        assert!(deck.is_playing());
        run(&mut deck, 50);
        deck.cue_up();
        assert!(!deck.is_playing());
        assert!((deck.position_secs() - 1.0).abs() < 1e-9);
    }

    #[test]
    fn gain_scales_output_but_not_volume() {
        let mut deck = Deck::default();
        deck.load(constant_track(100, 100, 1.0));
        deck.set_volume(0.5);
        deck.play();
        let mut out = vec![0.0; 2];
        deck.render_add(&mut out, 100, 0.5);
        // The channel fader is the mixer's job.
        assert!((out[0] - 0.5).abs() < 1e-6);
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
        deck.set_hot_cue(5, Some(4.0));
        assert_eq!(deck.hot_cue_secs(5), Some(4.0));
    }

    #[test]
    fn quantized_hot_cue_keeps_beat_phase() {
        let mut deck = grid_deck(60.0); // 1 beat = 1 s = 100 frames
        deck.set_hot_cue(0, Some(10.0));
        deck.seek_secs(3.25);
        deck.set_quantize(true);
        deck.play();
        deck.hot_cue(0);
        assert!((deck.position_secs() - 10.25).abs() < 1e-9);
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
        run(&mut deck, 120);
        let pos = deck.position_secs();
        assert!((1.0..1.5).contains(&pos), "position {pos} escaped the loop");
        deck.loop_out();
        assert_eq!(deck.loop_secs(), None);
    }

    #[test]
    fn auto_loop_needs_a_tempo() {
        let mut deck = Deck::default();
        deck.load(constant_track(1000, 100, 0.5));
        deck.auto_loop(4.0);
        assert_eq!(deck.loop_secs(), None);

        let mut deck = grid_deck(120.0);
        deck.seek_secs(2.3);
        deck.auto_loop(4.0);
        assert_eq!(deck.loop_secs(), Some((2.0, 4.0)));
        deck.move_loop(1.0);
        assert_eq!(deck.loop_secs(), Some((2.5, 4.5)));
    }

    #[test]
    fn loop_roll_resumes_where_the_track_would_be() {
        let mut deck = grid_deck(60.0);
        deck.seek_secs(5.0);
        deck.play();
        deck.loop_roll(0.5, true); // half-beat roll at 5.0..5.5
        run(&mut deck, 200); // 2 s
        assert!(deck.position_secs() < 5.5);
        deck.loop_roll(0.5, false);
        assert!((deck.position_secs() - 7.0).abs() < 1e-6);
        assert_eq!(deck.loop_secs(), None);
    }

    #[test]
    fn slip_mode_returns_after_reverse() {
        let mut deck = Deck::default();
        deck.load(constant_track(1000, 100, 0.5));
        deck.set_slip_mode(true);
        deck.seek_secs(5.0);
        deck.play();
        deck.set_reverse(true);
        run(&mut deck, 100);
        assert!((deck.position_secs() - 4.0).abs() < 1e-6);
        assert!((deck.slip_secs().unwrap() - 6.0).abs() < 1e-6);
        deck.set_reverse(false);
        assert!((deck.position_secs() - 6.0).abs() < 1e-6);
    }

    #[test]
    fn beat_jump_moves_by_beats() {
        let mut deck = grid_deck(120.0);
        deck.seek_secs(10.0);
        deck.beat_jump(4.0);
        assert!((deck.position_secs() - 12.0).abs() < 1e-9);
        deck.beat_jump(-8.0);
        assert!((deck.position_secs() - 8.0).abs() < 1e-9);
    }

    #[test]
    fn brake_stops_the_deck() {
        let mut deck = Deck::default();
        deck.load(constant_track(1000, 100, 0.5));
        deck.set_brake_secs(0.5);
        deck.play();
        deck.brake();
        run(&mut deck, 100);
        assert!(!deck.is_playing());
        // Covered less ground than at full speed.
        assert!(deck.position_secs() < 0.5);
    }

    #[test]
    fn scratch_moves_backwards_and_forwards() {
        let mut deck = Deck::default();
        deck.load(ramp_track(1000, 100));
        deck.seek_secs(5.0);
        deck.scratch(Some(-1.0));
        run(&mut deck, 200);
        assert!(deck.position_secs() < 4.0, "{}", deck.position_secs());
        deck.scratch(None);
        assert!(!deck.is_playing());
    }

    #[test]
    fn bend_and_relative_seek() {
        let mut deck = Deck::default();
        deck.load(constant_track(1000, 100, 0.5));
        deck.set_bend(0.1);
        deck.play();
        run(&mut deck, 100);
        // `bend` is an f32, hence the looser tolerance.
        assert!((deck.position_secs() - 1.1).abs() < 1e-5);
        deck.seek_relative(-0.6);
        assert!((deck.position_secs() - 0.5).abs() < 1e-5);
    }

    #[test]
    fn keylock_keeps_tempo_position() {
        let mut deck = Deck::default();
        deck.load(constant_track(10_000, 100, 0.5));
        deck.set_keylock(true);
        deck.set_pitch(0.2);
        deck.play();
        run(&mut deck, 100);
        assert!((deck.position_secs() - 1.2).abs() < 1e-5);
    }
}
