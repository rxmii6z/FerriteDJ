//! The real-time side of the engine: applies UI commands to the mixer, renders
//! audio and publishes a lock-free status snapshot back to the UI.
//!
//! The processor is independent of any audio backend so it can be unit
//! tested (and later driven by other backends, offline rendering, etc.).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use crossbeam_channel::{Receiver, Sender};

use crate::mixer::{DECK_COUNT, Mixer};
use crate::track::Track;

/// Messages sent from the UI to the audio thread.
#[derive(Debug, Clone)]
pub enum Command {
    Load { deck: usize, track: Arc<Track> },
    Unload { deck: usize },
    Play { deck: usize },
    Pause { deck: usize },
    TogglePlay { deck: usize },
    Cue { deck: usize },
    Seek { deck: usize, seconds: f64 },
    SetVolume { deck: usize, volume: f32 },
    SetPitch { deck: usize, pitch: f32 },
    SetCrossfader(f32),
    SetMaster(f32),
}

/// An `f64` readable and writable from different threads without locking.
#[derive(Debug, Default)]
pub struct AtomicF64(AtomicU64);

impl AtomicF64 {
    pub fn load(&self) -> f64 {
        f64::from_bits(self.0.load(Ordering::Relaxed))
    }

    pub fn store(&self, value: f64) {
        self.0.store(value.to_bits(), Ordering::Relaxed);
    }
}

/// Per-deck state published by the audio thread.
#[derive(Debug, Default)]
pub struct DeckStatus {
    pub playing: AtomicBool,
    pub position_secs: AtomicF64,
    pub cue_secs: AtomicF64,
}

/// State published by the audio thread for the UI to display.
#[derive(Debug, Default)]
pub struct EngineStatus {
    pub decks: [DeckStatus; DECK_COUNT],
    /// Peak level of the last rendered buffer, `0.0..=1.0`, stored as `f32` bits.
    peak_bits: AtomicU32,
}

impl EngineStatus {
    /// Master output peak level of the last audio buffer.
    pub fn master_peak(&self) -> f32 {
        f32::from_bits(self.peak_bits.load(Ordering::Relaxed))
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
    pub fn new(
        output_rate: u32,
        commands: Receiver<Command>,
        garbage: Sender<Arc<Track>>,
        status: Arc<EngineStatus>,
    ) -> Self {
        Self {
            mixer: Mixer::default(),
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
        let decks = &mut self.mixer.decks;
        match command {
            Command::Load { deck, track } => decks.get_mut(deck)?.load(track),
            Command::Unload { deck } => decks.get_mut(deck)?.unload(),
            Command::Play { deck } => {
                decks.get_mut(deck)?.play();
                None
            }
            Command::Pause { deck } => {
                decks.get_mut(deck)?.pause();
                None
            }
            Command::TogglePlay { deck } => {
                decks.get_mut(deck)?.toggle_play();
                None
            }
            Command::Cue { deck } => {
                decks.get_mut(deck)?.cue();
                None
            }
            Command::Seek { deck, seconds } => {
                decks.get_mut(deck)?.seek_secs(seconds);
                None
            }
            Command::SetVolume { deck, volume } => {
                decks.get_mut(deck)?.set_volume(volume);
                None
            }
            Command::SetPitch { deck, pitch } => {
                decks.get_mut(deck)?.set_pitch(pitch);
                None
            }
            Command::SetCrossfader(value) => {
                self.mixer.set_crossfader(value);
                None
            }
            Command::SetMaster(value) => {
                self.mixer.set_master(value);
                None
            }
        }
    }

    fn publish_status(&self, peak: f32) {
        for (deck, status) in self.mixer.decks.iter().zip(&self.status.decks) {
            status.playing.store(deck.is_playing(), Ordering::Relaxed);
            status.position_secs.store(deck.position_secs());
            status.cue_secs.store(deck.cue_secs());
        }
        self.status
            .peak_bits
            .store(peak.to_bits(), Ordering::Relaxed);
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
        assert!(status.decks[0].playing.load(Ordering::Relaxed));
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
}
