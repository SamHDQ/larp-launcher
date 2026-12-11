//! La ventana: menú lateral con los apartados Inicio, Versiones, Ajustes, Build y Diagnóstico.

use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, CornerRadius, Margin, RichText, Stroke};
use serde::{Deserialize, Serialize};

use std::collections::HashMap;

use crate::almacen;
use crate::autoupdate;
use crate::build;
use crate::diag::{self, Session};
use crate::oficial::{self, Fuente, Release};
use crate::pc;
use crate::play::{self, Consola};
use crate::saves;
use crate::settings::{self, GameSettings};
use crate::theme::{self, ACCENT, BAD, GOOD, LINE, MUTED, WARN};
use crate::versions::{self, Version};

mod ext_ui;

/// Lo que el launcher recuerda entre usos: `launcher.json` en la raíz.
#[derive(Serialize, Deserialize)]
struct Config {
    consola: Consola,
    /// Instalar sola cada versión oficial nueva al abrir el launcher.
    #[serde(default = "si")]
    auto_oficial: bool,
    /// Lo mismo con nuestra build (el fork).
    #[serde(default = "si")]
    auto_mia: bool,
    /// Actualizar solo el propio launcher (SamHDQ/larp-launcher).
    #[serde(default = "si")]
    auto_launcher: bool,
    /// Carpetas elegidas en Ajustes generales (también las leen versions.rs y los scripts).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    carpeta_versiones: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    carpeta_cache: Option<String>,
    /// Fuentes de otros autores que el usuario añadió con un enlace.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    externas_propias: Vec<crate::externas::Fuente>,
}

/// Una fuente de versiones en GitHub y lo que se sabe de ella.
struct Canal {
    fuente: Fuente,
    rx: Option<mpsc::Receiver<oficial::Msg>>,
    /// Si la consulta en curso instalará la versión nueva que encuentre.
    instala: bool,
    latest: Option<Result<Release, String>>,
    progress: Option<String>,
}

impl Canal {
    fn new(fuente: Fuente) -> Self {
        Canal {
            fuente,
            rx: None,
            instala: false,
            latest: None,
            progress: None,
        }
    }
    fn titulo(&self) -> &'static str {
        match self.fuente {
            Fuente::Oficial => "Larp original",
            _ => "Nuestra build",
        }
    }
}

fn si() -> bool {
    true
}

impl Default for Config {
    fn default() -> Self {
        Config {
            consola: Consola::SeriesS,
            auto_oficial: true,
            auto_mia: true,
            auto_launcher: true,
            carpeta_versiones: None,
            carpeta_cache: None,
            externas_propias: Vec::new(),
        }
    }
}

#[derive(PartialEq, Eq, Clone, Copy)]
enum Page {
    Inicio,
    Notas,
    /// Una versión de la lista, por su lugar en `App::versions`.
    /// 0 = Larp original, 1 = Nuestra build.
    Canal(usize),
    Lanzar(usize),
    Anadir,
    Versiones,
    /// Una fuente de otros autores, por su lugar en `App::ext`.
    Externa(usize),
    Partidas,
    Mods,
    Carpetas,
    Ajustes,
    TuPc,
    Build,
    Diagnostico,
    General,
}

pub const LAUNCHER_VERSION: &str = "v0.9.0";

