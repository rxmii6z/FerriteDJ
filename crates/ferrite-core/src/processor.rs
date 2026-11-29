//! The real-time side of the engine: applies UI commands to the mixer, renders
//! audio and publishes a lock-free status snapshot back to the UI.
//!
//! The processor is independent of any audio backend so it can be unit
//! tested (and later driven by other backends, offline rendering, etc.).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use crossbeam_channel::{Receiver, Sender};

use crate::deck::HOT_CUES;
use crate::mixer::{DECK_COUNT, Mixer};
use crate::sampler::Sampler;
use crate::track::Track;

/// Messages sent from the UI to the audio thread.
#[derive(Debug, Clone)]
pub enum Command {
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
    Cue {
        deck: usize,
    },
    Seek {
        deck: usize,
        seconds: f64,
    },
    /// Moves the play head by a relative amount (jog wheel).
    SeekRelative {
        deck: usize,
        seconds: f64,
    },
    HotCue {
        deck: usize,
        slot: usize,
    },
    DeleteHotCue {
        deck: usize,
        slot: usize,
    },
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
    /// Channel trim, in dB.
    SetTrim {
        deck: usize,
        db: f32,
    },
    /// EQ knob, `-1.0..=1.0`, `band` is one of `dsp::EQ_*`.
    SetEq {
        deck: usize,
        band: usize,
        value: f32,
    },
    /// Filter knob, `-1.0..=1.0`.
    SetFilter {
        deck: usize,
        value: f32,
    },
    SetCrossfader(f32),
    SetMaster(f32),
    TriggerSample(usize),
    StopSample(usize),
    SetSamplerVolume(f32),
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
}

/// State published by the audio thread for the UI to display.
#[derive(Debug, Default)]
pub struct EngineStatus {
    pub decks: [DeckStatus; DECK_COUNT],
    master_peak: AtomicF32,
    sampler_playing: AtomicU32,
}

impl EngineStatus {
    /// Master output peak level of the last audio buffer.
    pub fn master_peak(&self) -> f32 {
        self.master_peak.load()
    }

    /// Whether sampler pad `slot` is currently playing.
    pub fn sampler_playing(&self, slot: usize) -> bool {
        slot < 32 && self.sampler_playing.load(Ordering::Relaxed) & (1 << slot) != 0
    }
}

/// Owns the mixer on the audio thread.
pub struct Processor {
    mixer: Mixer,
    commands: Receiver<Command>,
    /// Replaced tracks are sent back here so their memory is freed off the
    /// audio thread.
    garbage: Sender<Arc<Track>>,
    status: Arc<EngineStatus>,
    output_rate: u32,
    /// Stereo scratch buffer, reused between callbacks.
    scratch: Vec<f32>,
}

impl Processor {
    /// Creates a processor with the built-in sampler kit. Allocates, so call
    /// it before handing the processor to the audio thread.
    pub fn new(
        output_rate: u32,
        commands: Receiver<Command>,
        garbage: Sender<Arc<Track>>,
        status: Arc<EngineStatus>,
    ) -> Self {
        Self {
            mixer: Mixer::new(Sampler::with_builtin_kit(output_rate)),
            commands,
            garbage,
            status,
            output_rate,
            scratch: vec![0.0; 16_384],
        }
    }

    pub fn mixer(&self) -> &Mixer {
        &self.mixer
    }

    /// Fills `out`, an interleaved buffer with `channels` channels.
    ///
    /// Stereo is written to the first two channels and any extra channels are
    /// silenced; a mono device receives the L/R average.
    pub fn process(&mut self, out: &mut [f32], channels: usize) {
        self.apply_commands();

        let channels = channels.max(1);
        let frames = out.len() / channels;
        if self.scratch.len() < frames * 2 {
            // Only happens if the backend suddenly asks for a bigger buffer.
            self.scratch.resize(frames * 2, 0.0);
        }
        let stereo = &mut self.scratch[..frames * 2];
        self.mixer.render(stereo, self.output_rate);

        let mut peak = 0.0_f32;
        for (dst, src) in out
            .chunks_exact_mut(channels)
            .zip(stereo.as_chunks::<2>().0)
        {
            peak = peak.max(src[0].abs()).max(src[1].abs());
            if channels == 1 {
                dst[0] = (src[0] + src[1]) * 0.5;
            } else {
                dst[0] = src[0];
                dst[1] = src[1];
                dst[2..].fill(0.0);
            }
        }

        self.publish_status(peak);
    }

    fn apply_commands(&mut self) {
        while let Ok(command) = self.commands.try_recv() {
            let replaced = self.apply(command);
            if let Some(track) = replaced {
                // If the UI is gone the track is simply dropped here.
                let _ = self.garbage.try_send(track);
            }
        }
    }

