//! Playlists ("lists"), the sidelist, and M3U import / export.

use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::store;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Playlist {
    pub name: String,
    pub tracks: Vec<PathBuf>,
}

impl Playlist {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            tracks: Vec::new(),
        }
    }

    /// Adds `track` unless it is already in the list.
    pub fn add(&mut self, track: &Path) -> bool {
        if self.tracks.iter().any(|t| t == track) {
            return false;
        }
        self.tracks.push(track.to_owned());
        true
    }

    /// Reads an M3U / M3U8 playlist. Relative entries are resolved against
    /// the playlist's folder; comments and blank lines are skipped.
    pub fn read_m3u(path: &Path) -> io::Result<Self> {
        let bytes = std::fs::read(path)?;
        let text = String::from_utf8_lossy(&bytes);
        let base = path.parent().unwrap_or(Path::new(""));
        let tracks = text
            .lines()
            .map(|l| l.trim().trim_start_matches('\u{feff}'))
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(|l| {
                let p = PathBuf::from(l);
                if p.is_absolute() { p } else { base.join(p) }
            })
            .collect();
        let name = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Playlist".into());
        Ok(Self { name, tracks })
    }

    /// Writes the list as an extended M3U8 file (UTF-8, absolute paths).
    pub fn write_m3u(&self, path: &Path) -> io::Result<()> {
        let mut out = io::BufWriter::new(std::fs::File::create(path)?);
        writeln!(out, "#EXTM3U")?;
        for track in &self.tracks {
            let label = track
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            writeln!(out, "#EXTINF:-1,{label}")?;
            writeln!(out, "{}", track.display())?;
        }
        out.flush()
    }
}

/// The user's lists and the sidelist, persisted as `lists.json`.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Lists {
    pub playlists: Vec<Playlist>,
    pub sidelist: Vec<PathBuf>,
    #[serde(skip)]
    file: Option<PathBuf>,
}

impl Lists {
    pub fn open(file: &Path) -> Self {
        let mut lists: Lists = store::load_json(file);
        lists.file = Some(file.to_owned());
        lists
    }

    pub fn open_default() -> Self {
        match store::data_dir() {
            Some(dir) => Self::open(&dir.join("lists.json")),
            None => Self::default(),
        }
    }

    pub fn save(&self) -> io::Result<()> {
        match &self.file {
            Some(file) => store::save_json(file, self),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m3u_round_trip() {
        let dir = std::env::temp_dir().join(format!("ferrite-m3u-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("Set.m3u8");

        let mut list = Playlist::new("Set");
        assert!(list.add(&dir.join("a.mp3")));
        assert!(list.add(&dir.join("b c.flac")));
        assert!(!list.add(&dir.join("a.mp3")));
        list.write_m3u(&file).unwrap();
        assert_eq!(Playlist::read_m3u(&file).unwrap(), list);

        // Relative entries and comments.
        std::fs::write(&file, "#EXTM3U\n\n#EXTINF:1,x\nsub/x.mp3\r\n").unwrap();
        let read = Playlist::read_m3u(&file).unwrap();
        assert_eq!(read.tracks, vec![dir.join("sub/x.mp3")]);
        std::fs::remove_dir_all(&dir).ok();
    }
}
