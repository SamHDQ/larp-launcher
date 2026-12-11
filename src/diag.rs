//! Diagnóstico de cada partida a partir de su log (`logs\play.log` y las copias `play-*.log`).
//!
//! El emulador escribe cada 5 s los FPS, los tiempos entre fotogramas, lo ocupada que va la tarjeta,
//! las draws y la VRAM; cada minuto la RAM del proceso y los rechazos del streaming de texturas; y,
//! sueltos, los avisos y los cambios de estado. De ahí salen la línea de tiempo, los tirones con lo
//! que pasaba alrededor, los avisos agrupados y unos «hallazgos» con ideas para la build. `informe`
//! lo junta todo en Markdown (logs\diagnostico\), pensado para que Claude lo lea y proponga cambios.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Una muestra de 5 s.
#[derive(Clone, Debug, Default)]
pub struct Sample {
    /// Minutos desde el principio del log.
    pub t: f64,
    pub fps: f64,
    pub ms_frame: f64,
    pub prep_ms: f64,
    pub draws: f64,
    pub gpu_busy: Option<f64>,
    pub mediana: f64,
    pub p99: f64,
    pub peor: f64,
    /// p95 del cambio de un fotograma al siguiente: lo irregular del ritmo.
    pub ritmo95: f64,
    pub sin_pipeline: f64,
    pub haciendo: f64,
    pub vram: Option<f64>,
    pub vram_presupuesto: Option<f64>,
    pub compartida: Option<f64>,
}

#[derive(Clone, Debug, Default)]
pub struct Streaming {
    pub t: f64,
    pub rechazos: f64,
    pub mb: f64,
    pub segundos: f64,
    pub en_uso: f64,
    pub presupuesto: f64,
}

#[derive(Clone, Debug)]
pub struct Aviso {
    pub nivel: String,
    pub origen: String,
    pub texto: String,
    pub veces: usize,
    pub primera: f64,
}

#[derive(Clone, Debug)]
pub struct Evento {
    pub t: f64,
    pub texto: String,
}

#[derive(Clone, Debug)]
pub struct Tiron {
    pub muestra: Sample,
    /// Eventos y avisos a menos de 6 s.
    pub cerca: Vec<String>,
    /// Hubo rechazos de streaming en ese minuto.
    pub streaming: bool,
}

#[derive(Clone, Debug)]
pub struct Hallazgo {
    /// 0 = bien / info, 1 = a vigilar, 2 = problema.
    pub gravedad: u8,
    pub titulo: String,
    pub detalle: String,
    /// Qué se podría hacer (ajustes o código de la build).
    pub idea: String,
}

#[derive(Clone, Debug, Default)]
pub struct Session {
    pub file: PathBuf,
    pub fecha: String,
    pub commit: String,
    pub minutos: f64,
    pub fps_media: Option<f64>,
    /// La peor media de 5 s.
    pub fps_peor: Option<f64>,
    /// El fotograma más lento de la partida, en ms.
    pub frame_peor_ms: Option<f64>,
    /// Tramos de 5 s con algún fotograma de más de 100 ms.
    pub tirones: usize,
    pub ram_max_mb: Option<f64>,
    pub ram_media_mb: Option<f64>,
    pub vram_max_mb: Option<f64>,
    pub vram_presupuesto_mb: Option<f64>,
    pub gpu_media: Option<f64>,
    pub fps_objetivo: Option<f64>,
    pub stream_presupuesto: Option<f64>,
    pub rechazos_total: f64,
    pub exe_sha: String,
    /// Cabecera del log: versión, exe, sistema, tarjeta, arranque...
    pub info: Vec<(String, String)>,
    /// Los ajustes que más pesan, de la línea `settings`.
    pub ajustes: Vec<(String, String)>,
    pub muestras: Vec<Sample>,
    pub memoria: Vec<(f64, f64)>,
    pub streaming: Vec<Streaming>,
    pub avisos: Vec<Aviso>,
    pub eventos: Vec<Evento>,
    pub peores: Vec<Tiron>,
    pub hallazgos: Vec<Hallazgo>,
    pub final_: String,
    /// El juego se cerró cerrando su ventana (lo normal).
    pub cerrada: bool,
    /// Tramos de pantalla de carga (casi sin draws): no cuentan para tirones.
    pub carga: usize,
    /// Con `LARP_CARD_TIMES`: lo que ocupó la tarjeta cada cosa, en ms por fotograma de media
    /// (ponderada por fotogramas) y el máximo de un informe, de más a menos; y la cola de gráficos
    /// entera, en ms por fotograma.
    pub tarjeta: Vec<TiempoTarjeta>,
    pub tarjeta_total: Option<f64>,
}

#[derive(Clone, Debug, Default)]
pub struct TiempoTarjeta {
    pub nombre: String,
    pub ms: f64,
    pub ms_max: f64,
}

/// Una línea de `LARP_CARD_TIMES`: fotogramas, ms por fotograma de la cola de gráficos y cada cosa
/// con sus ms por fotograma (sin «between lists», que es la tarjeta esperando, no trabajo).
fn tiempos_tarjeta(msg: &str) -> Option<(f64, f64, Vec<(String, f64)>)> {
    let frames = num_after(msg, "per frame over ")?;
    let total = num_after(msg, "graphics queue ")?;
    let lista = msg.split_once("the longest stretch in ms): ")?.1;
    let lista = lista
        .split_once("; the draws of all pipelines")
        .map_or(lista, |x| x.0);
    let mut cosas = Vec::new();
    for e in lista.split("; ") {
        // «nombre 1.234 (5.0, 0.567)»
        let Some((antes, _)) = e.rsplit_once(" (") else {
            continue;
        };
        let Some((nombre, ms)) = antes.rsplit_once(' ') else {
            continue;
        };
        let Ok(ms) = ms.parse::<f64>() else { continue };
        if !nombre.starts_with("between lists") {
            cosas.push((nombre.to_string(), ms));
        }
    }
    Some((frames, total, cosas))
}

/// Un tramo de pantalla de carga o menú vacío: la tarjeta casi no dibuja.
pub fn es_carga(m: &Sample) -> bool {
    m.draws < 100.0
}

