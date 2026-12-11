//! Versiones de larp.exe guardadas en `<raíz>\versiones\<carpeta>\`: cada una su `larp.exe` y un
//! `info.json` (nombre, descripción, fecha, huella SHA-256). La versión activa es la que está en
//! `<raíz>\bin\larp.exe`, la que arrancan los lanzadores; se reconoce por su huella.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Info {
    pub nombre: String,
    #[serde(default)]
    pub descripcion: String,
    pub fecha: String,
    pub sha256: String,
    /// La etiqueta de GitHub (v1.3.1-rc.3) si es una versión oficial descargada por el launcher.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oficial: Option<String>,
    /// `fuente|etiqueta` si es una build de otro autor descargada por el launcher (Darner…).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub externa: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Version {
    pub dir: PathBuf,
    pub info: Info,
}

/// Una carpeta elegida en Ajustes generales (`launcher.json`, clave `clave`), si hay una.
pub fn carpeta(root: &Path, clave: &str) -> Option<PathBuf> {
    let text = fs::read_to_string(root.join("launcher.json")).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    let s = v.get(clave)?.as_str()?.trim();
    (!s.is_empty()).then(|| PathBuf::from(s))
}

/// Donde se guardan las versiones: `versiones\` o la carpeta elegida en Ajustes generales.
pub fn versions_dir(root: &Path) -> PathBuf {
    carpeta(root, "carpeta_versiones").unwrap_or_else(|| root.join("versiones"))
}

/// La caché de pipelines y shaders que usa el juego: `cache\` o la elegida en Ajustes generales
/// (launch.ps1 lee la misma clave).
pub fn cache_dir(root: &Path) -> PathBuf {
    carpeta(root, "carpeta_cache").unwrap_or_else(|| root.join("cache"))
}

pub fn active_exe(root: &Path) -> PathBuf {
    root.join("bin").join("larp.exe")
}

/// La huella SHA-256 de un archivo, en hexadecimal mayúsculas.
pub fn sha256(path: &Path) -> std::io::Result<String> {
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode_upper(hasher.finalize()))
}

/// Las versiones guardadas, las más nuevas primero.
pub fn list(root: &Path) -> Vec<Version> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(versions_dir(root)) else {
        return out;
    };
    for entry in entries.flatten() {
        let dir = entry.path();
        let Ok(text) = fs::read_to_string(dir.join("info.json")) else {
            continue;
        };
        let Ok(info) = serde_json::from_str::<Info>(&text) else {
            continue;
        };
        if dir.join("larp.exe").is_file() {
            out.push(Version { dir, info });
        }
    }
    out.sort_by(|a, b| b.info.fecha.cmp(&a.info.fecha));
    out
}

/// Un nombre de carpeta a partir del nombre de la versión: letras, cifras y guiones, más la fecha.
fn folder_name(nombre: &str) -> String {
    let mut slug: String = nombre
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    while slug.contains("--") {
        slug = slug.replace("--", "-");
    }
    let slug = slug.trim_matches('-');
    let slug = if slug.is_empty() { "version" } else { slug };
    format!(
        "{}_{}",
        chrono::Local::now().format("%Y-%m-%d_%H-%M-%S"),
        &slug[..slug.len().min(40)]
    )
}

/// Guarda `exe` como versión nueva; si ya hay una con la misma huella, devuelve esa.
pub fn save(
    root: &Path,
    exe: &Path,
    nombre: &str,
    descripcion: &str,
    fecha: Option<String>,
) -> Result<Version, String> {
    let hash = sha256(exe).map_err(|e| format!("no pude leer {}: {e}", exe.display()))?;
    if let Some(v) = list(root).into_iter().find(|v| v.info.sha256 == hash) {
        return Ok(v);
    }
    let dir = versions_dir(root).join(folder_name(nombre));
    fs::create_dir_all(&dir).map_err(|e| format!("no pude crear {}: {e}", dir.display()))?;
    fs::copy(exe, dir.join("larp.exe")).map_err(|e| format!("no pude copiar el exe: {e}"))?;
    let info = Info {
        nombre: if nombre.trim().is_empty() {
            "Sin nombre".into()
        } else {
            nombre.trim().into()
        },
        descripcion: descripcion.trim().into(),
        fecha: fecha.unwrap_or_else(|| chrono::Local::now().format("%Y-%m-%d %H:%M").to_string()),
        sha256: hash,
        oficial: None,
        externa: None,
    };
    let json = serde_json::to_string_pretty(&info).map_err(|e| e.to_string())?;
    fs::write(dir.join("info.json"), json)
        .map_err(|e| format!("no pude escribir info.json: {e}"))?;
    Ok(Version { dir, info })
}

