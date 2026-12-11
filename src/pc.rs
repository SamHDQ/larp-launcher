//! «Tu PC»: qué componentes tiene el equipo (procesador, gráfica, memoria, disco, pantalla) y,
//! a partir de ellos, qué ajustes del juego se recomiendan y por qué.
//!
//! La detección pregunta a Windows con PowerShell (CIM y el registro de la gráfica) y a
//! `nvidia-smi` si hay una NVIDIA; tarda unos segundos, así que la app la lanza en otro hilo.
//! Las reglas (`recomendar`) son puras y se prueban sin PC.

use serde::Deserialize;
use std::path::Path;
use std::process::Command;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Gpu {
    pub nombre: String,
    pub fabricante: Fabricante,
    pub vram_mb: Option<u64>,
    pub driver: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fabricante {
    Nvidia,
    Amd,
    Intel,
    #[default]
    Otro,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Disco {
    pub nombre: String,
    /// SSD, HDD o desconocido.
    pub tipo: String,
    /// NVMe, SATA, USB…
    pub bus: String,
    pub libre_gb: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pc {
    pub cpu: String,
    pub nucleos: u32,
    pub hilos: u32,
    pub cpu_mhz: u32,
    /// La gráfica que usará el juego: la de verdad con más memoria (no las pantallas virtuales).
    pub gpu: Option<Gpu>,
    pub ram_mb: u64,
    pub ram_mhz: u32,
    pub ram_modulos: u32,
    /// Ancho, alto y hercios de la pantalla principal.
    pub pantalla: Option<(u32, u32, u32)>,
    /// El disco donde está el juego.
    pub disco_juego: Option<Disco>,
    pub windows: String,
    pub windows_build: u32,
}

// ------------------------------------------------------------------ detección

const SCRIPT: &str = r#"
$ErrorActionPreference = 'SilentlyContinue'
$juego = $args[0]
$cpu = Get-CimInstance Win32_Processor | Select-Object -First 1 Name, NumberOfCores, NumberOfLogicalProcessors, MaxClockSpeed
$vc = @(Get-CimInstance Win32_VideoController | ForEach-Object { [pscustomobject]@{ Name = $_.Name; Vendor = $_.AdapterCompatibility; Driver = $_.DriverVersion; W = $_.CurrentHorizontalResolution; H = $_.CurrentVerticalResolution; Hz = $_.CurrentRefreshRate } })
$reg = @(Get-ItemProperty 'HKLM:\SYSTEM\ControlSet001\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}\0*' | ForEach-Object { [pscustomobject]@{ Name = $_.DriverDesc; Bytes = [uint64]($_.'HardwareInformation.qwMemorySize') } })
$smi = $null
$exe = Get-Command nvidia-smi -ErrorAction SilentlyContinue
if ($exe) { $smi = (& $exe.Source --query-gpu=name,memory.total,driver_version --format=csv,noheader,nounits) -join "`n" }
$mem = @(Get-CimInstance Win32_PhysicalMemory | ForEach-Object { [pscustomobject]@{ Bytes = [uint64]$_.Capacity; Mhz = $_.ConfiguredClockSpeed } })
$os = Get-CimInstance Win32_OperatingSystem | Select-Object Caption, BuildNumber, TotalVisibleMemorySize
$disco = $null
if ($juego) {
  $letra = $juego.Substring(0, 1)
  $part = Get-Partition -DriveLetter $letra
  $d = $part | Get-Disk
  $pd = Get-PhysicalDisk | Where-Object { $_.DeviceId -eq [string]$d.Number } | Select-Object -First 1
  $vol = Get-Volume -DriveLetter $letra
  $disco = [pscustomobject]@{ Name = $d.FriendlyName; Media = [string]$pd.MediaType; Bus = [string]$d.BusType; Free = [uint64]$vol.SizeRemaining }
}
[pscustomobject]@{ Cpu = $cpu; Video = $vc; Reg = $reg; Smi = $smi; Mem = $mem; Os = $os; Disk = $disco } | ConvertTo-Json -Depth 4 -Compress
"#;

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Crudo {
    cpu: Option<CpuCrudo>,
    #[serde(default, deserialize_with = "lista")]
    video: Vec<VideoCrudo>,
    #[serde(default, deserialize_with = "lista")]
    reg: Vec<RegCrudo>,
    smi: Option<String>,
    #[serde(default, deserialize_with = "lista")]
    mem: Vec<MemCrudo>,
    os: Option<OsCrudo>,
    disk: Option<DiscoCrudo>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct CpuCrudo {
    name: Option<String>,
    number_of_cores: Option<u32>,
    number_of_logical_processors: Option<u32>,
    max_clock_speed: Option<u32>,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "PascalCase")]
struct VideoCrudo {
    name: Option<String>,
    vendor: Option<String>,
    driver: Option<String>,
    w: Option<u32>,
    h: Option<u32>,
    hz: Option<u32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RegCrudo {
    name: Option<String>,
    bytes: Option<u64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct MemCrudo {
    bytes: Option<u64>,
    mhz: Option<u32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct OsCrudo {
    caption: Option<String>,
    build_number: Option<String>,
    total_visible_memory_size: Option<u64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct DiscoCrudo {
    name: Option<String>,
    media: Option<String>,
    bus: Option<String>,
    free: Option<u64>,
}

/// ConvertTo-Json da un objeto suelto cuando la lista tiene uno solo.
fn lista<'de, D, T>(d: D) -> Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Uno<T> {
        Varios(Vec<T>),
        Uno(T),
        Nada(()),
    }
    Ok(match Option::<Uno<T>>::deserialize(d)? {
        Some(Uno::Varios(v)) => v,
        Some(Uno::Uno(x)) => vec![x],
        _ => Vec::new(),
    })
}

/// Pantallas y adaptadores que no son una gráfica de verdad.
fn virtual_(nombre: &str) -> bool {
    let n = nombre.to_lowercase();
    [
        "virtual",
        "parsec",
        "basic display",
        "basic render",
        "remote",
        "idd",
        "spacedesk",
        "meta",
        "citrix",
        "vmware",
        "hyper-v",
    ]
    .iter()
    .any(|x| n.contains(x))
}

fn fabricante(nombre: &str, vendor: &str) -> Fabricante {
    let t = format!("{nombre} {vendor}").to_lowercase();
    if t.contains("nvidia") || t.contains("geforce") || t.contains("rtx") {
        Fabricante::Nvidia
    } else if t.contains("amd") || t.contains("radeon") || t.contains("advanced micro") {
        Fabricante::Amd
    } else if t.contains("intel") || t.contains("arc") {
        Fabricante::Intel
    } else {
        Fabricante::Otro
    }
}

/// Pasa la salida JSON del script a un `Pc`.
fn interpretar(json: &str) -> Result<Pc, String> {
    let c: Crudo = serde_json::from_str(json.trim())
        .map_err(|e| format!("no entendí la respuesta de Windows: {e}"))?;
    let mut pc = Pc::default();
    if let Some(cpu) = c.cpu {
        pc.cpu = cpu
            .name
            .unwrap_or_default()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        pc.nucleos = cpu.number_of_cores.unwrap_or(0);
        pc.hilos = cpu.number_of_logical_processors.unwrap_or(0);
        pc.cpu_mhz = cpu.max_clock_speed.unwrap_or(0);
    }
    // nvidia-smi: «nombre, MiB, driver» por línea.
    let smi: Vec<(String, u64, String)> = c
        .smi
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let p: Vec<&str> = l.split(',').map(str::trim).collect();
            Some((
                p.first()?.to_string(),
                p.get(1)?.parse().ok()?,
                p.get(2).unwrap_or(&"").to_string(),
            ))
        })
        .collect();
    let mut gpus: Vec<Gpu> = Vec::new();
    for v in c
        .video
        .iter()
        .filter(|v| !virtual_(v.name.as_deref().unwrap_or("")))
    {
        let nombre = v.name.clone().unwrap_or_default();
        let fab = fabricante(&nombre, v.vendor.as_deref().unwrap_or(""));
        let mut vram = c
            .reg
            .iter()
            .filter(|r| r.name.as_deref() == Some(nombre.as_str()))
            .filter_map(|r| r.bytes)
            .filter(|&b| b > 0)
            .max()
            .map(|b| b >> 20);
        let mut driver = v.driver.clone().unwrap_or_default();
        if let Some((_, mib, drv)) =
            smi.iter()
                .find(|(n, _, _)| n == &nombre)
                .or(if fab == Fabricante::Nvidia {
                    smi.first()
                } else {
                    None
                })
        {
            vram = Some(*mib);
            if !drv.is_empty() {
                driver = drv.clone();
            }
        }
        if let (Some(w), Some(h)) = (v.w, v.h)
            && pc.pantalla.is_none()
            && w > 0
        {
            pc.pantalla = Some((w, h, v.hz.unwrap_or(0)));
        }
        gpus.push(Gpu {
            nombre,
            fabricante: fab,
            vram_mb: vram,
            driver,
        });
    }
    // La que usará el juego: primero las dedicadas conocidas, después la de más memoria.
    gpus.sort_by_key(|g| {
        (
            g.fabricante == Fabricante::Otro,
            std::cmp::Reverse(g.vram_mb.unwrap_or(0)),
        )
    });
    pc.gpu = gpus.into_iter().next();
    pc.ram_modulos = c.mem.len() as u32;
    pc.ram_mb = c.mem.iter().filter_map(|m| m.bytes).sum::<u64>() >> 20;
    pc.ram_mhz = c.mem.iter().filter_map(|m| m.mhz).max().unwrap_or(0);
    if let Some(os) = c.os {
        pc.windows = os.caption.unwrap_or_default().trim().to_string();
        pc.windows_build = os
            .build_number
            .and_then(|b| b.trim().parse().ok())
            .unwrap_or(0);
        if pc.ram_mb == 0 {
            pc.ram_mb = os.total_visible_memory_size.unwrap_or(0) / 1024;
        }
    }
    if let Some(d) = c.disk {
        let media = d.media.unwrap_or_default();
        let bus = d.bus.unwrap_or_default();
        let tipo = match media.as_str() {
            "SSD" | "4" => "SSD",
            "HDD" | "3" => "HDD",
            _ if bus == "NVMe" || bus == "17" => "SSD",
            _ => "desconocido",
        };
        let bus = match bus.as_str() {
            "17" => "NVMe".to_string(),
            "11" => "SATA".to_string(),
            "7" => "USB".to_string(),
            b => b.to_string(),
        };
        pc.disco_juego = Some(Disco {
            nombre: d.name.unwrap_or_default(),
            tipo: tipo.into(),
            bus,
            libre_gb: d.free.map(|b| b as f64 / 1e9),
        });
    }
    Ok(pc)
}

/// Detecta los componentes. `juego` es la carpeta del juego, para saber en qué disco está.
pub fn detectar(juego: Option<&Path>) -> Result<Pc, String> {
    let dir = std::env::temp_dir().join("larp-launcher");
    let _ = std::fs::create_dir_all(&dir);
    let script = dir.join("detectar-pc.ps1");
    std::fs::write(&script, SCRIPT)
        .map_err(|e| format!("no pude escribir el script de detección: {e}"))?;
    let mut cmd = Command::new("powershell");
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
        "-File",
    ])
    .arg(&script);
    cmd.arg(juego.map(|p| p.display().to_string()).unwrap_or_default());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // sin ventana
    }
    let out = cmd
        .output()
        .map_err(|e| format!("no pude preguntar a Windows: {e}"))?;
    let texto = String::from_utf8_lossy(&out.stdout);
    let json = texto
        .lines()
        .rev()
        .find(|l| l.trim_start().starts_with('{'))
        .ok_or("Windows no devolvió datos del equipo")?;
    interpretar(json)
}

