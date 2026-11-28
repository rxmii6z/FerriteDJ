//! # ferrite-core
//!
//! The audio engine behind FerriteDJ.
//!
//! - [`decode`] turns audio files into in-memory [`Track`]s.
//! - [`Deck`] plays one track (transport, cue, pitch, volume).
//! - [`Mixer`] combines the decks through a crossfader and master volume.
//! - [`Processor`] runs on the audio thread and is driven by [`Command`]s.
//! - [`Engine`] connects the processor to the sound card through `cpal`.

pub mod deck;
pub mod decode;
pub mod engine;
pub mod mixer;
pub mod processor;
pub mod track;

pub use deck::{DEFAULT_PITCH_RANGE, Deck};
pub use decode::{LoadError, SUPPORTED_EXTENSIONS, load_track};
pub use engine::{Engine, EngineError};
pub use mixer::{DECK_COUNT, Mixer};
pub use processor::{Command, DeckStatus, EngineStatus, Processor};
pub use track::Track;
