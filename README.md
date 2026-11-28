# FerriteDJ

**Open-source DJ software written in Rust.**

FerriteDJ aims to become a free, fast and reliable alternative to commercial DJ
software such as VirtualDJ: two (then more) decks, a mixer, effects, a music
library and controller support — with a real-time audio engine written in safe
Rust.

> ⚠️ **Status: 0.1 — early prototype.** It plays and mixes two tracks. Plenty is
> missing; see the [roadmap](ROADMAP.md).

## Features (v0.1)

- **Two decks** with play/pause, CDJ-style **cue** button, and click-to-seek on
  an overview **waveform**
- **Pitch fader** (±8 %) and channel **volume** per deck
- **Crossfader** with a constant-power curve, plus **master volume** and peak meter
- Loads **MP3, WAV, FLAC, OGG/Vorbis, AAC/M4A, ALAC, AIFF**… (via
  [Symphonia](https://github.com/pdeljanov/Symphonia))
- Load with the **📂 Load** button or by **dragging files** onto a deck
- Cross-platform: Windows, macOS, Linux

## Getting started

You need a recent stable Rust toolchain ([rustup](https://rustup.rs)).

```sh
git clone https://github.com/rxmii6z/FerriteDJ.git
cd FerriteDJ
cargo run --release
```

On **Linux**, install the ALSA and GTK development packages first:

```sh
sudo apt install libasound2-dev libgtk-3-dev libxkbcommon-dev libwayland-dev
```

## Using it

| Action | How |
| --- | --- |
| Load a track | **📂 Load** on a deck, or drop a file on the left/right half of the window |
| Play / pause | **▶ / ⏸** |
| Cue | **CUE** while paused sets the cue point; while playing, jumps back to it and stops |
| Seek | Click or drag on the waveform |
| Pitch | Pitch slider (±8 %), **0** resets it |
| Crossfader | Bottom slider; double-click to centre it |

## Project layout

```
crates/
├── ferrite-core/   # audio engine — no UI dependency
│   ├── decode.rs     file decoding (Symphonia) into in-memory tracks
│   ├── track.rs      decoded audio + overview waveform
│   ├── deck.rs       transport, cue, pitch, volume, resampling
│   ├── mixer.rs      crossfader + master
│   ├── processor.rs  real-time side: commands in, audio + status out
│   └── engine.rs     sound card output (cpal)
└── ferrite-app/    # desktop UI (egui / eframe), binary `ferrite-dj`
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
