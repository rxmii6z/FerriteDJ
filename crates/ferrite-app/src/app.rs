//! Application state and main window layout:
//!
//! ```text
//! ┌──────────────────────── top bar ────────────────────────┐
//! ├──────── deck A info ──────┬ phase ┬──── deck B info ────┤
//! │                 rhythm (scrolling waveforms)            │
//! ├──────────── deck A ───────┬ mixer ┬────── deck B ───────┤
//! ├── folders ──┬──────── file list ────────┬─ side view ───┤
//! └─────────────┴───────────────────────────┴───────────────┘
//! ```
//!
//! The side view switches between the sampler, automix queue, sidelist,
//! history and playlists.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use eframe::egui::{self, RichText, UiBuilder, pos2, vec2};
use ferrite_core::{
    AudioConfig, BeatGrid, Command, DECK_COUNT, EffectKind, Engine, EngineStatus, FX_SLOTS,
    FxTarget, HOT_CUES, KIT_NAMES, MusicalKey, Recorder, Track, flags, load_track,
};
use ferrite_library::{Database, History, HistoryEntry, Lists, TagInfo};

use crate::automix::{self, Automix};
use crate::browser::Browser;
use crate::settings::{KeyNotation, Settings};
use crate::worker::{Job, JobResult, Worker};
use crate::{theme, widgets};

/// A decoded track with its tags and cover art.
type LoadedDeck = (Track, TagInfo, Option<egui::ColorImage>);

/// What a background decode produced.
enum Loaded {
    Deck {
        deck: usize,
        path: PathBuf,
        result: Result<Box<LoadedDeck>, ferrite_core::LoadError>,
    },
    Sample {
        slot: usize,
        path: PathBuf,
        result: Result<Track, ferrite_core::LoadError>,
    },
}

/// Payload used when dragging a file from the browser onto a deck or pad.
#[derive(Debug, Clone)]
pub struct DraggedTrack(pub PathBuf);

/// What the eight performance pads of a deck do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PadPage {
    HotCues,
    Loop,
    Roll,
    Jump,
    Sampler,
    KeyCue,
}

impl PadPage {
    pub const ALL: [PadPage; 6] = [
        PadPage::HotCues,
        PadPage::Loop,
        PadPage::Roll,
        PadPage::Jump,
        PadPage::Sampler,
        PadPage::KeyCue,
    ];

    pub fn label(self) -> &'static str {
        match self {
            PadPage::HotCues => "CUES",
            PadPage::Loop => "LOOP",
            PadPage::Roll => "ROLL",
            PadPage::Jump => "JUMP",
            PadPage::Sampler => "SAMPLER",
            PadPage::KeyCue => "KEYCUE",
        }
    }

    pub fn next(self) -> Self {
        let i = Self::ALL.iter().position(|p| *p == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }
}

/// Loop sizes offered on the loop pads, in beats.
pub const LOOP_PAD_SIZES: [f64; 8] = [0.25, 0.5, 1.0, 2.0, 4.0, 8.0, 16.0, 32.0];
/// Loop roll sizes, in beats.
pub const ROLL_SIZES: [f64; 8] = [1.0 / 32.0, 1.0 / 16.0, 0.125, 0.25, 0.5, 1.0, 2.0, 4.0];
/// Beat jump sizes, in beats.
pub const JUMP_SIZES: [f64; 8] = [-16.0, -8.0, -4.0, -1.0, 1.0, 4.0, 8.0, 16.0];
/// Key shift of each keycue pad, in semitones.
pub const KEYCUE_SHIFTS: [i32; 8] = [-3, -2, -1, 0, 1, 2, 3, 4];

/// Pitch ranges cycled by the range button.
pub const PITCH_RANGES: [f32; 4] = [0.08, 0.16, 0.25, 0.5];

/// UI-side state of an effect slot.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct FxSlotUi {
    pub kind: Option<EffectKind>,
    pub on: bool,
    pub params: [f32; 2],
}

/// UI-side view of a deck. The authoritative playback state lives on the
/// audio thread; this mirrors the controls the UI owns.
pub struct DeckUi {
    pub track: Option<Arc<Track>>,
    pub loading: Option<PathBuf>,
    /// Beat grid in use (detected, from the library, or edited).
    pub grid: Option<BeatGrid>,
    pub volume: f32,
    /// Pitch fader position, `-1.0..=1.0` of `pitch_range`.
    pub pitch_fader: f32,
    pub pitch_range: f32,
    pub trim_db: f32,
    pub eq: [f32; 3],
    pub filter: f32,
    pub pfl: bool,
    pub loop_beats: f64,
    pub pad_page: PadPage,
    pub keylock: bool,
    pub key_shift: i32,
    pub slip: bool,
    pub quantize: bool,
    pub vinyl: bool,
    pub fx: [FxSlotUi; FX_SLOTS],
    /// Cover art of the loaded track, uploaded to the GPU on first draw.
    pub cover: Option<egui::TextureHandle>,
    pub pending_cover: Option<egui::ColorImage>,
    /// Times of the last tap-tempo taps, in seconds.
    pub taps: Vec<f64>,
    /// Pitch bend asked for this frame (jog nudge, bend buttons, keys).
    pub bend_request: f32,
    sent_bend: f32,
    pub scratching: bool,
    /// The rhythm view waveform is being dragged by hand.
    pub wave_scratch: bool,
    pub cue_held: bool,
    /// Pad currently held (loop roll, sampler, CDJ cue…).
    pub held_pad: Option<usize>,
    /// Seconds this load has been audible on the master.
    on_air_secs: f64,
    counted_in_history: bool,
    /// Hot cues as last saved to the library.
    saved_cues: [Option<f64>; HOT_CUES],
    cues_synced: bool,
}

