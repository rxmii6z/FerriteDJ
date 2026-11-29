//! Music browser: folder tree on the left, files of the selected folder in
//! the middle with tags and analysis from the library. Tracks can be dragged
//! onto a deck or pad, double-clicked, or sent anywhere from the right-click
//! menu.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use eframe::egui::{self, Align2, Color32, CursorIcon, FontId, Rect, RichText, Sense, pos2, vec2};
use ferrite_core::{KeyMatch, MusicalKey, is_supported};
use ferrite_library::{Database, Query, TrackRecord};

use crate::app::{DraggedTrack, FerriteApp, format_length};
use crate::settings::Settings;
use crate::theme;
use crate::worker::{Job, Worker};

const ROW_H: f32 = 22.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Column {
    Match,
    Title,
    Artist,
    Bpm,
    Key,
    Length,
    Genre,
    Year,
    Plays,
}

impl Column {
    const ALL: [Column; 9] = [
        Column::Match,
        Column::Title,
        Column::Artist,
        Column::Bpm,
        Column::Key,
        Column::Length,
        Column::Genre,
        Column::Year,
        Column::Plays,
    ];

    fn name(self) -> &'static str {
        match self {
            Column::Match => "",
            Column::Title => "Title",
            Column::Artist => "Artist",
            Column::Bpm => "BPM",
            Column::Key => "Key",
            Column::Length => "Length",
            Column::Genre => "Genre",
            Column::Year => "Year",
            Column::Plays => "Plays",
        }
    }

    /// Relative width.
    fn weight(self) -> f32 {
        match self {
            Column::Match => 0.03,
            Column::Title => 0.30,
            Column::Artist => 0.22,
            Column::Bpm => 0.07,
            Column::Key => 0.06,
            Column::Length => 0.07,
            Column::Genre => 0.12,
            Column::Year => 0.06,
            Column::Plays => 0.07,
        }
    }
}

/// Something the user asked for from a track's menu.
pub enum TrackAction {
    Load(Option<usize>),
    Automix,
    Sidelist,
    AddToList(usize),
    Analyze,
    Sampler(usize),
}

pub struct Browser {
    roots: Vec<(String, PathBuf)>,
    expanded: HashSet<PathBuf>,
    children: HashMap<PathBuf, Vec<PathBuf>>,
    pub selected_dir: Option<PathBuf>,
    files: Vec<TrackRecord>,
    search: String,
    query: Query,
    pub selected_file: Option<PathBuf>,
    sort: (Column, bool),
}

impl Browser {
    pub fn new(settings: &Settings) -> Self {
        let mut roots: Vec<(String, PathBuf)> = settings
            .favorite_folders
            .iter()
            .map(|p| (format!("* {}", crate::app::file_name(p)), p.clone()))
            .collect();
        roots.extend(default_roots());
        let selected_dir = roots.first().map(|(_, p)| p.clone());
        Self {
            roots,
            expanded: HashSet::new(),
            children: HashMap::new(),
            selected_dir,
            files: Vec::new(),
            search: String::new(),
            query: Query::default(),
            selected_file: None,
            sort: (Column::Artist, true),
        }
    }

    fn set_favorites(&mut self, favorites: &[PathBuf]) {
        self.roots.retain(|(name, _)| !name.starts_with("* "));
        let favs: Vec<(String, PathBuf)> = favorites
            .iter()
            .map(|p| (format!("* {}", crate::app::file_name(p)), p.clone()))
            .collect();
        self.roots.splice(0..0, favs);
    }

    /// Lists the selected folder again, with what the library knows, and
    /// queues tag reading for new or changed files.
    pub fn refresh_records(&mut self, db: &Database, worker: &mut Worker) {
        let Some(dir) = self.selected_dir.clone() else {
            return;
        };
        self.files = audio_files(&dir)
            .into_iter()
            .map(|path| match db.get(&path) {
                Some(record) => record.clone(),
                None => TrackRecord::from_path(&path),
            })
            .collect();
        for record in &self.files {
            if record.is_stale() {
                worker.submit(Job::ReadTags(record.path.clone()));
            }
        }
    }

    pub fn update_record(&mut self, record: &TrackRecord) {
        if let Some(r) = self.files.iter_mut().find(|r| r.path == record.path) {
            r.clone_from(record);
        }
    }