// ------------------------------------------------------------------ valoración

/// Cómo de bien va un componente para este juego.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nota {
    Bien,
    Justo,
    Limita,
}

/// Nivel de la gráfica para este juego (que en tu RTX 5050 va a unos 20 FPS a 1080p).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Nivel {
    Bajo,
    Medio,
    Alto,
}

impl Nivel {
    pub fn texto(self) -> &'static str {
        match self {
            Nivel::Bajo => "de entrada",
            Nivel::Medio => "media",
            Nivel::Alto => "alta",
        }
    }
}

/// La serie y la gama de una gráfica por el número de su nombre: en NVIDIA las dos primeras
/// cifras son la serie y la tercera la gama (RTX 5050 → (50, 5)); en AMD e Intel, la primera y
/// la segunda (RX 7800 XT → (7, 8)).
fn serie_gama(nombre: &str, fab: Fabricante) -> Option<(u32, u32)> {
    let num = nombre
        .split(|c: char| !c.is_ascii_alphanumeric())
        .map(|t| t.trim_start_matches(|c: char| c.is_ascii_alphabetic()))
        .find(|t| (3..=4).contains(&t.len()) && t.chars().all(|c| c.is_ascii_digit()))?;
    let v: u32 = num.parse().ok()?;
    Some(match (fab, num.len()) {
        (Fabricante::Nvidia, 4) => (v / 100, (v / 10) % 10),
        (Fabricante::Nvidia, _) => (v / 100, (v / 10) % 10),
        (_, 4) => (v / 1000, (v / 100) % 10),
        (_, _) => (v / 100, (v / 10) % 10),
    })
}

