# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- New layout inspired by pro DJ software: scrolling "rhythm" waveforms of both
  decks, mirrored decks around a central mixer, browser and sampler at the
  bottom; custom knobs, jog wheels, pads and VU meters.
- Track analysis: zoomed bass/treble waveform, BPM detection and beat grid.
- Decks: 8 hot cues, manual and auto loops (1/4 to 32 beats), loop pads, jog
  wheel (scrub/nudge), pitch bend, pitch ranges up to ±50 %, SYNC (tempo and
  beat phase).
- Mixer: gain, 3-band EQ, LP/HP filter, channel VU meters.
- Sampler: 12 pads with a synthesised built-in kit.
- Browser: folder tree, searchable file list, drag & drop onto decks.
- `ferrite-dj a.mp3 b.mp3` preloads the decks; Space/Enter toggle play.

## [0.1.0] — 2026-11-28

### Added

- Audio engine (`ferrite-core`): in-memory decoding with Symphonia, two decks
  with play/pause, cue, seek, pitch and volume, constant-power crossfader,
  master volume, lock-free real-time processor and cpal output.
- Desktop UI (`ferrite-dj`): two decks with overview waveforms, mixer section,
  master peak meter, file dialog and drag & drop loading.
- CI on Linux, Windows and macOS (fmt, clippy, tests).
