//! Ajustes del juego: `options.ini` (los que lee el lanzador) y `data\<título>\settings.ini` (los
//! del menú F10). Se editan solo las líneas `clave = valor` que el launcher conoce; comentarios y
//! demás líneas quedan como estaban.

use std::fs;
use std::path::{Path, PathBuf};

/// Un archivo `clave = valor` cargado con todas sus líneas.
pub struct Ini {
    pub path: PathBuf,
    lines: Vec<String>,
}

impl Ini {
    pub fn load(path: PathBuf) -> Result<Ini, String> {
        let text = fs::read_to_string(&path).map_err(|e| format!("no pude leer {}: {e}", path.display()))?;
        Ok(Ini { path, lines: text.lines().map(String::from).collect() })
    }

    fn find(&self, key: &str) -> Option<usize> {
        self.lines.iter().position(|l| {
            let t = l.trim_start();
            !t.starts_with(';') && !t.starts_with('#') && t.split('=').next().map(str::trim) == Some(key)
        })
    }

    pub fn get(&self, key: &str) -> Option<String> {
        let line = &self.lines[self.find(key)?];
        let value = line.split_once('=')?.1;
        let value = value.split([';', '#']).next().unwrap_or("").trim();
        Some(value.to_string())
    }

    pub fn set(&mut self, key: &str, value: &str) {
        let line = format!("{key} = {value}");
        match self.find(key) {
            Some(i) => self.lines[i] = line,
            None => self.lines.push(line),
        }
    }

    pub fn save(&self) -> Result<(), String> {
        let mut text = self.lines.join("\r\n");
        text.push_str("\r\n");
        fs::write(&self.path, text).map_err(|e| format!("no pude guardar {}: {e}", self.path.display()))
    }
}

/// Un ajuste con sus valores posibles: (valor en el archivo, texto en pantalla).
pub struct Choice {
    pub key: &'static str,
    pub label: &'static str,
    pub help: &'static str,
    pub options: &'static [(&'static str, &'static str)],
    /// En options.ini (true) o en settings.ini (false).
    pub in_options: bool,
}

pub const CHOICES: &[Choice] = &[
    Choice {
        key: "frame_rate",
        label: "Límite de FPS",
        help: "30 es lo del juego en consola: con una tarjeta que no llega a 60, va más constante.",
        options: &[("30", "30 FPS"), ("40", "40 FPS"), ("60", "60 FPS")],
        in_options: true,
    },
    Choice {
        key: "upscaler",
        label: "Escalado",
        help: "Dibuja el juego a menos resolución y lo agranda. DLSS es lo mejor en NVIDIA.",
        options: &[("default", "Por defecto"), ("off", "Ninguno"), ("dlss", "NVIDIA DLSS"), ("fsr", "AMD FSR")],
        in_options: false,
    },
    Choice {
        key: "upscaler_mode",
        label: "Calidad del escalado",
        help: "Más calidad = más carga para la tarjeta. «Rendimiento» da más FPS con algo menos de nitidez.",
        options: &[
            ("default", "Por defecto"),
            ("native", "Nativa (sin bajar resolución)"),
            ("ultra quality", "Ultra calidad"),
            ("quality", "Calidad"),
            ("balanced", "Equilibrado"),
            ("performance", "Rendimiento"),
            ("ultra performance", "Ultra rendimiento"),
        ],
        in_options: false,
    },
    Choice {
        key: "frame_generation",
        label: "Generación de fotogramas",
        help: "Inventa fotogramas entre los reales: más FPS en pantalla, pero algo de estela y retraso.",
        options: &[("default", "Por defecto"), ("off", "Apagada"), ("2x", "2x"), ("3x", "3x"), ("4x", "4x")],
        in_options: false,
    },
    Choice {
        key: "frame_generator",
        label: "Generador de fotogramas",
        help: "Quién inventa esos fotogramas, si la generación está activa.",
        options: &[("default", "Por defecto"), ("dlss", "NVIDIA DLSS"), ("fsr", "AMD FSR"), ("mvfg", "MVFG")],
        in_options: false,
    },
    Choice {
        key: "texture_detail",
        label: "Detalle de texturas",
        help: "Con 8 GB de VRAM, «1 nivel menos» evita tirones y texturas que aparecen tarde.",
        options: &[("default", "Por defecto"), ("full", "Completo"), ("1 level down", "1 nivel menos"), ("2 levels down", "2 niveles menos")],
        in_options: false,
    },
    Choice {
        key: "reflex",
        label: "NVIDIA Reflex",
        help: "Menos retraso entre el mando y la pantalla. «Boost» mantiene la tarjeta a tope.",
        options: &[("default", "Por defecto"), ("off", "Apagado"), ("on", "Encendido"), ("boost", "Boost")],
        in_options: false,
    },
];

