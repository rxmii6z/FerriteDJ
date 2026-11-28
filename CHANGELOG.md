# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/).

## [0.1.0] — 2026-11-28

### Added

- Audio engine (`ferrite-core`): in-memory decoding with Symphonia, two decks
  with play/pause, cue, seek, pitch and volume, constant-power crossfader,
  master volume, lock-free real-time processor and cpal output.
- Desktop UI (`ferrite-dj`): two decks with overview waveforms, mixer section,
  master peak meter, file dialog and drag & drop loading.
- CI on Linux, Windows and macOS (fmt, clippy, tests).
