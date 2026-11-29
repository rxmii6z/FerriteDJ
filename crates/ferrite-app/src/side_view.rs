//! Side view next to the file list: sampler, automix queue, sidelist,
//! history and playlists.

use std::path::{Path, PathBuf};

use eframe::egui::{self, Align, Color32, Layout, RichText, Sense, vec2};
use ferrite_library::Playlist;

use crate::app::{DraggedTrack, FerriteApp, SideTab};
use crate::automix::MixType;
use crate::browser::{TrackAction, track_menu};
use crate::{theme, widgets};

/// What happened to a row of a track list.
enum RowEvent {
    Action(TrackAction),
    Remove,
    MoveUp,
    MoveDown,
}

impl FerriteApp {
    pub(crate) fn side_view(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            for (tab, label) in [
                (SideTab::Sampler, "SAMPLER"),
                (SideTab::Automix, "AUTOMIX"),
                (SideTab::Sidelist, "SIDELIST"),
                (SideTab::History, "HISTORY"),
                (SideTab::Lists, "LISTS"),
            ] {
                let mut lit = (self.side_tab == tab).then_some(theme::ACCENT.gamma_multiply(0.7));
                if tab == SideTab::Automix && self.automix.is_enabled() && lit.is_none() {
                    lit = Some(Color32::from_rgb(60, 140, 80));
                }
                let w = ((ui.available_width() - 12.0) / 5.0).max(40.0);
                if widgets::flat_button(ui, vec2(w, 20.0), label, lit, 9.0).clicked() {
                    self.side_tab = tab;
                }
            }
        });
        ui.add_space(4.0);
        match self.side_tab {
            SideTab::Sampler => self.sampler_view(ui),
            SideTab::Automix => self.automix_tab(ui),
            SideTab::Sidelist => self.sidelist_tab(ui),
            SideTab::History => self.history_tab(ui),
            SideTab::Lists => self.lists_tab(ui),
        }
    }

    /// "Artist - Title" from the library, or the file name.
    pub(crate) fn track_label(&self, path: &Path) -> String {
        match self.db.get(path) {
            Some(r) if !r.artist.is_empty() => format!("{} - {}", r.artist, r.title),
            Some(r) if !r.title.is_empty() => r.title.clone(),
            _ => crate::app::file_name(path),
        }
    }

    /// A scrollable list of tracks; accepts tracks dropped from the browser.
    fn track_rows(
        &self,
        ui: &mut egui::Ui,
        id: &str,
        paths: &[PathBuf],
        reorder: bool,
    ) -> (Option<(usize, RowEvent)>, Option<PathBuf>) {
        let mut event = None;
        let list_names: Vec<String> = self
            .lists
            .playlists
            .iter()
            .map(|l| l.name.clone())
            .collect();
        let area = egui::ScrollArea::vertical()
            .id_salt(id)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if paths.is_empty() {
                    ui.label(
                        RichText::new("Empty — drag tracks here from the file list")
                            .color(theme::TEXT_DIM),
                    );
                }
                for (i, path) in paths.iter().enumerate() {
                    let (rect, response) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::click());
                    let fill = if response.hovered() {
                        theme::PANEL_LIGHT.gamma_multiply(1.3)
                    } else if i % 2 == 0 {
                        theme::PANEL
                    } else {
                        Color32::from_rgb(30, 32, 38)
                    };
                    ui.painter().rect_filled(rect, 0.0, fill);
                    let bpm = self
                        .db
                        .get(path)
                        .and_then(|r| r.bpm)
                        .map_or(String::new(), |b| format!("{b:.0}"));
                    ui.painter_at(rect.shrink2(vec2(48.0, 0.0))).text(
                        rect.left_center() + vec2(6.0, 0.0),
                        egui::Align2::LEFT_CENTER,
                        format!("{:>2}. {}", i + 1, self.track_label(path)),
                        egui::FontId::proportional(12.0),
                        theme::TEXT,
                    );
                    ui.painter().text(
                        rect.right_center() - vec2(6.0, 0.0),
                        egui::Align2::RIGHT_CENTER,
                        bpm,
                        egui::FontId::proportional(11.0),
                        theme::TEXT_DIM,
                    );
                    if response.double_clicked() {
                        event = Some((i, RowEvent::Action(TrackAction::Load(None))));
                    }
                    response.context_menu(|ui| {
                        if let Some(a) = track_menu(ui, &list_names) {
                            event = Some((i, RowEvent::Action(a)));
                            ui.close();
                        }
                        ui.separator();
                        if reorder {
                            if ui.button("Move up").clicked() {
                                event = Some((i, RowEvent::MoveUp));
                                ui.close();
                            }
                            if ui.button("Move down").clicked() {
                                event = Some((i, RowEvent::MoveDown));
                                ui.close();
                            }
                        }
                        if ui.button("Remove").clicked() {
                            event = Some((i, RowEvent::Remove));
                            ui.close();
                        }
                    });
                }
            });
        let drop_rect = area.inner_rect;
        let drop = ui
            .interact(drop_rect, egui::Id::unique(("drop", id)), Sense::hover())
            .dnd_release_payload::<DraggedTrack>()
            .map(|p| p.0.clone());
        (event, drop)
    }

    /// Applies a row event to `list` (a queue, the sidelist or a playlist).
    fn apply_row_event(
        &mut self,
        list: &mut Vec<PathBuf>,
        event: Option<(usize, RowEvent)>,
        ctx: &egui::Context,
    ) {
        let Some((i, event)) = event else { return };
        match event {
            RowEvent::Action(action) => {
                if let Some(path) = list.get(i).cloned() {
                    self.track_action(path, action, ctx);
                }
            }
            RowEvent::Remove => {
                if i < list.len() {
                    list.remove(i);
                }
            }
            RowEvent::MoveUp => {
                if i > 0 && i < list.len() {
                    list.swap(i, i - 1);
                }
            }
            RowEvent::MoveDown => {
                if i + 1 < list.len() {
                    list.swap(i, i + 1);
                }
            }
        }
    }

    fn automix_tab(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        ui.horizontal(|ui| {
            let on = self.automix.is_enabled();
            let label = if on { "STOP AUTOMIX" } else { "START AUTOMIX" };
            if widgets::flat_button(
                ui,
                vec2(110.0, 24.0),
                label,
                on.then_some(Color32::from_rgb(60, 140, 80)),
                10.0,
            )
            .clicked()
            {
                self.toggle_automix();
            }
            if widgets::flat_button(ui, vec2(70.0, 24.0), "MIX NOW", None, 10.0)
                .on_hover_text("Start the transition to the next track now")
                .clicked()
            {
                self.automix.mix_now();
            }
            if widgets::flat_button(ui, vec2(50.0, 24.0), "CLEAR", None, 10.0).clicked() {
                self.automix.queue.clear();
            }
            if widgets::flat_button(ui, vec2(70.0, 24.0), "+SIDELIST", None, 9.0)
                .on_hover_text("Append the sidelist to the queue")
                .clicked()
            {
                let side = self.lists.sidelist.clone();
                self.automix.queue.extend(side);
            }
        });
        if self.automix.is_enabled() {
            let state = match (self.automix.is_mixing(), self.automix.on_air()) {
                (true, Some(to)) => format!("Mixing into deck {}", theme::DECK_NAMES[to]),
                (false, Some(deck)) => format!("On air: deck {}", theme::DECK_NAMES[deck]),
                _ => "Starting…".to_owned(),
            };
            ui.label(RichText::new(state).color(Color32::from_rgb(90, 220, 110)));
        }
        let s = &mut self.settings.automix;
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("mix_type")
                .width(170.0)
                .selected_text(s.mix_type.name())
                .show_ui(ui, |ui| {
                    for t in MixType::ALL {
                        ui.selectable_value(&mut s.mix_type, t, t.name());
                    }
                });
            ui.add(
                egui::DragValue::new(&mut s.fade_secs)
                    .range(0.0..=30.0)
                    .speed(0.2)
                    .suffix(" s fade"),
            );
        });
        ui.horizontal(|ui| {
            ui.checkbox(&mut s.repeat, "Repeat");
            ui.checkbox(&mut s.shuffle, "Shuffle");
            ui.checkbox(&mut s.remove_played, "Remove played");
            ui.checkbox(&mut s.beat_match, "Beat-match");
        });
        ui.add_space(2.0);
        let queue = self.automix.queue.clone();
        let (event, drop) = self.track_rows(ui, "automix_queue", &queue, true);
        let mut queue = std::mem::take(&mut self.automix.queue);
        self.apply_row_event(&mut queue, event, &ctx);
        if let Some(path) = drop {
            queue.push(path);
        }
        // Actions may have added tracks meanwhile (e.g. "Add to automix").
        queue.append(&mut self.automix.queue);
        self.automix.queue = queue;
    }

    fn sidelist_tab(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        ui.horizontal(|ui| {
            widgets::caption(ui, "Tracks put aside for later");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::flat_button(ui, vec2(50.0, 20.0), "CLEAR", None, 9.0).clicked() {
                    self.lists.sidelist.clear();
                }
                if widgets::flat_button(ui, vec2(80.0, 20.0), "TO AUTOMIX", None, 9.0).clicked() {
                    let side = self.lists.sidelist.clone();
                    self.automix.queue.extend(side);
                }
            });
        });
        let side = self.lists.sidelist.clone();
        let (event, drop) = self.track_rows(ui, "sidelist", &side, true);
        let mut side = std::mem::take(&mut self.lists.sidelist);
        self.apply_row_event(&mut side, event, &ctx);
        if let Some(path) = drop
            && !side.contains(&path)
        {
            side.push(path);
        }
        for path in std::mem::take(&mut self.lists.sidelist) {
            if !side.contains(&path) {
                side.push(path);
            }
        }
        self.lists.sidelist = side;
    }

    fn history_tab(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let mut export: Option<String> = None;
        let mut load: Option<PathBuf> = None;
        ui.horizontal(|ui| {
            widgets::caption(
                ui,
                &format!(
                    "Tracks on air for more than {:.0} s",
                    self.settings.history_secs
                ),
            );
        });
        egui::ScrollArea::vertical()
            .id_salt("history")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let days = self.history.by_day();
                if days.is_empty() {
                    ui.label(RichText::new("Nothing played yet").color(theme::TEXT_DIM));
                }
                for (i, (day, entries)) in days.iter().enumerate() {
                    egui::CollapsingHeader::new(format!("{day}  ({} tracks)", entries.len()))
                        .default_open(i == 0)
                        .show(ui, |ui| {
                            if ui.small_button("Export as M3U…").clicked() {
                                export = Some(day.clone());
                            }
                            for entry in entries {
                                let label = if entry.artist.is_empty() {
                                    entry.title.clone()
                                } else {
                                    format!("{} - {}", entry.artist, entry.title)
                                };
                                let text = format!(
                                    "{}  {label}",
                                    ferrite_library::time::time_string(entry.played_at)
                                );
                                let r = ui.add(
                                    egui::Label::new(RichText::new(text).size(12.0))
                                        .sense(Sense::click())
                                        .truncate(),
                                );
                                if r.double_clicked() {
                                    load = Some(entry.path.clone());
                                }
                            }
                        });
                }
            });
        if let Some(path) = load {
            self.load_on_free_deck(path, &ctx);
        }
        if let Some(day) = export {
            let list = self.history.day_playlist(&day);
            self.export_m3u(&list);
        }
    }

    fn export_m3u(&mut self, list: &Playlist) {
        let picked = rfd::FileDialog::new()
            .set_title("Export playlist")
            .set_file_name(format!("{}.m3u8", list.name))
            .add_filter("M3U playlist", &["m3u8", "m3u"])
            .save_file();
        if let Some(path) = picked {
            self.status_message = Some(match list.write_m3u(&path) {
                Ok(()) => format!("Exported {}", path.display()),
                Err(err) => format!("Export failed: {err}"),
            });
        }
    }

    fn lists_tab(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        ui.horizontal(|ui| {
            if widgets::flat_button(ui, vec2(44.0, 20.0), "NEW", None, 9.0).clicked() {
                let n = self.lists.playlists.len() + 1;
                self.lists
                    .playlists
                    .push(Playlist::new(format!("List {n}")));
                self.selected_list = Some(self.lists.playlists.len() - 1);
            }
            if widgets::flat_button(ui, vec2(56.0, 20.0), "IMPORT", None, 9.0)
                .on_hover_text("Import an M3U / M3U8 playlist")
                .clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("M3U playlist", &["m3u8", "m3u"])
                    .pick_file()
            {
                match Playlist::read_m3u(&path) {
                    Ok(list) => {
                        self.lists.playlists.push(list);
                        self.selected_list = Some(self.lists.playlists.len() - 1);
                    }
                    Err(err) => self.status_message = Some(format!("Import failed: {err}")),
                }
            }
            if let Some(i) = self
                .selected_list
                .filter(|&i| i < self.lists.playlists.len())
            {
                if widgets::flat_button(ui, vec2(56.0, 20.0), "EXPORT", None, 9.0).clicked() {
                    let list = self.lists.playlists[i].clone();
                    self.export_m3u(&list);
                }
                if widgets::flat_button(ui, vec2(70.0, 20.0), "TO AUTOMIX", None, 9.0).clicked() {
                    let tracks = self.lists.playlists[i].tracks.clone();
                    self.automix.queue.extend(tracks);
                }
                if widgets::flat_button(ui, vec2(50.0, 20.0), "DELETE", None, 9.0).clicked() {
                    self.lists.playlists.remove(i);
                    self.selected_list = None;
                }
            }
        });

        ui.horizontal_wrapped(|ui| {
            for i in 0..self.lists.playlists.len() {
                let selected = self.selected_list == Some(i);
                let name = &self.lists.playlists[i].name;
                if ui
                    .selectable_label(
                        selected,
                        format!("{name} ({})", self.lists.playlists[i].tracks.len()),
                    )
                    .clicked()
                {
                    self.selected_list = Some(i);
                }
            }
        });

        let Some(i) = self
            .selected_list
            .filter(|&i| i < self.lists.playlists.len())
        else {
            ui.label(RichText::new("Create or select a list").color(theme::TEXT_DIM));
            return;
        };
        ui.horizontal(|ui| {
            widgets::caption(ui, "NAME");
            ui.text_edit_singleline(&mut self.lists.playlists[i].name);
        });
        let tracks = self.lists.playlists[i].tracks.clone();
        let (event, drop) = self.track_rows(ui, "playlist", &tracks, true);
        let mut tracks = std::mem::take(&mut self.lists.playlists[i].tracks);
        self.apply_row_event(&mut tracks, event, &ctx);
        if let Some(path) = drop
            && !tracks.contains(&path)
        {
            tracks.push(path);
        }
        if let Some(list) = self.lists.playlists.get_mut(i) {
            for path in std::mem::take(&mut list.tracks) {
                if !tracks.contains(&path) {
                    tracks.push(path);
                }
            }
            list.tracks = tracks;
        }
    }
}
