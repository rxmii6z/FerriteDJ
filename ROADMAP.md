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

## 0.2 — Pro layout & beatmatching (in progress)

- [x] DJ-software layout: rhythm view, mirrored decks, central mixer, browser, sampler
- [x] BPM detection and beat grid
- [x] SYNC (tempo + beat phase), tempo display, pitch ranges ±8/16/25/50 %
- [x] Nudge / pitch bend (jog wheel and buttons)
- [x] Scrolling zoomed waveforms with beat and bar markers
- [ ] Key lock (time-stretching without pitch change)
- [ ] Manual beat grid adjustment

## 0.3 — Mixer

- [x] 3-band EQ (near-kill), gain/trim per channel
- [x] Filter knob (LP/HP)
- [x] VU meters per channel
- [ ] Headphone cue (PFL) on a second output, cue/master mix
- [ ] Soft limiter on master
- [ ] Audio device selection and buffer size settings

## 0.4 — Performance

- [x] Hot cues (8 per deck)
- [x] Loops: auto loop, loop in/out, halve/double, loop pads
- [x] Jog wheel (scrub / nudge)
- [x] Basic keyboard shortcuts (play/pause)
- [ ] Save cues and loops per track
- [ ] Loop roll, slicer, vinyl-mode scratching
- [ ] Full keyboard mapping

## 0.5 — Library

- [x] Folder browser with search
- [ ] Tag reading (ID3, Vorbis comments, MP4) and cover art
- [ ] Track database (BPM, key, cues, play count), sortable columns
- [ ] Playlists, crates, history
- [ ] Background analysis queue
- [ ] Streaming decode for very long files

## 0.6 — Effects & sampler

- [x] Sampler pads with a built-in kit
- [ ] Loading your own samples, sampler banks
- [ ] Effect chain per deck: echo, flanger, reverb, beat-synced effects
- [ ] 4-deck mode

## 0.7 — Hardware & output

- [ ] MIDI controller support with mappable presets
- [ ] Recording the mix to file
- [ ] Live streaming output

## Later

- Stem separation, timecode vinyl (DVS), video mixing, skins, plugin API.
