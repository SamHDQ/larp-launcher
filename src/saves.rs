//! Partidas guardadas: `data\<título>\saves\`. Copias de seguridad en `respaldos\<fecha>\saves\`;
//! restaurar una copia primero guarda las partidas actuales, para poder deshacerlo.

use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Backup {
    pub dir: PathBuf,
    pub nombre: String,
    pub archivos: usize,
    pub bytes: u64,
}

/// La carpeta de partidas del juego: `data\*\saves` (la primera que haya).
pub fn saves_dir(root: &Path) -> Option<PathBuf> {
    let mut found: Vec<PathBuf> = fs::read_dir(root.join("data"))
        .ok()?
        .flatten()
        .map(|e| e.path().join("saves"))
        .filter(|p| p.is_dir())
        .collect();
    found.sort();
    found.into_iter().next()
}

pub fn backups_dir(root: &Path) -> PathBuf {
    root.join("respaldos")
}

/// Archivos y bytes bajo `dir`.
pub fn size(dir: &Path) -> (usize, u64) {
    let mut out = (0, 0);
    let Ok(entries) = fs::read_dir(dir) else {
        return out;
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            let (n, b) = size(&p);
            out.0 += n;
            out.1 += b;
        } else if let Ok(m) = e.metadata() {
            out.0 += 1;
            out.1 += m.len();
        }
    }
    out
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for e in fs::read_dir(from)?.flatten() {
        let (src, dst) = (e.path(), to.join(e.file_name()));
        if src.is_dir() {
            copy_dir(&src, &dst)?;
        } else {
            fs::copy(&src, &dst)?;
        }
    }
    Ok(())
}

pub fn list(root: &Path) -> Vec<Backup> {
    let mut out: Vec<Backup> = fs::read_dir(backups_dir(root))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().join("saves").is_dir())
        .map(|e| {
            let (archivos, bytes) = size(&e.path().join("saves"));
            Backup {
                dir: e.path(),
                nombre: e.file_name().to_string_lossy().replace('_', " "),
                archivos,
                bytes,
            }
        })
        .collect();
    out.sort_by(|a, b| b.dir.cmp(&a.dir));
    out
}

/// Copia las partidas actuales a `respaldos\<fecha> <motivo>\saves`.
pub fn backup(root: &Path, motivo: &str) -> Result<Backup, String> {
    let saves = saves_dir(root).ok_or("no encuentro la carpeta de partidas (data\\...\\saves)")?;
    let name = format!(
        "{}_{}",
        chrono::Local::now().format("%Y-%m-%d_%H-%M-%S"),
        motivo
    );
    let dir = backups_dir(root).join(name);
    copy_dir(&saves, &dir.join("saves"))
        .map_err(|e| format!("no pude copiar las partidas: {e}"))?;
    let (archivos, bytes) = size(&dir.join("saves"));
    Ok(Backup {
        nombre: dir.file_name().unwrap().to_string_lossy().replace('_', " "),
        dir,
        archivos,
        bytes,
    })
}

/// Pone las partidas de `b` en su sitio; antes guarda las actuales («antes de restaurar»).
pub fn restore(root: &Path, b: &Backup) -> Result<(), String> {
    if crate::play::larp_running() {
        return Err("el juego está abierto: ciérralo antes de restaurar".into());
    }
    let saves = saves_dir(root).ok_or("no encuentro la carpeta de partidas")?;
    backup(root, "antes-de-restaurar")?;
    fs::remove_dir_all(&saves).map_err(|e| format!("no pude vaciar las partidas actuales: {e}"))?;
    copy_dir(&b.dir.join("saves"), &saves)
        .map_err(|e| format!("no pude copiar la copia de seguridad: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backup_then_restore_brings_the_old_saves_back() {
        let root = std::env::temp_dir().join(format!("larp-launcher-saves-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let saves = root.join("data").join("TITLE").join("saves");
        fs::create_dir_all(saves.join("slot")).unwrap();
        fs::write(saves.join("slot").join("0"), b"partida vieja").unwrap();
        let b = backup(&root, "prueba").unwrap();
        assert_eq!(b.archivos, 1);
        fs::write(saves.join("slot").join("0"), b"partida nueva").unwrap();
        restore(&root, &b).unwrap();
        assert_eq!(
            fs::read(saves.join("slot").join("0")).unwrap(),
            b"partida vieja"
        );
        assert_eq!(list(&root).len(), 2, "la copia y la de antes de restaurar");
        fs::remove_dir_all(&root).unwrap();
    }
}
