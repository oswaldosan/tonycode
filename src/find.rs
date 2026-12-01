//! Búsqueda (Cmd+F) en la conversación de un chat.
//!
//! No toca la terminal: busca en el historial de la sesión de Claude (el .jsonl que Claude
//! guarda, con el texto limpio de cada mensaje). Para un Shell, o si aún no hay historial,
//! busca en el texto de la terminal. Los resultados se muestran en un panel legible.

use crate::i18n::tr;
use egui::text::LayoutJob;
use egui::{Color32, FontId, RichText, TextFormat};
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    User,
    Claude,
    Tool,
    Output,
    Term,
}

impl Kind {
    fn label(self) -> &'static str {
        match self {
            Kind::User => tr("Tú", "You"),
            Kind::Claude => "Claude",
            Kind::Tool => tr("Herramienta", "Tool"),
            Kind::Output => tr("Salida", "Output"),
            Kind::Term => tr("Terminal", "Terminal"),
        }
    }
    fn color(self) -> Color32 {
        match self {
            Kind::User => Color32::from_rgb(0x8A, 0xB4, 0xF8),
            Kind::Claude => Color32::from_rgb(0xE8, 0xA8, 0x7C),
            Kind::Tool => Color32::from_rgb(0xB3, 0x9D, 0xDB),
            Kind::Output | Kind::Term => Color32::from_rgb(0x8B, 0x92, 0x9C),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub kind: Kind,
    pub text: String,
}

const MAX_OUT: usize = 4000;

fn cut(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(n).collect::<String>())
    }
}

fn block_text(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Array(a) => a.iter().filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join("\n"),
        _ => String::new(),
    }
}