impl DeckUi {
    fn new(settings: &Settings) -> Self {
        Self {
            track: None,
            loading: None,
            grid: None,
            volume: 1.0,
            pitch_fader: 0.0,
            pitch_range: settings.pitch_range,
            trim_db: 0.0,
            eq: [0.0; 3],
            filter: 0.0,
            pfl: false,
            loop_beats: 4.0,
            pad_page: PadPage::HotCues,
            keylock: settings.keylock_default,
            key_shift: 0,
            slip: settings.slip_default,
            quantize: settings.quantize,
            vinyl: settings.vinyl_mode,
            fx: Default::default(),
            cover: None,
            pending_cover: None,
            taps: Vec::new(),
            bend_request: 0.0,
            sent_bend: 0.0,
            scratching: false,
            wave_scratch: false,
            cue_held: false,
            held_pad: None,
            on_air_secs: 0.0,
            counted_in_history: false,
            saved_cues: [None; HOT_CUES],
            cues_synced: true,
        }
    }

    pub fn path(&self) -> Option<&Path> {
        self.track.as_ref().and_then(|t| t.path.as_deref())
    }
}

/// Copy of the engine's published deck state, read once per frame.
#[derive(Debug, Clone, Copy, Default)]
pub struct DeckSnapshot {
    pub playing: bool,
    pub position: f64,
    pub cue: f64,
    pub hot_cues: [Option<f64>; HOT_CUES],
    pub active_loop: Option<(f64, f64)>,
    pub slip: Option<f64>,
    pub reverse: bool,
    pub rolling: bool,
    pub peak: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SideTab {
    Sampler,
    Automix,
    Sidelist,
    History,
    Lists,
}

pub struct FerriteApp {
    pub(crate) engine: Option<Engine>,
    pub(crate) engine_error: Option<String>,
    pub(crate) decks: [DeckUi; DECK_COUNT],
    pub(crate) snapshots: [DeckSnapshot; DECK_COUNT],
    pub(crate) crossfader: f32,
    pub(crate) master: f32,
    pub(crate) headphone_volume: f32,
    pub(crate) headphone_mix: f32,
    pub(crate) master_fx: FxSlotUi,
    pub(crate) sampler_volume: f32,
    /// Display name of each sampler pad.
    pub(crate) sampler_names: Vec<String>,
    pub(crate) browser: Browser,
    pub(crate) settings: Settings,
    pub(crate) settings_open: bool,
    /// Output devices, listed when the settings window opens.
    pub(crate) devices: Option<Vec<ferrite_core::DeviceInfo>>,
    pub(crate) sampler_ui: crate::sampler_view::SamplerUi,
    pub(crate) db: Database,
    pub(crate) history: History,
    pub(crate) lists: Lists,
    pub(crate) automix: Automix,
    pub(crate) worker: Worker,
    pub(crate) side_tab: SideTab,
    pub(crate) selected_list: Option<usize>,
    pub(crate) recorder: Option<Recorder>,
    pub(crate) record_started: Option<Instant>,
    finishing_recordings: Vec<Recorder>,
    /// Seconds of audio shown across the rhythm view (zoom).
    pub(crate) rhythm_secs: f64,
    /// Reference point for tap tempo.
    started: Instant,
    pub(crate) status_message: Option<String>,
    load_tx: Sender<Loaded>,
    load_rx: Receiver<Loaded>,
    last_save: Instant,
}

impl FerriteApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::apply(&cc.egui_ctx);
        let settings = Settings::load();
        let (load_tx, load_rx) = channel();

        let mut app = Self {
            engine: None,
            engine_error: None,
            decks: [DeckUi::new(&settings), DeckUi::new(&settings)],
            snapshots: Default::default(),
            crossfader: 0.0,
            master: 0.8,
            headphone_volume: 0.8,
            headphone_mix: 0.0,
            master_fx: FxSlotUi::default(),
            sampler_volume: 0.8,
            sampler_names: KIT_NAMES.iter().map(|n| (*n).to_owned()).collect(),
            browser: Browser::new(&settings),
            settings,
            settings_open: false,
            devices: None,
            sampler_ui: Default::default(),
            db: Database::open_default(),
            history: History::open_default(),
            lists: Lists::open_default(),
            automix: Automix::default(),
            worker: Worker::start(&cc.egui_ctx),
            side_tab: SideTab::Sampler,
            selected_list: None,
            recorder: None,
            record_started: None,
            finishing_recordings: Vec::new(),
            rhythm_secs: 7.0,
            started: Instant::now(),
            status_message: None,
            load_tx,
            load_rx,
            last_save: Instant::now(),
        };
        app.start_engine();
        app.browser.refresh_records(&app.db, &mut app.worker);

        let pads = app.settings.sampler_pads.clone();
        for (slot, path) in pads.into_iter().enumerate() {
            if let Some(path) = path {
                app.load_sample(slot, path, &cc.egui_ctx);
            }
        }

