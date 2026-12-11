//! Las fuentes de otros autores en pantalla: tarjetas en Builds y la página de cada una.

use std::sync::mpsc;

use eframe::egui::{self, RichText};

use super::{App, Page};
use crate::externas::{self, Fuente, Msg, Rel, Tipo};
use crate::oficial;
use crate::theme::{self, ACCENT, BAD, GOOD, MUTED, WARN};

/// Una fuente y lo que se sabe de ella en esta sesión.
pub struct Ext {
    pub fuente: Fuente,
    rx: Option<mpsc::Receiver<Msg>>,
    pub rels: Option<Result<Vec<Rel>, String>>,
    pub progreso: Option<String>,
}

impl Ext {
    pub fn new(fuente: Fuente) -> Ext {
        Ext {
            fuente,
            rx: None,
            rels: None,
            progreso: None,
        }
    }
    fn ocupada(&self) -> bool {
        self.rx.is_some()
    }
}

/// Lo que pide un clic, hecho al acabar de pintar (no se puede tocar `self` mientras se pinta).
enum Accion {
    Web(String),
    Instalar(usize, Rel),
    Abrir(std::path::PathBuf),
    Ejecutar(std::path::PathBuf),
    Consultar(usize),
    Pagina(Page),
    Quitar(usize),
}

fn tamano(b: u64) -> String {
    if b >= 1 << 20 {
        format!("{:.1} MB", b as f64 / 1048576.0)
    } else if b > 0 {
        format!("{} KB", b.div_ceil(1024))
    } else {
        String::new()
    }
}

impl App {
    /// Las fuentes de serie y las que el usuario añadió con un enlace.
    pub(super) fn ext_nuevas(propias: &[Fuente]) -> Vec<Ext> {
        externas::predefinidas()
            .into_iter()
            .chain(propias.iter().cloned())
            .map(Ext::new)
            .collect()
    }

    /// Consulta las versiones de las fuentes que aún no se han consultado en esta sesión.
    pub(super) fn ext_consultar_faltan(&mut self) {
        for i in 0..self.ext.len() {
            if self.ext[i].rels.is_none() && !self.ext[i].ocupada() {
                self.ext_consultar(i);
            }
        }
    }

    pub(super) fn ext_consultar(&mut self, i: usize) {
        let (tx, rx) = mpsc::channel();
        self.ext[i].rx = Some(rx);
        self.ext[i].progreso = Some("Consultando…".into());
        externas::consultar(self.ext[i].fuente.clone(), tx);
    }

    fn ext_instalar(&mut self, i: usize, r: Rel) {
        let (tx, rx) = mpsc::channel();
        self.ext[i].rx = Some(rx);
        self.ext[i].progreso = Some("Empezando…".into());
        externas::instalar_async(self.root.clone(), self.ext[i].fuente.clone(), r, tx);
    }

    /// Recoge lo que dicen los hilos de consulta e instalación.
    pub(super) fn poll_externas(&mut self) {
        for i in 0..self.ext.len() {
            let mut msgs = Vec::new();
            if let Some(rx) = &self.ext[i].rx {
                while let Ok(m) = rx.try_recv() {
                    msgs.push(m);
                }
            }
            for m in msgs {
                let nombre = self.ext[i].fuente.nombre.clone();
                match m {
                    Msg::Lista(r) => {
                        if let Err(e) = &r {
                            self.say(false, format!("{nombre}: {e}"));
                        }
                        self.ext[i].rels = Some(r);
                        self.ext[i].rx = None;
                        self.ext[i].progreso = None;
                    }
                    Msg::Progreso(t) => self.ext[i].progreso = Some(t),
                    Msg::Hecho(r) => {
                        self.ext[i].rx = None;
                        self.ext[i].progreso = None;
                        match r {
                            Ok(t) => {
                                self.say(true, t);
                                self.refresh();
                            }
                            Err(e) => {
                                self.say(false, format!("{nombre}: no se pudo instalar: {e}"))
                            }
                        }
                    }
                }
            }
        }
    }

    fn ext_instalada(&self, i: usize, tag: &str) -> bool {
        let f = &self.ext[i].fuente;
        match f.tipo {
            Tipo::Exe => {
                let m = externas::marca(f, tag);
                self.versions
                    .iter()
                    .any(|v| v.info.externa.as_deref() == Some(m.as_str()))
            }
            Tipo::Paquete => externas::carpeta_paquete(&self.root, f, tag)
                .join("paquete.json")
                .is_file(),
        }
    }