/// Perfiles rápidos: nombre, descripción y los valores que pone.
pub const PRESETS: &[(&str, &str, &[(&str, &str)])] = &[
    (
        "Rendimiento",
        "Lo más fluido en una tarjeta de 8 GB.",
        &[
            ("frame_rate", "30"),
            ("upscaler", "dlss"),
            ("upscaler_mode", "performance"),
            ("frame_generation", "off"),
            ("texture_detail", "1 level down"),
            ("reflex", "on"),
        ],
    ),
    (
        "Equilibrado",
        "Buena imagen sin pasarse de la tarjeta.",
        &[
            ("frame_rate", "30"),
            ("upscaler", "dlss"),
            ("upscaler_mode", "balanced"),
            ("frame_generation", "off"),
            ("texture_detail", "1 level down"),
            ("reflex", "on"),
        ],
    ),
    (
        "Fluidez visual",
        "60 en pantalla con generación de fotogramas (base 30).",
        &[
            ("frame_rate", "60"),
            ("upscaler", "dlss"),
            ("upscaler_mode", "balanced"),
            ("frame_generation", "2x"),
            ("frame_generator", "dlss"),
            ("texture_detail", "1 level down"),
            ("reflex", "on"),
        ],
    ),
    (
        "Calidad",
        "La mejor imagen; menos FPS y más VRAM.",
        &[
            ("frame_rate", "30"),
            ("upscaler", "dlss"),
            ("upscaler_mode", "quality"),
            ("frame_generation", "off"),
            ("texture_detail", "full"),
            ("reflex", "on"),
        ],
    ),
];

/// El `settings.ini` del juego: el primero que haya en `data\*\`.
pub fn game_settings_path(root: &Path) -> Option<PathBuf> {
    let mut found: Vec<PathBuf> = fs::read_dir(root.join("data"))
        .ok()?
        .flatten()
        .map(|e| e.path().join("settings.ini"))
        .filter(|p| p.is_file())
        .collect();
    found.sort();
    found.into_iter().next()
}

/// Los dos archivos cargados, y los valores elegidos en pantalla (por clave).
pub struct GameSettings {
    pub options: Ini,
    pub game: Option<Ini>,
    pub values: Vec<String>,
}

impl GameSettings {
    pub fn load(root: &Path) -> Result<GameSettings, String> {
        let options = Ini::load(root.join("options.ini"))?;
        let game = game_settings_path(root).map(Ini::load).transpose()?;
        let mut s = GameSettings { options, game, values: Vec::new() };
        s.values = CHOICES.iter().map(|c| s.file(c).and_then(|f| f.get(c.key)).unwrap_or_else(|| "default".into())).collect();
        Ok(s)
    }

    fn file(&self, c: &Choice) -> Option<&Ini> {
        if c.in_options { Some(&self.options) } else { self.game.as_ref() }
    }

    pub fn apply_preset(&mut self, values: &[(&str, &str)]) {
        for (key, value) in values {
            if let Some(i) = CHOICES.iter().position(|c| c.key == *key) {
                self.values[i] = value.to_string();
            }
        }
    }

    /// Si lo que hay en pantalla es distinto de lo guardado.
    pub fn dirty(&self) -> bool {
        CHOICES.iter().zip(&self.values).any(|(c, v)| self.file(c).and_then(|f| f.get(c.key)).as_deref() != Some(v.as_str()))
    }

    pub fn save(&mut self) -> Result<(), String> {
        for (c, v) in CHOICES.iter().zip(self.values.clone()) {
            if c.in_options {
                self.options.set(c.key, &v);
            } else if let Some(g) = &mut self.game {
                g.set(c.key, &v);
            }
        }
        self.options.save()?;
        if let Some(g) = &self.game {
            g.save()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_keeps_comments_and_other_lines() {
        let dir = std::env::temp_dir().join(format!("larp-launcher-ini-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("options.ini");
        fs::write(&path, "; comentario\r\nframe_rate = 60 ; el de antes\r\n; frame_rate = 40\r\nstream_budget = default\r\n").unwrap();
        let mut ini = Ini::load(path.clone()).unwrap();
        assert_eq!(ini.get("frame_rate").as_deref(), Some("60"));
        ini.set("frame_rate", "30");
        ini.save().unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("; comentario"));
        assert!(text.contains("; frame_rate = 40"));
        assert!(text.contains("frame_rate = 30"));
        assert!(text.contains("stream_budget = default"));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn presets_only_name_known_keys_and_values() {
        for (name, _, values) in PRESETS {
            for (key, value) in *values {
                let c = CHOICES.iter().find(|c| c.key == *key).unwrap_or_else(|| panic!("{name}: {key}"));
                assert!(c.options.iter().any(|(v, _)| v == value), "{name}: {key} = {value}");
            }
        }
    }
}
