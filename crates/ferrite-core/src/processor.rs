//! The real-time side of the engine: applies UI commands to the mixer, renders
//! audio and publishes a lock-free status snapshot back to the UI.
//!
//! The processor is independent of any audio backend so it can be unit
//! tested (and later driven by other backends, offline rendering, etc.).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use crossbeam_channel::{Receiver, Sender};

use crate::analysis::BeatGrid;
use crate::deck::{Deck, HOT_CUES};
use crate::effects::AudioEffect;
use crate::mixer::{CrossfaderCurve, DECK_COUNT, FxTarget, Mixer, OutputMode};
use crate::recorder::RecordSink;
use crate::sampler::{PadMode, Sampler};
use crate::track::Track;

/// Messages sent from the UI to the audio thread.
#[derive(Debug)]
pub enum Command {
    // ---- transport
    Load {
        deck: usize,
        track: Arc<Track>,
    },
    Unload {
        deck: usize,
    },
    Play {
        deck: usize,
    },
    Pause {
        deck: usize,
    },
    TogglePlay {
        deck: usize,
    },
    /// Pause and return to the cue point.
    Stop {
        deck: usize,
    },
    /// Single-click cue (set when paused, return when playing).
    Cue {
        deck: usize,
    },
    /// CUE pressed: CDJ behaviour, previews while held on the cue point.
    CueDown {
        deck: usize,
    },
    CueUp {
        deck: usize,
    },
    Brake {
        deck: usize,
    },
    SetBrakeTime {
        deck: usize,
        seconds: f32,
    },
    Seek {
        deck: usize,
        seconds: f64,
    },
    /// Moves the play head by a relative amount (jog wheel in CD mode).
    SeekRelative {
        deck: usize,
        seconds: f64,
    },
    BeatJump {
        deck: usize,
        beats: f64,
    },
    // ---- cues
    HotCue {
        deck: usize,
        slot: usize,
    },
    /// Sets (or clears) a hot cue directly, e.g. restored from the library.
    SetHotCue {
        deck: usize,
        slot: usize,
        seconds: Option<f64>,
    },
    DeleteHotCue {
        deck: usize,
        slot: usize,
    },
    // ---- loops
    LoopIn {
        deck: usize,
    },
    LoopOut {
        deck: usize,
    },
    AutoLoop {
        deck: usize,
        beats: f64,
    },
    ExitLoop {
        deck: usize,
    },
    Reloop {
        deck: usize,
    },
    MoveLoop {
        deck: usize,
        beats: f64,
    },
    LoopRoll {
        deck: usize,
        beats: f64,
        on: bool,
    },
    // ---- speed and modes
    SetVolume {
        deck: usize,
        volume: f32,
    },
    SetPitch {
        deck: usize,
        pitch: f32,
    },
    /// Temporary speed offset (nudge), back to 0 when released.
    SetBend {
        deck: usize,
        bend: f32,
    },
    SetKeylock {
        deck: usize,
        on: bool,
    },
    SetKeyShift {
        deck: usize,
        semitones: f32,
    },
    SetReverse {
        deck: usize,
        on: bool,
    },
    /// Vinyl mode: hand on the platter at `speed` (1.0 = normal); `None`
    /// releases it.
    Scratch {
        deck: usize,
        speed: Option<f32>,
    },
    SetSlip {
        deck: usize,
        on: bool,
    },
    SetQuantize {
        deck: usize,
        on: bool,
    },
    /// Replaces the beat grid (`None` = back to the detected one).
    SetGrid {
        deck: usize,
        grid: Option<BeatGrid>,
    },
    // ---- mixer
    /// Channel trim, in dB.
    SetTrim {
        deck: usize,
        db: f32,
    },
    /// Auto-gain correction, in dB.
    SetAutoGain {
        deck: usize,
        db: f32,
    },
    /// EQ knob, `-1.0..=1.0`, `band` is one of `dsp::EQ_*`.
    SetEq {
        deck: usize,
        band: usize,
        value: f32,
    },
    /// Filter / colour FX knob, `-1.0..=1.0`.
    SetFilter {
        deck: usize,
        value: f32,
    },
    SetPfl {
        deck: usize,
        on: bool,
    },
    SetHeadphoneVolume(f32),
    SetHeadphoneMix(f32),
    SetCrossfader(f32),
    SetCrossfaderCurve(CrossfaderCurve),
    SetHamster(bool),
    SetMaster(f32),
    SetOutputMode(OutputMode),
    // ---- effects
    SetEffect {
        target: FxTarget,
        slot: usize,
        effect: Option<Box<dyn AudioEffect>>,
    },
    SetEffectEnabled {
        target: FxTarget,
        slot: usize,
        on: bool,
    },
    SetEffectParam {
        target: FxTarget,
        slot: usize,
        index: usize,
        value: f32,
    },
    /// Effect driven by the filter knob (`None` = plain filter).
    SetColorFx {
        deck: usize,
        effect: Option<Box<dyn AudioEffect>>,
    },
    // ---- sampler
    SamplerPress(usize),
    SamplerRelease(usize),
    StopSample(usize),
    StopAllSamples,
    SetSamplerVolume(f32),
    SetSamplerMode {
        slot: usize,
        mode: PadMode,
    },
    SetSamplerLoop {
        slot: usize,
        on: bool,
    },
    SetSamplerSlot {
        slot: usize,
        sample: Arc<Track>,
    },
    // ---- recording
    StartRecording(RecordSink),
    StopRecording,
}