    /// La primera versión con algo instalable, y si ya está instalada.
    fn ext_ultima(&self, i: usize) -> Option<(Rel, bool)> {
        let Some(Ok(rels)) = &self.ext[i].rels else {
            return None;
        };
        let r = rels
            .iter()
            .find(|r| r.instalable(self.ext[i].fuente.tipo).is_some())?;
        Some((r.clone(), self.ext_instalada(i, &r.tag)))
    }

    fn ext_hay_instalada(&self, i: usize) -> bool {
        let Some(Ok(rels)) = &self.ext[i].rels else {
            return false;
        };
        rels.iter().any(|r| self.ext_instalada(i, &r.tag))
    }

    /// Cuántas fuentes tienen una versión nueva que instalar (para el aviso del menú).
    pub(super) fn ext_nuevas_cuenta(&self) -> usize {
        (0..self.ext.len())
            .filter(|&i| {
                self.ext_hay_instalada(i) && matches!(self.ext_ultima(i), Some((_, false)))
            })
            .count()
    }

    fn ext_aplicar(&mut self, a: Option<Accion>) {
        match a {
            Some(Accion::Web(u)) => oficial::open_url(&u),
            Some(Accion::Instalar(i, r)) => self.ext_instalar(i, r),
            Some(Accion::Abrir(p)) => {
                let _ = std::process::Command::new("explorer.exe").arg(p).spawn();
            }
            Some(Accion::Ejecutar(p)) => {
                let _ = std::process::Command::new(&p)
                    .current_dir(p.parent().unwrap_or(std::path::Path::new(".")))
                    .spawn();
            }
            Some(Accion::Consultar(i)) => {
                if !self.ext[i].ocupada() {
                    self.ext_consultar(i);
                }
            }
            Some(Accion::Pagina(p)) => self.open_page(p),
            Some(Accion::Quitar(i)) => {
                let id = self.ext[i].fuente.id.clone();
                self.config.externas_propias.retain(|f| f.id != id);
                self.save_config();
                self.ext = Self::ext_nuevas(&self.config.externas_propias);
                self.open_page(Page::Versiones);
            }
            None => {}
        }
    }

    // ------------------------------------------------------------------ tarjetas en Builds

