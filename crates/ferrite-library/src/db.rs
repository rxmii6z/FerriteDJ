//! The track database: tags, analysis results, cues and play statistics,
//! keyed by file path and stored as JSON in the data folder.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::store;
use crate::tags::TagInfo;
use crate::time;

/// A loop saved with a track, in seconds.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SavedLoop {
    pub start: f64,
    pub end: f64,
}

/// Everything known about one file.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TrackRecord {
    pub path: PathBuf,
    // ---- tags
    pub title: String,
    pub artist: String,
    pub album: String,
    pub genre: String,
    pub comment: String,
    pub year: Option<u32>,
    pub duration_secs: Option<f64>,
    /// Size and modification time when the tags were read, to notice edits.
    pub file_size: u64,
    pub modified: u64,
    pub tags_read: bool,
    // ---- analysis
    pub bpm: Option<f64>,
    pub first_beat_secs: Option<f64>,
    /// Musical key name (e.g. `"Am"`), see `ferrite_core::MusicalKey`.
    pub key: Option<String>,
    pub gain_db: Option<f32>,
    pub analyzed: bool,
    // ---- performance data
    pub hot_cues: Vec<Option<f64>>,
    pub saved_loops: Vec<SavedLoop>,
    // ---- statistics
    pub play_count: u32,
    pub first_seen: u64,
    pub last_played: Option<u64>,
}

impl TrackRecord {
    /// A fresh record with the title / artist guessed from the file name.
    pub fn from_path(path: &Path) -> Self {
        let (artist, title) = ferrite_core::artist_and_title(path);
        Self {
            path: path.to_owned(),
            title,
            artist: artist.unwrap_or_default(),
            first_seen: time::now(),
            ..Self::default()
        }
    }

    /// Fills the tag fields; empty tags keep the file-name guesses.
    pub fn apply_tags(&mut self, tags: &TagInfo) {
        let set = |field: &mut String, value: &Option<String>| {
            if let Some(v) = value {
                field.clone_from(v);
            }
        };
        set(&mut self.title, &tags.title);
        set(&mut self.artist, &tags.artist);
        set(&mut self.album, &tags.album);
        set(&mut self.genre, &tags.genre);
        set(&mut self.comment, &tags.comment);
        self.year = tags.year.or(self.year);
        self.duration_secs = tags.duration_secs.or(self.duration_secs);
        // Tagged BPM / key are used until FerriteDJ's own analysis runs.
        if !self.analyzed {
            self.bpm = tags.bpm.or(self.bpm);
            if let Some(key) = tags
                .key
                .as_deref()
                .and_then(ferrite_core::MusicalKey::parse)
            {
                self.key = Some(key.name());
            }
        }
        if let Ok(meta) = std::fs::metadata(&self.path) {
            self.file_size = meta.len();
            self.modified = modified_secs(&meta);
        }
        self.tags_read = true;
    }

    /// Whether the file changed on disk since its tags were read.
    pub fn is_stale(&self) -> bool {
        if !self.tags_read {
            return true;
        }
        match std::fs::metadata(&self.path) {
            Ok(meta) => meta.len() != self.file_size || modified_secs(&meta) != self.modified,
            Err(_) => false,
        }
    }

    pub fn key(&self) -> Option<ferrite_core::MusicalKey> {
        self.key
            .as_deref()
            .and_then(ferrite_core::MusicalKey::parse)
    }

    pub fn hot_cue(&self, slot: usize) -> Option<f64> {
        self.hot_cues.get(slot).copied().flatten()
    }

    /// File name, for display and search.
    pub fn file_name(&self) -> String {
        self.path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    }
}

fn modified_secs(meta: &std::fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs())
}

/// Path → record map, persisted as `database.json`.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Database {
    tracks: BTreeMap<PathBuf, TrackRecord>,
    #[serde(skip)]
    file: Option<PathBuf>,
    #[serde(skip)]
    dirty: bool,
}

impl Database {
    /// Opens the database stored in `file` (empty if it doesn't exist yet).
    pub fn open(file: &Path) -> Self {
        let mut db: Database = store::load_json(file);
        db.file = Some(file.to_owned());
        db
    }

    /// Opens the database in the user's data folder, or an in-memory one if
    /// there is no data folder.
    pub fn open_default() -> Self {
        match store::data_dir() {
            Some(dir) => Self::open(&dir.join("database.json")),
            None => Self::default(),
        }
    }