pub fn nivel_gpu(g: &Gpu) -> Nivel {
    let vram = g.vram_mb.unwrap_or(0);
    if vram > 0 && vram < 6000 {
        return Nivel::Bajo;
    }
    let n = g.nombre.to_uppercase();
    match (g.fabricante, serie_gama(&g.nombre, g.fabricante)) {
        (Fabricante::Nvidia, Some((serie, gama))) if n.contains("RTX") => {
            // xx50 siempre de entrada; xx60 media desde la serie 30; xx70 en adelante, alta.
            match gama {
                0..=5 => Nivel::Bajo,
                6 if serie >= 30 => Nivel::Medio,
                6 => Nivel::Bajo,
                7 if serie == 20 => Nivel::Medio,
                _ => Nivel::Alto,
            }
        }
        (Fabricante::Nvidia, _) => Nivel::Bajo, // GTX y anteriores
        (Fabricante::Amd, Some((serie, gama))) if n.contains("RX") => match (serie, gama) {
            (_, 0..=5) => Nivel::Bajo,
            (5 | 6, 6) => Nivel::Bajo,
            (_, 6) => Nivel::Medio,
            (5, _) => Nivel::Medio,
            _ => Nivel::Alto,
        },
        (Fabricante::Intel, _)
            if n.contains("ARC")
                && (n.contains("A770")
                    || n.contains("A750")
                    || n.contains("B580")
                    || n.contains("B570")) =>
        {
            Nivel::Medio
        }
        (Fabricante::Intel, _) => Nivel::Bajo,
        _ if vram >= 12000 => Nivel::Alto,
        _ => Nivel::Medio,
    }
}

