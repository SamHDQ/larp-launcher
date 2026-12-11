//! Partidas guardadas: `data\<título>\saves\`. Copias de seguridad en `respaldos\<fecha>_<motivo>\saves\`;
//! restaurar una copia primero guarda las partidas actuales, para poder deshacerlo.
//!
//! Cada vez que el launcher arranca el juego hace una copia `al-jugar`; de esas se quedan las 10
//! últimas y, de los últimos 7 días, la más reciente de cada día (`podar`). Las demás copias
//! (a mano, al cambiar de build, antes de restaurar) solo se quitan a mano, a la papelera.

use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Backup {
    pub dir: PathBuf,
    pub nombre: String,
    pub archivos: usize,
    pub bytes: u64,
    /// Día y hora de la copia, del nombre de su carpeta.
    pub fecha: Option<chrono::NaiveDate>,
    pub hora: String,
    /// Por qué se hizo: `al-jugar`, `manual`, `cambio-de-build`…
    pub motivo: String,
}

/// Fecha, hora y motivo del nombre de una carpeta de copia: `2026-12-11_08-09-23_cambio-de-build`.
pub fn partes(nombre: &str) -> (Option<chrono::NaiveDate>, String, String) {
    let fecha = nombre
        .get(..10)
        .and_then(|f| chrono::NaiveDate::parse_from_str(f, "%Y-%m-%d").ok());
    let hora = nombre
        .get(11..16)
        .map(|h| h.replace('-', ":"))
        .unwrap_or_default();
    // Tras la hora puede venir «-2» (dos copias en el mismo segundo) antes del motivo.
    let motivo = nombre
        .get(19..)
        .map(|r| {
            r.trim_start_matches(|c: char| c == '-' || c.is_ascii_digit())
                .trim_start_matches(['_', ' '])
                .to_string()
        })
        .unwrap_or_default();
    (fecha, hora, motivo)
}

/// El motivo de una copia, en pantalla.
pub fn motivo_texto(motivo: &str) -> String {
    match motivo {
        "al-jugar" => "Al empezar partida".into(),
        "manual" => "Hecha a mano".into(),
        "cambio-de-build" => "Al cambiar de build".into(),
        "antes-de-restaurar" => "Antes de restaurar".into(),
        m => {
            let t = m.replace('-', " ");
            let mut c = t.chars();
            match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                None => "Copia".into(),
            }
        }
    }
}

/// El título del grupo de un día: «Hoy», «Ayer» o «martes 8 de diciembre» (con el año si no es este).
pub fn dia_texto(fecha: Option<chrono::NaiveDate>, hoy: chrono::NaiveDate) -> String {
    use chrono::Datelike;
    let Some(f) = fecha else {
        return "Sin fecha".into();
    };
    if f == hoy {
        return "Hoy".into();
    }
    if Some(f) == hoy.pred_opt() {
        return "Ayer".into();
    }
    let dia = [
        "lunes",
        "martes",
        "miércoles",
        "jueves",
        "viernes",
        "sábado",
        "domingo",
    ][f.weekday().num_days_from_monday() as usize];
    let mes = [
        "enero",
        "febrero",
        "marzo",
        "abril",
        "mayo",
        "junio",
        "julio",
        "agosto",
        "septiembre",
        "octubre",
        "noviembre",
        "diciembre",
    ][f.month0() as usize];
    if f.year() == hoy.year() {
        format!("{dia} {} de {mes}", f.day())
    } else {
        format!("{dia} {} de {mes} de {}", f.day(), f.year())
    }
}

/// Qué copias `al-jugar` sobran: se quedan las 10 más nuevas y la más nueva de cada uno de los
/// últimos 7 días. `nombres`: las carpetas de copia (de cualquier motivo).
pub fn sobran(nombres: &[String], hoy: chrono::NaiveDate) -> Vec<String> {
    let mut al_jugar: Vec<&String> = nombres
        .iter()
        .filter(|n| partes(n).2 == "al-jugar")
        .collect();
    al_jugar.sort_by(|a, b| b.cmp(a));
    let desde = hoy - chrono::Duration::days(6);
    let mut dias_vistos = std::collections::HashSet::new();
    let mut out = Vec::new();
    for (i, n) in al_jugar.iter().enumerate() {
        let fecha = partes(n).0;
        let primera_del_dia = fecha.is_some_and(|f| f >= desde && dias_vistos.insert(f));
        if i >= 10 && !primera_del_dia {
            out.push((*n).clone());
        }
    }
    out
}

