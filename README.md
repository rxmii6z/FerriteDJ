# FerriteDJ

**Open-source DJ software written in Rust.**

FerriteDJ aims to become a free, fast and reliable alternative to commercial DJ
software such as VirtualDJ: decks, a mixer, effects, a music library, automix
and controller support — with a real-time audio engine written in safe Rust.

> ⚠️ **Status: early development.** The core DJ workflow works; see
> [docs/FEATURE_PARITY.md](docs/FEATURE_PARITY.md) for what is done and what is
> missing, and the [roadmap](ROADMAP.md).

## Features

**Layout** — deck panels on top (cover art, title, BPM, key, time, beat
counter, overview waveform) with a beat phase meter between them; zoomable
scrolling "rhythm" waveforms; two mirrored decks (effects, pitch, jog wheel,
key / loop controls, transport, pads) around a central mixer; the browser
with a side view (sampler, automix, sidelist, history, lists) at the bottom.

- **Decks**: play/pause, CDJ-style **cue** (set, return, preview while held),
  stop, **brake**, **reverse**, overview waveform with click-to-seek, elapsed /
  remaining time
- **Jog wheel**: vinyl mode (**scratch**) or CD mode (nudge / scrub)
- **Pitch**: fader with ±8/16/25/50 % ranges, pitch bend, **key lock**
  (time-stretching), **key shift** and one-click **key match**
- **Analysis**: BPM and beat grid, **musical key** (Camelot or musical
  notation, coloured by harmonic compatibility), loudness for **auto gain**,
  silence detection; beat grid editing (×2, /2, shift, set downbeat, tap
  tempo); beat counter and beat phase meter
- **SYNC** (tempo + beat phase), **quantize**, **slip mode**
- **Performance pads**: hot cues (saved per track), auto loops, **loop roll**,
  **beat jump**, sampler, **keycue**; manual loops with reloop and move
- **Effects**: 3 slots per deck plus a master effect — echo, reverb, flanger,
  phaser, beat-synced cut, distortion, bit crusher, noise sweep; any of them can
  sit on the filter knob as a **colour effect**
- **Mixer**: gain, 3-band EQ, filter, VU meters, **headphone cue (PFL)** with
  cue/master mix (4-channel cards or mono split on a Y cable), crossfader
  curves and reverse (hamster), master **limiter**
- **Sampler**: 12 pads with a built-in synthesised kit; drop your own samples
  on pads; on/off, hold, stutter and unmute modes, looping pads
- **Library**: tags (title, artist, album, genre, year, BPM, key), sortable
  columns, search with filters (`bpm>120 key~8A genre=house`), key-match
  column, batch analysis, **sidelist**, **history** grouped by day, **lists**
  with M3U import / export
- **Automix**: queue, smart (bar-aligned, beat-matched) or plain fades,
  silence trimming, repeat, shuffle, remove played, mix now
- **Recording** the master to a 24-bit WAV file
- **Settings**: audio device, output mode, buffer size, defaults; everything
  is remembered between sessions
- **Keyboard map** for both decks (see below)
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
| Cue | Paused: **CUE** sets the cue point; hold it on the cue point to preview. Playing: back to the cue |
| Pads | Pick a page (**CUES, LOOP, ROLL, JUMP, SAMPLER, KEYCUE**); right-click a hot cue to delete it |
| Scratch / nudge | **VINYL** on: hold the jog to scratch. Off: spin it to nudge (or scrub when paused) |
| Key | **KEYLOCK** keeps the key when changing tempo; **− / +** shift it; **MATCH** (or right-click **KEY**) matches the other deck |
| Effects | Choose an effect in a slot, switch it **ON**, adjust its two parameters |
| Headphones | Pick an output mode in **SETTINGS**, then press **CUE** on a channel |
| Search | Words must all match; filters: `bpm>120`, `key=8A`, `key~8A` (compatible), `genre=…`, `year>=2010`, `length<300` |
| Automix | Add tracks (right-click → *Add to automix*, or drop them on the queue), then **START AUTOMIX** |
| Record | **REC** in the top bar; files go to `Music/FerriteDJ Recordings` |
| Knobs and faders | Drag (hold <kbd>Shift</kbd> for fine control), double-click to reset |
| Rhythm view | Drag a waveform to move the track (scratch while playing); mouse wheel to zoom |
| Tap tempo | Click **TAP** in time with the music, 4 times or more |

