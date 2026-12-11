//! Versiones publicadas en GitHub: el Larp oficial (larpcity/larp) y nuestra build (el fork
//! SamHDQ/larp). Busca la última, la descarga, comprueba sus huellas SHA-256 y la guarda como una
//! versión más. Usa curl.exe y tar.exe, que trae Windows.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::Sender;

use crate::versions::{self, Version};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fuente {
    /// larpcity/larp: el paquete -UPDATE.zip de Windows NVIDIA.
    Oficial,
    /// SamHDQ/larp: larp.exe suelto, etiquetas `mi-…` (las publica actualizar.cmd).
    Mia,
    /// SamHDQ/larp-launcher: el propio launcher, LarpLauncher.exe, etiquetas `vX.Y.Z`.
    Launcher,
}

impl Fuente {
    pub fn repo(self) -> &'static str {
        match self {
            Fuente::Oficial => "larpcity/larp",
            Fuente::Mia => "SamHDQ/larp",
            Fuente::Launcher => "SamHDQ/larp-launcher",
        }
    }
    pub fn url(self) -> String {
        format!("https://github.com/{}", self.repo())
    }
    /// ¿Es de esta fuente una versión con esta etiqueta?
    pub fn matches(self, tag: &str) -> bool {
        match self {
            Fuente::Oficial => is_nvidia_tag(tag),
            Fuente::Mia => tag.starts_with("mi-"),
            Fuente::Launcher => tag.starts_with('v'),
        }
    }
    fn asset(self, name: &str) -> bool {
        match self {
            Fuente::Oficial => name.ends_with("-UPDATE.zip"),
            Fuente::Mia => name == "larp.exe",
            Fuente::Launcher => name == "LarpLauncher.exe",
        }
    }
}
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Debug)]
pub struct Release {
    pub tag: String,
    pub nombre: String,
    pub fecha: String,
    pub prueba: bool,
    pub fuente: Fuente,
    pub zip_url: String,
    pub zip_name: String,
    pub sums_url: String,
    pub page_url: String,
}

pub enum Msg {
    Latest(Result<Release, String>),
    Progress(String),
    Installed(Result<Version, String>),
}

/// Las de Windows NVIDIA: `v1.3.1` o `v1.3.1-rc.3`; no las -amd, -arc, -linux ni las -testN.
pub fn is_nvidia_tag(tag: &str) -> bool {
    let Some(rest) = tag.strip_prefix('v') else {
        return false;
    };
    let mut parts = rest.splitn(2, '-');
    let semver = parts.next().unwrap_or("");
    let nums: Vec<&str> = semver.split('.').collect();
    if nums.len() != 3
        || nums
            .iter()
            .any(|n| n.is_empty() || !n.chars().all(|c| c.is_ascii_digit()))
    {
        return false;
    }
    match parts.next() {
        None => true,
        Some(suffix) => suffix
            .strip_prefix("rc.")
            .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())),
    }
}

/// La huella de `name` en un SHA256SUMS.txt (`HUELLA  nombre`).
pub fn sum_for(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|l| {
        let (hash, rest) = l.trim().split_once(char::is_whitespace)?;
        let file = rest.trim().trim_start_matches('*');
        (file == name || file.starts_with(&format!("{name} "))).then(|| hash.to_uppercase())
    })
}

pub fn system32(exe: &str) -> PathBuf {
    let win = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    Path::new(&win).join("System32").join(exe)
}

pub fn curl(url: &str, out: &Path) -> Result<(), String> {
    let o = Command::new(system32("curl.exe"))
        .args([
            "-sSfL",
            "--retry",
            "2",
            "-H",
            "User-Agent: larp-launcher",
            "-o",
        ])
        .arg(out)
        .arg(url)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("no pude ejecutar curl: {e}"))?;
    if o.status.success() {
        Ok(())
    } else {
        Err(format!(
            "falló la descarga: {}",
            String::from_utf8_lossy(&o.stderr).trim()
        ))
    }
}