/// Things the audio thread is done with, sent back so they are freed (or
/// closed) off the audio thread.
#[derive(Debug)]
pub enum Garbage {
    Track(Arc<Track>),
    Effect(Box<dyn AudioEffect>),
    Recording(RecordSink),
}

/// An `f64` readable and writable from different threads without locking.
#[derive(Debug, Default)]
pub struct AtomicF64(AtomicU64);

impl AtomicF64 {
    pub fn new(value: f64) -> Self {
        Self(AtomicU64::new(value.to_bits()))
    }

    pub fn load(&self) -> f64 {
        f64::from_bits(self.0.load(Ordering::Relaxed))
    }

    pub fn store(&self, value: f64) {
        self.0.store(value.to_bits(), Ordering::Relaxed);
    }
}

/// An `f32` readable and writable from different threads without locking.
#[derive(Debug, Default)]
pub struct AtomicF32(AtomicU32);

impl AtomicF32 {
    pub fn load(&self) -> f32 {
        f32::from_bits(self.0.load(Ordering::Relaxed))
    }

    pub fn store(&self, value: f32) {
        self.0.store(value.to_bits(), Ordering::Relaxed);
    }
}

/// Deck mode flags in [`DeckStatus::flags`].
pub mod flags {
    pub const KEYLOCK: u32 = 1;
    pub const SLIP: u32 = 1 << 1;
    pub const REVERSE: u32 = 1 << 2;
    pub const QUANTIZE: u32 = 1 << 3;
    pub const ROLLING: u32 = 1 << 4;
}

/// Per-deck state published by the audio thread. Absent points (hot cues,
/// loop) are stored as NaN; use the accessor methods.
#[derive(Debug)]
pub struct DeckStatus {
    pub playing: AtomicBool,
    pub position_secs: AtomicF64,
    pub cue_secs: AtomicF64,
    hot_cues: [AtomicF64; HOT_CUES],
    loop_start: AtomicF64,
    loop_end: AtomicF64,
    slip_secs: AtomicF64,
    flags: AtomicU32,
    /// Post-fader channel peak, for the VU meter.
    pub peak: AtomicF32,
}

impl Default for DeckStatus {
    fn default() -> Self {
        Self {
            playing: AtomicBool::new(false),
            position_secs: AtomicF64::new(0.0),
            cue_secs: AtomicF64::new(0.0),
            hot_cues: std::array::from_fn(|_| AtomicF64::new(f64::NAN)),
            loop_start: AtomicF64::new(f64::NAN),
            loop_end: AtomicF64::new(f64::NAN),
            slip_secs: AtomicF64::new(f64::NAN),
            flags: AtomicU32::new(0),
            peak: AtomicF32::default(),
        }
    }
}

fn some_if_number(value: f64) -> Option<f64> {
    (!value.is_nan()).then_some(value)
}

