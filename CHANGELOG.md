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
- Decks: CDJ-style cue preview, stop, brake, reverse, vinyl scratching, slip
  mode, quantize, key lock (time-stretching), key shift and key match, loop
  roll, beat jump, keycue pads, reloop and loop move, beat grid editing.
- Analysis: musical key detection (Camelot / musical notation), loudness for
  auto gain, silence detection.
- Effects: 3 slots per deck and a master slot — echo, reverb, flanger, phaser,
  cut, distortion, bit crusher, noise; colour effect on the filter knob.
- Mixer: headphone cue (PFL) with cue/master mix, 4-channel and mono-split
  output modes, crossfader curves, hamster mode, master limiter.
- Sampler: your own samples on pads, on/off, hold, stutter and unmute modes,
  looping pads.
- `ferrite-library` crate: tag reading, track database, filter search, play
  history, lists with M3U import/export, sidelist.
- Browser: tag columns, sorting, key-match column, favourite folders, batch
  analysis in the background.
- Automix with smart, fade and back-to-back transitions.
- Recording the master to 24-bit WAV.
- Settings window (audio device, output mode, buffer size, defaults) and
  persistent settings; full keyboard map.
- Reworked, centred layout: deck panels with cover art, BPM, key, time, beat
  counter and overview waveform; beat phase meter and tempo / key comparison
  between the decks; decks with effects on top, pitch fader, centred jog
  wheel, key / grid / loop controls, transport and pads; club-style mixer
  with faders, master meter and crossfader; REC in the top bar.
- Tap tempo, rhythm view zoom (mouse wheel).
- Rhythm view waveforms can be grabbed: drag to move a paused track, or to
  scratch a playing one.

## [0.1.0] — 2026-11-28

### Added

- Audio engine (`ferrite-core`): in-memory decoding with Symphonia, two decks
  with play/pause, cue, seek, pitch and volume, constant-power crossfader,
  master volume, lock-free real-time processor and cpal output.
- Desktop UI (`ferrite-dj`): two decks with overview waveforms, mixer section,
  master peak meter, file dialog and drag & drop loading.
- CI on Linux, Windows and macOS (fmt, clippy, tests).