    fn children_of(&mut self, dir: &Path) -> Vec<PathBuf> {
        self.children
            .entry(dir.to_path_buf())
            .or_insert_with(|| list_subdirs(dir))
            .clone()
    }

    /// Indices of the files matching the search, in display order.
    fn visible(&self, reference_key: Option<MusicalKey>) -> Vec<usize> {
        let mut rows: Vec<usize> = (0..self.files.len())
            .filter(|&i| self.query.matches(&self.files[i]))
            .collect();
        let (column, ascending) = self.sort;
        let text = |s: &str| s.to_lowercase();
        let num = |a: Option<f64>, b: Option<f64>| match (a, b) {
            (Some(a), Some(b)) => a.total_cmp(&b),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => Ordering::Equal,
        };
        rows.sort_by(|&a, &b| {
            let (x, y) = (&self.files[a], &self.files[b]);
            let order = match column {
                Column::Title => text(&x.title).cmp(&text(&y.title)),
                Column::Artist => {
                    (text(&x.artist), text(&x.title)).cmp(&(text(&y.artist), text(&y.title)))
                }
                Column::Bpm => num(x.bpm, y.bpm),
                Column::Key => num(
                    x.key().map(|k| {
                        f64::from(k.camelot_number()) + f64::from(u8::from(!k.minor)) * 0.5
                    }),
                    y.key().map(|k| {
                        f64::from(k.camelot_number()) + f64::from(u8::from(!k.minor)) * 0.5
                    }),
                ),
                Column::Length => num(x.duration_secs, y.duration_secs),
                Column::Genre => text(&x.genre).cmp(&text(&y.genre)),
                Column::Year => num(x.year.map(f64::from), y.year.map(f64::from)),
                Column::Plays => x.play_count.cmp(&y.play_count),
                Column::Match => {
                    let rank = |r: &TrackRecord| match (r.key(), reference_key) {
                        (Some(k), Some(reference)) => match k.matches(reference) {
                            KeyMatch::Same => 0,
                            KeyMatch::Compatible => 1,
                            KeyMatch::Clash => 2,
                        },
                        _ => 3,
                    };
                    rank(x).cmp(&rank(y))
                }
            };
            if ascending { order } else { order.reverse() }
        });
        rows
    }
}

/// Usual music locations first, then the drives / filesystem root.
fn default_roots() -> Vec<(String, PathBuf)> {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from);
    let mut roots = Vec::new();
    if let Some(home) = &home {
        for (name, sub) in [
            ("Music", "Music"),
            ("Desktop", "Desktop"),
            ("Downloads", "Downloads"),
        ] {
            let path = home.join(sub);
            if path.is_dir() {
                roots.push((name.to_owned(), path));
            }
        }
        roots.push(("Home".to_owned(), home.clone()));
    }
    if cfg!(windows) {
        for letter in b'C'..=b'Z' {
            let path = PathBuf::from(format!("{}:\\", letter as char));
            if path.is_dir() {
                roots.push((format!("{}:", letter as char), path));
            }
        }
    } else {
        roots.push(("/".to_owned(), PathBuf::from("/")));
    }
    roots
}

fn is_hidden(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.starts_with('.') || n.starts_with('$'))
}

fn list_subdirs(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .filter(|p| !is_hidden(p))
        .collect();
    dirs.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
    dirs
}

/// Audio files directly inside `dir`.
pub fn audio_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.path())
        .filter(|p| is_supported(p))
        .collect();
    files.sort();
    files
}

/// Audio files in `dir` and its sub-folders (up to a sane limit).
pub fn audio_files_recursive(dir: &Path) -> Vec<PathBuf> {
    const LIMIT: usize = 20_000;
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        out.extend(audio_files(&d));
        if out.len() >= LIMIT {
            break;
        }
        stack.extend(list_subdirs(&d));
    }
    out
}

/// Colour of the key-compatibility dot.
pub fn match_color(key: Option<MusicalKey>, reference: Option<MusicalKey>) -> Option<Color32> {
    Some(match key?.matches(reference?) {
        KeyMatch::Same => Color32::from_rgb(90, 220, 110),
        KeyMatch::Compatible => Color32::from_rgb(170, 220, 80),
        KeyMatch::Clash => Color32::from_rgb(200, 70, 60),
    })
}

