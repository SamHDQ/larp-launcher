//! La build propia: el código en `C:\Users\samue\Proyectos\larp`, rama `mi-version`. Muestra qué
//! cambios nuestros lleva encima de la oficial y cuántos oficiales nuevos hay; «Actualizar y
//! compilar» abre `actualizar.cmd` en una consola.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc;

const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub const REPO: &str = r"C:\Users\samue\Proyectos\larp";

#[derive(Clone, Debug, Default)]
pub struct Info {
    /// Nuestros cambios encima de origin/main: (commit corto, título).
    pub ours: Vec<(String, String)>,
    /// Cambios oficiales que aún no tenemos (según el último fetch).
    pub behind: usize,
    pub main: String,
    pub head: String,
    pub error: Option<String>,
}

fn git(args: &[&str]) -> Result<String, String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(REPO)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("no pude ejecutar git: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Lee el estado; con `fetch`, antes descarga las novedades oficiales (tarda unos segundos).
pub fn read(fetch: bool) -> Info {
    let mut info = Info::default();
    if !Path::new(REPO).join(".git").exists() {
        info.error = Some(format!("no encuentro el código en {REPO}"));
        return info;
    }
    if fetch {
        if let Err(e) = git(&["fetch", "-q", "origin"]) {
            info.error = Some(format!("no pude buscar novedades: {e}"));
        }
    }
    let log = git(&["log", "--format=%h%x09%s", "origin/main..mi-version"]).unwrap_or_default();
    info.ours = log
        .lines()
        .filter_map(|l| l.split_once('\t'))
        .map(|(h, s)| (h.into(), s.into()))
        .collect();
    info.behind = git(&["rev-list", "--count", "mi-version..origin/main"])
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(0);
    info.main = git(&[
        "log",
        "-1",
        "--format=%h %cd",
        "--date=format:%d/%m %H:%M",
        "origin/main",
    ])
    .unwrap_or_default();
    info.head = git(&["rev-parse", "--short", "mi-version"]).unwrap_or_default();
    info
}

/// Lee el estado en otro hilo; el resultado llega por el canal.
pub fn read_async(fetch: bool) -> mpsc::Receiver<Info> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(read(fetch));
    });
    rx
}

pub fn update_script(root: &Path) -> PathBuf {
    root.join("actualizar.cmd")
}

/// Abre actualizar.cmd en su consola (descarga, junta, compila, pasa tests e instala).
pub fn start_update(root: &Path) -> Result<(), String> {
    let script = update_script(root);
    if !script.is_file() {
        return Err(format!("no encuentro {}", script.display()));
    }
    Command::new("cmd")
        .arg("/c")
        .arg(&script)
        .current_dir(root)
        .creation_flags(CREATE_NEW_CONSOLE)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("no pude abrir actualizar.cmd: {e}"))
}
