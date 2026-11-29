# FerriteDJ

**Open-source DJ software written in Rust.**

FerriteDJ aims to become a free, fast and reliable alternative to commercial DJ
software such as VirtualDJ: two (then more) decks, a mixer, effects, a music
library and controller support — with a real-time audio engine written in safe
Rust.

> ⚠️ **Status: early development.** Two decks, a mixer, a browser and a sampler
> work; plenty is still missing — see the [roadmap](ROADMAP.md).

## Features

**Layout** — scrolling "rhythm" waveforms on top, two mirrored decks around a
central mixer, and a browser + sampler at the bottom.

- **Decks**: play/pause, CDJ-style **cue**, overview waveform with click-to-seek,
  **jog wheel** (scrub when paused, nudge when playing), pitch fader with
  ±8/16/25/50 % ranges and pitch-bend buttons
- **BPM detection** and beat grid, **SYNC** (tempo + beat phase)
- **8 hot cues** per deck, **loops** (in/out, auto loops from 1/4 to 32 beats,
  resize, loop pads)
- **Rhythm view**: zoomed scrolling waveforms of both decks with bass/treble
  colouring and beat/bar markers, scaled by tempo for visual beatmatching
- **Mixer**: gain, 3-band EQ (near-kill), LP/HP **filter** knob, channel faders
  with VU meters, constant-power **crossfader**, master volume
- **Sampler**: 12 pads with a built-in, synthesised kit (kicks, snare, clap,
  hats, stabs, bass, laser, horn)
- **Browser**: folder tree, file list with search, drag a track onto a deck,
  double-click or right-click to load
- Loads **MP3, WAV, FLAC, OGG/Vorbis, AAC/M4A, ALAC, AIFF**… (via
  [Symphonia](https://github.com/pdeljanov/Symphonia))
- Cross-platform: Windows, macOS, Linux

## Getting started

You need a recent stable Rust toolchain ([rustup](https://rustup.rs)).

```sh
git clone https://github.com/rxmii6z/FerriteDJ.git
cd FerriteDJ
cargo run --release
# or preload both decks:
cargo run --release -- track_a.mp3 track_b.mp3
```

On **Linux**, install the ALSA and GTK development packages first:

```sh
sudo apt install libasound2-dev libgtk-3-dev libxkbcommon-dev libwayland-dev
```

## Using it

| Action | How |
| --- | --- |
| Load a track | Drag it from the browser onto a deck, double-click it, right-click → *Load on deck*, click the deck letter, or drop a file from your file manager |
| Play / pause | **▶ / ⏸**, or <kbd>Space</kbd> (deck A) / <kbd>Enter</kbd> (deck B) |
| Cue | **CUE** while paused sets the cue point; while playing, jumps back to it and stops |
| Hot cues | Empty pad: store the position · set pad: jump and play · right-click: delete |
| Loops | **IN** / **OUT**, or the auto-loop size between **‹ ›**; the **LOOPS** tab turns the pads into loop sizes |
| Seek / scrub | Click the overview waveform, or spin the jog wheel while paused |
| Nudge | Spin the jog wheel while playing, or hold **−** / **+** under the pitch fader |
| Sync | **SYNC** matches the tempo (and the beats, if the other deck is playing) |
| Knobs | Drag up/down (hold <kbd>Shift</kbd> for fine control), double-click to reset |
| Crossfader | Double-click to centre it |

## Project layout

```
crates/
├── ferrite-core/   # audio engine — no UI dependency
│   ├── decode.rs     file decoding (Symphonia) into in-memory tracks
│   ├── analysis.rs   zoomed waveform + BPM / beat grid detection
│   ├── track.rs      decoded audio + waveforms + beat grid
│   ├── deck.rs       transport, cue, hot cues, loops, pitch, resampling
│   ├── dsp.rs        channel strip: trim, 3-band EQ, filter (biquads)
│   ├── sampler.rs    one-shot pads + synthesised built-in kit
│   ├── mixer.rs      channel strips, crossfader, sampler, master
│   ├── processor.rs  real-time side: commands in, audio + status out
│   └── engine.rs     sound card output (cpal)
└── ferrite-app/    # desktop UI (egui / eframe), binary `ferrite-dj`
    ├── app.rs          state + window layout
    ├── rhythm.rs       scrolling waveforms
    ├── deck_view.rs    decks
    ├── mixer_view.rs   mixer
    ├── browser.rs      folder tree + file list
    ├── sampler_view.rs sampler pads
    └── widgets.rs      knobs, jog wheel, pads, VU meters
```

The audio thread never locks, allocates or touches the disk: the UI sends
`Command`s through a lock-free channel, reads playback state from atomics, and
decodes files on background threads.

## Development

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all
```

Contributions are welcome — see [CONTRIBUTING.md](CONTRIBUTING.md).

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.

FerriteDJ is an independent project and is not affiliated with VirtualDJ or
Atomix Productions.