/// Pone `version` como activa (`bin\larp.exe`). Si la activa no está guardada aún, la guarda antes
/// para no perderla.
/// Cambia el nombre y la descripción de una versión (solo su info.json; la carpeta no se mueve).
pub fn rename(version: &Version, nombre: &str, descripcion: &str) -> Result<Version, String> {
    let nombre = nombre.trim();
    if nombre.is_empty() {
        return Err("el nombre no puede quedar vacío".into());
    }
    let mut info = version.info.clone();
    info.nombre = nombre.into();
    info.descripcion = descripcion.trim().into();
    let json = serde_json::to_string_pretty(&info).map_err(|e| e.to_string())?;
    fs::write(version.dir.join("info.json"), json)
        .map_err(|e| format!("no pude escribir info.json: {e}"))?;
    Ok(Version {
        dir: version.dir.clone(),
        info,
    })
}

/// Añade un exe elegido a mano. Si ya hay una versión con ese mismo exe, lo dice en vez de duplicarlo.
pub fn add(root: &Path, exe: &Path, nombre: &str, descripcion: &str) -> Result<Version, String> {
    if !exe.is_file() {
        return Err(format!("no existe el archivo {}", exe.display()));
    }
    if exe.extension().map(|e| e.to_string_lossy().to_lowercase()) != Some("exe".into()) {
        return Err("tiene que ser un archivo .exe".into());
    }
    let hash = sha256(exe).map_err(|e| format!("no pude leer {}: {e}", exe.display()))?;
    if let Some(v) = list(root).into_iter().find(|v| v.info.sha256 == hash) {
        return Err(format!("ese exe ya está guardado como «{}»", v.info.nombre));
    }
    if nombre.trim().is_empty() {
        return Err("ponle un nombre".into());
    }
    save(root, exe, nombre, descripcion, None)
}

pub fn activate(root: &Path, version: &Version) -> Result<(), String> {
    if crate::play::larp_running() {
        return Err("el juego está abierto: ciérralo antes de cambiar de versión".into());
    }
    let active = active_exe(root);
    if active.is_file() {
        let hash = sha256(&active).map_err(|e| e.to_string())?;
        if hash == version.info.sha256 {
            return Ok(());
        }
        if !list(root).iter().any(|v| v.info.sha256 == hash) {
            save(
                root,
                &active,
                "Guardada al cambiar de versión",
                "La que estaba activa antes de un cambio.",
                None,
            )?;
        }
    }
    fs::copy(version.dir.join("larp.exe"), &active)
        .map_err(|e| format!("no pude copiar el exe a bin: {e}"))?;
    Ok(())
}

/// Borra una versión guardada (nunca la activa).
pub fn delete(root: &Path, version: &Version) -> Result<(), String> {
    if active_hash(root).as_deref() == Some(version.info.sha256.as_str()) {
        return Err("no se puede borrar la versión activa".into());
    }
    fs::remove_dir_all(&version.dir)
        .map_err(|e| format!("no pude borrar {}: {e}", version.dir.display()))
}

pub fn active_hash(root: &Path) -> Option<String> {
    sha256(&active_exe(root)).ok()
}

/// La primera vez: guarda como versiones el exe activo y las copias sueltas de `bin\` (larp-*.exe),
/// y quita esas copias sueltas de `bin\`. Devuelve qué hizo.
pub fn import_loose(root: &Path) -> Vec<String> {
    let mut done = Vec::new();
    let bin = root.join("bin");
    let active = active_exe(root);
    if active.is_file() && list(root).is_empty() {
        if let Ok(v) = save(
            root,
            &active,
            "Activa al instalar el launcher",
            "La versión que estaba en bin\\larp.exe.",
            None,
        ) {
            done.push(format!("guardada «{}»", v.info.nombre));
        }
    }
    let Ok(entries) = fs::read_dir(&bin) else {
        return done;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if !(name.starts_with("larp-") && name.ends_with(".exe")) {
            continue;
        }
        let nombre = match name.as_str() {
            "larp-anterior.exe" => "Anterior (de actualizar.cmd)".to_string(),
            "larp-solo-32mb.exe" => "main + heaps de 32 MB".to_string(),
            "larp-antes-32mb.exe" => "main sin cambios".to_string(),
            other => other.trim_end_matches(".exe").to_string(),
        };
        let fecha = entry.metadata().and_then(|m| m.modified()).ok().map(|t| {
            chrono::DateTime::<chrono::Local>::from(t)
                .format("%Y-%m-%d %H:%M")
                .to_string()
        });
        match save(
            root,
            &path,
            &nombre,
            &format!("Importada de bin\\{name}."),
            fecha,
        ) {
            Ok(v) => {
                if fs::remove_file(&path).is_ok() {
                    done.push(format!("{name} → «{}»", v.info.nombre));
                }
            }
            Err(e) => done.push(format!("{name}: {e}")),
        }
    }
    done
}

