#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod fileinfo;

use eframe::egui;
use fileinfo::{collect_files, format_thousands, read_entry, Entry};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

/// Nachrichten vom Hintergrund-Thread an die GUI.
enum Msg {
    Total(usize),
    Entry(Box<Entry>),
    Failed,
    Finished,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SortKey {
    Name,
    Version,
    Size,
}

struct App {
    paths_label: String,
    entries: Vec<Entry>,
    selected: Option<usize>,
    status: String,
    total: usize,
    done: usize,
    errors: usize,
    scanning: bool,
    sort: SortKey,
    sort_desc: bool,
    rx: Option<Receiver<(u64, Msg)>>,
    cancel: Arc<AtomicBool>,
    generation: u64,
}

impl App {
    fn new() -> Self {
        Self {
            paths_label: String::new(),
            entries: Vec::new(),
            selected: None,
            status: "Bereit".into(),
            total: 0,
            done: 0,
            errors: 0,
            scanning: false,
            sort: SortKey::Name,
            sort_desc: false,
            rx: None,
            cancel: Arc::new(AtomicBool::new(false)),
            generation: 0,
        }
    }

    fn reset(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        self.generation += 1;
        self.rx = None;
        self.paths_label.clear();
        self.entries.clear();
        self.selected = None;
        self.total = 0;
        self.done = 0;
        self.errors = 0;
        self.scanning = false;
        self.status = "Bereit".into();
    }

    fn start_scan(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        self.reset();
        if paths.is_empty() {
            return;
        }
        self.paths_label = paths
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join("; ");
        self.status = "Suche Dateien...".into();
        self.scanning = true;

        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel = cancel.clone();
        let generation = self.generation;
        let (tx, rx) = channel();
        self.rx = Some(rx);
        let ctx = ctx.clone();

        std::thread::spawn(move || {
            let send = |m: Msg| {
                // Fehler = GUI beendet bzw. zurückgesetzt, dann ist das Ergebnis egal.
                let _ = tx.send((generation, m));
                ctx.request_repaint();
            };
            let files = collect_files(&paths);
            send(Msg::Total(files.len()));
            for f in files {
                if cancel.load(Ordering::Relaxed) {
                    return;
                }
                match read_entry(&f) {
                    Ok(e) => send(Msg::Entry(Box::new(e))),
                    Err(_) => send(Msg::Failed),
                }
            }
            send(Msg::Finished);
        });
    }

    fn poll(&mut self) {
        let Some(rx) = &self.rx else { return };
        let mut finished = false;
        let mut added = false;
        while let Ok((generation, msg)) = rx.try_recv() {
            if generation != self.generation {
                continue;
            }
            match msg {
                Msg::Total(n) => {
                    self.total = n;
                    if n == 0 {
                        self.status = "Keine EXE/DLL-Dateien gefunden".into();
                        finished = true;
                    }
                }
                Msg::Entry(e) => {
                    self.entries.push(*e);
                    self.done += 1;
                    added = true;
                }
                Msg::Failed => {
                    self.errors += 1;
                    self.done += 1;
                }
                Msg::Finished => finished = true,
            }
        }
        if added {
            self.sort_entries();
            if self.selected.is_none() && !self.entries.is_empty() {
                self.selected = Some(0);
            }
        }
        if finished {
            self.scanning = false;
            self.rx = None;
            if self.total > 0 {
                self.status = format!("{} Dateien eingelesen", self.entries.len());
                if self.errors > 0 {
                    self.status += &format!(", {} Fehler", self.errors);
                }
            }
        } else if self.scanning && self.total > 0 {
            self.status = format!("Lese Dateien... {} / {}", self.done, self.total);
        }
    }

    fn sort_entries(&mut self) {
        let selected_path = self
            .selected
            .and_then(|i| self.entries.get(i))
            .map(|e| e.full_name.clone());
        match self.sort {
            SortKey::Name => self.entries.sort_by_key(|e| e.name.to_lowercase()),
            SortKey::Version => self
                .entries
                .sort_by(|a, b| a.file_version.cmp(&b.file_version)),
            SortKey::Size => self.entries.sort_by_key(|e| e.size),
        }
        if self.sort_desc {
            self.entries.reverse();
        }
        self.selected =
            selected_path.and_then(|p| self.entries.iter().position(|e| e.full_name == p));
    }