impl FerriteApp {
    /// Key of the deck the audience hears most, for the match column.
    pub(crate) fn reference_key(&self) -> Option<MusicalKey> {
        let (a, b) = self.crossfader_gains();
        let score = |deck: usize, xf: f32| {
            if self.snapshots[deck].playing {
                xf * self.decks[deck].volume
            } else {
                0.0
            }
        };
        let deck = if score(1, b) > score(0, a) { 1 } else { 0 };
        self.current_key(deck)
            .or_else(|| self.current_key(1 - deck))
    }

    pub(crate) fn folder_tree(&mut self, ui: &mut egui::Ui) {
        ui.label(
            RichText::new("FOLDERS")
                .strong()
                .size(12.0)
                .color(theme::TEXT_DIM),
        );
        ui.add_space(2.0);
        egui::ScrollArea::both()
            .id_salt("folder_tree")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                for (name, path) in self.browser.roots.clone() {
                    self.folder_row(ui, &path, &name, 0);
                }
            });
    }

    fn folder_row(&mut self, ui: &mut egui::Ui, path: &Path, name: &str, depth: usize) {
        let expanded = self.browser.expanded.contains(path);
        ui.horizontal(|ui| {
            ui.add_space(depth as f32 * 12.0);
            let arrow = if expanded { "v" } else { ">" };
            if ui
                .add(
                    egui::Button::new(RichText::new(arrow).color(theme::TEXT_DIM).monospace())
                        .frame(false),
                )
                .clicked()
            {
                if expanded {
                    self.browser.expanded.remove(path);
                } else {
                    self.browser.expanded.insert(path.to_path_buf());
                }
            }
            let selected = self.browser.selected_dir.as_deref() == Some(path);
            let response = ui.selectable_label(selected, name);
            if response.clicked() {
                self.browser.selected_dir = Some(path.to_path_buf());
                self.browser.selected_file = None;
                self.browser.refresh_records(&self.db, &mut self.worker);
            }
            response.context_menu(|ui| self.folder_menu(ui, path));
        });
        if expanded {
            for child in self.browser.children_of(path) {
                let child_name = crate::app::file_name(&child);
                self.folder_row(ui, &child, &child_name, depth + 1);
            }
        }
    }

    fn folder_menu(&mut self, ui: &mut egui::Ui, path: &Path) {
        let favorite = self.settings.favorite_folders.iter().any(|p| p == path);
        if ui
            .button(if favorite {
                "Remove from favourites"
            } else {
                "Add to favourites"
            })
            .clicked()
        {
            if favorite {
                self.settings.favorite_folders.retain(|p| p != path);
            } else {
                self.settings.favorite_folders.push(path.to_owned());
            }
            let favorites = self.settings.favorite_folders.clone();
            self.browser.set_favorites(&favorites);
            self.settings.save();
            ui.close();
        }
        if ui.button("Analyse folder (with sub-folders)").clicked() {
            self.analyze(audio_files_recursive(path), false);
            ui.close();
        }
        if ui.button("Re-analyse folder").clicked() {
            self.analyze(audio_files(path), true);
            ui.close();
        }
        if ui.button("Add folder to automix").clicked() {
            self.automix.queue.extend(audio_files(path));
            ui.close();
        }
        if ui.button("Add folder to sidelist").clicked() {
            for file in audio_files(path) {
                if !self.lists.sidelist.contains(&file) {
                    self.lists.sidelist.push(file);
                }
            }
            ui.close();
        }
    }

    pub(crate) fn file_list(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let search = ui
                .add(
                    egui::TextEdit::singleline(&mut self.browser.search)
                        .hint_text("Search…  (bpm>120 key~8A genre=house)")
                        .desired_width(320.0),
                )
                .on_hover_text(
                    "Words must all match. Filters: bpm>120 bpm<128 key=8A key~8A (compatible) \
                     genre=… artist=… year>=2010 length<300 plays>0",
                );
            if search.changed() {
                self.browser.query = Query::parse(&self.browser.search);
            }
            let dir = self
                .browser
                .selected_dir
                .as_ref()
                .map(|d| d.display().to_string())
                .unwrap_or_default();
            ui.label(
                RichText::new(format!("{} files · {dir}", self.browser.files.len()))
                    .size(11.0)
                    .color(theme::TEXT_DIM),
            );
        });
        ui.add_space(4.0);

        let reference = self.reference_key();
        let visible = self.browser.visible(reference);

        // Header with sortable columns.
        let width = ui.available_width();
        let total: f32 = Column::ALL.iter().map(|c| c.weight()).sum();
        let mut edges = vec![0.0];
        for c in Column::ALL {
            edges.push(edges.last().unwrap() + c.weight() / total * width);
        }
        let (header_rect, _) = ui.allocate_exact_size(vec2(width, ROW_H), Sense::hover());
        ui.painter()
            .rect_filled(header_rect, 2.0, theme::PANEL_LIGHT);
        for (i, column) in Column::ALL.into_iter().enumerate() {
            let cell = Rect::from_x_y_ranges(
                header_rect.left() + edges[i]..=header_rect.left() + edges[i + 1],
                header_rect.y_range(),
            );
            let response = ui.interact(cell, egui::Id::unique(("col", i)), Sense::click());
            let (sorted, ascending) = self.browser.sort;
            let mut label = column.name().to_owned();
            if sorted == column {
                label.push_str(if ascending { " ^" } else { " v" });
            }
            ui.painter().text(
                pos2(cell.left() + 6.0, cell.center().y),
                Align2::LEFT_CENTER,
                label,
                FontId::proportional(12.0),
                if response.hovered() {
                    theme::TEXT
                } else {
                    theme::TEXT_DIM
                },
            );
            if response.clicked() {
                self.browser.sort = if sorted == column {
                    (column, !ascending)
                } else {
                    (column, true)
                };
            }
        }

        if self.browser.files.is_empty() {
            ui.add_space(12.0);
            ui.label(
                RichText::new("No audio files in this folder. Pick another one on the left.")
                    .color(theme::TEXT_DIM),
            );
            return;
        }

        let loaded: Vec<Option<PathBuf>> = self
            .decks
            .iter()
            .map(|d| d.path().map(Path::to_owned))
            .collect();
        let mut action: Option<(PathBuf, TrackAction)> = None;
        let notation = self.settings.key_notation;
        let list_names: Vec<String> = self
            .lists
            .playlists
            .iter()
            .map(|l| l.name.clone())
            .collect();

        ui.spacing_mut().item_spacing.y = 0.0;
        egui::ScrollArea::vertical()
            .id_salt("file_list")
            .auto_shrink([false, false])
            .show_rows(ui, ROW_H, visible.len(), |ui, range| {
                for row in range {
                    let file = &self.browser.files[visible[row]];
                    let (rect, response) = ui.allocate_exact_size(
                        vec2(ui.available_width(), ROW_H),
                        Sense::click_and_drag(),
                    );
                    let selected = self.browser.selected_file.as_ref() == Some(&file.path);
                    let fill = if selected {
                        theme::ACCENT.gamma_multiply(0.3)
                    } else if response.hovered() {
                        theme::PANEL_LIGHT.gamma_multiply(1.3)
                    } else if row % 2 == 0 {
                        theme::PANEL
                    } else {
                        Color32::from_rgb(30, 32, 38)
                    };
                    ui.painter().rect_filled(rect, 0.0, fill);

                    let deck_color = loaded
                        .iter()
                        .position(|p| p.as_ref() == Some(&file.path))
                        .map(|d| theme::DECK_COLORS[d]);
                    let key = file.key();
                    let key_text = key.map_or(String::new(), |k| match notation {
                        crate::settings::KeyNotation::Camelot => k.camelot(),
                        crate::settings::KeyNotation::Musical => k.name(),
                    });
                    let played = file.play_count > 0;
                    for (i, column) in Column::ALL.into_iter().enumerate() {
                        let cell = Rect::from_x_y_ranges(
                            rect.left() + edges[i] + 6.0..=rect.left() + edges[i + 1] - 4.0,
                            rect.y_range(),
                        );
                        if column == Column::Match {
                            if let Some(c) = match_color(key, reference) {
                                ui.painter().circle_filled(cell.center(), 4.0, c);
                            }
                            continue;
                        }
                        let text = match column {
                            Column::Title => file.title.clone(),
                            Column::Artist => file.artist.clone(),
                            Column::Bpm => file.bpm.map_or(String::new(), |b| format!("{b:.1}")),
                            Column::Key => key_text.clone(),
                            Column::Length => {
                                file.duration_secs.map_or(String::new(), format_length)
                            }
                            Column::Genre => file.genre.clone(),
                            Column::Year => file.year.map_or(String::new(), |y| y.to_string()),
                            Column::Plays => {
                                if played {
                                    file.play_count.to_string()
                                } else {
                                    String::new()
                                }
                            }
                            Column::Match => unreachable!(),
                        };
                        let color = match column {
                            Column::Title => deck_color.unwrap_or(if played {
                                theme::TEXT.gamma_multiply(0.75)
                            } else {
                                theme::TEXT
                            }),
                            _ => theme::TEXT_DIM,
                        };
                        ui.painter_at(cell).text(
                            pos2(cell.left(), cell.center().y),
                            Align2::LEFT_CENTER,
                            text,
                            FontId::proportional(13.0),
                            color,
                        );
                    }

                    if response.clicked() {
                        self.browser.selected_file = Some(file.path.clone());
                    }
                    if response.double_clicked() {
                        action = Some((file.path.clone(), TrackAction::Load(None)));
                    }
                    if response.drag_started() {
                        response.dnd_set_drag_payload(DraggedTrack(file.path.clone()));
                    }
                    let path = file.path.clone();
                    response.context_menu(|ui| {
                        if let Some(a) = track_menu(ui, &list_names) {
                            action = Some((path.clone(), a));
                            ui.close();
                        }
                    });
                }
            });

        if egui::DragAndDrop::has_payload_of_type::<DraggedTrack>(ui.ctx()) {
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        }
        if let Some((path, action)) = action {
            let ctx = ui.ctx().clone();
            self.track_action(path, action, &ctx);
        }
    }

    pub(crate) fn track_action(&mut self, path: PathBuf, action: TrackAction, ctx: &egui::Context) {
        match action {
            TrackAction::Load(Some(deck)) => self.load_file(deck, path, ctx),
            TrackAction::Load(None) => self.load_on_free_deck(path, ctx),
            TrackAction::Automix => self.automix.queue.push(path),
            TrackAction::Sidelist => {
                if !self.lists.sidelist.contains(&path) {
                    self.lists.sidelist.push(path);
                }
            }
            TrackAction::AddToList(i) => {
                if let Some(list) = self.lists.playlists.get_mut(i) {
                    list.add(&path);
                }
            }
            TrackAction::Analyze => self.analyze(vec![path], true),
            TrackAction::Sampler(slot) => {
                if self.settings.sampler_pads.len() <= slot {
                    self.settings.sampler_pads.resize(slot + 1, None);
                }
                self.settings.sampler_pads[slot] = Some(path.clone());
                self.settings.save();
                self.load_sample(slot, path, ctx);
            }
        }
    }
}