/// Lo que se dice de un componente: su veredicto y la explicación.
#[derive(Clone, Debug, PartialEq)]
pub struct Valoracion {
    pub nota: Nota,
    pub texto: String,
}

pub fn valorar_cpu(pc: &Pc) -> Valoracion {
    if pc.hilos >= 12 && pc.nucleos >= 6 {
        Valoracion {
            nota: Nota::Bien,
            texto: format!(
                "{} núcleos y {} hilos: suficiente. El emulador traduce el código de la consola en varios hilos a la vez y prepara los efectos gráficos en paralelo; con esto no es el cuello de botella.",
                pc.nucleos, pc.hilos
            ),
        }
    } else if pc.hilos >= 8 {
        Valoracion {
            nota: Nota::Justo,
            texto: format!(
                "{} núcleos y {} hilos: funciona, pero la primera preparación de efectos tarda más y puede haber tirones al entrar en zonas nuevas.",
                pc.nucleos, pc.hilos
            ),
        }
    } else {
        Valoracion {
            nota: Nota::Limita,
            texto: format!(
                "{} núcleos y {} hilos: poco para emular una consola de 8 núcleos. Espera tirones; cierra todo lo demás mientras juegas.",
                pc.nucleos, pc.hilos
            ),
        }
    }
}

pub fn valorar_gpu(pc: &Pc) -> Valoracion {
    let Some(g) = &pc.gpu else {
        return Valoracion {
            nota: Nota::Limita,
            texto: "No encontré una gráfica dedicada. El juego necesita una con DirectX 12.".into(),
        };
    };
    let vram = g
        .vram_mb
        .map(|m| format!("{:.0} GB", m as f64 / 1024.0))
        .unwrap_or_else(|| "memoria desconocida".into());
    let nivel = nivel_gpu(g);
    let extra = match g.fabricante {
        Fabricante::Nvidia => "Tiene DLSS (escalado de NVIDIA, el de mejor imagen) y Reflex.",
        Fabricante::Amd => "Usa FSR para escalar (DLSS es solo de NVIDIA).",
        _ => "Usa FSR para escalar (DLSS es solo de NVIDIA).",
    };
    let (nota, que) = match nivel {
        Nivel::Bajo => (
            Nota::Limita,
            "Es la pieza que marca los FPS: el juego carga la gráfica al 95–100 %. Hay que bajar la resolución interna (escalado) para ganar FPS.",
        ),
        Nivel::Medio => (
            Nota::Justo,
            "Mueve el juego con escalado; a 1080p puede ir con calidad equilibrada.",
        ),
        Nivel::Alto => (
            Nota::Bien,
            "Puede con el juego con buena calidad de escalado.",
        ),
    };
    let vram_txt = match g.vram_mb {
        Some(m) if m < 6000 => {
            " Con menos de 6 GB de VRAM las texturas tienen que ir 2 niveles por debajo."
        }
        Some(m) if m < 10000 => {
            " Con 8 GB de VRAM, las texturas un nivel por debajo evitan tirones y texturas borrosas que tardan en cargar."
        }
        _ => "",
    };
    Valoracion {
        nota,
        texto: format!("Gama {} con {vram}. {que}{vram_txt} {extra}", nivel.texto()),
    }
}

