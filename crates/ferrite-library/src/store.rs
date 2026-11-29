//! JSON persistence helpers and the folders FerriteDJ stores its data in.

use std::io;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde::de::DeserializeOwned;

/// Per-user data folder (database, history, lists), created on demand.
///
/// - Windows: `%APPDATA%\FerriteDJ\data`
/// - macOS: `~/Library/Application Support/org.FerriteDJ.FerriteDJ`
/// - Linux: `~/.local/share/ferritedj`
pub fn data_dir() -> Option<PathBuf> {
    let dirs = directories::ProjectDirs::from("org", "FerriteDJ", "FerriteDJ")?;
    let dir = dirs.data_dir().to_owned();
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

/// Default folder for recordings: `Music/FerriteDJ Recordings`.
pub fn default_record_dir() -> Option<PathBuf> {
    let user = directories::UserDirs::new()?;
    let base = user
        .audio_dir()
        .map(Path::to_owned)
        .unwrap_or_else(|| user.home_dir().to_owned());
    Some(base.join("FerriteDJ Recordings"))
}

/// Loads `path` as JSON; missing or unreadable files give `T::default()`
/// (a corrupt file is kept aside as `*.bad` so nothing is silently lost).
pub fn load_json<T: DeserializeOwned + Default>(path: &Path) -> T {
    let Ok(text) = std::fs::read_to_string(path) else {
        return T::default();
    };
    match serde_json::from_str(&text) {
        Ok(value) => value,
        Err(err) => {
            log::warn!("{} is not valid ({err}); starting fresh", path.display());
            let _ = std::fs::rename(path, path.with_extension("bad"));
            T::default()
        }
    }
}

/// Saves `value` as pretty JSON, atomically (write to a temporary file, then
/// rename), so a crash never leaves a half-written file.
pub fn save_json<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string_pretty(value).map_err(io::Error::other)?;
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
    struct Thing {
        name: String,
        count: u32,
    }

    #[test]
    fn json_round_trip_and_fallbacks() {
        let dir = std::env::temp_dir().join(format!("ferrite-store-{}", std::process::id()));
        let path = dir.join("thing.json");
        assert_eq!(load_json::<Thing>(&path), Thing::default());

        let thing = Thing {
            name: "x".into(),
            count: 3,
        };
        save_json(&path, &thing).unwrap();
        assert_eq!(load_json::<Thing>(&path), thing);

        std::fs::write(&path, "{ not json").unwrap();
        assert_eq!(load_json::<Thing>(&path), Thing::default());
        assert!(path.with_extension("bad").exists());
        std::fs::remove_dir_all(&dir).ok();
    }
}