    /// Writes the database if anything changed.
    pub fn save(&mut self) -> io::Result<()> {
        if !self.dirty {
            return Ok(());
        }
        if let Some(file) = &self.file {
            store::save_json(file, self)?;
        }
        self.dirty = false;
        Ok(())
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub fn len(&self) -> usize {
        self.tracks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tracks.is_empty()
    }

    pub fn get(&self, path: &Path) -> Option<&TrackRecord> {
        self.tracks.get(path)
    }

    pub fn iter(&self) -> impl Iterator<Item = &TrackRecord> {
        self.tracks.values()
    }

    /// Record for `path`, created from the file name if it's new. Marks the
    /// database as modified.
    pub fn entry(&mut self, path: &Path) -> &mut TrackRecord {
        self.dirty = true;
        self.tracks
            .entry(path.to_owned())
            .or_insert_with(|| TrackRecord::from_path(path))
    }

    /// Inserts or replaces a whole record.
    pub fn insert(&mut self, record: TrackRecord) {
        self.dirty = true;
        self.tracks.insert(record.path.clone(), record);
    }

    pub fn remove(&mut self, path: &Path) -> Option<TrackRecord> {
        self.dirty = true;
        self.tracks.remove(path)
    }

    /// Stores analysis results.
    pub fn set_analysis(
        &mut self,
        path: &Path,
        bpm: Option<f64>,
        first_beat_secs: Option<f64>,
        key: Option<String>,
        gain_db: f32,
    ) {
        let record = self.entry(path);
        record.bpm = bpm;
        record.first_beat_secs = first_beat_secs;
        record.key = key;
        record.gain_db = Some(gain_db);
        record.analyzed = true;
    }

    pub fn set_hot_cue(&mut self, path: &Path, slot: usize, seconds: Option<f64>) {
        let record = self.entry(path);
        if record.hot_cues.len() <= slot {
            record.hot_cues.resize(slot + 1, None);
        }
        record.hot_cues[slot] = seconds;
        while record.hot_cues.last() == Some(&None) {
            record.hot_cues.pop();
        }
    }

    /// Counts a play of `path` now.
    pub fn mark_played(&mut self, path: &Path) {
        let record = self.entry(path);
        record.play_count += 1;
        record.last_played = Some(time::now());
    }

    /// Drops records whose file no longer exists. Returns how many.
    pub fn remove_missing(&mut self) -> usize {
        let before = self.tracks.len();
        self.tracks.retain(|path, _| path.exists());
        let removed = before - self.tracks.len();
        if removed > 0 {
            self.dirty = true;
        }
        removed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_file(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ferrite-db-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("database.json")
    }

    #[test]
    fn records_survive_a_round_trip() {
        let file = temp_file("rt");
        let track = Path::new("/music/Artist - Title.mp3");
        {
            let mut db = Database::open(&file);
            assert!(db.is_empty());
            db.set_analysis(track, Some(126.0), Some(0.12), Some("Am".into()), -2.5);
            db.set_hot_cue(track, 2, Some(33.0));
            db.mark_played(track);
            db.save().unwrap();
            assert!(!db.is_dirty());
        }
        let db = Database::open(&file);
        let record = db.get(track).unwrap();
        assert_eq!(record.title, "Title");
        assert_eq!(record.artist, "Artist");
        assert_eq!(record.bpm, Some(126.0));
        assert_eq!(record.key().unwrap().camelot(), "8A");
        assert_eq!(record.hot_cue(2), Some(33.0));
        assert_eq!(record.hot_cue(0), None);
        assert_eq!(record.play_count, 1);
        std::fs::remove_dir_all(file.parent().unwrap()).ok();
    }

    #[test]
    fn hot_cue_list_is_trimmed() {
        let mut db = Database::default();
        let track = Path::new("t.wav");
        db.set_hot_cue(track, 4, Some(1.0));
        assert_eq!(db.get(track).unwrap().hot_cues.len(), 5);
        db.set_hot_cue(track, 4, None);
        assert!(db.get(track).unwrap().hot_cues.is_empty());
    }

    #[test]
    fn tags_fill_but_do_not_erase() {
        let mut record = TrackRecord::from_path(Path::new("Some One - Song.flac"));
        record.apply_tags(&TagInfo {
            genre: Some("House".into()),
            bpm: Some(124.0),
            key: Some("10A".into()),
            ..TagInfo::default()
        });
        assert_eq!(record.title, "Song");
        assert_eq!(record.genre, "House");
        assert_eq!(record.bpm, Some(124.0));
        assert_eq!(record.key.as_deref(), Some("Bm"));
    }
}
