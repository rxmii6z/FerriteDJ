//! Application state and main window layout:
//!
//! ```text
//! ┌──────────────────────── top bar ────────────────────────┐
//! │                 rhythm (scrolling waveforms)            │
//! ├──────────── deck A ───────┬ mixer ┬────── deck B ───────┤
//! ├── folders ──┬──────── file list ────────┬── sampler ────┤
//! └─────────────┴───────────────────────────┴───────────────┘
//! ```

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use eframe::egui::{self, RichText, UiBuilder, pos2, vec2};
use ferrite_core::{Command, DECK_COUNT, DEFAULT_PITCH_RANGE, Engine, HOT_CUES, Track, load_track};

use crate::browser::Browser;
use crate::{theme, widgets};

/// Result of a background decode, sent back to the UI thread.
struct LoadResult {
    deck: usize,
    path: PathBuf,
    result: Result<Track, ferrite_core::LoadError>,
}

/// Payload used when dragging a file from the browser onto a deck.
#[derive(Debug, Clone)]
pub struct DraggedTrack(pub PathBuf);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PadMode {
    HotCues,
    Loops,
}

/// Loop sizes offered on the loop pads, in beats.
pub const LOOP_PAD_SIZES: [f64; 8] = [0.25, 0.5, 1.0, 2.0, 4.0, 8.0, 16.0, 32.0];

/// Pitch ranges cycled by the range button.
pub const PITCH_RANGES: [f32; 4] = [DEFAULT_PITCH_RANGE, 0.16, 0.25, 0.5];

/// UI-side view of a deck. The authoritative playback state lives on the
/// audio thread; this mirrors the controls the UI owns.
pub struct DeckUi {
    pub track: Option<Arc<Track>>,
    pub loading: Option<PathBuf>,
    pub volume: f32,
    /// Pitch fader position, `-1.0..=1.0` of `pitch_range`.
    pub pitch_fader: f32,
    pub pitch_range: f32,
    pub trim_db: f32,
    pub eq: [f32; 3],
    pub filter: f32,
    pub loop_beats: f64,
    pub pad_mode: PadMode,
    pub bending: bool,
}

impl Default for DeckUi {
    fn default() -> Self {
        Self {
            track: None,
            loading: None,
            volume: 1.0,
            pitch_fader: 0.0,
            pitch_range: DEFAULT_PITCH_RANGE,
            trim_db: 0.0,
            eq: [0.0; 3],
            filter: 0.0,
            loop_beats: 4.0,
            pad_mode: PadMode::HotCues,
            bending: false,
        }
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
    pub peak: f32,
}

pub struct FerriteApp {
    pub(crate) engine: Option<Engine>,
    pub(crate) engine_error: Option<String>,
    pub(crate) decks: [DeckUi; DECK_COUNT],
    pub(crate) snapshots: [DeckSnapshot; DECK_COUNT],
    pub(crate) crossfader: f32,
    pub(crate) master: f32,
    pub(crate) sampler_volume: f32,
    pub(crate) browser: Browser,
    status_message: Option<String>,
    load_tx: Sender<LoadResult>,
    load_rx: Receiver<LoadResult>,
}

impl FerriteApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::apply(&cc.egui_ctx);

        let (engine, engine_error) = match Engine::start() {
            Ok(engine) => (Some(engine), None),
            Err(err) => {
                log::error!("could not start audio engine: {err}");
                (None, Some(err.to_string()))
            }
        };
        let (load_tx, load_rx) = channel();

        let mut app = Self {
            engine,
            engine_error,
            decks: Default::default(),
            snapshots: Default::default(),
            crossfader: 0.0,
            master: 0.8,
            sampler_volume: 0.8,
            browser: Browser::new(),
            status_message: None,
            load_tx,
            load_rx,
        };

