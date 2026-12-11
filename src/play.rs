//! Arrancar el juego: abre `series-s.cmd` o `series-x.cmd` de la raíz en una consola propia, que
//! hace todo lo de `bin\launch.ps1` (preparación tras un exe nuevo, logs, user.env...) y muestra sus
//! mensajes.

use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};

const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Consola {
    SeriesS,
    SeriesX,
}

impl Consola {
    pub fn script(self) -> &'static str {
        match self {
            Consola::SeriesS => "series-s.cmd",
            Consola::SeriesX => "series-x.cmd",
        }
    }
    pub fn nombre(self) -> &'static str {
        match self {
            Consola::SeriesS => "Xbox Series S",
            Consola::SeriesX => "Xbox Series X",
        }
    }
}

pub fn start(root: &Path, consola: Consola) -> Result<Child, String> {
    if larp_running() {
        return Err("el juego ya está abierto".into());
    }
    let script = root.join(consola.script());
    if !script.is_file() {
        return Err(format!("no encuentro {}", script.display()));
    }
    // Una copia de las partidas en cada partida; si falla, se juega igual.
    let _ = crate::saves::copia_al_jugar(root);
    Command::new("cmd")
        .arg("/c")
        .arg(&script)
        .current_dir(root)
        .creation_flags(CREATE_NEW_CONSOLE)
        .spawn()
        .map_err(|e| format!("no pude abrir {}: {e}", script.display()))
}

/// Si hay algún larp.exe en marcha (de esta carpeta o de otra).
pub fn larp_running() -> bool {
    Command::new("tasklist")
        .args(["/FI", "IMAGENAME eq larp.exe", "/NH", "/FO", "CSV"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .to_ascii_lowercase()
                .contains("\"larp.exe\"")
        })
        .unwrap_or(false)
}

/// Cierra el juego a la fuerza. Primero solo larp.exe, para que launch.ps1 una su salida de errores
/// a `logs\play.log` (sin eso la partida queda sin diagnóstico); después la consola que abrió el
/// launcher, con lo que cuelgue de ella, y cualquier otro larp.exe. Lo no guardado se pierde.
pub fn detener(root: &Path, child: Option<&mut Child>) -> Result<(), String> {
    let taskkill = |args: &[&str]| {
        Command::new("taskkill")
            .args(args)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .status()
    };
    let esperar = |hasta: &dyn Fn() -> bool, cuartos: u32| {
        for _ in 0..cuartos {
            if hasta() {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
        hasta()
    };
    let err = root.join("logs").join("play.log.err");
    if larp_running() {
        let _ = taskkill(&["/IM", "larp.exe", "/F"]);
        esperar(&|| !larp_running(), 20);
        // launch.ps1 copia play.log.err al final de play.log y lo borra: unos segundos como mucho.
        if child.is_some() {
            esperar(&|| !err.exists(), 40);
        }
    }
    if let Some(child) = child {
        let pid = child.id().to_string();
        let _ = taskkill(&["/PID", &pid, "/T", "/F"]);
        let _ = child.wait();
    }
    if larp_running() {
        let _ = taskkill(&["/IM", "larp.exe", "/T", "/F"]);
    }
    if esperar(&|| !larp_running(), 20) {
        Ok(())
    } else {
        Err("larp.exe sigue abierto; ciérralo desde el Administrador de tareas".into())
    }
}

/// Abre una carpeta en el Explorador.
pub fn open_folder(path: &Path) {
    let _ = Command::new("explorer").arg(path).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Con un larp.exe falso (una copia de ping) lanzado como launch.ps1: Detener tiene que dejar
    /// que el script una play.log.err a play.log antes de cerrar la consola. Cierra cualquier
    /// larp.exe abierto, por eso solo se ejecuta a mano (`--ignored`).
    #[test]
    #[ignore]
    fn stop_lets_the_script_keep_the_log() {
        let root = std::env::temp_dir().join(format!("larp-detener-{}", std::process::id()));
        let logs = root.join("logs");
        std::fs::create_dir_all(&logs).unwrap();
        std::fs::copy(r"C:\Windows\System32\PING.EXE", root.join("larp.exe")).unwrap();
        let ps1 = root.join("launch.ps1");
        std::fs::write(
            &ps1,
            "$to = Join-Path $PSScriptRoot 'logs\\play.log'\n\
             $p = Start-Process -FilePath (Join-Path $PSScriptRoot 'larp.exe') -ArgumentList '-n','600','127.0.0.1' -NoNewWindow -PassThru -RedirectStandardOutput $to -RedirectStandardError \"$to.err\"\n\
             $null = $p.Handle\n\
             $p.WaitForExit()\n\
             Get-Content \"$to.err\" | Add-Content $to\n\
             Add-Content $to 'UNIDO'\n\
             Remove-Item -LiteralPath \"$to.err\"\n",
        )
        .unwrap();
        let cmd = root.join("juego.cmd");
        std::fs::write(&cmd, format!("@echo off\r\npowershell -NoProfile -ExecutionPolicy Bypass -File \"{}\"\r\npause\r\n", ps1.display())).unwrap();
        let mut child = Command::new("cmd")
            .arg("/c")
            .arg(&cmd)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .unwrap();
        for _ in 0..40 {
            if larp_running() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
        assert!(larp_running(), "el falso larp.exe no arrancó");
        detener(&root, Some(&mut child)).unwrap();
        assert!(!larp_running());
        assert!(
            child.try_wait().unwrap().is_some(),
            "la consola sigue abierta"
        );
        assert!(!logs.join("play.log.err").exists(), "play.log.err sin unir");
        let log = std::fs::read_to_string(logs.join("play.log")).unwrap();
        assert!(
            log.contains("UNIDO"),
            "launch.ps1 no terminó de guardar el log"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