pub struct App {
    root: PathBuf,
    config: Config,
    page: Page,
    versions: Vec<Version>,
    active_hash: Option<String>,
    messages: Vec<(bool, String)>,
    child: Option<Child>,
    /// Cuándo se abrió la consola, si se ha visto larp.exe desde entonces y cuántas comprobaciones
    /// seguidas lleva sin él: la consola acaba en `pause`, así que sigue viva con el juego cerrado.
    child_desde: Instant,
    larp_visto: bool,
    sin_larp: u32,
    /// Primer clic en «Detener»: el segundo, antes de que pase el plazo, lo cierra.
    detener_desde: Option<Instant>,
    running: bool,
    last_check: Instant,
    new_name: String,
    new_desc: String,
    confirm_delete: Option<PathBuf>,
    settings: Option<Result<GameSettings, String>>,
    sessions: Option<Vec<Session>>,
    informes: Vec<PathBuf>,
    diag_sel: usize,
    /// `--scroll=N`: desplazamiento inicial (para capturas de páginas largas).
    scroll_inicial: Option<f32>,
    build: Option<build::Info>,
    build_rx: Option<mpsc::Receiver<build::Info>>,
    backups: Option<Vec<saves::Backup>>,
    /// Copias marcadas en Partidas, y si se está confirmando mandarlas a la papelera.
    sel_copias: std::collections::HashSet<PathBuf>,
    confirm_papelera: bool,
    confirm_restore: Option<PathBuf>,
    add_path: String,
    add_name: String,
    add_desc: String,
    editing: Option<PathBuf>,
    edit_name: String,
    edit_desc: String,
    canales: [Canal; 2],
    /// Fuentes de otros autores (Darner, VODKA…) y las que añadió el usuario.
    ext: Vec<ext_ui::Ext>,
    ext_form: bool,
    ext_enlace: String,
    ext_exe_suelto: bool,
    alm_caches: Vec<almacen::Cache>,
    alm_tamanos: HashMap<PathBuf, u64>,
    alm_rx: Option<mpsc::Receiver<almacen::Msg>>,
    /// Qué está haciendo el hilo de almacenamiento ahora.
    alm_ocupado: Option<String>,
    /// Botón que espera confirmación (por su clave).
    alm_confirm: Option<String>,
    /// El buscador de la página Builds.
    buscar_build: String,
    /// El buscador de Ajustes del juego.
    buscar_ajuste: String,
    /// Tu PC: la detección en curso y su resultado.
    pc_rx: Option<mpsc::Receiver<Result<pc::Pc, String>>>,
    pc: Option<Result<pc::Pc, String>>,
    /// Si el larp.exe activo (por su huella) conoce la multiplicación rápida.
    mul_soportada: Option<(String, bool, bool)>,
    /// La build elegida en Inicio (su carpeta); se activa al pulsar Jugar. `None`: la activa.
    elegida: Option<PathBuf>,
    /// La carpeta de versiones de antes, si el traslado falla.
    alm_revert_versiones: Option<Option<String>>,
    upd_rx: Option<mpsc::Receiver<autoupdate::Msg>>,
    upd_ultima: Option<Result<Release, String>>,
    upd_estado: Option<Result<String, String>>,
    /// Ya se puso la versión nueva: falta reiniciar.
    upd_listo: Option<String>,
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
            child_desde: Instant::now(),
            larp_visto: false,
            sin_larp: 0,
            detener_desde: None,
            running: play::larp_running(),
            last_check: Instant::now(),
            new_name: String::new(),
            new_desc: String::new(),
            confirm_delete: None,
            settings: None,
            sessions: None,
            informes: Vec::new(),
            diag_sel: 0,
            scroll_inicial: std::env::args()
                .find_map(|a| a.strip_prefix("--scroll=").and_then(|v| v.parse().ok())),
            build: None,
            build_rx: None,
            backups: None,
            confirm_restore: None,
            add_path: String::new(),
            add_name: String::new(),
            add_desc: String::new(),
            editing: None,
            edit_name: String::new(),
            edit_desc: String::new(),
            canales: [Canal::new(Fuente::Oficial), Canal::new(Fuente::Mia)],
            ext: Vec::new(),
            ext_form: false,
            ext_enlace: String::new(),
            ext_exe_suelto: false,
            alm_caches: Vec::new(),
            alm_tamanos: HashMap::new(),
            alm_rx: None,
            alm_ocupado: None,
            alm_confirm: None,
            buscar_build: String::new(),
            // `--buscar=texto` (para capturas): rellena el buscador de Ajustes del juego.
            pc_rx: None,
            mul_soportada: None,
            sel_copias: Default::default(),
            confirm_papelera: false,
            pc: None,
            buscar_ajuste: std::env::args()
                .find_map(|a| a.strip_prefix("--buscar=").map(String::from))
                .unwrap_or_default(),
            elegida: None,
            alm_revert_versiones: None,
            upd_rx: None,
            upd_ultima: None,
            upd_estado: None,
            upd_listo: None,
        };
        autoupdate::limpiar();
        app.upd_rx = Some(autoupdate::buscar(app.config.auto_launcher));
        if !app.root.join("bin").join("launch.ps1").is_file() {
            app.say(
                false,
                format!("No encuentro bin\\launch.ps1 en {}", app.root.display()),
            );
        } else {
            for done in versions::import_loose(&app.root) {
                app.say(true, format!("Versiones: {done}"));
            }
        }
        app.ext = App::ext_nuevas(&app.config.externas_propias);
        app.refresh();
        app.check_canal(0, app.config.auto_oficial);
        app.check_canal(1, app.config.auto_mia);
        let start = match page {
            Some("versiones") => Page::Versiones,
            Some("ajustes") => Page::Ajustes,
            Some("pc") => Page::TuPc,
            Some("build") => Page::Build,
            Some("diagnostico") => Page::Diagnostico,
            Some("notas") => Page::Notas,
            Some("anadir") => Page::Anadir,
            Some("oficial") => Page::Canal(0),
            Some("mia") => Page::Canal(1),
            Some("externa") => Page::Externa(0),
            Some("partidas") => Page::Partidas,
            Some("mods") => Page::Mods,
            Some("carpetas") => Page::Carpetas,
            Some("general") => Page::General,
            Some(p) if p.starts_with("lanzar") => Page::Lanzar(p[6..].parse().unwrap_or(0)),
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
            let list = diag::sessions(&self.root);
            // Cada vez que se leen, se reescriben los informes de logs\diagnostico\ (ULTIMO.md, la última).
            let versions = self.versions.clone();
            let version_of = |sha: &str| {
                versions
                    .iter()
                    .find(|v| v.info.sha256.eq_ignore_ascii_case(sha))
                    .map(|v| v.info.nombre.clone())
            };
            self.informes = diag::write_reports(&self.root, &list, &version_of);
            if self.diag_sel >= list.len() {
                self.diag_sel = 0;
            }
            self.sessions = Some(list);
        }
        self.sessions.as_ref().unwrap()
    }

    /// Cada 2 s: si el juego sigue abierto; y si llegó el estado de la build.
    fn poll(&mut self) {
        if let Some(rx) = &self.pc_rx
            && let Ok(r) = rx.try_recv()
        {
            self.pc = Some(r);
            self.pc_rx = None;
        }
        self.poll_general();
        self.poll_externas();
        if let Some(rx) = &self.build_rx {
            if let Ok(info) = rx.try_recv() {
                if let Some(e) = &info.error {
                    self.messages.push((false, e.clone()));
                }
                self.build = Some(info);
                self.build_rx = None;
            }
        }
        for i in 0..2 {
            let mut msgs = Vec::new();
            if let Some(rx) = &self.canales[i].rx {
                while let Ok(m) = rx.try_recv() {
                    msgs.push(m);
                }
            }
            for m in msgs {
                let titulo = self.canales[i].titulo();
                match m {
                    oficial::Msg::Latest(r) => {
                        if let Err(e) = &r {
                            self.say(false, format!("{titulo}: {e}"));
                        }
                        self.canales[i].latest = Some(r);
                        if !self.canales[i].instala || !self.canal_nueva(i) {
                            self.canales[i].rx = None;
                            self.canales[i].progress = None;
                        }
                    }
                    oficial::Msg::Progress(t) => self.canales[i].progress = Some(t),
                    oficial::Msg::Installed(r) => {
                        self.canales[i].rx = None;
                        self.canales[i].progress = None;
                        match r {
                            Ok(v) => self.say(
                                true,
                                format!("Instalada «{}». Está en Lanzar.", v.info.nombre),
                            ),
                            Err(e) => {
                                self.say(false, format!("{titulo}: no se pudo instalar: {e}"))
                            }
                        }
                        self.refresh();
                    }
                }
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
        let larp = play::larp_running();
        if larp {
            self.larp_visto = true;
            self.sin_larp = 0;
        } else {
            self.sin_larp += 1;
        }
        // Consola esperando una tecla tras cerrar el juego (unos 6 s sin larp.exe: entre preparar y
        // jugar launch.ps1 lo reabre enseguida), o que nunca llegó a abrirlo: ya no es el juego.
        let suelta = if self.larp_visto {
            self.sin_larp >= 3
        } else {
            self.child_desde.elapsed() > Duration::from_secs(180)
        };
        if !larp && suelta {
            self.child = None;
        }
        let was = self.running;
        self.running = self.child.is_some() || larp;
        if was && !self.running {
            self.say(true, "La partida terminó. Su resumen está en Diagnóstico.");
            self.sessions = None;
            self.settings = None;
            self.refresh();
        }
    }

    fn open_page(&mut self, page: Page) {
        self.page = page;
        self.confirm_delete = None;
        self.editing = None;
        match page {
            Page::Ajustes => self.settings = None,
            Page::Diagnostico => self.sessions = None,
            Page::Build | Page::Notas if self.build.is_none() && self.build_rx.is_none() => {
                self.build_rx = Some(build::read_async(false))
            }
            Page::Versiones | Page::Lanzar(_) => self.refresh(),
            Page::Externa(_) => self.ext_consultar_faltan(),
            Page::Partidas => self.backups = None,
            Page::General => {
                self.alm_confirm = None;
                if self.alm_tamanos.is_empty() {
                    self.medir();
                }
            }
            _ => {}
        }
    }

    // ---------------------------------------------------------------- menú lateral

    /// Una fila del menú: icono en su columna, texto recortado si no cabe y, a la derecha, una
    /// etiqueta opcional (🆕, ⏳, EN USO…). `alto` 32 para apartados, 28 para versiones.
    fn nav_row(
        ui: &mut egui::Ui,
        selected: bool,
        icon: &str,
        text: &str,
        badge: Option<(&str, Color32)>,
        alto: f32,
    ) -> egui::Response {
        let w = ui.available_width();
        let (rect, r) = ui.allocate_exact_size(egui::vec2(w, alto), egui::Sense::click());
        let r = r.on_hover_text(text);
        let p = ui.painter_at(rect);
        let hover = r.hovered() && !selected;
        if selected {
            p.rect(
                rect,
                CornerRadius::same(8),
                theme::ACCENT_DIM,
                Stroke::new(1.0, ACCENT),
                egui::StrokeKind::Inside,
            );
        } else if hover {
            p.rect_filled(rect, CornerRadius::same(8), theme::CARD);
        }
        let color = if selected {
            Color32::WHITE
        } else if hover {
            theme::TEXT
        } else {
            MUTED
        };
        let size = if alto >= 30.0 { 15.0 } else { 14.0 };
        let mut x = rect.left() + 10.0;
        if !icon.is_empty() {
            p.text(
                egui::pos2(x + 9.0, rect.center().y),
                egui::Align2::CENTER_CENTER,
                icon,
                egui::FontId::proportional(size),
                color,
            );
            x += 28.0;
        }
        let mut right = rect.right() - 8.0;
        if let Some((b, bc)) = badge {
            let g = p.layout_no_wrap(b.to_string(), egui::FontId::proportional(10.5), bc);
            let bw = g.size().x + 12.0;
            let br = egui::Rect::from_center_size(
                egui::pos2(right - bw / 2.0, rect.center().y),
                egui::vec2(bw, 17.0),
            );
            p.rect_filled(br, CornerRadius::same(8), bc.gamma_multiply(0.16));
            p.galley(br.center() - g.size() / 2.0, g, bc);
            right = br.left() - 6.0;
        }
        let max = (right - x).max(10.0);
        let mut job = egui::text::LayoutJob::simple_singleline(
            text.to_string(),
            egui::FontId::proportional(size),
            color,
        );
        job.wrap = egui::text::TextWrapping {
            max_width: max,
            max_rows: 1,
            break_anywhere: true,
            overflow_character: Some('…'),
        };
        let g = p.layout_job(job);
        p.galley(egui::pos2(x, rect.center().y - g.size().y / 2.0), g, color);
        r
    }

    /// Un apartado del menú.
    fn nav(
        &mut self,
        ui: &mut egui::Ui,
        page: Page,
        icon: &str,
        name: &str,
        badge: Option<(&str, Color32)>,
    ) {
        if Self::nav_row(ui, self.page == page, icon, name, badge, 32.0).clicked() {
            self.open_page(page);
        }
    }

    /// Cabecera de sección: texto pequeño y una línea fina hasta el borde.
    fn group(ui: &mut egui::Ui, text: &str) {
        ui.add_space(9.0);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            let r = ui.label(RichText::new(text).size(11.0).color(MUTED).strong());
            let y = r.rect.center().y;
            let x0 = r.rect.right() + 8.0;
            let x1 = ui.max_rect().right() - 4.0;
            if x1 > x0 {
                ui.painter().hline(x0..=x1, y, Stroke::new(1.0, LINE));
            }
        });
        ui.add_space(2.0);
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(16.0);
        ui.horizontal(|ui| {
            ui.add_space(6.0);
            ui.label(RichText::new("LARP").size(28.0).strong().color(ACCENT));
            ui.label(RichText::new("launcher").size(15.0).color(MUTED));
        });
        ui.add_space(8.0);
        let h = (ui.available_height() - 80.0).max(100.0);
        egui::ScrollArea::vertical()
            .max_height(h)
            .auto_shrink([false, true])
            .show(ui, |ui| self.sidebar_nav(ui));
        self.sidebar_footer(ui);
    }

    fn sidebar_nav(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.y = 2.0;
        self.nav(ui, Page::Inicio, "🏠", "Inicio", None);
        self.nav(ui, Page::Notas, "📰", "Notas de la versión", None);

        Self::group(ui, "JUGAR");
        // Un solo botón: la lista de builds, las fuentes y cada build están dentro.
        let badge = if self.canales.iter().any(|c| c.progress.is_some()) {
            Some(("⏳", WARN))
        } else if (0..self.canales.len()).any(|i| self.canal_nueva(i))
            || self.ext_nuevas_cuenta() > 0
        {
            Some(("NUEVA", GOOD))
        } else {
            None
        };
        let dentro = matches!(
            self.page,
            Page::Versiones | Page::Canal(_) | Page::Lanzar(_) | Page::Anadir | Page::Externa(_)
        );
        let texto = format!("Builds ({})", self.versions.len());
        if Self::nav_row(ui, dentro, "🚀", &texto, badge, 32.0).clicked() {
            self.open_page(Page::Versiones);
        }

        Self::group(ui, "TU JUEGO");
        self.nav(ui, Page::TuPc, "🖥", "Tu PC", None);
        self.nav(ui, Page::Partidas, "💾", "Partidas", None);
        self.nav(ui, Page::Ajustes, "⚙", "Ajustes del juego", None);
        self.nav(ui, Page::Mods, "🧩", "Mods", None);
        self.nav(ui, Page::Carpetas, "📁", "Carpetas", None);

        Self::group(ui, "AVANZADO");
        self.nav(ui, Page::Build, "🔧", "Build propia", None);
        self.nav(ui, Page::Diagnostico, "📊", "Diagnóstico", None);
        ui.add_space(6.0);
    }

    fn sidebar_footer(&mut self, ui: &mut egui::Ui) {
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(LAUNCHER_VERSION).size(12.0).color(MUTED));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .button("🚪 Salir")
                        .on_hover_text("Cerrar el launcher")
                        .clicked()
                    {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    let sel = self.page == Page::General;
                    let nueva = self
                        .upd_ultima
                        .as_ref()
                        .is_some_and(|r| r.as_ref().is_ok_and(|r| autoupdate::es_nueva(&r.tag)));
                    let text = RichText::new(if nueva || self.upd_listo.is_some() {
                        "⚙ 🆕"
                    } else {
                        "⚙"
                    })
                    .size(15.0)
                    .color(if sel { Color32::WHITE } else { MUTED });
                    let b = egui::Button::new(text)
                        .fill(if sel {
                            theme::ACCENT_DIM
                        } else {
                            Color32::TRANSPARENT
                        })
                        .stroke(if sel {
                            Stroke::new(1.0, ACCENT)
                        } else {
                            Stroke::new(1.0, LINE)
                        });
                    if ui
                        .add(b)
                        .on_hover_text("Ajustes generales: actualizaciones, almacenamiento y caché")
                        .clicked()
                    {
                        self.open_page(Page::General);
                    }
                });
            });
            ui.add_space(6.0);
            if self.running {
                ui.horizontal(|ui| {
                    theme::chip(ui, "● Juego abierto", GOOD);
                    self.boton_detener(ui, 22.0, true);
                });
            } else {
                theme::chip(ui, "○ Juego cerrado", MUTED);
            }
        });
    }

    // ---------------------------------------------------------------- Inicio

    fn page_inicio(&mut self, ui: &mut egui::Ui) {
        theme::title(ui, "Inicio", "Elige consola y a jugar.");
        // La build elegida: la de `elegida` si sigue guardada; si no, la activa.
        if self
            .elegida
            .as_ref()
            .is_some_and(|d| !self.versions.iter().any(|v| &v.dir == d))
        {
            self.elegida = None;
        }
        let activa_i = self
            .versions
            .iter()
            .position(|v| self.active_hash.as_deref() == Some(v.info.sha256.as_str()));
        let sel_i = match &self.elegida {
            Some(d) => self.versions.iter().position(|v| &v.dir == d),
            None => activa_i,
        };
        theme::card(ui, |ui| {
            ui.label(RichText::new("BUILD").size(12.0).color(MUTED).strong());
            let texto_de = |v: &Version, activa: bool| {
                format!(
                    "{}{}   ·   {}",
                    if activa { "● " } else { "" },
                    v.info.nombre,
                    versions::Tipo::de(&v.info).texto()
                )
            };
            let actual = match sel_i {
                Some(i) => texto_de(&self.versions[i], Some(i) == activa_i),
                None => "Sin guardar (la que hay en bin)".to_string(),
            };
            let mut nueva: Option<usize> = None;
            ui.horizontal(|ui| {
                ui.add_enabled_ui(!self.running, |ui| {
                    egui::ComboBox::from_id_salt("build_inicio")
                        .selected_text(RichText::new(actual).size(16.0))
                        .width(460.0)
                        .height(420.0)
                        .show_ui(ui, |ui| {
                            for i in versions::orden(&self.versions, self.active_hash.as_deref()) {
                                let t = texto_de(&self.versions[i], Some(i) == activa_i);
                                if ui.selectable_label(Some(i) == sel_i, t).clicked() {
                                    nueva = Some(i);
                                }
                            }
                        })
                        .response
                        .on_disabled_hover_text("Cierra el juego para cambiar de build");
                });
                if let Some(i) = sel_i
                    && ui
                        .button("⚙  Configurar")
                        .on_hover_text("Abrir la página de esta build")
                        .clicked()
                {
                    self.open_page(Page::Lanzar(i));
                }
            });
            if let Some(i) = nueva {
                self.elegida = if Some(i) == activa_i {
                    None
                } else {
                    Some(self.versions[i].dir.clone())
                };
            }
            if let Some(i) = sel_i {
                let v = &self.versions[i];
                if !v.info.descripcion.is_empty() {
                    let mut job = egui::text::LayoutJob::simple(
                        v.info.descripcion.clone(),
                        egui::FontId::proportional(13.0),
                        MUTED,
                        ui.available_width(),
                    );
                    job.wrap.max_rows = 2;
                    job.wrap.overflow_character = Some('…');
                    ui.label(job).on_hover_text(&v.info.descripcion);
                }
            }
            ui.add_space(14.0);
            ui.label(RichText::new("CONSOLA").size(12.0).color(MUTED).strong());
            ui.horizontal(|ui| {
                let before = self.config.consola;
                for (c, title, sub) in [
                    (
                        Consola::SeriesS,
                        "Series S",
                        "Recomendada para 8 GB de VRAM",
                    ),
                    (Consola::SeriesX, "Series X", "Más detalle, más memoria"),
                ] {
                    let selected = self.config.consola == c;
                    let frame = egui::Frame::new()
                        .fill(if selected {
                            theme::ACCENT_DIM
                        } else {
                            theme::CARD_HI
                        })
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
            let label = if self.running {
                "Juego abierto"
            } else {
                "▶   JUGAR"
            };
            let button = theme::primary(label, 24.0).min_size(egui::vec2(280.0, 60.0));
            let mut jugar = false;
            ui.horizontal(|ui| {
                jugar = ui.add_enabled(!self.running, button).clicked();
                if self.running {
                    self.boton_detener(ui, 60.0, false);
                }
            });
            let cambia = self.elegida.is_some() && sel_i != activa_i;
            if jugar
                && cambia
                && let Some(i) = sel_i
            {
                let v = self.versions[i].clone();
                match versions::activate(&self.root, &v) {
                    Ok(()) => {
                        self.elegida = None;
                        self.refresh();
                    }
                    Err(e) => {
                        jugar = false;
                        self.say(
                            false,
                            format!("No se pudo cambiar a «{}»: {e}", v.info.nombre),
                        );
                    }
                }
            }
            if jugar {
                match {
                    // Una copia de las partidas en cada partida; si falla, se juega igual.
                    if !play::larp_running() {
                        let _ = saves::copia_al_jugar(&self.root);
                    }
                    play::start(&self.root, self.config.consola)
                } {
                    Ok(child) => {
                        self.poner_child(child);
                        self.say(
                            true,
                            format!(
                                "Arrancando como {}. Los mensajes salen en la consola.",
                                self.config.consola.nombre()
                            ),
                        );
                    }
                    Err(e) => self.say(false, format!("No se pudo arrancar: {e}")),
                }
            }
            if !self.running {
                if cambia && let Some(i) = sel_i {
                    ui.label(
                        RichText::new(format!(
                            "Al pulsar Jugar se cambia a «{}» (la de ahora queda guardada).",
                            self.versions[i].info.nombre
                        ))
                        .size(12.5)
                        .color(ACCENT),
                    );
                }
                let sha = match sel_i {
                    Some(i) => self.versions[i].info.sha256.clone(),
                    None => self.active_hash.clone().unwrap_or_default(),
                };
                if !sha.is_empty() && !versions::preparada(&self.root, &sha) {
                    ui.label(
                        RichText::new("⏳ La primera partida con esta build prepara los efectos gráficos: tarda unos minutos y el juego se abre y se cierra solo una vez.")
                            .size(12.5)
                            .color(WARN),
                    );
                }
            }
        });
        ui.add_space(12.0);
        let last = self.sessions().first().cloned();
        theme::card(ui, |ui| {
            theme::section(ui, "Última partida");
            match last {
                Some(s) => {
                    ui.label(
                        RichText::new(format!("{} · {:.0} min", s.fecha, s.minutos)).color(MUTED),
                    );
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        theme::stat(
                            ui,
                            &format!("{:.0}", s.fps_media.unwrap_or(0.0)),
                            "FPS de media",
                            ACCENT,
                        );
                        ui.add_space(24.0);
                        let color = if s.tirones == 0 {
                            GOOD
                        } else if s.tirones < 10 {
                            WARN
                        } else {
                            BAD
                        };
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

    /// Una build en la cuadrícula: nombre, fecha, etiquetas y el principio de su descripción.
    fn tarjeta_build(&self, ui: &mut egui::Ui, i: usize, w: f32) -> egui::Response {
        let v = &self.versions[i];
        let activa = self.active_hash.as_deref() == Some(v.info.sha256.as_str());
        let tipo = versions::Tipo::de(&v.info);
        let color_tipo = match tipo {
            versions::Tipo::Oficial => theme::TEXT,
            versions::Tipo::Nuestra => ACCENT,
            versions::Tipo::Prueba => WARN,
            versions::Tipo::Propia => MUTED,
            versions::Tipo::Externa => WARN,
        };
        let (rect, r) = ui.allocate_exact_size(egui::vec2(w, 118.0), egui::Sense::click());
        let r = r
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(format!("{}\nSHA-256: {}", v.info.nombre, v.info.sha256));
        let p = ui.painter_at(rect);
        let fill = if r.hovered() {
            theme::CARD_HI
        } else {
            theme::CARD
        };
        let stroke = if activa {
            Stroke::new(1.5, GOOD)
        } else if r.hovered() {
            Stroke::new(1.0, ACCENT)
        } else {
            Stroke::new(1.0, LINE)
        };
        p.rect(
            rect,
            CornerRadius::same(12),
            fill,
            stroke,
            egui::StrokeKind::Inside,
        );
        let inner = rect.shrink(14.0);
        let mut x = inner.left();
        let chip = |x: &mut f32, text: &str, c: Color32| {
            let g = p.layout_no_wrap(text.to_string(), egui::FontId::proportional(10.5), c);
            let bw = g.size().x + 12.0;
            let br = egui::Rect::from_min_size(egui::pos2(*x, inner.top()), egui::vec2(bw, 18.0));
            p.rect_filled(br, CornerRadius::same(9), c.gamma_multiply(0.16));
            p.galley(br.center() - g.size() / 2.0, g, c);
            *x += bw + 6.0;
        };
        if activa {
            chip(&mut x, "● EN USO", GOOD);
        }
        chip(&mut x, tipo.texto(), color_tipo);
        let texto = |t: &str, font: egui::FontId, color: Color32, y: f32, filas: usize| {
            let mut job = egui::text::LayoutJob::simple(t.to_string(), font, color, inner.width());
            job.wrap = egui::text::TextWrapping {
                max_width: inner.width(),
                max_rows: filas,
                break_anywhere: false,
                overflow_character: Some('…'),
            };
            let g = p.layout_job(job);
            let h = g.size().y;
            p.galley(egui::pos2(inner.left(), y), g, color);
            h
        };
        let mut y = inner.top() + 26.0;
        y += texto(
            &v.info.nombre,
            egui::FontId::proportional(16.0),
            theme::TEXT,
            y,
            1,
        ) + 2.0;
        y += texto(&v.info.fecha, egui::FontId::proportional(12.0), MUTED, y, 1) + 4.0;
        if !v.info.descripcion.is_empty() {
            texto(
                &v.info.descripcion,
                egui::FontId::proportional(12.0),
                MUTED,
                y,
                2,
            );
        }
        r
    }

    fn page_versiones(&mut self, ui: &mut egui::Ui) {
        // Lo que de verdad se ve de la página: el ancho disponible puede pasar del borde visible.
        let ancho = ui
            .available_width()
            .min(ui.clip_rect().right() - ui.cursor().left() - 6.0)
            .max(300.0);
        ui.set_max_width(ancho);
        theme::title(
            ui,
            "Builds",
            "Todas tus builds de Larp. Pulsa una para jugar con ella, activarla, renombrarla o borrarla.",
        );

        // Las dos fuentes de builds nuevas.
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let w = ((ancho - 10.0) / 2.0).max(200.0);
            for (i, icon) in [(0, "⭐"), (1, "🛠")] {
                let c = &self.canales[i];
                let (estado, color) = if let Some(p) = &c.progress {
                    (format!("⏳ {p}"), WARN)
                } else if self.canal_nueva(i) {
                    let tag = match &c.latest {
                        Some(Ok(r)) => r.tag.clone(),
                        _ => String::new(),
                    };
                    (format!("Nueva: {tag} · pulsa para instalarla"), GOOD)
                } else {
                    match &c.latest {
                        Some(Ok(r)) => (format!("Tienes la última ({})", r.tag), MUTED),
                        Some(Err(_)) => ("No se pudo consultar GitHub".to_string(), BAD),
                        None => ("Consultando GitHub…".to_string(), MUTED),
                    }
                };
                let titulo = c.titulo();
                let sub = if i == 0 {
                    "Versiones oficiales de LarpCity"
                } else {
                    "Tu fork: lo oficial más nuestros arreglos"
                };
                let r = egui::Frame::new()
                    .fill(theme::CARD)
                    .stroke(Stroke::new(1.0, if color == GOOD { GOOD } else { LINE }))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_width(w - 30.0);
                        ui.set_max_width(w - 30.0);
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(icon).size(20.0));
                                ui.vertical(|ui| {
                                    ui.label(RichText::new(titulo).size(16.0).strong());
                                    ui.label(RichText::new(sub).size(12.0).color(MUTED));
                                });
                            });
                            ui.add_space(4.0);
                            ui.label(RichText::new(estado).size(12.5).color(color));
                        });
                    })
                    .response
                    .interact(egui::Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if r.clicked() {
                    self.open_page(Page::Canal(i));
                }
            }
        });
        ui.add_space(14.0);

        self.ext_tarjetas(ui);
        ui.add_space(8.0);

        // Buscador y añadir.
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("Guardadas ({})", self.versions.len()))
                    .size(17.0)
                    .strong(),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(theme::primary("➕  Añadir build", 14.0)).clicked() {
                    self.open_page(Page::Anadir);
                }
                ui.add(
                    egui::TextEdit::singleline(&mut self.buscar_build)
                        .hint_text("🔍 Buscar por nombre")
                        .desired_width(220.0),
                );
            });
        });
        ui.add_space(8.0);

        let filtro = self.buscar_build.trim().to_lowercase();
        let orden: Vec<usize> = versions::orden(&self.versions, self.active_hash.as_deref())
            .into_iter()
            .filter(|&i| {
                filtro.is_empty()
                    || self.versions[i]
                        .info
                        .nombre
                        .to_lowercase()
                        .contains(&filtro)
            })
            .collect();
        if orden.is_empty() {
            ui.label(RichText::new("Ninguna build con ese nombre.").color(MUTED));
        }
        let gap = 10.0;
        let cols = ((ancho / 300.0).floor() as usize).clamp(1, 4);
        let card_w = (ancho - gap * (cols as f32 - 1.0)) / cols as f32;
        let mut abrir = None;
        for fila in orden.chunks(cols) {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for &i in fila {
                    if self.tarjeta_build(ui, i, card_w).clicked() {
                        abrir = Some(i);
                    }
                }
            });
            ui.add_space(gap);
        }
        if let Some(i) = abrir {
            self.open_page(Page::Lanzar(i));
        }
        if self.active_version().is_none() {
            theme::card(ui, |ui| {
                theme::section(ui, "La versión activa no está guardada");
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.new_name)
                            .hint_text("Nombre")
                            .desired_width(200.0),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.new_desc)
                            .hint_text("Qué lleva (opcional)")
                            .desired_width(300.0),
                    );
                    if ui.add(theme::primary("Guardar", 15.0)).clicked() {
                        let (n, d) = (self.new_name.clone(), self.new_desc.clone());
                        match versions::save(
                            &self.root,
                            &versions::active_exe(&self.root),
                            &n,
                            &d,
                            None,
                        ) {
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

    /// Las filas de unas opciones del F10: nombre y ayuda a la izquierda, el desplegable a la derecha.
    fn filas_f10(ui: &mut egui::Ui, s: &mut GameSettings, idx: &[usize]) {
        egui::Grid::new(("f10_filas", idx.first().copied()))
            .num_columns(2)
            .spacing([24.0, 12.0])
            .show(ui, |ui| {
                for &i in idx {
                    let o = s.extra[i].clone();
                    let (nombre, ayuda) = match settings::en_espanol(&o.key) {
                        Some((n, a)) => (n.to_string(), a.to_string()),
                        None => (o.nombre_en.clone(), String::new()),
                    };
                    let cambiado = s.guardado(&o.key) != s.extra_values[i];
                    ui.vertical(|ui| {
                        ui.set_min_width(420.0);
                        ui.set_max_width(420.0);
                        ui.horizontal(|ui| {
                            let t = RichText::new(&nombre).strong();
                            ui.label(if cambiado { t.color(ACCENT) } else { t });
                            if o.al_reiniciar {
                                theme::chip(ui, "al reiniciar", WARN);
                            }
                        })
                        .response
                        .on_hover_text(format!("{} ({})\n{}", o.nombre_en, o.key, o.desc_en));
                        if !ayuda.is_empty() {
                            ui.label(RichText::new(&ayuda).size(12.0).color(MUTED));
                        }
                    });
                    let shown = settings::valor_es(&s.extra_values[i]);
                    egui::ComboBox::from_id_salt(("f10", &o.key))
                        .selected_text(shown)
                        .width(230.0)
                        .height(360.0)
                        .show_ui(ui, |ui| {
                            for v in &o.valores {
                                ui.selectable_value(
                                    &mut s.extra_values[i],
                                    v.clone(),
                                    settings::valor_es(v),
                                );
                            }
                        });
                    ui.end_row();
                }
            });
    }

    fn page_ajustes(&mut self, ui: &mut egui::Ui) {
        theme::title(
            ui,
            "Ajustes del juego",
            "Todo lo del menú F10. Se aplican la próxima vez que arranques; dentro del juego también puedes cambiarlos con F10.",
        );
        if self.settings.is_none() {
            self.settings = Some(GameSettings::load(&self.root));
        }
        let running = self.running;
        let mut message = None;
        // La multiplicación rápida: si la build activa la conoce y si cada modo está preparado.
        let sha = self.active_hash.clone().unwrap_or_default();
        if self.mul_soportada.as_ref().map(|(h, _, _)| h.as_str()) != Some(sha.as_str()) {
            let tiene =
                settings::exe_tiene(&versions::active_exe(&self.root), settings::MUL_RAPIDA);
            let async_ =
                settings::exe_tiene(&versions::active_exe(&self.root), settings::SIN_ESPERAS);
            self.mul_soportada = Some((sha.clone(), tiene, async_));
        }
        let mul_soportada = self.mul_soportada.as_ref().is_some_and(|(_, t, _)| *t);
        let esperas_soportada = self.mul_soportada.as_ref().is_some_and(|(_, _, a)| *a);
        let env_ahora = std::fs::read_to_string(self.root.join("user.env")).unwrap_or_default();
        let preparada_si = !sha.is_empty()
            && versions::preparada_con(
                &self.root,
                &sha,
                &settings::env_poner(&env_ahora, settings::MUL_RAPIDA, true, ""),
            );
        let preparada_no = !sha.is_empty()
            && versions::preparada_con(
                &self.root,
                &sha,
                &settings::env_poner(&env_ahora, settings::MUL_RAPIDA, false, ""),
            );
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
                let total = s.extra.len() + settings::CHOICES.len();
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.buscar_ajuste)
                            .hint_text(format!("🔍 Buscar entre los {total} ajustes"))
                            .desired_width(320.0),
                    );
                    if !self.buscar_ajuste.is_empty()
                        && ui.button("✕").on_hover_text("Borrar la búsqueda").clicked()
                    {
                        self.buscar_ajuste.clear();
                    }
                });
                ui.add_space(8.0);
                let filtro = self.buscar_ajuste.trim().to_lowercase();
                if filtro.is_empty() {
                    theme::card(ui, |ui| {
                        theme::section(ui, "Perfiles rápidos");
                        ui.horizontal_wrapped(|ui| {
                            for (name, desc, values) in settings::PRESETS {
                                if ui
                                    .button(RichText::new(*name).strong())
                                    .on_hover_text(*desc)
                                    .clicked()
                                {
                                    s.apply_preset(values);
                                }
                            }
                        });
                        ui.label(
                            RichText::new(
                                "Un perfil cambia los valores de abajo; luego pulsa Guardar.",
                            )
                            .size(12.5)
                            .color(MUTED),
                        );
                    });
                    ui.add_space(10.0);
                }
                let principales: Vec<usize> = settings::CHOICES
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| c.in_options || s.game.is_some())
                    .filter(|(_, c)| {
                        filtro.is_empty()
                            || c.label.to_lowercase().contains(&filtro)
                            || c.key.contains(&filtro)
                    })
                    .map(|(i, _)| i)
                    .collect();
                if !principales.is_empty() {
                    theme::card(ui, |ui| {
                        theme::section(ui, "Imagen y rendimiento");
                        ui.add_space(6.0);
                        egui::Grid::new("ajustes")
                            .num_columns(2)
                            .spacing([24.0, 14.0])
                            .show(ui, |ui| {
                                for &i in &principales {
                                    let c = &settings::CHOICES[i];
                                    ui.vertical(|ui| {
                                        ui.set_min_width(420.0);
                                        ui.set_max_width(420.0);
                                        ui.label(RichText::new(c.label).strong());
                                        ui.label(RichText::new(c.help).size(12.0).color(MUTED));
                                    });
                                    let current = s.values[i].clone();
                                    let shown = c
                                        .options
                                        .iter()
                                        .find(|(v, _)| *v == current)
                                        .map(|(_, l)| l.to_string())
                                        .unwrap_or(current.clone());
                                    egui::ComboBox::from_id_salt(c.key)
                                        .selected_text(shown)
                                        .width(230.0)
                                        .show_ui(ui, |ui| {
                                            for (value, label) in c.options {
                                                ui.selectable_value(
                                                    &mut s.values[i],
                                                    value.to_string(),
                                                    *label,
                                                );
                                            }
                                        });
                                    ui.end_row();
                                }
                            });
                    });
                    ui.add_space(10.0);
                }

                // Opciones del emulador que no están en el F10.
                let ve_mul = filtro.is_empty()
                    || [
                        "multiplic",
                        "rápida",
                        "rapida",
                        "rendimiento",
                        "fps",
                        "legacy",
                        "tirones",
                        "pipeline",
                        "esperas",
                        "congel",
                    ]
                    .iter()
                    .any(|p| p.contains(filtro.as_str()) || filtro.contains(p));
                if ve_mul {
                    theme::card(ui, |ui| {
                        theme::section(ui, "Rendimiento avanzado (emulador)");
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.add_enabled_ui(mul_soportada, |ui| {
                                let t =
                                    RichText::new("Multiplicación rápida  (+~9 % FPS)").strong();
                                let t = if s.mul_rapida != s.mul_rapida_guardada {
                                    t.color(ACCENT)
                                } else {
                                    t
                                };
                                ui.checkbox(&mut s.mul_rapida, t);
                            });
                            if s.mul_rapida {
                                theme::chip(ui, "PUEDE DEJAR MANCHAS", WARN);
                            }
                        });
                        ui.label(
                            RichText::new(
                                "Los shaders de la consola usan mucho una multiplicación especial («legacy») en la que 0 por cualquier cosa da 0, incluso por infinito. \
Tu gráfica no la tiene, así que el emulador la imita comprobando los ceros en cada multiplicación: eso cuesta. \
Con esta opción se traduce como una multiplicación normal: un 16 % menos de instrucciones y, en tu PC, unos 22 FPS en vez de 20. \
El riesgo: si el juego llega a multiplicar 0 por infinito, sale un píxel negro que puede extenderse (manchas en luces, agua o cielo). \
En 38 minutos de prueba no apareció ninguna; si alguna vez lo ves, quita la casilla.",
                            )
                            .size(12.5)
                            .color(MUTED),
                        );
                        ui.add_space(4.0);
                        let (texto, color) = if !mul_soportada {
                            ("Tu build activa no tiene esta opción: hace falta mi-version 0c6ff14 o más nueva.".to_string(), WARN)
                        } else {
                            let lista = if s.mul_rapida {
                                preparada_si
                            } else {
                                preparada_no
                            };
                            if lista {
                                ("✔ Con tu build activa, este modo ya tiene los efectos preparados: cambiar es inmediato.".to_string(), GOOD)
                            } else {
                                ("⏳ Con tu build activa, este modo aún no está preparado: la próxima partida tendrá que preparar los efectos gráficos (la última vez, unos 55 minutos). Después queda guardado.".to_string(), WARN)
                            }
                        };
                        ui.label(RichText::new(texto).size(12.5).color(color));

                        ui.add_space(12.0);
                        ui.separator();
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.add_enabled_ui(esperas_soportada, |ui| {
                                let t = RichText::new("Sin esperas por pipelines  (menos tirones)")
                                    .strong();
                                let t = if s.sin_esperas != s.sin_esperas_guardada {
                                    t.color(ACCENT)
                                } else {
                                    t
                                };
                                ui.checkbox(&mut s.sin_esperas, t);
                            });
                            if s.sin_esperas {
                                theme::chip(ui, "OBJETOS PUEDEN TARDAR EN SALIR", WARN);
                            }
                        });
                        ui.label(
                            RichText::new(
                                "Cuando aparece algo que el juego no había dibujado nunca en tu PC (una zona, un coche, un efecto), la gráfica necesita su «pipeline», \
y el driver tarda entre 0,3 y 0,7 s en crearlo. Normalmente el juego se queda congelado esperándolo: en tu última partida, 15 veces, 12 segundos en total y hasta 2,6 s seguidos. \
Con esta opción, mientras dura la partida ese objeto se omite unos instantes (como mucho 3 s) y la imagen sigue moviéndose; después aparece. \
Las cargas, los menús y los cálculos que el juego guarda de un fotograma a otro siguen esperando, para que nada se quede mal. \
No cambia los efectos preparados: activarla o quitarla es inmediato.",
                            )
                            .size(12.5)
                            .color(MUTED),
                        );
                        if !esperas_soportada {
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new("Tu build activa no tiene esta opción: hace falta una mi-version del 11/12 por la tarde o más nueva.")
                                    .size(12.5)
                                    .color(WARN),
                            );
                        }
                    });
                    ui.add_space(10.0);
                }

                // El resto de opciones del menú F10, leídas del propio settings.ini.
                if !s.extra.is_empty() {
                    let coincide = |o: &settings::Opcion| {
                        filtro.is_empty()
                            || o.key.contains(&filtro)
                            || o.nombre_en.to_lowercase().contains(&filtro)
                            || settings::en_espanol(&o.key)
                                .is_some_and(|(n, _)| n.to_lowercase().contains(&filtro))
                    };
                    let mut grupos: Vec<(&'static str, bool, Vec<usize>)> = Vec::new();
                    for (i, o) in s.extra.iter().enumerate() {
                        if !coincide(o) {
                            continue;
                        }
                        let g = settings::apartado(o);
                        let sin_probar = o.seccion == "untested";
                        match grupos
                            .iter_mut()
                            .find(|(n, u, _)| *n == g && *u == sin_probar)
                        {
                            Some(x) => x.2.push(i),
                            None => grupos.push((g, sin_probar, vec![i])),
                        }
                    }
                    if grupos.is_empty() && principales.is_empty() && !ve_mul {
                        ui.label(RichText::new("Ningún ajuste con ese nombre.").color(MUTED));
                        ui.add_space(10.0);
                    }
                    let probadas: Vec<_> = grupos.iter().filter(|g| !g.1).cloned().collect();
                    let sin_probar: Vec<_> = grupos.iter().filter(|g| g.1).cloned().collect();
                    for (nombre, _, idx) in &probadas {
                        theme::card(ui, |ui| {
                            theme::section(ui, nombre);
                            ui.add_space(6.0);
                            Self::filas_f10(ui, s, idx);
                        });
                        ui.add_space(10.0);
                    }
                    if !sin_probar.is_empty() {
                        theme::card(ui, |ui| {
                            ui.horizontal(|ui| {
                                theme::section(ui, "Gráficos del juego (sin comprobar)");
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui
                                        .button("↺  Todas en «Por defecto»")
                                        .on_hover_text("Deja cada una como la pone el juego. Luego pulsa Guardar.")
                                        .clicked()
                                    {
                                        for (i, o) in s.extra.iter().enumerate() {
                                            if o.seccion == "untested" {
                                                s.extra_values[i] = "default".into();
                                            }
                                        }
                                    }
                                });
                            });
                            ui.label(
                                RichText::new("El juego las lee, pero no se ha comprobado qué hacen en PC. Cámbialas de una en una y mira el resultado; «Por defecto» deja la del juego.")
                                    .size(12.5)
                                    .color(WARN),
                            );
                            ui.add_space(6.0);
                            for (nombre, _, idx) in &sin_probar {
                                let cambiadas = idx
                                    .iter()
                                    .filter(|&&i| s.extra_values[i] != "default")
                                    .count();
                                let titulo = if cambiadas > 0 {
                                    format!("{nombre}  ·  {} ({cambiadas} cambiadas)", idx.len())
                                } else {
                                    format!("{nombre}  ·  {}", idx.len())
                                };
                                egui::CollapsingHeader::new(RichText::new(titulo).strong())
                                    .id_salt(("f10", *nombre))
                                    .open(if filtro.is_empty() { None } else { Some(true) })
                                    .show(ui, |ui| Self::filas_f10(ui, s, idx));
                            }
                        });
                        ui.add_space(10.0);
                    }
                }
                ui.horizontal(|ui| {
                    let dirty = s.dirty();
                    if ui
                        .add_enabled(dirty && !running, theme::primary("💾  Guardar", 16.0))
                        .clicked()
                    {
                        message = Some(match s.save() {
                            Ok(()) => (
                                true,
                                "Ajustes guardados. Se usarán en la próxima partida.".to_string(),
                            ),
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
        theme::title(
            ui,
            "Build propia",
            "Tu versión del emulador: lo último oficial más nuestros cambios, compilado en tu PC.",
        );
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
                        theme::stat(
                            ui,
                            &info.behind.to_string(),
                            "arreglos oficiales nuevos",
                            color,
                        );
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
            ui.label(
                RichText::new(
                    "Lo que lleva tu versión encima de la oficial, del más nuevo al más antiguo.",
                )
                .size(12.5)
                .color(MUTED),
            );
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
                let _ = std::process::Command::new("notepad")
                    .arg(self.root.join("logs").join("actualizar.log"))
                    .spawn();
            }
        });
    }

    // ---------------------------------------------------------------- Diagnóstico

    fn page_diagnostico(&mut self, ui: &mut egui::Ui) {
        theme::title(
            ui,
            "Diagnóstico",
            "Cómo fue cada partida, según su log: qué limita, dónde están los tirones y qué se podría mejorar en la build.",
        );
        let sessions = self.sessions().clone();
        if sessions.is_empty() {
            theme::card(ui, |ui| {
                ui.label(
                    RichText::new("Todavía no hay partidas de más de un minuto con log.")
                        .color(MUTED),
                );
            });
            return;
        }
        // Ancho fijo para todo lo de abajo: si cada gráfica tomara el ancho disponible, crecería un poco
        // en cada fotograma dentro del scroll.
        let page_w = ui.available_width();
        ui.set_max_width(page_w);
        let chart_w = page_w - 40.0;
        let sel = self.diag_sel.min(sessions.len() - 1);
        let s = &sessions[sel];
        let prev = diag::anterior(&sessions[..], sel);
        let version = self
            .versions
            .iter()
            .find(|v| v.info.sha256.eq_ignore_ascii_case(&s.exe_sha))
            .map(|v| v.info.nombre.clone())
            .unwrap_or_else(|| format!("commit {}", s.commit));

        // Partida elegida y acciones.
        ui.horizontal(|ui| {
            let label = |x: &Session| format!("{} · {:.0} min · {:.1} FPS", x.fecha, x.minutos, x.fps_media.unwrap_or(0.0));
            egui::ComboBox::from_id_salt("partida").selected_text(label(s)).width(260.0).show_ui(ui, |ui| {
                for (i, x) in sessions.iter().enumerate() {
                    ui.selectable_value(&mut self.diag_sel, i, label(x));
                }
            });
            if ui
                .add(theme::primary("📋  Copiar informe para Claude", 14.0))
                .on_hover_text("Copia el informe completo: pégamelo en el chat y te digo qué mejorar")
                .clicked()
            {
                let version_of = |sha: &str| self.versions.iter().find(|v| v.info.sha256.eq_ignore_ascii_case(sha)).map(|v| v.info.nombre.clone());
                ui.ctx().copy_text(diag::informe(s, version_of(&s.exe_sha).as_deref(), prev));
                self.messages.push((true, "Informe copiado. También está en logs\\diagnostico\\ (ULTIMO.md es el de la última partida).".into()));
            }
            if let Some(p) = self.informes.get(sel) {
                if ui.button("📄  Abrir informe").clicked() {
                    let _ = std::process::Command::new("notepad").arg(p).spawn();
                }
            }
            if ui.button("📁").on_hover_text("Carpeta de informes").clicked() {
                play::open_folder(&self.root.join("logs").join("diagnostico"));
            }
            if ui.button("🔄").on_hover_text("Volver a leer los logs").clicked() {
                self.sessions = None;
            }
        });
        ui.label(
            RichText::new(format!("Versión: {version} · log {}", s.file.display()))
                .size(12.0)
                .color(MUTED),
        );
        ui.add_space(8.0);

        // Cifras.
        theme::card(ui, |ui| {
            egui::Grid::new("cifras")
                .num_columns(4)
                .spacing([28.0, 12.0])
                .min_col_width((chart_w - 3.0 * 28.0) / 4.0 - 4.0)
                .show(ui, |ui| {
                    let objetivo = s.fps_objetivo.unwrap_or(30.0);
                    let fps = s.fps_media.unwrap_or(0.0);
                    let c = if fps >= objetivo * 0.95 {
                        GOOD
                    } else if fps >= objetivo * 0.8 {
                        WARN
                    } else {
                        BAD
                    };
                    stat_cmp(
                        ui,
                        &format!("{fps:.1}"),
                        &format!("FPS (objetivo {objetivo:.0})"),
                        c,
                        prev.and_then(|p| p.fps_media).map(|p| fps - p),
                        true,
                    );
                    let c = if s.tirones == 0 {
                        GOOD
                    } else if (s.tirones as f64) < s.minutos {
                        WARN
                    } else {
                        BAD
                    };
                    stat_cmp(
                        ui,
                        &s.tirones.to_string(),
                        "tramos con tirones",
                        c,
                        prev.map(|p| s.tirones as f64 - p.tirones as f64),
                        false,
                    );
                    stat_cmp(
                        ui,
                        &format!("{:.0} ms", s.frame_peor_ms.unwrap_or(0.0)),
                        "fotograma más lento",
                        MUTED,
                        None,
                        false,
                    );
                    let busy = s.gpu_media.unwrap_or(0.0);
                    stat_cmp(
                        ui,
                        &format!("{busy:.0} %"),
                        "tarjeta ocupada",
                        if busy > 95.0 { WARN } else { MUTED },
                        None,
                        false,
                    );
                    ui.end_row();
                    stat_cmp(
                        ui,
                        &mb(s.vram_max_mb),
                        &format!("VRAM máx (de {})", mb(s.vram_presupuesto_mb)),
                        MUTED,
                        None,
                        false,
                    );
                    stat_cmp(
                        ui,
                        &mb(s.ram_max_mb),
                        "RAM máx",
                        MUTED,
                        prev.and_then(|p| p.ram_max_mb)
                            .zip(s.ram_max_mb)
                            .map(|(p, n)| n - p),
                        false,
                    );
                    let r = s.rechazos_total;
                    stat_cmp(
                        ui,
                        &if r >= 1e6 {
                            format!("{:.0} M", r / 1e6)
                        } else if r >= 1e3 {
                            format!("{:.0} mil", r / 1e3)
                        } else {
                            format!("{r:.0}")
                        },
                        "rechazos de streaming",
                        if r > 0.0 { WARN } else { GOOD },
                        None,
                        false,
                    );
                });
            if prev.is_some() {
                ui.label(
                    RichText::new("Las flechas comparan con la partida anterior.")
                        .size(11.5)
                        .color(MUTED),
                );
            }
        });
        ui.add_space(10.0);

        // Hallazgos.
        theme::card(ui, |ui| {
            theme::section(ui, "Hallazgos");
            for h in &s.hallazgos {
                let (icon, color) = match h.gravedad {
                    0 => ("✔", GOOD),
                    1 => ("⚠", WARN),
                    _ => ("✖", BAD),
                };
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(icon).color(color).strong());
                    ui.label(RichText::new(&h.titulo).strong().color(color));
                });
                ui.label(RichText::new(&h.detalle).size(13.0));
                if !h.idea.is_empty() {
                    ui.label(
                        RichText::new(format!("💡 {}", h.idea))
                            .size(12.5)
                            .color(MUTED),
                    );
                }
            }
        });
        ui.add_space(10.0);

        // Gráficas.
        let x_max = s.minutos.max(1.0);
        let tir: Vec<f64> = s
            .muestras
            .iter()
            .filter(|m| m.peor > 100.0 && !diag::es_carga(m))
            .map(|m| m.t)
            .collect();
        let pts = |f: &dyn Fn(&diag::Sample) -> Option<f64>| {
            s.muestras
                .iter()
                .filter_map(|m| f(m).map(|v| (m.t, v)))
                .collect::<Vec<_>>()
        };
        theme::card(ui, |ui| {
            theme::section(ui, "Durante la partida");
            ui.label(
                RichText::new(
                    "Pasa el ratón por encima para ver los valores. Los puntos rojos son tirones.",
                )
                .size(12.0)
                .color(MUTED),
            );
            ui.add_space(6.0);
            let objetivo = s.fps_objetivo.unwrap_or(30.0);
            chart(
                ui,
                chart_w,
                "FPS",
                x_max,
                objetivo * 1.4,
                "",
                &[("FPS", ACCENT, pts(&|m| Some(m.fps)))],
                Some(objetivo),
                &tir,
            );
            chart(
                ui,
                chart_w,
                "Tiempo entre fotogramas (ms)",
                x_max,
                s.muestras
                    .iter()
                    .map(|m| m.peor)
                    .fold(100.0, f64::max)
                    .min(400.0),
                " ms",
                &[
                    ("más lento", BAD, pts(&|m| Some(m.peor))),
                    ("p99", WARN, pts(&|m| Some(m.p99))),
                    ("mediana", GOOD, pts(&|m| Some(m.mediana))),
                ],
                Some(100.0),
                &[],
            );
            chart(
                ui,
                chart_w,
                "Tarjeta ocupada (%)",
                x_max,
                100.0,
                " %",
                &[("ocupada", ACCENT, pts(&|m| m.gpu_busy))],
                Some(95.0),
                &tir,
            );
            let vmax = s
                .vram_presupuesto_mb
                .unwrap_or(8000.0)
                .max(s.vram_max_mb.unwrap_or(0.0))
                * 1.05;
            chart(
                ui,
                chart_w,
                "VRAM (MB)",
                x_max,
                vmax,
                " MB",
                &[
                    ("usada", ACCENT, pts(&|m| m.vram)),
                    ("compartida (RAM)", WARN, pts(&|m| m.compartida)),
                ],
                s.vram_presupuesto_mb,
                &[],
            );
            if !s.memoria.is_empty() {
                let rmax = s.ram_max_mb.unwrap_or(0.0).max(4000.0) * 1.15;
                chart(
                    ui,
                    chart_w,
                    "RAM del emulador (MB)",
                    x_max,
                    rmax,
                    " MB",
                    &[("RAM", ACCENT, s.memoria.clone())],
                    None,
                    &[],
                );
            }
            chart(
                ui,
                chart_w,
                "Draws por fotograma",
                x_max,
                s.muestras.iter().map(|m| m.draws).fold(1000.0, f64::max) * 1.1,
                "",
                &[("draws", MUTED, pts(&|m| Some(m.draws)))],
                None,
                &tir,
            );
            if !s.streaming.is_empty() {
                let sp: Vec<(f64, f64)> = s.streaming.iter().map(|x| (x.t, x.en_uso)).collect();
                chart(
                    ui,
                    chart_w,
                    "Streaming de texturas: en uso (MB)",
                    x_max,
                    s.stream_presupuesto.unwrap_or(3000.0) * 1.1,
                    " MB",
                    &[("en uso", ACCENT, sp)],
                    s.stream_presupuesto,
                    &s.streaming
                        .iter()
                        .filter(|x| x.rechazos > 1000.0)
                        .map(|x| x.t)
                        .collect::<Vec<_>>(),
                );
            }
        });
        ui.add_space(10.0);

        // Peores tirones.
        theme::card(ui, |ui| {
            theme::section(ui, "Peores tirones");
            if s.peores.is_empty() {
                ui.label(RichText::new("Ninguno de más de 100 ms.").color(GOOD));
            }
            egui::Grid::new("tirones")
                .striped(true)
                .num_columns(8)
                .spacing([14.0, 6.0])
                .show(ui, |ui| {
                    if !s.peores.is_empty() {
                        for h in [
                            "Minuto",
                            "Más lento",
                            "FPS",
                            "Tarjeta",
                            "Draws",
                            "Pipelines",
                            "Streaming",
                            "Cerca",
                        ] {
                            ui.label(RichText::new(h).size(12.0).color(MUTED).strong());
                        }
                        ui.end_row();
                    }
                    for t in s.peores.iter().take(10) {
                        let m = &t.muestra;
                        let secs = (m.t * 60.0).round() as i64;
                        ui.label(format!("{}:{:02}", secs / 60, secs % 60));
                        ui.label(RichText::new(format!("{:.0} ms", m.peor)).color(BAD));
                        ui.label(format!("{:.1}", m.fps));
                        ui.label(m.gpu_busy.map_or("—".into(), |b| format!("{b:.0} %")));
                        ui.label(format!("{:.0}", m.draws));
                        ui.label(if m.haciendo + m.sin_pipeline > 0.0 {
                            RichText::new("compilando").color(WARN)
                        } else {
                            RichText::new("—").color(MUTED)
                        });
                        ui.label(if t.streaming {
                            RichText::new("al límite").color(WARN)
                        } else {
                            RichText::new("—").color(MUTED)
                        });
                        if t.cerca.is_empty() {
                            ui.label(RichText::new("—").color(MUTED));
                        } else {
                            ui.label(
                                RichText::new(format!("{} evento(s)", t.cerca.len())).color(ACCENT),
                            )
                            .on_hover_text(t.cerca.join("\n"));
                        }
                        ui.end_row();
                    }
                });
        });
        ui.add_space(10.0);

        // Avisos.
        theme::card(ui, |ui| {
            theme::section(ui, &format!("Avisos del emulador ({})", s.avisos.len()));
            if s.avisos.is_empty() {
                ui.label(RichText::new("Ninguno.").color(GOOD));
            }
            for a in &s.avisos {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!("{} ×{}", a.nivel, a.veces))
                            .color(if a.nivel == "ERROR" { BAD } else { WARN })
                            .strong(),
                    );
                    ui.label(
                        RichText::new(&a.origen)
                            .monospace()
                            .size(12.0)
                            .color(ACCENT),
                    );
                });
                ui.label(RichText::new(&a.texto).size(12.5).color(MUTED));
                ui.add_space(4.0);
            }
        });
        ui.add_space(10.0);

        // Sistema y ajustes.
        theme::card(ui, |ui| {
            theme::section(ui, "Sistema y ajustes de esa partida");
            for (k, v) in s.info.iter().filter(|(k, _)| {
                matches!(
                    k.as_str(),
                    "larp" | "gpu" | "cpu" | "memory" | "console" | "launch"
                )
            }) {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(k).strong().color(ACCENT));
                    ui.label(RichText::new(v).size(12.5));
                });
            }
            ui.add_space(4.0);
            ui.label(
                RichText::new(
                    s.ajustes
                        .iter()
                        .map(|(k, v)| format!("{k}={v}"))
                        .collect::<Vec<_>>()
                        .join(" · "),
                )
                .size(12.5)
                .color(MUTED),
            );
        });
        ui.add_space(10.0);

        // Historial.
        theme::card(ui, |ui| {
            theme::section(ui, "Todas las partidas");
            egui::Grid::new("partidas")
                .striped(true)
                .num_columns(8)
                .spacing([18.0, 8.0])
                .show(ui, |ui| {
                    for h in [
                        "Fecha",
                        "Min",
                        "FPS media",
                        "FPS peor",
                        "Peor fotograma",
                        "Tirones",
                        "RAM máx",
                        "VRAM máx",
                    ] {
                        ui.label(RichText::new(h).size(12.5).color(MUTED).strong());
                    }
                    ui.end_row();
                    for (i, x) in sessions.iter().enumerate() {
                        if ui
                            .selectable_label(i == sel, &x.fecha)
                            .on_hover_text(format!("{}\ncommit {}", x.file.display(), x.commit))
                            .clicked()
                        {
                            self.diag_sel = i;
                        }
                        ui.label(format!("{:.0}", x.minutos));
                        ui.label(
                            RichText::new(format!("{:.1}", x.fps_media.unwrap_or(0.0)))
                                .strong()
                                .color(ACCENT),
                        );
                        ui.label(format!("{:.0}", x.fps_peor.unwrap_or(0.0)));
                        let worst = x.frame_peor_ms.unwrap_or(0.0);
                        let color = if worst < 50.0 {
                            GOOD
                        } else if worst < 150.0 {
                            WARN
                        } else {
                            BAD
                        };
                        ui.label(RichText::new(format!("{worst:.0} ms")).color(color));
                        let color = if x.tirones == 0 {
                            GOOD
                        } else if x.tirones < 10 {
                            WARN
                        } else {
                            BAD
                        };
                        ui.label(RichText::new(x.tirones.to_string()).color(color));
                        ui.label(mb(x.ram_max_mb));
                        ui.label(format!(
                            "{} / {}",
                            mb(x.vram_max_mb),
                            mb(x.vram_presupuesto_mb)
                        ));
                        ui.end_row();
                    }
                });
            ui.label(
                RichText::new(
                    "Se guardan las últimas 10 partidas. Pulsa una fecha para verla arriba.",
                )
                .size(12.0)
                .color(MUTED),
            );
        });
    }

    // ---------------------------------------------------------------- Notas de la versión

    fn page_notas(&mut self, ui: &mut egui::Ui) {
        theme::title(
            ui,
            "Notas de la versión",
            "Qué ha cambiado en el launcher y en tu build.",
        );
        theme::card(ui, |ui| {
            theme::section(ui, "Tu build (mi-version)");
            ui.label(
                RichText::new("Cambios que lleva tu larp.exe encima del oficial:")
                    .size(12.5)
                    .color(MUTED),
            );
            ui.add_space(4.0);
            match &self.build {
                Some(info) => {
                    for (hash, title) in &info.ours {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(hash).monospace().color(ACCENT));
                            ui.label(title);
                        });
                    }
                    if info.ours.is_empty() {
                        ui.label(RichText::new("Ninguno: es igual que la oficial.").color(MUTED));
                    }
                }
                None => {
                    ui.spinner();
                }
            }
        });
        ui.add_space(10.0);
        let notes: &[(&str, &[&str])] = &[
            (
                "v0.9.0",
                &[
                    "Builds → «Otras fuentes»: proyectos de otros autores (Darner, VODKA, VIctory Bogdy, Foxhound, larp-amd, el servidor de LarpCity y CNF-Larp). Cada uno con su botón de GitHub, su última versión y un botón para instalar o actualizar desde la app.",
                    "Darner (publica un darner.exe suelto) se guarda en Builds con la etiqueta «OTRO AUTOR» y se activa como cualquier build. Los demás son programas completos: se instalan aparte, en paquetes\\<fuente>\\<versión>, sin tocar tu larp.exe, tus partidas ni tu caché.",
                    "Nada se descarga solo: cada instalación la pides tú con un clic. Si el autor publica huellas SHA-256 se comprueban; si no, se avisa de que no se pudo verificar. Solo se descargan archivos del propio servidor de la fuente.",
                    "«Añadir enlace»: pega la dirección de otro proyecto (GitHub o Gitea) y aparece en la lista; se puede quitar.",
                    "El menú Builds muestra «NUEVA» también cuando una fuente que ya instalaste publica una versión nueva.",
                ],
            ),
            (
                "v0.8.9",
                &[
                    "Nueva opción en Ajustes del juego → Rendimiento avanzado: «Multiplicación rápida» (+~9 % FPS en una RTX 5050), explicada, con su riesgo (manchas negras en casos raros).",
                    "Dice si tu build activa la tiene (mi-version 0c6ff14 o más nueva) y si ese modo ya tiene los efectos preparados o tocará prepararlos en la próxima partida.",
                    "Se guarda con el botón Guardar, en user.env, sin tocar el resto del archivo.",
                    "Nueva opción «Sin esperas por pipelines»: en partida, lo que el driver aún está creando se omite unos instantes en vez de congelar la imagen (hasta 2,6 s de congelón en la última partida). Necesita mi-version fca431d o más nueva.",
                ],
            ),
            (
                "v0.8.8",
                &[
                    "Copia de las partidas automática cada vez que pulsas Jugar: se guardan las 10 últimas y una por día de la última semana.",
                    "Las copias, agrupadas por días (Hoy, Ayer, martes 8 de diciembre…) con su hora y por qué se hicieron; marca una, un día entero o varias y mándalas a la papelera de Windows.",
                    "Restaurar es más seguro: copia primero la copia de seguridad aparte y solo entonces cambia las carpetas; si algo falla, tus partidas siguen como estaban.",
                ],
            ),
            (
                "v0.8.7",
                &[
                    "Nueva página «Tu PC»: detecta procesador, gráfica (con su VRAM y driver), memoria RAM, el disco donde está el juego y la pantalla, sin contar pantallas virtuales.",
                    "Cada componente dice si va bien, justo o si limita, y por qué en este juego, con un resumen de qué es lo que más lo frena.",
                    "Ajustes recomendados para tu equipo, cada uno con su explicación y lo que tienes ahora; «Aplicar recomendados» los pone en Ajustes del juego para revisarlos y guardar.",
                ],
            ),
            (
                "v0.8.6",
                &[
                    "Ajustes del juego trae todas las opciones del menú F10, leídas del propio settings.ini (si Larp añade una, aparece sola), con nombre y explicación en español.",
                    "Por apartados: Imagen, Pantalla y otros, y los gráficos del juego sin comprobar, plegados por tema (sombras, agua, texturas, luz, distancia…) con «Todas en Por defecto».",
                    "Un buscador arriba filtra toda la página; las opciones que se aplican al reiniciar llevan su etiqueta y las cambiadas sin guardar salen en color.",
                ],
            ),
            (
                "v0.8.5",
                &[
                    "Inicio: elige la build en un desplegable y pulsa Jugar; se cambia a ella al jugar, no antes. Avisa si esa build aún tiene que preparar los efectos.",
                    "El menú tiene un solo botón «Builds»: dentro están las fuentes (Larp original, Nuestra build), todas tus builds en tarjetas con su etiqueta (EN USO, OFICIAL, NUESTRA, PRUEBA, PROPIA), un buscador y «Añadir build».",
                    "Cada build tiene su página para jugar, activar, renombrar o borrar, con «← Builds» para volver.",
                ],
            ),
            (
                "v0.8.4",
                &[
                    "Menú lateral reorganizado: secciones Jugar, Versiones, Tu juego y Avanzado con su separador; etiquetas a la derecha (NUEVA, ⏳).",
                    "La versión en uso, destacada en una tarjeta; las guardadas, plegables y con las 4 más recientes (el resto en «Ver todas»). Se recuerda si las dejas plegadas.",
                    "Menú más ancho: los nombres de las versiones ya no se cortan tanto.",
                ],
            ),
            (
                "v0.8.3",
                &[
                    "Diagnóstico: con LARP_CARD_TIMES=1 en user.env, el informe dice qué shaders se llevan el tiempo de la tarjeta («Tiempo de la tarjeta por shader»).",
                ],
            ),
            (
                "v0.8.2",
                &[
                    "«⏹ Detener» cierra primero solo el juego y deja que se guarde su log; así la partida sale en Diagnóstico.",
                    "Diagnóstico: compara con la última partida jugada de verdad, no con una que se quedó en el menú.",
                    "Diagnóstico: lee también el log de una partida cortada que aún no se había unido.",
                ],
            ),
            (
                "v0.8.1",
                &[
                    "Ya no dice «Juego abierto» cuando el juego se cerró pero su consola sigue esperando una tecla.",
                    "Botón «⏹ Detener» (con segundo clic para confirmar) para cerrar el juego y su consola a la fuerza.",
                ],
            ),
            (
                "v0.8.0",
                &[
                    "Ajustes generales (botón ⚙ abajo del menú): actualizaciones del launcher y almacenamiento.",
                    "El launcher se actualiza solo desde GitHub (SamHDQ/larp-launcher), comprobando la huella; o a mano con «Buscar actualizaciones».",
                    "Almacenamiento y caché: cuánto ocupa cada caché de pipelines / shaders, cada build y las copias; vaciar cachés, borrar builds e «Inicio limpio».",
                    "Carpetas personalizadas para las builds y la caché (las builds se mueven solas a la carpeta nueva).",
                    "Icono propio, y un instalador único (LarpLauncher-Setup.exe) con desinstalador.",
                ],
            ),
            (
                "v0.7.0",
                &[
                    "Diagnóstico nuevo: gráficas de FPS, tiempos de fotograma, tarjeta, VRAM, RAM, draws y streaming durante la partida, con los tirones marcados.",
                    "Hallazgos automáticos: qué limita (tarjeta o emulador), causa probable de los tirones, VRAM, streaming, RAM y avisos raros, con ideas para ajustes y para la build.",
                    "Peores tirones con lo que pasaba alrededor; avisos del emulador agrupados; comparación con la partida anterior.",
                    "Informe completo en logs\\diagnostico\\ (ULTIMO.md) y botón «Copiar informe para Claude».",
                    "Las pantallas de carga ya no cuentan como tirones.",
                    "Arreglado: las dos búsquedas en GitHub (original y nuestra) se pisaban el archivo temporal.",
                ],
            ),
            (
                "v0.6.0",
                &[
                    "Nuevo: «Nuestra build» en Lanzar, con las versiones publicadas en tu fork github.com/SamHDQ/larp.",
                    "Mismos botones que el original: GitHub, Actualizar, Instalar y Notas; y también se instala sola al abrir el launcher.",
                    "actualizar.cmd publica cada build nueva en el fork (rama mi-version + larp.exe con su huella).",
                    "Arreglado: «Actualizar» con la instalación automática desactivada no terminaba de instalar.",
                ],
            ),
            (
                "v0.5.0",
                &[
                    "Nuevo: «Larp original» en Lanzar, con la última versión oficial para Windows NVIDIA.",
                    "Botones: GitHub (repositorio oficial), Actualizar (busca y si hay nueva la instala), Instalar y Notas en GitHub.",
                    "Al abrir el launcher busca versión oficial nueva y la instala sola (se puede desactivar). No cambia tu versión activa.",
                    "Cada descarga se comprueba con las huellas SHA-256 que publica el proyecto; si no coinciden, no se instala.",
                ],
            ),
            (
                "v0.4.0",
                &[
                    "Nuevo: «Añadir build» en Lanzar. Elige cualquier .exe (con el explorador, pegando la ruta o con los atajos a tu código y a la instalación CNF), ponle nombre y descripción.",
                    "Cada versión se puede editar (nombre y descripción), abrir su carpeta o borrar desde su página.",
                    "Lanzar muestra todas tus versiones, no solo las cuatro primeras.",
                    "Si el exe ya estaba guardado, te dice con qué nombre en vez de duplicarlo.",
                ],
            ),
            (
                "v0.3.0",
                &[
                    "Menú agrupado: «Lanzar» muestra tus versiones; cada una tiene su página con «Jugar con esta versión».",
                    "Nuevo: Notas de la versión.",
                    "Nuevo: Partidas, con copias de seguridad y restaurar (antes de restaurar se guardan las actuales).",
                    "Nuevo: Mods, para activar y desactivar los .dll / .asi de la carpeta mods sin borrarlos.",
                    "Nuevo: Carpetas, con accesos a todas las carpetas del juego.",
                    "Botón Salir y número de versión abajo del menú.",
                ],
            ),
            (
                "v0.2.0",
                &[
                    "Rediseño: tema oscuro, menú lateral y tarjetas.",
                    "Ajustes del juego con perfiles rápidos (Rendimiento, Equilibrado, Fluidez visual, Calidad).",
                    "Build propia: buscar novedades oficiales y «Actualizar y compilar».",
                    "Diagnóstico: FPS, tirones, RAM y VRAM de cada partida.",
                ],
            ),
            (
                "v0.1.0",
                &[
                    "Primera versión: Jugar (Series S / X) y Versiones (guardar, activar, borrar).",
                    "Los lanzadores preparan solos los efectos gráficos tras un larp.exe nuevo y guardan el log de cada partida.",
                ],
            ),
        ];
        for (version, items) in notes {
            theme::card(ui, |ui| {
                theme::section(ui, version);
                for item in *items {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("•").color(ACCENT));
                        ui.label(*item);
                    });
                }
            });
            ui.add_space(8.0);
        }
    }

    // ---------------------------------------------------------------- Larp original / Nuestra build

    /// Busca la última de la fuente `i`; con `install_new`, la instala si no la tienes.
    fn check_canal(&mut self, i: usize, install_new: bool) {
        if self.canales[i].rx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        oficial::check(self.root.clone(), self.canales[i].fuente, install_new, tx);
        let c = &mut self.canales[i];
        c.rx = Some(rx);
        c.instala = install_new;
        c.progress = Some(if install_new {
            "Buscando versión nueva…".into()
        } else {
            "Consultando GitHub…".into()
        });
    }

    fn install_canal(&mut self, i: usize, r: Release) {
        if self.canales[i].rx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let root = self.root.clone();
        std::thread::spawn(move || {
            let out = oficial::install(&root, &r, &tx);
            let _ = tx.send(oficial::Msg::Installed(out));
        });
        let c = &mut self.canales[i];
        c.rx = Some(rx);
        c.instala = true;
        c.progress = Some("Empezando la descarga…".into());
    }

    /// La fuente `i` tiene una versión más nueva que no tienes instalada.
    fn canal_nueva(&self, i: usize) -> bool {
        match &self.canales[i].latest {
            Some(Ok(r)) => !self
                .versions
                .iter()
                .any(|v| v.info.oficial.as_deref() == Some(r.tag.as_str())),
            _ => false,
        }
    }

    /// El enlace de vuelta a la lista de builds, encima del título.
    fn volver_builds(&mut self, ui: &mut egui::Ui) {
        if ui
            .add(egui::Button::new(RichText::new("←  Builds").size(13.0).color(MUTED)).frame(false))
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            self.open_page(Page::Versiones);
        }
    }

    fn page_canal(&mut self, ui: &mut egui::Ui, i: usize) {
        self.volver_builds(ui);
        let fuente = self.canales[i].fuente;
        let (title, sub, label_last, label_mine, auto_text) = match fuente {
            Fuente::Oficial => (
                "Larp original",
                "La versión oficial de LarpCity para Windows NVIDIA, tal cual la publican en GitHub.",
                "ÚLTIMA VERSIÓN OFICIAL",
                "Oficiales instaladas",
                "Instalar sola cada versión oficial nueva al abrir el launcher",
            ),
            _ => (
                "Nuestra build",
                "Tu versión del emulador, publicada en tu fork de GitHub: lo último oficial más nuestros arreglos.",
                "ÚLTIMA VERSIÓN PUBLICADA",
                "Builds nuestras instaladas",
                "Instalar sola cada build nuestra nueva al abrir el launcher",
            ),
        };
        theme::title(ui, title, sub);
        let busy = self.canales[i].progress.clone();
        let latest = self.canales[i].latest.clone();
        let installed_latest = match &latest {
            Some(Ok(r)) => self
                .versions
                .iter()
                .position(|v| v.info.oficial.as_deref() == Some(r.tag.as_str())),
            _ => None,
        };
        theme::card(ui, |ui| {
            ui.label(RichText::new(label_last).size(12.0).color(MUTED).strong());
            match &latest {
                Some(Ok(r)) => {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&r.tag).size(22.0).strong());
                        if r.prueba {
                            theme::chip(ui, "de prueba", WARN);
                        }
                        if installed_latest.is_some() {
                            theme::chip(ui, "INSTALADA", GOOD);
                        } else {
                            theme::chip(ui, "NUEVA", ACCENT);
                        }
                    });
                    ui.label(
                        RichText::new(format!("{} · publicada {}", r.nombre, r.fecha)).color(MUTED),
                    );
                }
                Some(Err(e)) => {
                    ui.label(RichText::new(format!("No pude consultar GitHub: {e}")).color(BAD));
                }
                None => {
                    ui.label(RichText::new("Consultando…").color(MUTED));
                }
            }
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                let url = fuente.url();
                if ui
                    .add(egui::Button::new(RichText::new("🐙  GitHub").strong()))
                    .on_hover_text(&url)
                    .clicked()
                {
                    oficial::open_url(&url);
                }
                if ui
                    .add_enabled(busy.is_none(), egui::Button::new("🔄  Actualizar"))
                    .on_hover_text("Busca si hay una versión nueva y, si la hay, la instala")
                    .clicked()
                {
                    self.check_canal(i, true);
                }
                match (&latest, installed_latest) {
                    (Some(Ok(_)), Some(j)) => {
                        if ui.add(theme::primary("▶  Jugar con ella", 15.0)).clicked() {
                            self.open_page(Page::Lanzar(j));
                        }
                    }
                    (Some(Ok(r)), None) => {
                        if ui
                            .add_enabled(busy.is_none(), theme::primary("⬇  Instalar", 15.0))
                            .clicked()
                        {
                            self.install_canal(i, r.clone());
                        }
                    }
                    _ => {
                        ui.add_enabled(false, theme::primary("⬇  Instalar", 15.0));
                    }
                }
                if let Some(Ok(r)) = &latest {
                    if ui.button("📄  Notas en GitHub").clicked() {
                        oficial::open_url(&r.page_url);
                    }
                }
            });
            if let Some(t) = &busy {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new(t).color(ACCENT));
                });
            }
            ui.add_space(10.0);
            let auto = if i == 0 {
                &mut self.config.auto_oficial
            } else {
                &mut self.config.auto_mia
            };
            if ui.checkbox(auto, auto_text).changed() {
                self.save_config();
            }
            let help = match fuente {
                Fuente::Oficial => {
                    "Instalar descarga el paquete oficial (unos 18 MB), comprueba sus huellas SHA-256 con las publicadas \
                                    y lo guarda como una versión más. No cambia la versión con la que juegas hasta que tú la elijas."
                }
                _ => {
                    "Cada vez que «Actualizar y compilar» (en Build propia) sale bien, la build se publica en tu fork y \
                                aparece aquí. Instalar la descarga (unos 18 MB), comprueba su huella y la guarda como una versión más."
                }
            };
            ui.label(RichText::new(help).size(12.5).color(MUTED));
        });
        ui.add_space(10.0);
        let mine: Vec<(usize, Version)> = self
            .versions
            .iter()
            .cloned()
            .enumerate()
            .filter(|(_, v)| v.info.oficial.as_deref().is_some_and(|t| fuente.matches(t)))
            .collect();
        theme::card(ui, |ui| {
            theme::section(ui, label_mine);
            if mine.is_empty() {
                ui.label(RichText::new("Ninguna todavía.").color(MUTED));
            }
            for (j, v) in &mine {
                let active = self.active_hash.as_deref() == Some(v.info.sha256.as_str());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&v.info.nombre).strong());
                    if active {
                        theme::chip(ui, "ACTIVA", GOOD);
                    }
                    ui.label(
                        RichText::new(v.info.oficial.clone().unwrap_or_default())
                            .size(12.5)
                            .color(MUTED),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Abrir").clicked() {
                            self.open_page(Page::Lanzar(*j));
                        }
                    });
                });
            }
        });
    }

    // ---------------------------------------------------------------- Añadir build

    fn page_anadir(&mut self, ui: &mut egui::Ui) {
        self.volver_builds(ui);
        theme::title(
            ui,
            "Añadir build",
            "Guarda cualquier larp.exe como versión: una descargada, una compilada a mano o la de otra carpeta.",
        );
        let mut add = false;
        theme::card(ui, |ui| {
            ui.label(RichText::new("ARCHIVO").size(12.0).color(MUTED).strong());
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.add_path)
                        .hint_text("Ruta del .exe")
                        .desired_width(ui.available_width() - 130.0),
                );
                if ui.button("📂  Buscar…").clicked() {
                    if let Some(f) = rfd::FileDialog::new()
                        .add_filter("Programa", &["exe"])
                        .set_title("Elige el larp.exe")
                        .pick_file()
                    {
                        self.add_path = f.display().to_string();
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label(RichText::new("Atajos:").size(12.5).color(MUTED));
                let own = PathBuf::from(build::REPO)
                    .join("target")
                    .join("release")
                    .join("larp.exe");
                if ui
                    .add_enabled(
                        own.is_file(),
                        egui::Button::new("Mi código (target\\release)"),
                    )
                    .on_hover_text(own.display().to_string())
                    .clicked()
                {
                    self.add_path = own.display().to_string();
                }
                let cnf =
                    PathBuf::from(r"C:\Users\samue\AppData\Local\CNF-Larp-Community\bin\larp.exe");
                if ui
                    .add_enabled(cnf.is_file(), egui::Button::new("Instalación CNF"))
                    .on_hover_text(cnf.display().to_string())
                    .clicked()
                {
                    self.add_path = cnf.display().to_string();
                }
            });
            let path = PathBuf::from(self.add_path.trim().trim_matches('"'));
            if !self.add_path.trim().is_empty() {
                match std::fs::metadata(&path) {
                    Ok(m) if m.is_file() => {
                        let when = m
                            .modified()
                            .ok()
                            .map(|t| {
                                chrono::DateTime::<chrono::Local>::from(t)
                                    .format("%Y-%m-%d %H:%M")
                                    .to_string()
                            })
                            .unwrap_or_default();
                        ui.label(
                            RichText::new(format!(
                                "✔ {:.1} MB · modificado {when}",
                                m.len() as f64 / 1048576.0
                            ))
                            .size(12.5)
                            .color(GOOD),
                        );
                    }
                    _ => {
                        ui.label(
                            RichText::new("✖ No encuentro ese archivo")
                                .size(12.5)
                                .color(BAD),
                        );
                    }
                }
            }
            ui.add_space(10.0);
            ui.label(RichText::new("NOMBRE").size(12.0).color(MUTED).strong());
            ui.add(
                egui::TextEdit::singleline(&mut self.add_name)
                    .hint_text("Por ejemplo: Oficial rc.4")
                    .desired_width(f32::INFINITY),
            );
            ui.add_space(6.0);
            ui.label(
                RichText::new("DESCRIPCIÓN (opcional)")
                    .size(12.0)
                    .color(MUTED)
                    .strong(),
            );
            ui.add(
                egui::TextEdit::multiline(&mut self.add_desc)
                    .hint_text("Qué lleva, de dónde sale…")
                    .desired_rows(3)
                    .desired_width(f32::INFINITY),
            );
            ui.add_space(12.0);
            let ready = path.is_file() && !self.add_name.trim().is_empty();
            if ui
                .add_enabled(ready, theme::primary("➕  Añadir a mis versiones", 16.0))
                .clicked()
            {
                add = true;
            }
            ui.label(RichText::new("Se guarda una copia del exe: puedes borrar o mover el original después. No se activa sola.").size(12.5).color(MUTED));
        });
        if add {
            let path = PathBuf::from(self.add_path.trim().trim_matches('"'));
            match versions::add(&self.root, &path, &self.add_name, &self.add_desc) {
                Ok(v) => {
                    self.say(
                        true,
                        format!("Añadida «{}». Está en Lanzar.", v.info.nombre),
                    );
                    self.add_path.clear();
                    self.add_name.clear();
                    self.add_desc.clear();
                    self.refresh();
                    if let Some(j) = self.versions.iter().position(|x| x.dir == v.dir) {
                        self.open_page(Page::Lanzar(j));
                    }
                }
                Err(e) => self.say(false, format!("No se pudo añadir: {e}")),
            }
        }
    }

    // ---------------------------------------------------------------- Lanzar una versión

    fn console_picker(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new("CONSOLA").size(12.0).color(MUTED).strong());
        ui.horizontal(|ui| {
            let before = self.config.consola;
            for (c, title, sub) in [
                (
                    Consola::SeriesS,
                    "Series S",
                    "Recomendada para 8 GB de VRAM",
                ),
                (Consola::SeriesX, "Series X", "Más detalle, más memoria"),
            ] {
                let selected = self.config.consola == c;
                let r = egui::Frame::new()
                    .fill(if selected {
                        theme::ACCENT_DIM
                    } else {
                        theme::CARD_HI
                    })
                    .stroke(Stroke::new(1.5, if selected { ACCENT } else { LINE }))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::symmetric(16, 10))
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
    }

    fn poner_child(&mut self, child: Child) {
        self.child = Some(child);
        self.child_desde = Instant::now();
        self.larp_visto = false;
        self.sin_larp = 0;
        self.running = true;
    }

    /// Botón rojo para cerrar el juego a la fuerza, con un segundo clic para confirmar.
    fn boton_detener(&mut self, ui: &mut egui::Ui, alto: f32, corto: bool) {
        let armado = self
            .detener_desde
            .is_some_and(|t| t.elapsed() < Duration::from_secs(4));
        let texto = match (armado, corto) {
            (true, true) => "¿Seguro?",
            (true, false) => "¿Seguro? Pulsa otra vez",
            (false, true) => "⏹",
            (false, false) => "⏹  Detener",
        };
        let b = egui::Button::new(
            RichText::new(texto)
                .color(Color32::WHITE)
                .strong()
                .size(if corto { 13.0 } else { 15.0 }),
        )
        .fill(if armado {
            Color32::from_rgb(0xC9, 0x2A, 0x2A)
        } else {
            Color32::from_rgb(0x8A, 0x22, 0x26)
        })
        .corner_radius(CornerRadius::same(6))
        .min_size(egui::vec2(0.0, alto));
        let r = ui
            .add(b)
            .on_hover_text("Cierra el juego y su consola. Lo que no esté guardado se pierde.");
        if armado {
            ui.ctx().request_repaint_after(Duration::from_millis(500));
        }
        if !r.clicked() {
            return;
        }
        if !armado {
            self.detener_desde = Some(Instant::now());
            return;
        }
        self.detener_desde = None;
        match play::detener(&self.root, self.child.as_mut()) {
            Ok(()) => self.say(true, "Juego detenido."),
            Err(e) => self.say(false, format!("No se pudo detener: {e}")),
        }
        self.child = None;
        // Que la siguiente comprobación se haga ya y diga «La partida terminó».
        self.last_check = Instant::now() - Duration::from_secs(10);
    }

    fn start_game(&mut self) {
        match {
            // Una copia de las partidas en cada partida; si falla, se juega igual.
            if !play::larp_running() {
                let _ = saves::copia_al_jugar(&self.root);
            }
            play::start(&self.root, self.config.consola)
        } {
            Ok(child) => {
                self.poner_child(child);
                self.say(
                    true,
                    format!(
                        "Arrancando como {}. Los mensajes salen en la consola.",
                        self.config.consola.nombre()
                    ),
                );
            }
            Err(e) => self.say(false, format!("No se pudo arrancar: {e}")),
        }
    }

    fn page_lanzar(&mut self, ui: &mut egui::Ui, i: usize) {
        let Some(v) = self.versions.get(i).cloned() else {
            theme::title(ui, "Lanzar", "Esa versión ya no está.");
            return;
        };
        let active = self.active_hash.as_deref() == Some(v.info.sha256.as_str());
        self.volver_builds(ui);
        let lista = if versions::preparada(&self.root, &v.info.sha256) {
            "efectos ya preparados"
        } else {
            "la primera partida preparará los efectos (unos minutos)"
        };
        theme::title(
            ui,
            &v.info.nombre,
            &format!(
                "{} · Guardada el {} · {lista}",
                versions::Tipo::de(&v.info).texto(),
                v.info.fecha
            ),
        );
        if self.editing.as_ref() == Some(&v.dir) {
            let mut done = None;
            theme::card(ui, |ui| {
                theme::section(ui, "Editar versión");
                ui.label(RichText::new("Nombre").size(12.5).color(MUTED));
                ui.add(
                    egui::TextEdit::singleline(&mut self.edit_name).desired_width(f32::INFINITY),
                );
                ui.add_space(4.0);
                ui.label(RichText::new("Descripción").size(12.5).color(MUTED));
                ui.add(
                    egui::TextEdit::multiline(&mut self.edit_desc)
                        .desired_rows(3)
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.add(theme::primary("💾  Guardar", 15.0)).clicked() {
                        done = Some(true);
                    }
                    if ui.button("Cancelar").clicked() {
                        done = Some(false);
                    }
                });
            });
            match done {
                Some(true) => {
                    match versions::rename(&v, &self.edit_name, &self.edit_desc) {
                        Ok(n) => {
                            self.say(true, format!("Guardado: «{}».", n.info.nombre));
                            self.editing = None;
                        }
                        Err(e) => self.say(false, format!("No se pudo guardar: {e}")),
                    }
                    self.refresh();
                    if let Some(j) = self.versions.iter().position(|x| x.dir == v.dir) {
                        self.page = Page::Lanzar(j);
                    }
                }
                Some(false) => self.editing = None,
                None => {}
            }
            ui.add_space(10.0);
        } else {
            ui.horizontal(|ui| {
                if ui.button("✏  Editar nombre y descripción").clicked() {
                    self.editing = Some(v.dir.clone());
                    self.edit_name = v.info.nombre.clone();
                    self.edit_desc = v.info.descripcion.clone();
                }
                if ui.button("📁  Abrir su carpeta").clicked() {
                    play::open_folder(&v.dir);
                }
                if !active {
                    if self.confirm_delete.as_ref() == Some(&v.dir) {
                        if ui
                            .button(RichText::new("¿Seguro? Borrar").color(BAD))
                            .clicked()
                        {
                            self.confirm_delete = None;
                            match versions::delete(&self.root, &v) {
                                Ok(()) => self.say(true, format!("Borrada «{}».", v.info.nombre)),
                                Err(e) => self.say(false, format!("No se pudo borrar: {e}")),
                            }
                            self.refresh();
                            self.page = Page::Versiones;
                        }
                    } else if ui.button("🗑  Borrar").clicked() {
                        self.confirm_delete = Some(v.dir.clone());
                    }
                }
            });
            ui.add_space(8.0);
        }
        if self.page != Page::Lanzar(i) && self.page == Page::Versiones {
            return;
        }
        theme::card(ui, |ui| {
            ui.horizontal(|ui| {
                if active {
                    theme::chip(ui, "ACTIVA", GOOD);
                } else {
                    theme::chip(ui, "No activa", MUTED);
                }
            });
            ui.add_space(6.0);
            if !v.info.descripcion.is_empty() {
                ui.label(&v.info.descripcion);
            }
            ui.label(
                RichText::new(format!("SHA-256: {}", v.info.sha256))
                    .size(11.5)
                    .monospace()
                    .color(MUTED),
            );
            ui.add_space(14.0);
            self.console_picker(ui);
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                let label = if self.running {
                    "Juego abierto"
                } else {
                    "▶   JUGAR CON ESTA VERSIÓN"
                };
                let b = theme::primary(label, 20.0).min_size(egui::vec2(330.0, 54.0));
                let jugar = ui.add_enabled(!self.running, b).clicked();
                if self.running {
                    self.boton_detener(ui, 54.0, false);
                }
                if jugar {
                    let ok = active
                        || match versions::activate(&self.root, &v) {
                            Ok(()) => {
                                self.say(true, format!("Activada «{}».", v.info.nombre));
                                true
                            }
                            Err(e) => {
                                self.say(false, format!("No se pudo activar: {e}"));
                                false
                            }
                        };
                    self.refresh();
                    if ok {
                        self.start_game();
                    }
                }
                if !active
                    && ui
                        .add_enabled(!self.running, egui::Button::new("Solo activar"))
                        .clicked()
                {
                    match versions::activate(&self.root, &v) {
                        Ok(()) => self.say(
                            true,
                            format!("Activada «{}». La próxima partida la usará.", v.info.nombre),
                        ),
                        Err(e) => self.say(false, format!("No se pudo activar: {e}")),
                    }
                    self.refresh();
                }
            });
            if !active {
                ui.label(
                    RichText::new("Al jugar con una versión nueva, primero se preparan los efectos gráficos (el juego se abre y se cierra solo una vez).")
                        .size(12.5)
                        .color(MUTED),
                );
            }
        });
        ui.add_space(10.0);
        let mine: Vec<Session> = self
            .sessions()
            .iter()
            .filter(|s| {
                !s.commit.is_empty()
                    && v.info
                        .descripcion
                        .contains(&s.commit[..7.min(s.commit.len())])
            })
            .cloned()
            .collect();
        if !mine.is_empty() {
            theme::card(ui, |ui| {
                theme::section(ui, "Partidas con esta versión");
                for s in mine.iter().take(5) {
                    ui.label(format!(
                        "{} · {:.0} min · {:.1} FPS · {} tirones",
                        s.fecha,
                        s.minutos,
                        s.fps_media.unwrap_or(0.0),
                        s.tirones
                    ));
                }
            });
        }
    }

    // ---------------------------------------------------------------- Tu PC

    fn detectar_pc(&mut self) {
        let (tx, rx) = mpsc::channel();
        let juego = std::fs::read_to_string(self.root.join("game-dir.txt"))
            .ok()
            .map(|t| PathBuf::from(t.trim().trim_start_matches('\u{feff}')))
            .unwrap_or_else(|| self.root.clone());
        std::thread::spawn(move || {
            let _ = tx.send(pc::detectar(Some(&juego)));
        });
        self.pc_rx = Some(rx);
    }

    /// Una tarjeta de componente: icono, qué es, el veredicto y la explicación.
    fn tarjeta_componente(
        ui: &mut egui::Ui,
        icon: &str,
        que: &str,
        nombre: &str,
        v: &pc::Valoracion,
    ) {
        let (chip, color) = match v.nota {
            pc::Nota::Bien => ("✔ VA BIEN", GOOD),
            pc::Nota::Justo => ("● JUSTO", WARN),
            pc::Nota::Limita => ("▲ LIMITA", BAD),
        };
        theme::card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(icon).size(26.0));
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(que).size(12.0).color(MUTED).strong());
                        theme::chip(ui, chip, color);
                    });
                    ui.label(RichText::new(nombre).size(17.0).strong());
                    ui.add_space(2.0);
                    ui.label(RichText::new(&v.texto).size(13.0).color(MUTED));
                });
            });
        });
        ui.add_space(8.0);
    }

    fn page_pc(&mut self, ui: &mut egui::Ui) {
        theme::title(
            ui,
            "Tu PC",
            "Lo que tiene tu equipo, qué significa para el juego y los ajustes que mejor le van, explicados.",
        );
        if self.pc.is_none() && self.pc_rx.is_none() {
            self.detectar_pc();
        }
        if self.pc_rx.is_some() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(200));
            theme::card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Mirando los componentes de tu PC… (unos segundos)");
                });
            });
            return;
        }
        let pc = match self.pc.clone() {
            Some(Ok(pc)) => pc,
            Some(Err(e)) => {
                theme::card(ui, |ui| {
                    ui.label(
                        RichText::new(format!("No pude leer los componentes: {e}")).color(BAD),
                    );
                });
                if ui.button("↻  Volver a intentarlo").clicked() {
                    self.pc = None;
                }
                return;
            }
            None => return,
        };
        let rec = pc::recomendar(&pc);
        let gpu = pc.gpu.clone().unwrap_or_default();
        let nivel = pc::nivel_gpu(&gpu);

        // En resumen.
        let notas = [
            pc::valorar_cpu(&pc),
            pc::valorar_gpu(&pc),
            pc::valorar_ram(&pc),
            pc::valorar_disco(&pc),
        ];
        let limita: Vec<&str> = ["el procesador", "la gráfica", "la memoria RAM", "el disco"]
            .iter()
            .zip(&notas)
            .filter(|(_, v)| v.nota == pc::Nota::Limita)
            .map(|(n, _)| *n)
            .collect();
        let justo: Vec<&str> = ["el procesador", "la gráfica", "la memoria RAM", "el disco"]
            .iter()
            .zip(&notas)
            .filter(|(_, v)| v.nota == pc::Nota::Justo)
            .map(|(n, _)| *n)
            .collect();
        let y = |v: &[&str]| match v.len() {
            0 => String::new(),
            1 => v[0].to_string(),
            _ => format!("{} y {}", v[..v.len() - 1].join(", "), v[v.len() - 1]),
        };
        let resumen = if limita.is_empty() && justo.is_empty() {
            "Tu PC va sobrado para este juego. Los ajustes de abajo buscan la mejor imagen."
                .to_string()
        } else if limita.is_empty() {
            format!(
                "Tu PC mueve bien el juego; va justo en {}. Abajo tienes qué hacer con cada cosa.",
                y(&justo)
            )
        } else {
            format!(
                "Lo que más frena el juego en tu PC es {}{}. Los ajustes recomendados de abajo van a por eso: bajar la carga donde menos se nota para ganar FPS y quitar tirones.",
                y(&limita),
                if justo.is_empty() {
                    String::new()
                } else {
                    format!("; además va justo en {}", y(&justo))
                }
            )
        };
        theme::card(ui, |ui| {
            ui.horizontal(|ui| {
                theme::section(ui, "En resumen");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("↻  Volver a detectar").clicked() {
                        self.pc = None;
                    }
                });
            });
            ui.label(RichText::new(resumen).size(15.0));
            ui.add_space(4.0);
            ui.label(
                RichText::new(format!("{} · build {}", pc.windows, pc.windows_build))
                    .size(12.0)
                    .color(MUTED),
            );
        });
        ui.add_space(12.0);

        // Componentes.
        ui.label(RichText::new("Tus componentes").size(17.0).strong());
        ui.add_space(6.0);
        let mut tarjetas: Vec<(&str, String, String, pc::Valoracion)> = Vec::new();
        let mhz = if pc.cpu_mhz > 0 {
            format!(" · {:.1} GHz", pc.cpu_mhz as f64 / 1000.0)
        } else {
            String::new()
        };
        tarjetas.push((
            "🧠",
            "PROCESADOR".into(),
            format!("{}{mhz}", pc.cpu),
            notas[0].clone(),
        ));
        let vram = gpu
            .vram_mb
            .map(|m| format!(" · {:.0} GB", m as f64 / 1024.0))
            .unwrap_or_default();
        let drv = if gpu.driver.is_empty() {
            String::new()
        } else {
            format!(" · driver {}", gpu.driver)
        };
        tarjetas.push((
            "🎮",
            format!("GRÁFICA · GAMA {}", nivel.texto().to_uppercase()),
            format!("{}{vram}{drv}", gpu.nombre),
            notas[1].clone(),
        ));
        let modulos = match pc.ram_modulos {
            0 => String::new(),
            1 => " · 1 módulo".into(),
            n => format!(" · {n} módulos"),
        };
        tarjetas.push((
            "🧮",
            "MEMORIA RAM".into(),
            format!("{:.0} GB{modulos}", pc.ram_mb as f64 / 1024.0),
            notas[2].clone(),
        ));
        let disco = pc
            .disco_juego
            .as_ref()
            .map(|d| d.nombre.clone())
            .unwrap_or_else(|| "Desconocido".into());
        tarjetas.push(("💽", "DISCO DEL JUEGO".into(), disco, notas[3].clone()));
        let pantalla = pc
            .pantalla
            .map(|(w, h, hz)| format!("{w}×{h} · {hz} Hz"))
            .unwrap_or_else(|| "Desconocida".into());
        tarjetas.push(("🖥", "PANTALLA".into(), pantalla, pc::valorar_pantalla(&pc)));
        let ancho = ui
            .available_width()
            .min(ui.clip_rect().right() - ui.cursor().left() - 6.0);
        let cols = if ancho >= 760.0 { 2 } else { 1 };
        for fila in tarjetas.chunks(cols) {
            ui.horizontal_top(|ui| {
                let w = (ancho - 10.0 * (cols as f32 - 1.0)) / cols as f32;
                for (icon, que, nombre, v) in fila {
                    ui.allocate_ui_with_layout(
                        egui::vec2(w, 0.0),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_width(w);
                            Self::tarjeta_componente(ui, icon, que, nombre, v);
                        },
                    );
                }
            });
        }
        ui.add_space(4.0);

        // Recomendados.
        if self.settings.is_none() {
            self.settings = Some(GameSettings::load(&self.root));
        }
        let consola_rec = if rec.series_s {
            Consola::SeriesS
        } else {
            Consola::SeriesX
        };
        let mut aplicar = false;
        theme::card(ui, |ui| {
            ui.horizontal(|ui| {
                theme::section(ui, "Ajustes recomendados para tu PC");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    aplicar = ui
                        .add(theme::primary("✨  Aplicar recomendados", 15.0))
                        .on_hover_text("Pone estos valores en Ajustes del juego y la consola en Inicio. Los ajustes no se guardan hasta que pulses Guardar allí.")
                        .clicked();
                });
            });
            ui.label(
                RichText::new("Pensados para el mejor equilibrio entre FPS e imagen en tu equipo. «Ahora» es lo que tienes; ✔ cuando ya coincide.")
                    .size(12.5)
                    .color(MUTED),
            );
            ui.add_space(8.0);
            let s = self.settings.as_ref().and_then(|r| r.as_ref().ok());
            let fila = |ui: &mut egui::Ui,
                        nombre: &str,
                        ahora: &str,
                        recomendado: &str,
                        igual: bool,
                        por_que: &str| {
                ui.horizontal(|ui| {
                    let celda = |ui: &mut egui::Ui, w: f32, t: RichText| {
                        ui.allocate_ui_with_layout(
                            egui::vec2(w, 20.0),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.set_width(w);
                                ui.add(egui::Label::new(t).truncate());
                            },
                        );
                    };
                    celda(ui, 220.0, RichText::new(nombre).strong());
                    celda(
                        ui,
                        190.0,
                        RichText::new(format!("Ahora: {ahora}"))
                            .size(12.5)
                            .color(MUTED),
                    );
                    let t = RichText::new(if igual {
                        format!("✔ {recomendado}")
                    } else {
                        format!("→ {recomendado}")
                    })
                    .strong();
                    ui.label(if igual {
                        t.color(GOOD)
                    } else {
                        t.color(ACCENT)
                    });
                });
                ui.label(RichText::new(por_que).size(12.5).color(MUTED));
                ui.add_space(8.0);
            };
            fila(
                ui,
                "Consola",
                self.config.consola.nombre(),
                consola_rec.nombre(),
                self.config.consola == consola_rec,
                &rec.por_que_consola,
            );
            for a in &rec.ajustes {
                let ahora = s.and_then(|s| s.valor(a.key));
                let Some(ahora) = ahora else { continue };
                fila(
                    ui,
                    &GameSettings::nombre(a.key),
                    &GameSettings::texto_valor(a.key, &ahora),
                    &GameSettings::texto_valor(a.key, &a.valor),
                    ahora == a.valor,
                    &a.por_que,
                );
            }
            if let Some(s) = s {
                let bajos = s
                    .extra
                    .iter()
                    .zip(&s.extra_values)
                    .filter(|(o, v)| o.seccion == "untested" && v.as_str() != "default")
                    .count();
                if bajos > 0 {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(format!(
                            "ℹ  Tienes {bajos} gráficos «sin comprobar» cambiados a mano (en Ajustes del juego, abajo del todo). No se sabe qué hacen en PC, así que no los toco: si notas peor imagen sin ganar FPS, ponlos todos en «Por defecto» con su botón."
                        ))
                        .size(12.5)
                        .color(WARN),
                    );
                }
            }
        });
        if aplicar {
            let mut cambiados = 0;
            if let Some(Ok(s)) = self.settings.as_mut() {
                for a in &rec.ajustes {
                    if s.valor(a.key).as_deref() != Some(a.valor.as_str())
                        && s.poner(a.key, &a.valor)
                    {
                        cambiados += 1;
                    }
                }
            }
            if self.config.consola != consola_rec {
                self.config.consola = consola_rec;
                self.save_config();
                cambiados += 1;
            }
            self.say(
                true,
                if cambiados == 0 {
                    "Ya tenías todo como se recomienda.".to_string()
                } else {
                    format!("{cambiados} ajustes cambiados. Revísalos y pulsa Guardar.")
                },
            );
            // Sin `open_page`: recargaría los ajustes del archivo y se perderían los aplicados.
            self.page = Page::Ajustes;
            self.buscar_ajuste.clear();
        }
    }

    // ---------------------------------------------------------------- Partidas

    fn page_partidas(&mut self, ui: &mut egui::Ui) {
        theme::title(
            ui,
            "Partidas",
            "Tus partidas guardadas y sus copias de seguridad.",
        );
        if self.backups.is_none() {
            self.backups = Some(saves::list(&self.root));
        }
        let saves_dir = saves::saves_dir(&self.root);
        theme::card(ui, |ui| match &saves_dir {
            Some(dir) => {
                let (n, bytes) = saves::size(dir);
                ui.horizontal(|ui| {
                    theme::stat(ui, &n.to_string(), "archivos de partida", ACCENT);
                    ui.add_space(24.0);
                    theme::stat(
                        ui,
                        &format!("{:.0} KB", bytes as f64 / 1024.0),
                        "en total",
                        MUTED,
                    );
                });
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(theme::primary("💾  Hacer copia de seguridad", 15.0))
                        .clicked()
                    {
                        match saves::backup(&self.root, "manual") {
                            Ok(b) => self
                                .messages
                                .push((true, format!("Copia hecha: {}.", b.nombre))),
                            Err(e) => self.messages.push((false, e)),
                        }
                        self.backups = None;
                    }
                    if ui.button("📁  Abrir partidas").clicked() {
                        play::open_folder(dir);
                    }
                });
            }
            None => {
                ui.label(RichText::new("No encuentro la carpeta de partidas (data\\...\\saves). ¿Has jugado ya con esta carpeta?").color(WARN));
            }
        });
        ui.add_space(10.0);
        let backups = self.backups.clone().unwrap_or_default();
        self.sel_copias
            .retain(|d| backups.iter().any(|b| &b.dir == d));
        if self.sel_copias.is_empty() {
            self.confirm_papelera = false;
        }
        let mut restore = None;
        let mut papelera = false;
        let total: u64 = backups.iter().map(|b| b.bytes).sum();
        theme::card(ui, |ui| {
            ui.horizontal(|ui| {
                theme::section(ui, &format!("Copias de seguridad ({})", backups.len()));
                ui.label(
                    RichText::new(format!("{:.1} MB", total as f64 / 1_048_576.0))
                        .size(12.5)
                        .color(MUTED),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let n = self.sel_copias.len();
                    if n > 0 {
                        if self.confirm_papelera {
                            if ui.button("Cancelar").clicked() {
                                self.confirm_papelera = false;
                            }
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(format!("¿Seguro? Mandar {n} a la papelera"))
                                            .color(theme::TEXT),
                                    )
                                    .fill(theme::BAD.gamma_multiply(0.55)),
                                )
                                .clicked()
                            {
                                papelera = true;
                            }
                        } else {
                            if ui.button("Quitar selección").clicked() {
                                self.sel_copias.clear();
                            }
                            if ui
                                .button(
                                    RichText::new(format!("🗑  Enviar a la papelera ({n})"))
                                        .color(BAD),
                                )
                                .clicked()
                            {
                                self.confirm_papelera = true;
                            }
                        }
                    }
                });
            });
            ui.label(
                RichText::new("Se hace una copia sola cada vez que pulsas Jugar (se guardan las 10 últimas y una por día de la última semana), y otra al cambiar de build. Marca las que quieras quitar: van a la papelera de Windows, de donde puedes recuperarlas.")
                    .size(12.5)
                    .color(MUTED),
            );
            ui.add_space(8.0);
            if backups.is_empty() {
                ui.label(RichText::new("Aún no hay copias.").color(MUTED));
            }
            // Por días, de más nuevo a más viejo (la lista ya viene así).
            let hoy = chrono::Local::now().date_naive();
            let mut dias: Vec<(Option<chrono::NaiveDate>, Vec<&saves::Backup>)> = Vec::new();
            for b in &backups {
                match dias.last_mut() {
                    Some((f, v)) if *f == b.fecha => v.push(b),
                    _ => dias.push((b.fecha, vec![b])),
                }
            }
            for (fecha, copias) in &dias {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let todas = copias.iter().all(|b| self.sel_copias.contains(&b.dir));
                    let mut marcar = todas;
                    if ui
                        .checkbox(&mut marcar, "")
                        .on_hover_text("Marcar todas las de este día")
                        .changed()
                    {
                        for b in copias {
                            if marcar {
                                self.sel_copias.insert(b.dir.clone());
                            } else {
                                self.sel_copias.remove(&b.dir);
                            }
                        }
                    }
                    let titulo = saves::dia_texto(*fecha, hoy);
                    let titulo = if titulo == "Hoy" || titulo == "Ayer" {
                        titulo
                    } else {
                        let mut c = titulo.chars();
                        c.next()
                            .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
                            .unwrap_or_default()
                    };
                    ui.label(RichText::new(titulo).size(16.0).strong());
                    ui.label(
                        RichText::new(format!(
                            "· {} {}",
                            copias.len(),
                            if copias.len() == 1 { "copia" } else { "copias" }
                        ))
                        .color(MUTED),
                    );
                });
                let (r, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), 1.0),
                    egui::Sense::hover(),
                );
                ui.painter()
                    .hline(r.x_range(), r.center().y, Stroke::new(1.0, LINE));
                for b in copias {
                    let marcada = self.sel_copias.contains(&b.dir);
                    let fila = egui::Frame::new()
                        .fill(if marcada {
                            theme::ACCENT_DIM.gamma_multiply(0.6)
                        } else {
                            Color32::TRANSPARENT
                        })
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(6, 3))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let mut m = marcada;
                                if ui.checkbox(&mut m, "").changed() {
                                    if m {
                                        self.sel_copias.insert(b.dir.clone());
                                    } else {
                                        self.sel_copias.remove(&b.dir);
                                    }
                                }
                                ui.add_sized(
                                    [46.0, 20.0],
                                    egui::Label::new(RichText::new(&b.hora).strong()),
                                );
                                let color = match b.motivo.as_str() {
                                    "al-jugar" => ACCENT,
                                    "manual" => GOOD,
                                    "antes-de-restaurar" => WARN,
                                    _ => MUTED,
                                };
                                theme::chip(ui, &saves::motivo_texto(&b.motivo), color);
                                ui.label(
                                    RichText::new(format!(
                                        "{} archivos · {:.0} KB",
                                        b.archivos,
                                        b.bytes as f64 / 1024.0
                                    ))
                                    .size(12.5)
                                    .color(MUTED),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if self.confirm_restore.as_ref() == Some(&b.dir) {
                                            if ui.button("Cancelar").clicked() {
                                                self.confirm_restore = None;
                                            }
                                            if ui
                                                .button(
                                                    RichText::new("¿Seguro? Restaurar").color(WARN),
                                                )
                                                .clicked()
                                            {
                                                restore = Some((*b).clone());
                                            }
                                        } else if ui
                                            .add_enabled(
                                                !self.running,
                                                egui::Button::new("↺  Restaurar"),
                                            )
                                            .on_disabled_hover_text(
                                                "Cierra el juego para restaurar",
                                            )
                                            .clicked()
                                        {
                                            self.confirm_restore = Some(b.dir.clone());
                                        }
                                        if ui
                                            .button("📁")
                                            .on_hover_text("Abrir la carpeta de esta copia")
                                            .clicked()
                                        {
                                            play::open_folder(&b.dir);
                                        }
                                    },
                                );
                            });
                        });
                    let _ = fila;
                }
            }
            ui.add_space(6.0);
            ui.label(RichText::new("Restaurar guarda primero tus partidas actuales en otra copia, por si te arrepientes.").size(12.5).color(MUTED));
        });
        if let Some(b) = restore {
            self.confirm_restore = None;
            match saves::restore(&self.root, &b) {
                Ok(()) => self.messages.push((
                    true,
                    format!("Restaurada la copia de las {} ({}). Tus partidas de antes quedaron en una copia nueva.", b.hora, saves::motivo_texto(&b.motivo)),
                )),
                Err(e) => self.messages.push((false, e)),
            }
            self.backups = None;
        }
        if papelera {
            let dirs: Vec<PathBuf> = self.sel_copias.iter().cloned().collect();
            match saves::a_papelera(&dirs) {
                Ok(()) => self.messages.push((
                    true,
                    format!("{} copias enviadas a la papelera.", dirs.len()),
                )),
                Err(e) => self.messages.push((false, e)),
            }
            self.sel_copias.clear();
            self.confirm_papelera = false;
            self.backups = None;
        }
    }

    // ---------------------------------------------------------------- Mods

    fn page_mods(&mut self, ui: &mut egui::Ui) {
        theme::title(
            ui,
            "Mods",
            "Los .dll / .asi de la carpeta mods se cargan al arrancar el juego.",
        );
        let dir = self.root.join("mods");
        let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                let n = p
                    .file_name()
                    .map(|n| n.to_string_lossy().to_lowercase())
                    .unwrap_or_default();
                p.is_file()
                    && (n.ends_with(".dll")
                        || n.ends_with(".asi")
                        || n.ends_with(".dll.off")
                        || n.ends_with(".asi.off"))
            })
            .collect();
        files.sort();
        theme::card(ui, |ui| {
            if files.is_empty() {
                ui.label(
                    RichText::new(
                        "No hay mods. Copia aquí los .dll o .asi y aparecerán en esta lista.",
                    )
                    .color(MUTED),
                );
            }
            let mut toggle = None;
            for f in &files {
                let name = f.file_name().unwrap().to_string_lossy().to_string();
                let on = !name.ends_with(".off");
                ui.horizontal(|ui| {
                    let mut checked = on;
                    if ui
                        .add_enabled(!self.running, egui::Checkbox::new(&mut checked, ""))
                        .changed()
                    {
                        toggle = Some(f.clone());
                    }
                    ui.label(RichText::new(name.trim_end_matches(".off")).strong());
                    if on {
                        theme::chip(ui, "activo", GOOD);
                    } else {
                        theme::chip(ui, "desactivado", MUTED);
                    }
                });
            }
            if let Some(f) = toggle {
                let name = f.to_string_lossy().to_string();
                let to = match name.strip_suffix(".off") {
                    Some(base) => PathBuf::from(base),
                    None => PathBuf::from(format!("{name}.off")),
                };
                if let Err(e) = std::fs::rename(&f, &to) {
                    self.messages
                        .push((false, format!("No pude cambiar el mod: {e}")));
                }
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("📁  Abrir carpeta mods").clicked() {
                    let _ = std::fs::create_dir_all(&dir);
                    play::open_folder(&dir);
                }
            });
            ui.label(
                RichText::new(
                    "Desactivar un mod solo le cambia el nombre (añade .off); no se borra nada.",
                )
                .size(12.5)
                .color(MUTED),
            );
        });
    }

    // ---------------------------------------------------------------- Carpetas

    fn page_carpetas(&mut self, ui: &mut egui::Ui) {
        theme::title(
            ui,
            "Carpetas",
            "Accesos rápidos a todo lo que usa el juego.",
        );
        let game = std::fs::read_to_string(self.root.join("game-dir.txt"))
            .ok()
            .map(|t| PathBuf::from(t.trim().trim_start_matches('\u{feff}')));
        let mut folders: Vec<(&str, &str, PathBuf)> = vec![
            ("🎮", "Carpeta del launcher", self.root.clone()),
            (
                "🗂",
                "Versiones guardadas",
                versions::versions_dir(&self.root),
            ),
            ("💾", "Datos y partidas", self.root.join("data")),
            ("🛟", "Copias de seguridad", saves::backups_dir(&self.root)),
            ("📄", "Logs", self.root.join("logs")),
            ("🧩", "Mods", self.root.join("mods")),
            ("⚡", "Caché de shaders", self.root.join("cache")),
            ("🔧", "Código (mi-version)", PathBuf::from(build::REPO)),
        ];
        if let Some(g) = game {
            folders.insert(1, ("🕹", "Juego", g));
        }
        for (icon, name, path) in &folders {
            let exists = path.exists();
            let r = egui::Frame::new()
                .fill(theme::CARD)
                .stroke(Stroke::new(1.0, LINE))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::symmetric(16, 10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("{icon}  {name}")).size(15.5).strong());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let text = if exists {
                                path.display().to_string()
                            } else {
                                format!("{} (aún no existe)", path.display())
                            };
                            ui.add(
                                egui::Label::new(RichText::new(text).size(11.5).color(MUTED))
                                    .truncate(),
                            );
                        });
                    });
                })
                .response
                .interact(egui::Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if r.clicked() {
                let _ = std::fs::create_dir_all(path);
                play::open_folder(path);
            }
            ui.add_space(6.0);
        }
    }
}

