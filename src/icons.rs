//! Íconos de proyectos y bots: una imagen elegida por el usuario o el favicon / ícono
//! del app que se detecta solo en la carpeta del proyecto.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Valor guardado en `icon` para "sin ícono" (no detectar).
pub const NONE: &str = "none";

const EXTS: &[&str] = &["png", "ico", "jpg", "jpeg", "webp", "gif"];

/// Lugares típicos de íconos, en orden de preferencia (los más nítidos primero).
const CANDIDATES: &[&str] = &[
    "icon.png",
    "logo.png",
    "assets/icon.png",
    "assets/logo.png",
    "assets/images/icon.png",
    "assets/images/logo.png",
    "public/apple-touch-icon.png",
    "public/icon.png",
    "public/logo192.png",
    "public/logo512.png",
    "public/logo.png",
    "public/favicon.png",
    "public/favicon.ico",
    "app/icon.png",
    "app/apple-icon.png",
    "app/favicon.ico",
    "src/app/icon.png",
    "src/app/favicon.ico",
    "src/assets/logo.png",
    "src/assets/icon.png",
    "static/favicon.png",
    "static/favicon.ico",
    "web/favicon.png",
    "web/icons/Icon-192.png",
    "resources/icon.png",
    "build/icon.png",
    "apple-touch-icon.png",
    "favicon.png",
    "favicon.ico",
    "docs/logo.png",
    ".github/logo.png",
];

fn is_image(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).map(|e| EXTS.contains(&e.to_ascii_lowercase().as_str())).unwrap_or(false)
}

/// El PNG más grande dentro de una carpeta (para AppIcon.appiconset o mipmaps).
fn biggest_png(dir: &Path) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("png"))
        .max_by_key(|p| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0))
}

/// Busca el ícono del app o el favicon en la carpeta de un proyecto.
pub fn detect(dir: &Path) -> Option<PathBuf> {
    for c in CANDIDATES {
        let p = dir.join(c);
        if p.is_file() {
            return Some(p);
        }
    }
    // Apps nativas: iOS y Android.
    for base in ["ios", "."] {
        if let Ok(rd) = std::fs::read_dir(dir.join(base)) {
            for e in rd.flatten() {
                let set = e.path().join("Images.xcassets/AppIcon.appiconset");
                if let Some(p) = biggest_png(&set) {
                    return Some(p);
                }
                let set = e.path().join("Assets.xcassets/AppIcon.appiconset");
                if let Some(p) = biggest_png(&set) {
                    return Some(p);
                }
            }
        }
    }
    for m in ["mipmap-xxxhdpi", "mipmap-xxhdpi", "mipmap-xhdpi"] {
        let d = dir.join("android/app/src/main/res").join(m);
        for name in ["ic_launcher.png", "ic_launcher_round.png"] {
            if d.join(name).is_file() {
                return Some(d.join(name));
            }
        }
    }
    // WordPress: tema con un ícono propio.
    if let Ok(rd) = std::fs::read_dir(dir.join("web/app/themes")).or_else(|_| std::fs::read_dir(dir.join("wp-content/themes"))) {
        for e in rd.flatten() {
            for c in ["favicon.png", "favicon.ico", "assets/images/favicon.png", "assets/images/logo.png", "images/favicon.png"] {
                let p = e.path().join(c);
                if p.is_file() {
                    return Some(p);
                }
            }
        }
    }
    None
}

/// Decodifica una imagen y la reduce a `size` px.
pub fn load(path: &Path, size: u32) -> Option<egui::ColorImage> {
    if !is_image(path) {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let img = image::load_from_memory(&bytes).ok()?;
    let img = img.resize(size, size, image::imageops::FilterType::Lanczos3).to_rgba8();
    Some(egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw()))
}

#[derive(Default)]
pub struct Icons {
    textures: HashMap<PathBuf, Option<egui::TextureHandle>>,
    detected: HashMap<String, Option<PathBuf>>,
}

