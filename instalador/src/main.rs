//! LarpLauncher-Setup.exe: instala el Larp Launcher y, si hace falta, una carpeta Larp completa.
//!
//! Sin argumentos abre el asistente. `--desinstalar` abre el de desinstalar (lo usa Windows desde
//! «Aplicaciones instaladas»). Para pruebas, sin ventana: `--auto --destino=DIR --juego=DIR` (o
//! `--existente=DIR`; `--desinstalar=DIR [--todo]` para quitarlo), `--sin-registrar` (ni accesos ni entrada de Windows) y `--log=ARCHIVO`.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[path = "../../src/oficial.rs"]
#[allow(dead_code)]
mod oficial;
#[path = "../../src/play.rs"]
#[allow(dead_code)]
mod play;
#[path = "../../src/theme.rs"]
#[allow(dead_code)]
mod theme;
#[path = "../../src/versions.rs"]
#[allow(dead_code)]
mod versions;

mod instalar;

use std::path::PathBuf;
use std::sync::mpsc;

use eframe::egui::{self, RichText};
use instalar::{Modo, Msg, Plan};
use theme::{ACCENT, BAD, GOOD, MUTED, WARN};

fn arg(name: &str) -> Option<String> {
    std::env::args().find_map(|a| a.strip_prefix(&format!("--{name}=")).map(String::from))
}

fn flag(name: &str) -> bool {
    std::env::args().any(|a| a == format!("--{name}"))
}

/// Sin ventana: instala según los argumentos y escribe el progreso en `--log`.
fn auto() -> i32 {
    if let Some(d) = arg("desinstalar") {
        let r = instalar::desinstalar(std::path::Path::new(&d), flag("todo"));
        if let Some(l) = arg("log") {
            let _ = std::fs::write(
                l,
                match &r {
                    Ok(()) => "OK    desinstalado\n".to_string(),
                    Err(e) => format!("ERROR {e}\n"),
                },
            );
        }
        return if r.is_ok() { 0 } else { 1 };
    }
    let modo = match (arg("existente"), arg("destino"), arg("juego")) {
        (Some(e), _, _) => Modo::Existente { destino: e.into() },
        (None, Some(d), Some(j)) => Modo::Nueva {
            destino: d.into(),
            juego: j.into(),
        },
        _ => return 2,
    };
    let plan = Plan {
        modo,
        escritorio: !flag("sin-escritorio"),
        registrar: !flag("sin-registrar"),
    };
    let log = arg("log").map(PathBuf::from);
    let (tx, rx) = mpsc::channel();
    let h = std::thread::spawn(move || {
        let r = instalar::instalar(&plan, &tx);
        let _ = tx.send(Msg::Fin(r));
    });
    let mut out = String::new();
    let mut code = 1;
    for m in rx {
        match m {
            Msg::Paso(t) => out.push_str(&format!("PASO  {t}\n")),
            Msg::Aviso(t) => out.push_str(&format!("AVISO {t}\n")),
            Msg::Fin(Ok(p)) => {
                out.push_str(&format!("OK    {}\n", p.display()));
                code = 0;
            }
            Msg::Fin(Err(e)) => out.push_str(&format!("ERROR {e}\n")),
        }
        if let Some(l) = &log {
            let _ = std::fs::write(l, &out);
        }
    }
    let _ = h.join();
    code
}

fn main() -> eframe::Result {
    if flag("auto") {
        std::process::exit(auto());
    }
    let desinstalar = flag("desinstalar");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(if desinstalar {
                "Desinstalar Larp Launcher"
            } else {
                "Instalar Larp Launcher"
            })
            .with_icon(std::sync::Arc::new(
                eframe::icon_data::from_png_bytes(include_bytes!("../../assets/icono-256.png"))
                    .unwrap_or_default(),
            ))
            .with_inner_size([780.0, 600.0])
            .with_resizable(false),
        ..Default::default()
    };
    eframe::run_native(
        "LarpLauncher-Setup",
        options,
        Box::new(move |cc| {
            theme::apply(&cc.egui_ctx);
            Ok(Box::new(Setup::new(desinstalar)))
        }),
    )
}

