//! Audio file decoding, built on Symphonia.
//!
//! Version 0.1 decodes the whole file into memory up front. That keeps the
//! audio thread trivial (no disk I/O, instant seeking) at the cost of memory:
//! roughly 21 MB per 10 minutes of 44.1 kHz stereo audio.

use std::fs::File;
use std::path::Path;

use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

use crate::track::Track;

/// File extensions the decoder is expected to handle.
pub const SUPPORTED_EXTENSIONS: &[&str] = &[
    "mp3", "wav", "flac", "ogg", "oga", "m4a", "mp4", "aac", "aif", "aiff", "caf", "mka", "webm",
];

/// Errors that can happen while loading a track.
#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    #[error("cannot open file: {0}")]
    Io(#[from] std::io::Error),
    #[error("unsupported or corrupt file: {0}")]
    Decode(#[from] SymphoniaError),
    #[error("the file contains no audio track")]
    NoAudioTrack,
    #[error("the file contains no decodable audio")]
    Empty,
}

/// Decodes an audio file into an in-memory stereo [`Track`].
pub fn load_track(path: &Path) -> Result<Track, LoadError> {
    let file = File::open(path)?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());

    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }

    let mut format = symphonia::default::get_probe().probe(
        &hint,
        mss,
        FormatOptions::default(),
        MetadataOptions::default(),
    )?;

    let track = format
        .default_track(TrackType::Audio)
        .ok_or(LoadError::NoAudioTrack)?;
    let track_id = track.id;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|p| p.audio())
        .ok_or(LoadError::NoAudioTrack)?;
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(params, &AudioDecoderOptions::default())?;

    let mut stereo: Vec<f32> = Vec::new();
    let mut packet_buf: Vec<f32> = Vec::new();
    let mut sample_rate = 0;

    loop {
        let packet = match format.next_packet() {
            Ok(Some(packet)) => packet,
            Ok(None) => break,
            // A truncated file is still worth playing up to where it breaks.
            Err(SymphoniaError::IoError(_)) => break,
            Err(err) => return Err(err.into()),
        };
        if packet.track_id != track_id {
            continue;
        }

        let decoded = match decoder.decode(&packet) {
            Ok(decoded) => decoded,
            // Skip corrupt packets instead of failing the whole track.
            Err(SymphoniaError::DecodeError(err)) => {
                log::warn!("skipping corrupt packet in {}: {err}", path.display());
                continue;
            }
            Err(SymphoniaError::IoError(_)) => continue,
            Err(err) => return Err(err.into()),
        };

        let spec = decoded.spec();
        sample_rate = spec.rate();
        let channels = spec.channels().count();
        if channels == 0 {
            continue;
        }

        packet_buf.resize(decoded.samples_interleaved(), 0.0);
        decoded.copy_to_slice_interleaved(&mut packet_buf);
        append_as_stereo(&mut stereo, &packet_buf, channels);
    }

    if stereo.is_empty() || sample_rate == 0 {
        return Err(LoadError::Empty);
    }

    let (artist, title) = artist_and_title(path);
    let mut track = Track::from_stereo(stereo, sample_rate, title);
    track.artist = artist;
    track.path = Some(path.to_path_buf());
    Ok(track)
}

/// Guesses artist and title from a file name such as `Artist - Title.mp3`.
pub fn artist_and_title(path: &Path) -> (Option<String>, String) {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Unknown".to_owned());
    match stem.split_once(" - ") {
        Some((artist, title)) if !artist.trim().is_empty() && !title.trim().is_empty() => {
            (Some(artist.trim().to_owned()), title.trim().to_owned())
        }
        _ => (None, stem),
    }
}

/// Returns `true` if the file extension is one the decoder handles.
pub fn is_supported(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        SUPPORTED_EXTENSIONS
            .iter()
            .any(|s| s.eq_ignore_ascii_case(e))
    })
}

/// Appends interleaved samples with `channels` channels to `out` as stereo.
///
/// Mono is duplicated on both sides; anything beyond two channels keeps only
/// the front left/right pair.
fn append_as_stereo(out: &mut Vec<f32>, interleaved: &[f32], channels: usize) {
    out.reserve(interleaved.len() / channels * 2);
    for frame in interleaved.chunks_exact(channels) {
        let (l, r) = match frame {
            [mono] => (*mono, *mono),
            [l, r, ..] => (*l, *r),
            [] => unreachable!("chunks_exact never yields empty chunks"),
        };
        out.push(l);
        out.push(r);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mono_is_duplicated() {
        let mut out = Vec::new();
        append_as_stereo(&mut out, &[0.1, 0.2], 1);
        assert_eq!(out, vec![0.1, 0.1, 0.2, 0.2]);
    }

    #[test]
    fn surround_keeps_front_pair() {
        let mut out = Vec::new();
        append_as_stereo(&mut out, &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0], 3);
        assert_eq!(out, vec![1.0, 2.0, 4.0, 5.0]);
    }

    #[test]
    fn decodes_generated_wav() {
        let dir = std::env::temp_dir().join(format!("ferrite-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("tone.wav");
        write_test_wav(&path, 8_000, 800);

        let track = load_track(&path).expect("wav should decode");
        assert_eq!(track.sample_rate(), 8_000);
        assert_eq!(track.frames(), 800);
        assert_eq!(track.title, "tone");
        // Mono source duplicated to stereo.
        let s = track.samples();
        assert_eq!(s[200], s[201]);

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn splits_artist_and_title() {
        assert_eq!(
            artist_and_title(Path::new("x/Daft Punk - One More Time.mp3")),
            (Some("Daft Punk".into()), "One More Time".into())
        );
        assert_eq!(
            artist_and_title(Path::new("intro.wav")),
            (None, "intro".into())
        );
        assert!(is_supported(Path::new("a.FLAC")));
        assert!(!is_supported(Path::new("a.txt")));
    }

    #[test]
    fn missing_file_is_an_io_error() {
        let err = load_track(Path::new("definitely/not/here.mp3")).unwrap_err();
        assert!(matches!(err, LoadError::Io(_)));
    }

    /// Writes a 16-bit mono PCM WAV file containing a 440 Hz sine.
    fn write_test_wav(path: &Path, rate: u32, frames: u32) {
        let data_len = frames * 2;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes()); // PCM
        bytes.extend_from_slice(&1u16.to_le_bytes()); // mono
        bytes.extend_from_slice(&rate.to_le_bytes());
        bytes.extend_from_slice(&(rate * 2).to_le_bytes());
        bytes.extend_from_slice(&2u16.to_le_bytes());
        bytes.extend_from_slice(&16u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data_len.to_le_bytes());
        for i in 0..frames {
            let t = i as f32 / rate as f32;
            let v = (t * 440.0 * std::f32::consts::TAU).sin() * 0.5;
            bytes.extend_from_slice(&((v * i16::MAX as f32) as i16).to_le_bytes());
        }
        std::fs::write(path, bytes).unwrap();
    }
}
