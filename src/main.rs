// Sin consola negra detrás de la ventana en la versión final.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod almacen;
mod app;
mod autoupdate;
mod build;
mod diag;
mod externas;
mod oficial;
mod pc;
mod play;
mod saves;
mod settings;
mod theme;
mod versions;

use std::path::PathBuf;

/// La carpeta Larp con la que trabaja el launcher: la suya si está dentro de una (tiene
/// `bin\launch.ps1`), si no la de pruebas.
fn find_root() -> PathBuf {
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(PathBuf::from))
    {
        if dir.join("bin").join("launch.ps1").is_file() {
            return dir;
        }
    }
    PathBuf::from(r"C:\Users\samue\Proyectos\larp-prueba")
}

fn main() -> eframe::Result {
    let root = find_root();
    // `--alto=N`: ventana más alta (para capturas de pantalla de páginas largas).
    let alto = std::env::args()
        .find_map(|a| {
            a.strip_prefix("--alto=")
                .and_then(|v| v.parse::<f32>().ok())
        })
        .unwrap_or(700.0);
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("Larp Launcher")
            .with_icon(std::sync::Arc::new(
                eframe::icon_data::from_png_bytes(include_bytes!("../assets/icono-256.png"))
                    .unwrap_or_default(),
            ))
            .with_inner_size([1040.0, alto])
            .with_min_inner_size([860.0, 560.0]),
        ..Default::default()
    };
    // `--pagina=versiones` (o ajustes, build, diagnostico) abre directamente en ese apartado.
    let page = std::env::args().find_map(|a| a.strip_prefix("--pagina=").map(str::to_lowercase));
    eframe::run_native(
        "Larp Launcher",
        options,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, root, page.as_deref())))),
    )
}
