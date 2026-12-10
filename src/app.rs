//! La ventana: menú lateral con los apartados Inicio, Versiones, Ajustes, Build y Diagnóstico.

use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, CornerRadius, Margin, RichText, Stroke};
use serde::{Deserialize, Serialize};

use crate::build;
use crate::diag::{self, Session};
use crate::play::{self, Consola};
use crate::settings::{self, GameSettings};
use crate::theme::{self, ACCENT, BAD, GOOD, LINE, MUTED, WARN};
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
enum Page {
    Inicio,
    Versiones,
    Ajustes,
    Build,
    Diagnostico,
}

const PAGES: &[(Page, &str, &str)] = &[
    (Page::Inicio, "🏠", "Inicio"),
    (Page::Versiones, "🗂", "Versiones"),
    (Page::Ajustes, "⚙", "Ajustes del juego"),
    (Page::Build, "🔧", "Build propia"),
    (Page::Diagnostico, "📊", "Diagnóstico"),
];

pub struct App {
    root: PathBuf,
    config: Config,
    page: Page,
    versions: Vec<Version>,
    active_hash: Option<String>,
    messages: Vec<(bool, String)>,
    child: Option<Child>,
    running: bool,
    last_check: Instant,
    new_name: String,
    new_desc: String,
    confirm_delete: Option<PathBuf>,
    settings: Option<Result<GameSettings, String>>,
    sessions: Option<Vec<Session>>,
    build: Option<build::Info>,
    build_rx: Option<mpsc::Receiver<build::Info>>,
}

fn config_path(root: &Path) -> PathBuf {
    root.join("launcher.json")
}