enum Pantalla {
    Config,
    Instalando,
    Listo(PathBuf),
    Fallo(String),
    Desinstalar,
    Desinstalado,
}

struct Setup {
    pantalla: Pantalla,
    detectadas: Vec<PathBuf>,
    usar_existente: bool,
    existente: String,
    destino: String,
    juego: String,
    escritorio: bool,
    rx: Option<mpsc::Receiver<Msg>>,
    pasos: Vec<(bool, String)>,
    borrar_todo: bool,
    error: Option<String>,
}

impl Setup {
    fn new(desinstalar: bool) -> Self {
        let detectadas = instalar::detectar();
        // El juego de la carpeta Larp que ya hubiera, para no tener que buscarlo.
        let juego = detectadas
            .iter()
            .find_map(|d| std::fs::read_to_string(d.join("game-dir.txt")).ok())
            .map(|t| t.trim().trim_start_matches('\u{feff}').to_string())
            .unwrap_or_default();
        let instalado = instalar::instalado_en();
        Setup {
            pantalla: if desinstalar {
                Pantalla::Desinstalar
            } else {
                Pantalla::Config
            },
            usar_existente: !detectadas.is_empty(),
            existente: detectadas
                .first()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            destino: instalar::destino_por_defecto().display().to_string(),
            juego,
            escritorio: true,
            rx: None,
            pasos: Vec::new(),
            borrar_todo: false,
            error: None,
            detectadas: if desinstalar {
                instalado.into_iter().collect()
            } else {
                detectadas
            },
        }
    }

    fn plan(&self) -> Result<Plan, String> {
        let modo = if self.usar_existente {
            let d = PathBuf::from(self.existente.trim());
            if !instalar::es_larp(&d) {
                return Err(
                    "Esa carpeta no es una carpeta Larp (le falta bin\\launch.ps1).".into(),
                );
            }
            Modo::Existente { destino: d }
        } else {
            let d = PathBuf::from(self.destino.trim());
            let j = PathBuf::from(self.juego.trim());
            if self.destino.trim().is_empty() {
                return Err("Elige dónde instalar.".into());
            }
            if instalar::es_larp(&d) {
                return Err(
                    "Ahí ya hay una carpeta Larp: usa «Usar una carpeta Larp que ya tengo».".into(),
                );
            }
            if !instalar::es_juego(&j) {
                return Err(
                    "En la carpeta del juego tiene que estar game_scarlett_master.exe.".into(),
                );
            }
            Modo::Nueva {
                destino: d,
                juego: j,
            }
        };
        Ok(Plan {
            modo,
            escritorio: self.escritorio,
            registrar: true,
        })
    }

