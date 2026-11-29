//! # ferrite-core
//!
//! The audio engine behind FerriteDJ.
//!
//! - [`decode`] turns audio files into in-memory [`Track`]s.
//! - [`Deck`] plays one track (transport, cue, pitch, volume).
//! - [`analysis`] computes the zoomed waveform and the beat grid (BPM).
//! - [`Mixer`] combines the decks: channel strips ([`dsp`]), crossfader,
//!   [`sampler`] and master volume.
//! - [`Processor`] runs on the audio thread and is driven by [`Command`]s.
//! - [`Engine`] connects the processor to the sound card through `cpal`.

pub mod analysis;
pub mod deck;
pub mod decode;
pub mod dsp;
pub mod engine;
pub mod mixer;
pub mod processor;
pub mod sampler;
pub mod track;

pub use analysis::{BeatGrid, WavePoint};
pub use deck::{DEFAULT_PITCH_RANGE, Deck, HOT_CUES};
pub use decode::{LoadError, SUPPORTED_EXTENSIONS, artist_and_title, is_supported, load_track};
pub use dsp::{EQ_HIGH, EQ_LOW, EQ_MID};
pub use engine::{Engine, EngineError};
pub use mixer::{DECK_COUNT, Mixer};
pub use processor::{Command, DeckStatus, EngineStatus, Processor};
pub use sampler::KIT_NAMES;
pub use track::Track;
