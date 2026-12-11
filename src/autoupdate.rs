//! El launcher se actualiza solo desde github.com/SamHDQ/larp-launcher: busca la última versión,
//! descarga LarpLauncher.exe, comprueba su huella y lo pone en lugar del que está abierto (Windows deja
//! renombrar un exe en uso: el viejo queda como LarpLauncher.old y se borra al abrir el nuevo).

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

use crate::oficial::{self, Fuente, Release};
use crate::versions;

pub enum Msg {
    Ultima(Result<Release, String>),
    Instalado(Result<String, String>),
}

/// `v0.8.0` → (0, 8, 0); lo que no se entienda cuenta como 0.
pub fn numeros(v: &str) -> (u32, u32, u32) {
    let mut it = v
        .trim_start_matches('v')
        .split(['.', '-'])
        .map(|p| p.parse().unwrap_or(0));
    (
        it.next().unwrap_or(0),
        it.next().unwrap_or(0),
        it.next().unwrap_or(0),
    )
}

/// Si la etiqueta `tag` es más nueva que esta versión.
pub fn es_nueva(tag: &str) -> bool {
    numeros(tag) > numeros(crate::app::LAUNCHER_VERSION)
}

/// Borra el exe viejo que dejó la última actualización.
pub fn limpiar() {
    if let Ok(me) = std::env::current_exe() {
        let _ = std::fs::remove_file(me.with_extension("old"));
    }
}

/// Busca la última versión; con `instalar_si_nueva`, la instala si es más nueva.
pub fn buscar(instalar_si_nueva: bool) -> Receiver<Msg> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let r = oficial::latest(Fuente::Launcher);
        let nueva = r.as_ref().ok().filter(|r| es_nueva(&r.tag)).cloned();
        let _ = tx.send(Msg::Ultima(r));
        if let (true, Some(r)) = (instalar_si_nueva, nueva) {
            let _ = tx.send(Msg::Instalado(instalar(&r)));
        }
    });
    rx
}

pub fn instalar_async(r: Release) -> Receiver<Msg> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(Msg::Instalado(instalar(&r)));
    });
    rx
}

fn instalar(r: &Release) -> Result<String, String> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = me.parent().ok_or("no sé dónde estoy")?.to_path_buf();
    let nuevo: PathBuf = dir.join("LarpLauncher.nuevo");
    let sums = dir.join("LarpLauncher-SHA256SUMS.txt");
    oficial::curl(&r.sums_url, &sums)?;
    let text = std::fs::read_to_string(&sums).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&sums);
    let want = oficial::sum_for(&text, "LarpLauncher.exe")
        .ok_or("la versión no trae la huella de LarpLauncher.exe")?;
    oficial::curl(&r.zip_url, &nuevo)?;
    if versions::sha256(&nuevo)
        .map_err(|e| e.to_string())?
        .to_uppercase()
        != want
    {
        let _ = std::fs::remove_file(&nuevo);
        return Err(
            "la huella de la descarga no coincide con la publicada; no se actualiza".into(),
        );
    }
    let viejo = me.with_extension("old");
    let _ = std::fs::remove_file(&viejo);
    std::fs::rename(&me, &viejo).map_err(|e| format!("no pude apartar el launcher actual: {e}"))?;
    if let Err(e) = std::fs::rename(&nuevo, &me) {
        let _ = std::fs::rename(&viejo, &me);
        return Err(format!("no pude poner el nuevo: {e}"));
    }
    Ok(r.tag.clone())
}

/// Abre el launcher (ya actualizado) de nuevo, en la misma página de ajustes.
pub fn reiniciar() {
    if let Ok(me) = std::env::current_exe() {
        let _ = std::process::Command::new(&me)
            .arg("--pagina=general")
            .current_dir(me.parent().unwrap_or(&me))
            .spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_by_number() {
        assert!(numeros("v0.10.0") > numeros("v0.9.9"));
        assert!(numeros("v1.0.0") > numeros("v0.8.0"));
        assert_eq!(numeros("v0.8.0"), (0, 8, 0));
        assert!(!(numeros("v0.8.0") > numeros("v0.8.0")));
    }
}