/// La copia de cada partida: la hace y quita las `al-jugar` que sobran. Sin partidas, nada.
pub fn copia_al_jugar(root: &Path) -> Result<Option<Backup>, String> {
    if saves_dir(root).is_none() {
        return Ok(None);
    }
    let b = backup(root, "al-jugar")?;
    let nombres: Vec<String> = fs::read_dir(backups_dir(root))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    for n in sobran(&nombres, chrono::Local::now().date_naive()) {
        let _ = fs::remove_dir_all(backups_dir(root).join(n));
    }
    Ok(Some(b))
}

/// Manda carpetas a la papelera de Windows (se pueden recuperar desde ella).
pub fn a_papelera(dirs: &[PathBuf]) -> Result<(), String> {
    if dirs.is_empty() {
        return Ok(());
    }
    let script = "Add-Type -AssemblyName Microsoft.VisualBasic; foreach ($p in $args) { [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteDirectory($p, 'OnlyErrorDialogs', 'SendToRecycleBin') }";
    let tmp = std::env::temp_dir().join("larp-launcher");
    let _ = fs::create_dir_all(&tmp);
    let archivo = tmp.join("a-papelera.ps1");
    fs::write(&archivo, script).map_err(|e| format!("no pude preparar la papelera: {e}"))?;
    let mut cmd = std::process::Command::new("powershell");
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
        "-File",
    ])
    .arg(&archivo);
    for d in dirs {
        cmd.arg(d);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd
        .output()
        .map_err(|e| format!("no pude llamar a la papelera: {e}"))?;
    let quedan: Vec<_> = dirs.iter().filter(|d| d.exists()).collect();
    if quedan.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "no pude mandar a la papelera {} de {} copias. {}",
            quedan.len(),
            dirs.len(),
            String::from_utf8_lossy(&out.stderr)
                .lines()
                .next()
                .unwrap_or("")
        ))
    }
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
            let (fecha, hora, motivo) = partes(&e.file_name().to_string_lossy());
            Backup {
                dir: e.path(),
                nombre: e.file_name().to_string_lossy().replace('_', " "),
                archivos,
                bytes,
                fecha,
                hora,
                motivo,
            }
        })
        .collect();
    out.sort_by(|a, b| b.dir.cmp(&a.dir));
    out
}

/// Copia las partidas actuales a `respaldos\<fecha> <motivo>\saves`.
pub fn backup(root: &Path, motivo: &str) -> Result<Backup, String> {
    let saves = saves_dir(root).ok_or("no encuentro la carpeta de partidas (data\\...\\saves)")?;
    let ahora = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S").to_string();
    let mut dir = backups_dir(root).join(format!("{ahora}_{motivo}"));
    for n in 2.. {
        if !dir.exists() {
            break;
        }
        dir = backups_dir(root).join(format!("{ahora}-{n}_{motivo}"));
    }
    copy_dir(&saves, &dir.join("saves"))
        .map_err(|e| format!("no pude copiar las partidas: {e}"))?;
    let (archivos, bytes) = size(&dir.join("saves"));
    let (fecha, hora, motivo) = partes(&dir.file_name().unwrap().to_string_lossy());
    Ok(Backup {
        nombre: dir.file_name().unwrap().to_string_lossy().replace('_', " "),
        dir,
        archivos,
        bytes,
        fecha,
        hora,
        motivo,
    })
}

/// Pone las partidas de `b` en su sitio; antes guarda las actuales («antes de restaurar»).
pub fn restore(root: &Path, b: &Backup) -> Result<(), String> {
    if crate::play::larp_running() {
        return Err("el juego está abierto: ciérralo antes de restaurar".into());
    }
    restaurar_en(root, b)
}