        // `ferrite-dj track_a.mp3 track_b.mp3` preloads the decks.
        for (deck, path) in std::env::args_os().skip(1).take(DECK_COUNT).enumerate() {
            app.load_file(deck, PathBuf::from(path), &cc.egui_ctx);
        }
        app
    }

    // ------------------------------------------------------------ engine

    /// (Re)starts the audio engine with the current settings and pushes the
    /// whole UI state to it.
    pub(crate) fn start_engine(&mut self) {
        if self.recorder.is_some() {
            self.toggle_recording();
        }
        // Remember where the decks were before tearing the old engine down.
        let positions: Vec<f64> = self.snapshots.iter().map(|s| s.position).collect();
        let cues = self.snapshots.map(|s| s.hot_cues);
        self.engine = None;
        let config = AudioConfig {
            device: self.settings.audio_device.clone(),
            output_mode: self.settings.output.to_core(),
            buffer_frames: self.settings.buffer_frames,
        };
        match Engine::start(&config) {
            Ok(engine) => {
                if engine.output_mode() != config.output_mode {
                    self.status_message = Some(format!(
                        "{} has only {} outputs: headphones on outputs 3/4 are not available",
                        engine.device_name(),
                        engine.channels()
                    ));
                }
                self.engine = Some(engine);
                self.engine_error = None;
            }
            Err(err) => {
                log::error!("could not start audio engine: {err}");
                self.engine_error = Some(err.to_string());
            }
        }
        self.push_state();
        for deck in 0..DECK_COUNT {
            if self.decks[deck].track.is_some() {
                self.send(Command::Seek {
                    deck,
                    seconds: positions[deck],
                });
                for (slot, cue) in cues[deck].iter().enumerate() {
                    self.send(Command::SetHotCue {
                        deck,
                        slot,
                        seconds: *cue,
                    });
                }
            }
        }
    }

    /// Sends every control the UI owns to the engine.
    fn push_state(&mut self) {
        let s = &self.settings;
        let mut commands = vec![
            Command::SetCrossfader(self.crossfader),
            Command::SetCrossfaderCurve(s.crossfader_curve.to_core()),
            Command::SetHamster(s.hamster),
            Command::SetMaster(self.master),
            Command::SetHeadphoneVolume(self.headphone_volume),
            Command::SetHeadphoneMix(self.headphone_mix),
            Command::SetSamplerVolume(self.sampler_volume),
        ];
        for (deck, d) in self.decks.iter().enumerate() {
            if let Some(track) = &d.track {
                commands.push(Command::Load {
                    deck,
                    track: track.clone(),
                });
                commands.push(Command::SetAutoGain {
                    deck,
                    db: if s.auto_gain { track.gain_db } else { 0.0 },
                });
            }
            commands.extend([
                Command::SetVolume {
                    deck,
                    volume: d.volume,
                },
                Command::SetPitch {
                    deck,
                    pitch: d.pitch_fader * d.pitch_range,
                },
                Command::SetTrim {
                    deck,
                    db: d.trim_db,
                },
                Command::SetFilter {
                    deck,
                    value: d.filter,
                },
                Command::SetPfl { deck, on: d.pfl },
                Command::SetKeylock {
                    deck,
                    on: d.keylock,
                },
                Command::SetKeyShift {
                    deck,
                    semitones: d.key_shift as f32,
                },
                Command::SetSlip { deck, on: d.slip },
                Command::SetQuantize {
                    deck,
                    on: d.quantize,
                },
                Command::SetBrakeTime {
                    deck,
                    seconds: s.brake_secs,
                },
            ]);
            for (band, value) in d.eq.iter().enumerate() {
                commands.push(Command::SetEq {
                    deck,
                    band,
                    value: *value,
                });
            }
        }
        for command in commands {
            self.send(command);
        }
        for deck in 0..DECK_COUNT {
            for slot in 0..FX_SLOTS {
                let fx = self.decks[deck].fx[slot];
                self.push_fx(FxTarget::Deck(deck), slot, fx);
            }
        }
        self.push_fx(FxTarget::Master, 0, self.master_fx);
        self.apply_color_fx();
    }

    pub(crate) fn send(&self, command: Command) {
        if let Some(engine) = &self.engine {
            engine.send(command);
        }
    }

    pub(crate) fn status(&self) -> Option<&EngineStatus> {
        self.engine.as_ref().map(Engine::status)
    }

    pub(crate) fn sample_rate(&self) -> u32 {
        self.engine.as_ref().map_or(44_100, Engine::sample_rate)
    }

    pub(crate) fn sampler_playing(&self, slot: usize) -> bool {
        self.status().is_some_and(|s| s.sampler_playing(slot))
    }

    // ------------------------------------------------------------ effects

    fn push_fx(&self, target: FxTarget, slot: usize, fx: FxSlotUi) {
        let effect = fx.kind.map(|k| k.create(self.sample_rate()));
        self.send(Command::SetEffect {
            target,
            slot,
            effect,
        });
        for (index, value) in fx.params.iter().enumerate() {
            self.send(Command::SetEffectParam {
                target,
                slot,
                index,
                value: *value,
            });
        }
        self.send(Command::SetEffectEnabled {
            target,
            slot,
            on: fx.on,
        });
    }

    /// Changes the effect in a slot (resets its parameters).
    pub(crate) fn set_fx_kind(&mut self, target: FxTarget, slot: usize, kind: Option<EffectKind>) {
        let ui = match target {
            FxTarget::Deck(deck) => &mut self.decks[deck].fx[slot],
            FxTarget::Master => &mut self.master_fx,
        };
        ui.kind = kind;
        ui.params = kind.map_or([0.5; 2], EffectKind::defaults);
        let fx = *ui;
        self.push_fx(target, slot, fx);
    }

    pub(crate) fn apply_color_fx(&self) {
        let kind = self.settings.color_effect();
        for deck in 0..DECK_COUNT {
            self.send(Command::SetColorFx {
                deck,
                effect: kind.map(|k| k.create(self.sample_rate())),
            });
        }
    }

    // ------------------------------------------------------------ tempo & key

    /// Current pitch of `deck` as a speed offset (0.08 = +8 %).
    pub(crate) fn pitch(&self, deck: usize) -> f32 {
        let d = &self.decks[deck];
        d.pitch_fader * d.pitch_range
    }

    /// Tempo of `deck` at its current pitch.
    pub(crate) fn effective_bpm(&self, deck: usize) -> Option<f64> {
        let bpm = self.decks[deck].grid?.bpm;
        Some(bpm * (1.0 + f64::from(self.pitch(deck))))
    }

    /// Key heard on `deck`: changes with the pitch unless key lock is on,
    /// plus the key shift.
    pub(crate) fn current_key(&self, deck: usize) -> Option<MusicalKey> {
        let d = &self.decks[deck];
        let key = d.track.as_ref()?.key?;
        let key = if d.keylock {
            key
        } else {
            key.at_speed(1.0 + f64::from(self.pitch(deck)))
        };
        Some(key.shifted(d.key_shift))
    }

    pub(crate) fn key_text(&self, key: MusicalKey) -> String {
        match self.settings.key_notation {
            KeyNotation::Camelot => key.camelot(),
            KeyNotation::Musical => key.name(),
        }
    }

    pub(crate) fn set_pitch(&mut self, deck: usize, pitch: f32) {
        let d = &mut self.decks[deck];
        // Widen the range if the requested pitch doesn't fit.
        if pitch.abs() > d.pitch_range {
            d.pitch_range = PITCH_RANGES
                .iter()
                .copied()
                .find(|r| *r >= pitch.abs())
                .unwrap_or(0.5);
        }
        d.pitch_fader = (pitch / d.pitch_range).clamp(-1.0, 1.0);
        let pitch = self.pitch(deck);
        self.send(Command::SetPitch { deck, pitch });
    }

    pub(crate) fn set_key_shift(&mut self, deck: usize, semitones: i32) {
        let semitones = semitones.clamp(-12, 12);
        self.decks[deck].key_shift = semitones;
        self.send(Command::SetKeyShift {
            deck,
            semitones: semitones as f32,
        });
    }

    /// Shifts `deck`'s key to match the other deck (same key if possible
    /// within ±6 semitones, else a compatible one).
    pub(crate) fn match_key(&mut self, deck: usize) {
        let Some(target) = self.current_key(1 - deck) else {
            return;
        };
        let current = self.decks[deck].key_shift;
        self.decks[deck].key_shift = 0;
        let Some(base) = self.current_key(deck) else {
            self.decks[deck].key_shift = current;
            return;
        };
        let mut best: Option<(i32, u8)> = None;
        for shift in -6..=6 {
            let rank = match base.shifted(shift).matches(target) {
                ferrite_core::KeyMatch::Same => 0,
                ferrite_core::KeyMatch::Compatible => 1,
                ferrite_core::KeyMatch::Clash => continue,
            };
            let better = best.is_none_or(|(s, r)| rank < r || (rank == r && shift.abs() < s.abs()));
            if better {
                best = Some((shift, rank));
            }
        }
        self.set_key_shift(deck, best.map_or(current, |(s, _)| s));
    }

    /// Matches the tempo of `deck` to the other deck, and aligns its beats
    /// if the other deck is playing.
    pub(crate) fn sync(&mut self, deck: usize) {
        let other = 1 - deck;
        let (Some(target), Some(grid)) = (self.effective_bpm(other), self.decks[deck].grid) else {
            self.status_message = Some("Sync needs a detected BPM on both decks".into());
            return;
        };
        let own = grid.bpm;
        // Allow syncing half/double tempo (e.g. 87 vs 174 BPM).
        let target = [target * 0.5, target, target * 2.0]
            .into_iter()
            .min_by(|a, b| (a - own).abs().total_cmp(&(b - own).abs()))
            .unwrap_or(target);
        self.set_pitch(deck, (target / own - 1.0) as f32);

        // Phase: put our beat at the same fraction of a beat as the other deck.
        let Some(other_grid) = self.decks[other].grid else {
            return;
        };
        if !self.snapshots[other].playing {
            return;
        }
        let phase =
            |pos: f64, g: BeatGrid| ((pos - g.first_beat_secs) / g.beat_secs()).rem_euclid(1.0);
        let ours = phase(self.snapshots[deck].position, grid);
        let theirs = phase(self.snapshots[other].position, other_grid);
        let mut diff = theirs - ours;
        if diff > 0.5 {
            diff -= 1.0;
        } else if diff < -0.5 {
            diff += 1.0;
        }
        self.send(Command::SeekRelative {
            deck,
            seconds: diff * grid.beat_secs(),
        });
    }

    /// Replaces the beat grid of `deck` and remembers it in the library.
    pub(crate) fn set_grid(&mut self, deck: usize, grid: BeatGrid) {
        self.decks[deck].grid = Some(grid);
        self.send(Command::SetGrid {
            deck,
            grid: Some(grid),
        });
        if let Some(path) = self.decks[deck].path().map(Path::to_owned) {
            let record = self.db.entry(&path);
            record.bpm = Some(grid.bpm);
            record.first_beat_secs = Some(grid.first_beat_secs);
            record.analyzed = true;
        }
    }

    // ------------------------------------------------------------ loading

    /// Decodes `path` on a background thread, then loads it on `deck`.
    /// Tap tempo: after four taps in a row the beat grid follows the taps,
    /// with a beat on the last tap.
    pub(crate) fn tap_tempo(&mut self, deck: usize) {
        let now = self.started.elapsed().as_secs_f64();
        let position = self.snapshots[deck].position;
        let speed = 1.0 + f64::from(self.pitch(deck));
        let taps = &mut self.decks[deck].taps;
        if taps.last().is_some_and(|last| now - last > 2.0) {
            taps.clear();
        }
        taps.push(now);
        if taps.len() > 8 {
            taps.remove(0);
        }
        if taps.len() < 4 {
            return;
        }
        let interval = (taps[taps.len() - 1] - taps[0]) / (taps.len() - 1) as f64;
        // Taps happen in real time; the grid is in track time.
        let bpm = 60.0 / interval / speed;
        if (40.0..=300.0).contains(&bpm) {
            let bpm = (bpm * 100.0).round() / 100.0;
            self.set_grid(
                deck,
                BeatGrid {
                    bpm,
                    first_beat_secs: position.rem_euclid(60.0 / bpm),
                },
            );
        }
    }

    /// Index of the beat under the play head (0 = first beat of the grid)
    /// and how far into it the play head is (`0.0..1.0`).
    pub(crate) fn beat_position(&self, deck: usize) -> Option<(i64, f64)> {
        let grid = self.decks[deck].grid?;
        let beats = (self.snapshots[deck].position - grid.first_beat_secs) / grid.beat_secs();
        Some((beats.floor() as i64, beats.rem_euclid(1.0)))
    }

    pub(crate) fn load_file(&mut self, deck: usize, path: PathBuf, ctx: &egui::Context) {
        if self.snapshots[deck].playing {
            self.status_message = Some(format!(
                "Deck {} is playing — pause it before loading a new track",
                theme::DECK_NAMES[deck]
            ));
            return;
        }
        self.decks[deck].loading = Some(path.clone());
        let tx = self.load_tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = load_track(&path)
                .map(|t| Box::new((t, ferrite_library::read_tags(&path), cover_image(&path))));
            let _ = tx.send(Loaded::Deck { deck, path, result });
            ctx.request_repaint();
        });
    }

    /// Loads on the first deck that isn't playing.
    pub(crate) fn load_on_free_deck(&mut self, path: PathBuf, ctx: &egui::Context) {
        let deck = (0..DECK_COUNT)
            .find(|&d| !self.snapshots[d].playing && self.decks[d].track.is_none())
            .or_else(|| (0..DECK_COUNT).find(|&d| !self.snapshots[d].playing))
            .unwrap_or(0);
        self.load_file(deck, path, ctx);
    }

    pub(crate) fn load_sample(&mut self, slot: usize, path: PathBuf, ctx: &egui::Context) {
        let tx = self.load_tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = load_track(&path);
            let _ = tx.send(Loaded::Sample { slot, path, result });
            ctx.request_repaint();
        });
    }

    pub(crate) fn open_file_dialog(&mut self, deck: usize, ctx: &egui::Context) {
        let picked = rfd::FileDialog::new()
            .set_title(format!("Load track on deck {}", theme::DECK_NAMES[deck]))
            .add_filter("Audio", ferrite_core::SUPPORTED_EXTENSIONS)
            .pick_file();
        if let Some(path) = picked {
            self.load_file(deck, path, ctx);
        }
    }

    pub(crate) fn eject(&mut self, deck: usize) {
        if self.snapshots[deck].playing {
            return;
        }
        let d = &mut self.decks[deck];
        d.track = None;
        d.grid = None;
        d.cover = None;
        d.pending_cover = None;
        self.send(Command::Unload { deck });
    }

    fn poll_loads(&mut self) {
        while let Ok(loaded) = self.load_rx.try_recv() {
            match loaded {
                Loaded::Deck { deck, path, result } => self.finish_deck_load(deck, path, result),
                Loaded::Sample { slot, path, result } => match result {
                    Ok(mut track) => {
                        track.path = Some(path.clone());
                        if let Some(name) = self.sampler_names.get_mut(slot) {
                            *name = path
                                .file_stem()
                                .map(|s| s.to_string_lossy().into_owned())
                                .unwrap_or_default();
                        }
                        self.send(Command::SetSamplerSlot {
                            slot,
                            sample: Arc::new(track),
                        });
                    }
                    Err(err) => {
                        self.status_message =
                            Some(format!("Sampler: cannot load {}: {err}", file_name(&path)));
                    }
                },
            }
        }
    }

    fn finish_deck_load(
        &mut self,
        deck: usize,
        path: PathBuf,
        result: Result<Box<LoadedDeck>, ferrite_core::LoadError>,
    ) {
        // Ignore stale results if another file was requested meanwhile.
        if self.decks[deck].loading.as_deref() != Some(path.as_path()) {
            return;
        }
        self.decks[deck].loading = None;
        let (mut track, tags, cover) = match result {
            Ok(ok) => *ok,
            Err(err) => {
                self.status_message = Some(format!(
                    "Deck {}: cannot load {}: {err}",
                    theme::DECK_NAMES[deck],
                    file_name(&path)
                ));
                return;
            }
        };

        // Merge with what the library knows.
        let record = self.db.entry(&path);
        if !record.tags_read || record.is_stale() {
            record.apply_tags(&tags);
        }
        if record.analyzed {
            if let (Some(bpm), Some(first)) = (record.bpm, record.first_beat_secs) {
                track.set_beat_grid(Some(BeatGrid {
                    bpm,
                    first_beat_secs: first,
                }));
            }
            if let Some(key) = record.key() {
                track.key = Some(key);
            }
        } else {
            let grid = track.beat_grid();
            record.bpm = grid.map(|g| g.bpm);
            record.first_beat_secs = grid.map(|g| g.first_beat_secs);
            record.key = track.key.map(|k| k.name());
            record.gain_db = Some(track.gain_db);
            record.analyzed = true;
        }
        record.duration_secs = Some(track.duration_secs());
        if !record.title.is_empty() {
            track.title = record.title.clone();
        }
        track.artist = (!record.artist.is_empty()).then(|| record.artist.clone());
        let cues: [Option<f64>; HOT_CUES] = std::array::from_fn(|i| record.hot_cue(i));
        self.browser.update_record(record);

        let track = Arc::new(track);
        let gain = if self.settings.auto_gain {
            track.gain_db
        } else {
            0.0
        };
        let d = &mut self.decks[deck];
        d.grid = track.beat_grid();
        d.track = Some(track.clone());
        d.key_shift = 0;
        d.cover = None;
        d.pending_cover = cover;
        d.taps.clear();
        d.on_air_secs = 0.0;
        d.counted_in_history = false;
        d.saved_cues = cues;
        d.cues_synced = false;
        self.status_message = None;
        self.send(Command::Load { deck, track });
        self.send(Command::SetAutoGain { deck, db: gain });
        for (slot, seconds) in cues.into_iter().enumerate() {
            if seconds.is_some() {
                self.send(Command::SetHotCue {
                    deck,
                    slot,
                    seconds,
                });
            }
        }
    }

    fn poll_worker(&mut self) {
        for result in self.worker.poll() {
            match result {
                JobResult::Tags(path, tags) => {
                    let record = self.db.entry(&path);
                    record.apply_tags(&tags);
                    self.browser.update_record(record);
                }
                JobResult::Analysis(path, Ok(a)) => {
                    self.db
                        .set_analysis(&path, a.bpm, a.first_beat_secs, a.key, a.gain_db);
                    let record = self.db.entry(&path);
                    record.duration_secs = Some(a.duration_secs);
                    self.browser.update_record(record);
                }
                JobResult::Analysis(path, Err(err)) => {
                    log::warn!("analysis of {} failed: {err}", path.display());
                }
            }
        }
    }

    /// Queues `paths` for analysis (skipping already analysed tracks unless
    /// `force`).
    pub(crate) fn analyze(&mut self, paths: Vec<PathBuf>, force: bool) {
        let mut queued = 0;
        for path in paths {
            if force || !self.db.get(&path).is_some_and(|r| r.analyzed) {
                self.worker.submit(Job::Analyze(path));
                queued += 1;
            }
        }
        self.status_message = Some(if queued == 0 {
            "Everything is already analysed".into()
        } else {
            format!("Analysing {queued} tracks…")
        });
    }

    /// Files dropped from the OS: left half of the window → A, right → B.
    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let (dropped, pointer) =
            ctx.input(|i| (i.raw.dropped_files.clone(), i.pointer.latest_pos()));
        let half = ctx.content_rect().center().x;
        let mut target = pointer.map_or(0, |p| usize::from(p.x > half));
        for file in dropped {
            let path = file.path();
            if !path.as_os_str().is_empty() {
                self.load_file(target, path.to_path_buf(), ctx);
                target = (target + 1) % DECK_COUNT;
            }
        }
    }

    fn update_snapshots(&mut self) {
        let Some(engine) = &self.engine else { return };
        for (snap, status) in self.snapshots.iter_mut().zip(&engine.status().decks) {
            *snap = DeckSnapshot {
                playing: status.is_playing(),
                position: status.position_secs.load(),
                cue: status.cue_secs.load(),
                hot_cues: std::array::from_fn(|i| status.hot_cue(i)),
                active_loop: status.active_loop(),
                slip: status.slip_secs(),
                reverse: status.has(flags::REVERSE),
                rolling: status.has(flags::ROLLING),
                peak: status.peak.load(),
            };
        }
    }

    // ------------------------------------------------------------ library upkeep

    /// Crossfader gain of each deck, as the mixer applies it.
    pub(crate) fn crossfader_gains(&self) -> (f32, f32) {
        let mut x = (self.crossfader + 1.0) * 0.5;
        if self.settings.hamster {
            x = 1.0 - x;
        }
        self.settings.crossfader_curve.to_core().gains(x)
    }

    /// Counts tracks that stay audible long enough into the history.
    fn track_history(&mut self, dt: f64) {
        let (a, b) = self.crossfader_gains();
        for (deck, xf) in [a, b].into_iter().enumerate() {
            let audible =
                self.snapshots[deck].playing && self.decks[deck].volume > 0.05 && xf > 0.1;
            let d = &mut self.decks[deck];
            if !audible || d.counted_in_history {
                continue;
            }
            d.on_air_secs += dt;
            if d.on_air_secs < self.settings.history_secs {
                continue;
            }
            d.counted_in_history = true;
            let Some(track) = d.track.clone() else {
                continue;
            };
            let Some(path) = track.path.clone() else {
                continue;
            };
            self.history.add(HistoryEntry {
                path: path.clone(),
                title: track.title.clone(),
                artist: track.artist.clone().unwrap_or_default(),
                played_at: ferrite_library::time::now(),
            });
            if let Err(err) = self.history.save() {
                log::warn!("could not save the history: {err}");
            }
            self.db.mark_played(&path);
            if let Some(record) = self.db.get(&path) {
                self.browser.update_record(record);
            }
        }
    }

    /// Writes hot cue changes to the library.
    fn save_hot_cues(&mut self) {
        for deck in 0..DECK_COUNT {
            let cues = self.snapshots[deck].hot_cues;
            let d = &mut self.decks[deck];
            if !d.cues_synced {
                // Wait until the engine shows the cues restored at load.
                d.cues_synced = cues == d.saved_cues;
                continue;
            }
            if cues == d.saved_cues {
                continue;
            }
            let Some(path) = d.path().map(Path::to_owned) else {
                continue;
            };
            for (slot, (new, old)) in cues.iter().zip(d.saved_cues).enumerate() {
                if *new != old {
                    self.db.set_hot_cue(&path, slot, *new);
                }
            }
            self.decks[deck].saved_cues = cues;
        }
    }

    fn save_library(&mut self) {
        if let Err(err) = self.db.save() {
            log::warn!("could not save the database: {err}");
        }
        if let Err(err) = self.lists.save() {
            log::warn!("could not save the lists: {err}");
        }
    }

    // ------------------------------------------------------------ automix

    pub(crate) fn automix_view(&self, deck: usize) -> automix::DeckView {
        let d = &self.decks[deck];
        let s = &self.snapshots[deck];
        automix::DeckView {
            path: d.path().map(Path::to_owned),
            loading: d.loading.is_some(),
            playing: s.playing,
            position: s.position,
            duration: d.track.as_ref().map_or(0.0, |t| t.duration_secs()),
            audible: d.track.as_ref().map_or((0.0, 0.0), |t| t.audible_secs()),
            bpm: d.grid.map(|g| g.bpm),
        }
    }

    pub(crate) fn toggle_automix(&mut self) {
        if self.automix.is_enabled() {
            self.automix.stop();
        } else {
            let views = [self.automix_view(0), self.automix_view(1)];
            let on_air = usize::from(self.crossfader > 0.0);
            self.automix.start(&views, on_air);
        }
    }

    fn run_automix(&mut self, ctx: &egui::Context) {
        if !self.automix.is_enabled() {
            return;
        }
        let views = [self.automix_view(0), self.automix_view(1)];
        let settings = self.settings.automix.clone();
        for action in self.automix.tick(&views, &settings) {
            match action {
                automix::Action::Load { deck, path } => self.load_file(deck, path, ctx),
                automix::Action::Play { deck } => self.send(Command::Play { deck }),
                automix::Action::Pause { deck } => self.send(Command::Pause { deck }),
                automix::Action::Seek { deck, seconds } => {
                    self.send(Command::Seek { deck, seconds });
                }
                automix::Action::MatchTempo { deck } => self.sync(deck),
                automix::Action::Crossfader(x) => {
                    self.crossfader = x;
                    self.send(Command::SetCrossfader(x));
                }
            }
        }
    }

    // ------------------------------------------------------------ recording

    pub(crate) fn toggle_recording(&mut self) {
        if let Some(recorder) = self.recorder.take() {
            self.send(Command::StopRecording);
            self.record_started = None;
            self.finishing_recordings.push(recorder);
            return;
        }
        if self.engine.is_none() {
            return;
        }
        let dir = self.settings.record_dir();
        if let Err(err) = std::fs::create_dir_all(&dir) {
            self.status_message = Some(format!("Cannot create {}: {err}", dir.display()));
            return;
        }
        let now = ferrite_library::time::now();
        let stamp = format!(
            "{} {}",
            ferrite_library::time::date_string(now),
            ferrite_library::time::time_string(now).replace(':', "-")
        );
        let mut path = dir.join(format!("FerriteDJ {stamp}.wav"));
        let mut n = 2;
        while path.exists() {
            path = dir.join(format!("FerriteDJ {stamp} ({n}).wav"));
            n += 1;
        }
        match Recorder::start(&path, self.sample_rate()) {
            Ok((recorder, sink)) => {
                self.send(Command::StartRecording(sink));
                self.recorder = Some(recorder);
                self.record_started = Some(Instant::now());
                self.status_message = Some(format!("Recording to {}", path.display()));
            }
            Err(err) => self.status_message = Some(format!("Cannot record: {err}")),
        }
    }

    fn poll_recordings(&mut self) {
        let (done, running): (Vec<Recorder>, Vec<Recorder>) = self
            .finishing_recordings
            .drain(..)
            .partition(Recorder::is_finished);
        self.finishing_recordings = running;
        for recorder in done {
            let path = recorder.path().to_owned();
            let rate = recorder.sample_rate();
            self.status_message = Some(match recorder.finish() {
                Ok(frames) => format!(
                    "Saved {} ({})",
                    path.display(),
                    format_time(frames as f64 / f64::from(rate))
                ),
                Err(err) => format!("Recording failed: {err}"),
            });
        }
    }

    /// Sends the pitch bend gathered this frame, if it changed.
    fn flush_bends(&mut self) {
        for deck in 0..DECK_COUNT {
            let bend = self.decks[deck].bend_request;
            if bend != self.decks[deck].sent_bend {
                self.decks[deck].sent_bend = bend;
                self.send(Command::SetBend { deck, bend });
            }
        }
    }

    // ------------------------------------------------------------ layout

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_centered(|ui| {
            ui.label(
                RichText::new("FERRITE")
                    .color(theme::ACCENT)
                    .strong()
                    .size(18.0),
            );
            ui.label(RichText::new("DJ").color(theme::TEXT).strong().size(18.0));
            ui.label(
                RichText::new(env!("CARGO_PKG_VERSION"))
                    .color(theme::TEXT_DIM)
                    .size(11.0),
            );
            ui.separator();
            match (&self.engine, &self.engine_error) {
                (Some(engine), _) => {
                    ui.label(
                        RichText::new(format!(
                            "{} · {} Hz · {}",
                            engine.device_name(),
                            engine.sample_rate(),
                            engine.output_mode().name()
                        ))
                        .color(theme::TEXT_DIM),
                    );
                }
                (None, Some(err)) => {
                    ui.colored_label(egui::Color32::LIGHT_RED, format!("No audio: {err}"));
                }
                (None, None) => {}
            }
            if self.worker.pending() > 0 {
                ui.separator();
                ui.spinner();
                ui.label(
                    RichText::new(format!("{} jobs", self.worker.pending())).color(theme::TEXT_DIM),
                );
            }
            if let Some(message) = &self.status_message {
                ui.separator();
                ui.colored_label(egui::Color32::from_rgb(255, 170, 90), message);
                if ui.small_button("x").clicked() {
                    self.status_message = None;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::flat_button(ui, vec2(70.0, 22.0), "SETTINGS", None, 10.0)
                    .on_hover_text("Shift+Esc")
                    .clicked()
                {
                    self.settings_open = !self.settings_open;
                }
                ui.add_space(8.0);
                self.record_button(ui);
                ui.add_space(8.0);
                let peak = self.status().map_or(0.0, EngineStatus::master_peak);
                widgets::hmeter(ui, vec2(140.0, 10.0), peak);
                widgets::caption(ui, "MASTER");
                let limiting = self.status().map_or(0.0, EngineStatus::limiter_db);
                if limiting > 0.5 {
                    ui.label(
                        RichText::new(format!("LIMIT -{limiting:.1} dB"))
                            .size(10.0)
                            .color(egui::Color32::from_rgb(255, 90, 90)),
                    );
                }
            });
        });
    }
}