    /// Applies a command, returning a track that must be freed if any.
    fn apply(&mut self, command: Command) -> Option<Arc<Track>> {
        let mixer = &mut self.mixer;
        let decks = &mut mixer.decks;
        let strips = &mut mixer.strips;
        match command {
            Command::Load { deck, track } => return decks.get_mut(deck)?.load(track),
            Command::Unload { deck } => return decks.get_mut(deck)?.unload(),
            Command::Play { deck } => decks.get_mut(deck)?.play(),
            Command::Pause { deck } => decks.get_mut(deck)?.pause(),
            Command::TogglePlay { deck } => decks.get_mut(deck)?.toggle_play(),
            Command::Cue { deck } => decks.get_mut(deck)?.cue(),
            Command::Seek { deck, seconds } => decks.get_mut(deck)?.seek_secs(seconds),
            Command::SeekRelative { deck, seconds } => decks.get_mut(deck)?.seek_relative(seconds),
            Command::HotCue { deck, slot } => decks.get_mut(deck)?.hot_cue(slot),
            Command::DeleteHotCue { deck, slot } => decks.get_mut(deck)?.delete_hot_cue(slot),
            Command::LoopIn { deck } => decks.get_mut(deck)?.loop_in(),
            Command::LoopOut { deck } => decks.get_mut(deck)?.loop_out(),
            Command::AutoLoop { deck, beats } => decks.get_mut(deck)?.auto_loop(beats),
            Command::ExitLoop { deck } => decks.get_mut(deck)?.exit_loop(),
            Command::SetVolume { deck, volume } => decks.get_mut(deck)?.set_volume(volume),
            Command::SetPitch { deck, pitch } => decks.get_mut(deck)?.set_pitch(pitch),
            Command::SetBend { deck, bend } => decks.get_mut(deck)?.set_bend(bend),
            Command::SetTrim { deck, db } => strips.get_mut(deck)?.set_trim_db(db),
            Command::SetEq { deck, band, value } => strips.get_mut(deck)?.set_eq(band, value),
            Command::SetFilter { deck, value } => strips.get_mut(deck)?.set_filter(value),
            Command::SetCrossfader(value) => mixer.set_crossfader(value),
            Command::SetMaster(value) => mixer.set_master(value),
            Command::TriggerSample(slot) => mixer.sampler.trigger(slot),
            Command::StopSample(slot) => mixer.sampler.stop(slot),
            Command::SetSamplerVolume(volume) => mixer.sampler.set_volume(volume),
        }
        None
    }

    fn publish_status(&self, peak: f32) {
        for (i, (deck, status)) in self.mixer.decks.iter().zip(&self.status.decks).enumerate() {
            status.playing.store(deck.is_playing(), Ordering::Relaxed);
            status.position_secs.store(deck.position_secs());
            status.cue_secs.store(deck.cue_secs());
            for (slot, cue) in status.hot_cues.iter().enumerate() {
                cue.store(deck.hot_cue_secs(slot).unwrap_or(f64::NAN));
            }
            let (start, end) = deck.loop_secs().unwrap_or((f64::NAN, f64::NAN));
            status.loop_start.store(start);
            status.loop_end.store(end);
            status.peak.store(self.mixer.channel_peak(i));
        }
        self.status.master_peak.store(peak);
        self.status
            .sampler_playing
            .store(self.mixer.sampler.playing_mask(), Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use crossbeam_channel::{bounded, unbounded};

    use super::*;

    fn setup() -> (
        Processor,
        Sender<Command>,
        Receiver<Arc<Track>>,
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

    #[test]
    fn commands_drive_playback_and_status() {
        let (mut processor, tx, _garbage, status) = setup();
        tx.send(Command::Load {
            deck: 0,
            track: track(),
        })
        .unwrap();
        tx.send(Command::SetMaster(1.0)).unwrap();
        tx.send(Command::SetCrossfader(-1.0)).unwrap();
        tx.send(Command::Play { deck: 0 }).unwrap();

        let mut out = vec![0.0; 20]; // 10 stereo frames
        processor.process(&mut out, 2);

        assert!((out[0] - 0.5).abs() < 1e-6);
        assert!(status.decks[0].is_playing());
        assert!((status.decks[0].position_secs.load() - 0.1).abs() < 1e-9);
        assert!((status.master_peak() - 0.5).abs() < 1e-6);
    }

    #[test]
    fn replaced_tracks_are_returned_for_freeing() {
        let (mut processor, tx, garbage, _status) = setup();
        tx.send(Command::Load {
            deck: 1,
            track: track(),
        })
        .unwrap();
        tx.send(Command::Load {
            deck: 1,
            track: track(),
        })
        .unwrap();
        processor.process(&mut [0.0; 4], 2);
        assert_eq!(garbage.try_iter().count(), 1);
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
        tx.send(Command::Load {
            deck: 0,
            track: track(),
        })
        .unwrap();
        tx.send(Command::SetMaster(1.0)).unwrap();
        tx.send(Command::SetCrossfader(-1.0)).unwrap();
        tx.send(Command::Play { deck: 0 }).unwrap();

        let mut mono = vec![0.0; 4];
        processor.process(&mut mono, 1);
        assert!(mono.iter().all(|s| (s - 0.5).abs() < 1e-6));

        let mut quad = vec![9.0; 8];
        processor.process(&mut quad, 4);
        assert_eq!(&quad[..4], &[0.5, 0.5, 0.0, 0.0]);
    }

    #[test]
    fn hot_cues_loops_and_sampler_are_published() {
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
        tx.send(Command::TriggerSample(1)).unwrap();
        processor.process(&mut [0.0; 4], 2);

        assert_eq!(status.decks[0].hot_cue(3), Some(2.0));
        assert_eq!(status.decks[0].active_loop(), Some((2.0, 4.0)));
        assert!(status.sampler_playing(1));
        assert!(!status.sampler_playing(0));
    }
}
