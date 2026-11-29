//! Play history: every track that stayed on air long enough, grouped by day.

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::playlist::Playlist;
use crate::{store, time};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    /// Unix timestamp (seconds).
    pub played_at: u64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct History {
    entries: Vec<HistoryEntry>,
    #[serde(skip)]
    file: Option<PathBuf>,
}

impl History {
    pub fn open(file: &Path) -> Self {
        let mut history: History = store::load_json(file);
        history.file = Some(file.to_owned());
        history
    }

    pub fn open_default() -> Self {
        match store::data_dir() {
            Some(dir) => Self::open(&dir.join("history.json")),
            None => Self::default(),
        }
    }

    pub fn save(&self) -> io::Result<()> {
        match &self.file {
            Some(file) => store::save_json(file, self),
            None => Ok(()),
        }
    }

    pub fn add(&mut self, entry: HistoryEntry) {
        self.entries.push(entry);
    }

    pub fn entries(&self) -> &[HistoryEntry] {
        &self.entries
    }

    pub fn last(&self) -> Option<&HistoryEntry> {
        self.entries.last()
    }

    /// Entries grouped by day (`YYYY-MM-DD`), most recent day first, each
    /// day in play order.
    pub fn by_day(&self) -> Vec<(String, Vec<&HistoryEntry>)> {
        let mut days: Vec<(String, Vec<&HistoryEntry>)> = Vec::new();
        for entry in &self.entries {
            let day = time::date_string(entry.played_at);
            match days.last_mut() {
                Some((d, list)) if *d == day => list.push(entry),
                _ => days.push((day, vec![entry])),
            }
        }
        days.reverse();
        days
    }

    /// One day's tracks as a playlist (e.g. to export as M3U).
    pub fn day_playlist(&self, day: &str) -> Playlist {
        Playlist {
            name: format!("History {day}"),
            tracks: self
                .entries
                .iter()
                .filter(|e| time::date_string(e.played_at) == day)
                .map(|e| e.path.clone())
                .collect(),
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(title: &str, played_at: u64) -> HistoryEntry {
        HistoryEntry {
            path: PathBuf::from(format!("/m/{title}.mp3")),
            title: title.into(),
            artist: String::new(),
            played_at,
        }
    }

    #[test]
    fn groups_by_day_newest_first() {
        let mut h = History::default();
        let day = 1_795_910_400; // 2026-11-29
        h.add(entry("a", day - 3_600));
        h.add(entry("b", day + 60));
        h.add(entry("c", day + 120));
        let days = h.by_day();
        assert_eq!(days.len(), 2);
        assert_eq!(days[0].0, "2026-11-29");
        assert_eq!(days[0].1.len(), 2);
        assert_eq!(days[0].1[0].title, "b");
        assert_eq!(days[1].0, "2026-11-28");
        assert_eq!(h.day_playlist("2026-11-29").tracks.len(), 2);
    }
}