impl Icons {
    fn texture(&mut self, ctx: &egui::Context, path: &Path) -> Option<egui::TextureHandle> {
        self.textures
            .entry(path.to_path_buf())
            .or_insert_with(|| load(path, 48).map(|img| ctx.load_texture(path.to_string_lossy(), img, egui::TextureOptions::LINEAR)))
            .clone()
    }

    /// Ícono a mostrar según lo guardado: ruta elegida, "none", o detectado (None).
    pub fn get(&mut self, ctx: &egui::Context, setting: Option<&str>, project_dir: Option<&Path>) -> Option<egui::TextureHandle> {
        match setting {
            Some(NONE) => None,
            Some(p) => self.texture(ctx, &crate::config::expand(p)),
            None => {
                let dir = project_dir?;
                let key = dir.to_string_lossy().to_string();
                let found = self.detected.entry(key).or_insert_with(|| detect(dir)).clone()?;
                self.texture(ctx, &found)
            }
        }
    }

    /// Ruta detectada para un proyecto (para mostrarla en el menú).
    pub fn detected(&mut self, dir: &Path) -> Option<PathBuf> {
        self.detected.entry(dir.to_string_lossy().to_string()).or_insert_with(|| detect(dir)).clone()
    }

    /// Olvida lo cacheado (tras cambiar un ícono o pedir detectar de nuevo).
    pub fn reset(&mut self) {
        self.textures.clear();
        self.detected.clear();
    }
}

/// Dibuja un ícono cuadrado de `size` px con esquinas redondeadas.
pub fn show(ui: &mut egui::Ui, tex: &egui::TextureHandle, size: f32) -> egui::Response {
    ui.add(egui::Image::new(tex).fit_to_exact_size(egui::vec2(size, size)).corner_radius(3.0))
}

// ---------------------------------------------------------------------------
// Robots: set de íconos propio, dibujado con vectores (nítido a cualquier tamaño).
// Se guarda como "robot:<estilo>:<color>:<iniciales>".
// ---------------------------------------------------------------------------

use egui::{vec2, Color32, Painter, Pos2, Rect, Shape, Stroke};

pub const STYLES: &[(&str, &str, &str)] = &[
    ("good", "Bueno", "Good"),
    ("evil", "Malo", "Evil"),
    ("dark", "Oscuro, ojos rojos", "Dark, red eyes"),
    ("cute", "Adorable", "Cute"),
    ("visor", "Visor", "Visor"),
    ("cyclops", "Cíclope", "Cyclops"),
    ("sleepy", "Dormilón", "Sleepy"),
    ("boss", "Jefe", "Boss"),
];

pub const COLORS: &[[u8; 3]] = &[
    [0x4F, 0x8C, 0xF7], // azul
    [0x2F, 0xB3, 0x8A], // verde
    [0xF2, 0x8C, 0x38], // naranja
    [0xE0, 0x4F, 0x5F], // rojo
    [0x9B, 0x6B, 0xE8], // morado
    [0xF4, 0xC4, 0x30], // amarillo
    [0xF2, 0x8F, 0xB1], // rosado
    [0x8A, 0x93, 0xA0], // gris
    [0x24, 0x26, 0x2B], // negro
];

#[derive(Clone, Debug, PartialEq)]
pub struct Robot {
    pub style: String,
    pub color: usize,
    pub initials: String,
}

impl Robot {
    pub fn encode(&self) -> String {
        format!("robot:{}:{}:{}", self.style, self.color, self.initials)
    }
}

/// "robot:evil:3:AB" -> Robot.
pub fn parse_robot(s: &str) -> Option<Robot> {
    let rest = s.strip_prefix("robot:")?;
    let mut it = rest.splitn(3, ':');
    let style = it.next()?.to_string();
    let color = it.next()?.parse().ok()?;
    let initials = it.next().unwrap_or("").chars().take(3).collect();
    Some(Robot { style, color, initials })
}

fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

fn shade(c: Color32, f: f32) -> Color32 {
    let m = |v: u8| ((v as f32 * f).clamp(0.0, 255.0)) as u8;
    Color32::from_rgb(m(c.r()), m(c.g()), m(c.b()))
}

fn arc(center: Pos2, r: f32, a0: f32, a1: f32, n: usize) -> Vec<Pos2> {
    (0..=n).map(|i| {
        let a = a0 + (a1 - a0) * i as f32 / n as f32;
        center + vec2(a.cos(), a.sin()) * r
    }).collect()
}

/// Dibuja un robot dentro de `rect` (cuadrado).
pub fn draw_robot(p: &Painter, rect: Rect, r: &Robot) {
    let s = rect.width().min(rect.height());
    let o = rect.center() - vec2(s, s) / 2.0;
    let at = |x: f32, y: f32| o + vec2(x * s, y * s); // coordenadas 0..1
    let base = rgb(COLORS[r.color.min(COLORS.len() - 1)]);
    let dark = r.style == "dark";
    let body = if dark { Color32::from_rgb(0x1C, 0x1D, 0x22) } else { base };
    let edge = if dark { base } else { shade(base, 0.62) };
    let line = Stroke::new((s * 0.045).max(1.0), edge);
    let ink = Color32::from_rgb(0x15, 0x16, 0x1A);

    // antena
    let ant_top = at(0.5, 0.1);
    p.line_segment([at(0.5, 0.24), ant_top], Stroke::new((s * 0.05).max(1.0), edge));
    let ant_col = match r.style.as_str() {
        "evil" | "dark" => Color32::from_rgb(0xFF, 0x3B, 0x3B),
        "cute" => Color32::from_rgb(0xFF, 0x8F, 0xB8),
        "boss" => Color32::from_rgb(0xF4, 0xC4, 0x30),
        _ => shade(base, 1.25),
    };
    p.circle_filled(ant_top, s * 0.065, ant_col);
    // orejas
    p.rect_filled(Rect::from_min_max(at(0.08, 0.42), at(0.16, 0.64)), s * 0.03, edge);
    p.rect_filled(Rect::from_min_max(at(0.84, 0.42), at(0.92, 0.64)), s * 0.03, edge);
    // cabeza
    let head = Rect::from_min_max(at(0.14, 0.24), at(0.86, 0.86));
    let rad = if r.style == "cute" { s * 0.22 } else { s * 0.14 };
    p.rect_filled(head, rad, body);
    p.rect_stroke(head, rad, line, egui::StrokeKind::Inside);
    // cara (pantalla)
    let face = Rect::from_min_max(at(0.22, 0.33), at(0.78, 0.77));
    let face_col = match r.style.as_str() {
        "dark" => Color32::from_rgb(0x0B, 0x0B, 0x0E),
        "cute" => Color32::from_rgb(0xFB, 0xF7, 0xF2),
        _ => shade(base, 0.35),
    };
    p.rect_filled(face, s * 0.1, face_col);

    let glow = |p: &Painter, c: Pos2, rr: f32, col: Color32| {
        p.circle_filled(c, rr * 1.9, col.gamma_multiply(0.18));
        p.circle_filled(c, rr, col);
    };
    let has_initials = !r.initials.trim().is_empty();
    let mouth_y = 0.66;
    match r.style.as_str() {
        "good" => {
            let c = Color32::from_rgb(0x6F, 0xF0, 0xFF);
            glow(p, at(0.38, 0.48), s * 0.065, c);
            glow(p, at(0.62, 0.48), s * 0.065, c);
            if !has_initials {
                p.add(Shape::line(arc(at(0.5, 0.56), s * 0.12, 0.35, std::f32::consts::PI - 0.35, 10), Stroke::new(s * 0.04, c)));
            }
        }
        "evil" => {
            let c = Color32::from_rgb(0xFF, 0x3B, 0x3B);
            p.add(Shape::convex_polygon(vec![at(0.28, 0.42), at(0.45, 0.48), at(0.43, 0.54), at(0.29, 0.5)], c, Stroke::NONE));
            p.add(Shape::convex_polygon(vec![at(0.72, 0.42), at(0.71, 0.5), at(0.57, 0.54), at(0.55, 0.48)], c, Stroke::NONE));
            if !has_initials {
                p.add(Shape::line(vec![at(0.34, 0.7), at(0.42, 0.65), at(0.5, 0.7), at(0.58, 0.65), at(0.66, 0.7)], Stroke::new(s * 0.035, c)));
            }
        }
        "dark" => {
            let c = Color32::from_rgb(0xFF, 0x22, 0x22);
            glow(p, at(0.37, 0.49), s * 0.06, c);
            glow(p, at(0.63, 0.49), s * 0.06, c);
            if !has_initials {
                for i in 0..4 {
                    let x = 0.36 + i as f32 * 0.093;
                    p.line_segment([at(x, mouth_y), at(x, mouth_y + 0.06)], Stroke::new(s * 0.03, c.gamma_multiply(0.7)));
                }
            }
        }
        "cute" => {
            for x in [0.37, 0.63] {
                p.circle_filled(at(x, 0.5), s * 0.095, ink);
                p.circle_filled(at(x + 0.03, 0.47), s * 0.035, Color32::WHITE);
                p.circle_filled(at(x - 0.025, 0.53), s * 0.015, Color32::WHITE);
            }
            let blush = Color32::from_rgb(0xFF, 0x9C, 0xB8).gamma_multiply(0.8);
            p.circle_filled(at(0.28, 0.62), s * 0.04, blush);
            p.circle_filled(at(0.72, 0.62), s * 0.04, blush);
            if !has_initials {
                p.add(Shape::line(arc(at(0.5, 0.62), s * 0.05, 0.2, std::f32::consts::PI - 0.2, 8), Stroke::new(s * 0.03, ink)));
            }
        }
        "visor" => {
            let c = Color32::from_rgb(0x6F, 0xF0, 0xFF);
            let v = Rect::from_min_max(at(0.27, 0.43), at(0.73, 0.53));
            p.rect_filled(v.expand(s * 0.02), s * 0.05, c.gamma_multiply(0.2));
            p.rect_filled(v, s * 0.05, c);
            p.rect_filled(Rect::from_min_max(at(0.32, 0.45), at(0.42, 0.48)), 0.0, Color32::WHITE.gamma_multiply(0.7));
            if !has_initials {
                p.line_segment([at(0.4, 0.66), at(0.6, 0.66)], Stroke::new(s * 0.035, c));
            }
        }
        "cyclops" => {
            let c = Color32::from_rgb(0xFF, 0xD2, 0x4A);
            p.circle_filled(at(0.5, 0.5), s * 0.13, Color32::from_rgb(0xF4, 0xF4, 0xF4));
            glow(p, at(0.5, 0.5), s * 0.07, c);
            p.circle_filled(at(0.5, 0.5), s * 0.03, ink);
            if !has_initials {
                p.line_segment([at(0.42, 0.69), at(0.58, 0.69)], Stroke::new(s * 0.035, c));
            }
        }
        "sleepy" => {
            let c = Color32::from_rgb(0xB8, 0xE6, 0xFF);
            for x in [0.38, 0.62] {
                p.add(Shape::line(arc(at(x, 0.46), s * 0.07, 0.3, std::f32::consts::PI - 0.3, 8), Stroke::new(s * 0.04, c)));
            }
            if !has_initials {
                p.circle_stroke(at(0.5, 0.66), s * 0.04, Stroke::new(s * 0.03, c));
            }
            p.text(at(0.8, 0.22), egui::Align2::CENTER_CENTER, "z", egui::FontId::proportional(s * 0.22), shade(base, 1.3));
        }
        _ => {
            // boss: lentes oscuros y bigote
            let g = Color32::from_rgb(0x10, 0x10, 0x12);
            p.rect_filled(Rect::from_min_max(at(0.26, 0.42), at(0.47, 0.54)), s * 0.04, g);
            p.rect_filled(Rect::from_min_max(at(0.53, 0.42), at(0.74, 0.54)), s * 0.04, g);
            p.line_segment([at(0.45, 0.45), at(0.55, 0.45)], Stroke::new(s * 0.03, g));
            p.line_segment([at(0.3, 0.45), at(0.36, 0.45)], Stroke::new(s * 0.02, Color32::WHITE.gamma_multiply(0.6)));
            if !has_initials {
                p.add(Shape::convex_polygon(vec![at(0.36, 0.66), at(0.5, 0.61), at(0.64, 0.66), at(0.5, 0.69)], Color32::from_rgb(0xF4, 0xC4, 0x30), Stroke::NONE));
            }
        }
    }
    // iniciales en la parte baja de la pantalla
    if has_initials {
        let txt: String = r.initials.trim().to_uppercase();
        let size = s * if txt.chars().count() >= 3 { 0.15 } else { 0.19 };
        let col = match r.style.as_str() {
            "dark" | "evil" => Color32::from_rgb(0xFF, 0x4A, 0x4A),
            "cute" => ink,
            _ => Color32::WHITE,
        };
        p.text(at(0.5, 0.67), egui::Align2::CENTER_CENTER, txt, egui::FontId::new(size, egui::FontFamily::Monospace), col);
    }
}