/// De dónde viene una build, para su etiqueta en la lista.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tipo {
    /// Descargada de LarpCity (`oficial` = vX.Y.Z).
    Oficial,
    /// Descargada de nuestro fork (`oficial` = mi-…).
    Nuestra,
    /// Una build de prueba (su nombre empieza por PRUEBA).
    Prueba,
    /// Cualquier otra: añadida a mano, guardada al cambiar…
    Propia,
    /// De otro autor, descargada por el launcher (`externa` = fuente|etiqueta).
    Externa,
}

impl Tipo {
    pub fn de(info: &Info) -> Tipo {
        if info.nombre.to_uppercase().starts_with("PRUEBA") {
            Tipo::Prueba
        } else if info.externa.is_some() {
            Tipo::Externa
        } else {
            match info.oficial.as_deref() {
                Some(t) if t.starts_with("mi-") => Tipo::Nuestra,
                Some(t) if t.starts_with('v') => Tipo::Oficial,
                _ => Tipo::Propia,
            }
        }
    }
    pub fn texto(self) -> &'static str {
        match self {
            Tipo::Oficial => "OFICIAL",
            Tipo::Nuestra => "NUESTRA",
            Tipo::Prueba => "PRUEBA",
            Tipo::Propia => "PROPIA",
            Tipo::Externa => "OTRO AUTOR",
        }
    }
}

/// Las builds en el orden de las listas: la activa primero, después de la más nueva a la más vieja.
pub fn orden(versions: &[Version], activa: Option<&str>) -> Vec<usize> {
    let mut idx: Vec<usize> = (0..versions.len()).collect();
    idx.sort_by(|&a, &b| {
        let (va, vb) = (&versions[a].info, &versions[b].info);
        let (aa, ab) = (
            Some(va.sha256.as_str()) == activa,
            Some(vb.sha256.as_str()) == activa,
        );
        ab.cmp(&aa).then_with(|| vb.fecha.cmp(&va.fecha))
    });
    idx
}

/// La clave con la que `bin\launch.ps1` apunta una build preparada en `bin\preparado.txt`: la
/// huella del exe y, detrás, los interruptores de `user.env` que cambian la traducción, como allí.
pub fn clave_preparada(sha: &str, user_env: &str) -> String {
    let mut vars = std::collections::HashMap::new();
    for line in user_env.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') || t.starts_with(';') {
            continue;
        }
        if let Some((k, v)) = t.split_once('=') {
            let v = v.trim().trim_matches('"').trim_matches('\'').trim();
            vars.insert(k.trim().to_string(), v.to_string());
        }
    }
    let mut key = sha.to_uppercase();
    for name in [
        "LARP_HOST_FLOAT",
        "LARP_SHADER_OPT",
        "LARP_LEGACY_MUL_PLAIN",
    ] {
        if let Some(v) = vars.get(name).filter(|v| !v.is_empty()) {
            key.push_str(&format!("+{name}={v}"));
        }
    }
    key
}

/// Si la build con esta huella ya tiene los efectos preparados con el `user.env` de ahora.
pub fn preparada(root: &Path, sha: &str) -> bool {
    preparada_con(
        root,
        sha,
        &fs::read_to_string(root.join("user.env")).unwrap_or_default(),
    )
}

