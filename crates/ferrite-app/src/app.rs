//! Main window: two decks and a mixer section.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use eframe::egui::{self, Color32, RichText};
use ferrite_core::{
    Command, DECK_COUNT, DEFAULT_PITCH_RANGE, Engine, SUPPORTED_EXTENSIONS, Track, load_track,
};

use crate::waveform::WaveformView;

const DECK_NAMES: [&str; DECK_COUNT] = ["A", "B"];
const DECK_COLORS: [Color32; DECK_COUNT] = [
    Color32::from_rgb(0, 170, 255),
    Color32::from_rgb(255, 60, 120),
];

/// Result of a background decode, sent back to the UI thread.
struct LoadResult {
    deck: usize,
    path: PathBuf,
    result: Result<Track, ferrite_core::LoadError>,
}

/// UI-side view of a deck. The authoritative playback state lives on the
/// audio thread; this only mirrors what the UI needs.
struct DeckUi {
    track: Option<Arc<Track>>,
    loading: Option<PathBuf>,
    volume: f32,
    /// Pitch fader position, `-1.0..=1.0` of `DEFAULT_PITCH_RANGE`.
    pitch_fader: f32,
}

impl Default for DeckUi {
    fn default() -> Self {
        Self {
            track: None,
            loading: None,
            volume: 1.0,
            pitch_fader: 0.0,
        }
    }
}

pub struct FerriteApp {
    engine: Option<Engine>,
    engine_error: Option<String>,
    decks: [DeckUi; DECK_COUNT],
    crossfader: f32,
    master: f32,
    status_message: Option<String>,
    load_tx: Sender<LoadResult>,
    load_rx: Receiver<LoadResult>,
}

impl FerriteApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        cc.egui_ctx.set_visuals(egui::Visuals::dark());

        let (engine, engine_error) = match Engine::start() {
            Ok(engine) => (Some(engine), None),
            Err(err) => {
                log::error!("could not start audio engine: {err}");
                (None, Some(err.to_string()))
            }
        };
        let (load_tx, load_rx) = channel();

        Self {
            engine,
            engine_error,
            decks: Default::default(),
            crossfader: 0.0,
            master: 0.8,
            status_message: None,
            load_tx,
            load_rx,
        }
    }

    fn send(&self, command: Command) {
        if let Some(engine) = &self.engine {
            engine.send(command);
        }
    }

    /// Decodes `path` on a background thread, then loads it on `deck`.
    fn load_file(&mut self, deck: usize, path: PathBuf, ctx: &egui::Context) {
        self.decks[deck].loading = Some(path.clone());
        let tx = self.load_tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = load_track(&path);
            let _ = tx.send(LoadResult { deck, path, result });
            ctx.request_repaint();
        });
    }

    fn open_file_dialog(&mut self, deck: usize, ctx: &egui::Context) {
        let picked = rfd::FileDialog::new()
            .set_title(format!("Load track on deck {}", DECK_NAMES[deck]))
            .add_filter("Audio", SUPPORTED_EXTENSIONS)
            .pick_file();
        if let Some(path) = picked {
            self.load_file(deck, path, ctx);
        }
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
                        DECK_NAMES[deck],
                        file_name(&path)
                    ));
                }
            }
        }
    }

    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let (dropped, pointer) =
            ctx.input(|i| (i.raw.dropped_files.clone(), i.pointer.latest_pos()));
        let half = ctx.content_rect().center().x;
        let mut target = pointer.map_or(0, |p| usize::from(p.x > half));
        for file in dropped {
            let path = file.path();
            if !path.as_os_str().is_empty() {
                self.load_file(target, path.to_path_buf(), ctx);
                // Dropping two files at once fills both decks.
                target = (target + 1) % DECK_COUNT;
            }
        }
    }

    fn top_bar(&self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading(RichText::new("FerriteDJ").strong());
            ui.label(RichText::new(env!("CARGO_PKG_VERSION")).weak());
            ui.separator();
            match (&self.engine, &self.engine_error) {
                (Some(engine), _) => {
                    ui.label(format!(
                        "🔊 {} · {} Hz",
                        engine.device_name(),
                        engine.sample_rate()
                    ));
                }
                (None, Some(err)) => {
                    ui.colored_label(Color32::LIGHT_RED, format!("No audio: {err}"));
                }
                (None, None) => {}
            }
            if let Some(engine) = &self.engine {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    level_meter(ui, engine.status().master_peak());
                    ui.label("Master");
                });
            }
        });
    }

    fn deck_panel(&mut self, ui: &mut egui::Ui, deck: usize) {
        let ctx = ui.ctx().clone();
        let color = DECK_COLORS[deck];
        let (playing, position, cue) = match &self.engine {
            Some(engine) => {
                let status = &engine.status().decks[deck];
                (
                    status.playing.load(std::sync::atomic::Ordering::Relaxed),
                    status.position_secs.load(),
                    status.cue_secs.load(),
                )
            }
            None => (false, 0.0, 0.0),
        };

        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("DECK {}", DECK_NAMES[deck]))
                        .color(color)
                        .strong()
                        .size(18.0),
                );
                if ui.button("📂 Load").clicked() {
                    self.open_file_dialog(deck, &ctx);
                }
                if self.decks[deck].track.is_some()
                    && ui.button("⏏").on_hover_text("Eject").clicked()
                {
                    self.decks[deck].track = None;
                    self.send(Command::Unload { deck });
                }
            });

            let state = &self.decks[deck];
            let title = match (&state.loading, &state.track) {
                (Some(path), _) => format!("Loading {}…", file_name(path)),
                (None, Some(track)) => track.title.clone(),
                (None, None) => "No track loaded".to_owned(),
            };
            ui.label(RichText::new(title).size(15.0));

            let duration = state.track.as_ref().map_or(0.0, |t| t.duration_secs());
            ui.horizontal(|ui| {
                ui.label(RichText::new(format_time(position)).monospace().size(22.0));
                ui.label(
                    RichText::new(format!("-{}", format_time((duration - position).max(0.0))))
                        .monospace()
                        .weak(),
                );
                let speed = 1.0 + state.pitch_fader * DEFAULT_PITCH_RANGE;
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(format!("{:+.2} %", (speed - 1.0) * 100.0)).monospace());
                });
            });

            let peaks = state.track.as_ref().map_or(&[][..], |t| t.waveform());
            let fraction = |secs: f64| {
                if duration > 0.0 {
                    (secs / duration) as f32
                } else {
                    0.0
                }
            };
            let seek = WaveformView {
                peaks,
                progress: fraction(position),
                cue: fraction(cue),
                color,
            }
            .show(ui, 90.0);
            if let Some(f) = seek {
                self.send(Command::Seek {
                    deck,
                    seconds: f64::from(f) * duration,
                });
            }

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let big = egui::vec2(70.0, 36.0);
                if ui
                    .add_sized(big, egui::Button::new(RichText::new("CUE").strong()))
                    .clicked()
                {
                    self.send(Command::Cue { deck });
                }
                let play_label = if playing { "⏸" } else { "▶" };
                let play =
                    egui::Button::new(RichText::new(play_label).size(18.0)).selected(playing);
                if ui.add_sized(big, play).clicked() {
                    self.send(Command::TogglePlay { deck });
                }
            });

            ui.add_space(4.0);
            let state = &mut self.decks[deck];
            let mut pitch_changed = false;
            ui.horizontal(|ui| {
                ui.label("Pitch");
                pitch_changed |= ui
                    .add(egui::Slider::new(&mut state.pitch_fader, -1.0..=1.0).show_value(false))
                    .changed();
                if ui.small_button("0").on_hover_text("Reset pitch").clicked() {
                    state.pitch_fader = 0.0;
                    pitch_changed = true;
                }
            });
            let mut volume_changed = false;
            ui.horizontal(|ui| {
                ui.label("Volume");
                volume_changed = ui
                    .add(egui::Slider::new(&mut state.volume, 0.0..=1.0).show_value(false))
                    .changed();
            });
            let (pitch, volume) = (state.pitch_fader * DEFAULT_PITCH_RANGE, state.volume);
            if pitch_changed {
                self.send(Command::SetPitch { deck, pitch });
            }
            if volume_changed {
                self.send(Command::SetVolume { deck, volume });
            }
        });
    }

    fn mixer_panel(&mut self, ui: &mut egui::Ui) {
        ui.vertical_centered(|ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("A").color(DECK_COLORS[0]).strong());
                let slider = egui::Slider::new(&mut self.crossfader, -1.0..=1.0).show_value(false);
                let response = ui.add_sized([320.0, 24.0], slider);
                ui.label(RichText::new("B").color(DECK_COLORS[1]).strong());
                if response.double_clicked() {
                    self.crossfader = 0.0;
                }
                if response.changed() || response.double_clicked() {
                    self.send(Command::SetCrossfader(self.crossfader));
                }
                ui.separator();
                ui.label("Master");
                if ui
                    .add(egui::Slider::new(&mut self.master, 0.0..=1.0).show_value(false))
                    .changed()
                {
                    self.send(Command::SetMaster(self.master));
                }
            });
            if let Some(message) = &self.status_message {
                ui.colored_label(Color32::LIGHT_RED, message);
            }
        });
    }
}