pub fn latest(fuente: Fuente) -> Result<Release, String> {
    // Un archivo por fuente: las dos se consultan a la vez, cada una en su hilo.
    let tmp = std::env::temp_dir().join(format!(
        "larp-launcher-releases-{}-{}.json",
        std::process::id(),
        fuente.repo().replace('/', "-")
    ));
    let api = format!(
        "https://api.github.com/repos/{}/releases?per_page=30",
        fuente.repo()
    );
    curl(&api, &tmp).map_err(|e| format!("No pude consultar GitHub: {e}"))?;
    let text = std::fs::read_to_string(&tmp).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&tmp);
    let list: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("respuesta rara de GitHub: {e}"))?;
    let items = list
        .as_array()
        .ok_or("respuesta rara de GitHub (¿límite de consultas?)")?;
    for r in items {
        let tag = r["tag_name"].as_str().unwrap_or("");
        if !fuente.matches(tag) || r["draft"].as_bool() == Some(true) {
            continue;
        }
        let assets = r["assets"].as_array().cloned().unwrap_or_default();
        let find = |pred: &dyn Fn(&str) -> bool| {
            assets
                .iter()
                .find(|a| pred(a["name"].as_str().unwrap_or("")))
                .map(|a| {
                    (
                        a["name"].as_str().unwrap_or("").to_string(),
                        a["browser_download_url"].as_str().unwrap_or("").to_string(),
                    )
                })
        };
        let (Some((zip_name, zip_url)), Some((_, sums_url))) =
            (find(&|n| fuente.asset(n)), find(&|n| n == "SHA256SUMS.txt"))
        else {
            continue;
        };
        return Ok(Release {
            tag: tag.into(),
            nombre: r["name"].as_str().unwrap_or(tag).into(),
            fecha: r["published_at"]
                .as_str()
                .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
                .map(|t| {
                    t.with_timezone(&chrono::Local)
                        .format("%Y-%m-%d %H:%M")
                        .to_string()
                })
                .unwrap_or_default(),
            prueba: r["prerelease"].as_bool().unwrap_or(false),
            fuente,
            zip_url,
            zip_name,
            sums_url,
            page_url: r["html_url"]
                .as_str()
                .map(String::from)
                .unwrap_or_else(|| fuente.url()),
        });
    }
    Err(match fuente {
        Fuente::Oficial => "no encontré ninguna versión para Windows NVIDIA".into(),
        Fuente::Mia => "todavía no hay ninguna versión publicada en tu fork".into(),
        Fuente::Launcher => "todavía no hay ninguna versión del launcher publicada".into(),
    })
}

#[allow(dead_code)] // lo usa el instalador
/// Marca `v` como la versión publicada con la etiqueta `tag` (su info.json).
pub fn marcar(v: &mut Version, tag: &str) -> Result<(), String> {
    v.info.oficial = Some(tag.to_string());
    let json = serde_json::to_string_pretty(&v.info).map_err(|e| e.to_string())?;
    std::fs::write(v.dir.join("info.json"), json).map_err(|e| e.to_string())
}

pub fn installed(root: &Path, tag: &str) -> Option<Version> {
    // (las etiquetas de las dos fuentes no se pisan: `v…` y `mi-…`)
    versions::list(root)
        .into_iter()
        .find(|v| v.info.oficial.as_deref() == Some(tag))
}

/// Descarga, comprueba y guarda `r` como versión «Oficial <tag>». No la activa.
pub fn install(root: &Path, r: &Release, tx: &Sender<Msg>) -> Result<Version, String> {
    if let Some(v) = installed(root, &r.tag) {
        return Ok(v);
    }
    let work = versions::versions_dir(root).join("_descargas").join(&r.tag);
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let _ = tx.send(Msg::Progress(format!("Descargando {}…", r.zip_name)));
    let sums_path = work.join("SHA256SUMS.txt");
    curl(&r.sums_url, &sums_path)?;
    let sums = std::fs::read_to_string(&sums_path).map_err(|e| e.to_string())?;
    let zip = work.join(&r.zip_name);
    curl(&r.zip_url, &zip)?;
    let _ = tx.send(Msg::Progress("Comprobando la huella del paquete…".into()));
    let want = sum_for(&sums, &r.zip_name).ok_or("SHA256SUMS.txt no trae la huella del paquete")?;
    let got = versions::sha256(&zip)
        .map_err(|e| e.to_string())?
        .to_uppercase();
    if got != want {
        let _ = std::fs::remove_dir_all(&work);
        return Err(
            "la huella del paquete no coincide: descarga dañada o cambiada; no se instala".into(),
        );
    }
    if r.fuente == Fuente::Mia {
        let commit = r.tag.rsplit('-').next().unwrap_or("");
        let desc = format!(
            "{} · publicada {} · descargada de tu fork y comprobada",
            r.nombre, r.fecha
        );
        return finish(
            root,
            &zip,
            &format!("Nuestra build {commit}"),
            &desc,
            r,
            &work,
        );
    }
    let _ = tx.send(Msg::Progress("Descomprimiendo…".into()));
    let pkg = work.join("paquete");
    std::fs::create_dir_all(&pkg).map_err(|e| e.to_string())?;
    let o = Command::new(system32("tar.exe"))
        .arg("-xf")
        .arg(&zip)
        .arg("-C")
        .arg(&pkg)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("no pude ejecutar tar: {e}"))?;
    if !o.status.success() {
        return Err(format!(
            "no pude descomprimir: {}",
            String::from_utf8_lossy(&o.stderr).trim()
        ));
    }
    let exe = pkg.join("Larp").join("bin").join("larp.exe");
    let got = versions::sha256(&exe)
        .map_err(|e| format!("el paquete no trae Larp\\bin\\larp.exe: {e}"))?
        .to_uppercase();
    if let Some(want) = sum_for(&sums, "larp.exe") {
        if got != want {
            return Err("la huella de larp.exe no coincide con la publicada; no se instala".into());
        }
    }
    let desc = format!(
        "{} · publicada {} · descargada de GitHub y comprobada",
        r.nombre, r.fecha
    );
    finish(root, &exe, &format!("Oficial {}", r.tag), &desc, r, &work)
}