/// Quita los códigos de color (ESC [ ... m) que a veces trae el log.
fn strip_ansi(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            for c in chars.by_ref() {
                if c == 'm' {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// El número que sigue a `marker` en `line`.
fn num_after(line: &str, marker: &str) -> Option<f64> {
    let rest = &line[line.find(marker)? + marker.len()..];
    let rest = rest.trim_start();
    let end = rest
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(rest.len());
    rest[..end].parse().ok()
}

/// El número justo antes de `marker` (como en «60.6 fps,»).
fn num_before(line: &str, marker: &str) -> Option<f64> {
    let head = &line[..line.find(marker)?];
    let head = head.trim_end();
    let start = head
        .rfind(|c: char| !(c.is_ascii_digit() || c == '.'))
        .map_or(0, |i| i + 1);
    head[start..].parse().ok()
}

/// Segundos desde medianoche de una marca `2026-12-10T12:35:33.22Z` al principio de la línea.
fn seconds(line: &str) -> Option<f64> {
    if line.get(4..5) != Some("-") || line.get(10..11) != Some("T") {
        return None;
    }
    let t = line.get(11..19)?;
    let mut parts = t.split(':').map(|p| p.parse::<f64>().ok());
    let frac: f64 = line
        .get(19..)
        .and_then(|r| r.strip_prefix('.'))
        .map_or(0.0, |r| {
            let d: String = r.chars().take_while(|c| c.is_ascii_digit()).collect();
            format!("0.{d}").parse().unwrap_or(0.0)
        });
    Some(parts.next()?? * 3600.0 + parts.next()?? * 60.0 + parts.next()?? + frac)
}

/// `(nivel, origen, mensaje)` de una línea con marca de tiempo.
fn split_line(line: &str) -> Option<(&str, &str, &str)> {
    let rest = line.split_once(char::is_whitespace)?.1.trim_start();
    let (nivel, rest) = rest.split_once(char::is_whitespace)?;
    let (origen, msg) = rest.trim_start().split_once(": ")?;
    Some((nivel, origen, msg))
}

fn cut(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(n).collect::<String>())
    }
}

/// Ajustes de la línea `settings ... options set:` que más influyen en rendimiento e imagen.
const AJUSTES_CLAVE: &[&str] = &[
    "resolution",
    "frame_rate",
    "upscaler",
    "upscaler_mode",
    "frame_generation",
    "frame_generator",
    "reflex",
    "texture_detail",
    "texture_quality",
    "texture_streaming_quality",
    "texture_distance_all",
    "object_detail_distance",
    "lighting_quality",
    "global_illumination_quality",
    "reflection_quality",
    "water_quality",
    "async_compute_enabled",
    "transfer_queues_enabled",
];

/// Una línea periódica (estadísticas), que no cuenta como evento.
fn periodica(origen: &str, msg: &str) -> bool {
    matches!(
        origen,
        "larp_gpu::host" | "larp_gpu::reflex" | "larp_gpu::shadow" | "larp_gpu::shader_replace"
    ) && (msg.contains("fps,")
        || msg.contains("times between presents")
        || msg.contains("card memory, the system's count")
        || msg.contains("Reflex:")
        || msg.starts_with("memory:")
        || msg.starts_with("  ")
        || msg.contains("shader replacements"))
        || origen == "larp_gpu::pager" && msg.contains("refusals of")
        || origen == "larp_gpu::frame" && msg.contains("frame interval")
}

pub fn parse(text: &str) -> Session {
    let mut s = Session::default();
    let mut first: Option<f64> = None;
    let mut cur = Sample::default();
    let mut avisos: BTreeMap<(String, String), Aviso> = BTreeMap::new();
    // LARP_CARD_TIMES: por nombre, ms·fotograma sumados y el máximo; fotogramas y cola en total.
    let mut tarjeta: BTreeMap<String, (f64, f64)> = BTreeMap::new();
    let (mut t_frames, mut t_cola) = (0.0, 0.0);
    for raw in text.lines() {
        let line = strip_ansi(raw);
        let Some(abs) = seconds(&line) else {
            // Cabecera: «clave      valor».
            let Some((k, v)) = line.split_once("  ") else {
                continue;
            };
            let (k, v) = (k.trim().to_string(), v.trim().to_string());
            if k.is_empty() || k.contains(' ') && k != "title dll" && k != "mapped at" {
                continue;
            }
            if k == "larp" {
                if let Some(i) = v.find("commit ") {
                    s.commit = v[i + 7..]
                        .split_whitespace()
                        .next()
                        .unwrap_or("")
                        .chars()
                        .take(12)
                        .collect();
                }
            }
            if k == "exe" {
                if let Some(i) = v.find("SHA-256 ") {
                    s.exe_sha = v[i + 8..].trim().to_uppercase();
                }
            }
            if k == "settings" && v.contains("options set:") {
                let list = v.split_once("options set:").map(|x| x.1).unwrap_or("");
                let (set, fixed) = list
                    .split_once("; fixed by the environment:")
                    .unwrap_or((list, ""));
                for kv in set.split(", ") {
                    if let Some((a, b)) = kv.trim().split_once('=') {
                        if AJUSTES_CLAVE.contains(&a) {
                            s.ajustes.push((a.to_string(), b.to_string()));
                        }
                    }
                }
                for kv in fixed.split(", ") {
                    if let Some((a, b)) = kv.trim().split_once('=') {
                        let b = b.split_whitespace().next().unwrap_or(b);
                        if let Some(x) = s.ajustes.iter_mut().find(|x| x.0 == a) {
                            x.1 = format!("{b} (por el lanzador)");
                        }
                    }
                }
                continue;
            }
            if matches!(
                k.as_str(),
                "larp"
                    | "exe"
                    | "os"
                    | "cpu"
                    | "memory"
                    | "launch"
                    | "gpu"
                    | "console"
                    | "build"
                    | "nvidia"
                    | "resolution"
            ) || k == "settings" && v.starts_with("menu")
            {
                s.info.push((k, cut(&v, 400)));
            }
            continue;
        };
        let f = *first.get_or_insert(abs);
        let t = (if abs >= f { abs - f } else { abs + 86400.0 - f }) / 60.0;
        s.minutos = t;
        let Some((nivel, origen, msg)) = split_line(&line) else {
            continue;
        };

        if msg.contains("(LARP_CARD_TIMES), per frame over") {
            // Solo con el juego en marcha: en carga apenas dibuja y bajaría las medias.
            if let Some((frames, total, cosas)) =
                tiempos_tarjeta(msg).filter(|_| cur.draws >= 100.0)
            {
                t_frames += frames;
                t_cola += total * frames;
                for (nombre, ms) in cosas {
                    let e = tarjeta.entry(nombre).or_default();
                    e.0 += ms * frames;
                    e.1 = e.1.max(ms);
                }
            }
        } else if msg.contains("times between presents") {
            cur = Sample {
                t,
                ..Default::default()
            };
            cur.mediana = num_after(msg, "median ").unwrap_or(0.0);
            cur.p99 = num_after(msg, "99th ").unwrap_or(0.0);
            cur.peor = num_after(msg, "longest ").unwrap_or(0.0);
            cur.ritmo95 = msg
                .split_once("change from one to the next")
                .and_then(|x| num_after(x.1, "95th percentile "))
                .unwrap_or(0.0);
        } else if msg.contains(" fps, ") && msg.contains("ms/frame") {
            cur.t = t;
            cur.fps = num_before(msg, " fps,").unwrap_or(0.0);
            cur.ms_frame = num_before(msg, " ms/frame").unwrap_or(0.0);
            cur.prep_ms = num_before(msg, " ms preparing").unwrap_or(0.0);
            cur.draws = num_before(msg, " draws/frame").unwrap_or(0.0);
            cur.gpu_busy = num_after(msg, "the card about ");
            cur.sin_pipeline = num_before(msg, " without a host pipeline").unwrap_or(0.0);
            cur.haciendo = num_before(msg, " being made").unwrap_or(0.0);
        } else if msg.contains("the card's own in use") {
            cur.vram = num_after(msg, "the card's own in use ");
            cur.vram_presupuesto = num_after(msg, "of a budget of ");
            cur.compartida = num_after(msg, "shared with the card in use ");
            if cur.fps > 0.0 {
                s.muestras.push(cur.clone());
            }
        } else if origen == "larp_gpu::shadow" && msg.starts_with("memory: process") {
            if let Some(v) = num_after(msg, "memory: process ") {
                s.memoria.push((t, v));
            }
        } else if origen == "larp_gpu::pager" && msg.contains("refusals of") {
            s.streaming.push(Streaming {
                t,
                rechazos: num_before(msg, " refusals of").unwrap_or(0.0),
                mb: num_before(msg, " MB in all").unwrap_or(0.0),
                segundos: num_before(msg, " s (in use").unwrap_or(60.0),
                en_uso: num_after(msg, "in use ").unwrap_or(0.0),
                presupuesto: num_before(msg, " MB budget").unwrap_or(0.0),
            });
        }
        if origen == "larp_gpu::pager" && msg.contains("pool budget lowered from") {
            s.stream_presupuesto = num_before(msg, " MB (");
        }
        if origen == "larp_gpu::frame" && msg.contains("interval=") {
            if let Some(ms) = num_after(msg, "interval=") {
                if ms > 0.0 {
                    s.fps_objetivo = Some((1000.0 / ms).round());
                }
            }
        }
        if origen == "larp_hle::modules::lifecycle" {
            if msg.contains("window closed") {
                s.cerrada = true;
            }
            s.final_ = msg.to_string();
        }
        if nivel == "WARN" || nivel == "ERROR" {
            // Agrupados por origen y el principio del mensaje, sin los números.
            let clave: String = msg
                .chars()
                .take(70)
                .filter(|c| !c.is_ascii_digit())
                .collect();
            avisos
                .entry((origen.to_string(), clave))
                .and_modify(|a| a.veces += 1)
                .or_insert(Aviso {
                    nivel: nivel.into(),
                    origen: origen.into(),
                    texto: cut(msg, 600),
                    veces: 1,
                    primera: t,
                });
        }
        if !periodica(origen, msg) && t > 0.05 {
            s.eventos.push(Evento {
                t,
                texto: cut(&format!("{nivel} {origen}: {msg}"), 300),
            });
        }
    }
    s.avisos = avisos.into_values().collect();
    if t_frames > 0.0 {
        s.tarjeta_total = Some(t_cola / t_frames);
        s.tarjeta = tarjeta
            .into_iter()
            .map(|(nombre, (suma, ms_max))| TiempoTarjeta {
                nombre,
                ms: suma / t_frames,
                ms_max,
            })
            .collect();
        s.tarjeta.sort_by(|a, b| b.ms.total_cmp(&a.ms));
    }
    s.avisos.sort_by(|a, b| a.primera.total_cmp(&b.primera));
    if s.eventos.len() > 300 {
        s.eventos.truncate(300);
    }

    let fps: Vec<f64> = s.muestras.iter().map(|m| m.fps).collect();
    if !fps.is_empty() {
        s.fps_media = Some(fps.iter().sum::<f64>() / fps.len() as f64);
        s.fps_peor = fps.iter().copied().reduce(f64::min);
    }
    s.carga = s.muestras.iter().filter(|m| es_carga(m)).count();
    s.frame_peor_ms = s
        .muestras
        .iter()
        .filter(|m| !es_carga(m))
        .map(|m| m.peor)
        .reduce(f64::max);
    s.tirones = s
        .muestras
        .iter()
        .filter(|m| m.peor > 100.0 && !es_carga(m))
        .count();
    let busy: Vec<f64> = s.muestras.iter().filter_map(|m| m.gpu_busy).collect();
    if !busy.is_empty() {
        s.gpu_media = Some(busy.iter().sum::<f64>() / busy.len() as f64);
    }
    s.vram_max_mb = s.muestras.iter().filter_map(|m| m.vram).reduce(f64::max);
    s.vram_presupuesto_mb = s.muestras.iter().rev().find_map(|m| m.vram_presupuesto);
    if !s.memoria.is_empty() {
        s.ram_media_mb = Some(s.memoria.iter().map(|m| m.1).sum::<f64>() / s.memoria.len() as f64);
        s.ram_max_mb = s.memoria.iter().map(|m| m.1).reduce(f64::max);
    }
    s.rechazos_total = s.streaming.iter().map(|x| x.rechazos).sum();

    // Los peores tirones, con lo que pasaba alrededor.
    let mut worst: Vec<&Sample> = s
        .muestras
        .iter()
        .filter(|m| m.peor > 100.0 && !es_carga(m))
        .collect();
    worst.sort_by(|a, b| b.peor.total_cmp(&a.peor));
    s.peores = worst
        .into_iter()
        .take(15)
        .map(|m| Tiron {
            muestra: m.clone(),
            cerca: s
                .eventos
                .iter()
                .filter(|e| (e.t - m.t).abs() * 60.0 <= 6.0)
                .map(|e| e.texto.clone())
                .take(5)
                .collect(),
            streaming: s
                .streaming
                .iter()
                .any(|x| x.rechazos > 0.0 && m.t <= x.t && m.t >= x.t - x.segundos / 60.0),
        })
        .collect();
    s.hallazgos = hallazgos(&s);
    s
}

fn pct(n: usize, of: usize) -> f64 {
    if of == 0 {
        0.0
    } else {
        n as f64 * 100.0 / of as f64
    }
}

fn ram_total(s: &Session) -> Option<f64> {
    s.info
        .iter()
        .find(|(k, _)| k == "memory")
        .and_then(|(_, v)| num_before(v, " MB of RAM"))
}

/// Reglas sobre la partida: qué limita, qué falla y qué se podría tocar.
fn hallazgos(s: &Session) -> Vec<Hallazgo> {
    let mut out = Vec::new();
    let n = s.muestras.len();
    if n == 0 {
        return out;
    }
    let objetivo = s.fps_objetivo.unwrap_or(30.0);
    let fps = s.fps_media.unwrap_or(0.0);
    let gpu_lleno = s
        .muestras
        .iter()
        .filter(|m| m.gpu_busy.is_some_and(|b| b >= 95.0))
        .count();
    let lentos = s.muestras.iter().filter(|m| m.fps < objetivo * 0.9).count();
    let lentos_gpu = s
        .muestras
        .iter()
        .filter(|m| m.fps < objetivo * 0.9 && m.gpu_busy.is_some_and(|b| b >= 95.0))
        .count();
    let lentos_cpu = s
        .muestras
        .iter()
        .filter(|m| m.fps < objetivo * 0.9 && m.gpu_busy.is_some_and(|b| b < 75.0))
        .count();

    if fps >= objetivo * 0.95 {
        out.push(Hallazgo {
            gravedad: 0,
            titulo: format!("Llega a los {objetivo:.0} FPS"),
            detalle: format!("Media de {fps:.1} FPS."),
            idea: String::new(),
        });
    } else {
        out.push(Hallazgo {
            gravedad: if fps < objetivo * 0.8 { 2 } else { 1 },
            titulo: format!("No llega a los {objetivo:.0} FPS"),
            detalle: format!(
                "Media de {fps:.1} FPS; el {:.0} % del tiempo por debajo de {:.0}. De esos tramos lentos, la tarjeta iba al límite (≥95 %) en el {:.0} % y desahogada (<75 %) en el {:.0} %.",
                pct(lentos, n),
                objetivo * 0.9,
                pct(lentos_gpu, lentos),
                pct(lentos_cpu, lentos)
            ),
            idea: if lentos_gpu >= lentos_cpu {
                "Limita la tarjeta: bajar la calidad del escalado (DLSS Calidad/Equilibrado en vez de Ultra calidad) es lo que más FPS da. En la build: buscar pases caros en GPU (sombras, agua, volumétricos) con un perfil de PIX en las zonas lentas.".into()
            } else {
                "Limita el emulador en la CPU (la tarjeta espera): mirar «ms preparing» y las draws por fotograma de esos tramos; en la build, el coste por draw de larp_gpu (grabación de comandos, descriptores) y el número de hilos de grabación.".into()
            },
        });
    }
    if pct(gpu_lleno, n) > 60.0 {
        out.push(Hallazgo {
            gravedad: 1,
            titulo: "La tarjeta va al límite casi siempre".into(),
            detalle: format!("Ocupada ≥95 % en el {:.0} % de los tramos (media {:.0} %).", pct(gpu_lleno, n), s.gpu_media.unwrap_or(0.0)),
            idea: "Cualquier ahorro de GPU en la build se nota en FPS directamente. Ajuste rápido: escalado más bajo o generación de fotogramas.".into(),
        });
    }

    // Tirones y su causa probable.
    if s.tirones > 0 {
        let con_pipelines = s
            .muestras
            .iter()
            .filter(|m| {
                m.peor > 100.0 && !es_carga(m) && (m.haciendo > 0.0 || m.sin_pipeline > 0.0)
            })
            .count();
        let con_streaming = s.peores.iter().filter(|t| t.streaming).count();
        let con_draws = s
            .muestras
            .windows(2)
            .filter(|w| {
                w[1].peor > 100.0
                    && !es_carga(&w[1])
                    && w[0].draws > 0.0
                    && w[1].draws > w[0].draws * 1.8
            })
            .count();
        out.push(Hallazgo {
            gravedad: if s.tirones as f64 / s.minutos.max(1.0) > 1.0 { 2 } else { 1 },
            titulo: format!("{} tramos con tirones (fotogramas de más de 100 ms)", s.tirones),
            detalle: format!(
                "{:.1} por minuto; el peor de {:.0} ms. Coinciden con pipelines haciéndose: {con_pipelines}; con rechazos de streaming (de los 15 peores): {con_streaming}; con un salto brusco de draws: {con_draws}.",
                s.tirones as f64 / s.minutos.max(1.0),
                s.frame_peor_ms.unwrap_or(0.0)
            ),
            idea: if con_pipelines > s.tirones / 3 {
                "Muchos tirones son de compilar shaders: dejar que «preparar» termine y no borrar la caché. En la build: más pipelines precompilados o compilarlos antes de que se dibujen.".into()
            } else if con_streaming > 3 {
                "Muchos tirones caen con el streaming al límite: subir stream_budget si sobra VRAM o bajar detalle de texturas. En la build: que larp_gpu::pager reparta mejor el presupuesto o suba texturas en varios fotogramas.".into()
            } else {
                "No hay una causa clara en el log: los tirones coinciden con cambios de escena (más draws) o con la tarjeta al límite. Mirar los «Peores tirones» del informe uno a uno.".into()
            },
        });
    } else {
        out.push(Hallazgo {
            gravedad: 0,
            titulo: "Sin tirones fuertes".into(),
            detalle: "Ningún fotograma pasó de 100 ms.".into(),
            idea: String::new(),
        });
    }
    let irregular = s.muestras.iter().filter(|m| m.ritmo95 > 10.0).count();
    if pct(irregular, n) > 25.0 {
        out.push(Hallazgo {
            gravedad: 1,
            titulo: "Ritmo de fotogramas irregular".into(),
            detalle: format!("En el {:.0} % de los tramos, el 5 % de los fotogramas cambia más de 10 ms respecto al anterior: se nota a saltos aunque los FPS medios sean buenos.", pct(irregular, n)),
            idea: "Limitar a 30 FPS con Reflex activo ayuda. En la build: revisar el ritmo de presentación (larp_gpu::frame / host present).".into(),
        });
    }

    // VRAM.
    if let (Some(max), Some(budget)) = (s.vram_max_mb, s.vram_presupuesto_mb) {
        let alto = s
            .muestras
            .iter()
            .filter(|m| {
                m.vram
                    .zip(m.vram_presupuesto)
                    .is_some_and(|(v, b)| v > b * 0.92)
            })
            .count();
        if max > budget * 0.92 {
            out.push(Hallazgo {
                gravedad: if max > budget { 2 } else { 1 },
                titulo: "VRAM al límite".into(),
                detalle: format!("Máximo {max:.0} MB de {budget:.0} MB ({:.0} %); por encima del 92 % en el {:.0} % de los tramos. Al pasarse, Windows mueve memoria a la RAM y salen tirones y texturas que tardan.", max * 100.0 / budget, pct(alto, n)),
                idea: "Bajar detalle de texturas o el escalado. En la build: heaps de texturas más pequeños (ya en 32 MB), liberar antes las texturas que no se ven, revisar la memoria compartida.".into(),
            });
        }
    }
    // Streaming.
    if s.rechazos_total > 0.0 {
        let minutos_con = s.streaming.iter().filter(|x| x.rechazos > 1000.0).count();
        out.push(Hallazgo {
            gravedad: if minutos_con > 3 { 2 } else { 1 },
            titulo: "Streaming de texturas sin presupuesto".into(),
            detalle: format!(
                "{} cargas rechazadas en total; {minutos_con} tramos con más de mil. El juego pidió {:.0} MB de presupuesto y lo llenó: los modelos y texturas lejanos se quedan en baja calidad o no aparecen (el «ghosting» de texturas).",
                fmt_num(s.rechazos_total),
                s.stream_presupuesto.unwrap_or(0.0)
            ),
            idea: "Si sobra VRAM, subir stream_budget (menú F10); si no, bajar texture_detail. En la build: que el pager libere antes lo que ya no se ve en vez de rechazar, o que avise al juego para que pida menos.".into(),
        });
    }
    // RAM.
    if let Some(max) = s.ram_max_mb {
        let total = ram_total(s).unwrap_or(16384.0);
        let pausa = s
            .eventos
            .iter()
            .any(|e| e.texto.contains("commit headroom"));
        if max > total * 0.45 || pausa {
            out.push(Hallazgo {
                gravedad: if pausa { 2 } else { 1 },
                titulo: "Mucha RAM".into(),
                detalle: format!(
                    "El emulador llegó a {max:.0} MB de {total:.0} MB de RAM.{}",
                    if pausa { " Windows se quedó casi sin memoria comprometible y el emulador dejó de guardar pipelines para no cerrarse." } else { "" }
                ),
                idea: "Cerrar programas en segundo plano. En la build: recortar las copias de memoria del juego que guarda el host (larp_gpu::shadow) y los pipelines retenidos; probar LARP_KEEP_DRAWN_PIPELINES=0 para medir.".into(),
            });
        }
    }
    // Avisos que dicen algo de la build.
    for a in &s.avisos {
        let (titulo, idea) = if a.texto.contains("read a null slot") {
            (
                "El juego lee huecos vacíos de la tabla de vistas",
                "Posible causa de parpadeos o colores raros: larp_gpu::descriptor::host. Comparar con el original y mirar si el juego espera un tamaño de tabla mayor.",
            )
        } else if a.texto.contains("SDL3.dll") {
            (
                "Mandos de PlayStation sin soporte completo",
                "Falta SDL3.dll en bin: un DualSense/DualShock se ve como mando XInput. Solo importa si juegas con uno.",
            )
        } else if a.texto.contains("refused") && a.origen.contains("kernel") {
            (
                "El juego pidió una DLL de Windows no permitida",
                "Normalmente inofensivo; anotar si coincide con algún fallo.",
            )
        } else {
            continue;
        };
        out.push(Hallazgo {
            gravedad: 1,
            titulo: titulo.into(),
            detalle: cut(&a.texto, 220),
            idea: idea.into(),
        });
    }
    // Cómo terminó.
    if !s.cerrada && !s.final_.is_empty() {
        out.push(Hallazgo {
            gravedad: 2,
            titulo: "La partida no terminó cerrando la ventana".into(),
            detalle: s.final_.clone(),
            idea: "Mirar data\\...\\crashes.log y el final del log.".into(),
        });
    } else if s.final_.is_empty() {
        out.push(Hallazgo {
            gravedad: 2,
            titulo: "El log se corta sin cierre".into(),
            detalle:
                "No aparece el cierre normal del juego: puede ser un cierre forzado o un fallo."
                    .into(),
            idea: "Mirar data\\...\\crashes.log y las últimas líneas del log.".into(),
        });
    }
    out.sort_by(|a, b| b.gravedad.cmp(&a.gravedad));
    out
}

fn fmt_num(v: f64) -> String {
    if v >= 1e6 {
        format!("{:.1} millones", v / 1e6)
    } else if v >= 1e3 {
        format!("{:.0} mil", v / 1e3)
    } else {
        format!("{v:.0}")
    }
}

fn mmss(t: f64) -> String {
    let s = (t * 60.0).round() as i64;
    format!("{}:{:02}", s / 60, s % 60)
}

fn opt(v: Option<f64>, unit: &str) -> String {
    v.map_or("—".into(), |v| format!("{v:.0}{unit}"))
}

/// El informe en Markdown. `anterior` es la partida anterior, para comparar.
pub fn informe(s: &Session, version: Option<&str>, anterior: Option<&Session>) -> String {
    let mut o = String::new();
    let w = |o: &mut String, l: String| {
        o.push_str(&l);
        o.push('\n');
    };
    w(&mut o, format!("# Diagnóstico de partida · {}", s.fecha));
    w(&mut o, String::new());
    w(&mut o, format!("- Log: `{}`", s.file.display()));
    w(
        &mut o,
        format!(
            "- Versión: {} · commit `{}` · exe SHA-256 `{}`",
            version.unwrap_or("(no está en Versiones)"),
            s.commit,
            cut(&s.exe_sha, 16)
        ),
    );
    w(
        &mut o,
        format!(
            "- Duración: {:.0} min · {} muestras de 5 s ({} de pantalla de carga, con menos de 100 draws: no cuentan para los tirones)",
            s.minutos,
            s.muestras.len(),
            s.carga
        ),
    );
    w(&mut o, String::new());
    w(&mut o, "## Resumen".into());
    w(&mut o, String::new());
    w(&mut o, "| | Valor | Partida anterior |".into());
    w(&mut o, "|---|---|---|".into());
    let prev = |f: &dyn Fn(&Session) -> String| anterior.map_or("—".into(), f);
    w(
        &mut o,
        format!(
            "| FPS media (objetivo {}) | {:.1} | {} |",
            opt(s.fps_objetivo, ""),
            s.fps_media.unwrap_or(0.0),
            prev(&|p| format!("{:.1}", p.fps_media.unwrap_or(0.0)))
        ),
    );
    w(
        &mut o,
        format!(
            "| Peor tramo de 5 s | {} FPS | {} |",
            opt(s.fps_peor, ""),
            prev(&|p| opt(p.fps_peor, " FPS"))
        ),
    );
    w(
        &mut o,
        format!(
            "| Fotograma más lento | {} | {} |",
            opt(s.frame_peor_ms, " ms"),
            prev(&|p| opt(p.frame_peor_ms, " ms"))
        ),
    );
    w(
        &mut o,
        format!(
            "| Tramos con tirones (>100 ms) | {} ({:.1}/min) | {} |",
            s.tirones,
            s.tirones as f64 / s.minutos.max(1.0),
            prev(&|p| format!(
                "{} ({:.1}/min)",
                p.tirones,
                p.tirones as f64 / p.minutos.max(1.0)
            ))
        ),
    );
    w(
        &mut o,
        format!(
            "| Tarjeta ocupada (media) | {} | {} |",
            opt(s.gpu_media, " %"),
            prev(&|p| opt(p.gpu_media, " %"))
        ),
    );
    w(
        &mut o,
        format!(
            "| VRAM máx / presupuesto | {} / {} | {} |",
            opt(s.vram_max_mb, " MB"),
            opt(s.vram_presupuesto_mb, " MB"),
            prev(&|p| opt(p.vram_max_mb, " MB"))
        ),
    );
    w(
        &mut o,
        format!(
            "| RAM del emulador máx / media | {} / {} | {} |",
            opt(s.ram_max_mb, " MB"),
            opt(s.ram_media_mb, " MB"),
            prev(&|p| opt(p.ram_max_mb, " MB"))
        ),
    );
    w(
        &mut o,
        format!(
            "| Rechazos de streaming | {} (presupuesto {}) | {} |",
            fmt_num(s.rechazos_total),
            opt(s.stream_presupuesto, " MB"),
            prev(&|p| fmt_num(p.rechazos_total))
        ),
    );
    w(
        &mut o,
        format!(
            "| Final | {} | |",
            if s.cerrada {
                "normal (ventana cerrada)"
            } else if s.final_.is_empty() {
                "sin cierre en el log"
            } else {
                &s.final_
            }
        ),
    );
    w(&mut o, String::new());
    w(&mut o, "## Hallazgos".into());
    w(&mut o, String::new());
    for h in &s.hallazgos {
        let icon = ["✅", "⚠️", "❌"][h.gravedad.min(2) as usize];
        w(&mut o, format!("- {icon} **{}** — {}", h.titulo, h.detalle));
        if !h.idea.is_empty() {
            w(&mut o, format!("  - Idea: {}", h.idea));
        }
    }
    w(&mut o, String::new());
    w(&mut o, "## Sistema y arranque".into());
    w(&mut o, String::new());
    for (k, v) in &s.info {
        w(&mut o, format!("- **{k}**: {v}"));
    }
    w(&mut o, String::new());
    w(&mut o, "## Ajustes que más pesan".into());
    w(&mut o, String::new());
    w(
        &mut o,
        s.ajustes
            .iter()
            .map(|(k, v)| format!("`{k}={v}`"))
            .collect::<Vec<_>>()
            .join(" · "),
    );
    w(&mut o, String::new());
    if let Some(total) = s.tarjeta_total {
        w(&mut o, "## Tiempo de la tarjeta por shader".into());
        w(&mut o, String::new());
        w(
            &mut o,
            format!(
                "Medido con `LARP_CARD_TIMES` durante el juego (sin pantallas de carga): la cola de gráficos ocupa de media **{total:.1} ms** por fotograma. \
                 Lo más caro, en ms por fotograma de media y el peor informe; `draws:` son dibujos con sus shaders (vértices + píxeles), lo demás dispatches de cómputo."
            ),
        );
        w(&mut o, String::new());
        w(
            &mut o,
            "| # | Qué | ms/fotograma | % de la cola | Peor |".into(),
        );
        w(&mut o, "|---|---|---|---|---|".into());
        for (i, t) in s.tarjeta.iter().take(25).enumerate() {
            let pct = if total > 0.0 {
                t.ms / total * 100.0
            } else {
                0.0
            };
            w(
                &mut o,
                format!(
                    "| {} | `{}` | {:.2} | {:.1} % | {:.2} |",
                    i + 1,
                    t.nombre.replace('|', "/"),
                    t.ms,
                    pct,
                    t.ms_max
                ),
            );
        }
        w(&mut o, String::new());
    }
    w(&mut o, "## Peores tirones".into());
    w(&mut o, String::new());
    if s.peores.is_empty() {
        w(&mut o, "Ninguno.".into());
    } else {
        w(&mut o, "| Momento | Más lento | Mediana | FPS | Tarjeta | Draws | Preparar | Pipelines haciéndose / sin pipeline | VRAM | Streaming al límite |".into());
        w(&mut o, "|---|---|---|---|---|---|---|---|---|---|".into());
        for t in &s.peores {
            let m = &t.muestra;
            w(
                &mut o,
                format!(
                    "| {} | {:.0} ms | {:.1} ms | {:.1} | {} | {:.0} | {:.1} ms | {:.0} / {:.0} | {} | {} |",
                    mmss(m.t),
                    m.peor,
                    m.mediana,
                    m.fps,
                    opt(m.gpu_busy, " %"),
                    m.draws,
                    m.prep_ms,
                    m.haciendo,
                    m.sin_pipeline,
                    opt(m.vram, " MB"),
                    if t.streaming { "sí" } else { "no" }
                ),
            );
        }
        let con_cerca: Vec<&Tiron> = s.peores.iter().filter(|t| !t.cerca.is_empty()).collect();
        if !con_cerca.is_empty() {
            w(&mut o, String::new());
            w(&mut o, "Lo que pasó a menos de 6 s de cada uno:".into());
            for t in con_cerca {
                w(
                    &mut o,
                    format!("- {} ({:.0} ms):", mmss(t.muestra.t), t.muestra.peor),
                );
                for c in &t.cerca {
                    w(&mut o, format!("  - `{c}`"));
                }
            }
        }
    }
    w(&mut o, String::new());
    w(&mut o, "## Línea de tiempo por minuto".into());
    w(&mut o, String::new());
    w(&mut o, "| Min | FPS media | FPS peor | Más lento | p99 | Tarjeta | Draws | Preparar | VRAM | Compartida | RAM | Rechazos streaming |".into());
    w(
        &mut o,
        "|---|---|---|---|---|---|---|---|---|---|---|---|".into(),
    );
    let mins = s.minutos.ceil() as usize;
    for minute in 0..mins {
        let ms: Vec<&Sample> = s
            .muestras
            .iter()
            .filter(|m| m.t >= minute as f64 && m.t < minute as f64 + 1.0)
            .collect();
        if ms.is_empty() {
            continue;
        }
        let avg =
            |f: &dyn Fn(&Sample) -> f64| ms.iter().map(|m| f(m)).sum::<f64>() / ms.len() as f64;
        let max = |f: &dyn Fn(&Sample) -> f64| ms.iter().map(|m| f(m)).fold(0.0, f64::max);
        let ram = s
            .memoria
            .iter()
            .filter(|m| m.0 < minute as f64 + 1.0)
            .last()
            .map(|m| m.1);
        let rech: f64 = s
            .streaming
            .iter()
            .filter(|x| x.t >= minute as f64 && x.t < minute as f64 + 1.0)
            .map(|x| x.rechazos)
            .sum();
        w(
            &mut o,
            format!(
                "| {minute} | {:.1} | {:.1} | {:.0} ms | {:.0} ms | {:.0} % | {:.0} | {:.1} ms | {:.0} MB | {:.0} MB | {} | {} |",
                avg(&|m| m.fps),
                ms.iter().map(|m| m.fps).fold(f64::MAX, f64::min),
                max(&|m| m.peor),
                max(&|m| m.p99),
                avg(&|m| m.gpu_busy.unwrap_or(0.0)),
                avg(&|m| m.draws),
                avg(&|m| m.prep_ms),
                max(&|m| m.vram.unwrap_or(0.0)),
                max(&|m| m.compartida.unwrap_or(0.0)),
                opt(ram, " MB"),
                if rech > 0.0 {
                    fmt_num(rech)
                } else {
                    "0".into()
                }
            ),
        );
    }
    w(&mut o, String::new());
    if !s.streaming.is_empty() {
        w(
            &mut o,
            "## Streaming de texturas (cada línea del pager)".into(),
        );
        w(&mut o, String::new());
        w(
            &mut o,
            "| Momento | Tramo | Rechazos | MB pedidos y rechazados | En uso / presupuesto |"
                .into(),
        );
        w(&mut o, "|---|---|---|---|---|".into());
        for x in &s.streaming {
            w(
                &mut o,
                format!(
                    "| {} | {:.0} s | {} | {:.0} MB | {:.0} / {:.0} MB |",
                    mmss(x.t),
                    x.segundos,
                    fmt_num(x.rechazos),
                    x.mb,
                    x.en_uso,
                    x.presupuesto
                ),
            );
        }
        w(&mut o, String::new());
    }
    w(&mut o, "## Avisos (agrupados)".into());
    w(&mut o, String::new());
    if s.avisos.is_empty() {
        w(&mut o, "Ninguno.".into());
    }
    for a in &s.avisos {
        w(
            &mut o,
            format!(
                "- **{}** `{}` ×{} (primero en {}): {}",
                a.nivel,
                a.origen,
                a.veces,
                mmss(a.primera),
                a.texto
            ),
        );
    }
    w(&mut o, String::new());
    w(&mut o, "## Eventos (líneas no periódicas)".into());
    w(&mut o, String::new());
    for e in s.eventos.iter().take(120) {
        w(&mut o, format!("- {} `{}`", mmss(e.t), e.texto));
    }
    if s.eventos.len() > 120 {
        w(
            &mut o,
            format!("- … y {} más en el log", s.eventos.len() - 120),
        );
    }
    o
}

/// La partida con la que comparar la `i`: la siguiente más antigua en la que se jugó de verdad
/// (no la que se quedó casi toda en el menú o en una pantalla de carga, que sale perfecta).
pub fn anterior(sessions: &[Session], i: usize) -> Option<&Session> {
    sessions
        .iter()
        .skip(i + 1)
        .find(|s| s.carga * 2 < s.muestras.len())
}

/// Escribe el informe de cada partida en `logs\diagnostico\` y el de la última también como
/// `ULTIMO.md`. Devuelve la ruta de cada informe, en el orden de `sessions`.
pub fn write_reports(
    root: &Path,
    sessions: &[Session],
    version_of: &dyn Fn(&str) -> Option<String>,
) -> Vec<PathBuf> {
    let dir = root.join("logs").join("diagnostico");
    let _ = fs::create_dir_all(&dir);
    let mut out = Vec::new();
    for (i, s) in sessions.iter().enumerate() {
        let name = s
            .file
            .file_stem()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let stamp = s.fecha.replace(['/', ':', ' '], "-");
        let path = dir.join(format!("informe_{stamp}_{name}.md"));
        let text = informe(s, version_of(&s.exe_sha).as_deref(), anterior(sessions, i));
        let _ = fs::write(&path, &text);
        if i == 0 {
            let _ = fs::write(dir.join("ULTIMO.md"), &text);
        }
        out.push(path);
    }
    out
}

/// Las partidas con log, la más reciente primero (las de menos de un minuto no cuentan).
pub fn sessions(root: &Path) -> Vec<Session> {
    let logs = root.join("logs");
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = fs::read_dir(&logs)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            let ok = name == "play.log" || (name.starts_with("play-") && name.ends_with(".log"));
            let time = e.metadata().and_then(|m| m.modified()).ok()?;
            ok.then(|| (time, e.path()))
        })
        .collect();
    files.sort_by(|a, b| b.0.cmp(&a.0));
    let mut out = Vec::new();
    let mut seen_sizes = Vec::new();
    for (time, path) in files {
        let Ok(mut bytes) = fs::read(&path) else {
            continue;
        };
        // Una partida cortada deja lo del emulador en play.log.err, sin unir todavía a play.log.
        if path.file_name().is_some_and(|n| n == "play.log") {
            if let Ok(err) = fs::read(logs.join("play.log.err")) {
                bytes.extend_from_slice(&err);
            }
        }
        // play.log y su copia play-*.log son la misma partida: se cuenta una vez.
        if seen_sizes.contains(&bytes.len()) {
            continue;
        }
        seen_sizes.push(bytes.len());
        let mut s = parse(&String::from_utf8_lossy(&bytes));
        if s.minutos < 1.0 || s.fps_media.is_none() {
            continue;
        }
        s.fecha = chrono::DateTime::<chrono::Local>::from(time)
            .format("%d/%m %H:%M")
            .to_string();
        s.file = path;
        out.push(s);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: &str = "\
larp           build dev (a development build, not a release), commit ed812c80c43c-dirty
exe            larp.exe 18401792 bytes, SHA-256 37d4b70ef66a
memory         16305 MB of RAM; commit limit 34737 MB (RAM and page file)
settings       C:\\x\\settings.ini: 89 of 103 options set: language=es, frame_rate=60, upscaler=dlss, upscaler_mode=ultra quality, texture_detail=1 level down; fixed by the environment: frame_rate=30 (LARP_FRAME_RATE)
2026-12-10T12:00:00.0Z  INFO larp_gpu::frame: frame interval: asked by the title interval=33.333ms
2026-12-10T12:00:00.0Z  INFO larp_gpu::pager: streamed memory: the title's pool budget lowered from 3977 MB to 3000 MB (--stream-budget), its category
2026-12-10T12:00:05.0Z  INFO larp_gpu::host: times between presents over 302 frames: shortest 15.0 ms, median 16.7, 95th percentile 17.5, 99th 17.9, longest 180.7; change from one to the next: median 1.6 ms, 95th percentile 7.2, largest 39.1
2026-12-10T12:00:05.1Z  INFO larp_gpu::host: 30.0 fps, 33.3 ms/frame (0.6 ms preparing: copies 0.1 ms 0.3 MB; 0.2 ms on the GPU; 0.0 ms copying back 0.0 MB), 3067 draws/frame; dropped per frame: 0 without a host pipeline (2 being made), 0 indirect executions; the card about 99% busy
2026-12-10T12:00:05.2Z  INFO larp_gpu::host:   card memory, the system's count: the card's own in use 6575 MB of a budget of 7085 MB, the PC's shared with the card in use 996 MB of 7489 MB
2026-12-10T12:00:06.0Z  WARN larp_gpu::descriptor::host: host view heap: title slots past 606782 read a null slot count=1245184 end=606782
2026-12-10T12:01:00.0Z  INFO larp_gpu::shadow: memory: process 5093 MB private and resident; host copies
2026-12-10T12:01:30.0Z  INFO larp_gpu::pager: streamed memory: 6000 refusals of 756.5 MB in all for the title's budget and 0 of 0.0 MB for room in the arena in the last 60 s (in use 2958.0 MB of a 3000.0 MB budget, asked for at launch); while
2026-12-10T12:02:00.0Z  INFO larp_gpu::host: times between presents over 302 frames: shortest 15.0 ms, median 16.7, 95th percentile 17.5, 99th 17.9, longest 40.0; change
2026-12-10T12:02:00.1Z  \u{1b}[32mINFO\u{1b}[0m larp_gpu::host: 20.0 fps, 50.0 ms/frame (0.6 ms preparing), 3000 draws/frame; the card about 50% busy
2026-12-10T12:02:00.2Z  INFO larp_gpu::host:   card memory, the system's count: the card's own in use 6000 MB of a budget of 7085 MB, the PC's
2026-12-10T12:03:00.0Z  INFO larp_gpu::shadow: memory: process 9084 MB private and resident; host copies
2026-12-10T12:03:00.5Z  INFO larp_hle::modules::lifecycle: title: ending (suspended)
";

    #[test]
    fn a_log_gives_its_figures() {
        let s = parse(LOG);
        assert_eq!(s.fps_media, Some(25.0));
        assert_eq!(s.fps_peor, Some(20.0));
        assert_eq!(s.frame_peor_ms, Some(180.7));
        assert_eq!(s.tirones, 1);
        assert_eq!(s.ram_max_mb, Some(9084.0));
        assert_eq!(s.vram_max_mb, Some(6575.0));
        assert_eq!(s.vram_presupuesto_mb, Some(7085.0));
        assert_eq!(s.commit, "ed812c80c43c");
        assert_eq!(s.exe_sha, "37D4B70EF66A");
        assert!((s.minutos - 3.0).abs() < 0.02);
        assert_eq!(s.fps_objetivo, Some(30.0));
        assert_eq!(s.stream_presupuesto, Some(3000.0));
        assert_eq!(s.rechazos_total, 6000.0);
        let m = &s.muestras[0];
        assert_eq!(
            (m.draws, m.haciendo, m.gpu_busy, m.ritmo95),
            (3067.0, 2.0, Some(99.0), 7.2)
        );
        assert_eq!(s.muestras[1].gpu_busy, Some(50.0));
        assert!(
            s.ajustes
                .contains(&("frame_rate".into(), "30 (por el lanzador)".into()))
        );
        assert!(
            s.ajustes
                .contains(&("upscaler_mode".into(), "ultra quality".into()))
        );
        assert_eq!(s.avisos.len(), 1);
        assert_eq!(s.final_, "title: ending (suspended)");
        assert!(!s.cerrada);
        let closed = parse(&LOG.replace("12:03:00.5Z  INFO larp_hle::modules::lifecycle: title: ending", "12:03:00.4Z  INFO larp_hle::modules::lifecycle: title: constraining then suspending (window closed)\n2026-12-10T12:03:00.5Z  INFO larp_hle::modules::lifecycle: title: ending"));
        assert!(closed.cerrada);
        assert!(
            !closed
                .hallazgos
                .iter()
                .any(|h| h.titulo.contains("no terminó"))
        );
    }

    #[test]
    fn findings_and_report_name_the_problems() {
        let s = parse(LOG);
        let titles: Vec<&str> = s.hallazgos.iter().map(|h| h.titulo.as_str()).collect();
        assert!(titles.iter().any(|t| t.contains("tirones")), "{titles:?}");
        assert!(titles.iter().any(|t| t.contains("Streaming")), "{titles:?}");
        assert!(
            titles.iter().any(|t| t.contains("huecos vacíos")),
            "{titles:?}"
        );
        assert!(
            titles.iter().any(|t| t.contains("no terminó")),
            "{titles:?}"
        );
        let md = informe(&s, Some("prueba"), None);
        for part in [
            "## Hallazgos",
            "## Peores tirones",
            "## Línea de tiempo por minuto",
            "## Avisos",
            "| 0 |",
            "read a null slot",
        ] {
            assert!(md.contains(part), "falta {part}");
        }
    }

    #[test]
    fn the_previous_run_skips_one_spent_in_the_menu() {
        let jugada = parse(LOG);
        assert!(jugada.carga * 2 < jugada.muestras.len());
        let mut menu = parse(LOG);
        menu.carga = menu.muestras.len();
        menu.commit = "menu".into();
        let mut vieja = parse(LOG);
        vieja.commit = "vieja".into();
        let list = vec![jugada, menu, vieja];
        assert_eq!(anterior(&list, 0).map(|s| s.commit.as_str()), Some("vieja"));
        assert!(anterior(&list, 2).is_none());
    }

    #[test]
    fn card_times_give_the_heaviest_shaders() {
        let fps = "2026-12-10T12:00:05.1Z  INFO larp_gpu::host: 20.0 fps, 50.0 ms/frame (0.6 ms preparing), 3000 draws/frame; the card about 98% busy\n";
        let times = |a: f64, b: f64| {
            format!(
                "2026-12-10T12:00:05.2Z  INFO larp_gpu::cardzones: the card's time by what ran (LARP_CARD_TIMES), per frame over 100 frames: graphics queue 48.00 ms in 300 kinds, compute queue 0.00 ms in 0 kinds, 0.0 marks not taken (list full); the heaviest as ms a frame (stretches a frame, the longest stretch in ms): compute 191ecaed66eea3b1 {a:.3} (3.0, 4.100); between lists 5.000 (40.0, 1.000); draws: vertex aa + pixel bb {b:.3} (12.0, 0.900); the draws of all pipelines by their last stage's program (the pixel program where there is one), the heaviest thirty of 2 as ms a frame: pixel bb 3.000\n"
            )
        };
        let log = format!("{LOG}{fps}{}{fps}{}", times(10.0, 3.0), times(6.0, 5.0));
        let s = parse(&log);
        assert_eq!(s.tarjeta_total, Some(48.0));
        let names: Vec<&str> = s.tarjeta.iter().map(|t| t.nombre.as_str()).collect();
        assert_eq!(
            names,
            ["compute 191ecaed66eea3b1", "draws: vertex aa + pixel bb"]
        );
        assert!((s.tarjeta[0].ms - 8.0).abs() < 1e-9 && s.tarjeta[0].ms_max == 10.0);
        assert!((s.tarjeta[1].ms - 4.0).abs() < 1e-9);
        let texto = informe(&s, None, None);
        assert!(
            texto.contains("## Tiempo de la tarjeta por shader")
                && texto.contains("`compute 191ecaed66eea3b1` | 8.00 | 16.7 %")
        );
    }
}
