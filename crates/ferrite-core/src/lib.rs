//! # ferrite-core
//!
//! The audio engine behind FerriteDJ.
//!
//! - [`decode`] turns audio files into in-memory [`Track`]s.
//! - [`Deck`] plays one track: transport, cues, loops, pitch, key lock
//!   ([`stretch`]), scratching and slip mode.
//! - [`analysis`] computes the zoomed waveform, the beat grid (BPM), the
//!   auto gain and, through [`key`], the musical key.
//! - [`Mixer`] combines the decks: channel strips ([`dsp`]), [`effects`],
//!   headphone cue, crossfader, [`sampler`], master and limiter.
//! - [`Processor`] runs on the audio thread and is driven by [`Command`]s.
//! - [`recorder`] writes the master to disk.
//! - [`Engine`] connects the processor to the sound card through `cpal`.

pub mod analysis;
pub mod deck;
pub mod decode;
pub mod dsp;
pub mod effects;
pub mod engine;
pub mod key;
pub mod mixer;
pub mod processor;
pub mod recorder;
pub mod sampler;
pub mod stretch;
pub mod track;

pub use analysis::{BeatGrid, WavePoint};
pub use deck::{DEFAULT_PITCH_RANGE, Deck, HOT_CUES};
pub use decode::{LoadError, SUPPORTED_EXTENSIONS, artist_and_title, is_supported, load_track};
pub use dsp::{EQ_HIGH, EQ_LOW, EQ_MID};
pub use effects::{AudioEffect, EffectKind};
pub use engine::{AudioConfig, DeviceInfo, Engine, EngineError};
pub use key::{KeyMatch, MusicalKey};
pub use mixer::{CrossfaderCurve, DECK_COUNT, FX_SLOTS, FxTarget, Mixer, OutputMode};
pub use processor::{Command, DeckStatus, EngineStatus, Garbage, Processor, flags};
pub use recorder::{RecordError, RecordSink, Recorder};
pub use sampler::{KIT_NAMES, MAX_PADS, PadMode};
pub use track::Track;
