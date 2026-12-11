//! Ajustes generales › Almacenamiento y caché: cuánto ocupa cada cosa, borrar cachés, «Inicio limpio»
//! y mover las versiones a otra carpeta. Todo lo lento va en un hilo aparte.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};

use crate::versions;

/// Una caché de pipelines y shaders de este PC.
#[derive(Clone)]
pub struct Cache {
    pub nombre: String,
    /// La carpeta tal como se usa (puede ser un enlace).
    pub ruta: PathBuf,
    /// A dónde apunta, si `ruta` es un enlace.
    pub destino: Option<PathBuf>,
    /// La que usa este launcher.
    pub propia: bool,
}

pub enum Msg {
    /// Tamaños en bytes, por ruta.
    Tamanos(Vec<(PathBuf, u64)>),
    Hecho(Result<String, String>),
}

/// Si `p` es un enlace (junction o simbólico).
pub fn es_enlace(p: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    std::fs::symlink_metadata(p).is_ok_and(|m| m.file_attributes() & 0x400 != 0)
}

/// Bytes de todo lo que hay dentro de `p` (entra en `p` aunque sea un enlace, no en los de dentro).
pub fn tamano(p: &Path) -> u64 {
    let Ok(rd) = std::fs::read_dir(p) else {
        return std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
    };
    let mut total = 0;
    for e in rd.flatten() {
        let path = e.path();
        if es_enlace(&path) {
            continue;
        }
        match e.metadata() {
            Ok(m) if m.is_dir() => total += tamano(&path),
            Ok(m) => total += m.len(),
            Err(_) => {}
        }
    }
    total
}

pub fn texto(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= 1024f64.powi(3) {
        format!("{:.2} GB", b / 1024f64.powi(3))
    } else if b >= 1024f64.powi(2) {
        format!("{:.0} MB", b / 1024f64.powi(2))
    } else if b >= 1024.0 {
        format!("{:.0} KB", b / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

/// La ruta real de `p` (siguiendo enlaces), sin el prefijo `\\?\` que pone Windows.
fn canon(p: &Path) -> PathBuf {
    match std::fs::canonicalize(p) {
        Ok(c) => {
            let t = c.display().to_string();
            PathBuf::from(t.strip_prefix(r"\\?\").unwrap_or(&t))
        }
        Err(_) => p.to_path_buf(),
    }
}

/// La caché de este launcher y las de otros (carpetas de %LOCALAPPDATA% con cache\pipelines o
/// cache\shaders), sin repetir la misma carpeta real.
pub fn caches(root: &Path) -> Vec<Cache> {
    let propia = versions::cache_dir(root);
    let destino = es_enlace(&propia).then(|| canon(&propia));
    let mut vistas = vec![canon(&propia)];
    let mut out = vec![Cache {
        nombre: "Caché de pipelines / shaders (la que usa Larp)".into(),
        ruta: propia,
        destino,
        propia: true,
    }];
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        if let Ok(rd) = std::fs::read_dir(&local) {
            let mut otras: Vec<Cache> = rd
                .flatten()
                .map(|e| {
                    (
                        e.file_name().to_string_lossy().to_string(),
                        e.path().join("cache"),
                    )
                })
                .filter(|(_, c)| c.join("pipelines").is_dir() || c.join("shaders").is_dir())
                .filter(|(_, c)| !vistas.contains(&canon(c)))
                .map(|(n, c)| Cache {
                    nombre: format!("Caché compartida de {n}"),
                    ruta: c,
                    destino: None,
                    propia: false,
                })
                .collect();
            otras.sort_by(|a, b| a.nombre.to_lowercase().cmp(&b.nombre.to_lowercase()));
            for c in otras {
                vistas.push(canon(&c.ruta));
                out.push(c);
            }
        }
    }
    out
}

/// Mide `rutas` en otro hilo.
pub fn medir(rutas: Vec<PathBuf>) -> Receiver<Msg> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let t = rutas.into_iter().map(|p| {
            let b = tamano(&p);
            (p, b)
        });
        let _ = tx.send(Msg::Tamanos(t.collect()));
    });
    rx
}

/// Borra todo lo que hay dentro de `dir`, no `dir` (que puede ser un enlace a otra carpeta). Un enlace
/// de dentro se quita como enlace.
pub fn vaciar(dir: &Path) -> Result<u64, String> {
    let antes = tamano(dir);
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Ok(0);
    };
    let mut fallos = Vec::new();
    for e in rd.flatten() {
        let p = e.path();
        let r = if es_enlace(&p) {
            std::fs::remove_dir(&p).or_else(|_| std::fs::remove_file(&p))
        } else if p.is_dir() {
            std::fs::remove_dir_all(&p)
        } else {
            std::fs::remove_file(&p)
        };
        if let Err(x) = r {
            fallos.push(format!("{}: {x}", p.display()));
        }
    }
    if fallos.is_empty() {
        Ok(antes)
    } else {
        Err(format!(
            "no pude borrar todo ({} cosas en uso o protegidas): {}",
            fallos.len(),
            fallos[0]
        ))
    }
}