impl DeckStatus {
    pub fn is_playing(&self) -> bool {
        self.playing.load(Ordering::Relaxed)
    }

    /// Hot cue position in seconds, if set.
    pub fn hot_cue(&self, slot: usize) -> Option<f64> {
        self.hot_cues
            .get(slot)
            .and_then(|c| some_if_number(c.load()))
    }

    /// Running loop `(start, end)` in seconds, if any.
    pub fn active_loop(&self) -> Option<(f64, f64)> {
        Some((
            some_if_number(self.loop_start.load())?,
            some_if_number(self.loop_end.load())?,
        ))
    }

    /// Background play head while a slip action runs.
    pub fn slip_secs(&self) -> Option<f64> {
        some_if_number(self.slip_secs.load())
    }

    /// Whether `flag` (one of [`flags`]) is set.
    pub fn has(&self, flag: u32) -> bool {
        self.flags.load(Ordering::Relaxed) & flag != 0
    }

    fn publish(&self, deck: &Deck, peak: f32) {
        self.playing.store(deck.is_playing(), Ordering::Relaxed);
        self.position_secs.store(deck.position_secs());
        self.cue_secs.store(deck.cue_secs());
        for (slot, cue) in self.hot_cues.iter().enumerate() {
            cue.store(deck.hot_cue_secs(slot).unwrap_or(f64::NAN));
        }
        let (start, end) = deck.loop_secs().unwrap_or((f64::NAN, f64::NAN));
        self.loop_start.store(start);
        self.loop_end.store(end);
        self.slip_secs.store(deck.slip_secs().unwrap_or(f64::NAN));
        let mut f = 0;
        for (on, flag) in [
            (deck.keylock(), flags::KEYLOCK),
            (deck.slip_mode(), flags::SLIP),
            (deck.reverse(), flags::REVERSE),
            (deck.quantize(), flags::QUANTIZE),
            (deck.is_rolling(), flags::ROLLING),
        ] {
            if on {
                f |= flag;
            }
        }
        self.flags.store(f, Ordering::Relaxed);
        self.peak.store(peak);
    }
}

/// State published by the audio thread for the UI to display.
#[derive(Debug, Default)]
pub struct EngineStatus {
    pub decks: [DeckStatus; DECK_COUNT],
    master_peak: AtomicF32,
    headphone_peak: AtomicF32,
    limiter_db: AtomicF32,
    sampler_playing: AtomicU32,
    recording: AtomicBool,
    recorded_frames: AtomicU64,
    recording_dropped: AtomicU64,
}

impl EngineStatus {
    /// Master output peak level of the last audio buffer.
    pub fn master_peak(&self) -> f32 {
        self.master_peak.load()
    }

    pub fn headphone_peak(&self) -> f32 {
        self.headphone_peak.load()
    }

    /// Gain reduction of the master limiter, in dB.
    pub fn limiter_db(&self) -> f32 {
        self.limiter_db.load()
    }

    /// Whether sampler pad `slot` is currently audible.
    pub fn sampler_playing(&self, slot: usize) -> bool {
        slot < 32 && self.sampler_playing.load(Ordering::Relaxed) & (1 << slot) != 0
    }

    pub fn is_recording(&self) -> bool {
        self.recording.load(Ordering::Relaxed)
    }

    /// Frames recorded so far (resets when a new recording starts).
    pub fn recorded_frames(&self) -> u64 {
        self.recorded_frames.load(Ordering::Relaxed)
    }

    /// Samples lost because the disk could not keep up.
    pub fn recording_dropped(&self) -> u64 {
        self.recording_dropped.load(Ordering::Relaxed)
    }
}

/// Owns the mixer on the audio thread.
pub struct Processor {
    mixer: Mixer,
    commands: Receiver<Command>,
    /// Things replaced on the audio thread are sent back here so their
    /// memory is freed elsewhere.
    garbage: Sender<Garbage>,
    status: Arc<EngineStatus>,
    output_rate: u32,
    output_mode: OutputMode,
    recorder: Option<RecordSink>,
    recorded_frames: u64,
    /// Stereo scratch buffers (master, headphones), reused between callbacks.
    master: Vec<f32>,
    cue: Vec<f32>,
}

