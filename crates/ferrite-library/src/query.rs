//! Browser search syntax.
//!
//! A query is a list of space-separated terms; a track must match all of
//! them. Plain words are searched in the title, artist, album, genre and file
//! name. `field<op>value` terms filter on a field:
//!
//! | Term | Meaning |
//! | --- | --- |
//! | `bpm>120`, `bpm<=128`, `bpm=124` | tempo |
//! | `key=8A`, `key=Am` | exact key |
//! | `key~8A` | harmonically compatible with 8A |
//! | `genre=house`, `artist=daft` | field contains the text |
//! | `year>=2010`, `plays>0`, `length<300` (seconds) | numeric fields |
//!
//! Quotes group words: `artist="daft punk"`, `"one more"`.

use ferrite_core::{KeyMatch, MusicalKey};

use crate::db::TrackRecord;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    Eq,
    Lt,
    Le,
    Gt,
    Ge,
    /// Key compatibility, or "contains" for text.
    Like,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    Title,
    Artist,
    Album,
    Genre,
    Comment,
    Bpm,
    Key,
    Year,
    Plays,
    Length,
}

impl Field {
    fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "title" => Field::Title,
            "artist" => Field::Artist,
            "album" => Field::Album,
            "genre" => Field::Genre,
            "comment" => Field::Comment,
            "bpm" => Field::Bpm,
            "key" => Field::Key,
            "year" => Field::Year,
            "plays" | "playcount" => Field::Plays,
            "length" | "duration" => Field::Length,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Condition {
    field: Field,
    op: Op,
    value: String,
}

/// A parsed search query.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Query {
    words: Vec<String>,
    conditions: Vec<Condition>,
}

/// Splits on spaces, keeping quoted parts together (quotes removed).
fn tokens(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    for c in text.chars() {
        match c {
            '"' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => {
                if !current.is_empty() {
                    out.push(std::mem::take(&mut current));
                }
            }
            c => current.push(c),
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

impl Query {
    pub fn parse(text: &str) -> Self {
        let mut query = Query::default();
        for token in tokens(&text.to_lowercase()) {
            match parse_condition(&token) {
                Some(condition) => query.conditions.push(condition),
                None => query.words.push(token),
            }
        }
        query
    }

    pub fn is_empty(&self) -> bool {
        self.words.is_empty() && self.conditions.is_empty()
    }

    /// Whether `record` satisfies every term.
    pub fn matches(&self, record: &TrackRecord) -> bool {
        if !self.words.is_empty() {
            let haystack = format!(
                "{} {} {} {} {}",
                record.title,
                record.artist,
                record.album,
                record.genre,
                record.file_name()
            )
            .to_lowercase();
            if !self.words.iter().all(|w| haystack.contains(w.as_str())) {
                return false;
            }
        }
        self.conditions.iter().all(|c| c.matches(record))
    }
}

fn parse_condition(token: &str) -> Option<Condition> {
    let at = token.find(['=', '<', '>', '~'])?;
    let field = Field::parse(&token[..at])?;
    let rest = &token[at..];
    let (op, len) = if rest.starts_with(">=") {
        (Op::Ge, 2)
    } else if rest.starts_with("<=") {
        (Op::Le, 2)
    } else {
        match rest.as_bytes()[0] {
            b'=' => (Op::Eq, 1),
            b'<' => (Op::Lt, 1),
            b'>' => (Op::Gt, 1),
            _ => (Op::Like, 1),
        }
    };
    let value = rest[len..].trim().to_owned();
    (!value.is_empty()).then_some(Condition { field, op, value })
}

impl Condition {
    fn matches(&self, r: &TrackRecord) -> bool {
        let text = |field: &str| field.to_lowercase().contains(self.value.as_str());
        match self.field {
            Field::Title => text(&r.title),
            Field::Artist => text(&r.artist),
            Field::Album => text(&r.album),
            Field::Genre => text(&r.genre),
            Field::Comment => text(&r.comment),
            Field::Bpm => self.number(r.bpm),
            Field::Year => self.number(r.year.map(f64::from)),
            Field::Plays => self.number(Some(f64::from(r.play_count))),
            Field::Length => self.number(r.duration_secs),
            Field::Key => {
                let (Some(wanted), Some(key)) = (MusicalKey::parse(&self.value), r.key()) else {
                    return false;
                };
                match self.op {
                    Op::Like => key.matches(wanted) != KeyMatch::Clash,
                    _ => key == wanted,
                }
            }
        }
    }

    fn number(&self, value: Option<f64>) -> bool {
        let (Some(value), Ok(wanted)) = (value, self.value.parse::<f64>()) else {
            return false;
        };
        match self.op {
            // A whole-number BPM like `bpm=124` matches 124.00–124.99.
            Op::Eq | Op::Like => {
                if wanted.fract() == 0.0 {
                    value.floor() == wanted
                } else {
                    (value - wanted).abs() < 0.005
                }
            }
            Op::Lt => value < wanted,
            Op::Le => value <= wanted,
            Op::Gt => value > wanted,
            Op::Ge => value >= wanted,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn record(title: &str, artist: &str, genre: &str, bpm: f64, key: &str) -> TrackRecord {
        TrackRecord {
            path: PathBuf::from(format!("/m/{artist} - {title}.mp3")),
            title: title.into(),
            artist: artist.into(),
            genre: genre.into(),
            bpm: Some(bpm),
            key: Some(key.into()),
            year: Some(2015),
            duration_secs: Some(240.0),
            ..TrackRecord::default()
        }
    }

    #[test]
    fn words_must_all_match() {
        let r = record("One More Time", "Daft Punk", "House", 123.0, "F#");
        assert!(Query::parse("daft time").matches(&r));
        assert!(Query::parse("\"one more\"").matches(&r));
        assert!(!Query::parse("daft techno").matches(&r));
        assert!(Query::parse("").is_empty());
    }

    #[test]
    fn numeric_filters() {
        let r = record("A", "B", "Techno", 128.4, "Am");
        assert!(Query::parse("bpm>120 bpm<130").matches(&r));
        assert!(Query::parse("bpm=128").matches(&r));
        assert!(!Query::parse("bpm=129").matches(&r));
        assert!(Query::parse("bpm>=128.4").matches(&r));
        assert!(Query::parse("year>=2010 length<300 plays=0").matches(&r));
        assert!(!Query::parse("year<2000").matches(&r));
    }

    #[test]
    fn key_and_text_filters() {
        let r = record("A", "Daft Punk", "Deep House", 124.0, "Am");
        assert!(Query::parse("key=8A").matches(&r));
        assert!(Query::parse("key=am").matches(&r));
        assert!(!Query::parse("key=9A").matches(&r));
        assert!(Query::parse("key~9A").matches(&r));
        assert!(!Query::parse("key~3B").matches(&r));
        assert!(Query::parse("genre=house artist=\"daft punk\"").matches(&r));
        assert!(!Query::parse("genre=trance").matches(&r));
    }

    #[test]
    fn unknown_fields_are_plain_words() {
        let r = record("Ratio=1", "X", "Y", 120.0, "C");
        assert!(Query::parse("ratio=1").matches(&r));
    }
}