impl eframe::App for FerriteApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll_loads();
        self.handle_dropped_files(&ctx);
        if let Some(engine) = &self.engine {
            engine.collect_garbage();
        }

        egui::Panel::top("top_bar").show(ui, |ui| self.top_bar(ui));
        egui::Panel::bottom("mixer").show(ui, |ui| {
            ui.add_space(6.0);
            self.mixer_panel(ui);
            ui.add_space(6.0);
        });
        egui::CentralPanel::default().show(ui, |ui| {
            ui.columns(DECK_COUNT, |columns| {
                for (deck, column) in columns.iter_mut().enumerate() {
                    self.deck_panel(column, deck);
                }
            });
        });

        // Keep the play heads moving while something is playing.
        let any_playing = self.engine.as_ref().is_some_and(|e| {
            e.status()
                .decks
                .iter()
                .any(|d| d.playing.load(std::sync::atomic::Ordering::Relaxed))
        });
        if any_playing {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
    }
}

fn level_meter(ui: &mut egui::Ui, peak: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(120.0, 12.0), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 2.0, Color32::from_gray(30));
    let mut filled = rect;
    filled.set_width(rect.width() * peak.clamp(0.0, 1.0));
    let color = if peak > 0.98 {
        Color32::RED
    } else if peak > 0.8 {
        Color32::YELLOW
    } else {
        Color32::GREEN
    };
    painter.rect_filled(filled, 2.0, color);
}

fn format_time(seconds: f64) -> String {
    let total = seconds.max(0.0);
    let minutes = (total / 60.0).floor() as u64;
    let secs = total % 60.0;
    format!("{minutes:02}:{secs:04.1}")
}

fn file_name(path: &Path) -> String {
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
