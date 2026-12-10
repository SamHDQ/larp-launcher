//! Resumen de cada partida a partir de su log (`logs\play.log` y las copias `play-*.log`):
//! FPS, el fotograma más lento, RAM del emulador, VRAM y la versión que se usó.

use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default)]
pub struct Session {
    pub file: PathBuf,
    pub fecha: String,
    pub commit: String,
    pub minutos: f64,
    pub fps_media: Option<f64>,
    /// La peor media de 5 s (el log da una cada 5 s).
    pub fps_peor: Option<f64>,
    /// El fotograma más lento de la partida, en ms.
    pub frame_peor_ms: Option<f64>,
    /// Cuántos fotogramas pasaron de 100 ms (tirones fuertes), según los tramos del log.
    pub tirones: usize,
    pub ram_max_mb: Option<f64>,
    pub ram_media_mb: Option<f64>,
    pub vram_max_mb: Option<f64>,
    pub vram_presupuesto_mb: Option<f64>,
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
    let end = rest.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(rest.len());
    rest[..end].parse().ok()
}

/// El número justo antes de `marker` (como en «60.6 fps,»).
fn num_before(line: &str, marker: &str) -> Option<f64> {
    let head = &line[..line.find(marker)?];
    let start = head.rfind(|c: char| !(c.is_ascii_digit() || c == '.')).map_or(0, |i| i + 1);
    head[start..].parse().ok()
}

/// Segundos desde medianoche de una marca `2026-12-10T12:35:33.22Z` al principio de la línea.
fn seconds(line: &str) -> Option<f64> {
    let t = line.get(11..19)?;
    let mut parts = t.split(':').map(|p| p.parse::<f64>().ok());
    Some(parts.next()?? * 3600.0 + parts.next()?? * 60.0 + parts.next()??)
}

pub fn parse(text: &str) -> Session {
    let mut s = Session::default();
    let (mut fps, mut ram) = (Vec::new(), Vec::new());
    let (mut first, mut last) = (None, None);
    for raw in text.lines() {
        let line = strip_ansi(raw);
        if let Some(t) = seconds(&line) {
            first.get_or_insert(t);
            last = Some(t);
        }
        if line.contains(" fps, ") && line.contains("ms/frame") {
            if let Some(v) = num_before(&line, " fps,") {
                fps.push(v);
            }
        } else if line.contains("times between presents") {
            if let Some(v) = num_after(&line, "longest ") {
                if v > 100.0 {
                    s.tirones += 1;
                }
                s.frame_peor_ms = Some(s.frame_peor_ms.map_or(v, |p: f64| p.max(v)));
            }
        } else if line.contains("MB private and resident") {
            if let Some(v) = num_after(&line, "process ") {
                ram.push(v);
            }
        } else if line.contains("the card's own in use") {
            if let Some(v) = num_after(&line, "the card's own in use ") {
                s.vram_max_mb = Some(s.vram_max_mb.map_or(v, |p: f64| p.max(v)));
            }
            s.vram_presupuesto_mb = num_after(&line, "of a budget of ").or(s.vram_presupuesto_mb);
        } else if s.commit.is_empty() && line.contains(", commit ") {
            if let Some(i) = line.find(", commit ") {
                s.commit = line[i + 9..].split_whitespace().next().unwrap_or("").chars().take(12).collect();
            }
        }
    }
    if !fps.is_empty() {
        s.fps_media = Some(fps.iter().sum::<f64>() / fps.len() as f64);
        s.fps_peor = fps.iter().copied().reduce(f64::min);
    }
    if !ram.is_empty() {
        s.ram_media_mb = Some(ram.iter().sum::<f64>() / ram.len() as f64);
        s.ram_max_mb = ram.iter().copied().reduce(f64::max);
    }
    if let (Some(a), Some(b)) = (first, last) {
        let d = if b >= a { b - a } else { b + 86400.0 - a };
        s.minutos = d / 60.0;
    }
    s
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
        let Ok(text) = fs::read_to_string(&path) else { continue };
        // play.log y su copia play-*.log son la misma partida: se cuenta una vez.
        if seen_sizes.contains(&text.len()) {
            continue;
        }
        seen_sizes.push(text.len());
        let mut s = parse(&text);
        if s.minutos < 1.0 || s.fps_media.is_none() {
            continue;
        }
        s.fecha = chrono::DateTime::<chrono::Local>::from(time).format("%d/%m %H:%M").to_string();
        s.file = path;
        out.push(s);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: &str = "\
build          dev, commit ed812c80c43c-dirty
2026-12-10T12:00:00.0Z  INFO larp_gpu::host: times between presents over 302 frames: shortest 15.0 ms, median 16.7, 95th percentile 17.5, 99th 17.9, longest 180.7; change
2026-12-10T12:00:00.1Z  INFO larp_gpu::host: 30.0 fps, 33.3 ms/frame (0.6 ms preparing)
2026-12-10T12:00:00.2Z  INFO larp_gpu::host:   card memory, the system's count: the card's own in use 6575 MB of a budget of 7085 MB, the PC's
2026-12-10T12:01:00.0Z  INFO larp_gpu::shadow: memory: process 5093 MB private and resident; host copies
2026-12-10T12:02:00.0Z  \u{1b}[32mINFO\u{1b}[0m larp_gpu::host: 20.0 fps, 50.0 ms/frame
2026-12-10T12:03:00.0Z  INFO larp_gpu::shadow: memory: process 9084 MB private and resident; host copies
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
        assert!((s.minutos - 3.0).abs() < 0.01);
    }
}