/// En otro hilo: vacía `dir`.
pub fn vaciar_async(dir: PathBuf) -> Receiver<Msg> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let r = vaciar(&dir).map(|b| format!("Caché vaciada: {} liberados.", texto(b)));
        let _ = tx.send(Msg::Hecho(r));
    });
    rx
}

/// Inicio limpio: vacía la caché que usa Larp y olvida qué builds estaban preparadas, para que el
/// próximo arranque lo prepare todo de cero. Partidas, ajustes y versiones no se tocan.
pub fn inicio_limpio(root: PathBuf) -> Receiver<Msg> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let r = vaciar(&versions::cache_dir(&root)).map(|b| {
            let _ = std::fs::remove_file(root.join("bin").join("preparado.txt"));
            format!("Inicio limpio hecho: {} liberados. La próxima partida preparará los efectos desde cero.", texto(b))
        });
        let _ = tx.send(Msg::Hecho(r));
    });
    rx
}

/// Copia `from` en `to` entera (para mover entre discos).
fn copiar(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)?.flatten() {
        let d = to.join(e.file_name());
        if e.path().is_dir() {
            copiar(&e.path(), &d)?;
        } else {
            std::fs::copy(e.path(), d)?;
        }
    }
    Ok(())
}

/// Mueve cada versión de `from` a `to` (renombrando si es el mismo disco, si no copia y borra).
pub fn mover_versiones(from: &Path, to: &Path) -> Result<usize, String> {
    if canon(from) == canon(to) {
        return Ok(0);
    }
    std::fs::create_dir_all(to).map_err(|e| format!("no pude crear {}: {e}", to.display()))?;
    let Ok(rd) = std::fs::read_dir(from) else {
        return Ok(0);
    };
    let mut n = 0;
    for e in rd.flatten() {
        let src = e.path();
        if !src.join("info.json").is_file() {
            continue;
        }
        let dst = to.join(e.file_name());
        if dst.exists() {
            return Err(format!("ya existe {}", dst.display()));
        }
        if std::fs::rename(&src, &dst).is_err() {
            copiar(&src, &dst).map_err(|x| format!("no pude copiar {}: {x}", src.display()))?;
            std::fs::remove_dir_all(&src)
                .map_err(|x| format!("copiada, pero no pude borrar {}: {x}", src.display()))?;
        }
        n += 1;
    }
    Ok(n)
}

pub fn mover_versiones_async(from: PathBuf, to: PathBuf) -> Receiver<Msg> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let r = mover_versiones(&from, &to)
            .map(|n| format!("{n} versiones movidas a {}.", to.display()));
        let _ = tx.send(Msg::Hecho(r));
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let n = std::time::UNIX_EPOCH.elapsed().unwrap().as_nanos();
        let d =
            std::env::temp_dir().join(format!("larp-almacen-{name}-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn vaciar_keeps_the_folder_and_what_a_link_points_to() {
        let root = tmp("vaciar");
        let fuera = root.join("fuera");
        std::fs::create_dir_all(&fuera).unwrap();
        std::fs::write(fuera.join("importante"), b"no tocar").unwrap();
        let cache = root.join("cache");
        std::fs::create_dir_all(cache.join("pipelines/blobs")).unwrap();
        std::fs::write(cache.join("pipelines/blobs/a"), vec![0u8; 1000]).unwrap();
        std::fs::write(cache.join("b"), vec![0u8; 24]).unwrap();
        let ok = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(cache.join("enlace"))
            .arg(&fuera)
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok, "mklink /J");
        assert_eq!(tamano(&cache), 1024, "un enlace de dentro no cuenta");
        assert_eq!(vaciar(&cache).unwrap(), 1024);
        assert!(cache.is_dir());
        assert_eq!(std::fs::read_dir(&cache).unwrap().count(), 0);
        assert_eq!(
            std::fs::read(fuera.join("importante")).unwrap(),
            b"no tocar"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn versions_move_with_their_files() {
        let root = tmp("mover");
        let (a, b) = (root.join("a"), root.join("b"));
        std::fs::create_dir_all(a.join("v1")).unwrap();
        std::fs::write(a.join("v1/info.json"), b"{}").unwrap();
        std::fs::write(a.join("v1/larp.exe"), b"exe").unwrap();
        std::fs::create_dir_all(a.join("_descargas")).unwrap();
        assert_eq!(mover_versiones(&a, &b).unwrap(), 1);
        assert_eq!(std::fs::read(b.join("v1/larp.exe")).unwrap(), b"exe");
        assert!(
            !a.join("v1").exists() && a.join("_descargas").exists(),
            "solo las versiones"
        );
        assert_eq!(mover_versiones(&b, &b).unwrap(), 0);
        let _ = std::fs::remove_dir_all(&root);
    }
}