impl Processor {
    /// Creates a processor with the built-in sampler kit. Allocates, so call
    /// it before handing the processor to the audio thread.
    pub fn new(
        output_rate: u32,
        commands: Receiver<Command>,
        garbage: Sender<Garbage>,
        status: Arc<EngineStatus>,
    ) -> Self {
        Self {
            mixer: Mixer::new(Sampler::with_builtin_kit(output_rate)),
            commands,
            garbage,
            status,
            output_rate,
            output_mode: OutputMode::MasterOnly,
            recorder: None,
            recorded_frames: 0,
            master: vec![0.0; 16_384],
            cue: vec![0.0; 16_384],
        }
    }

    pub fn mixer(&self) -> &Mixer {
        &self.mixer
    }

    /// Fills `out`, an interleaved buffer with `channels` channels, according
    /// to the output mode. A mono device receives the master's L/R average.
    pub fn process(&mut self, out: &mut [f32], channels: usize) {
        self.apply_commands();

        let channels = channels.max(1);
        let frames = out.len() / channels;
        if self.master.len() < frames * 2 {
            // Only happens if the backend suddenly asks for a bigger buffer.
            self.master.resize(frames * 2, 0.0);
            self.cue.resize(frames * 2, 0.0);
        }
        let mode = match self.output_mode {
            OutputMode::MasterAndHeadphones if channels < 4 => OutputMode::MasterOnly,
            OutputMode::MonoSplit if channels < 2 => OutputMode::MasterOnly,
            mode => mode,
        };
        let master = &mut self.master[..frames * 2];
        let cue = &mut self.cue[..frames * 2];
        self.mixer.render(
            master,
            mode.has_headphones().then_some(&mut *cue),
            self.output_rate,
        );

        if let Some(sink) = &mut self.recorder {
            sink.push(master);
            self.recorded_frames += frames as u64;
        }

        let mut peak = 0.0_f32;
        let mut cue_peak = 0.0_f32;
        for ((dst, m), c) in out
            .chunks_exact_mut(channels)
            .zip(master.as_chunks::<2>().0)
            .zip(cue.as_chunks::<2>().0)
        {
            peak = peak.max(m[0].abs()).max(m[1].abs());
            if channels == 1 {
                dst[0] = (m[0] + m[1]) * 0.5;
                continue;
            }
            match mode {
                OutputMode::MasterOnly => {
                    dst[0] = m[0];
                    dst[1] = m[1];
                    dst[2..].fill(0.0);
                }
                OutputMode::MasterAndHeadphones => {
                    cue_peak = cue_peak.max(c[0].abs()).max(c[1].abs());
                    dst[0] = m[0];
                    dst[1] = m[1];
                    dst[2] = c[0];
                    dst[3] = c[1];
                    dst[4..].fill(0.0);
                }
                OutputMode::MonoSplit => {
                    cue_peak = cue_peak.max(c[0].abs()).max(c[1].abs());
                    dst[0] = (m[0] + m[1]) * 0.5;
                    dst[1] = (c[0] + c[1]) * 0.5;
                    dst[2..].fill(0.0);
                }
            }
        }

        self.publish_status(peak, cue_peak);
    }

    fn apply_commands(&mut self) {
        while let Ok(command) = self.commands.try_recv() {
            if let Some(garbage) = self.apply(command) {
                // If the UI is gone the item is simply dropped here.
                let _ = self.garbage.try_send(garbage);
            }
        }
    }