pub fn valorar_ram(pc: &Pc) -> Valoracion {
    let gb = (pc.ram_mb as f64 / 1024.0).round();
    let canal = if pc.ram_modulos == 1 {
        " Tienes un solo módulo: funciona en un canal, con la mitad de velocidad de memoria; dos módulos iguales ayudan."
    } else {
        ""
    };
    let mhz = if pc.ram_mhz > 0 {
        format!(" a {} MHz", pc.ram_mhz)
    } else {
        String::new()
    };
    if gb >= 32.0 {
        Valoracion {
            nota: Nota::Bien,
            texto: format!("{gb:.0} GB{mhz}: de sobra.{canal}"),
        }
    } else if gb >= 16.0 {
        Valoracion {
            nota: if pc.ram_modulos == 1 {
                Nota::Limita
            } else {
                Nota::Justo
            },
            texto: format!(
                "{gb:.0} GB{mhz}: justo. El juego con el emulador usa 9–10 GB; si el navegador, Discord u otros programas se comen el resto, Windows empieza a mover memoria al disco y salen tirones. Ciérralos antes de jugar.{canal}"
            ),
        }
    } else {
        Valoracion {
            nota: Nota::Limita,
            texto: format!(
                "{gb:.0} GB{mhz}: poco. El juego usa 9–10 GB y Windows tendrá que usar el disco como memoria: espera tirones fuertes.{canal}"
            ),
        }
    }
}

pub fn valorar_disco(pc: &Pc) -> Valoracion {
    let Some(d) = &pc.disco_juego else {
        return Valoracion {
            nota: Nota::Justo,
            texto: "No pude saber en qué disco está el juego.".into(),
        };
    };
    let libre = d
        .libre_gb
        .map(|g| format!(", {g:.0} GB libres"))
        .unwrap_or_default();
    let poco = d.libre_gb.is_some_and(|g| g < 30.0);
    let aviso = if poco {
        " Queda poco espacio: la caché de efectos y la de texturas crecen varios GB."
    } else {
        ""
    };
    match d.tipo.as_str() {
        "HDD" => Valoracion {
            nota: Nota::Limita,
            texto: format!(
                "{} (disco duro mecánico{libre}). El juego carga texturas sin parar mientras te mueves: en un disco mecánico aparecen tarde y hay tirones. Muévelo a un SSD.{aviso}",
                d.nombre
            ),
        },
        "SSD" => Valoracion {
            nota: if poco { Nota::Justo } else { Nota::Bien },
            texto: format!(
                "{} (SSD {}{libre}). Rápido: las texturas y la caché cargan sin esperas.{aviso}",
                d.nombre, d.bus
            ),
        },
        _ => Valoracion {
            nota: Nota::Justo,
            texto: format!(
                "{}{libre}. No sé si es SSD o disco mecánico.{aviso}",
                d.nombre
            ),
        },
    }
}

pub fn valorar_pantalla(pc: &Pc) -> Valoracion {
    match pc.pantalla {
        Some((w, h, hz)) => Valoracion {
            nota: Nota::Bien,
            texto: format!(
                "{w}×{h} a {hz} Hz. El juego no pasa de 60 FPS, así que los hercios de más no se aprovechan; si tu pantalla tiene G-SYNC o FreeSync, los FPS que varían se notan menos."
            ),
        },
        None => Valoracion {
            nota: Nota::Justo,
            texto: "No pude leer la resolución de la pantalla.".into(),
        },
    }
}

// ------------------------------------------------------------------ recomendaciones

/// Un ajuste recomendado: la clave en el archivo, el valor y por qué.
#[derive(Clone, Debug, PartialEq)]
pub struct Recomendado {
    pub key: &'static str,
    pub valor: String,
    pub por_que: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Recomendacion {
    /// Series S (true) o X.
    pub series_s: bool,
    pub por_que_consola: String,
    pub ajustes: Vec<Recomendado>,
}

pub fn recomendar(pc: &Pc) -> Recomendacion {
    let gpu = pc.gpu.clone().unwrap_or_default();
    let nivel = nivel_gpu(&gpu);
    let vram = gpu.vram_mb.unwrap_or(0);
    let nvidia = gpu.fabricante == Fabricante::Nvidia;
    let (ancho, alto) = pc.pantalla.map(|(w, h, _)| (w, h)).unwrap_or((1920, 1080));
    let mut a = Vec::new();
    let mut r = |key: &'static str, valor: &str, por_que: String| {
        a.push(Recomendado {
            key,
            valor: valor.into(),
            por_que,
        })
    };

