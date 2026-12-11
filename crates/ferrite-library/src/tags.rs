//! Reading metadata from audio files.

use std::path::Path;

use lofty::prelude::*;

/// Metadata found in a file's tags. Missing fields are `None`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TagInfo {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub genre: Option<String>,
    pub year: Option<u32>,
    pub comment: Option<String>,
    /// Key as written by the tagger (e.g. `"8A"`, `"Am"`).
    pub key: Option<String>,
    pub bpm: Option<f64>,
    pub duration_secs: Option<f64>,
}

/// Reads the tags of `path`. Unreadable files give an empty [`TagInfo`].
pub fn read_tags(path: &Path) -> TagInfo {
    let Ok(file) = lofty::read_from_path(path) else {
        return TagInfo::default();
    };
    let duration = file.properties().duration().as_secs_f64();
    let mut info = TagInfo {
        duration_secs: (duration > 0.0).then_some(duration),
        ..TagInfo::default()
    };
    let Some(tag) = file.primary_tag().or_else(|| file.first_tag()) else {
        return info;
    };
    let text = |key: ItemKey| {
        tag.get_string(key)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    info.title = text(ItemKey::TrackTitle);
    info.artist = text(ItemKey::TrackArtist);
    info.album = text(ItemKey::AlbumTitle);
    info.genre = text(ItemKey::Genre);
    info.comment = text(ItemKey::Comment);
    info.key = text(ItemKey::InitialKey);
    info.year = text(ItemKey::RecordingDate)
        .or_else(|| text(ItemKey::Year))
        .as_deref()
        .and_then(parse_year);
    info.bpm = text(ItemKey::Bpm)
        .or_else(|| text(ItemKey::IntegerBpm))
        .as_deref()
        .and_then(parse_bpm);
    info
}

/// Image file names looked for next to a track when it has no embedded art.
const FOLDER_ART: [&str; 8] = [
    "cover.jpg",
    "cover.png",
    "folder.jpg",
    "folder.png",
    "front.jpg",
    "front.png",
    "albumart.jpg",
    "album.jpg",
];

/// Encoded bytes (JPEG / PNG…) of the cover art of `path`: the embedded
/// front cover, any embedded picture, or a cover image in the same folder.
pub fn read_cover(path: &Path) -> Option<Vec<u8>> {
    if let Ok(file) = lofty::read_from_path(path) {
        let pictures = file.tags().iter().flat_map(|tag| tag.pictures());
        let mut first = None;
        for picture in pictures {
            if picture.pic_type() == lofty::picture::PictureType::CoverFront {
                return Some(picture.data().to_vec());
            }
            first.get_or_insert(picture);
        }
        if let Some(picture) = first {
            return Some(picture.data().to_vec());
        }
    }
    let dir = path.parent()?;
    FOLDER_ART
        .iter()
        .find_map(|name| std::fs::read(dir.join(name)).ok())
}

/// First four-digit number of a date string (`"2019-04-01"` → 2019).
fn parse_year(text: &str) -> Option<u32> {
    let digits: String = text.chars().take_while(char::is_ascii_digit).collect();
    let year: u32 = digits.get(..4)?.parse().ok()?;
    (1000..=9999).contains(&year).then_some(year)
}

fn parse_bpm(text: &str) -> Option<f64> {
    let bpm: f64 = text.trim().replace(',', ".").parse().ok()?;
    (20.0..=400.0).contains(&bpm).then_some(bpm)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn years_and_bpms() {
        assert_eq!(parse_year("2019-04-01"), Some(2019));
        assert_eq!(parse_year("1999"), Some(1999));
        assert_eq!(parse_year("99"), None);
        assert_eq!(parse_bpm("128"), Some(128.0));
        assert_eq!(parse_bpm("123,5"), Some(123.5));
        assert_eq!(parse_bpm("0"), None);
    }

    #[test]
    fn folder_art_is_found() {
        let dir = std::env::temp_dir().join(format!("ferrite-cover-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let track = dir.join("song.mp3");
        assert_eq!(read_cover(&track), None);
        std::fs::write(dir.join("folder.jpg"), b"jpeg").unwrap();
        assert_eq!(read_cover(&track).as_deref(), Some(&b"jpeg"[..]));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn missing_file_has_no_tags() {
        assert_eq!(
            read_tags(Path::new("/no/such/file.mp3")),
            TagInfo::default()
        );
    }
}