        // `ferrite-dj track_a.mp3 track_b.mp3` preloads the decks.
        for (deck, path) in std::env::args_os().skip(1).take(DECK_COUNT).enumerate() {
            app.load_file(deck, PathBuf::from(path), &cc.egui_ctx);
        }
        app
    }

    pub(crate) fn send(&self, command: Command) {
        if let Some(engine) = &self.engine {
            engine.send(command);
        }
    }

    pub(crate) fn sampler_playing(&self, slot: usize) -> bool {
        self.engine
            .as_ref()
            .is_some_and(|e| e.status().sampler_playing(slot))
    }

    /// Current pitch of `deck` as a speed offset (0.08 = +8 %).
    pub(crate) fn pitch(&self, deck: usize) -> f32 {
        let d = &self.decks[deck];
        d.pitch_fader * d.pitch_range
    }

    /// Tempo of `deck` at its current pitch.
    pub(crate) fn effective_bpm(&self, deck: usize) -> Option<f64> {
        let bpm = self.decks[deck].track.as_ref()?.bpm()?;
        Some(bpm * (1.0 + f64::from(self.pitch(deck))))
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

    /// Matches the tempo of `deck` to the other deck, and aligns its beats
    /// if the other deck is playing.
    pub(crate) fn sync(&mut self, deck: usize) {
        let other = 1 - deck;
        let (Some(target), Some(own)) = (
            self.effective_bpm(other),
            self.decks[deck].track.as_ref().and_then(|t| t.bpm()),
        ) else {
            self.status_message = Some("Sync needs a detected BPM on both decks".into());
            return;
        };
        // Allow syncing half/double tempo (e.g. 87 vs 174 BPM).
        let target = [target * 0.5, target, target * 2.0]
            .into_iter()
            .min_by(|a, b| (a - own).abs().total_cmp(&(b - own).abs()))
            .unwrap_or(target);
        self.set_pitch(deck, (target / own - 1.0) as f32);

        // Phase: put our beat at the same fraction of a beat as the other deck.
        let (Some(grid), Some(other_grid)) = (
            self.decks[deck].track.as_ref().and_then(|t| t.beat_grid()),
            self.decks[other].track.as_ref().and_then(|t| t.beat_grid()),
        ) else {
            return;
        };
        if !self.snapshots[other].playing {
            return;
        }
        let phase = |pos: f64, g: ferrite_core::BeatGrid| {
            ((pos - g.first_beat_secs) / g.beat_secs()).rem_euclid(1.0)
        };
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

    /// Decodes `path` on a background thread, then loads it on `deck`.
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
            let result = load_track(&path);
            let _ = tx.send(LoadResult { deck, path, result });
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
        self.decks[deck].track = None;
        self.send(Command::Unload { deck });
    }

    fn poll_loads(&mut self) {
        while let Ok(LoadResult { deck, path, result }) = self.load_rx.try_recv() {
            let ui = &mut self.decks[deck];
            // Ignore stale results if another file was requested meanwhile.
            if ui.loading.as_deref() != Some(path.as_path()) {
                continue;
            }
            ui.loading = None;
            match result {
                Ok(track) => {
                    let track = Arc::new(track);
                    ui.track = Some(track.clone());
                    self.status_message = None;
                    self.send(Command::Load { deck, track });
                }
                Err(err) => {
                    self.status_message = Some(format!(
                        "Deck {}: cannot load {}: {err}",
                        theme::DECK_NAMES[deck],
                        file_name(&path)
                    ));
                }
            }
        }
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
                peak: status.peak.load(),
            };
        }
    }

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
                            "🔊 {} · {} Hz",
                            engine.device_name(),
                            engine.sample_rate()
                        ))
                        .color(theme::TEXT_DIM),
                    );
                }
                (None, Some(err)) => {
                    ui.colored_label(egui::Color32::LIGHT_RED, format!("No audio: {err}"));
                }
                (None, None) => {}
            }
            if let Some(message) = &self.status_message {
                ui.separator();
                ui.colored_label(egui::Color32::from_rgb(255, 170, 90), message);
                if ui.small_button("✕").clicked() {
                    self.status_message = None;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let peak = self
                    .engine
                    .as_ref()
                    .map_or(0.0, |e| e.status().master_peak());
                widgets::hmeter(ui, vec2(140.0, 10.0), peak);
                widgets::caption(ui, "MASTER");
            });
        });
    }
}

