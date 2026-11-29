//! Music browser: folder tree on the left, files of the selected folder in
//! the middle. Tracks can be dragged onto a deck, double-clicked, or loaded
//! from the right-click menu.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use eframe::egui::{self, Align2, Color32, CursorIcon, FontId, Rect, RichText, Sense, pos2, vec2};
use ferrite_core::{artist_and_title, is_supported};

use crate::app::{DraggedTrack, FerriteApp};
use crate::theme;

const ROW_H: f32 = 22.0;

pub struct FileEntry {
    pub path: PathBuf,
    pub artist: String,
    pub title: String,
    pub format: String,
    pub size_mb: f64,
    /// Lower-cased "artist title" for searching.
    search_key: String,
}

pub struct Browser {
    roots: Vec<(String, PathBuf)>,
    expanded: HashSet<PathBuf>,
    children: HashMap<PathBuf, Vec<PathBuf>>,
    selected_dir: Option<PathBuf>,
    files: Vec<FileEntry>,
    search: String,
    selected_file: Option<PathBuf>,
}

impl Browser {
    pub fn new() -> Self {
        let mut browser = Self {
            roots: default_roots(),
            expanded: HashSet::new(),
            children: HashMap::new(),
            selected_dir: None,
            files: Vec::new(),
            search: String::new(),
            selected_file: None,
        };
        if let Some((_, music)) = browser.roots.first().cloned() {
            browser.select_dir(music);
        }
        browser
    }

    fn select_dir(&mut self, dir: PathBuf) {
        self.files = list_audio_files(&dir);
        self.selected_dir = Some(dir);
        self.selected_file = None;
    }

    fn children_of(&mut self, dir: &Path) -> Vec<PathBuf> {
        self.children
            .entry(dir.to_path_buf())
            .or_insert_with(|| list_subdirs(dir))
            .clone()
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

fn list_audio_files(dir: &Path) -> Vec<FileEntry> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<FileEntry> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.path())
        .filter(|p| is_supported(p))
        .map(|path| {
            let (artist, title) = artist_and_title(&path);
            let artist = artist.unwrap_or_default();
            let format = path
                .extension()
                .map(|e| e.to_string_lossy().to_uppercase())
                .unwrap_or_default();
            let size_mb = std::fs::metadata(&path)
                .map(|m| m.len() as f64 / 1_048_576.0)
                .unwrap_or(0.0);
            let search_key = format!("{artist} {title}").to_lowercase();
            FileEntry {
                path,
                artist,
                title,
                format,
                size_mb,
                search_key,
            }
        })
        .collect();
    files.sort_by(|a, b| {
        (a.artist.to_lowercase(), a.title.to_lowercase())
            .cmp(&(b.artist.to_lowercase(), b.title.to_lowercase()))
    });
    files
}

impl FerriteApp {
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
            let arrow = if expanded { "▾" } else { "▸" };
            if ui
                .add(egui::Button::new(RichText::new(arrow).color(theme::TEXT_DIM)).frame(false))
                .clicked()
            {
                if expanded {
                    self.browser.expanded.remove(path);
                } else {
                    self.browser.expanded.insert(path.to_path_buf());
                }
            }
            let selected = self.browser.selected_dir.as_deref() == Some(path);
            if ui.selectable_label(selected, name).clicked() {
                self.browser.select_dir(path.to_path_buf());
            }
        });
        if expanded {
            for child in self.browser.children_of(path) {
                let child_name = child
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.folder_row(ui, &child, &child_name, depth + 1);
            }
        }
    }

    pub(crate) fn file_list(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label("🔍");
            ui.add(
                egui::TextEdit::singleline(&mut self.browser.search)
                    .hint_text("Search artist or title…")
                    .desired_width(260.0),
            );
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

        let needle = self.browser.search.to_lowercase();
        let visible: Vec<usize> = self
            .browser
            .files
            .iter()
            .enumerate()
            .filter(|(_, f)| needle.is_empty() || f.search_key.contains(&needle))
            .map(|(i, _)| i)
            .collect();

        // Column layout: title 42 %, artist 34 %, format 10 %, size 14 %.
        let width = ui.available_width();
        let columns = [0.0, 0.42, 0.76, 0.86, 1.0].map(|f| f * width);
        let header_rect = ui.allocate_exact_size(vec2(width, ROW_H), Sense::hover()).0;
        ui.painter()
            .rect_filled(header_rect, 2.0, theme::PANEL_LIGHT);
        for (i, name) in ["Title", "Artist", "Type", "Size"].iter().enumerate() {
            ui.painter().text(
                pos2(
                    header_rect.left() + columns[i] + 6.0,
                    header_rect.center().y,
                ),
                Align2::LEFT_CENTER,
                name,
                FontId::proportional(12.0),
                theme::TEXT_DIM,
            );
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
            .map(|d| d.track.as_ref().and_then(|t| t.path.clone()))
            .collect();
        let mut action: Option<(PathBuf, Option<usize>)> = None;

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
                    let text_color = deck_color.unwrap_or(theme::TEXT);
                    let cells = [
                        format!("♪ {}", file.title),
                        file.artist.clone(),
                        file.format.clone(),
                        format!("{:.1} MB", file.size_mb),
                    ];
                    for (i, text) in cells.iter().enumerate() {
                        let cell = Rect::from_x_y_ranges(
                            rect.left() + columns[i] + 6.0..=rect.left() + columns[i + 1] - 4.0,
                            rect.y_range(),
                        );
                        ui.painter_at(cell).text(
                            pos2(cell.left(), cell.center().y),
                            Align2::LEFT_CENTER,
                            text,
                            FontId::proportional(13.0),
                            if i == 0 { text_color } else { theme::TEXT_DIM },
                        );
                    }

                    if response.clicked() {
                        self.browser.selected_file = Some(file.path.clone());
                    }
                    if response.double_clicked() {
                        action = Some((file.path.clone(), None));
                    }
                    if response.drag_started() {
                        response.dnd_set_drag_payload(DraggedTrack(file.path.clone()));
                    }
                    response.context_menu(|ui| {
                        for deck in 0..2 {
                            if ui
                                .button(format!("Load on deck {}", theme::DECK_NAMES[deck]))
                                .clicked()
                            {
                                action = Some((file.path.clone(), Some(deck)));
                                ui.close();
                            }
                        }
                    });
                }
            });

        if egui::DragAndDrop::has_payload_of_type::<DraggedTrack>(ui.ctx()) {
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        }

        if let Some((path, deck)) = action {
            let ctx = ui.ctx().clone();
            match deck {
                Some(deck) => self.load_file(deck, path, &ctx),
                None => self.load_on_free_deck(path, &ctx),
            }
        }
    }
}
