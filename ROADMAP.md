# Roadmap

The long-term goal is feature parity with mainstream DJ software. Versions
below are a rough plan, not promises; order may change with contributions.

## 0.1 — Foundations ✅

- [x] Cargo workspace: `ferrite-core` (engine) + `ferrite-app` (UI)
- [x] Decode common formats to memory (Symphonia)
- [x] Real-time output (cpal), lock-free command/status channels
- [x] Two decks: play/pause, cue, seek, pitch ±8 %, volume
- [x] Crossfader (constant power), master volume, peak meter
- [x] Overview waveform, drag & drop loading
- [x] CI on Linux, Windows and macOS

## 0.2 — Beatmatching

- [ ] BPM detection and beat grid
- [ ] SYNC button, tempo display, pitch range options (±6/8/16/50 %)
- [ ] Key lock (time-stretching without pitch change)
- [ ] Nudge / pitch bend
- [ ] Scrolling zoomed waveform with beat markers

## 0.3 — Mixer

- [ ] 3-band EQ with kill switches, gain/trim per channel
- [ ] Filter knob (LP/HP)
- [ ] Headphone cue (PFL) on a second output, cue/master mix
- [ ] Soft limiter on master, VU meters per channel
- [ ] Audio device selection and buffer size settings

## 0.4 — Performance

- [ ] Hot cues (8 per deck), saved per track
- [ ] Loops: auto loop, loop in/out, loop roll, halve/double
- [ ] Jog wheel (scratch / bend)
- [ ] Keyboard shortcuts

## 0.5 — Library

- [ ] Folder browser, tag reading (ID3, Vorbis comments, MP4)
- [ ] Track database (BPM, key, cues, play count), search and sort
- [ ] Playlists, crates, history
- [ ] Background analysis queue
- [ ] Streaming decode for very long files

## 0.6 — Effects & sampler

- [ ] Effect chain per deck: echo, flanger, reverb, beat-synced effects
- [ ] Sampler pads
- [ ] 4-deck mode

## 0.7 — Hardware & output

- [ ] MIDI controller support with mappable presets
- [ ] Recording the mix to file
- [ ] Live streaming output

## Later

- Stem separation, timecode vinyl (DVS), video mixing, skins, plugin API.