### Keyboard

| Deck A | Deck B | Action |
| --- | --- | --- |
| <kbd>Alt+1</kbd> | <kbd>Alt+7</kbd> | Play / pause |
| <kbd>Alt+2</kbd> | <kbd>Alt+8</kbd> | Cue |
| <kbd>Alt+3</kbd> | <kbd>Alt+9</kbd> | Stop |
| <kbd>Alt+4</kbd> | <kbd>Alt+0</kbd> | Loop on / off |
| <kbd>Alt+5</kbd> / <kbd>Alt+6</kbd> | <kbd>Alt+-</kbd> / <kbd>Alt+=</kbd> | Halve / double the loop |
| <kbd>Alt+Q</kbd> | <kbd>Alt+U</kbd> | Sync |
| <kbd>Alt+W</kbd> / <kbd>Alt+E</kbd> | <kbd>Alt+I</kbd> / <kbd>Alt+O</kbd> | Nudge (hold) |
| <kbd>Alt+R</kbd> / <kbd>Alt+T</kbd> / <kbd>Alt+Y</kbd> | <kbd>Alt+P</kbd> / <kbd>Alt+[</kbd> / <kbd>Alt+]</kbd> | Pitch down / up / reset |
| <kbd>Alt+A S D F Z X C V</kbd> | <kbd>Alt+J K L ; M , . /</kbd> | Pads 1–8 |
| <kbd>Alt+G</kbd> | <kbd>Alt+'</kbd> | Next pad page |
| <kbd>Ctrl+←</kbd> | <kbd>Ctrl+→</kbd> | Load the selected track |

<kbd>Alt+←</kbd> / <kbd>Alt+→</kbd> move the crossfader, <kbd>Shift+Esc</kbd>
opens the settings.

## Project layout

```
crates/
├── ferrite-core/     # audio engine — no UI dependency
│   ├── decode.rs       file decoding (Symphonia) into in-memory tracks
│   ├── analysis.rs     zoomed waveform, BPM / beat grid, gain, silence
│   ├── key.rs          key detection, Camelot notation, harmonic matching
│   ├── track.rs        decoded audio + analysis results
│   ├── deck.rs         transport, cues, loops, rolls, slip, scratch, pitch
│   ├── stretch.rs      time-stretching for key lock and key shift
│   ├── dsp.rs          channel strip: trim, 3-band EQ, filter (biquads)
│   ├── effects.rs      echo, reverb, flanger, phaser, cut, distortion…
│   ├── sampler.rs      sampler pads, trigger modes, built-in kit
│   ├── mixer.rs        FX slots, headphone cue, crossfader, limiter
│   ├── recorder.rs     recording the master to WAV
│   ├── processor.rs    real-time side: commands in, audio + status out
│   └── engine.rs       sound card output (cpal), device selection
├── ferrite-library/  # what FerriteDJ remembers
│   ├── tags.rs         tag reading (lofty)
│   ├── db.rs           track database (JSON)
│   ├── query.rs        search / filter syntax
│   ├── history.rs      play history by day
│   └── playlist.rs     lists, sidelist, M3U
└── ferrite-app/      # desktop UI (egui / eframe), binary `ferrite-dj`
    ├── app.rs            state, loading, history, recording, layout
    ├── deck_view.rs      deck panels, decks, pads, effects
    ├── mixer_view.rs     mixer
    ├── browser.rs        folder tree + file list
    ├── side_view.rs      automix, sidelist, history, lists
    ├── automix.rs        automix logic
    ├── sampler_view.rs   sampler pads
    ├── settings*.rs      settings and their window
    ├── keyboard.rs       keyboard map
    └── widgets.rs        knobs, jog wheel, pads, VU meters
```

The audio thread never locks, allocates or touches the disk: the UI sends
`Command`s through a lock-free channel, reads playback state from atomics,
and decodes, analyses and records on other threads.

Settings, the track database, history and lists are stored as JSON in the
user data folder (`%APPDATA%\FerriteDJ` on Windows, `~/.local/share/ferritedj`
on Linux, `~/Library/Application Support/org.FerriteDJ.FerriteDJ` on macOS).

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
