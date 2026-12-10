//! La ventana: pestañas Jugar y Versiones.

use std::path::{Path, PathBuf};
use std::process::Child;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, RichText};
use serde::{Deserialize, Serialize};

use crate::play::{self, Consola};
use crate::versions::{self, Version};

/// Lo que el launcher recuerda entre usos: `launcher.json` en la raíz.
#[derive(Serialize, Deserialize)]
struct Config {
    consola: Consola,
}

impl Default for Config {
    fn default() -> Self {
        Config { consola: Consola::SeriesS }
    }
}

#[derive(PartialEq, Eq, Clone, Copy)]
enum Tab {
    Jugar,
    Versiones,
}

pub struct App {
    root: PathBuf,
    config: Config,
    tab: Tab,
    versions: Vec<Version>,
    active_hash: Option<String>,
    messages: Vec<(bool, String)>,
    child: Option<Child>,
    running: bool,
    last_check: Instant,
    new_name: String,
    new_desc: String,
    confirm_delete: Option<PathBuf>,
}

fn config_path(root: &Path) -> PathBuf {
    root.join("launcher.json")
}

impl App {
    pub fn new(_cc: &eframe::CreationContext<'_>, root: PathBuf) -> Self {
        let config = std::fs::read_to_string(config_path(&root))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        let mut app = App {
            root,
            config,
            tab: Tab::Jugar,
            versions: Vec::new(),
            active_hash: None,
            messages: Vec::new(),
            child: None,
            running: play::larp_running(),
            last_check: Instant::now(),
            new_name: String::new(),
            new_desc: String::new(),
            confirm_delete: None,
        };
        if !app.root.join("bin").join("launch.ps1").is_file() {
            app.say(false, format!("No encuentro bin\\launch.ps1 en {}", app.root.display()));
        } else {
            for done in versions::import_loose(&app.root) {
                app.say(true, format!("Versiones: {done}"));
            }
        }
        app.refresh();
        app
    }

    fn say(&mut self, ok: bool, text: impl Into<String>) {
        self.messages.push((ok, text.into()));
        if self.messages.len() > 8 {
            self.messages.remove(0);
        }
    }

    fn refresh(&mut self) {
        self.versions = versions::list(&self.root);
        self.active_hash = versions::active_hash(&self.root);
    }

    fn save_config(&mut self) {
        if let Ok(json) = serde_json::to_string_pretty(&self.config) {
            if let Err(e) = std::fs::write(config_path(&self.root), json) {
                self.say(false, format!("No pude guardar launcher.json: {e}"));
            }
        }
    }

    fn active_version(&self) -> Option<&Version> {
        let hash = self.active_hash.as_ref()?;
        self.versions.iter().find(|v| &v.info.sha256 == hash)
    }

    /// Cada 2 s: si el juego sigue abierto.
    fn poll(&mut self) {
        if self.last_check.elapsed() < Duration::from_secs(2) {
            return;
        }
        self.last_check = Instant::now();
        if let Some(child) = &mut self.child {
            if let Ok(Some(_)) = child.try_wait() {
                self.child = None;
            }
        }
        let was = self.running;
        self.running = self.child.is_some() || play::larp_running();
        if was && !self.running {
            self.say(true, "La partida terminó.");
        }
    }