    /// «Otras fuentes»: cada una con su estado, el botón de GitHub y el de instalar o actualizar.
    pub(super) fn ext_tarjetas(&mut self, ui: &mut egui::Ui) {
        self.ext_consultar_faltan();
        let mut accion: Option<Accion> = None;
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Otras fuentes (de otros autores)")
                    .size(15.0)
                    .strong(),
            );
            if ui
                .button("↻  Buscar versiones nuevas")
                .on_hover_text("Consulta de nuevo las páginas de todas las fuentes")
                .clicked()
            {
                for i in 0..self.ext.len() {
                    if !self.ext[i].ocupada() {
                        self.ext_consultar(i);
                    }
                }
            }
            if ui.button("➕  Añadir enlace").clicked() {
                self.ext_form = !self.ext_form;
            }
        });
        ui.label(
            RichText::new(
                "Proyectos que no son los nuestros. Nada se instala solo: cada descarga la pides tú con un clic, \
y se comprueba su huella cuando el autor la publica.",
            )
            .size(12.5)
            .color(MUTED),
        );
        ui.add_space(6.0);
        if self.ext_form {
            self.ext_formulario(ui);
        }
        let n = self.ext.len();
        for i in 0..n {
            let (f, progreso, ocupada) = {
                let e = &self.ext[i];
                (e.fuente.clone(), e.progreso.clone(), e.ocupada())
            };
            let ultima = self.ext_ultima(i);
            let hay = self.ext_hay_instalada(i);
            let error = match &self.ext[i].rels {
                Some(Err(e)) => Some(e.clone()),
                _ => None,
            };
            let consultada = self.ext[i].rels.is_some();
            theme::card(ui, |ui| {
                ui.horizontal(|ui| {
                    let l = ui.link(RichText::new(&f.nombre).size(15.0).strong());
                    if l.clicked() {
                        accion = Some(Accion::Pagina(Page::Externa(i)));
                    }
                    theme::chip(
                        ui,
                        if f.tipo == Tipo::Exe {
                            "BUILD"
                        } else {
                            "PAQUETE"
                        },
                        ACCENT,
                    );
                    match &ultima {
                        Some((_, true)) => theme::chip(ui, "AL DÍA", GOOD),
                        Some((_, false)) if hay => theme::chip(ui, "NUEVA VERSIÓN", WARN),
                        _ => {}
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Ver versiones  →").clicked() {
                            accion = Some(Accion::Pagina(Page::Externa(i)));
                        }
                        if let Some((r, instalada)) = &ultima {
                            let (txt, puede) = if *instalada {
                                ("✔  Instalada".to_string(), false)
                            } else if hay {
                                (format!("⬆  Actualizar a {}", r.tag), true)
                            } else {
                                (format!("⬇  Instalar {}", r.tag), true)
                            };
                            let b = ui.add_enabled(
                                puede && !ocupada,
                                egui::Button::new(RichText::new(txt).strong()),
                            );
                            if b.clicked() {
                                accion = Some(Accion::Instalar(i, r.clone()));
                            }
                        }
                        if ui.button("🌐  GitHub").on_hover_text(&f.web).clicked() {
                            accion = Some(Accion::Web(f.web.clone()));
                        }
                    });
                });
                let linea = if let Some(p) = &progreso {
                    format!("⏳ {p}")
                } else if let Some(e) = &error {
                    format!("⚠ {e}")
                } else if let Some((r, _)) = &ultima {
                    let a = r.instalable(f.tipo);
                    format!(
                        "Última: {} · {}{}",
                        r.tag,
                        r.fecha,
                        a.map(|a| format!(" · {} ({})", a.nombre, tamano(a.bytes)))
                            .unwrap_or_default()
                    )
                } else if consultada {
                    "Ninguna de sus últimas versiones trae un archivo que se pueda instalar.".into()
                } else {
                    "Consultando…".into()
                };
                let color = if error.is_some() {
                    BAD
                } else if progreso.is_some() {
                    WARN
                } else {
                    MUTED
                };
                ui.label(RichText::new(linea).size(12.5).color(color));
                ui.label(RichText::new(&f.nota).size(12.5).color(MUTED));
            });
            ui.add_space(6.0);
        }
        self.ext_aplicar(accion);
    }

    fn ext_formulario(&mut self, ui: &mut egui::Ui) {
        theme::card(ui, |ui| {
            ui.label(
                RichText::new("ENLACE DEL PROYECTO")
                    .size(12.0)
                    .color(MUTED)
                    .strong(),
            );
            ui.add(
                egui::TextEdit::singleline(&mut self.ext_enlace)
                    .hint_text("https://github.com/dueño/proyecto  ·  o la página de un Gitea")
                    .desired_width(ui.available_width()),
            );
            ui.checkbox(
                &mut self.ext_exe_suelto,
                "Publica un larp.exe suelto (se guarda como build). Si publica un zip, déjalo sin marcar.",
            );
            ui.horizontal(|ui| {
                if ui.add(theme::primary("Añadir", 14.0)).clicked() {
                    match externas::desde_enlace(&self.ext_enlace, self.ext_exe_suelto) {
                        Ok(f) => {
                            let existe = self.ext.iter().any(|e| e.fuente.id == f.id);
                            if existe {
                                self.say(false, "Ese proyecto ya está en la lista.");
                            } else {
                                self.config.externas_propias.push(f);
                                self.save_config();
                                self.ext = Self::ext_nuevas(&self.config.externas_propias);
                                self.ext_enlace.clear();
                                self.ext_form = false;
                                self.ext_consultar_faltan();
                            }
                        }
                        Err(e) => self.say(false, format!("Enlace no válido: {e}")),
                    }
                }
                if ui.button("Cancelar").clicked() {
                    self.ext_form = false;
                }
            });
        });
        ui.add_space(6.0);
    }

    // ------------------------------------------------------------------ página de una fuente

    pub(super) fn page_externa(&mut self, ui: &mut egui::Ui, i: usize) {
        self.volver_builds(ui);
        if i >= self.ext.len() {
            self.page = Page::Versiones;
            return;
        }
        self.ext_consultar_faltan();
        let f = self.ext[i].fuente.clone();
        theme::title(ui, &f.nombre, &f.nota);
        let mut accion: Option<Accion> = None;
        let progreso = self.ext[i].progreso.clone();
        let ocupada = self.ext[i].ocupada();

        theme::card(ui, |ui| {
            ui.horizontal(|ui| {
                theme::chip(ui, "DE OTRO AUTOR", WARN);
                ui.label(
                    RichText::new(if f.tipo == Tipo::Exe {
                        "Se guarda como build en Builds y se activa como las demás."
                    } else {
                        "Se instala aparte, en su propia carpeta: no toca tu larp.exe, tus partidas ni tu caché."
                    })
                    .size(12.5)
                    .color(MUTED),
                );
            });
            ui.label(
                RichText::new(
                    "No lo hemos revisado. Instálalo solo si te fías de su autor; se descarga de su propio servidor y se \
comprueba contra su archivo de huellas si lo publica.",
                )
                .size(12.5)
                .color(MUTED),
            );
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.button("🌐  GitHub").on_hover_text(&f.web).clicked() {
                    accion = Some(Accion::Web(f.web.clone()));
                }
                if ui.button("Todas las versiones en la web").clicked() {
                    accion = Some(Accion::Web(format!("{}/releases", f.web)));
                }
                if ui
                    .add_enabled(!ocupada, egui::Button::new("↻  Buscar versiones nuevas"))
                    .clicked()
                {
                    accion = Some(Accion::Consultar(i));
                }
                if f.propia && ui.button("🗑  Quitar de la lista").clicked() {
                    accion = Some(Accion::Quitar(i));
                }
            });
            if let Some(p) = &progreso {
                ui.label(RichText::new(format!("⏳ {p}")).size(12.5).color(WARN));
            }
        });
        ui.add_space(10.0);

        match self.ext[i].rels.clone() {
            None => {
                ui.label(RichText::new("Consultando sus versiones…").color(MUTED));
            }
            Some(Err(e)) => {
                ui.label(RichText::new(format!("⚠ {e}")).color(BAD));
            }
            Some(Ok(rels)) if rels.is_empty() => {
                ui.label(RichText::new("Todavía no ha publicado ninguna versión.").color(MUTED));
            }
            Some(Ok(rels)) => {
                theme::section(ui, "VERSIONES");
                ui.add_space(4.0);
                for r in &rels {
                    let instalada = self.ext_instalada(i, &r.tag);
                    let archivo = r.instalable(f.tipo).cloned();
                    theme::card(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&r.tag).strong().size(14.5));
                            if r.prueba {
                                theme::chip(ui, "PRUEBA", WARN);
                            }
                            if instalada {
                                theme::chip(ui, "INSTALADA", GOOD);
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.button("Notas en la web").clicked() {
                                        accion = Some(Accion::Web(r.pagina.clone()));
                                    }
                                    match (&archivo, instalada) {
                                        (Some(_), false) => {
                                            if ui
                                                .add_enabled(
                                                    !ocupada,
                                                    egui::Button::new(
                                                        RichText::new("⬇  Instalar").strong(),
                                                    ),
                                                )
                                                .clicked()
                                            {
                                                accion = Some(Accion::Instalar(i, r.clone()));
                                            }
                                        }
                                        (_, true) if f.tipo == Tipo::Exe => {
                                            if ui.button("Verla en Builds").clicked() {
                                                accion = Some(Accion::Pagina(Page::Versiones));
                                            }
                                        }
                                        (_, true) => {
                                            let c = externas::carpeta_paquete(
                                                &self.root, &f, &r.tag,
                                            );
                                            if ui.button("📁  Abrir carpeta").clicked() {
                                                accion = Some(Accion::Abrir(c.clone()));
                                            }
                                            for p in externas::programas(&c).into_iter().take(3) {
                                                let n = p
                                                    .file_name()
                                                    .map(|n| n.to_string_lossy().to_string())
                                                    .unwrap_or_default();
                                                if ui
                                                    .button(format!("▶  {n}"))
                                                    .on_hover_text(
                                                        "Abre el programa de este paquete (es del autor, no nuestro)",
                                                    )
                                                    .clicked()
                                                {
                                                    accion = Some(Accion::Ejecutar(p));
                                                }
                                            }
                                        }
                                        (None, false) => {}
                                    }
                                },
                            );
                        });
                        ui.label(
                            RichText::new(format!(
                                "{} · {}",
                                r.fecha,
                                match &archivo {
                                    Some(a) => format!("{} ({})", a.nombre, tamano(a.bytes)),
                                    None => "sin archivo instalable en esta versión".into(),
                                }
                            ))
                            .size(12.5)
                            .color(MUTED),
                        );
                        if r.nombre != r.tag {
                            ui.label(RichText::new(&r.nombre).size(12.5).color(MUTED));
                        }
                        if archivo.is_some() && r.huellas().is_none() {
                            ui.label(
                                RichText::new(
                                    "Sin archivo de huellas: no se podrá verificar la descarga.",
                                )
                                .size(12.0)
                                .color(WARN),
                            );
                        }
                    });
                    ui.add_space(6.0);
                }
            }
        }
        self.ext_aplicar(accion);
    }
}