/// Guarda `exe` como versión, marcada con la etiqueta de `r`, y limpia `work`. Si ese mismo exe ya
/// estaba guardado (por ejemplo, el que compilaste tú), solo le pone la etiqueta.
fn finish(
    root: &Path,
    exe: &Path,
    nombre: &str,
    desc: &str,
    r: &Release,
    work: &Path,
) -> Result<Version, String> {
    let mut v = versions::save(root, exe, nombre, desc, None)?;
    v.info.oficial = Some(r.tag.clone());
    let json = serde_json::to_string_pretty(&v.info).map_err(|e| e.to_string())?;
    std::fs::write(v.dir.join("info.json"), json).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_dir_all(work);
    let _ = std::fs::remove_dir(work.parent().unwrap()); // `_descargas`, si quedó vacía
    Ok(v)
}

/// En segundo plano: busca la última y, si `install_new` y no está, la instala.
pub fn check(root: PathBuf, fuente: Fuente, install_new: bool, tx: Sender<Msg>) {
    std::thread::spawn(move || {
        let r = latest(fuente);
        let _ = tx.send(Msg::Latest(r.clone()));
        if let Ok(r) = r {
            if install_new && installed(&root, &r.tag).is_none() {
                let out = install(&root, &r, &tx);
                let _ = tx.send(Msg::Installed(out));
            }
        }
    });
}

pub fn open_url(url: &str) {
    let _ = Command::new("explorer.exe").arg(url).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_windows_nvidia_tags() {
        for t in ["v1.3.1", "v1.3.1-rc.3", "v2.0.0-rc.12"] {
            assert!(is_nvidia_tag(t), "{t}");
        }
        for t in [
            "v1.3.1-amd-rc.3",
            "v1.3.1-arc-rc.3",
            "v1.3.1-linux-rc.3",
            "v1.3.1-rc.3-test1",
            "1.3.1",
            "v1.3",
            "v1.3.1-rc.",
        ] {
            assert!(!is_nvidia_tag(t), "{t}");
        }
    }

    #[test]
    fn each_source_takes_only_its_tags() {
        assert!(Fuente::Mia.matches("mi-2026.12.10-4c55610"));
        assert!(!Fuente::Mia.matches("v1.3.1-rc.3"));
        assert!(!Fuente::Oficial.matches("mi-2026.12.10-4c55610"));
        assert!(Fuente::Mia.asset("larp.exe") && !Fuente::Mia.asset("x-UPDATE.zip"));
        assert!(
            Fuente::Oficial.asset("larp-v1.3.1-rc.3-windows-UPDATE.zip")
                && !Fuente::Oficial.asset("larp.exe")
        );
    }

    #[test]
    fn sums_are_found_by_name() {
        let sums = "E7E2  larp-v1.3.1-rc.3-windows-FULL.zip\n01b9  larp-v1.3.1-rc.3-windows-UPDATE.zip\nCB99  larp.exe (inside both zips)\n";
        assert_eq!(
            sum_for(sums, "larp-v1.3.1-rc.3-windows-UPDATE.zip").as_deref(),
            Some("01B9")
        );
        assert_eq!(sum_for(sums, "larp.exe").as_deref(), Some("CB99"));
        assert_eq!(sum_for(sums, "otro.zip"), None);
    }
}
