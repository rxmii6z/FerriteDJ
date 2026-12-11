# Feature parity with VirtualDJ

This is FerriteDJ's checklist against the feature set documented in the
VirtualDJ user manual (<https://virtualdj.com/manuals/virtualdj.html>). It
lists *functionality*, described in our own words; FerriteDJ has its own code,
look and naming.

Legend: ✅ done · 🟡 partial · 📋 planned · ⛔ out of scope (relies on
proprietary online services, licensing or a specific vendor's ecosystem)

## Decks

| Feature | Status | Notes |
| --- | --- | --- |
| Play / pause, CUE with CDJ behaviour (set when paused, preview while held, return when playing) | ✅ | |
| STOP (back to cue) | ✅ | |
| Pitch fader, ranges ±8/16/25/50 %, reset, pitch bend buttons | ✅ | |
| SYNC (tempo + beat phase), half/double tempo matching | ✅ | |
| Jog wheel: CD mode (nudge) and vinyl mode (scratch) | ✅ | |
| Grab the scrolling waveform to move / scratch the track, zoom it | ✅ | |
| Slip mode (scratch, loops, rolls, reverse are temporary) | ✅ | |
| Reverse, brake | ✅ | |
| Key lock / master tempo | ✅ | granular time-stretch with waveform alignment |
| Key display (musical / Camelot), key shift in semitones, key match with the other deck | ✅ | |
| Time display elapsed / remaining toggle | ✅ | |
| Track info: artist, title, BPM, key, waveform, cue markers | ✅ | |
| Cover art (embedded picture or folder image) | ✅ | shown in the deck panel |
| Auto options: match BPM on load, sync on play, pitch lock | 📋 | |
| Clone deck | 📋 | |
| 4-deck mode | 📋 | |
| Beat counter (beat lights, bar.beat) and beat phase meter between the decks | ✅ | |
| Beat grid editing (tap, shift downbeat, ×2 /2, nudge grid) | ✅ | |

## Loops

| Feature | Status | Notes |
| --- | --- | --- |
| Manual loop IN/OUT, exit, reloop | ✅ | |
| Auto loop 1/32 to 32 beats, halve / double | ✅ | |
| Loop roll (held) | ✅ | |
| Quantize (cue / loop / jump keep the beat phase) | ✅ | |
| Loop move / adjust IN or OUT | 🟡 | move by beats; adjusting IN / OUT planned |
| Saved loops per track | 📋 | |
| Loop record to sampler | 📋 | |

## Pads

| Page | Status |
| --- | --- |
| Hot cues (8, stored per track) | ✅ |
| Loop (auto-loop sizes) | ✅ |
| Loop roll | ✅ |
| Beat jump | ✅ |
| Sampler | ✅ |
| Keycue (hot cue at different keys) | ✅ |
| Slicer, CueLoop, saved loops, remix points, scratch patterns | 📋 |
| Stems / Stems+FX pages | 📋 needs stem separation |
| DMX lighting (OS2L) | 📋 |
| Custom / scripted pads, pad editor | 📋 |

## Effects

| Feature | Status | Notes |
| --- | --- | --- |
| 3 effect slots per deck, 2 parameters each | ✅ | |
| Master effects | ✅ | one slot in the UI |
| Echo (beat-synced), reverb, flanger, phaser, cut/gate, distortion, bit crusher, noise | ✅ | |
| Colour FX on the filter knob (filter, echo, reverb, flanger, distortion, noise, cut) | ✅ | |
| Mix FX on the crossfader | 📋 | |
| VST plugins | 📋 | |
| Stem FX | 📋 | |

## Mixer

| Feature | Status | Notes |
| --- | --- | --- |
| Channel faders, gain, 3-band EQ, filter, VU meters | ✅ | |
| Auto gain (normalisation per track) | ✅ | |
| PFL / headphone cue, headphone volume and cue/master mix | ✅ | 4-channel cards, or mono split on a Y cable |
| Crossfader curves (smooth, full, cut/scratch) and reverse (hamster) | ✅ | |
| Master volume, master VU, always-on limiter | ✅ | |
| Microphone input | 📋 | |
| Stem EQ modes | 📋 needs stem separation |
| External mixer mode (one output per deck) | 📋 | |

## Sampler

| Feature | Status | Notes |
| --- | --- | --- |
| Pads, volume, built-in kit | ✅ | |
| Trigger modes: on/off, hold, stutter, unmute | ✅ | |
| Load your own samples onto pads (drag & drop) | ✅ | |
| Banks, groups, per-song banks, recording samples | 📋 | |
| Video samples | ⛔ (no video engine yet) | |

## Browser & database

| Feature | Status | Notes |
| --- | --- | --- |
| Folder tree, file list, search (all words must match) | ✅ | |
| Tag reading (title, artist, album, genre, year, BPM, key, length) | ✅ | |
| Columns: title, artist, BPM, key, length, genre, year, plays, key compatibility | ✅ | |
| Sort by column | ✅ | |
| Analysis database (BPM, key, gain), batch analysis of a folder | ✅ | |
| Filter syntax (`bpm>120 bpm<128 key=8A genre=house`) | ✅ | |
| Sidelist | ✅ | |
| History (tracks played > 45 s, grouped by day) | ✅ | |
| Playlists ("lists"), M3U import / export | ✅ | |
| Tag editor, file operations | 📋 | |
| Smart (filter) folders saved in the tree | 📋 | |
| iTunes / Serato / Traktor / Rekordbox playlists import | 📋 | |
| Cover flow, file info preview player | 📋 | |
| Online catalogues, GeniusDJ, charts, cloud drive | ⛔ | |

## Automix

| Feature | Status | Notes |
| --- | --- | --- |
| Automix queue, start / stop, skip ("mix now") | ✅ | |
| Mix types: smart (beat-matched), fade without silence, fade full track, back-to-back | ✅ | |
| Fade length, repeat, shuffle, remove played | ✅ | |
| Beat-match during the mix when tempos are close | ✅ | |
| Automix editor (per-pair transitions) | 📋 | |

## Recording & broadcast

| Feature | Status | Notes |
| --- | --- | --- |
| Record the master to WAV | ✅ | |
| MP3 / OGG / FLAC recording | 📋 | |
| Icecast / Shoutcast streaming | 📋 | |
| Podcast hosting, social video streaming | ⛔ | |

## Settings, controllers, misc

| Feature | Status | Notes |
| --- | --- | --- |
| Audio device, output mode (master / master + headphones / mono split), buffer size | ✅ | |
| Persistent settings | ✅ | |
| Default keyboard map (deck, pads, browser, mixer keys) | ✅ | |
| MIDI controllers with learnable mappings | 📋 | |
| HID controllers, timecode vinyl (DVS) | 📋 | |
| Sandbox mode, event scheduler | 📋 | |
| Karaoke, lyrics, video mixing | 📋 | |
| Stem separation | 📋 | needs an ML model |
| Remote apps | 📋 | |
| Layout variants (starter / pro) | 📋 | |
