//! Lo que hace el instalador: una carpeta Larp nueva (lo último oficial completo, nuestra build
//! encima, nuestros scripts y la carpeta del juego) o una que ya existe (solo el launcher), y en los
//! dos casos el launcher, sus accesos directos y la entrada de «Aplicaciones instaladas» de Windows
//! para desinstalarlo. Todo por usuario: sin permisos de administrador.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::Sender;

use crate::oficial::{self, Fuente};
use crate::versions;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const CLAVE: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\LarpLauncher";
pub const VERSION: &str = "0.8.8";

/// Los archivos que lleva dentro el instalador (`crear-instalador.ps1` los pone en payload\).
pub const LAUNCHER: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/payload/LarpLauncher.exe"
));
const SCRIPTS: &[(&str, &[u8])] = &[
    (
        "bin/launch.ps1",
        include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/payload/launch.ps1")),
    ),
    (
        "bin/actualizar.ps1",
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/payload/actualizar.ps1"
        )),
    ),
    (
        "actualizar.cmd",
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/payload/actualizar.cmd"
        )),
    ),
    (
        "preparar.cmd",
        include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/payload/preparar.cmd")),
    ),
];
const OPTIONS: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/payload/options.ini"));

#[derive(Clone, Debug)]
pub enum Modo {
    /// Carpeta Larp nueva en `destino`, para el juego de `juego`.
    Nueva { destino: PathBuf, juego: PathBuf },
    /// Una carpeta Larp que ya funciona: solo se pone el launcher.
    Existente { destino: PathBuf },
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub modo: Modo,
    pub escritorio: bool,
    /// Accesos directos y entrada de desinstalar (no en las pruebas).
    pub registrar: bool,
}

pub enum Msg {
    Paso(String),
    Aviso(String),
    Fin(Result<PathBuf, String>),
}

/// Una carpeta Larp: tiene bin\launch.ps1.
pub fn es_larp(dir: &Path) -> bool {
    dir.join("bin").join("launch.ps1").is_file()
}

/// La carpeta del juego: tiene game_scarlett_master.exe.
pub fn es_juego(dir: &Path) -> bool {
    dir.join("game_scarlett_master.exe").is_file()
}

/// Dónde está instalado el launcher, según Windows (para actualizarlo en el mismo sitio).
pub fn instalado_en() -> Option<PathBuf> {
    let o = Command::new("reg")
        .args(["query", CLAVE, "/v", "InstallLocation"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&o.stdout);
    let line = text.lines().find(|l| l.contains("InstallLocation"))?;
    let path = line.split("REG_SZ").nth(1)?.trim();
    (!path.is_empty()).then(|| PathBuf::from(path))
}

/// Carpetas Larp que ya hay en este PC: la instalada y la de pruebas.
pub fn detectar() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(p) = instalado_en().filter(|p| es_larp(p)) {
        out.push(p);
    }
    if let Ok(home) = std::env::var("USERPROFILE") {
        for rel in [r"Proyectos\larp-prueba", "Larp"] {
            let p = Path::new(&home).join(rel);
            if es_larp(&p) && !out.contains(&p) {
                out.push(p);
            }
        }
    }
    out
}

pub fn destino_por_defecto() -> PathBuf {
    std::env::var("USERPROFILE")
        .map(|h| Path::new(&h).join("Larp"))
        .unwrap_or_else(|_| PathBuf::from(r"C:\Larp"))
}

fn paso(tx: &Sender<Msg>, t: impl Into<String>) {
    let _ = tx.send(Msg::Paso(t.into()));
}

/// Mueve el contenido de `from` dentro de `to` (sin sustituir lo que ya haya: datos del usuario).
fn mover_dentro(from: &Path, to: &Path) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(|e| e.to_string())?;
    for e in std::fs::read_dir(from)
        .map_err(|e| e.to_string())?
        .flatten()
    {
        let dst = to.join(e.file_name());
        if e.path().is_dir() {
            if dst.exists() {
                mover_dentro(&e.path(), &dst)?;
            } else {
                std::fs::rename(e.path(), &dst)
                    .map_err(|x| format!("no pude mover {}: {x}", dst.display()))?;
            }
        } else if !dst.exists()
            || e.file_name()
                .to_string_lossy()
                .eq_ignore_ascii_case("larp.exe")
        {
            if dst.exists() {
                let _ = std::fs::remove_file(&dst);
            }
            std::fs::rename(e.path(), &dst)
                .map_err(|x| format!("no pude mover {}: {x}", dst.display()))?;
        }
    }
    Ok(())
}