    let series_s = vram < 10_000 || pc.ram_mb < 15_000 || nivel == Nivel::Bajo;
    let por_que_consola = if series_s {
        format!(
            "Series S: el juego se cree en la consola pequeña y pide menos memoria de vídeo y menos carga. {}",
            if vram > 0 && vram < 10_000 {
                format!(
                    "Con {:.0} GB de VRAM, Series X se queda sin memoria.",
                    vram as f64 / 1024.0
                )
            } else {
                "Tu gráfica va justa para Series X.".into()
            }
        )
    } else {
        "Series X: tu gráfica y tu memoria dan para el modo con más detalle.".into()
    };

    // Resolución: la de la pantalla, pero sin pasar de 1440p salvo en gráficas altas.
    let res = match (ancho, alto) {
        (w, _) if w >= 3840 && nivel == Nivel::Alto => "3840x2160",
        (w, h) if w >= 3440 && h == 1440 && nivel >= Nivel::Medio => "3440x1440",
        (w, h) if w >= 2560 && h >= 1440 && nivel >= Nivel::Medio => "2560x1440",
        _ => "1920x1080",
    };
    r(
        "resolution",
        res,
        if res == "1920x1080" && ancho > 1920 {
            format!(
                "Tu pantalla es de {ancho}×{alto}, pero tu gráfica va mejor a 1080p; el escalado de la pantalla lo agranda."
            )
        } else {
            format!(
                "La de tu pantalla ({ancho}×{alto}): la imagen sale nítida, sin reescalar en el monitor."
            )
        },
    );

    r(
        "frame_rate",
        if nivel == Nivel::Alto { "60" } else { "30" },
        if nivel == Nivel::Alto {
            "Tu gráfica puede pasar de 30; 60 se nota más fluido.".into()
        } else {
            "Tu gráfica no llega a 60 en este juego. Con el límite en 30 el ritmo es constante (como en consola) en vez de subir y bajar, que se nota más que unos FPS menos.".into()
        },
    );

    r(
        "upscaler",
        if nvidia { "dlss" } else { "fsr" },
        if nvidia {
            "DLSS dibuja a menos resolución y reconstruye la imagen con IA: es el que mejor imagen da por cada FPS en NVIDIA.".into()
        } else {
            "FSR dibuja a menos resolución y la agranda; funciona en cualquier gráfica (DLSS es solo de NVIDIA).".into()
        },
    );

    let alta_res = ancho >= 2560;
    let modo = match (nivel, alta_res) {
        (Nivel::Bajo, _) => "performance",
        (Nivel::Medio, false) => "balanced",
        (Nivel::Medio, true) => "performance",
        (Nivel::Alto, false) => "quality",
        (Nivel::Alto, true) => "balanced",
    };
    r(
        "upscaler_mode",
        modo,
        match modo {
            "performance" => "Rendimiento: dibuja a la mitad de resolución por lado (un 75 % menos de píxeles que nativa) y la reconstruye. Es el paso que más FPS da; a 1080p se nota algo más blando, pero es lo que permite acercarse a 30 FPS en tu gráfica.".into(),
            "balanced" => "Equilibrado: dibuja al 58 % por lado. Buen punto entre nitidez y FPS para tu gráfica.".into(),
            _ => "Calidad: dibuja al 67 % por lado; tu gráfica tiene margen para mejor imagen.".into(),
        },
    );

    r(
        "texture_detail",
        if vram > 0 && vram < 6000 {
            "2 levels down"
        } else if vram > 0 && vram < 10_000 {
            "1 level down"
        } else {
            "full"
        },
        if vram > 0 && vram < 10_000 {
            format!(
                "Con {:.0} GB de VRAM, las texturas completas llenan la memoria de la gráfica y el juego tiene que tirar y volver a cargar: tirones y texturas borrosas. Un nivel menos apenas se nota a la distancia normal.",
                vram as f64 / 1024.0
            )
        } else {
            "Tienes memoria de vídeo de sobra para las texturas completas.".into()
        },
    );

    let serie = serie_gama(&gpu.nombre, gpu.fabricante)
        .map(|s| s.0)
        .unwrap_or(0);
    let fg_dlss = nvidia && serie >= 40;
    let fg = if nivel == Nivel::Bajo { "off" } else { "2x" };
    r(
        "frame_generation",
        fg,
        if fg == "off" {
            "Apagada: inventa fotogramas entre los reales, pero si los reales van por debajo de 30 se nota retraso al mover el mando y fallos en los bordes. Mejor subir los FPS reales con el escalado.".into()
        } else {
            "2x: duplica los fotogramas que ves. Con tu gráfica la base pasa de 30, así que el retraso añadido es pequeño.".into()
        },
    );
    r(
        "frame_generator",
        if fg_dlss { "dlss" } else { "fsr" },
        if fg_dlss {
            "El de DLSS: tu gráfica (serie 40 o más nueva) lo tiene y es el de mejor imagen.".into()
        } else {
            "El de FSR: funciona en cualquier gráfica.".into()
        },
    );