impl Drop for FerriteApp {
    fn drop(&mut self) {
        self.save_library();
        self.settings.save();
        if let Err(err) = self.history.save() {
            log::warn!("could not save the history: {err}");
        }
    }
}

impl eframe::App for FerriteApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let dt = f64::from(ctx.input(|i| i.stable_dt)).min(0.25);
        self.poll_loads();
        self.poll_worker();
        self.poll_recordings();
        self.handle_dropped_files(&ctx);
        self.update_snapshots();
        if let Some(engine) = &self.engine {
            engine.collect_garbage();
        }
        self.track_history(dt);
        self.save_hot_cues();
        self.run_automix(&ctx);
        for d in &mut self.decks {
            d.bend_request = 0.0;
        }
        self.keyboard_shortcuts(&ctx);
        if self.last_save.elapsed() > Duration::from_secs(10) {
            self.save_library();
            self.last_save = Instant::now();
        }

        let panel_frame = |fill| egui::Frame::new().fill(fill).inner_margin(6.0);

        egui::Panel::top("top_bar")
            .exact_size(34.0)
            .frame(panel_frame(theme::BG))
            .show(ui, |ui| self.top_bar(ui));

        egui::Panel::top("deck_info")
            .exact_size(96.0)
            .frame(
                egui::Frame::new()
                    .fill(theme::BG)
                    .inner_margin(egui::Margin::symmetric(4, 2)),
            )
            .show(ui, |ui| {
                let rects = columns(ui.available_rect_before_wrap());
                ui.allocate_rect(ui.available_rect_before_wrap(), egui::Sense::hover());
                self.deck_info(ui, 0, rects[0]);
                self.center_info(ui, rects[1]);
                self.deck_info(ui, 1, rects[2]);
            });

        egui::Panel::top("rhythm")
            .exact_size(110.0)
            .frame(
                egui::Frame::new()
                    .fill(theme::BG)
                    .inner_margin(egui::Margin::symmetric(4, 2)),
            )
            .show(ui, |ui| self.rhythm_view(ui));

        egui::Panel::bottom("library")
            .resizable(true)
            .default_size(236.0)
            .size_range(160.0..=600.0)
            .frame(egui::Frame::new().fill(theme::BG))
            .show(ui, |ui| {
                egui::Panel::left("folders")
                    .resizable(true)
                    .default_size(220.0)
                    .frame(panel_frame(theme::PANEL))
                    .show(ui, |ui| self.folder_tree(ui));
                egui::Panel::right("side_view")
                    .resizable(true)
                    .default_size(360.0)
                    .size_range(280.0..=600.0)
                    .frame(panel_frame(theme::PANEL))
                    .show(ui, |ui| self.side_view(ui));
                egui::CentralPanel::default()
                    .frame(panel_frame(theme::PANEL))
                    .show(ui, |ui| self.file_list(ui));
            });

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(theme::BG)
                    .inner_margin(egui::Margin::symmetric(4, 4)),
            )
            .show(ui, |ui| {
                let full = ui.available_rect_before_wrap();
                ui.allocate_rect(full, egui::Sense::hover());
                let rects = columns(full);
                let section = |fill| {
                    egui::Frame::new()
                        .fill(fill)
                        .corner_radius(6.0)
                        .inner_margin(8.0)
                };
                for (index, rect) in rects.into_iter().enumerate() {
                    let fill = if index == 1 {
                        theme::PANEL_LIGHT
                    } else {
                        theme::PANEL
                    };
                    ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
                        section(fill).show(ui, |ui| {
                            let inner = ui.available_rect_before_wrap();
                            ui.allocate_rect(inner, egui::Sense::hover());
                            match index {
                                0 => self.deck_view(ui, 0, inner),
                                1 => self.mixer_view(ui, inner),
                                _ => self.deck_view(ui, 1, inner),
                            }
                        });
                    });
                }
            });

        self.settings_window(&ctx);
        self.flush_bends();

        let busy = self.snapshots.iter().any(|s| s.playing)
            || self.decks.iter().any(|d| d.loading.is_some())
            || self.worker.pending() > 0
            || self.recorder.is_some()
            || (0..self.sampler_names.len()).any(|s| self.sampler_playing(s));
        if busy {
            ctx.request_repaint_after(Duration::from_millis(16));
        } else {
            // Keep meters and automix ticking slowly when idle.
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }
}

