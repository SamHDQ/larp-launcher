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
        .map(|o| String::from_utf8_lossy(&o.stdout).to_ascii_lowercase().contains("\"larp.exe\""))
        .unwrap_or(false)
}

/// Cierra el juego a la fuerza: la consola que abrió el launcher con todo lo que cuelga de ella
/// (launch.ps1 y larp.exe) y cualquier otro larp.exe que siga abierto. Lo no guardado se pierde.
pub fn detener(child: Option<&mut Child>) -> Result<(), String> {
    let taskkill = |args: &[&str]| {
        Command::new("taskkill")
            .args(args)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .status()
    };
    if let Some(child) = child {
        let pid = child.id().to_string();
        let _ = taskkill(&["/PID", &pid, "/T", "/F"]);
        let _ = child.wait();
    }
    if larp_running() {
        let _ = taskkill(&["/IM", "larp.exe", "/T", "/F"]);
    }
    for _ in 0..20 {
        if !larp_running() {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    Err("larp.exe sigue abierto; ciérralo desde el Administrador de tareas".into())
}

/// Abre una carpeta en el Explorador.
pub fn open_folder(path: &Path) {
    let _ = Command::new("explorer").arg(path).spawn();
}