    fn ui_jugar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(8.0);
        let active = self.active_version().map(|v| v.info.nombre.clone());
        ui.horizontal(|ui| {
            ui.label("Versión activa:");
            match active {
                Some(n) => ui.label(RichText::new(n).strong()),
                None => ui.label(RichText::new("sin guardar (ve a Versiones)").italics()),
            };
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label("Consola:");
            let before = self.config.consola;
            ui.selectable_value(&mut self.config.consola, Consola::SeriesS, "Series S (recomendada para 8 GB)");
            ui.selectable_value(&mut self.config.consola, Consola::SeriesX, "Series X");
            if self.config.consola != before {
                self.save_config();
            }
        });
        ui.add_space(16.0);
        let label = if self.running { "El juego está abierto" } else { "▶  JUGAR" };
        let button = egui::Button::new(RichText::new(label).size(28.0).strong()).min_size(egui::vec2(260.0, 64.0));
        if ui.add_enabled(!self.running, button).clicked() {
            match play::start(&self.root, self.config.consola) {
                Ok(child) => {
                    self.child = Some(child);
                    self.running = true;
                    self.say(true, format!("Arrancando como {}. Los mensajes salen en la consola negra.", self.config.consola.nombre()));
                }
                Err(e) => self.say(false, format!("No se pudo arrancar: {e}")),
            }
        }
        ui.add_space(6.0);
        ui.label(
            RichText::new("Si la versión es nueva, primero prepara los efectos gráficos y el juego se abre y se cierra solo una vez.")
                .small()
                .weak(),
        );
        ui.add_space(16.0);
        ui.horizontal(|ui| {
            if ui.button("Abrir carpeta de logs").clicked() {
                play::open_folder(&self.root.join("logs"));
            }
            if ui.button("Abrir carpeta del juego").clicked() {
                play::open_folder(&self.root);
            }
        });
    }

    fn ui_versiones(&mut self, ui: &mut egui::Ui) {
        ui.add_space(8.0);
        ui.label("Cada versión es un larp.exe guardado. «Activar» la pone en bin\\larp.exe; la activa no se puede borrar.");
        ui.add_space(8.0);
        let mut activate: Option<Version> = None;
        let mut delete: Option<Version> = None;
        egui::ScrollArea::vertical().max_height(ui.available_height() - 120.0).show(ui, |ui| {
            egui::Grid::new("versiones").striped(true).num_columns(4).spacing([12.0, 6.0]).show(ui, |ui| {
                ui.strong("Nombre");
                ui.strong("Fecha");
                ui.strong("Descripción");
                ui.strong("");
                ui.end_row();
                for v in &self.versions {
                    let is_active = self.active_hash.as_deref() == Some(v.info.sha256.as_str());
                    if is_active {
                        ui.label(RichText::new(format!("● {}", v.info.nombre)).strong().color(Color32::LIGHT_GREEN));
                    } else {
                        ui.label(&v.info.nombre);
                    }
                    ui.label(&v.info.fecha);
                    ui.label(&v.info.descripcion).on_hover_text(format!("SHA-256: {}", v.info.sha256));
                    ui.horizontal(|ui| {
                        if is_active {
                            ui.label(RichText::new("activa").weak());
                        } else {
                            if ui.add_enabled(!self.running, egui::Button::new("Activar")).clicked() {
                                activate = Some(v.clone());
                            }
                            if self.confirm_delete.as_ref() == Some(&v.dir) {
                                if ui.button(RichText::new("¿Seguro? Borrar").color(Color32::LIGHT_RED)).clicked() {
                                    delete = Some(v.clone());
                                }
                            } else if ui.button("Borrar").clicked() {
                                self.confirm_delete = Some(v.dir.clone());
                            }
                        }
                    });
                    ui.end_row();
                }
            });
        });
        if let Some(v) = activate {
            match versions::activate(&self.root, &v) {
                Ok(()) => self.say(true, format!("Activada «{}». La próxima partida la usará.", v.info.nombre)),
                Err(e) => self.say(false, format!("No se pudo activar: {e}")),
            }
            self.refresh();
        }
        if let Some(v) = delete {
            self.confirm_delete = None;
            match versions::delete(&self.root, &v) {
                Ok(()) => self.say(true, format!("Borrada «{}».", v.info.nombre)),
                Err(e) => self.say(false, format!("No se pudo borrar: {e}")),
            }
            self.refresh();
        }

        ui.separator();
        if self.active_version().is_none() {
            ui.label("La versión activa no está guardada. Ponle nombre para guardarla:");
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.new_name).hint_text("Nombre").desired_width(220.0));
                ui.add(egui::TextEdit::singleline(&mut self.new_desc).hint_text("Qué lleva (opcional)").desired_width(320.0));
                if ui.button("Guardar").clicked() {
                    let (n, d) = (self.new_name.clone(), self.new_desc.clone());
                    match versions::save(&self.root, &versions::active_exe(&self.root), &n, &d, None) {
                        Ok(v) => self.say(true, format!("Guardada «{}».", v.info.nombre)),
                        Err(e) => self.say(false, e),
                    }
                    self.new_name.clear();
                    self.new_desc.clear();
                    self.refresh();
                }
            });
        } else {
            ui.horizontal(|ui| {
                if ui.button("Abrir carpeta de versiones").clicked() {
                    let _ = std::fs::create_dir_all(versions::versions_dir(&self.root));
                    play::open_folder(&versions::versions_dir(&self.root));
                }
                if ui.button("Recargar").clicked() {
                    self.refresh();
                }
            });
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.poll();
        ui.ctx().request_repaint_after(Duration::from_secs(1));

        egui::Panel::top("pestanas").show(ui, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.heading("Larp Launcher");
                ui.add_space(16.0);
                ui.selectable_value(&mut self.tab, Tab::Jugar, RichText::new("Jugar").size(16.0));
                ui.selectable_value(&mut self.tab, Tab::Versiones, RichText::new("Versiones").size(16.0));
            });
            ui.add_space(4.0);
        });
        egui::Panel::bottom("mensajes").show(ui, |ui| {
            ui.add_space(4.0);
            ui.label(RichText::new(self.root.display().to_string()).small().weak());
            for (ok, text) in self.messages.iter().rev().take(3) {
                let color = if *ok { Color32::GRAY } else { Color32::LIGHT_RED };
                ui.label(RichText::new(text).color(color));
            }
        });
        egui::CentralPanel::default().show(ui, |ui| match self.tab {
            Tab::Jugar => self.ui_jugar(ui),
            Tab::Versiones => self.ui_versiones(ui),
        });
    }
}
