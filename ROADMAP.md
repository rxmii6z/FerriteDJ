# Roadmap

The long-term goal is feature parity with mainstream DJ software (see
[docs/FEATURE_PARITY.md](docs/FEATURE_PARITY.md) for the detailed checklist).
Versions below are a rough plan, not promises; order may change with
contributions.

## 0.1 — Foundations ✅

- [x] Cargo workspace: `ferrite-core` (engine) + `ferrite-app` (UI)
- [x] Decode common formats to memory (Symphonia)
- [x] Real-time output (cpal), lock-free command/status channels
- [x] Two decks: play/pause, cue, seek, pitch ±8 %, volume
- [x] Crossfader (constant power), master volume, peak meter
- [x] Overview waveform, drag & drop loading
- [x] CI on Linux, Windows and macOS

## 0.2 — Pro layout & beatmatching ✅

- [x] DJ-software layout: rhythm view, mirrored decks, central mixer, browser, sampler
- [x] BPM detection and beat grid
- [x] SYNC (tempo + beat phase), tempo display, pitch ranges ±8/16/25/50 %
- [x] Nudge / pitch bend (jog wheel and buttons)
- [x] Scrolling zoomed waveforms with beat and bar markers
- [x] Key lock (time-stretching without pitch change), key shift
- [x] Beat grid adjustment (×2, /2, shift, set downbeat)
- [x] Tap tempo, beat counter, beat phase meter

## 0.3 — Mixer ✅

- [x] 3-band EQ (near-kill), gain/trim per channel
- [x] Filter knob (LP/HP), colour effects on the filter knob
- [x] VU meters per channel
- [x] Headphone cue (PFL) on outputs 3/4 or mono split, cue/master mix
- [x] Limiter on master
- [x] Audio device selection and buffer size settings
- [x] Crossfader curves and hamster mode, auto gain

## 0.4 — Performance ✅

- [x] Hot cues (8 per deck), saved per track
- [x] Loops: auto loop, loop in/out, halve/double, reloop, move, loop pads
- [x] Loop roll, beat jump, keycue pads, quantize
- [x] Jog wheel: vinyl scratching, CD nudge
- [x] Slip mode, reverse, brake, CDJ cue preview
- [x] Full default keyboard mapping
- [ ] Saved loops, slicer, cue-loop pads

## 0.5 — Library ✅

- [x] Folder browser with search and filter syntax
- [x] Tag reading (ID3, Vorbis comments, MP4…)
- [x] Track database (BPM, key, gain, cues, play count), sortable columns
- [x] Musical key detection and harmonic match column
- [x] Background analysis queue
- [x] Lists with M3U import/export, sidelist, history
- [x] Cover art
- [ ] Tag editor
- [ ] Streaming decode for very long files

## 0.6 — Effects, sampler, automix ✅

- [x] Sampler pads with a built-in kit, your own samples, trigger modes, loops
- [x] 3 effect slots per deck plus master: echo, reverb, flanger, phaser,
      cut, distortion, bit crusher, noise
- [x] Automix with smart / fade / back-to-back transitions
- [x] Recording the master to WAV
- [ ] Sampler banks, recording samples from a deck
- [ ] VST plugins

## 0.7 — Hardware & output

- [ ] MIDI controller support with mappable presets
- [ ] 4-deck mode
- [ ] MP3 / FLAC recording, live streaming (Icecast)
- [ ] Microphone input

## Later

- Stem separation, timecode vinyl (DVS), video mixing, skins, plugin API.