    fn empezar(&mut self, plan: Plan) {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let r = instalar::instalar(&plan, &tx);
            let _ = tx.send(Msg::Fin(r));
        });
        self.rx = Some(rx);
        self.pasos.clear();
        self.pantalla = Pantalla::Instalando;
    }

    fn poll(&mut self) {
        let Some(rx) = &self.rx else { return };
        let mut fin = None;
        while let Ok(m) = rx.try_recv() {
            match m {
                Msg::Paso(t) => self.pasos.push((true, t)),
                Msg::Aviso(t) => self.pasos.push((false, t)),
                Msg::Fin(r) => fin = Some(r),
            }
        }
        if let Some(r) = fin {
            self.rx = None;
            self.pantalla = match r {
                Ok(p) => Pantalla::Listo(p),
                Err(e) => Pantalla::Fallo(e),
            };
        }
    }

    fn campo(ui: &mut egui::Ui, valor: &mut String, carpeta: bool, titulo: &str) {
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(valor).desired_width(ui.available_width() - 120.0));
            if carpeta && ui.button("📂  Elegir…").clicked() {
                if let Some(d) = rfd::FileDialog::new().set_title(titulo).pick_folder() {
                    *valor = d.display().to_string();
                }
            }
        });
    }

    fn config(&mut self, ui: &mut egui::Ui) {
        theme::title(
            ui,
            "Instalar Larp Launcher",
            &format!(
                "Versión {} · el launcher, tus builds y todo lo necesario para jugar.",
                instalar::VERSION
            ),
        );
        theme::card(ui, |ui| {
            ui.radio_value(
                &mut self.usar_existente,
                false,
                RichText::new("Instalación nueva").strong(),
            );
            ui.label(
                RichText::new("Descarga lo último oficial completo y nuestra build, comprueba sus huellas y deja todo listo. Unos 150 MB de descarga.")
                    .size(12.5)
                    .color(MUTED),
            );
            if !self.usar_existente {
                ui.add_space(6.0);
                ui.label(
                    RichText::new("CARPETA DONDE INSTALAR")
                        .size(12.0)
                        .color(MUTED)
                        .strong(),
                );
                Self::campo(ui, &mut self.destino, true, "Dónde instalar Larp");
                ui.label(
                    RichText::new("CARPETA DEL JUEGO (la que tiene game_scarlett_master.exe)")
                        .size(12.0)
                        .color(MUTED)
                        .strong(),
                );
                Self::campo(ui, &mut self.juego, true, "La carpeta del juego");
                let ok = instalar::es_juego(std::path::Path::new(self.juego.trim()));
                if !self.juego.trim().is_empty() {
                    ui.label(
                        RichText::new(if ok {
                            "✔ Juego encontrado"
                        } else {
                            "✖ Ahí no está game_scarlett_master.exe"
                        })
                        .size(12.5)
                        .color(if ok { GOOD } else { BAD }),
                    );
                }
            }
            ui.add_space(10.0);
            ui.radio_value(
                &mut self.usar_existente,
                true,
                RichText::new("Usar una carpeta Larp que ya tengo").strong(),
            );
            ui.label(RichText::new("Solo pone el launcher en ella: tus builds, partidas, ajustes y caché siguen igual.").size(12.5).color(MUTED));
            if self.usar_existente {
                ui.add_space(6.0);
                for d in self.detectadas.clone() {
                    let s = d.display().to_string();
                    ui.radio_value(&mut self.existente, s.clone(), format!("Encontrada: {s}"));
                }
                Self::campo(ui, &mut self.existente, true, "Tu carpeta Larp");
            }
        });
        ui.add_space(10.0);
        ui.checkbox(
            &mut self.escritorio,
            "Crear un acceso directo en el escritorio (siempre se crea en el menú Inicio)",
        );
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if ui
                .add(theme::primary("Instalar", 18.0).min_size(egui::vec2(180.0, 44.0)))
                .clicked()
            {
                match self.plan() {
                    Ok(p) => {
                        self.error = None;
                        self.empezar(p);
                    }
                    Err(e) => self.error = Some(e),
                }
            }
            if let Some(e) = &self.error {
                ui.label(RichText::new(e).color(BAD));
            }
        });
        ui.add_space(6.0);
        ui.label(
            RichText::new("Se instala solo para tu usuario: no pide permisos de administrador.")
                .size(12.0)
                .color(MUTED),
        );
    }

    fn pasos(&self, ui: &mut egui::Ui) {
        theme::card(ui, |ui| {
            for (ok, t) in &self.pasos {
                ui.label(
                    RichText::new(format!("{} {t}", if *ok { "•" } else { "⚠" })).color(if *ok {
                        egui::Color32::WHITE
                    } else {
                        WARN
                    }),
                );
            }
        });
    }
}