/// Restaurar sin mirar si el juego está abierto. Primero copia la copia de seguridad entera al lado
/// (`saves.restaurando`) y solo entonces cambia las carpetas de nombre: si algo falla a mitad,
/// tus partidas actuales siguen donde estaban.
fn restaurar_en(root: &Path, b: &Backup) -> Result<(), String> {
    let saves = saves_dir(root).ok_or("no encuentro la carpeta de partidas")?;
    backup(root, "antes-de-restaurar")?;
    let nueva = saves.with_file_name("saves.restaurando");
    let vieja = saves.with_file_name("saves.antes");
    let _ = fs::remove_dir_all(&nueva);
    let _ = fs::remove_dir_all(&vieja);
    if let Err(e) = copy_dir(&b.dir.join("saves"), &nueva) {
        let _ = fs::remove_dir_all(&nueva);
        return Err(format!(
            "no pude copiar la copia de seguridad (tus partidas no se han tocado): {e}"
        ));
    }
    fs::rename(&saves, &vieja).map_err(|e| {
        let _ = fs::remove_dir_all(&nueva);
        format!("no pude apartar las partidas actuales (no se han tocado): {e}")
    })?;
    if let Err(e) = fs::rename(&nueva, &saves) {
        let _ = fs::rename(&vieja, &saves);
        return Err(format!(
            "no pude poner la copia en su sitio; tus partidas siguen como estaban: {e}"
        ));
    }
    let _ = fs::remove_dir_all(&vieja);
    Ok(())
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
        restaurar_en(&root, &b).unwrap();
        assert_eq!(
            fs::read(saves.join("slot").join("0")).unwrap(),
            b"partida vieja"
        );
        assert_eq!(list(&root).len(), 2, "la copia y la de antes de restaurar");
        assert!(
            !saves.with_file_name("saves.antes").exists()
                && !saves.with_file_name("saves.restaurando").exists()
        );
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    #[ignore]
    fn the_recycle_bin_takes_a_folder() {
        let d = std::env::temp_dir().join("larp-papelera-prueba");
        fs::create_dir_all(d.join("saves")).unwrap();
        a_papelera(std::slice::from_ref(&d)).unwrap();
        assert!(!d.exists());
    }

    #[test]
    fn backup_names_give_day_time_and_reason() {
        let (f, h, m) = partes("2026-12-11_08-09-23_cambio-de-build");
        assert_eq!(f, chrono::NaiveDate::from_ymd_opt(2026, 12, 11));
        assert_eq!(h, "08:09");
        assert_eq!(m, "cambio-de-build");
        assert_eq!(partes("2026-12-11_08-09-23-2_al-jugar").2, "al-jugar");
        assert_eq!(
            partes("2026-12-10_15-01-59_antes-de-mi-version-c87b29e").2,
            "antes-de-mi-version-c87b29e"
        );
        assert_eq!(
            motivo_texto("antes-de-mi-version-c87b29e"),
            "Antes de mi version c87b29e"
        );
        let hoy = chrono::NaiveDate::from_ymd_opt(2026, 12, 11).unwrap();
        assert_eq!(dia_texto(Some(hoy), hoy), "Hoy");
        assert_eq!(dia_texto(hoy.pred_opt(), hoy), "Ayer");
        assert_eq!(
            dia_texto(chrono::NaiveDate::from_ymd_opt(2026, 12, 8), hoy),
            "martes 8 de diciembre"
        );
        assert_eq!(
            dia_texto(chrono::NaiveDate::from_ymd_opt(2025, 1, 1), hoy),
            "miércoles 1 de enero de 2025"
        );
    }

    #[test]
    fn old_play_copies_keep_ten_and_one_a_day_for_a_week() {
        let hoy = chrono::NaiveDate::from_ymd_opt(2026, 12, 11).unwrap();
        let mut nombres = Vec::new();
        // 12 de hoy, 3 de ayer, 2 de hace 10 días y una manual vieja.
        for i in 0..12 {
            nombres.push(format!("2026-12-11_{:02}-00-00_al-jugar", 8 + i));
        }
        for i in 0..3 {
            nombres.push(format!("2026-12-10_{:02}-00-00_al-jugar", 10 + i));
        }
        nombres.push("2026-12-01_10-00-00_al-jugar".into());
        nombres.push("2026-12-01_11-00-00_al-jugar".into());
        nombres.push("2026-11-01_10-00-00_manual".into());
        let mut quitar = sobran(&nombres, hoy);
        quitar.sort();
        // Se quedan las 10 de hoy más nuevas y la más nueva de ayer (12:00); de hace 10 días, nada.
        assert_eq!(
            quitar,
            [
                "2026-12-01_10-00-00_al-jugar",
                "2026-12-01_11-00-00_al-jugar",
                "2026-12-10_10-00-00_al-jugar",
                "2026-12-10_11-00-00_al-jugar",
                "2026-12-11_08-00-00_al-jugar",
                "2026-12-11_09-00-00_al-jugar",
            ]
        );
    }

    #[test]
    fn a_play_copy_is_made_and_the_extra_ones_go() {
        let root =
            std::env::temp_dir().join(format!("larp-launcher-al-jugar-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("data").join("T").join("saves")).unwrap();
        fs::write(root.join("data").join("T").join("saves").join("0"), b"x").unwrap();
        for i in 0..12 {
            fs::create_dir_all(
                backups_dir(&root)
                    .join(format!("2020-01-01_{:02}-00-00_al-jugar", i))
                    .join("saves"),
            )
            .unwrap();
        }
        let b = copia_al_jugar(&root).unwrap().unwrap();
        assert_eq!(b.motivo, "al-jugar");
        assert_eq!(
            list(&root).len(),
            10,
            "la nueva y las 9 más nuevas de antes"
        );
        fs::remove_dir_all(&root).unwrap();
    }
}