impl eframe::App for FerriteApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll_loads();
        self.handle_dropped_files(&ctx);
        self.update_snapshots();
        if let Some(engine) = &self.engine {
            engine.collect_garbage();
        }
        self.keyboard_shortcuts(&ctx);

        let panel_frame = |fill| egui::Frame::new().fill(fill).inner_margin(6.0);

        egui::Panel::top("top_bar")
            .exact_size(34.0)
            .frame(panel_frame(theme::BG))
            .show(ui, |ui| self.top_bar(ui));

        egui::Panel::top("rhythm")
            .exact_size(150.0)
            .frame(egui::Frame::new().fill(theme::BG))
            .show(ui, |ui| self.rhythm_view(ui));

        egui::Panel::bottom("library")
            .resizable(true)
            .default_size(300.0)
            .size_range(160.0..=600.0)
            .frame(egui::Frame::new().fill(theme::BG))
            .show(ui, |ui| {
                egui::Panel::left("folders")
                    .resizable(true)
                    .default_size(240.0)
                    .frame(panel_frame(theme::PANEL))
                    .show(ui, |ui| self.folder_tree(ui));
                egui::Panel::right("sampler")
                    .exact_size(330.0)
                    .frame(panel_frame(theme::PANEL))
                    .show(ui, |ui| self.sampler_view(ui));
                egui::CentralPanel::default()
                    .frame(panel_frame(theme::PANEL))
                    .show(ui, |ui| self.file_list(ui));
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::BG).inner_margin(4.0))
            .show(ui, |ui| {
                let full = ui.available_rect_before_wrap();
                let mixer_w = 300.0_f32.min(full.width() * 0.3);
                let deck_w = (full.width() - mixer_w - 8.0) / 2.0;
                let rects = [
                    egui::Rect::from_min_size(full.min, vec2(deck_w, full.height())),
                    egui::Rect::from_min_size(
                        pos2(full.left() + deck_w + 4.0, full.top()),
                        vec2(mixer_w, full.height()),
                    ),
                    egui::Rect::from_min_size(
                        pos2(full.right() - deck_w, full.top()),
                        vec2(deck_w, full.height()),
                    ),
                ];
                let section = |fill| {
                    egui::Frame::new()
                        .fill(fill)
                        .corner_radius(6.0)
                        .inner_margin(8.0)
                };
                ui.scope_builder(UiBuilder::new().max_rect(rects[0]), |ui| {
                    section(theme::PANEL).show(ui, |ui| {
                        ui.set_min_size(ui.available_size());
                        self.deck_view(ui, 0);
                    });
                });
                ui.scope_builder(UiBuilder::new().max_rect(rects[1]), |ui| {
                    section(theme::PANEL_LIGHT).show(ui, |ui| {
                        ui.set_min_size(ui.available_size());
                        self.mixer_view(ui);
                    });
                });
                ui.scope_builder(UiBuilder::new().max_rect(rects[2]), |ui| {
                    section(theme::PANEL).show(ui, |ui| {
                        ui.set_min_size(ui.available_size());
                        self.deck_view(ui, 1);
                    });
                });
            });

        let busy = self.snapshots.iter().any(|s| s.playing)
            || self.decks.iter().any(|d| d.loading.is_some())
            || (0..ferrite_core::KIT_NAMES.len()).any(|s| self.sampler_playing(s));
        if busy {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
    }
}

impl FerriteApp {
    /// Global keys: Space / Enter play decks A / B (ignored while typing).
    fn keyboard_shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let (space, enter) = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::Space),
                i.key_pressed(egui::Key::Enter),
            )
        });
        if space {
            self.send(Command::TogglePlay { deck: 0 });
        }
        if enter {
            self.send(Command::TogglePlay { deck: 1 });
        }
    }
}

pub fn format_time(seconds: f64) -> String {
    let total = seconds.max(0.0);
    let minutes = (total / 60.0).floor() as u64;
    let secs = total % 60.0;
    format!("{minutes:02}:{secs:04.1}")
}

pub fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::format_time;

    #[test]
    fn formats_minutes_and_tenths() {
        assert_eq!(format_time(0.0), "00:00.0");
        assert_eq!(format_time(75.35), "01:15.3");
        assert_eq!(format_time(-3.0), "00:00.0");
    }
}