/// Lee el historial de una sesión de Claude Code (.jsonl).
pub fn parse_transcript(body: &str) -> Vec<Entry> {
    let mut out = Vec::new();
    for line in body.lines() {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else { continue };
        let ty = v["type"].as_str().unwrap_or("");
        if (ty != "user" && ty != "assistant") || v["isMeta"].as_bool() == Some(true) {
            continue;
        }
        let content = &v["message"]["content"];
        let mut push = |kind: Kind, text: String| {
            let t = text.trim();
            if !t.is_empty() {
                out.push(Entry { kind, text: t.to_string() });
            }
        };
        match content {
            serde_json::Value::String(s) => push(if ty == "user" { Kind::User } else { Kind::Claude }, s.clone()),
            serde_json::Value::Array(blocks) => {
                for b in blocks {
                    match b["type"].as_str().unwrap_or("") {
                        "text" => push(if ty == "user" { Kind::User } else { Kind::Claude }, b["text"].as_str().unwrap_or("").to_string()),
                        "tool_use" => {
                            let i = &b["input"];
                            let detail = ["command", "description", "file_path", "pattern", "url", "prompt"]
                                .iter()
                                .filter_map(|k| i[*k].as_str())
                                .next()
                                .unwrap_or("");
                            push(Kind::Tool, format!("{}: {}", b["name"].as_str().unwrap_or("?"), cut(detail, 600)));
                        }
                        "tool_result" => push(Kind::Output, cut(&block_text(&b["content"]), MAX_OUT)),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// Texto de la terminal: una entrada por línea, sin vacías ni repetidas seguidas.
pub fn from_lines(lines: &[String]) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    for l in lines {
        let t = l.trim_end();
        if t.trim().is_empty() || out.last().map(|e| e.text == t).unwrap_or(false) {
            continue;
        }
        out.push(Entry { kind: Kind::Term, text: t.to_string() });
    }
    out
}

/// Posiciones (en bytes) de `q` dentro de `text`, sin distinguir mayúsculas.
pub fn matches(text: &str, q: &str) -> Vec<std::ops::Range<usize>> {
    let ql: Vec<char> = q.to_lowercase().chars().collect();
    if ql.is_empty() {
        return vec![];
    }
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let low: Vec<char> = chars.iter().map(|(_, c)| c.to_lowercase().next().unwrap_or(*c)).collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i + ql.len() <= low.len() {
        if low[i..i + ql.len()] == ql[..] {
            let start = chars[i].0;
            let end = chars.get(i + ql.len()).map(|c| c.0).unwrap_or(text.len());
            out.push(start..end);
            i += ql.len();
        } else {
            i += 1;
        }
    }
    out
}

/// Fragmento de una línea alrededor del primer resultado.
pub fn snippet(text: &str, q: &str) -> String {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let Some(m) = matches(&flat, q).into_iter().next() else { return cut(&flat, 200) };
    let before: Vec<char> = flat[..m.start].chars().collect();
    let start = before.len().saturating_sub(70);
    let pre: String = before[start..].iter().collect();
    let rest: String = flat[m.start..].chars().take(170).collect();
    let more = flat[m.start..].chars().count() > 170;
    format!("{}{}{}{}", if start > 0 { "…" } else { "" }, pre, rest, if more { "…" } else { "" })
}

fn highlighted(text: &str, q: &str, font: FontId, color: Color32) -> LayoutJob {
    let mut job = LayoutJob::default();
    let normal = TextFormat { font_id: font.clone(), color, ..Default::default() };
    let hl = TextFormat { font_id: font, color: Color32::BLACK, background: Color32::from_rgb(250, 200, 70), ..Default::default() };
    let mut last = 0;
    for m in matches(text, q) {
        job.append(&text[last..m.start], 0.0, normal.clone());
        job.append(&text[m.start..m.end], 0.0, hl.clone());
        last = m.end;
    }
    job.append(&text[last..], 0.0, normal);
    job
}

pub struct Find {
    pub key: String,
    pub query: String,
    pub focus: bool,
    entries: Vec<Entry>,
    from_transcript: bool,
    src_mtime: Option<SystemTime>,
    checked: Option<Instant>,
    hits: Vec<usize>,
    hits_for: String,
    open: Option<usize>,
}

impl Find {
    pub fn new(key: &str) -> Self {
        Find {
            key: key.to_string(),
            query: String::new(),
            focus: true,
            entries: vec![],
            from_transcript: false,
            src_mtime: None,
            checked: None,
            hits: vec![],
            hits_for: String::new(),
            open: None,
        }
    }

    /// ¿Toca volver a leer la fuente? (cada 1.5 s como máximo)
    pub fn due(&self) -> bool {
        self.checked.map(|t| t.elapsed().as_secs_f32() > 1.5).unwrap_or(true)
    }

    /// Recarga desde el historial (si existe) o desde las líneas de la terminal.
    pub fn refresh(&mut self, transcript: Option<&Path>, term_lines: impl FnOnce() -> Vec<String>) {
        self.checked = Some(Instant::now());
        if let Some(p) = transcript.filter(|p| p.exists()) {
            let m = std::fs::metadata(p).and_then(|m| m.modified()).ok();
            if !self.from_transcript || m != self.src_mtime {
                if let Ok(body) = std::fs::read_to_string(p) {
                    self.entries = parse_transcript(&body);
                    self.from_transcript = true;
                    self.src_mtime = m;
                    self.hits_for.clear();
                }
            }
        } else {
            self.entries = from_lines(&term_lines());
            self.from_transcript = false;
            self.hits_for.clear();
        }
    }

    fn update_hits(&mut self) {
        if self.hits_for == self.query {
            return;
        }
        self.hits_for = self.query.clone();
        self.open = None;
        let q = self.query.trim();
        self.hits = if q.is_empty() {
            vec![]
        } else {
            // Lo más reciente primero.
            self.entries.iter().enumerate().rev().filter(|(_, e)| !matches(&e.text, q).is_empty()).map(|(i, _)| i).take(300).collect()
        };
    }

    /// Dibuja el panel. Devuelve true si hay que cerrarlo.
    pub fn ui(&mut self, ui: &mut egui::Ui) -> bool {
        let mut close = false;
        // Ancho fijo tomado del panel: nada adentro puede ensancharlo (evita que crezca solo).
        let w = ui.available_width();
        ui.set_max_width(w);
        let inner = (w - 34.0).max(120.0);
        self.update_hits();
        let q = self.query.trim().to_string();
        ui.horizontal(|ui| {
            let te = ui.add(
                egui::TextEdit::singleline(&mut self.query)
                    .hint_text(tr("Buscar en la conversación", "Search the conversation"))
                    .desired_width(w - 56.0),
            );
            if std::mem::take(&mut self.focus) {
                te.request_focus();
            }
            if ui.small_button("✕").on_hover_text("Esc").clicked() {
                close = true;
            }
        });
        let src = if self.from_transcript { tr("historial de la sesión", "session history") } else { tr("texto de la terminal", "terminal text") };
        let info = if q.is_empty() {
            format!("{} · {src}", tr("Escribe para buscar", "Type to search"))
        } else if self.hits.is_empty() {
            format!("{} · {src}", tr("Sin resultados", "No results"))
        } else {
            format!("{} {} · {src}", self.hits.len(), tr("resultados", "results"))
        };
        ui.label(RichText::new(info).small().color(Color32::from_rgb(0x8B, 0x92, 0x9C)));
        ui.separator();
        let font = FontId::proportional(13.0);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
            for (n, &i) in self.hits.clone().iter().enumerate() {
                let e = &self.entries[i];
                let is_open = self.open == Some(n);
                let fr = egui::Frame::new()
                    .fill(if is_open { Color32::from_rgb(0x22, 0x25, 0x2B) } else { Color32::from_rgb(0x1A, 0x1C, 0x20) })
                    .corner_radius(5.0)
                    .inner_margin(egui::Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        ui.set_width(inner);
                        ui.label(RichText::new(e.kind.label()).small().strong().color(e.kind.color()));
                        if is_open {
                            // Mensaje completo: con contexto (terminal) y todos los resultados marcados.
                            let text = if self.from_transcript {
                                e.text.clone()
                            } else {
                                let a = i.saturating_sub(4);
                                let b = (i + 5).min(self.entries.len());
                                self.entries[a..b].iter().map(|x| x.text.as_str()).collect::<Vec<_>>().join("\n")
                            };
                            let shown = cut(&text, 20_000);
                            ui.add(egui::Label::new(highlighted(&shown, &q, FontId::monospace(12.5), Color32::from_rgb(0xD8, 0xDB, 0xE0))).selectable(true));
                            ui.horizontal(|ui| {
                                if ui.small_button(tr("Copiar", "Copy")).clicked() {
                                    ui.ctx().copy_text(text.clone());
                                }
                                if ui.small_button(tr("Cerrar", "Collapse")).clicked() {
                                    self.open = None;
                                }
                            });
                        } else {
                            ui.add(egui::Label::new(highlighted(&snippet(&e.text, &q), &q, font.clone(), Color32::from_rgb(0xC8, 0xCC, 0xD2))).selectable(false));
                        }
                    });
                if !is_open {
                    let r = ui.interact(fr.response.rect, ui.id().with(("hit", n)), egui::Sense::click());
                    if r.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if r.clicked() {
                        self.open = Some(n);
                    }
                }
                ui.add_space(4.0);
            }
        });
        close
    }
}

/// Ruta del historial de Claude para una sesión.
pub fn transcript(config_dir: &Path, cwd: &Path, sid: &str) -> PathBuf {
    crate::claude::session_path(config_dir, cwd, sid)
}
