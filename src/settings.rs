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
        let text = fs::read_to_string(&path)
            .map_err(|e| format!("no pude leer {}: {e}", path.display()))?;
        Ok(Ini {
            path,
            lines: text.lines().map(String::from).collect(),
        })
    }

    fn find(&self, key: &str) -> Option<usize> {
        self.lines.iter().position(|l| {
            let t = l.trim_start();
            !t.starts_with(';')
                && !t.starts_with('#')
                && t.split('=').next().map(str::trim) == Some(key)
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
        fs::write(&self.path, text)
            .map_err(|e| format!("no pude guardar {}: {e}", self.path.display()))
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
        options: &[
            ("default", "Por defecto"),
            ("off", "Ninguno"),
            ("dlss", "NVIDIA DLSS"),
            ("fsr", "AMD FSR"),
        ],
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
        options: &[
            ("default", "Por defecto"),
            ("off", "Apagada"),
            ("2x", "2x"),
            ("3x", "3x"),
            ("4x", "4x"),
        ],
        in_options: false,
    },
    Choice {
        key: "frame_generator",
        label: "Generador de fotogramas",
        help: "Quién inventa esos fotogramas, si la generación está activa.",
        options: &[
            ("default", "Por defecto"),
            ("dlss", "NVIDIA DLSS"),
            ("fsr", "AMD FSR"),
            ("mvfg", "MVFG"),
        ],
        in_options: false,
    },
    Choice {
        key: "texture_detail",
        label: "Detalle de texturas",
        help: "Con 8 GB de VRAM, «1 nivel menos» evita tirones y texturas que aparecen tarde.",
        options: &[
            ("default", "Por defecto"),
            ("full", "Completo"),
            ("1 level down", "1 nivel menos"),
            ("2 levels down", "2 niveles menos"),
        ],
        in_options: false,
    },
    Choice {
        key: "reflex",
        label: "NVIDIA Reflex",
        help: "Menos retraso entre el mando y la pantalla. «Boost» mantiene la tarjeta a tope.",
        options: &[
            ("default", "Por defecto"),
            ("off", "Apagado"),
            ("on", "Encendido"),
            ("boost", "Boost"),
        ],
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

/// Una opción del menú F10 tal como la describe el propio `settings.ini`: el bloque de comentarios
/// encima de cada `clave = valor` trae su nombre, qué hace, sus valores y cuándo se aplica.
#[derive(Clone, Debug, PartialEq)]
pub struct Opcion {
    /// `picture` (comprobadas) o `untested` (del juego, sin comprobar).
    pub seccion: String,
    pub key: String,
    /// Nombre y descripción en inglés, como en el archivo.
    pub nombre_en: String,
    pub desc_en: String,
    pub valores: Vec<String>,
    /// Se aplica al reiniciar el juego, no al momento.
    pub al_reiniciar: bool,
}

/// Las opciones de un `settings.ini`, en su orden.
pub fn opciones(texto: &str) -> Vec<Opcion> {
    let mut out = Vec::new();
    let mut seccion = String::new();
    let mut bloque: Vec<String> = Vec::new();
    for line in texto.lines() {
        let t = line.trim();
        if t.is_empty() {
            bloque.clear();
        } else if let Some(c) = t.strip_prefix(';') {
            bloque.push(c.trim().to_string());
        } else if t.starts_with('[') && t.ends_with(']') {
            seccion = t[1..t.len() - 1].trim().to_string();
            bloque.clear();
        } else if let Some((k, _)) = t.split_once('=') {
            let key = k.trim().to_string();
            let Some(vi) = bloque.iter().position(|l| l.starts_with("Values:")) else {
                bloque.clear();
                continue;
            };
            let cabeza = bloque[..vi].join(" ");
            let (nombre_en, desc_en) = match cabeza.split_once(". ") {
                Some((n, d)) => (n.trim().to_string(), d.trim().to_string()),
                None => (cabeza.trim_end_matches('.').to_string(), String::new()),
            };
            let resto = bloque[vi..].join(" ");
            let resto = resto.trim_start_matches("Values:").trim();
            let (lista, efecto) = match resto.split_once(". Takes effect") {
                Some((l, e)) => (l, e),
                None => (resto.trim_end_matches('.'), ""),
            };
            let mut valores = Vec::new();
            for v in lista.split(", ") {
                let v = v.trim();
                // «0 to 30»: todos los enteros del tramo.
                if let Some((a, b)) = v.split_once(" to ")
                    && let (Ok(a), Ok(b)) = (a.trim().parse::<i32>(), b.trim().parse::<i32>())
                {
                    valores.extend((a..=b).map(|n| n.to_string()));
                } else if !v.is_empty() {
                    valores.push(v.to_string());
                }
            }
            out.push(Opcion {
                seccion: seccion.clone(),
                key,
                nombre_en,
                desc_en,
                valores,
                al_reiniciar: efecto.contains("next start"),
            });
            bloque.clear();
        }
    }
    out
}

/// Nombre y ayuda en español de las opciones conocidas; las demás salen con su nombre en inglés.
pub fn en_espanol(key: &str) -> Option<(&'static str, &'static str)> {
    Some(match key {
        "language" => (
            "Idioma",
            "Idioma del menú F10, del panel de rendimiento y de los avisos.",
        ),
        "resolution" => (
            "Resolución",
            "Tamaño de la imagen del juego: su ventana y lo que dibuja.",
        ),
        "frame_rate" => (
            "Límite de FPS (menú F10)",
            "El de options.ini manda sobre este.",
        ),
        "upscaler" => ("Escalado", "Qué agranda la imagen."),
        "upscaler_mode" => ("Calidad del escalado", "Resolución interna al escalar."),
        "upscaler_sharpening" => (
            "Nitidez del escalado",
            "Enfoque de la imagen escalada: el de FSR con FSR, el de NVIDIA con DLSS.",
        ),
        "hud_placement" => (
            "Posición del HUD",
            "Experimental: dónde va el radar en pantallas ultrapanorámicas.",
        ),
        "hud_scale" => (
            "Tamaño del HUD",
            "Experimental: tamaño del radar, anclado abajo a la izquierda.",
        ),
        "exposure" => (
            "Exposición (EV)",
            "Brillo de la imagen final, de -2 a +2. Se nota al momento.",
        ),
        "frame_generation" => (
            "Generación de fotogramas",
            "Fotogramas inventados entre los reales. Necesita DLSS, FSR o DittoSR.",
        ),
        "frame_generator" => ("Generador de fotogramas", "Quién inventa esos fotogramas."),
        "reflex" => (
            "NVIDIA Reflex",
            "Menos retraso del mando. «Boost» mantiene la tarjeta a tope.",
        ),
        "texture_detail" => (
            "Detalle de texturas",
            "Texturas 1 o 2 niveles más bajas: cada nivel ahorra unas tres cuartas partes de su VRAM.",
        ),
        "nvapi_cvv" => (
            "VRAM visible por la CPU (NVAPI)",
            "Para tarjetas NVIDIA con Resizable BAR. Se aplica al reiniciar.",
        ),
        "first_person" => (
            "Primera persona",
            "Vista desde los ojos del personaje, a pie y conduciendo. También con F7.",
        ),
        "scaling_mode" => (
            "Escala de render del juego",
            "Resolución propia del juego; con DLSS o FSR se usa la de ellos.",
        ),
        "taa" => (
            "Antialiasing temporal (TAA)",
            "El TAA del juego: 0 lo apaga, 1 es el del juego.",
        ),
        "motion_blur" => (
            "Desenfoque de movimiento",
            "El desenfoque de movimiento del juego.",
        ),
        "motion_blur_limit" => (
            "Límite del desenfoque",
            "Largo máximo de la estela (el del juego es 16).",
        ),
        "motion_blur_scale" => (
            "Fuerza del desenfoque",
            "Multiplica el largo de la estela (el del juego es 1).",
        ),
        "gamma" => ("Gamma", "La gamma de la imagen; el juego usa 15."),
        "sync_interval" => (
            "Intervalo de sincronía",
            "Refrescos de pantalla por fotograma; solo cuenta con el límite de FPS a 0.",
        ),
        "desired_fps" => (
            "FPS deseados",
            "Un valor que el juego guarda junto al límite; no se le conoce efecto.",
        ),
        "directional_shadow_quality" => ("Sombras del sol", "Calidad de las sombras del sol."),
        "global_illumination_quality" => ("Iluminación global", "Calidad de la luz rebotada."),
        "graphics_quality_preset" => (
            "Preset gráfico del juego",
            "Número de preset del juego; no se le conoce efecto.",
        ),
        "lighting_quality" => ("Iluminación", "Calidad de la iluminación."),
        "local_shadow_quality" => (
            "Sombras de luces cercanas",
            "Calidad de las sombras de farolas, faros y demás luces.",
        ),
        "mirror_quality" => ("Espejos", "Calidad de los reflejos en espejos."),
        "particle_quality" => ("Partículas", "Calidad de humo, chispas, polvo…"),
        "reflection_quality" => ("Reflejos", "Calidad de los reflejos."),
        "subsurface_scatter_quality" => (
            "Piel (luz bajo la superficie)",
            "Calidad de la luz que atraviesa la piel.",
        ),
        "tessellation" => ("Teselado", "Detalle geométrico añadido a superficies."),
        "texture_quality" => ("Calidad de texturas", "Calidad de las texturas del juego."),
        "volumetrics_quality" => ("Volumétricos", "Calidad de niebla y nubes volumétricas."),
        "water_quality" => ("Agua", "Calidad del agua."),
        "async_compute_enabled" => (
            "Cómputo asíncrono",
            "Deja al juego usar la cola de cómputo asíncrona.",
        ),
        "alpha_transmission" => (
            "Luz a través de hojas y tela",
            "Calidad de la luz que atraviesa superficies finas.",
        ),
        "bvh_quality" => (
            "Estructuras de trazado de rayos",
            "Calidad de las estructuras del trazado de rayos.",
        ),
        "damage_models_enabled" => ("Modelos de daños", "Daños de vehículos y objetos."),
        "decal_quality" => (
            "Calcomanías",
            "Calidad de manchas, marcas y carteles pegados.",
        ),
        "decoration_texture_shift" => (
            "Reducción de texturas decorativas",
            "Cada paso divide su resolución entre 2.",
        ),
        "deepsurface_quality" => (
            "Superficies que se hunden",
            "Nieve, barro y arena que se deforman.",
        ),
        "directional_screen_space_shadow_quality" => (
            "Sombras del sol en pantalla",
            "Sombras finas del sol calculadas en pantalla.",
        ),
        "fur_display_quality" => ("Pelaje", "Calidad del pelaje."),
        "grass_lod" => (
            "Distancia de la hierba",
            "Hasta dónde se ve la hierba con detalle.",
        ),
        "hair_gpu_memory_budget" => ("Memoria para el pelo", "VRAM reservada para el pelo."),
        "hair_simulation_quality" => ("Simulación del pelo", "Calidad del movimiento del pelo."),
        "object_detail_distance" => (
            "Distancia de detalle de objetos",
            "Hasta dónde se ven los objetos con detalle.",
        ),
        "texture_distance_all" => (
            "Distancia de texturas: todas",
            "Escala de distancia de todas las texturas.",
        ),
        "texture_distance_high_mat" => ("Distancia de texturas: materiales altos", ""),
        "texture_distance_medium_mat" => ("Distancia de texturas: materiales medios", ""),
        "texture_distance_low_mat" => ("Distancia de texturas: materiales bajos", ""),
        "texture_distance_buildings" => ("Distancia de texturas: edificios", ""),
        "texture_distance_objects" => ("Distancia de texturas: objetos", ""),
        "texture_distance_hd_models" => ("Distancia de texturas: modelos HD", ""),
        "texture_distance_lone_hd" => ("Distancia de texturas: HD sueltos", ""),
        "texture_distance_distant" => ("Distancia de texturas: lejanas", ""),
        "texture_distance_far_1" => ("Distancia de texturas: lejos 1", ""),
        "texture_distance_far_2" => ("Distancia de texturas: lejos 2", ""),
        "texture_distance_far_3" => ("Distancia de texturas: lejos 3", ""),
        "texture_distance_far_4" => ("Distancia de texturas: lejos 4", ""),
        "small_cull_threshold" => (
            "Ocultar objetos pequeños",
            "Tamaño bajo el que los objetos pequeños dejan de dibujarse.",
        ),
        "texture_upgrades_a_frame" => (
            "Mejoras de textura por fotograma",
            "Cuántas texturas sube de calidad en cada fotograma.",
        ),
        "texture_streaming_quality" => ("Carga de texturas", "Calidad del streaming de texturas."),
        "lens_flares_screen_res_div_exponent" => (
            "Resolución de destellos de lente",
            "Cada paso divide su resolución entre 2.",
        ),
        "people_texture_limit" => (
            "Texturas de personas",
            "Límite de calidad de las texturas de personas.",
        ),
        "people_props_texture_limit" => ("Texturas de accesorios de personas", ""),
        "pom_quality" => (
            "Relieve por paralaje (POM)",
            "Relieve falso en suelos y paredes.",
        ),
        "rt_directional_shadows" => (
            "RT: sombras del sol",
            "Sombras del sol con trazado de rayos.",
        ),
        "rt_local_shadows" => (
            "RT: sombras de luces cercanas",
            "Sombras de luces cercanas con trazado de rayos.",
        ),
        "rt_lod_light_shadows" => ("RT: sombras de luces lejanas", ""),
        "rt_dynamic_shadows" => ("RT: sombras dinámicas", ""),
        "shadow_alpha_shadow_quality" => (
            "Sombras de hojas y rejas",
            "Sombras de superficies con transparencia.",
        ),
        "shadow_alpha_tinted_shadows" => (
            "Sombras de color",
            "Sombras teñidas por cristales de color.",
        ),
        "shadow_grass_shadows" => ("Sombras de la hierba", ""),
        "shadow_long_shadows" => ("Sombras largas", ""),
        "shadow_particle_shadows" => ("Sombras de partículas", ""),
        "shadow_soft_shadows" => ("Sombras suaves", ""),
        "sharpen_intensity" => (
            "Nitidez del juego",
            "El enfoque propio del juego (no corre con DLSS/FSR).",
        ),
        "ssro_sample_count" => ("Muestras de oclusión en pantalla", ""),
        "transfer_queues_enabled" => (
            "Colas de copia",
            "Deja al juego usar colas de copia aparte.",
        ),
        "tree_quality" => ("Árboles", "Calidad de los árboles."),
        "tree_tessellation_enabled" => ("Teselado de árboles", ""),
        "imposter_quality" => (
            "Objetos lejanos simplificados",
            "Calidad de los «impostores» que sustituyen a lo lejano.",
        ),
        "vehicle_lod_bias" => ("Detalle de vehículos", ""),
        "vehicle_texture_limit" => ("Texturas de vehículos", ""),
        "vehicle_hd_count" => (
            "Vehículos en HD",
            "Cuántos vehículos a la vez en alta calidad.",
        ),
        "volumetrics_lighting_quality" => ("Luz volumétrica", ""),
        "volumetrics_raymarch_resolution_unclamped" => ("Volumétricos a resolución completa", ""),
        "water_lighting_quality" => ("Luz del agua", ""),
        "water_reflection_res_x" => ("Reflejo del agua: ancho", ""),
        "water_reflection_res_y" => ("Reflejo del agua: alto", ""),
        "water_reflection_ssr" => ("Reflejos del agua en pantalla (SSR)", ""),
        "water_simulation_quality" => ("Simulación del agua", ""),
        "water_surface_wave_sim_quality" => ("Olas", ""),
        "water_tessellation_quality" => ("Teselado del agua", ""),
        "weapon_texture_limit" => ("Texturas de armas", ""),
        "world_height_shadow_quality" => ("Sombras del relieve", ""),
        "map_msaa" => ("Antialiasing del mapa", ""),
        "vrs_enabled" => ("Sombreado de tasa variable (VRS)", ""),
        "timecycle_quality" => ("Ciclo del día", "Calidad del cielo y la luz según la hora."),
        "texture_level_bias" => ("Desplazamiento de nivel de texturas", ""),
        _ => return None,
    })
}

/// El texto en pantalla de un valor del archivo.
pub fn valor_es(v: &str) -> String {
    match v {
        "default" => "Por defecto",
        "off" => "Apagado",
        "on" => "Encendido",
        "low" => "Bajo",
        "medium" => "Medio",
        "high" => "Alto",
        "ultra" => "Ultra",
        "full" => "Completo",
        "1 level down" => "1 nivel menos",
        "2 levels down" => "2 niveles menos",
        "native" => "Nativa",
        "ultra quality" => "Ultra calidad",
        "quality" => "Calidad",
        "balanced" => "Equilibrado",
        "performance" => "Rendimiento",
        "ultra performance" => "Ultra rendimiento",
        "dlss" => "NVIDIA DLSS",
        "fsr" => "AMD FSR",
        "dittosr" => "DittoSR",
        "ditto" => "DittoSR",
        "mvfg" => "MVFG",
        "boost" => "Boost",
        "centered" => "Centrado",
        "screen edges" => "En los bordes",
        "en" => "English",
        "es" => "Español",
        "de" => "Deutsch",
        "fr" => "Français",
        "pl" => "Polski",
        "tr" => "Türkçe",
        "zh-CN" => "中文 (简体)",
        "zh-TW" => "中文 (繁體)",
        "pt-BR" => "Português (Brasil)",
        _ => return v.to_string(),
    }
    .to_string()
}

/// El apartado en pantalla de una opción: las comprobadas por tema; las sin comprobar, por tema también.
pub fn apartado(o: &Opcion) -> &'static str {
    let k = o.key.as_str();
    if o.seccion != "untested" {
        return match k {
            "motion_blur"
            | "motion_blur_limit"
            | "motion_blur_scale"
            | "taa"
            | "scaling_mode"
            | "upscaler_sharpening"
            | "exposure"
            | "gamma" => "Imagen",
            _ => "Pantalla y otros",
        };
    }
    if k.contains("shadow") {
        "Sombras"
    } else if k.contains("water") {
        "Agua"
    } else if k.contains("texture")
        || k.contains("vehicle")
        || k.contains("people")
        || k.contains("weapon")
        || k.contains("decoration")
    {
        "Texturas y modelos"
    } else if k.contains("volumetric")
        || k.contains("lighting")
        || k.contains("illumination")
        || k.contains("bvh")
        || k.contains("timecycle")
        || k.contains("lens")
        || k.contains("reflection")
        || k.contains("mirror")
    {
        "Luz, reflejos y efectos"
    } else if k.contains("lod")
        || k.contains("distance")
        || k.contains("tree")
        || k.contains("grass")
        || k.contains("imposter")
        || k.contains("cull")
    {
        "Distancia y vegetación"
    } else {
        "Otros"
    }
}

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

/// El interruptor de la multiplicación rápida en `user.env` (lo lee `bin\launch.ps1`).
pub const MUL_RAPIDA: &str = "LARP_LEGACY_MUL_PLAIN";

/// El interruptor de «sin esperas por pipelines» en `user.env`.
pub const SIN_ESPERAS: &str = "LARP_PIPELINE_ASYNC";

/// El valor de `nombre` en un `user.env` (la última línea activa `NOMBRE=valor`).
pub fn env_valor(texto: &str, nombre: &str) -> Option<String> {
    texto
        .lines()
        .map(str::trim)
        .filter(|l| !l.starts_with('#') && !l.starts_with(';'))
        .filter_map(|l| l.split_once('='))
        .filter(|(k, _)| k.trim() == nombre)
        .map(|(_, v)| v.trim().trim_matches('"').to_string())
        .last()
}

/// `user.env` con `nombre` encendido (`=1`) o apagado (comentado), sin tocar las demás líneas.
/// Una línea activa se cambia en su sitio; si no hay, se usa la comentada; si tampoco, va al final
/// con una explicación.
pub fn env_poner(texto: &str, nombre: &str, encendido: bool, explicacion: &str) -> String {
    let activa = |l: &str| {
        let t = l.trim();
        !t.starts_with('#') && t.split_once('=').is_some_and(|(k, _)| k.trim() == nombre)
    };
    let comentada = |l: &str| {
        let t = l.trim().trim_start_matches(['#', ';']).trim();
        l.trim().starts_with('#') && t.split_once('=').is_some_and(|(k, _)| k.trim() == nombre)
    };
    let linea = if encendido {
        format!("{nombre}=1")
    } else {
        format!("# {nombre}=1")
    };
    let mut lineas: Vec<String> = texto.lines().map(String::from).collect();
    let mut hecho = false;
    for l in lineas.iter_mut() {
        if activa(l) {
            if hecho {
                *l = format!("# {}", l.trim());
            } else {
                *l = linea.clone();
                hecho = true;
            }
        }
    }
    if !hecho && let Some(i) = lineas.iter().position(|l| comentada(l)) {
        lineas[i] = linea.clone();
        hecho = true;
    }
    if !hecho {
        if lineas.last().is_some_and(|l| !l.trim().is_empty()) {
            lineas.push(String::new());
        }
        for e in explicacion.lines() {
            lineas.push(format!("# {e}"));
        }
        lineas.push(linea);
    }
    let mut out = lineas.join("\r\n");
    out.push_str("\r\n");
    out
}

/// Si el `larp.exe` de `exe` conoce el interruptor (las builds mi-version desde 0c6ff14).
pub fn exe_tiene(exe: &Path, nombre: &str) -> bool {
    fs::read(exe).is_ok_and(|b| b.windows(nombre.len()).any(|w| w == nombre.as_bytes()))
}

/// Los dos archivos cargados, y los valores elegidos en pantalla (por clave).
pub struct GameSettings {
    pub options: Ini,
    pub game: Option<Ini>,
    pub values: Vec<String>,
    /// Las demás opciones del menú F10 (las que no están en `CHOICES`), y su valor en pantalla.
    pub extra: Vec<Opcion>,
    pub extra_values: Vec<String>,
    /// `user.env` y la multiplicación rápida: guardada y en pantalla.
    pub user_env: PathBuf,
    pub mul_rapida_guardada: bool,
    pub mul_rapida: bool,
    pub sin_esperas_guardada: bool,
    pub sin_esperas: bool,
}

impl GameSettings {
    pub fn load(root: &Path) -> Result<GameSettings, String> {
        let options = Ini::load(root.join("options.ini"))?;
        let game = game_settings_path(root).map(Ini::load).transpose()?;
        let extra: Vec<Opcion> = match &game {
            Some(g) => opciones(&fs::read_to_string(&g.path).unwrap_or_default())
                .into_iter()
                .filter(|o| o.key != "frame_rate" && !CHOICES.iter().any(|c| c.key == o.key))
                .collect(),
            None => Vec::new(),
        };
        let user_env = root.join("user.env");
        let env = fs::read_to_string(&user_env).unwrap_or_default();
        let mul = env_valor(&env, MUL_RAPIDA).as_deref() == Some("1");
        let esperas = env_valor(&env, SIN_ESPERAS).as_deref() == Some("1");
        let mut s = GameSettings {
            options,
            game,
            values: Vec::new(),
            extra,
            extra_values: Vec::new(),
            user_env,
            mul_rapida_guardada: mul,
            mul_rapida: mul,
            sin_esperas_guardada: esperas,
            sin_esperas: esperas,
        };
        s.values = CHOICES
            .iter()
            .map(|c| {
                s.file(c)
                    .and_then(|f| f.get(c.key))
                    .unwrap_or_else(|| "default".into())
            })
            .collect();
        s.extra_values = s.extra.iter().map(|o| s.guardado(&o.key)).collect();
        Ok(s)
    }

    /// El valor en pantalla de un ajuste, por su clave (de los principales o del F10).
    pub fn valor(&self, key: &str) -> Option<String> {
        if let Some(i) = CHOICES.iter().position(|c| c.key == key) {
            return self.values.get(i).cloned();
        }
        let i = self.extra.iter().position(|o| o.key == key)?;
        self.extra_values.get(i).cloned()
    }

    /// Cambia en pantalla un ajuste por su clave; `false` si no existe.
    pub fn poner(&mut self, key: &str, valor: &str) -> bool {
        if let Some(i) = CHOICES.iter().position(|c| c.key == key) {
            self.values[i] = valor.to_string();
            return true;
        }
        match self.extra.iter().position(|o| o.key == key) {
            Some(i) => {
                self.extra_values[i] = valor.to_string();
                true
            }
            None => false,
        }
    }

    /// Nombre en español y texto de un valor, para cualquier ajuste.
    pub fn nombre(key: &str) -> String {
        CHOICES
            .iter()
            .find(|c| c.key == key)
            .map(|c| c.label.to_string())
            .or_else(|| en_espanol(key).map(|(n, _)| n.to_string()))
            .unwrap_or_else(|| key.to_string())
    }

    pub fn texto_valor(key: &str, valor: &str) -> String {
        CHOICES
            .iter()
            .find(|c| c.key == key)
            .and_then(|c| c.options.iter().find(|(v, _)| *v == valor))
            .map(|(_, l)| l.to_string())
            .unwrap_or_else(|| valor_es(valor))
    }

    /// El valor de una opción del F10 en el archivo.
    pub fn guardado(&self, key: &str) -> String {
        self.game
            .as_ref()
            .and_then(|g| g.get(key))
            .unwrap_or_else(|| "default".into())
    }

    fn file(&self, c: &Choice) -> Option<&Ini> {
        if c.in_options {
            Some(&self.options)
        } else {
            self.game.as_ref()
        }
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
        CHOICES
            .iter()
            .zip(&self.values)
            .any(|(c, v)| self.file(c).and_then(|f| f.get(c.key)).as_deref() != Some(v.as_str()))
            || self
                .extra
                .iter()
                .zip(&self.extra_values)
                .any(|(o, v)| &self.guardado(&o.key) != v)
            || self.mul_rapida != self.mul_rapida_guardada
            || self.sin_esperas != self.sin_esperas_guardada
    }

    pub fn save(&mut self) -> Result<(), String> {
        for (c, v) in CHOICES.iter().zip(self.values.clone()) {
            if c.in_options {
                self.options.set(c.key, &v);
            } else if let Some(g) = &mut self.game {
                g.set(c.key, &v);
            }
        }
        if let Some(g) = &mut self.game {
            for (o, v) in self.extra.iter().zip(&self.extra_values) {
                g.set(&o.key, v);
            }
        }
        self.options.save()?;
        if let Some(g) = &self.game {
            g.save()?;
        }
        if self.mul_rapida != self.mul_rapida_guardada {
            let texto = fs::read_to_string(&self.user_env).unwrap_or_default();
            let nuevo = env_poner(
                &texto,
                MUL_RAPIDA,
                self.mul_rapida,
                "Multiplicación rápida (opción de Ajustes del juego): la multiplicación legacy de la consola\ncomo una normal. ~9 % más FPS; en casos raros puede dejar manchas negras.",
            );
            fs::write(&self.user_env, nuevo)
                .map_err(|e| format!("no pude guardar {}: {e}", self.user_env.display()))?;
            self.mul_rapida_guardada = self.mul_rapida;
        }
        if self.sin_esperas != self.sin_esperas_guardada {
            let texto = fs::read_to_string(&self.user_env).unwrap_or_default();
            let nuevo = env_poner(
                &texto,
                SIN_ESPERAS,
                self.sin_esperas,
                "Sin esperas por pipelines (opción de Ajustes del juego): en partida, un objeto cuyo pipeline\naún se está creando se omite unos instantes en vez de congelar la imagen.",
            );
            fs::write(&self.user_env, nuevo)
                .map_err(|e| format!("no pude guardar {}: {e}", self.user_env.display()))?;
            self.sin_esperas_guardada = self.sin_esperas;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fast_multiply_switch_edits_only_its_line() {
        let env =
            "# cabecera\r\n# LARP_CARD_TIMES=1\r\n\r\n# explicación\r\nLARP_LEGACY_MUL_PLAIN=1\r\n";
        assert_eq!(env_valor(env, MUL_RAPIDA).as_deref(), Some("1"));
        let off = env_poner(env, MUL_RAPIDA, false, "x");
        assert_eq!(env_valor(&off, MUL_RAPIDA), None);
        assert!(
            off.contains("# LARP_LEGACY_MUL_PLAIN=1")
                && off.contains("# LARP_CARD_TIMES=1")
                && off.contains("# explicación")
        );
        assert_eq!(off.lines().count(), env.lines().count());
        let on = env_poner(&off, MUL_RAPIDA, true, "x");
        assert_eq!(env_valor(&on, MUL_RAPIDA).as_deref(), Some("1"));
        assert_eq!(
            on.lines().count(),
            env.lines().count(),
            "reusa la línea comentada"
        );
        let nuevo = env_poner("A=2", MUL_RAPIDA, true, "primera\nsegunda");
        assert_eq!(
            nuevo,
            "A=2\r\n\r\n# primera\r\n# segunda\r\nLARP_LEGACY_MUL_PLAIN=1\r\n"
        );
        assert_eq!(env_valor(&nuevo, "A").as_deref(), Some("2"));
    }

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
    fn every_f10_option_is_read_from_its_comments() {
        let text = "; header\r\n[picture]\r\n\r\n; Exposure (EV). Live brightness offset in EV (-2.0 to +2.0 EV). Works.\r\n; Values: default, -2.0, +0.25, +2.0. Takes effect at once. LARP_EXPOSURE wins over it.\r\nexposure = default\r\n\r\n; Gamma. The picture's gamma, 2.4 at 15 (gamma x 0.0533 + 1.6).\r\n; Values: default, 0 to 3. Takes effect at once.\r\ngamma = 2\r\n\r\n; NVAPI CPU-Visible VRAM (CVV). Opt-in. Off by default; takes effect on next start.\r\n; Values: default, off, on. Takes effect at the next start (host buffers are chosen once). LARP_CVV wins over it.\r\nnvapi_cvv = on\r\n\r\n; Untested.\r\n[untested]\r\n\r\n; Grass detail distance. Distance scale of grass detail.\r\n; Values: default, 0.25, 0.5, 4. Takes effect at once.\r\ngrass_lod = 0.25\r\n";
        let o = opciones(text);
        assert_eq!(
            o.iter().map(|o| o.key.as_str()).collect::<Vec<_>>(),
            ["exposure", "gamma", "nvapi_cvv", "grass_lod"]
        );
        assert_eq!(o[0].nombre_en, "Exposure (EV)");
        assert_eq!(o[0].valores, ["default", "-2.0", "+0.25", "+2.0"]);
        assert_eq!(o[1].valores, ["default", "0", "1", "2", "3"]);
        assert!(o[2].al_reiniciar && !o[0].al_reiniciar);
        assert_eq!(o[3].seccion, "untested");
        assert_eq!(o[3].valores, ["default", "0.25", "0.5", "4"]);
        assert_eq!(apartado(&o[3]), "Distancia y vegetación");
    }

    #[test]
    fn the_real_settings_file_gives_every_option_values() {
        // El settings.ini de verdad, si está en este PC: cada clave con sus valores.
        let path = Path::new(r"C:\Users\samue\Proyectos\larp-prueba\data\7952987A\settings.ini");
        let Ok(text) = fs::read_to_string(path) else {
            return;
        };
        let o = opciones(&text);
        let claves = text
            .lines()
            .filter(|l| {
                let t = l.trim();
                !t.is_empty() && !t.starts_with(';') && !t.starts_with('[') && t.contains('=')
            })
            .count();
        assert_eq!(o.len(), claves);
        for x in &o {
            assert!(x.valores.len() >= 2, "{}", x.key);
            assert!(
                en_espanol(&x.key).is_some(),
                "sin nombre en español: {}",
                x.key
            );
        }
    }

    #[test]
    fn presets_only_name_known_keys_and_values() {
        for (name, _, values) in PRESETS {
            for (key, value) in *values {
                let c = CHOICES
                    .iter()
                    .find(|c| c.key == *key)
                    .unwrap_or_else(|| panic!("{name}: {key}"));
                assert!(
                    c.options.iter().any(|(v, _)| v == value),
                    "{name}: {key} = {value}"
                );
            }
        }
    }
}
