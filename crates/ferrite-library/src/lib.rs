//! # ferrite-library
//!
//! Everything FerriteDJ remembers between sessions:
//!
//! - [`tags`] reads metadata (title, artist, BPM, key…) from audio files;
//! - [`db`] is the track database: tags, analysis results (BPM, beat grid,
//!   key, gain), hot cues, play counts;
//! - [`query`] implements the browser's search / filter syntax;
//! - [`history`] records what was played, grouped by day;
//! - [`playlist`] handles lists and M3U import / export;
//! - [`store`] has the JSON persistence helpers and data folders.

pub mod db;
pub mod history;
pub mod playlist;
pub mod query;
pub mod store;
pub mod tags;
pub mod time;

pub use db::{Database, TrackRecord};
pub use history::{History, HistoryEntry};
pub use playlist::{Lists, Playlist};
pub use query::Query;
pub use tags::{TagInfo, read_cover, read_tags};