/// Lo último oficial completo, descargado, comprobado y descomprimido en `destino`.
fn instalar_oficial(destino: &Path, tx: &Sender<Msg>) -> Result<String, String> {
    paso(tx, "Buscando la última versión oficial en GitHub…");
    let r = oficial::latest(Fuente::Oficial)?;
    let full_name = r.zip_name.replace("-UPDATE.zip", "-FULL.zip");
    let full_url = r.zip_url.replace("-UPDATE.zip", "-FULL.zip");
    let work = destino.join("_instalacion");
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let sums_path = work.join("SHA256SUMS.txt");
    oficial::curl(&r.sums_url, &sums_path)?;
    let sums = std::fs::read_to_string(&sums_path).map_err(|e| e.to_string())?;
    paso(tx, format!("Descargando {full_name} (unos 130 MB)…"));
    let zip = work.join(&full_name);
    oficial::curl(&full_url, &zip)?;
    paso(tx, "Comprobando la huella del paquete oficial…");
    let want = oficial::sum_for(&sums, &full_name)
        .ok_or("SHA256SUMS.txt no trae la huella del paquete completo")?;
    if versions::sha256(&zip)
        .map_err(|e| e.to_string())?
        .to_uppercase()
        != want
    {
        return Err(
            "la huella del paquete oficial no coincide: descarga dañada o cambiada; no se instala"
                .into(),
        );
    }
    paso(tx, "Descomprimiendo…");
    let out = work.join("x");
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let o = Command::new(oficial::system32("tar.exe"))
        .arg("-xf")
        .arg(&zip)
        .arg("-C")
        .arg(&out)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("no pude ejecutar tar: {e}"))?;
    if !o.status.success() {
        return Err(format!(
            "no pude descomprimir: {}",
            String::from_utf8_lossy(&o.stderr).trim()
        ));
    }
    let larp = out.join("Larp");
    let exe = larp.join("bin").join("larp.exe");
    if let Some(want) = oficial::sum_for(&sums, "larp.exe") {
        if versions::sha256(&exe)
            .map_err(|e| e.to_string())?
            .to_uppercase()
            != want
        {
            return Err("la huella de larp.exe no coincide con la publicada; no se instala".into());
        }
    }
    mover_dentro(&larp, destino)?;
    let _ = std::fs::remove_dir_all(&work);
    Ok(r.tag)
}

/// Nuestra última build (del fork) en bin\larp.exe; la oficial queda guardada como versión.
fn instalar_nuestra(destino: &Path, tag_oficial: &str, tx: &Sender<Msg>) -> Result<(), String> {
    let exe = destino.join("bin").join("larp.exe");
    let mut v = versions::save(
        destino,
        &exe,
        &format!("Oficial {tag_oficial}"),
        "Instalada con el instalador del launcher.",
        None,
    )?;
    oficial::marcar(&mut v, tag_oficial)?;
    paso(
        tx,
        "Buscando nuestra última build en github.com/SamHDQ/larp…",
    );
    let r = oficial::latest(Fuente::Mia)?;
    let work = destino.join("_instalacion");
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let sums_path = work.join("SHA256SUMS.txt");
    oficial::curl(&r.sums_url, &sums_path)?;
    let sums = std::fs::read_to_string(&sums_path).map_err(|e| e.to_string())?;
    paso(tx, format!("Descargando nuestra build {}…", r.tag));
    let nueva = work.join("larp.exe");
    oficial::curl(&r.zip_url, &nueva)?;
    let want =
        oficial::sum_for(&sums, "larp.exe").ok_or("la versión no trae la huella de larp.exe")?;
    if versions::sha256(&nueva)
        .map_err(|e| e.to_string())?
        .to_uppercase()
        != want
    {
        return Err("la huella de nuestra build no coincide; se queda la oficial".into());
    }
    let commit = r.tag.rsplit('-').next().unwrap_or("");
    let mut v = versions::save(
        destino,
        &nueva,
        &format!("Nuestra build {commit}"),
        &format!("{} · instalada con el instalador", r.nombre),
        None,
    )?;
    oficial::marcar(&mut v, &r.tag)?;
    std::fs::copy(&nueva, &exe).map_err(|e| format!("no pude poner nuestra build en bin: {e}"))?;
    let _ = std::fs::remove_dir_all(&work);
    Ok(())
}

fn escribir(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(path, bytes).map_err(|e| format!("no pude escribir {}: {e}", path.display()))
}