    r(
        "reflex",
        if nvidia { "on" } else { "off" },
        if nvidia {
            "Encendido: reduce el retraso entre el mando y la pantalla sin coste. «Boost» además fuerza la gráfica a su reloj máximo todo el rato: más calor y ruido para casi nada.".into()
        } else {
            "Reflex es solo de NVIDIA.".into()
        },
    );

    r(
        "nvapi_cvv",
        if nvidia && pc.windows_build > 0 && pc.windows_build < 26100 {
            "on"
        } else {
            "default"
        },
        if nvidia && pc.windows_build > 0 && pc.windows_build < 26100 {
            "Tu Windows es anterior a 24H2: esta opción deja a la CPU escribir directamente en la memoria de la gráfica (necesita Resizable BAR activado en la BIOS).".into()
        } else {
            "Tu Windows (24H2 o más nuevo) ya trae esa función de serie; no hace falta forzarla."
                .into()
        },
    );

    Recomendacion {
        series_s,
        por_que_consola,
        ajustes: a,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ESTE_PC: &str = r#"{"Cpu":{"Name":"AMD Ryzen 5 5600X 6-Core Processor             ","NumberOfCores":6,"NumberOfLogicalProcessors":12,"MaxClockSpeed":3701},"Video":[{"Name":"Parsec Virtual Display Adapter","Vendor":"Parsec Cloud, Inc.","Driver":"0.45.0.0","W":null,"H":null,"Hz":null},{"Name":"NVIDIA GeForce RTX 5050","Vendor":"NVIDIA","Driver":"32.0.16.2140","W":1920,"H":1080,"Hz":180}],"Reg":[{"Name":"NVIDIA GeForce RTX 5050","Bytes":8589934592},{"Name":"Parsec Virtual Display Adapter","Bytes":0}],"Smi":"NVIDIA GeForce RTX 5050, 8151, 621.40","Mem":[{"Bytes":8589934592,"Mhz":3200},{"Bytes":8589934592,"Mhz":3200}],"Os":{"Caption":"Microsoft Windows 11 Pro","BuildNumber":"26200","TotalVisibleMemorySize":16697004},"Disk":{"Name":"Samsung SSD 970 EVO Plus 1TB","Media":"SSD","Bus":"NVMe","Free":300000000000}}"#;

    #[test]
    fn this_pc_is_read_without_the_virtual_displays() {
        let pc = interpretar(ESTE_PC).unwrap();
        assert_eq!(pc.cpu, "AMD Ryzen 5 5600X 6-Core Processor");
        assert_eq!((pc.nucleos, pc.hilos), (6, 12));
        let g = pc.gpu.as_ref().unwrap();
        assert_eq!(g.nombre, "NVIDIA GeForce RTX 5050");
        assert_eq!(g.vram_mb, Some(8151));
        assert_eq!(g.driver, "621.40");
        assert_eq!(pc.ram_mb, 16384);
        assert_eq!(pc.ram_modulos, 2);
        assert_eq!(pc.pantalla, Some((1920, 1080, 180)));
        assert_eq!(pc.disco_juego.as_ref().unwrap().tipo, "SSD");
        assert_eq!(pc.windows_build, 26200);
    }

    #[test]
    fn a_single_object_reads_as_a_list() {
        let pc = interpretar(r#"{"Video":{"Name":"AMD Radeon RX 7800 XT","Vendor":"Advanced Micro Devices, Inc.","W":2560,"H":1440,"Hz":144},"Reg":{"Name":"AMD Radeon RX 7800 XT","Bytes":17163091968},"Mem":{"Bytes":34359738368,"Mhz":6000}}"#).unwrap();
        let g = pc.gpu.unwrap();
        assert_eq!(g.fabricante, Fabricante::Amd);
        assert_eq!(g.vram_mb, Some(16368));
        assert_eq!(pc.ram_modulos, 1);
    }

    #[test]
    fn graphics_cards_get_their_tier() {
        let g = |n: &str, v: u64, f| Gpu {
            nombre: n.into(),
            fabricante: f,
            vram_mb: Some(v),
            driver: String::new(),
        };
        assert_eq!(
            serie_gama("NVIDIA GeForce RTX 5050", Fabricante::Nvidia),
            Some((50, 5))
        );
        assert_eq!(
            serie_gama("NVIDIA GeForce GTX 1660 SUPER", Fabricante::Nvidia),
            Some((16, 6))
        );
        assert_eq!(
            serie_gama("AMD Radeon RX 7800 XT", Fabricante::Amd),
            Some((7, 8))
        );
        assert_eq!(
            serie_gama("Intel(R) Arc(TM) B580 Graphics", Fabricante::Intel),
            Some((5, 8))
        );
        assert_eq!(
            nivel_gpu(&g("NVIDIA GeForce RTX 5050", 8151, Fabricante::Nvidia)),
            Nivel::Bajo
        );
        assert_eq!(
            nivel_gpu(&g("NVIDIA GeForce RTX 4060 Ti", 8188, Fabricante::Nvidia)),
            Nivel::Medio
        );
        assert_eq!(
            nivel_gpu(&g("NVIDIA GeForce RTX 3080", 10240, Fabricante::Nvidia)),
            Nivel::Alto
        );
        assert_eq!(
            nivel_gpu(&g(
                "NVIDIA GeForce GTX 1660 SUPER",
                6144,
                Fabricante::Nvidia
            )),
            Nivel::Bajo
        );
        assert_eq!(
            nivel_gpu(&g("AMD Radeon RX 7800 XT", 16368, Fabricante::Amd)),
            Nivel::Alto
        );
        assert_eq!(
            nivel_gpu(&g("AMD Radeon RX 6600", 8176, Fabricante::Amd)),
            Nivel::Bajo
        );
        assert_eq!(
            nivel_gpu(&g("NVIDIA GeForce RTX 3070", 4000, Fabricante::Nvidia)),
            Nivel::Bajo
        );
    }

    #[test]
    fn this_pc_gets_series_s_dlss_performance_and_lighter_textures() {
        let pc = interpretar(ESTE_PC).unwrap();
        let r = recomendar(&pc);
        let v = |k: &str| {
            r.ajustes
                .iter()
                .find(|a| a.key == k)
                .map(|a| a.valor.clone())
                .unwrap()
        };
        assert!(r.series_s);
        assert_eq!(v("resolution"), "1920x1080");
        assert_eq!(v("frame_rate"), "30");
        assert_eq!(v("upscaler"), "dlss");
        assert_eq!(v("upscaler_mode"), "performance");
        assert_eq!(v("texture_detail"), "1 level down");
        assert_eq!(v("frame_generation"), "off");
        assert_eq!(v("frame_generator"), "dlss");
        assert_eq!(v("reflex"), "on");
        assert_eq!(v("nvapi_cvv"), "default");
        assert_eq!(valorar_cpu(&pc).nota, Nota::Bien);
        assert_eq!(valorar_ram(&pc).nota, Nota::Justo);
        assert_eq!(valorar_disco(&pc).nota, Nota::Bien);
        assert_eq!(valorar_gpu(&pc).nota, Nota::Limita);
    }

    #[test]
    fn every_recommended_value_is_one_the_game_takes() {
        use crate::settings::CHOICES;
        let pcs = [
            interpretar(ESTE_PC).unwrap(),
            Pc {
                gpu: Some(Gpu {
                    nombre: "AMD Radeon RX 7900 XTX".into(),
                    fabricante: Fabricante::Amd,
                    vram_mb: Some(24000),
                    driver: String::new(),
                }),
                pantalla: Some((3840, 2160, 120)),
                ram_mb: 32768,
                ..Pc::default()
            },
        ];
        let ini = std::fs::read_to_string(
            r"C:\Users\samue\Proyectos\larp-prueba\data\7952987A\settings.ini",
        )
        .unwrap_or_default();
        let f10 = crate::settings::opciones(&ini);
        for pc in &pcs {
            for a in recomendar(pc).ajustes {
                if let Some(c) = CHOICES.iter().find(|c| c.key == a.key) {
                    assert!(
                        c.options.iter().any(|(v, _)| *v == a.valor),
                        "{} = {}",
                        a.key,
                        a.valor
                    );
                } else if let Some(o) = f10.iter().find(|o| o.key == a.key) {
                    assert!(o.valores.contains(&a.valor), "{} = {}", a.key, a.valor);
                }
            }
        }
    }

    #[test]
    #[ignore]
    fn detects_this_machine() {
        let pc = detectar(Some(Path::new(r"C:\Games"))).unwrap();
        println!("{pc:#?}");
        assert!(pc.gpu.is_some());
    }
}