/// Right-click menu of a track. Returns what was picked.
pub fn track_menu(ui: &mut egui::Ui, lists: &[String]) -> Option<TrackAction> {
    let mut picked = None;
    for deck in 0..2 {
        if ui
            .button(format!("Load on deck {}", theme::DECK_NAMES[deck]))
            .clicked()
        {
            picked = Some(TrackAction::Load(Some(deck)));
        }
    }
    ui.separator();
    if ui.button("Add to automix").clicked() {
        picked = Some(TrackAction::Automix);
    }
    if ui.button("Add to sidelist").clicked() {
        picked = Some(TrackAction::Sidelist);
    }
    ui.menu_button("Add to list", |ui| {
        if lists.is_empty() {
            ui.label(RichText::new("No lists yet (create one in Lists)").color(theme::TEXT_DIM));
        }
        for (i, name) in lists.iter().enumerate() {
            if ui.button(name).clicked() {
                picked = Some(TrackAction::AddToList(i));
            }
        }
    });
    ui.menu_button("Put on sampler pad", |ui| {
        for slot in 0..ferrite_core::KIT_NAMES.len() {
            if ui.button(format!("Pad {}", slot + 1)).clicked() {
                picked = Some(TrackAction::Sampler(slot));
            }
        }
    });
    ui.separator();
    if ui.button("Analyse (BPM, key, gain)").clicked() {
        picked = Some(TrackAction::Analyze);
    }
    picked
}