fn mb(v: Option<f64>) -> String {
    match v {
        Some(v) if v >= 1024.0 => format!("{:.1} GB", v / 1024.0),
        Some(v) => format!("{v:.0} MB"),
        None => "—".into(),
    }
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, root: PathBuf, page: Option<&str>) -> Self {
        theme::apply(&cc.egui_ctx);
        let config = std::fs::read_to_string(config_path(&root))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        let mut app = App {
            root,
            config,
            page: Page::Inicio,
            versions: Vec::new(),
            active_hash: None,
            messages: Vec::new(),
            child: None,
            running: play::larp_running(),
            last_check: Instant::now(),
            new_name: String::new(),
            new_desc: String::new(),
            confirm_delete: None,
            settings: None,
            sessions: None,
            build: None,
            build_rx: None,
        };
        if !app.root.join("bin").join("launch.ps1").is_file() {
            app.say(false, format!("No encuentro bin\\launch.ps1 en {}", app.root.display()));
        } else {
            for done in versions::import_loose(&app.root) {
                app.say(true, format!("Versiones: {done}"));
            }
        }
        app.refresh();
        let start = match page {
            Some("versiones") => Page::Versiones,
            Some("ajustes") => Page::Ajustes,
            Some("build") => Page::Build,
            Some("diagnostico") => Page::Diagnostico,
            _ => Page::Inicio,
        };
        app.open_page(start);
        app
    }

    fn say(&mut self, ok: bool, text: impl Into<String>) {
        self.messages.push((ok, text.into()));
        if self.messages.len() > 6 {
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

    fn sessions(&mut self) -> &Vec<Session> {
        if self.sessions.is_none() {
            self.sessions = Some(diag::sessions(&self.root));
        }
        self.sessions.as_ref().unwrap()
    }

    /// Cada 2 s: si el juego sigue abierto; y si llegó el estado de la build.
    fn poll(&mut self) {
        if let Some(rx) = &self.build_rx {
            if let Ok(info) = rx.try_recv() {
                if let Some(e) = &info.error {
                    self.messages.push((false, e.clone()));
                }
                self.build = Some(info);
                self.build_rx = None;
            }
        }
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
            self.say(true, "La partida terminó. Su resumen está en Diagnóstico.");
            self.sessions = None;
            self.settings = None;
            self.refresh();
        }
    }

    fn open_page(&mut self, page: Page) {
        self.page = page;
        match page {
            Page::Ajustes => self.settings = None,
            Page::Diagnostico => self.sessions = None,
            Page::Build if self.build.is_none() && self.build_rx.is_none() => self.build_rx = Some(build::read_async(false)),
            Page::Versiones => self.refresh(),
            _ => {}
        }
    }

    // ---------------------------------------------------------------- menú lateral

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(18.0);
        ui.horizontal(|ui| {
            ui.add_space(6.0);
            ui.label(RichText::new("LARP").size(30.0).strong().color(ACCENT));
            ui.label(RichText::new("launcher").size(16.0).color(MUTED));
        });
        ui.add_space(22.0);
        for &(page, icon, name) in PAGES {
            let selected = self.page == page;
            let text = RichText::new(format!("{icon}   {name}")).size(15.5).color(if selected { Color32::WHITE } else { MUTED });
            let button = egui::Button::new(text)
                .fill(if selected { theme::ACCENT_DIM } else { Color32::TRANSPARENT })
                .stroke(Stroke::NONE)
                .corner_radius(CornerRadius::same(10))
                .min_size(egui::vec2(ui.available_width(), 40.0));
            if ui.add(button).clicked() {
                self.open_page(page);
            }
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            ui.add_space(14.0);
            if self.running {
                theme::chip(ui, "● Juego abierto", GOOD);
            } else {
                theme::chip(ui, "○ Juego cerrado", MUTED);
            }
            ui.add_space(4.0);
            let name = self.active_version().map(|v| v.info.nombre.clone()).unwrap_or_else(|| "versión sin guardar".into());
            ui.label(RichText::new(name).size(12.5).color(MUTED));
            ui.label(RichText::new("Versión activa").size(11.5).color(MUTED).strong());
        });
    }

    // ---------------------------------------------------------------- Inicio

    fn page_inicio(&mut self, ui: &mut egui::Ui) {
        theme::title(ui, "Inicio", "Elige consola y a jugar.");
        theme::card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new("VERSIÓN ACTIVA").size(12.0).color(MUTED).strong());
                    let name = self.active_version().map(|v| v.info.nombre.clone()).unwrap_or_else(|| "Sin guardar".into());
                    ui.label(RichText::new(name).size(20.0).strong());
                    if let Some(v) = self.active_version() {
                        ui.label(RichText::new(&v.info.descripcion).color(MUTED));
                    }
                });
            });
            ui.add_space(14.0);
            ui.label(RichText::new("CONSOLA").size(12.0).color(MUTED).strong());
            ui.horizontal(|ui| {
                let before = self.config.consola;
                for (c, title, sub) in [
                    (Consola::SeriesS, "Series S", "Recomendada para 8 GB de VRAM"),
                    (Consola::SeriesX, "Series X", "Más detalle, más memoria"),
                ] {
                    let selected = self.config.consola == c;
                    let frame = egui::Frame::new()
                        .fill(if selected { theme::ACCENT_DIM } else { theme::CARD_HI })
                        .stroke(Stroke::new(1.5, if selected { ACCENT } else { LINE }))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(16, 10));
                    let r = frame
                        .show(ui, |ui| {
                            ui.set_width(200.0);
                            ui.label(RichText::new(title).size(16.0).strong());
                            ui.label(RichText::new(sub).size(12.5).color(MUTED));
                        })
                        .response
                        .interact(egui::Sense::click());
                    if r.clicked() {
                        self.config.consola = c;
                    }
                }
                if self.config.consola != before {
                    self.save_config();
                }
            });
            ui.add_space(18.0);
            let label = if self.running { "Juego abierto" } else { "▶   JUGAR" };
            let button = theme::primary(label, 24.0).min_size(egui::vec2(280.0, 60.0));
            if ui.add_enabled(!self.running, button).clicked() {
                match play::start(&self.root, self.config.consola) {
                    Ok(child) => {
                        self.child = Some(child);
                        self.running = true;
                        self.say(true, format!("Arrancando como {}. Los mensajes salen en la consola.", self.config.consola.nombre()));
                    }
                    Err(e) => self.say(false, format!("No se pudo arrancar: {e}")),
                }
            }
            ui.label(
                RichText::new("Con una versión nueva, primero se preparan los efectos gráficos: el juego se abre y se cierra solo una vez.")
                    .size(12.5)
                    .color(MUTED),
            );
        });
        ui.add_space(12.0);
        let last = self.sessions().first().cloned();
        theme::card(ui, |ui| {
            theme::section(ui, "Última partida");
            match last {
                Some(s) => {
                    ui.label(RichText::new(format!("{} · {:.0} min", s.fecha, s.minutos)).color(MUTED));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        theme::stat(ui, &format!("{:.0}", s.fps_media.unwrap_or(0.0)), "FPS de media", ACCENT);
                        ui.add_space(24.0);
                        let color = if s.tirones == 0 { GOOD } else if s.tirones < 10 { WARN } else { BAD };
                        theme::stat(ui, &s.tirones.to_string(), "tramos con tirones", color);
                        ui.add_space(24.0);
                        theme::stat(ui, &mb(s.ram_max_mb), "RAM máxima", MUTED);
                        ui.add_space(24.0);
                        theme::stat(ui, &mb(s.vram_max_mb), "VRAM máxima", MUTED);
                    });
                }
                None => {
                    ui.label(RichText::new("Todavía no hay partidas con log.").color(MUTED));
                }
            }
        });
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if ui.button("📁  Carpeta de logs").clicked() {
                play::open_folder(&self.root.join("logs"));
            }
            if ui.button("📁  Carpeta del juego").clicked() {
                play::open_folder(&self.root);
            }
        });
    }

    // ---------------------------------------------------------------- Versiones

    fn page_versiones(&mut self, ui: &mut egui::Ui) {
        theme::title(ui, "Versiones", "Cada versión es un larp.exe guardado. Activa una para jugar con ella; la anterior se guarda sola.");
        let mut activate: Option<Version> = None;
        let mut delete: Option<Version> = None;
        let versions = self.versions.clone();
        for v in &versions {
            let is_active = self.active_hash.as_deref() == Some(v.info.sha256.as_str());
            egui::Frame::new()
                .fill(theme::CARD)
                .stroke(Stroke::new(if is_active { 1.5 } else { 1.0 }, if is_active { GOOD } else { LINE }))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::same(14))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(&v.info.nombre).size(16.5).strong());
                                if is_active {
                                    theme::chip(ui, "ACTIVA", GOOD);
                                }
                            });
                            ui.label(RichText::new(&v.info.fecha).size(12.5).color(MUTED));
                            if !v.info.descripcion.is_empty() {
                                ui.label(RichText::new(&v.info.descripcion).color(MUTED));
                            }
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if !is_active {
                                if self.confirm_delete.as_ref() == Some(&v.dir) {
                                    if ui.button(RichText::new("¿Seguro? Borrar").color(BAD)).clicked() {
                                        delete = Some(v.clone());
                                    }
                                } else if ui.button("🗑").on_hover_text("Borrar esta versión").clicked() {
                                    self.confirm_delete = Some(v.dir.clone());
                                }
                                let b = theme::primary("Activar", 15.0);
                                if ui.add_enabled(!self.running, b).on_disabled_hover_text("Cierra el juego primero").clicked() {
                                    activate = Some(v.clone());
                                }
                            }
                        });
                    });
                })
                .response
                .on_hover_text(format!("SHA-256: {}", v.info.sha256));
            ui.add_space(8.0);
        }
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
        if self.active_version().is_none() {
            theme::card(ui, |ui| {
                theme::section(ui, "La versión activa no está guardada");
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.new_name).hint_text("Nombre").desired_width(200.0));
                    ui.add(egui::TextEdit::singleline(&mut self.new_desc).hint_text("Qué lleva (opcional)").desired_width(300.0));
                    if ui.add(theme::primary("Guardar", 15.0)).clicked() {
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
            });
        }
        ui.add_space(4.0);
        if ui.button("📁  Carpeta de versiones").clicked() {
            let _ = std::fs::create_dir_all(versions::versions_dir(&self.root));
            play::open_folder(&versions::versions_dir(&self.root));
        }
    }

    // ---------------------------------------------------------------- Ajustes

    fn page_ajustes(&mut self, ui: &mut egui::Ui) {
        theme::title(ui, "Ajustes del juego", "Se aplican la próxima vez que arranques. También puedes cambiarlos dentro del juego con F10.");
        if self.settings.is_none() {
            self.settings = Some(GameSettings::load(&self.root));
        }
        let running = self.running;
        let mut message = None;
        match self.settings.as_mut().unwrap() {
            Err(e) => {
                ui.label(RichText::new(e.as_str()).color(BAD));
            }
            Ok(s) => {
                if running {
                    theme::card(ui, |ui| {
                        ui.label(RichText::new("⚠  El juego está abierto: ciérralo para guardar (si no, el juego podría pisar los cambios).").color(WARN));
                    });
                    ui.add_space(8.0);
                }
                theme::card(ui, |ui| {
                    theme::section(ui, "Perfiles rápidos");
                    ui.horizontal_wrapped(|ui| {
                        for (name, desc, values) in settings::PRESETS {
                            if ui.button(RichText::new(*name).strong()).on_hover_text(*desc).clicked() {
                                s.apply_preset(values);
                            }
                        }
                    });
                    ui.label(RichText::new("Un perfil cambia los valores de abajo; luego pulsa Guardar.").size(12.5).color(MUTED));
                });
                ui.add_space(10.0);
                theme::card(ui, |ui| {
                    theme::section(ui, "Imagen y rendimiento");
                    ui.add_space(6.0);
                    egui::Grid::new("ajustes").num_columns(2).spacing([24.0, 14.0]).show(ui, |ui| {
                        for (i, c) in settings::CHOICES.iter().enumerate() {
                            if !c.in_options && s.game.is_none() {
                                continue;
                            }
                            ui.vertical(|ui| {
                                ui.set_min_width(420.0);
                                ui.set_max_width(420.0);
                                ui.label(RichText::new(c.label).strong());
                                ui.label(RichText::new(c.help).size(12.0).color(MUTED));
                            });
                            let current = s.values[i].clone();
                            let shown = c.options.iter().find(|(v, _)| *v == current).map(|(_, l)| l.to_string()).unwrap_or(current.clone());
                            egui::ComboBox::from_id_salt(c.key).selected_text(shown).width(230.0).show_ui(ui, |ui| {
                                for (value, label) in c.options {
                                    ui.selectable_value(&mut s.values[i], value.to_string(), *label);
                                }
                            });
                            ui.end_row();
                        }
                    });
                });
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    let dirty = s.dirty();
                    if ui.add_enabled(dirty && !running, theme::primary("💾  Guardar", 16.0)).clicked() {
                        message = Some(match s.save() {
                            Ok(()) => (true, "Ajustes guardados. Se usarán en la próxima partida.".to_string()),
                            Err(e) => (false, e),
                        });
                    }
                    if dirty {
                        ui.label(RichText::new("Hay cambios sin guardar").color(WARN));
                    } else {
                        ui.label(RichText::new("Todo guardado").color(MUTED));
                    }
                });
            }
        }
        if let Some((ok, text)) = message {
            self.say(ok, text);
            if ok {
                self.settings = None;
            }
        }
    }

    // ---------------------------------------------------------------- Build

    fn page_build(&mut self, ui: &mut egui::Ui) {
        theme::title(ui, "Build propia", "Tu versión del emulador: lo último oficial más nuestros cambios, compilado en tu PC.");
        let loading = self.build_rx.is_some();
        theme::card(ui, |ui| {
            match &self.build {
                None => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Leyendo el estado del código…");
                    });
                }
                Some(info) => {
                    ui.horizontal(|ui| {
                        theme::stat(ui, &info.head, "mi-version", ACCENT);
                        ui.add_space(30.0);
                        let color = if info.behind == 0 { GOOD } else { WARN };
                        theme::stat(ui, &info.behind.to_string(), "arreglos oficiales nuevos", color);
                        ui.add_space(30.0);
                        theme::stat(ui, &info.main, "último oficial conocido", MUTED);
                    });
                }
            }
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(!loading, egui::Button::new("🔄  Buscar novedades")).clicked() {
                    self.build_rx = Some(build::read_async(true));
                }
                if loading {
                    ui.spinner();
                }
                let b = theme::primary("⬇  Actualizar y compilar", 15.0);
                if ui.add_enabled(!self.running, b).on_disabled_hover_text("Cierra el juego primero").clicked() {
                    match build::start_update(&self.root) {
                        Ok(()) => self.messages.push((true, "Actualizando en la consola. Al terminar, la versión nueva aparece en Versiones.".into())),
                        Err(e) => self.messages.push((false, e)),
                    }
                }
            });
            ui.label(
                RichText::new("Descarga lo oficial, le pone encima nuestros cambios, compila, pasa los tests y lo instala. Si algo falla, no toca tu versión.")
                    .size(12.5)
                    .color(MUTED),
            );
        });
        ui.add_space(10.0);
        theme::card(ui, |ui| {
            theme::section(ui, "Nuestros cambios");
            ui.label(RichText::new("Lo que lleva tu versión encima de la oficial, del más nuevo al más antiguo.").size(12.5).color(MUTED));
            ui.add_space(6.0);
            match &self.build {
                Some(info) if !info.ours.is_empty() => {
                    for (hash, title) in &info.ours {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(hash).monospace().color(ACCENT));
                            ui.label(title);
                        });
                    }
                }
                Some(_) => {
                    ui.label(RichText::new("Ninguno: es igual que la oficial.").color(MUTED));
                }
                None => {}
            }
        });
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if ui.button("📁  Carpeta del código").clicked() {
                play::open_folder(Path::new(build::REPO));
            }
            if ui.button("📄  Log de la última actualización").clicked() {
                let _ = std::process::Command::new("notepad").arg(self.root.join("logs").join("actualizar.log")).spawn();
            }
        });
    }

    // ---------------------------------------------------------------- Diagnóstico

    fn page_diagnostico(&mut self, ui: &mut egui::Ui) {
        theme::title(ui, "Diagnóstico", "Cómo fue cada partida, según su log. Para comparar versiones y ajustes.");
        let sessions = self.sessions().clone();
        if sessions.is_empty() {
            theme::card(ui, |ui| {
                ui.label(RichText::new("Todavía no hay partidas de más de un minuto con log.").color(MUTED));
            });
            return;
        }
        theme::card(ui, |ui| {
            egui::Grid::new("partidas").striped(true).num_columns(8).spacing([18.0, 8.0]).show(ui, |ui| {
                for h in ["Fecha", "Min", "FPS media", "FPS peor", "Peor fotograma", "Tirones", "RAM máx", "VRAM máx"] {
                    ui.label(RichText::new(h).size(12.5).color(MUTED).strong());
                }
                ui.end_row();
                for s in &sessions {
                    ui.label(&s.fecha).on_hover_text(format!("{}\ncommit {}", s.file.display(), s.commit));
                    ui.label(format!("{:.0}", s.minutos));
                    ui.label(RichText::new(format!("{:.1}", s.fps_media.unwrap_or(0.0))).strong().color(ACCENT));
                    ui.label(format!("{:.0}", s.fps_peor.unwrap_or(0.0)));
                    let worst = s.frame_peor_ms.unwrap_or(0.0);
                    let color = if worst < 50.0 { GOOD } else if worst < 150.0 { WARN } else { BAD };
                    ui.label(RichText::new(format!("{worst:.0} ms")).color(color));
                    let color = if s.tirones == 0 { GOOD } else if s.tirones < 10 { WARN } else { BAD };
                    ui.label(RichText::new(s.tirones.to_string()).color(color));
                    ui.label(mb(s.ram_max_mb));
                    ui.label(format!("{} / {}", mb(s.vram_max_mb), mb(s.vram_presupuesto_mb)));
                    ui.end_row();
                }
            });
        });
        ui.add_space(8.0);
        ui.label(
            RichText::new(
                "«Tirones» cuenta los tramos de 5 s con algún fotograma de más de 100 ms. «FPS peor» es el peor tramo de 5 s. \
                 Se guardan las últimas 10 partidas.",
            )
            .size(12.5)
            .color(MUTED),
        );
        ui.add_space(8.0);
        if ui.button("🔄  Recargar").clicked() {
            self.sessions = None;
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.poll();
        ui.ctx().request_repaint_after(Duration::from_secs(1));

        egui::Panel::left("menu")
            .exact_size(220.0)
            .resizable(false)
            .frame(egui::Frame::new().fill(theme::SIDEBAR).inner_margin(Margin::symmetric(12, 0)))
            .show(ui, |ui| self.sidebar(ui));

        egui::Panel::bottom("mensajes")
            .frame(egui::Frame::new().fill(theme::BG).inner_margin(Margin::symmetric(24, 8)))
            .show(ui, |ui| {
                if let Some((ok, text)) = self.messages.last() {
                    ui.label(RichText::new(text).color(if *ok { MUTED } else { BAD }));
                } else {
                    ui.label(RichText::new(self.root.display().to_string()).size(12.0).color(MUTED));
                }
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::BG).inner_margin(Margin::symmetric(28, 20)))
            .show(ui, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| match self.page {
                    Page::Inicio => self.page_inicio(ui),
                    Page::Versiones => self.page_versiones(ui),
                    Page::Ajustes => self.page_ajustes(ui),
                    Page::Build => self.page_build(ui),
                    Page::Diagnostico => self.page_diagnostico(ui),
                });
            });
    }
}