    /// Applies a command, returning something that must be freed, if any.
    fn apply(&mut self, command: Command) -> Option<Garbage> {
        let mixer = &mut self.mixer;
        let track = |t: Option<Arc<Track>>| t.map(Garbage::Track);
        let effect = |e: Option<Box<dyn AudioEffect>>| e.map(Garbage::Effect);
        macro_rules! deck {
            ($d:expr) => {
                mixer.decks.get_mut($d)?
            };
        }
        match command {
            Command::Load { deck, track: t } => return track(deck!(deck).load(t)),
            Command::Unload { deck } => return track(deck!(deck).unload()),
            Command::Play { deck } => deck!(deck).play(),
            Command::Pause { deck } => deck!(deck).pause(),
            Command::TogglePlay { deck } => deck!(deck).toggle_play(),
            Command::Stop { deck } => deck!(deck).stop(),
            Command::Cue { deck } => deck!(deck).cue(),
            Command::CueDown { deck } => deck!(deck).cue_down(),
            Command::CueUp { deck } => deck!(deck).cue_up(),
            Command::Brake { deck } => deck!(deck).brake(),
            Command::SetBrakeTime { deck, seconds } => deck!(deck).set_brake_secs(seconds),
            Command::Seek { deck, seconds } => deck!(deck).seek_secs(seconds),
            Command::SeekRelative { deck, seconds } => deck!(deck).seek_relative(seconds),
            Command::BeatJump { deck, beats } => deck!(deck).beat_jump(beats),
            Command::HotCue { deck, slot } => deck!(deck).hot_cue(slot),
            Command::SetHotCue {
                deck,
                slot,
                seconds,
            } => deck!(deck).set_hot_cue(slot, seconds),
            Command::DeleteHotCue { deck, slot } => deck!(deck).delete_hot_cue(slot),
            Command::LoopIn { deck } => deck!(deck).loop_in(),
            Command::LoopOut { deck } => deck!(deck).loop_out(),
            Command::AutoLoop { deck, beats } => deck!(deck).auto_loop(beats),
            Command::ExitLoop { deck } => deck!(deck).exit_loop(),
            Command::Reloop { deck } => deck!(deck).reloop(),
            Command::MoveLoop { deck, beats } => deck!(deck).move_loop(beats),
            Command::LoopRoll { deck, beats, on } => deck!(deck).loop_roll(beats, on),
            Command::SetVolume { deck, volume } => deck!(deck).set_volume(volume),
            Command::SetPitch { deck, pitch } => deck!(deck).set_pitch(pitch),
            Command::SetBend { deck, bend } => deck!(deck).set_bend(bend),
            Command::SetKeylock { deck, on } => deck!(deck).set_keylock(on),
            Command::SetKeyShift { deck, semitones } => deck!(deck).set_key_shift(semitones),
            Command::SetReverse { deck, on } => deck!(deck).set_reverse(on),
            Command::Scratch { deck, speed } => deck!(deck).scratch(speed),
            Command::SetSlip { deck, on } => deck!(deck).set_slip_mode(on),
            Command::SetQuantize { deck, on } => deck!(deck).set_quantize(on),
            Command::SetGrid { deck, grid } => deck!(deck).set_grid(grid),
            Command::SetTrim { deck, db } => mixer.strips.get_mut(deck)?.set_trim_db(db),
            Command::SetAutoGain { deck, db } => mixer.set_auto_gain_db(deck, db),
            Command::SetEq { deck, band, value } => {
                mixer.strips.get_mut(deck)?.set_eq(band, value);
            }
            Command::SetFilter { deck, value } => mixer.set_filter(deck, value),
            Command::SetPfl { deck, on } => mixer.set_pfl(deck, on),
            Command::SetHeadphoneVolume(v) => mixer.set_headphone_volume(v),
            Command::SetHeadphoneMix(v) => mixer.set_headphone_mix(v),
            Command::SetCrossfader(value) => mixer.set_crossfader(value),
            Command::SetCrossfaderCurve(curve) => mixer.set_crossfader_curve(curve),
            Command::SetHamster(on) => mixer.set_hamster(on),
            Command::SetMaster(value) => mixer.set_master(value),
            Command::SetOutputMode(mode) => self.output_mode = mode,
            Command::SetEffect {
                target,
                slot,
                effect: fx,
            } => return effect(mixer.set_effect(target, slot, fx)),
            Command::SetEffectEnabled { target, slot, on } => {
                mixer.set_effect_enabled(target, slot, on);
            }
            Command::SetEffectParam {
                target,
                slot,
                index,
                value,
            } => mixer.set_effect_param(target, slot, index, value),
            Command::SetColorFx { deck, effect: fx } => {
                return effect(mixer.set_color_fx(deck, fx));
            }
            Command::SamplerPress(slot) => mixer.sampler.press(slot),
            Command::SamplerRelease(slot) => mixer.sampler.release(slot),
            Command::StopSample(slot) => mixer.sampler.stop(slot),
            Command::StopAllSamples => mixer.sampler.stop_all(),
            Command::SetSamplerVolume(volume) => mixer.sampler.set_volume(volume),
            Command::SetSamplerMode { slot, mode } => mixer.sampler.set_mode(slot, mode),
            Command::SetSamplerLoop { slot, on } => mixer.sampler.set_looped(slot, on),
            Command::SetSamplerSlot { slot, sample } => {
                return track(mixer.sampler.set_slot(slot, sample));
            }
            Command::StartRecording(sink) => {
                self.recorded_frames = 0;
                return self.recorder.replace(sink).map(Garbage::Recording);
            }
            Command::StopRecording => return self.recorder.take().map(Garbage::Recording),
        }
        None
    }