/// Una cifra grande con, si hay partida anterior, la diferencia (verde si mejora).
fn stat_cmp(
    ui: &mut egui::Ui,
    value: &str,
    label: &str,
    color: Color32,
    diff: Option<f64>,
    higher_is_better: bool,
) {
    ui.vertical(|ui| {
        ui.set_min_width(118.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(value).size(24.0).strong().color(color));
            if let Some(d) = diff {
                if d.abs() >= 0.05 {
                    let good = (d > 0.0) == higher_is_better;
                    let txt = if d.abs() >= 100.0 {
                        format!("{:+.0}", d)
                    } else {
                        format!("{:+.1}", d)
                    };
                    ui.label(
                        RichText::new(format!("{} {}", if d > 0.0 { "▲" } else { "▼" }, txt))
                            .size(12.0)
                            .color(if good { GOOD } else { BAD }),
                    );
                }
            }
        });
        ui.label(RichText::new(label).size(12.0).color(MUTED));
    });
}

/// Gráfica de líneas simple: x en minutos de 0 a `x_max`, y de 0 a `y_max`. `hline` dibuja una
/// referencia (objetivo, presupuesto); `marks` pone puntos rojos abajo (tirones).
#[allow(clippy::too_many_arguments)]
fn chart(
    ui: &mut egui::Ui,
    w: f32,
    title: &str,
    x_max: f64,
    y_max: f64,
    unit: &str,
    series: &[(&str, Color32, Vec<(f64, f64)>)],
    hline: Option<f64>,
    marks: &[f64],
) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).strong());
        for (name, color, _) in series {
            ui.label(RichText::new(format!("━ {name}")).size(12.0).color(*color));
        }
    });
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 120.0), egui::Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, CornerRadius::same(6), theme::CARD_HI);
    let y_max = if y_max > 0.0 { y_max } else { 1.0 };
    let to = |x: f64, y: f64| {
        egui::pos2(
            rect.left() + (x / x_max).clamp(0.0, 1.0) as f32 * rect.width(),
            rect.bottom() - (y / y_max).clamp(0.0, 1.0) as f32 * (rect.height() - 6.0) - 3.0,
        )
    };
    for f in [0.25, 0.5, 0.75] {
        let y = rect.bottom() - f * rect.height();
        p.line_segment(
            [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
            Stroke::new(1.0, LINE),
        );
    }
    let font = egui::FontId::proportional(11.0);
    p.text(
        rect.left_top() + egui::vec2(4.0, 2.0),
        egui::Align2::LEFT_TOP,
        format!("{y_max:.0}{unit}"),
        font.clone(),
        MUTED,
    );
    p.text(
        rect.right_bottom() + egui::vec2(-4.0, -2.0),
        egui::Align2::RIGHT_BOTTOM,
        format!("{x_max:.0} min"),
        font.clone(),
        MUTED,
    );
    if let Some(h) = hline {
        let a = to(0.0, h);
        let b = to(x_max, h);
        p.line_segment([a, b], Stroke::new(1.0, WARN.gamma_multiply(0.6)));
        p.text(
            b + egui::vec2(-4.0, -2.0),
            egui::Align2::RIGHT_BOTTOM,
            format!("{h:.0}{unit}"),
            font.clone(),
            WARN,
        );
    }
    for (_, color, pts) in series {
        if pts.len() > 1 {
            let line: Vec<egui::Pos2> = pts.iter().map(|&(x, y)| to(x, y)).collect();
            p.add(egui::Shape::line(line, Stroke::new(1.6, *color)));
        }
    }
    for &m in marks {
        p.circle_filled(egui::pos2(to(m, 0.0).x, rect.bottom() - 5.0), 3.0, BAD);
    }
    if let Some(pos) = resp.hover_pos() {
        let x = ((pos.x - rect.left()) / rect.width()) as f64 * x_max;
        p.line_segment(
            [
                egui::pos2(pos.x, rect.top()),
                egui::pos2(pos.x, rect.bottom()),
            ],
            Stroke::new(1.0, MUTED),
        );
        let secs = (x * 60.0).round() as i64;
        let mut text = format!("{}:{:02}", secs / 60, secs % 60);
        for (name, _, pts) in series {
            if let Some(&(_, y)) = pts
                .iter()
                .min_by(|a, b| (a.0 - x).abs().total_cmp(&(b.0 - x).abs()))
            {
                text.push_str(&format!("   {name}: {y:.1}{unit}"));
            }
        }
        let anchor = if pos.x > rect.center().x {
            egui::Align2::RIGHT_TOP
        } else {
            egui::Align2::LEFT_TOP
        };
        let at = egui::pos2(
            if pos.x > rect.center().x {
                pos.x - 6.0
            } else {
                pos.x + 6.0
            },
            rect.top() + 4.0,
        );
        let galley_rect = p.text(
            at,
            anchor,
            &text,
            egui::FontId::proportional(12.0),
            Color32::WHITE,
        );
        p.rect_filled(
            galley_rect.expand(3.0),
            CornerRadius::same(4),
            Color32::from_black_alpha(200),
        );
        p.text(
            at,
            anchor,
            &text,
            egui::FontId::proportional(12.0),
            Color32::WHITE,
        );
    }
    ui.add_space(8.0);
}

