//! Fuentes de otros autores: ramas del emulador y otros paquetes publicados en GitHub o en un
//! Gitea (git.gtahub.st, git.larpcity.xyz…). Lista sus versiones, dice cuál es nueva y, cuando
//! el usuario lo pide, descarga, comprueba la huella y guarda:
//!
//! * `Tipo::Exe`: un `larp.exe` suelto (Darner). Se guarda como una build más (Builds, «DE OTRO
//!   AUTOR») y se activa como cualquier otra.
//! * `Tipo::Paquete`: un zip con su propio programa (VODKA, VIctory Bogdy…). Se descomprime en
//!   `<raíz>\paquetes\<fuente>\<etiqueta>\`, aparte: no toca `bin\larp.exe`, ni las partidas, ni la caché.
//!
//! Nada se descarga solo: cada instalación la pide el usuario con un clic. Un archivo se pide solo
//! al servidor de la propia fuente (la URL de descarga debe empezar por su dirección web).

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::Sender;

use serde::{Deserialize, Serialize};

use crate::oficial::{curl, sum_for, system32};
use crate::versions;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Tipo {
    /// Un larp.exe suelto: se guarda como build.
    Exe,
    /// Un zip con su propio programa: se instala aparte.
    Paquete,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Fuente {
    pub id: String,
    pub nombre: String,
    /// La página del proyecto (botón «GitHub»).
    pub web: String,
    /// La consulta de sus versiones (API de GitHub o de Gitea).
    pub api: String,
    pub tipo: Tipo,
    pub nota: String,
    /// La añadió el usuario con un enlace (se puede quitar).
    #[serde(default)]
    pub propia: bool,
}

/// Las fuentes que vienen de serie.
pub fn predefinidas() -> Vec<Fuente> {
    let gh = |id: &str, nombre: &str, repo: &str, tipo, nota: &str| Fuente {
        id: id.into(),
        nombre: nombre.into(),
        web: format!("https://github.com/{repo}"),
        api: format!("https://api.github.com/repos/{repo}/releases?per_page=10"),
        tipo,
        nota: nota.into(),
        propia: false,
    };
    let gitea = |id: &str, nombre: &str, host: &str, repo: &str, tipo, nota: &str| Fuente {
        id: id.into(),
        nombre: nombre.into(),
        web: format!("https://{host}/{repo}"),
        api: format!("https://{host}/api/v1/repos/{repo}/releases?limit=10"),
        tipo,
        nota: nota.into(),
        propia: false,
    };
    vec![
        gitea(
            "darner",
            "Darner",
            "git.gtahub.st",
            "TrustNo1/Darner",
            Tipo::Exe,
            "Rama del emulador con controles de teclado y ratón. Publica un darner.exe suelto (sin huellas).",
        ),
        gh(
            "vodka",
            "VODKA",
            "skuza-oss/vodka",
            Tipo::Paquete,
            "Rama del emulador solo para NVIDIA, con su propio launcher. Programa aparte: no cambia tu larp.exe.",
        ),
        gh(
            "victory-bogdy",
            "VIctory Bogdy",
            "ByBogdy/victory-bogdy",
            Tipo::Paquete,
            "Otro proyecto (AMD; NVIDIA experimental) con su propio launcher. Programa aparte.",
        ),
        gitea(
            "foxhound",
            "Foxhound",
            "git.gtahub.st",
            "github/readmet3xt-lab--foxhound",
            Tipo::Paquete,
            "Fork de VIctory para NVIDIA (copia de solo lectura, de principios de diciembre). Programa aparte.",
        ),
        gh(
            "larp-amd",
            "larp-amd",
            "iceboerg00/larp-amd",
            Tipo::Paquete,
            "Rama de CNF con arreglos para AMD. Pensada para tarjetas AMD, no para NVIDIA.",
        ),
        gitea(
            "larpcity-espejo",
            "LarpCity (su servidor)",
            "git.larpcity.xyz",
            "larpcity/larp",
            Tipo::Paquete,
            "El mismo proyecto oficial en su servidor. «Larp original» ya lo instala desde GitHub.",
        ),
        gitea(
            "cnf-recklessfish",
            "CNF-Larp (recklessfish)",
            "git.gtahub.st",
            "recklessfish/CNF-Larp",
            Tipo::Paquete,
            "Zip de la comunidad del 5/12, subido a mano y sin huellas. Antiguo.",
        ),
    ]
}

/// Una fuente a partir de un enlace pegado: `https://github.com/dueño/repo` o la página de un
/// proyecto de un Gitea (`https://servidor/dueño/repo`). `exe_suelto`: publica un larp.exe suelto.
pub fn desde_enlace(enlace: &str, exe_suelto: bool) -> Result<Fuente, String> {
    let url = enlace.trim().trim_end_matches('/');
    let resto = url
        .strip_prefix("https://")
        .ok_or("el enlace tiene que empezar por https://")?;
    let mut partes = resto.split('/');
    let host = partes
        .next()
        .filter(|h| h.contains('.'))
        .ok_or("falta el servidor")?;
    let dueno = partes
        .next()
        .filter(|s| !s.is_empty())
        .ok_or("falta el dueño del proyecto")?;
    let repo = partes
        .next()
        .filter(|s| !s.is_empty())
        .ok_or("falta el nombre del proyecto")?;
    let repo = repo.trim_end_matches(".git");
    if !host
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
        || [dueno, repo].iter().any(|s| {
            !s.chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
        })
    {
        return Err("el enlace tiene caracteres raros".into());
    }
    let github = host == "github.com";
    let id: String = format!("{dueno}-{repo}")
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    Ok(Fuente {
        id,
        nombre: repo.to_string(),
        web: format!("https://{host}/{dueno}/{repo}"),
        api: if github {
            format!("https://api.github.com/repos/{dueno}/{repo}/releases?per_page=10")
        } else {
            format!("https://{host}/api/v1/repos/{dueno}/{repo}/releases?limit=10")
        },
        tipo: if exe_suelto { Tipo::Exe } else { Tipo::Paquete },
        nota: "Añadida por ti con un enlace. Revísala antes de instalarla.".into(),
        propia: true,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Archivo {
    pub nombre: String,
    pub url: String,
    pub bytes: u64,
}

#[derive(Clone, Debug)]
pub struct Rel {
    pub tag: String,
    pub nombre: String,
    pub fecha: String,
    pub prueba: bool,
    pub pagina: String,
    pub archivos: Vec<Archivo>,
}

impl Rel {
    /// El archivo que se instala de esta versión, si la fuente publica uno.
    pub fn instalable(&self, tipo: Tipo) -> Option<&Archivo> {
        match tipo {
            Tipo::Exe => self
                .archivos
                .iter()
                .find(|a| a.nombre.to_lowercase().ends_with(".exe")),
            Tipo::Paquete => {
                let zips = || {
                    self.archivos
                        .iter()
                        .filter(|a| a.nombre.to_lowercase().ends_with(".zip"))
                };
                // Entre varios zips, el de Windows sin «linux»; el «UPDATE» pesa menos pero no trae todo.
                zips()
                    .filter(|a| {
                        let n = a.nombre.to_lowercase();
                        !n.contains("linux") && !n.contains("-arc") && !n.contains("update")
                    })
                    .max_by_key(|a| a.bytes)
                    .or_else(|| zips().max_by_key(|a| a.bytes))
            }
        }
    }
    /// Su archivo de huellas, si lo publica.
    pub fn huellas(&self) -> Option<&Archivo> {
        self.archivos.iter().find(|a| {
            let n = a.nombre.to_lowercase();
            n == "sha256sums.txt" || n == "sha256.txt" || n == "sha256sum.txt"
        })
    }
}

/// Lee la respuesta de la API (la de GitHub y la de Gitea usan los mismos campos).
pub fn leer_releases(json: &str, web: &str) -> Result<Vec<Rel>, String> {
    let lista: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("respuesta rara del servidor: {e}"))?;
    let items = lista
        .as_array()
        .ok_or("respuesta rara del servidor (¿límite de consultas?)")?;
    let mut out = Vec::new();
    for r in items {
        if r["draft"].as_bool() == Some(true) {
            continue;
        }
        let tag = r["tag_name"].as_str().unwrap_or("").to_string();
        if tag.is_empty() {
            continue;
        }
        let archivos = r["assets"]
            .as_array()
            .map(|v| {
                v.iter()
                    .filter_map(|a| {
                        let url = a["browser_download_url"].as_str()?.to_string();
                        // Solo del servidor de la propia fuente.
                        url.starts_with(
                            web.split('/')
                                .take(3)
                                .collect::<Vec<_>>()
                                .join("/")
                                .as_str(),
                        )
                        .then(|| Archivo {
                            nombre: a["name"].as_str().unwrap_or("").to_string(),
                            url,
                            bytes: a["size"].as_u64().unwrap_or(0),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        out.push(Rel {
            nombre: r["name"]
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or(&tag)
                .to_string(),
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
            pagina: r["html_url"].as_str().unwrap_or(web).to_string(),
            archivos,
            tag,
        });
    }
    Ok(out)
}

pub fn releases(f: &Fuente) -> Result<Vec<Rel>, String> {
    let tmp = std::env::temp_dir().join(format!(
        "larp-launcher-ext-{}-{}.json",
        std::process::id(),
        f.id
    ));
    curl(&f.api, &tmp).map_err(|e| format!("no pude consultar {}: {e}", f.web))?;
    let text = std::fs::read_to_string(&tmp).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&tmp);
    leer_releases(&text, &f.web)
}

pub enum Msg {
    Lista(Result<Vec<Rel>, String>),
    Progreso(String),
    Hecho(Result<String, String>),
}

/// En segundo plano: consulta las versiones de la fuente.
pub fn consultar(f: Fuente, tx: Sender<Msg>) {
    std::thread::spawn(move || {
        let _ = tx.send(Msg::Lista(releases(&f)));
    });
}

/// Donde se instala un paquete.
pub fn carpeta_paquete(root: &Path, f: &Fuente, tag: &str) -> PathBuf {
    root.join("paquetes")
        .join(&f.id)
        .join(tag.replace(['/', '\\', ':'], "-").replace("..", "_"))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct InfoPaquete {
    pub fuente: String,
    pub tag: String,
    pub nombre: String,
    pub fecha: String,
    pub archivo: String,
    pub sha256: String,
    /// La huella coincide con la que publica el autor (`false`: no publica ninguna).
    pub verificada: bool,
}

/// El marcador que lleva una build `Exe` en su info.json.
pub fn marca(f: &Fuente, tag: &str) -> String {
    format!("{}|{tag}", f.id)
}

/// ¿Está instalada esta versión?
pub fn instalada(root: &Path, f: &Fuente, tag: &str) -> bool {
    match f.tipo {
        Tipo::Exe => versions::list(root)
            .iter()
            .any(|v| v.info.externa.as_deref() == Some(marca(f, tag).as_str())),
        Tipo::Paquete => carpeta_paquete(root, f, tag).join("paquete.json").is_file(),
    }
}

/// Los programas (.exe y .cmd) de la carpeta de un paquete, para abrirlos desde la app.
pub fn programas(carpeta: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(carpeta)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .map(|e| matches!(e.to_string_lossy().to_lowercase().as_str(), "exe" | "cmd"))
                    .unwrap_or(false)
        })
        .collect();
    v.sort();
    v
}

/// Descarga, comprueba y guarda una versión. Solo lo llama un clic del usuario.
pub fn instalar(root: &Path, f: &Fuente, r: &Rel, tx: &Sender<Msg>) -> Result<String, String> {
    let a = r
        .instalable(f.tipo)
        .ok_or("esta versión no trae un archivo que se pueda instalar")?;
    if instalada(root, f, &r.tag) {
        return Ok(format!("{} {} ya estaba instalada.", f.nombre, r.tag));
    }
    let work = versions::versions_dir(root)
        .join("_descargas")
        .join(format!("ext-{}", f.id));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let limpiar = || {
        let _ = std::fs::remove_dir_all(&work);
        let _ = std::fs::remove_dir(work.parent().unwrap());
    };
    let _ = tx.send(Msg::Progreso(format!(
        "Descargando {} ({:.1} MB)…",
        a.nombre,
        a.bytes as f64 / 1048576.0
    )));
    let nombre_local = a.nombre.replace(['/', '\\', ':'], "_");
    let archivo = work.join(&nombre_local);
    curl(&a.url, &archivo).inspect_err(|_| limpiar())?;
    let _ = tx.send(Msg::Progreso("Comprobando la huella…".into()));
    let got = versions::sha256(&archivo)
        .map_err(|e| e.to_string())?
        .to_uppercase();
    let mut verificada = false;
    if let Some(h) = r.huellas() {
        let p = work.join("huellas.txt");
        if curl(&h.url, &p).is_ok() {
            if let Some(want) = sum_for(&std::fs::read_to_string(&p).unwrap_or_default(), &a.nombre)
            {
                if want != got {
                    limpiar();
                    return Err(
                        "la huella no coincide con la que publica el autor: descarga dañada o cambiada; no se instala"
                            .into(),
                    );
                }
                verificada = true;
            }
        }
    }
    let estado = if verificada {
        "huella comprobada"
    } else {
        "sin huella publicada: no se pudo verificar"
    };
    match f.tipo {
        Tipo::Exe => {
            let desc = format!(
                "{} · {} · de otro autor ({}), {estado}",
                r.nombre, r.fecha, f.web
            );
            let mut v = versions::save(
                root,
                &archivo,
                &format!("{} {}", f.nombre, r.tag),
                &desc,
                None,
            )?;
            v.info.externa = Some(marca(f, &r.tag));
            let json = serde_json::to_string_pretty(&v.info).map_err(|e| e.to_string())?;
            std::fs::write(v.dir.join("info.json"), json).map_err(|e| e.to_string())?;
            limpiar();
            Ok(format!(
                "«{}» guardada en Builds ({estado}). Actívala desde ahí cuando quieras.",
                v.info.nombre
            ))
        }
        Tipo::Paquete => {
            let _ = tx.send(Msg::Progreso("Descomprimiendo…".into()));
            let destino = carpeta_paquete(root, f, &r.tag);
            let _ = std::fs::remove_dir_all(&destino);
            std::fs::create_dir_all(&destino).map_err(|e| e.to_string())?;
            let o = Command::new(system32("tar.exe"))
                .arg("-xf")
                .arg(&archivo)
                .arg("-C")
                .arg(&destino)
                .creation_flags(CREATE_NO_WINDOW)
                .output()
                .map_err(|e| format!("no pude ejecutar tar: {e}"))?;
            if !o.status.success() {
                let _ = std::fs::remove_dir_all(&destino);
                limpiar();
                return Err(format!(
                    "no pude descomprimir: {}",
                    String::from_utf8_lossy(&o.stderr).trim()
                ));
            }
            let info = InfoPaquete {
                fuente: f.id.clone(),
                tag: r.tag.clone(),
                nombre: r.nombre.clone(),
                fecha: r.fecha.clone(),
                archivo: a.nombre.clone(),
                sha256: got,
                verificada,
            };
            std::fs::write(
                destino.join("paquete.json"),
                serde_json::to_string_pretty(&info).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
            limpiar();
            Ok(format!(
                "{} {} instalado en {} ({estado}).",
                f.nombre,
                r.tag,
                destino.display()
            ))
        }
    }
}

/// En segundo plano: instala `r` de `f`.
pub fn instalar_async(root: PathBuf, f: Fuente, r: Rel, tx: Sender<Msg>) {
    std::thread::spawn(move || {
        let out = instalar(&root, &f, &r, &tx);
        let _ = tx.send(Msg::Hecho(out));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const GH: &str = r#"[
      {"tag_name":"v0.5.5","name":"VODKA v0.5.5","draft":false,"prerelease":false,
       "published_at":"2026-12-11T05:06:00Z","html_url":"https://github.com/skuza-oss/vodka/releases/tag/v0.5.5",
       "assets":[
         {"name":"SHA256SUMS.txt","browser_download_url":"https://github.com/skuza-oss/vodka/releases/download/v0.5.5/SHA256SUMS.txt","size":90},
         {"name":"vodka-win64.zip","browser_download_url":"https://github.com/skuza-oss/vodka/releases/download/v0.5.5/vodka-win64.zip","size":17000000},
         {"name":"raro.zip","browser_download_url":"https://otro.example/raro.zip","size":1}]},
      {"tag_name":"borrador","draft":true,"assets":[]}
    ]"#;

    #[test]
    fn reads_a_github_listing_and_keeps_only_files_from_its_own_server() {
        let r = leer_releases(GH, "https://github.com/skuza-oss/vodka").unwrap();
        assert_eq!(r.len(), 1, "sin borradores");
        assert_eq!(r[0].tag, "v0.5.5");
        assert_eq!(r[0].archivos.len(), 2, "el de otro servidor se descarta");
        assert_eq!(
            r[0].instalable(Tipo::Paquete).unwrap().nombre,
            "vodka-win64.zip"
        );
        assert!(r[0].instalable(Tipo::Exe).is_none());
        assert_eq!(r[0].huellas().unwrap().nombre, "SHA256SUMS.txt");
    }

    #[test]
    fn a_package_takes_the_windows_zip_and_not_the_update_or_linux_ones() {
        let a = |n: &str, b: u64| Archivo {
            nombre: n.into(),
            url: String::new(),
            bytes: b,
        };
        let r = Rel {
            tag: "t".into(),
            nombre: "t".into(),
            fecha: String::new(),
            prueba: false,
            pagina: String::new(),
            archivos: vec![
                a("larp-linux-FULL.zip", 130),
                a("larp-windows-UPDATE.zip", 17),
                a("larp-windows-FULL.zip", 127),
            ],
        };
        assert_eq!(
            r.instalable(Tipo::Paquete).unwrap().nombre,
            "larp-windows-FULL.zip"
        );
    }

    #[test]
    fn an_exe_source_takes_the_exe() {
        let r = Rel {
            tag: "t".into(),
            nombre: "t".into(),
            fecha: String::new(),
            prueba: false,
            pagina: String::new(),
            archivos: vec![Archivo {
                nombre: "darner.exe".into(),
                url: String::new(),
                bytes: 1,
            }],
        };
        assert_eq!(r.instalable(Tipo::Exe).unwrap().nombre, "darner.exe");
        assert!(r.instalable(Tipo::Paquete).is_none());
    }

    #[test]
    fn links_become_sources() {
        let g = desde_enlace("https://github.com/skuza-oss/vodka/", false).unwrap();
        assert_eq!(
            g.api,
            "https://api.github.com/repos/skuza-oss/vodka/releases?per_page=10"
        );
        assert_eq!(g.id, "skuza-oss-vodka");
        let t = desde_enlace("https://git.gtahub.st/TrustNo1/Darner/releases", true).unwrap();
        assert_eq!(
            t.api,
            "https://git.gtahub.st/api/v1/repos/TrustNo1/Darner/releases?limit=10"
        );
        assert_eq!(t.tipo, Tipo::Exe);
        assert!(desde_enlace("http://github.com/a/b", false).is_err());
        assert!(desde_enlace("https://github.com/solo", false).is_err());
        assert!(desde_enlace("https://github.com/a/b c", false).is_err());
    }

    #[test]
    fn the_default_sources_have_distinct_ids_and_their_own_servers() {
        let p = predefinidas();
        let mut ids: Vec<_> = p.iter().map(|f| f.id.clone()).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), p.len());
        for f in &p {
            let host = f.web.split('/').nth(2).unwrap();
            assert!(
                f.api.contains(host) || f.api.contains("api.github.com"),
                "{}",
                f.id
            );
        }
        assert_eq!(p.iter().filter(|f| f.tipo == Tipo::Exe).count(), 1);
    }

    #[test]
    fn package_folders_never_climb_out_of_the_packages_folder() {
        let f = &predefinidas()[1];
        let c = carpeta_paquete(Path::new(r"C:\x"), f, "..\\..\\mal/etiqueta:1");
        assert!(c.starts_with(r"C:\x\paquetes\vodka"));
        assert!(!c.to_string_lossy().contains(".."), "{}", c.display());
    }
}