    fn header_button(&mut self, ui: &mut egui::Ui, label: &str, key: SortKey) {
        let arrow = match (self.sort == key, self.sort_desc) {
            (true, true) => " ▼",
            (true, false) => " ▲",
            _ => "",
        };
        let text = egui::RichText::new(format!("{label}{arrow}")).strong();
        if ui.add(egui::Button::new(text).frame(false)).clicked() {
            if self.sort == key {
                self.sort_desc = !self.sort_desc;
            } else {
                self.sort = key;
                self.sort_desc = false;
            }
            self.sort_entries();
        }
    }
}

fn copy_row(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.add_sized(
            [110.0, 20.0],
            egui::Label::new(egui::RichText::new(label).strong()),
        );
        let width = (ui.available_width() - 90.0).max(60.0);
        let mut text = value.to_owned();
        ui.add(egui::TextEdit::singleline(&mut text).desired_width(width));
        if ui.button("Kopieren").clicked() {
            ui.ctx().copy_text(value.to_owned());
        }
    });
}
impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll();

        // Drag & Drop (Dateien und Ordner)
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        if !dropped.is_empty() {
            self.start_scan(ctx, dropped);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let hovering = ctx.input(|i| !i.raw.hovered_files.is_empty());

        egui::Panel::top("top").show(ui, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label("Pfad:");
                let mut p = self.paths_label.clone();
                ui.add(
                    egui::TextEdit::singleline(&mut p)
                        .desired_width(ui.available_width() - 230.0)
                        .hint_text("Dateien oder Ordner hierher ziehen"),
                );
                if ui.button("Durchsuchen...").clicked() {
                    if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                        self.start_scan(&ctx, vec![dir]);
                    }
                }
                if ui.button("Zurücksetzen").clicked() {
                    self.reset();
                }
            });
            ui.add_space(6.0);
        });

        egui::Panel::bottom("status").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(&self.status);
                if self.scanning && self.total > 0 {
                    ui.add(
                        egui::ProgressBar::new(self.done as f32 / self.total as f32)
                            .desired_width(160.0),
                    );
                }
            });
        });

        egui::Panel::bottom("details")
            .resizable(false)
            .show(ui, |ui| {
                ui.add_space(6.0);
                ui.heading("Detailinformationen");
                let d = self
                    .selected
                    .and_then(|i| self.entries.get(i))
                    .cloned()
                    .unwrap_or_default();
                copy_row(ui, "FullName:", &d.full_name);
                copy_row(ui, "FileVersion:", &d.file_version);
                copy_row(ui, "ProductVersion:", &d.product_version);
                copy_row(ui, "FileSize:", &d.size_text());
                copy_row(ui, "MD5Hash:", &d.md5);
                copy_row(ui, "Date Modified:", &d.modified);
                ui.add_space(6.0);
            });

        egui::CentralPanel::default_margins().show(ui, |ui| {
            egui::ScrollArea::both()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let mut clicked = None;
                    egui::Grid::new("files")
                        .num_columns(3)
                        .min_col_width(150.0)
                        .striped(true)
                        .show(ui, |ui| {
                            self.header_button(ui, "Dateiname", SortKey::Name);
                            self.header_button(ui, "Dateiversion", SortKey::Version);
                            self.header_button(ui, "Größe (Bytes)", SortKey::Size);
                            ui.end_row();
                            for (i, e) in self.entries.iter().enumerate() {
                                if ui
                                    .selectable_label(self.selected == Some(i), &e.name)
                                    .clicked()
                                {
                                    clicked = Some(i);
                                }
                                ui.label(&e.file_version);
                                ui.label(format_thousands(e.size));
                                ui.end_row();
                            }
                        });
                    if clicked.is_some() {
                        self.selected = clicked;
                    }
                });
        });

        if hovering {
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::unique("drop_overlay"),
            ));
            let rect = ctx.content_rect();
            painter.rect_filled(rect, 0.0, egui::Color32::from_black_alpha(160));
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Dateien oder Ordner hier ablegen",
                egui::FontId::proportional(24.0),
                egui::Color32::WHITE,
            );
        }
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([820.0, 600.0])
            .with_min_inner_size([620.0, 420.0])
            .with_drag_and_drop(true)
            .with_icon(egui::IconData {
                rgba: include_bytes!("../assets/icon_64.rgba").to_vec(),
                width: 64,
                height: 64,
            }),
        ..Default::default()
    };
    eframe::run_native(
        "InfoBox - Dateiinformationen",
        options,
        Box::new(|_cc| Ok(Box::new(App::new()))),
    )
}