// ---------------------------------------------------------------- ajustes generales

/// Un botón rojo (borrar); apagado si `on` es falso.
fn rojo(ui: &mut egui::Ui, on: bool, text: &str) -> bool {
    let b = egui::Button::new(RichText::new(text).color(Color32::WHITE).strong())
        .fill(if on {
            Color32::from_rgb(0xC9, 0x2A, 0x2A)
        } else {
            Color32::from_rgb(0x5A, 0x24, 0x28)
        })
        .corner_radius(CornerRadius::same(6))
        .min_size(egui::vec2(124.0, 30.0));
    ui.add_enabled(on, b).clicked()
}

/// Una fila: nombre y ruta a la izquierda, lo que añada `derecha` a la derecha.
fn fila(ui: &mut egui::Ui, nombre: &str, ruta: &str, derecha: impl FnOnce(&mut egui::Ui)) {
    // El ancho sin el margen y el borde del marco, para que no se salga de la tarjeta.
    let w = ui.available_width() - 30.0;
    egui::Frame::new()
        .fill(theme::CARD_HI)
        .stroke(Stroke::new(1.0, LINE))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(w);
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.set_max_width(ui.available_width() - 260.0);
                    ui.label(RichText::new(nombre).size(14.5).strong());
                    ui.add(
                        egui::Label::new(RichText::new(ruta).size(11.5).color(MUTED)).truncate(),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), derecha);
            });
        });
    ui.add_space(6.0);
}