/// Lo mismo con el texto de un `user.env` dado (para saber si un cambio obligará a preparar).
pub fn preparada_con(root: &Path, sha: &str, env: &str) -> bool {
    let key = clave_preparada(sha, env);
    fs::read_to_string(root.join("bin").join("preparado.txt"))
        .unwrap_or_default()
        .lines()
        .any(|l| {
            l.split_whitespace()
                .next()
                .is_some_and(|h| h.eq_ignore_ascii_case(&key))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(nombre: &str, fecha: &str, sha: &str, oficial: Option<&str>) -> Version {
        Version {
            dir: PathBuf::from(nombre),
            info: Info {
                nombre: nombre.into(),
                descripcion: String::new(),
                fecha: fecha.into(),
                sha256: sha.into(),
                oficial: oficial.map(Into::into),
                externa: None,
            },
        }
    }

    #[test]
    fn builds_list_the_active_one_first_then_newest() {
        let list = [
            v("a", "2026-12-01 10:00", "A", None),
            v("b", "2026-12-10 10:00", "B", None),
            v("c", "2026-12-05 10:00", "C", None),
        ];
        assert_eq!(orden(&list, Some("C")), [2, 1, 0]);
        assert_eq!(orden(&list, None), [1, 2, 0]);
    }

    #[test]
    fn each_build_gets_its_kind() {
        assert_eq!(
            Tipo::de(&v("Oficial v1.3.1-rc.4", "", "", Some("v1.3.1-rc.4")).info),
            Tipo::Oficial
        );
        assert_eq!(
            Tipo::de(&v("mi-version c87b29e", "", "", Some("mi-2026.12.10-c87b29e")).info),
            Tipo::Nuestra
        );
        assert_eq!(
            Tipo::de(&v("PRUEBA mul simple", "", "", None).info),
            Tipo::Prueba
        );
        assert_eq!(
            Tipo::de(&v("main + heaps", "", "", None).info),
            Tipo::Propia
        );
    }

    #[test]
    fn the_prepared_key_follows_launch_ps1() {
        let env = "# LARP_HOST_FLOAT=1\nLARP_LEGACY_MUL_PLAIN=1\nLARP_CARD_TIMES=1\n";
        assert_eq!(clave_preparada("abc", env), "ABC+LARP_LEGACY_MUL_PLAIN=1");
        assert_eq!(clave_preparada("abc", ""), "ABC");
        let root = temp_root("preparada");
        fs::create_dir_all(root.join("bin")).unwrap();
        fs::write(
            root.join("bin").join("preparado.txt"),
            "ABC porbuild\nDEF+LARP_LEGACY_MUL_PLAIN=1 porbuild\n",
        )
        .unwrap();
        assert!(preparada(&root, "abc"));
        fs::write(root.join("user.env"), env).unwrap();
        assert!(!preparada(&root, "abc"));
        assert!(preparada(&root, "def"));
        let _ = fs::remove_dir_all(&root);
    }

    fn temp_root(tag: &str) -> PathBuf {
        let root =
            std::env::temp_dir().join(format!("larp-launcher-test-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("bin")).unwrap();
        root
    }

    #[test]
    fn save_is_idempotent_by_hash_and_delete_refuses_the_active_one() {
        let root = temp_root("save");
        fs::write(active_exe(&root), b"exe uno").unwrap();
        let a = save(&root, &active_exe(&root), "Uno", "", None).unwrap();
        let again = save(&root, &active_exe(&root), "Otro nombre", "", None).unwrap();
        assert_eq!(a.dir, again.dir);
        assert_eq!(list(&root).len(), 1);
        assert!(delete(&root, &a).is_err());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn import_moves_loose_copies_into_versions() {
        let root = temp_root("import");
        fs::write(active_exe(&root), b"activa").unwrap();
        fs::write(root.join("bin").join("larp-anterior.exe"), b"anterior").unwrap();
        let done = import_loose(&root);
        assert_eq!(done.len(), 2, "{done:?}");
        assert!(!root.join("bin").join("larp-anterior.exe").exists());
        assert!(active_exe(&root).exists());
        assert_eq!(list(&root).len(), 2);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn folder_names_are_safe() {
        let f = folder_name("Mi versión: agua + 32 MB!");
        assert!(
            f.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'),
            "{f}"
        );
    }

    #[test]
    fn add_refuses_duplicates_and_rename_keeps_the_exe() {
        let root = std::env::temp_dir().join(format!("larp-launcher-add-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let exe = root.join("mio.exe");
        fs::write(&exe, b"build a mano").unwrap();
        let v = add(&root, &exe, "Mi build", "prueba").unwrap();
        assert!(
            add(&root, &exe, "Otra", "")
                .unwrap_err()
                .contains("Mi build")
        );
        assert!(add(&root, &root.join("nada.exe"), "x", "").is_err());
        let r = rename(&v, "  Nuevo nombre ", "otra cosa").unwrap();
        let listed = list(&root);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].info.nombre, "Nuevo nombre");
        assert_eq!(listed[0].info.descripcion, "otra cosa");
        assert_eq!(listed[0].info.sha256, v.info.sha256);
        assert!(rename(&r, " ", "").is_err());
        fs::remove_dir_all(&root).unwrap();
    }
}