/// Ejecuta `script` en PowerShell; los valores van como variables de entorno ($env:NOMBRE), así ninguna
/// ruta tiene que ir escapada dentro del script.
fn powershell(script: &str, env: &[(&str, &Path)]) -> Result<(), String> {
    let mut c = Command::new("powershell");
    c.args([
        "-NoProfile",
        "-ExecutionPolicy",
        "Bypass",
        "-Command",
        script,
    ])
    .creation_flags(CREATE_NO_WINDOW);
    for (k, v) in env {
        c.env(k, v);
    }
    let o = c.output().map_err(|e| e.to_string())?;
    if o.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&o.stderr).trim().to_string())
    }
}

fn accesos() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(appdata) = std::env::var("APPDATA") {
        out.push(
            Path::new(&appdata).join(r"Microsoft\Windows\Start Menu\Programs\Larp Launcher.lnk"),
        );
    }
    if let Ok(home) = std::env::var("USERPROFILE") {
        out.push(Path::new(&home).join(r"Desktop\Larp Launcher.lnk"));
        if let Ok(one) = std::env::var("OneDrive") {
            out.push(Path::new(&one).join(r"Desktop\Larp Launcher.lnk"));
        }
    }
    out
}

fn acceso(lnk: &Path, exe: &Path) -> Result<(), String> {
    let script = "$ErrorActionPreference = 'Stop'; $s = (New-Object -ComObject WScript.Shell).CreateShortcut($env:LARP_LNK); \
                  $s.TargetPath = $env:LARP_EXE; $s.WorkingDirectory = (Split-Path -Parent $env:LARP_EXE); \
                  $s.Description = 'Larp Launcher'; $s.Save()";
    powershell(script, &[("LARP_LNK", lnk), ("LARP_EXE", exe)])
}

fn reg(nombre: &str, tipo: &str, valor: &str) -> Result<(), String> {
    let o = Command::new("reg")
        .args(["add", CLAVE, "/v", nombre, "/t", tipo, "/d", valor, "/f"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| e.to_string())?;
    if o.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&o.stderr).trim().to_string())
    }
}

/// Launcher, desinstalador, accesos directos y entrada de Windows.
fn poner_launcher(destino: &Path, plan: &Plan, tx: &Sender<Msg>) -> Result<(), String> {
    paso(tx, "Poniendo el launcher…");
    let exe = destino.join("LarpLauncher.exe");
    if exe.exists() {
        // Si está abierto no se puede sustituir: se aparta y se borra en la próxima instalación.
        let viejo = destino.join("LarpLauncher.old");
        let _ = std::fs::remove_file(&viejo);
        let _ = std::fs::rename(&exe, &viejo);
    }
    escribir(&exe, LAUNCHER)?;
    let _ = std::fs::remove_file(destino.join("LarpLauncher.old"));
    if !plan.registrar {
        return Ok(());
    }
    let desinstalar = destino.join("desinstalar-launcher.exe");
    if let Ok(me) = std::env::current_exe() {
        if me != desinstalar {
            let _ = std::fs::copy(&me, &desinstalar);
        }
    }
    paso(tx, "Creando los accesos directos…");
    let mut lnks = accesos().into_iter();
    if let Some(menu) = lnks.next() {
        acceso(&menu, &exe).map_err(|e| format!("acceso del menú Inicio: {e}"))?;
    }
    if plan.escritorio {
        // El escritorio de OneDrive, si existe; si no, el normal.
        let rest: Vec<PathBuf> = lnks.collect();
        let escritorio = rest
            .iter()
            .rev()
            .find(|p| p.parent().is_some_and(|d| d.is_dir()))
            .cloned();
        if let Some(lnk) = escritorio {
            if let Err(e) = acceso(&lnk, &exe) {
                let _ = tx.send(Msg::Aviso(format!(
                    "No pude crear el acceso del escritorio: {e}"
                )));
            }
        }
    }
    paso(
        tx,
        "Registrando el launcher en Windows (para desinstalarlo)…",
    );
    let loc = destino.display().to_string();
    reg("DisplayName", "REG_SZ", "Larp Launcher")?;
    reg("DisplayVersion", "REG_SZ", VERSION)?;
    reg("Publisher", "REG_SZ", "SamHDQ")?;
    reg("InstallLocation", "REG_SZ", &loc)?;
    reg("DisplayIcon", "REG_SZ", &exe.display().to_string())?;
    reg(
        "UninstallString",
        "REG_SZ",
        &format!("\"{}\" --desinstalar", desinstalar.display()),
    )?;
    reg("NoModify", "REG_DWORD", "1")?;
    reg("NoRepair", "REG_DWORD", "1")?;
    reg(
        "EstimatedSize",
        "REG_DWORD",
        &((LAUNCHER.len() / 1024 * 2) as u32).to_string(),
    )?;
    Ok(())
}