impl App {
    fn medir(&mut self) {
        if self.alm_rx.is_some() {
            return;
        }
        self.alm_caches = almacen::caches(&self.root);
        let mut rutas: Vec<PathBuf> = self.alm_caches.iter().map(|c| c.ruta.clone()).collect();
        rutas.extend(self.versions.iter().map(|v| v.dir.clone()));
        rutas.push(saves::backups_dir(&self.root));
        rutas.push(self.root.join("logs"));
        self.alm_ocupado = Some("Midiendo…".into());
        self.alm_rx = Some(almacen::medir(rutas));
    }

    fn poll_general(&mut self) {
        if let Some(rx) = &self.alm_rx {
            let mut fin = false;
            let mut hecho = None;
            while let Ok(m) = rx.try_recv() {
                match m {
                    almacen::Msg::Tamanos(t) => {
                        self.alm_tamanos = t.into_iter().collect();
                        fin = true;
                    }
                    almacen::Msg::Hecho(r) => {
                        hecho = Some(r);
                        fin = true;
                    }
                }
            }
            if fin {
                self.alm_rx = None;
                self.alm_ocupado = None;
            }
            if let Some(r) = hecho {
                match r {
                    Ok(t) => {
                        self.alm_revert_versiones = None;
                        self.say(true, t);
                    }
                    Err(e) => {
                        if let Some(old) = self.alm_revert_versiones.take() {
                            self.config.carpeta_versiones = old;
                            self.save_config();
                        }
                        self.say(false, e);
                    }
                }
                self.refresh();
                self.medir();
            }
        }
        if let Some(rx) = &self.upd_rx {
            let mut msgs = Vec::new();
            while let Ok(m) = rx.try_recv() {
                msgs.push(m);
            }
            let mut fin = false;
            for m in msgs {
                match m {
                    autoupdate::Msg::Ultima(r) => {
                        let nueva = r
                            .as_ref()
                            .ok()
                            .filter(|r| autoupdate::es_nueva(&r.tag))
                            .map(|r| r.tag.clone());
                        // Sin instalación automática pendiente, termina aquí.
                        if nueva.is_none()
                            || !self.config.auto_launcher
                            || self.upd_estado.is_some()
                        {
                            fin = true;
                        }
                        self.upd_ultima = Some(r);
                        if self.upd_estado.is_some() {
                            self.upd_estado = None;
                        }
                    }
                    autoupdate::Msg::Instalado(r) => {
                        fin = true;
                        match r {
                            Ok(tag) => {
                                self.say(
                                    true,
                                    format!("Launcher actualizado a {tag}: se usa al reiniciarlo."),
                                );
                                self.upd_listo = Some(tag);
                            }
                            Err(e) => self.upd_estado = Some(Err(e)),
                        }
                    }
                }
            }
            if fin {
                self.upd_rx = None;
            }
        }
    }