impl eframe::App for Setup {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.poll();
        if self.rx.is_some() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(200));
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin::symmetric(28, 20)))
            .show(ui, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| match &self.pantalla {
                    Pantalla::Config => self.config(ui),
                    Pantalla::Instalando => {
                        theme::title(ui, "Instalando…", "No cierres esta ventana. La descarga puede tardar unos minutos.");
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(RichText::new(self.pasos.iter().rev().find(|p| p.0).map(|p| p.1.as_str()).unwrap_or("Empezando…")).color(ACCENT));
                        });
                        ui.add_space(8.0);
                        self.pasos(ui);
                    }
                    Pantalla::Listo(dest) => {
                        let dest = dest.clone();
                        theme::title(ui, "¡Listo!", "El Larp Launcher está instalado.");
                        self.pasos(ui);
                        ui.add_space(8.0);
                        theme::card(ui, |ui| {
                            ui.label(RichText::new(format!("Carpeta: {}", dest.display())).strong());
                            ui.label(
                                RichText::new("Lo tienes en el menú Inicio como «Larp Launcher». Para quitarlo: Configuración → Aplicaciones instaladas → Larp Launcher.")
                                    .size(12.5)
                                    .color(MUTED),
                            );
                            ui.label(
                                RichText::new("La primera partida con una build nueva prepara antes los efectos gráficos: el juego se abre y se cierra solo una vez.")
                                    .size(12.5)
                                    .color(MUTED),
                            );
                        });
                        ui.add_space(10.0);
                        if ui.add(theme::primary("▶  Abrir el launcher", 18.0).min_size(egui::vec2(240.0, 44.0))).clicked() {
                            let _ = std::process::Command::new(dest.join("LarpLauncher.exe")).current_dir(&dest).spawn();
                            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    }
                    Pantalla::Fallo(e) => {
                        let e = e.clone();
                        theme::title(ui, "No se pudo instalar", "No se ha cambiado nada que ya funcionara.");
                        self.pasos(ui);
                        ui.add_space(8.0);
                        ui.label(RichText::new(e).color(BAD));
                        ui.add_space(10.0);
                        if ui.button("Volver").clicked() {
                            self.pantalla = Pantalla::Config;
                        }
                    }
                    Pantalla::Desinstalar => {
                        theme::title(ui, "Desinstalar Larp Launcher", "Quita el launcher, sus accesos directos y su entrada en Windows.");
                        let dest = self.detectadas.first().cloned();
                        theme::card(ui, |ui| {
                            match &dest {
                                Some(d) => {
                                    ui.label(RichText::new(format!("Carpeta: {}", d.display())).strong());
                                }
                                None => {
                                    ui.label(RichText::new("No encuentro dónde está instalado.").color(BAD));
                                }
                            }
                            ui.add_space(6.0);
                            ui.label("Por defecto se quedan tus partidas, ajustes, builds y caché, por si vuelves a instalarlo.");
                            ui.add_space(6.0);
                            ui.checkbox(&mut self.borrar_todo, RichText::new("Borrar también la carpeta Larp entera (partidas, copias de seguridad, builds y caché)").color(WARN));
                        });
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            if let Some(d) = dest {
                                if ui.add(theme::primary("Desinstalar", 17.0).min_size(egui::vec2(180.0, 42.0))).clicked() {
                                    match instalar::desinstalar(&d, self.borrar_todo) {
                                        Ok(()) => self.pantalla = Pantalla::Desinstalado,
                                        Err(e) => self.error = Some(e),
                                    }
                                }
                            }
                            if ui.button("Cancelar").clicked() {
                                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                            }
                            if let Some(e) = &self.error {
                                ui.label(RichText::new(e).color(BAD));
                            }
                        });
                    }
                    Pantalla::Desinstalado => {
                        theme::title(ui, "Desinstalado", "El Larp Launcher se ha quitado.");
                        if ui.add(theme::primary("Cerrar", 16.0)).clicked() {
                            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    }
                });
            });
    }
}