/// Splits the width into deck A, mixer and deck B columns. The deck info
/// band and the decks use the same split so they line up.
pub(crate) fn columns(full: egui::Rect) -> [egui::Rect; 3] {
    let gap = 6.0;
    let mixer_w = (full.width() * 0.22).clamp(300.0, 380.0);
    let deck_w = ((full.width() - mixer_w - 2.0 * gap) / 2.0).max(0.0);
    let col = |left: f32, width: f32| {
        egui::Rect::from_min_size(pos2(left, full.top()), vec2(width, full.height()))
    };
    [
        col(full.left(), deck_w),
        col(full.left() + deck_w + gap, mixer_w),
        col(full.right() - deck_w, deck_w),
    ]
}

pub fn format_time(seconds: f64) -> String {
    let total = seconds.max(0.0);
    let minutes = (total / 60.0).floor() as u64;
    let secs = total % 60.0;
    format!("{minutes:02}:{secs:04.1}")
}

/// `m:ss` for track lengths in lists.
pub fn format_length(seconds: f64) -> String {
    let total = seconds.max(0.0).round() as u64;
    format!("{}:{:02}", total / 60, total % 60)
}

/// Cover art of `path`, decoded and shrunk for display.
fn cover_image(path: &Path) -> Option<egui::ColorImage> {
    let bytes = ferrite_library::read_cover(path)?;
    let image = image::load_from_memory(&bytes).ok()?.thumbnail(256, 256);
    let rgba = image.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Some(egui::ColorImage::from_rgba_unmultiplied(
        size,
        rgba.as_raw(),
    ))
}

pub fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::{format_length, format_time};

    #[test]
    fn formats_times() {
        assert_eq!(format_time(0.0), "00:00.0");
        assert_eq!(format_time(75.35), "01:15.3");
        assert_eq!(format_time(-3.0), "00:00.0");
        assert_eq!(format_length(245.4), "4:05");
    }
}
