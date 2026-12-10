// Sin consola negra detrás de la ventana en la versión final.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod play;
mod versions;

use std::path::PathBuf;

/// La carpeta Larp con la que trabaja el launcher: la suya si está dentro de una (tiene
/// `bin\launch.ps1`), si no la de pruebas.
fn find_root() -> PathBuf {
    if let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(PathBuf::from)) {
        if dir.join("bin").join("launch.ps1").is_file() {
            return dir;
        }
    }
    PathBuf::from(r"C:\Users\samue\Proyectos\larp-prueba")
}

fn main() -> eframe::Result {
    let root = find_root();
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("Larp Launcher")
            .with_inner_size([820.0, 560.0])
            .with_min_inner_size([640.0, 420.0]),
        ..Default::default()
    };
    eframe::run_native("Larp Launcher", options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, root)))))
}