pub fn instalar(plan: &Plan, tx: &Sender<Msg>) -> Result<PathBuf, String> {
    match &plan.modo {
        Modo::Existente { destino } => {
            if !es_larp(destino) {
                return Err(format!(
                    "{} no es una carpeta Larp (no tiene bin\\launch.ps1)",
                    destino.display()
                ));
            }
            poner_launcher(destino, plan, tx)?;
            Ok(destino.clone())
        }
        Modo::Nueva { destino, juego } => {
            if !es_juego(juego) {
                return Err(format!(
                    "en {} no está game_scarlett_master.exe",
                    juego.display()
                ));
            }
            if es_larp(destino) {
                return Err(format!(
                    "{} ya es una carpeta Larp: elige «Usar una carpeta Larp que ya tengo»",
                    destino.display()
                ));
            }
            std::fs::create_dir_all(destino)
                .map_err(|e| format!("no pude crear {}: {e}", destino.display()))?;
            let tag = instalar_oficial(destino, tx)?;
            if let Err(e) = instalar_nuestra(destino, &tag, tx) {
                let _ = tx.send(Msg::Aviso(format!("Nuestra build no se pudo instalar ({e}); queda la oficial, y el launcher la ofrecerá al abrirlo.")));
            }
            paso(tx, "Poniendo nuestros scripts y tus opciones…");
            for (rel, bytes) in SCRIPTS {
                escribir(&destino.join(rel), bytes)?;
            }
            escribir(&destino.join("options.ini"), OPTIONS)?;
            escribir(
                &destino.join("game-dir.txt"),
                juego.display().to_string().as_bytes(),
            )?;
            for d in ["cache", "data", "logs", "mods"] {
                let _ = std::fs::create_dir_all(destino.join(d));
            }
            poner_launcher(destino, plan, tx)?;
            Ok(destino.clone())
        }
    }
}

/// Quita el launcher: accesos, entrada de Windows y sus archivos. Con `todo`, la carpeta Larp entera.
pub fn desinstalar(destino: &Path, todo: bool) -> Result<(), String> {
    if crate::play::larp_running() {
        return Err("el juego está abierto: ciérralo antes de desinstalar".into());
    }
    for lnk in accesos() {
        let _ = std::fs::remove_file(lnk);
    }
    let _ = Command::new("reg")
        .args(["delete", CLAVE, "/f"])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    if todo {
        // Todo menos este mismo programa, que se borra al cerrarse.
        for e in std::fs::read_dir(destino)
            .map_err(|e| e.to_string())?
            .flatten()
        {
            if e.file_name() == "desinstalar-launcher.exe" {
                continue;
            }
            // Un enlace (junction o simbólico, como un cache\ que apunta a otra carpeta) se quita como
            // enlace: lo que hay al otro lado no se toca.
            use std::os::windows::fs::MetadataExt;
            const REPARSE_POINT: u32 = 0x400;
            let enlace = std::fs::symlink_metadata(e.path())
                .is_ok_and(|m| m.file_attributes() & REPARSE_POINT != 0);
            let r = if enlace {
                std::fs::remove_dir(e.path()).or_else(|_| std::fs::remove_file(e.path()))
            } else if e.path().is_dir() {
                std::fs::remove_dir_all(e.path())
            } else {
                std::fs::remove_file(e.path())
            };
            if let Err(x) = r {
                return Err(format!("no pude borrar {}: {x}", e.path().display()));
            }
        }
    } else {
        for f in ["LarpLauncher.exe", "LarpLauncher.old", "launcher.json"] {
            let _ = std::fs::remove_file(destino.join(f));
        }
    }
    // El desinstalador se borra a sí mismo (y la carpeta, si quedó vacía) unos segundos después.
    let me = destino.join("desinstalar-launcher.exe");
    let cmd = format!(
        "ping -n 4 127.0.0.1 >nul & del /f /q \"{}\" & rmdir \"{}\" 2>nul",
        me.display(),
        destino.display()
    );
    // raw_arg: cmd no entiende las comillas escapadas a la manera de Rust.
    let _ = Command::new("cmd")
        .raw_arg(format!("/c {cmd}"))
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
    Ok(())
}