    fn publish_status(&self, peak: f32, cue_peak: f32) {
        for (i, (deck, status)) in self.mixer.decks.iter().zip(&self.status.decks).enumerate() {
            status.publish(deck, self.mixer.channel_peak(i));
        }
        let status = &self.status;
        status.master_peak.store(peak);
        status.headphone_peak.store(cue_peak);
        status.limiter_db.store(self.mixer.limiter_reduction_db());
        status
            .sampler_playing
            .store(self.mixer.sampler.playing_mask(), Ordering::Relaxed);
        status
            .recording
            .store(self.recorder.is_some(), Ordering::Relaxed);
        status
            .recorded_frames
            .store(self.recorded_frames, Ordering::Relaxed);
        if let Some(sink) = &self.recorder {
            status
                .recording_dropped
                .store(sink.dropped(), Ordering::Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use crossbeam_channel::{bounded, unbounded};

    use super::*;
    use crate::effects::EffectKind;

    fn setup() -> (
        Processor,
        Sender<Command>,
        Receiver<Garbage>,
        Arc<EngineStatus>,
    ) {
        let (tx, rx) = unbounded();
        let (gtx, grx) = bounded(8);
        let status = Arc::new(EngineStatus::default());
        (
            Processor::new(100, rx, gtx, status.clone()),
            tx,
            grx,
            status,
        )
    }

    fn track() -> Arc<Track> {
        Arc::new(Track::from_stereo(vec![0.5; 2000], 100, "t"))
    }

    fn play_deck_a(tx: &Sender<Command>) {
        tx.send(Command::Load {
            deck: 0,
            track: track(),
        })
        .unwrap();
        tx.send(Command::SetMaster(1.0)).unwrap();
        tx.send(Command::SetCrossfader(-1.0)).unwrap();
        tx.send(Command::Play { deck: 0 }).unwrap();
    }

    #[test]
    fn commands_drive_playback_and_status() {
        let (mut processor, tx, _garbage, status) = setup();
        play_deck_a(&tx);

        let mut out = vec![0.0; 20]; // 10 stereo frames
        processor.process(&mut out, 2);

        assert!((out[0] - 0.5).abs() < 1e-6);
        assert!(status.decks[0].is_playing());
        assert!((status.decks[0].position_secs.load() - 0.1).abs() < 1e-9);
        assert!((status.master_peak() - 0.5).abs() < 1e-6);
    }

    #[test]
    fn replaced_things_are_returned_for_freeing() {
        let (mut processor, tx, garbage, _status) = setup();
        for _ in 0..2 {
            tx.send(Command::Load {
                deck: 1,
                track: track(),
            })
            .unwrap();
        }
        for _ in 0..2 {
            tx.send(Command::SetEffect {
                target: FxTarget::Master,
                slot: 0,
                effect: Some(EffectKind::Echo.create(100)),
            })
            .unwrap();
        }
        processor.process(&mut [0.0; 4], 2);
        let items: Vec<Garbage> = garbage.try_iter().collect();
        assert_eq!(items.len(), 2);
        assert!(matches!(items[0], Garbage::Track(_)));
        assert!(matches!(items[1], Garbage::Effect(_)));
    }

    #[test]
    fn invalid_deck_is_ignored() {
        let (mut processor, tx, _garbage, _status) = setup();
        tx.send(Command::Play { deck: 42 }).unwrap();
        processor.process(&mut [0.0; 4], 2);
    }

    #[test]
    fn mono_and_multichannel_outputs() {
        let (mut processor, tx, _garbage, _status) = setup();
        play_deck_a(&tx);

        let mut mono = vec![0.0; 4];
        processor.process(&mut mono, 1);
        assert!(mono.iter().all(|s| (s - 0.5).abs() < 1e-6));

        let mut quad = vec![9.0; 8];
        processor.process(&mut quad, 4);
        assert_eq!(&quad[..4], &[0.5, 0.5, 0.0, 0.0]);
    }

    #[test]
    fn headphone_output_modes() {
        let (mut processor, tx, _garbage, status) = setup();
        play_deck_a(&tx);
        tx.send(Command::SetPfl { deck: 0, on: true }).unwrap();
        tx.send(Command::SetHeadphoneVolume(1.0)).unwrap();
        tx.send(Command::SetVolume {
            deck: 0,
            volume: 0.5,
        })
        .unwrap();

        tx.send(Command::SetOutputMode(OutputMode::MasterAndHeadphones))
            .unwrap();
        let mut quad = vec![0.0; 8];
        processor.process(&mut quad, 4);
        assert_eq!(&quad[..4], &[0.25, 0.25, 0.5, 0.5]);
        assert!((status.headphone_peak() - 0.5).abs() < 1e-6);

        tx.send(Command::SetOutputMode(OutputMode::MonoSplit))
            .unwrap();
        let mut stereo = vec![0.0; 4];
        processor.process(&mut stereo, 2);
        assert_eq!(&stereo[..2], &[0.25, 0.5]);

        // Not enough channels for headphones on 3/4: master only.
        tx.send(Command::SetOutputMode(OutputMode::MasterAndHeadphones))
            .unwrap();
        processor.process(&mut stereo, 2);
        assert_eq!(&stereo[..2], &[0.25, 0.25]);
    }

    #[test]
    fn hot_cues_loops_flags_and_sampler_are_published() {
        let (mut processor, tx, _garbage, status) = setup();
        assert_eq!(status.decks[0].hot_cue(0), None);
        tx.send(Command::Load {
            deck: 0,
            track: track(),
        })
        .unwrap();
        tx.send(Command::Seek {
            deck: 0,
            seconds: 2.0,
        })
        .unwrap();
        tx.send(Command::HotCue { deck: 0, slot: 3 }).unwrap();
        tx.send(Command::LoopIn { deck: 0 }).unwrap();
        tx.send(Command::Seek {
            deck: 0,
            seconds: 4.0,
        })
        .unwrap();
        tx.send(Command::LoopOut { deck: 0 }).unwrap();
        tx.send(Command::SetKeylock { deck: 0, on: true }).unwrap();
        tx.send(Command::SetSlip { deck: 0, on: true }).unwrap();
        tx.send(Command::SamplerPress(1)).unwrap();
        processor.process(&mut [0.0; 4], 2);

        let deck = &status.decks[0];
        assert_eq!(deck.hot_cue(3), Some(2.0));
        assert_eq!(deck.active_loop(), Some((2.0, 4.0)));
        assert!(deck.has(flags::KEYLOCK) && deck.has(flags::SLIP));
        assert!(!deck.has(flags::REVERSE));
        assert!(status.sampler_playing(1));
        assert!(!status.sampler_playing(0));
    }

    #[test]
    fn recording_receives_the_master() {
        let (mut processor, tx, garbage, status) = setup();
        play_deck_a(&tx);
        let dir = std::env::temp_dir().join(format!("ferrite-proc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (recorder, sink) = crate::recorder::Recorder::start(&dir.join("t.wav"), 100).unwrap();
        tx.send(Command::StartRecording(sink)).unwrap();
        processor.process(&mut [0.0; 20], 2);
        assert!(status.is_recording());
        assert_eq!(status.recorded_frames(), 10);
        tx.send(Command::StopRecording).unwrap();
        processor.process(&mut [0.0; 4], 2);
        assert!(!status.is_recording());
        drop(garbage.try_iter().collect::<Vec<_>>());
        assert_eq!(recorder.finish().unwrap(), 10);
        std::fs::remove_dir_all(&dir).ok();
    }
}