    fn page_general(&mut self, ui: &mut egui::Ui) {
        ui.set_max_width(ui.available_width());
        theme::title(
            ui,
            "Ajustes generales",
            "El launcher: sus actualizaciones, dónde guarda las cosas y cuánto ocupan.",
        );
        self.card_actualizar(ui);
        ui.add_space(12.0);
        self.card_almacen(ui);
    }

    fn card_actualizar(&mut self, ui: &mut egui::Ui) {
        theme::card(ui, |ui| {
            theme::section(ui, "Actualizaciones del launcher");
            ui.horizontal(|ui| {
                let busy = self.upd_rx.is_some();
                let b = theme::primary(
                    if busy {
                        "Buscando…"
                    } else {
                        "Buscar actualizaciones"
                    },
                    15.0,
                )
                .min_size(egui::vec2(210.0, 38.0));
                if ui.add_enabled(!busy, b).clicked() {
                    self.upd_estado = Some(Ok("buscando".into()));
                    self.upd_rx = Some(autoupdate::buscar(false));
                }
                ui.add_space(8.0);
                let label = format!(
                    "Actualización automática: {}",
                    if self.config.auto_launcher {
                        "SÍ"
                    } else {
                        "NO"
                    }
                );
                if ui
                    .checkbox(
                        &mut self.config.auto_launcher,
                        RichText::new(label).strong(),
                    )
                    .changed()
                {
                    self.save_config();
                }
                ui.add_space(8.0);
                ui.label(RichText::new(format!("Versión actual: {LAUNCHER_VERSION}")).color(MUTED));
            });
            ui.add_space(6.0);
            if let Some(tag) = self.upd_listo.clone() {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "✔ Ya está descargada la {tag}. Se usará al abrir el launcher otra vez."
                        ))
                        .color(GOOD),
                    );
                    if ui.add(theme::primary("↻ Reiniciar ahora", 14.0)).clicked() {
                        autoupdate::reiniciar();
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
            } else if let Some(Err(e)) = &self.upd_estado {
                ui.label(RichText::new(format!("No se pudo actualizar: {e}")).color(BAD));
            } else if self.upd_rx.is_some() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new("Consultando GitHub…").color(MUTED));
                });
            } else {
                match self.upd_ultima.clone() {
                    Some(Ok(r)) if autoupdate::es_nueva(&r.tag) => {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!(
                                    "🆕 Hay una versión nueva: {} ({})",
                                    r.tag, r.fecha
                                ))
                                .color(WARN)
                                .strong(),
                            );
                            if ui.add(theme::primary("⬇ Instalar", 14.0)).clicked() {
                                self.upd_rx = Some(autoupdate::instalar_async(r.clone()));
                            }
                        });
                    }
                    Some(Ok(r)) => {
                        ui.label(
                            RichText::new(format!(
                                "✔ Tienes la última versión ({}, publicada el {}).",
                                r.tag, r.fecha
                            ))
                            .color(GOOD),
                        );
                    }
                    Some(Err(e)) => {
                        ui.label(RichText::new(e).color(MUTED));
                    }
                    None => {}
                }
            }
            ui.add_space(4.0);
            if ui.button("🐙 Ver en GitHub").clicked() {
                oficial::open_url(&Fuente::Launcher.url());
            }
            ui.label(RichText::new("Las versiones nuevas se descargan de github.com/SamHDQ/larp-launcher y se comprueba su huella antes de usarlas.").size(12.0).color(MUTED));
        });
    }

    /// Pide confirmación: el primer clic arma `clave`, el segundo (en «Sí») devuelve true.
    fn confirmar(&mut self, ui: &mut egui::Ui, clave: &str, pregunta: &str) -> bool {
        if self.alm_confirm.as_deref() != Some(clave) {
            return false;
        }
        let mut si = false;
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(pregunta).color(WARN));
            if ui
                .add(
                    egui::Button::new(RichText::new("Sí").color(Color32::WHITE).strong())
                        .fill(Color32::from_rgb(0xC9, 0x2A, 0x2A)),
                )
                .clicked()
            {
                si = true;
                self.alm_confirm = None;
            }
            if ui.button("Cancelar").clicked() {
                self.alm_confirm = None;
            }
        });
        ui.add_space(6.0);
        si
    }

    fn tam(&self, p: &Path) -> String {
        match self.alm_tamanos.get(p) {
            Some(b) => almacen::texto(*b),
            None => "…".into(),
        }
    }

    fn card_almacen(&mut self, ui: &mut egui::Ui) {
        let libre = self.alm_rx.is_none() && !self.running;
        theme::card(ui, |ui| {
            theme::section(ui, "Almacenamiento y caché");
            ui.label(
                RichText::new("Builds guardadas, caché de pipelines / shaders y carpetas personalizadas. Inicio limpio borra la caché para que todo se prepare de cero.")
                    .size(12.5)
                    .color(MUTED),
            );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if rojo(ui, libre, "Inicio limpio (restablecer)") {
                    self.alm_confirm = Some("limpio".into());
                }
                if ui
                    .add_enabled(
                        self.alm_rx.is_none(),
                        egui::Button::new("Actualizar tamaños").min_size(egui::vec2(140.0, 30.0)),
                    )
                    .clicked()
                {
                    self.medir();
                }
                if let Some(t) = &self.alm_ocupado {
                    ui.spinner();
                    ui.label(RichText::new(t).color(MUTED));
                }
                if self.running {
                    ui.label(RichText::new("Cierra el juego para borrar o mover.").color(WARN));
                }
            });
            ui.add_space(6.0);
            if self.confirmar(ui, "limpio", "¿Borrar toda la caché que usa Larp? Partidas, ajustes y versiones no se tocan; la próxima partida tardará en prepararse.") {
                self.alm_ocupado = Some("Haciendo inicio limpio…".into());
                self.alm_rx = Some(almacen::inicio_limpio(self.root.clone()));
            }

            // Carpetas personalizadas.
            let w = ui.available_width() - 30.0;
            egui::Frame::new()
                .fill(theme::CARD_HI)
                .stroke(Stroke::new(1.0, LINE))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    ui.set_width(w);
                    ui.label(RichText::new("Carpetas personalizadas").size(14.5).strong());
                    ui.add_space(4.0);
                    egui::Grid::new("carpetas_pers").num_columns(4).spacing([10.0, 8.0]).show(ui, |ui| {
                        for (i, nombre) in ["Carpeta de builds", "Caché de pipelines"].into_iter().enumerate() {
                            let actual = if i == 0 { versions::versions_dir(&self.root) } else { versions::cache_dir(&self.root) };
                            let propia = if i == 0 { self.config.carpeta_versiones.is_some() } else { self.config.carpeta_cache.is_some() };
                            ui.label(RichText::new(nombre).color(MUTED));
                            let mut t = actual.display().to_string();
                            ui.add_sized([320.0, 28.0], egui::TextEdit::singleline(&mut t).interactive(false)).on_hover_text(actual.display().to_string());
                            if ui.add_enabled(libre, egui::Button::new("Examinar…")).clicked() {
                                if let Some(d) = rfd::FileDialog::new().set_title(nombre).set_directory(&actual).pick_folder() {
                                    self.cambiar_carpeta(i, Some(d.display().to_string()));
                                }
                            }
                            if ui.add_enabled(libre && propia, egui::Button::new("Restablecer")).clicked() {
                                self.cambiar_carpeta(i, None);
                            }
                            ui.end_row();
                        }
                    });
                    ui.label(
                        RichText::new("Al cambiar la carpeta de builds se mueven allí las que tienes. Al cambiar la caché, la anterior se queda donde está (puedes vaciarla abajo) y la próxima partida prepara los efectos de nuevo.")
                            .size(11.5)
                            .color(MUTED),
                    );
                });
            ui.add_space(8.0);

            for c in self.alm_caches.clone() {
                let ruta = match &c.destino {
                    Some(d) => format!("{}  →  {}", c.ruta.display(), d.display()),
                    None => c.ruta.display().to_string(),
                };
                let clave = format!("cache:{}", c.ruta.display());
                let bytes = self.alm_tamanos.get(&c.ruta).copied().unwrap_or(0);
                let tam = self.tam(&c.ruta);
                let mut pedir = false;
                fila(ui, &c.nombre, &ruta, |ui| {
                    if rojo(ui, libre && bytes > 0, "Eliminar caché") {
                        pedir = true;
                    }
                    ui.label(RichText::new(tam).strong());
                });
                if pedir {
                    self.alm_confirm = Some(clave.clone());
                }
                let q = if c.propia {
                    "¿Vaciar la caché que usa Larp? La próxima partida preparará los efectos de cero.".to_string()
                } else {
                    format!(
                        "¿Vaciar «{}»? Es de otra instalación: esa la tendrá que volver a preparar.",
                        c.nombre
                    )
                };
                if self.confirmar(ui, &clave, &q) {
                    if c.propia {
                        let _ = std::fs::remove_file(self.root.join("bin").join("preparado.txt"));
                    }
                    self.alm_ocupado = Some(format!("Vaciando {}…", c.nombre));
                    self.alm_rx = Some(almacen::vaciar_async(c.ruta.clone()));
                }
            }

            ui.add_space(4.0);
            ui.label(
                RichText::new("Builds guardadas")
                    .size(14.0)
                    .strong()
                    .color(MUTED),
            );
            ui.add_space(4.0);
            let activa = self.active_hash.clone();
            for v in self.versions.clone() {
                let en_uso = activa.as_deref() == Some(v.info.sha256.as_str());
                let clave = format!("version:{}", v.dir.display());
                let tam = self.tam(&v.dir);
                let mut pedir = false;
                fila(ui, &v.info.nombre, &v.dir.display().to_string(), |ui| {
                    if en_uso {
                        ui.add_enabled(
                            false,
                            egui::Button::new("En uso").min_size(egui::vec2(124.0, 30.0)),
                        );
                    } else if rojo(ui, libre, "Borrar") {
                        pedir = true;
                    }
                    ui.label(RichText::new(tam).strong());
                });
                if pedir {
                    self.alm_confirm = Some(clave.clone());
                }
                if self.confirmar(
                    ui,
                    &clave,
                    &format!(
                        "¿Borrar la build «{}»? Se puede volver a descargar o añadir.",
                        v.info.nombre
                    ),
                ) {
                    match versions::delete(&self.root, &v) {
                        Ok(()) => self.say(true, format!("Borrada «{}».", v.info.nombre)),
                        Err(e) => self.say(false, e),
                    }
                    self.refresh();
                    self.medir();
                }
            }

            ui.add_space(4.0);
            ui.label(RichText::new("Otros").size(14.0).strong().color(MUTED));
            ui.add_space(4.0);
            for (nombre, ruta) in [
                (
                    "Copias de seguridad de partidas",
                    saves::backups_dir(&self.root),
                ),
                ("Registros (logs) y diagnósticos", self.root.join("logs")),
            ] {
                let tam = self.tam(&ruta);
                fila(ui, nombre, &ruta.display().to_string(), |ui| {
                    if ui
                        .add(egui::Button::new("📂 Abrir").min_size(egui::vec2(124.0, 30.0)))
                        .clicked()
                    {
                        play::open_folder(&ruta);
                    }
                    ui.label(RichText::new(tam).strong());
                });
            }
        });
    }

    /// `i`: 0 = carpeta de builds, 1 = caché. `nueva`: None vuelve a la de siempre.
    fn cambiar_carpeta(&mut self, i: usize, nueva: Option<String>) {
        if i == 0 {
            let antes = versions::versions_dir(&self.root);
            let old = self.config.carpeta_versiones.clone();
            self.config.carpeta_versiones = nueva;
            self.save_config();
            let despues = versions::versions_dir(&self.root);
            self.alm_revert_versiones = Some(old);
            self.alm_ocupado = Some("Moviendo las builds…".into());
            self.alm_rx = Some(almacen::mover_versiones_async(antes, despues));
        } else {
            self.config.carpeta_cache = nueva;
            self.save_config();
            let _ = std::fs::remove_file(self.root.join("bin").join("preparado.txt"));
            self.say(
                true,
                format!(
                    "La próxima partida usará la caché de {}.",
                    versions::cache_dir(&self.root).display()
                ),
            );
            self.medir();
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.poll();
        ui.ctx().request_repaint_after(Duration::from_secs(1));

        egui::Panel::left("menu")
            .exact_size(250.0)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(theme::SIDEBAR)
                    .inner_margin(Margin::symmetric(12, 0)),
            )
            .show(ui, |ui| self.sidebar(ui));

        egui::Panel::bottom("mensajes")
            .frame(
                egui::Frame::new()
                    .fill(theme::BG)
                    .inner_margin(Margin::symmetric(24, 8)),
            )
            .show(ui, |ui| {
                if let Some((ok, text)) = self.messages.last() {
                    ui.label(RichText::new(text).color(if *ok { MUTED } else { BAD }));
                } else {
                    ui.label(
                        RichText::new(self.root.display().to_string())
                            .size(12.0)
                            .color(MUTED),
                    );
                }
            });

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(theme::BG)
                    .inner_margin(Margin::symmetric(28, 20)),
            )
            .show(ui, |ui| {
                let mut area = egui::ScrollArea::vertical().auto_shrink([false, false]);
                // En Tu PC, después de detectar: antes la página es corta y el salto se perdería.
                let esperando =
                    self.page == Page::TuPc && (self.pc_rx.is_some() || self.pc.is_none());
                if !esperando && let Some(y) = self.scroll_inicial.take() {
                    area = area.vertical_scroll_offset(y);
                }
                area.show(ui, |ui| match self.page {
                    Page::Inicio => self.page_inicio(ui),
                    Page::Notas => self.page_notas(ui),
                    Page::Anadir => self.page_anadir(ui),
                    Page::Canal(i) => self.page_canal(ui, i),
                    Page::Externa(i) => self.page_externa(ui, i),
                    Page::Lanzar(i) => self.page_lanzar(ui, i),
                    Page::Partidas => self.page_partidas(ui),
                    Page::Mods => self.page_mods(ui),
                    Page::Carpetas => self.page_carpetas(ui),
                    Page::Versiones => self.page_versiones(ui),
                    Page::Ajustes => self.page_ajustes(ui),
                    Page::TuPc => self.page_pc(ui),
                    Page::Build => self.page_build(ui),
                    Page::Diagnostico => self.page_diagnostico(ui),
                    Page::General => self.page_general(ui),
                });
            });
    }
}