/// Emoji que acompaña al robot en las notificaciones del sistema.
pub fn emoji(style: &str) -> &'static str {
    match style {
        "evil" => "😈",
        "dark" => "👹",
        "cute" => "🥰",
        "visor" => "🕶️",
        "cyclops" => "👁️",
        "sleepy" => "😴",
        "boss" => "😎",
        _ => "🤖",
    }
}

/// Lo que hay guardado en `icon`.
pub enum Kind {
    Nothing,
    Detect,
    Image,
    Robot(Robot),
}

pub fn kind(setting: Option<&str>) -> Kind {
    match setting {
        None => Kind::Detect,
        Some(NONE) | Some("") => Kind::Nothing,
        Some(s) => match parse_robot(s) {
            Some(r) => Kind::Robot(r),
            None => Kind::Image,
        },
    }
}

impl Icons {
    /// Dibuja el ícono (imagen, robot o detectado). Devuelve false si no hay nada que mostrar.
    pub fn paint(&mut self, ui: &mut egui::Ui, setting: Option<&str>, project_dir: Option<&Path>, size: f32) -> bool {
        match kind(setting) {
            Kind::Robot(r) => {
                let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
                draw_robot(ui.painter(), rect, &r);
                true
            }
            Kind::Nothing => false,
            _ => match self.get(ui.ctx(), setting, project_dir) {
                Some(t) => {
                    show(ui, &t, size);
                    true
                }
                None => false,
            },
        }
    }
}

pub fn robot_rect_preview(ui: &mut egui::Ui, r: &Robot, size: f32, selected: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::click());
    if selected {
        ui.painter().rect_filled(rect.expand(2.0), 6.0, Color32::from_rgb(0x33, 0x3A, 0x48));
        ui.painter().rect_stroke(rect.expand(2.0), 6.0, Stroke::new(1.5_f32, Color32::from_rgb(0x8A, 0xB4, 0xF8)), egui::StrokeKind::Inside);
    } else if resp.hovered() {
        ui.painter().rect_filled(rect.expand(2.0), 6.0, Color32::from_rgb(0x26, 0x29, 0x2F));
    }
    draw_robot(ui.painter(), rect.shrink(size * 0.06), r);
    resp
}
