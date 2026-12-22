use crate::config::{self, ChatCfg, Config, Project};
use crate::term::{self, Term};
use crate::i18n::tr;
use crate::trf;
use crate::updater::{self, Upd};
use crate::{bots, claude, git, ssh, voice};
use std::sync::{Arc, Mutex};
use egui::{Align, Align2, Color32, Frame, Key, Layout, Margin, Modifiers, RichText, Sense, vec2};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const PANEL: Color32 = Color32::from_rgb(0x16, 0x17, 0x1A);
const HEAD: Color32 = Color32::from_rgb(0x11, 0x12, 0x14);
const FIELD: Color32 = Color32::from_rgb(0x0E, 0x0F, 0x11);
const LINE: Color32 = Color32::from_rgb(0x2A, 0x2D, 0x33);
const SEL: Color32 = Color32::from_rgb(0x23, 0x26, 0x2C);
const TEXT: Color32 = Color32::from_rgb(0xE6, 0xE6, 0xE6);
const MUTED: Color32 = Color32::from_rgb(0x8A, 0x8F, 0x98);
const DIM: Color32 = Color32::from_rgb(0x5C, 0x61, 0x6B);
const WORK: Color32 = Color32::from_rgb(0x8A, 0xB4, 0xFF);
const PERS: Color32 = Color32::from_rgb(0xF0, 0xA0, 0x70);
const OTHER: Color32 = Color32::from_rgb(0xC3, 0xA6, 0xF0);
const RUN: Color32 = Color32::from_rgb(0xF0, 0xC0, 0x60);
const OK: Color32 = Color32::from_rgb(0x7F, 0xC8, 0xA9);
const NEED: Color32 = Color32::from_rgb(0xF0, 0x71, 0x78);

fn acct_color(name: &str) -> Color32 {
    match name {
        "work" => WORK,
        "personal" => PERS,
        _ => OTHER,
    }
}

#[derive(Clone, Copy, PartialEq)]
enum St {
    Off,
    Idle,
    Running,
    Needs,
    Exited,
}

#[derive(Default)]
struct ChatRt {
    term: Option<Term>,
    tracker: claude::Tracker,
    st: Option<St>,
    review: bool,
    last_poll: Option<Instant>,
    branch: String,
    branch_at: Option<Instant>,
    err: Option<String>,
    last_summary: Option<String>,
    /// Último estado reportado por los hooks de Claude y cuándo llegó.
    hooked: Option<(St, Instant)>,
    /// PR de la rama del chat (si hay) y cuándo se revisó.
    pr: Option<git::Pr>,
    pr_at: Option<Instant>,
    pr_busy: bool,
}

impl ChatRt {
    fn st(&self) -> St {
        self.st.unwrap_or(St::Off)
    }
    fn attention(&self) -> bool {
        self.st() == St::Needs || self.review
    }
}

/// Flechita de expandir/colapsar.
fn chevron(ui: &mut egui::Ui, open: bool) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(14.0, 18.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(r, 3.0, Color32::from_rgb(0x2C, 0x2F, 0x36));
    }
    let c = r.center();
    let col = if resp.hovered() { TEXT } else { DIM };
    let pts = if open {
        vec![c + vec2(-3.5, -1.5), c + vec2(3.5, -1.5), c + vec2(0.0, 2.5)]
    } else {
        vec![c + vec2(-1.5, -3.5), c + vec2(-1.5, 3.5), c + vec2(2.5, 0.0)]
    };
    ui.painter().add(egui::Shape::convex_polygon(pts, col, egui::Stroke::NONE));
    resp
}

fn arrow_btn(ui: &mut egui::Ui, up: bool, enabled: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::click());
    if enabled && resp.hovered() {
        ui.painter().rect_filled(r, 4.0, Color32::from_rgb(0x2C, 0x2F, 0x36));
    }
    let c = r.center();
    let col = if enabled { MUTED } else { Color32::from_gray(60) };
    let pts = if up {
        vec![c + vec2(-4.0, 2.5), c + vec2(4.0, 2.5), c + vec2(0.0, -3.0)]
    } else {
        vec![c + vec2(-4.0, -2.5), c + vec2(4.0, -2.5), c + vec2(0.0, 3.0)]
    };
    ui.painter().add(egui::Shape::convex_polygon(pts, col, egui::Stroke::NONE));
    enabled && resp.clicked()
}

fn dot(ui: &mut egui::Ui, c: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(8.0, 14.0), Sense::hover());
    ui.painter().circle_filled(r.center(), 3.5, c);
}

fn st_color(st: St, review: bool) -> Color32 {
    match st {
        St::Needs => NEED,
        _ if review => OK,
        St::Running => RUN,
        St::Idle => Color32::from_gray(120),
        St::Off | St::Exited => DIM,
    }
}

struct Editor {
    path: PathBuf,
    text: String,
    dirty: bool,
}

struct DiffView {
    status: Vec<String>,
    lines: Vec<(Color32, String)>,
}

enum Act {
    SelectProject(String),
    SelectChat(String),
    NewChat(String),
    NewShell(String),
    OpenIconPicker(IconTarget),
    SetIcon(IconTarget, Option<String>),
    PickIconFile(IconTarget),
    ToggleInbox,
    ToggleBots,
    SetBotExpanded(String, bool),
    CreatePr(String),
    OpenPr(String),
    CheckPr(String),
    Cleanup(String),
    ConfirmCleanup(String),
    Move(usize, usize, i32),
    MoveToGroup(String, usize),
    RemoveProject(String),
    AddProject(usize),
    AddGroup(String),
    DeleteGroup(usize),
    SetAccount(String, String),
    SetDefault(String),
    Restart(String),
    Stop(String),
    DeleteChat(String),
    Rename(String, String),
    SetGh(String),
    OpenFile(PathBuf),
    OpenLink(PathBuf),
    RefreshDiff,
    Commit,
    Revert,
    SetLang(String),
    ToggleVoice,
    SetVoice(String),
    SetVoiceRate(u32),
    TestVoice,
    Replay(String),
    StopVoice,
    SetExpanded(String, Option<bool>),
    ExpandAll(Option<bool>),
    PasteImage(String),
    SetTheme(String),
    SetFont(String),
    SetTermSize(f32),
    SetTermLine(f32),
    SetCursor(String),
    SelectBot(String),
    CreateBot,
    EditBot(String),
    SetBotAccount(String, String),
    ToggleBotApprove(String),
    RestartBot(String),
    DeleteBot(String),
}

#[derive(Clone, PartialEq)]
enum IconTarget {
    Project(String),
    Bot(String),
}

/// Iniciales de un nombre: "Aceable Bot" -> "AB".
fn initials(name: &str) -> String {
    let ws: Vec<&str> = name.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    match ws.len() {
        0 => String::new(),
        1 => ws[0].chars().take(2).collect::<String>().to_uppercase(),
        _ => ws.iter().take(2).filter_map(|w| w.chars().next()).collect::<String>().to_uppercase(),
    }
}

struct NewBot {
    /// Some(id) cuando se edita un bot existente.
    editing: Option<String>,
    name: String,
    account: String,
    projects: Vec<String>,
    worktree: bool,
    approve: bool,
}

pub struct App {
    cfg: Config,
    rt: HashMap<String, ChatRt>,
    project: Option<String>,
    chat: Option<String>,
    font_name: String,
    fonts_avail: Vec<&'static str>,
    want_focus: bool,
    pal: bool,
    pal_q: String,
    pal_focus: bool,
    files: bool,
    diff_open: bool,
    gh_open: bool,
    new_wt: bool,
    browse: Option<PathBuf>,
    dir_cache: Option<(PathBuf, Vec<(String, bool)>)>,
    editor: Option<Editor>,
    diff: Option<DiffView>,
    commit_msg: String,
    confirm_revert: bool,
    rename: Option<(String, String)>,
    /// Búsqueda abierta (Cmd+F).
    find: Option<crate::find::Find>,
    /// Chat cuyo worktree se quiere limpiar (confirmación).
    cleanup: Option<String>,
    /// Resultados de tareas en segundo plano (PRs): (chat, pr, mensaje).
    bg: Arc<Mutex<Vec<(String, Option<git::Pr>, Option<String>)>>>,
    new_group: Option<String>,
    toast: Option<(String, Instant)>,
    gh_hosts: Vec<ssh::GhHost>,
    last_scan: Instant,
    term_input: Vec<egui::Event>,
    /// Terminal rápida (panel de abajo, Ctrl+` o Cmd+J): un shell general, aparte de los chats.
    quick: Option<Term>,
    quick_open: bool,
    /// El teclado va a la terminal rápida (se activa al hacer clic en ella).
    quick_focus: bool,
    bot: Option<String>,
    new_bot: Option<NewBot>,
    /// Íconos cargados / detectados.
    icons: crate::icons::Icons,
    /// Selector de ícono abierto: a quién y el robot en edición.
    icon_pick: Option<(IconTarget, crate::icons::Robot)>,
    last_inbox: Instant,
    last_status: Instant,
    pending_enter: Vec<(String, Instant)>,
    bot_events: HashMap<String, Vec<String>>,
    upd: Arc<Mutex<Upd>>,
    upd_open: bool,
    upd_term: Option<Term>,
    /// Búsqueda manual en curso: al terminar, si hay cambios se actualiza solo.
    upd_checking: Arc<std::sync::atomic::AtomicBool>,
    upd_auto: bool,
    speaking: Option<std::process::Child>,
    voices_cache: Option<(String, Vec<(String, String)>)>,
    last_events: Instant,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let cfg0 = Config::load();
        let font_name = setup_fonts(&cc.egui_ctx, &cfg0.term_font);
        term::set_theme(&cfg0.term_theme);
        setup_style(&cc.egui_ctx);
        crate::log::log(format!("tonycode {} {} iniciado", env!("CARGO_PKG_VERSION"), updater::short_commit()));
        crate::daemon::ensure_fresh();
        let cfg = Config::load();
        crate::i18n::set_lang(&cfg.lang);
        cfg.save();
        let last = cfg.last_chat.clone();
        let mut app = Self {
            cfg,
            rt: HashMap::new(),
            project: None,
            chat: None,
            font_name,
            fonts_avail: available_fonts(),
            want_focus: false,
            pal: false,
            pal_q: String::new(),
            pal_focus: false,
            files: false,
            diff_open: false,
            gh_open: false,
            new_wt: true,
            browse: None,
            dir_cache: None,
            editor: None,
            diff: None,
            commit_msg: String::new(),
            confirm_revert: false,
            rename: None,
            find: None,
            cleanup: None,
            bg: Arc::new(Mutex::new(Vec::new())),
            new_group: None,
            toast: None,
            gh_hosts: ssh::github_hosts(),
            last_scan: Instant::now(),
            term_input: Vec::new(),
            quick: None,
            quick_open: false,
            quick_focus: false,
            bot: None,
            new_bot: None,
            icons: Default::default(),
            icon_pick: None,
            last_inbox: Instant::now(),
            last_status: Instant::now(),
            pending_enter: Vec::new(),
            bot_events: HashMap::new(),
            upd: Arc::new(Mutex::new(Upd::Unknown)),
            upd_open: false,
            upd_term: None,
            upd_checking: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            upd_auto: false,
            speaking: None,
            voices_cache: None,
            last_events: Instant::now(),
        };
        updater::spawn_checker(app.upd.clone(), cc.egui_ctx.clone());
        app.reattach_sessions(&cc.egui_ctx);
        if let Some(id) = last {
            if app.cfg.find_chat(&id).is_some() {
                app.apply(Act::SelectChat(id), &cc.egui_ctx);
            }
        }
        app
    }

    /// Se reconecta a las sesiones que siguieron vivas en el daemon mientras la app estaba cerrada.
    fn reattach_sessions(&mut self, ctx: &egui::Context) {
        #[cfg(unix)]
        for key in crate::daemon::list() {
            let cwd = if let Some((p, c)) = self.cfg.find_chat(&key) {
                Self::chat_cwd(p, c)
            } else if let Some(b) = self.cfg.bot(&key) {
                b.dir()
            } else {
                continue;
            };
            if let Some(t) = Term::attach(&key, &cwd, ctx.clone()) {
                let rt = self.rt.entry(key.clone()).or_default();
                rt.term = Some(t);
                rt.st = Some(St::Idle);
            }
        }
        let n = self.rt.values().filter(|r| r.term.is_some()).count();
        if n > 0 {
            crate::log::log(format!("reconectado a {n} sesiones vivas"));
            self.toast(trf!("Reconectado a {n} sesiones que siguieron trabajando", "Reconnected to {n} sessions that kept working"));
        }
        let _ = ctx;
    }

    fn toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()));
    }

    fn chat_cwd(p: &Project, c: &ChatCfg) -> PathBuf {
        match &c.worktree {
            Some(w) => config::expand(w),
            None => config::expand(&p.path),
        }
    }

    fn active_cwd(&self) -> Option<PathBuf> {
        let id = self.chat.as_ref()?;
        let (p, c) = self.cfg.find_chat(id)?;
        Some(Self::chat_cwd(p, c))
    }

    fn current_gh(&self) -> Option<String> {
        self.project
            .as_ref()
            .and_then(|p| self.cfg.project(p))
            .and_then(|p| p.gh.clone())
            .or_else(|| self.cfg.gh_active.clone())
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_claude(
        &mut self,
        key: &str,
        cwd: PathBuf,
        acct_dir: PathBuf,
        sid: String,
        prompt: Option<String>,
        extra_env: Vec<(String, String)>,
        fresh: bool,
        ctx: &egui::Context,
    ) -> bool {
        let exists = claude::session_path(&acct_dir, &cwd, &sid).exists();
        let flag = if exists { "--resume" } else { "--session-id" };
        let prompt = if exists { None } else { prompt };
        let mut prompt_file = None;
        if let Some(pr) = &prompt {
            let dir = config::app_dir().join("prompts");
            let _ = std::fs::create_dir_all(&dir);
            let f = dir.join(format!("{key}.txt"));
            if std::fs::write(&f, pr).is_ok() {
                prompt_file = Some(f);
            }
        }
        // Hooks siempre (estado exacto). En modo voz además se pide una línea "Resumen:" al final.
        let mut extra: Vec<String> = Vec::new();
        if let Some(settings) = voice::hook_settings() {
            extra.push("--settings".into());
            extra.push(settings.to_string_lossy().to_string());
        }
        if self.cfg.voice_enabled {
            if let Some(append) = voice::append_prompt(crate::i18n::en()) {
                extra.push("--append-system-prompt-file".into());
                extra.push(append.to_string_lossy().to_string());
            }
        }
        let (prog, args) = if self.cfg.login_shell {
            let sh = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
            let mut line = format!("exec {} {} {}", self.cfg.claude_cmd, flag, sid);
            for e in &extra {
                line.push_str(&format!(" '{}'", e.replace('\'', "'\\''")));
            }
            if let Some(f) = &prompt_file {
                line.push_str(&format!(" \"$(cat '{}')\"", f.display()));
            }
            (sh, vec!["-lic".to_string(), line])
        } else {
            let mut a = vec![flag.to_string(), sid];
            a.extend(extra.iter().cloned());
            if let Some(pr) = prompt {
                a.push(pr);
            }
            (self.cfg.claude_cmd.clone(), a)
        };
        let mut env = vec![
            ("CLAUDE_CONFIG_DIR".to_string(), acct_dir.to_string_lossy().to_string()),
            ("TONYCODE_CHAT".to_string(), key.to_string()),
        ];
        env.extend(extra_env);
        let rt = self.rt.entry(key.to_string()).or_default();
        if !cwd.exists() {
            rt.err = Some(trf!("La carpeta no existe: {}", "Folder does not exist: {}", cwd.display()));
            return false;
        }
        match Term::open(key, &prog, &args, &cwd, &env, fresh, ctx.clone()) {
            Ok(t) => {
                let reattached = t.reattached;
                rt.term = Some(t);
                rt.hooked = None;
                rt.st = Some(if reattached { St::Idle } else { St::Running });
                rt.err = None;
                // Si ya existía (sigue viva en segundo plano) no se le manda de nuevo el prompt inicial.
                !reattached
            }
            Err(e) => {
                crate::log::log(format!("no pude iniciar la sesión {key}: {e}"));
                rt.err = Some(e);
                false
            }
        }
    }

    fn start_chat(&mut self, id: &str, ctx: &egui::Context) {
        self.start_chat_ex(id, false, ctx);
    }

    fn start_chat_ex(&mut self, id: &str, fresh: bool, ctx: &egui::Context) {
        let Some((p, c)) = self.cfg.find_chat(id) else { return };
        let cwd = Self::chat_cwd(p, c);
        if c.is_shell() {
            let sh = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
            let env = vec![("TONYCODE_CHAT".to_string(), id.to_string())];
            let rt = self.rt.entry(id.to_string()).or_default();
            match Term::open(id, &sh, &["-l".to_string()], &cwd, &env, fresh, ctx.clone()) {
                Ok(t) => {
                    rt.term = Some(t);
                    rt.st = Some(St::Idle);
                    rt.err = None;
                }
                Err(e) => rt.err = Some(e),
            }
            return;
        }
        let acct_dir = self.cfg.account_dir(&p.account);
        let sid = c.session_id.clone();
        let prompt = c.initial_prompt.clone();
        let had_prompt = prompt.is_some();
        if self.spawn_claude(id, cwd, acct_dir, sid, prompt, vec![], fresh, ctx) && had_prompt {
            for g in &mut self.cfg.groups {
                for p in &mut g.projects {
                    if let Some(c) = p.chats.iter_mut().find(|c| c.id == id) {
                        c.initial_prompt = None;
                    }
                }
            }
            self.cfg.save();
        }
    }

    fn start_bot(&mut self, id: &str, ctx: &egui::Context) {
        self.start_bot_ex(id, false, ctx);
    }

    fn start_bot_ex(&mut self, id: &str, fresh: bool, ctx: &egui::Context) {
        let Some(bot) = self.cfg.bot(id).cloned() else { return };
        match bots::prepare(&self.cfg, &bot) {
            Ok(dir) => {
                let acct = self.cfg.account_dir(&bot.account);
                self.spawn_claude(id, dir, acct, bot.session_id.clone(), None, vec![("TONYCODE_BOT".into(), bot.id.clone())], fresh, ctx);
            }
            Err(e) => self.rt.entry(id.to_string()).or_default().err = Some(trf!("No pude preparar la carpeta del bot: {e}", "Could not prepare the bot folder: {e}")),
        }
    }

    fn bot_event(&mut self, bot: &str, msg: String) {
        let v = self.bot_events.entry(bot.to_string()).or_default();
        let t = chrono_now();
        v.push(format!("{t} {msg}"));
        if v.len() > 30 {
            v.remove(0);
        }
    }

    /// Crea un chat en un proyecto (opcionalmente con worktree) y devuelve su id.
    fn create_chat(&mut self, path: &str, id: String, name: Option<String>, wt: bool, bot: Option<String>, prompt: Option<String>) -> Option<String> {
        let p = self.cfg.project(path)?;
        let n = p.chats.len() + 1;
        let pname = claude::sanitize(&p.name);
        let mut chat = ChatCfg {
            id: id.clone(),
            name: name.unwrap_or_else(|| format!("Chat {n}")),
            session_id: id.clone(),
            bot,
            initial_prompt: prompt,
            ..Default::default()
        };
        let root = config::expand(path);
        if wt {
            if git::is_repo(&root) {
                let slug = format!("chat-{n}-{}", &id[..4]);
                let wtp = config::app_dir().join("worktrees").join(&pname).join(&slug);
                let branch = format!("tonycode/{slug}");
                let _ = std::fs::create_dir_all(wtp.parent().unwrap());
                let wt_s = wtp.to_string_lossy().to_string();
                match git::run(&root, &["worktree", "add", "-b", &branch, &wt_s]) {
                    Ok(_) => {
                        chat.worktree = Some(config::short(&wtp));
                        chat.branch = Some(branch);
                    }
                    Err(e) => {
                    crate::log::log(format!("worktree: {e}"));
                    self.toast(trf!("Sin worktree: {e}", "No worktree: {e}"));
                },
                }
            } else {
                self.toast(tr("La carpeta no es un repo git: chat sin worktree", "Folder is not a git repo: chat without worktree"));
            }
        }
        self.cfg.project_mut(path)?.chats.push(chat);
        self.cfg.save();
        Some(id)
    }

    /// Lee las órdenes que dejan los bots en ~/.tonycode/inbox.
    fn process_inbox(&mut self, ctx: &egui::Context) {
        if self.last_inbox.elapsed() < Duration::from_millis(900) || self.cfg.bots.is_empty() {
            return;
        }
        self.last_inbox = Instant::now();
        let Ok(rd) = std::fs::read_dir(config::inbox_dir()) else { return };
        let mut files: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.extension().map(|e| e == "json").unwrap_or(false)).collect();
        files.sort();
        for f in files {
            let order = std::fs::read_to_string(&f).ok().and_then(|s| serde_json::from_str::<bots::Order>(&s).ok());
            let _ = std::fs::remove_file(&f);
            let Some(o) = order else { continue };
            let Some(bot) = self.cfg.bot(&o.bot).cloned() else { continue };
            match o.kind.as_str() {
                "delegate" => {
                    if !bot.allows(&o.project) {
                        self.bot_event(&bot.id, trf!("Rechazada: {} no está asignado a este bot", "Rejected: {} is not assigned to this bot", o.project));
                        continue;
                    }
                    let pname = self.cfg.project(&o.project).map(|p| p.name.clone()).unwrap_or_default();
                    match self.create_chat(&o.project, o.id.clone(), Some(o.title.clone()), bot.use_worktree, Some(bot.id.clone()), Some(o.text)) {
                        Some(id) => {
                            self.start_chat(&id, ctx);
                            self.bot_event(&bot.id, trf!("Delegada '{}' a {pname}", "Delegated '{}' to {pname}", o.title));
                            self.toast(trf!("{} delegó '{}' a {pname}", "{} delegated '{}' to {pname}", bot.name, o.title));
                        }
                        None => self.bot_event(&bot.id, trf!("No pude crear la tarea '{}'", "Could not create task '{}'", o.title)),
                    }
                }
                "send" => {
                    let owns = self.cfg.find_chat(&o.id).map(|(_, c)| c.bot.as_deref() == Some(bot.id.as_str())).unwrap_or(false);
                    if !owns {
                        self.bot_event(&bot.id, trf!("send rechazado: la tarea {} no es de este bot", "send rejected: task {} does not belong to this bot", &o.id[..8]));
                        continue;
                    }
                    let needs = self.rt.get(&o.id).map(|r| r.st() == St::Needs).unwrap_or(false);
                    if needs && !bot.allow_approve {
                        self.bot_event(&bot.id, trf!("Bloqueado: la tarea {} espera aprobación del usuario", "Blocked: task {} is waiting for user approval", &o.id[..8]));
                        continue;
                    }
                    if self.rt.get(&o.id).and_then(|r| r.term.as_ref()).is_none() {
                        self.start_chat(&o.id, ctx);
                    }
                    if let Some(t) = self.rt.get_mut(&o.id).and_then(|r| r.term.as_mut()) {
                        t.write(o.text.as_bytes());
                        self.pending_enter.push((o.id.clone(), Instant::now() + Duration::from_millis(250)));
                        self.bot_event(&bot.id, trf!("Mensaje enviado a {}", "Message sent to {}", &o.id[..8]));
                    }
                }
                _ => {}
            }
        }
    }

    /// Publica bots/<id>/status.json para que el bot vea sus tareas.
    fn write_bot_status(&mut self) {
        let now = Instant::now();
        let due: Vec<(String, Instant)> = self.pending_enter.iter().filter(|(_, t)| *t <= now).cloned().collect();
        self.pending_enter.retain(|(_, t)| *t > now);
        for (id, _) in due {
            if let Some(t) = self.rt.get_mut(&id).and_then(|r| r.term.as_mut()) {
                t.write(b"\r");
            }
        }
        if self.last_status.elapsed() < Duration::from_secs(2) || self.cfg.bots.is_empty() {
            return;
        }
        self.last_status = Instant::now();
        for bot in self.cfg.bots.clone() {
            if !bot.dir().exists() {
                continue;
            }
            let mut tasks = Vec::new();
            for g in &self.cfg.groups {
                for p in &g.projects {
                    for c in p.chats.iter().filter(|c| c.bot.as_deref() == Some(bot.id.as_str())) {
                        let cwd = Self::chat_cwd(p, c);
                        let rt = self.rt.entry(c.id.clone()).or_default();
                        let path = claude::session_path(&self.cfg.account_dir(&p.account), &cwd, &c.session_id);
                        rt.tracker.poll(&path);
                        let state = match rt.st() {
                            St::Running => "running",
                            St::Idle => "idle",
                            St::Needs => "needs",
                            St::Exited => "exited",
                            St::Off => "off",
                        };
                        let last_lines: Vec<String> = rt
                            .term
                            .as_ref()
                            .map(|t| t.screen_text())
                            .unwrap_or_default()
                            .lines()
                            .map(|l| l.trim_end().to_string())
                            .filter(|l| !l.trim().is_empty())
                            .collect();
                        let skip = last_lines.len().saturating_sub(40);
                        tasks.push(bots::TaskStatus {
                            id: c.id.clone(),
                            project: p.name.clone(),
                            title: c.name.clone(),
                            state: state.into(),
                            branch: c.branch.clone().unwrap_or_default(),
                            cwd: bots::cwd_string(&cwd),
                            agents_running: rt.tracker.running(),
                            last_lines: last_lines[skip..].to_vec(),
                        });
                    }
                }
            }
            let st = bots::Status {
                bot: bot.name.clone(),
                updated: chrono_now(),
                tasks,
                events: self.bot_events.get(&bot.id).cloned().unwrap_or_default(),
            };
            if let Ok(js) = serde_json::to_string_pretty(&st) {
                let path = bots::status_path(&bot.id);
                let tmp = path.with_extension("tmp");
                if std::fs::write(&tmp, js).is_ok() {
                    let _ = std::fs::rename(tmp, path);
                }
            }
        }
    }

    /// Revisa estados de todos los chats (barato: cada 400 ms).
    fn scan(&mut self, ctx: &egui::Context) {
        if self.last_scan.elapsed() < Duration::from_millis(400) {
            return;
        }
        self.last_scan = Instant::now();
        let focused = ctx.input(|i| i.viewport().focused).unwrap_or(true);
        let mut notes: Vec<(String, String, Option<String>, Option<PathBuf>)> = Vec::new();
        for (id, rt) in self.rt.iter_mut() {
            let Some(t) = &rt.term else { continue };
            if !t.is_alive() {
                rt.st = Some(St::Exited);
                continue;
            }
            let text = t.screen_text();
            let bell = t.take_bell();
            let needs = text.contains("Do you want")
                || text.contains("Would you like to proceed")
                || text.contains("❯ 1. Yes");
            let running = t.idle_secs() < 2.5;
            let new = match rt.hooked {
                // Con hooks: el estado viene de Claude; la pantalla solo corrige casos raros.
                Some((St::Running, _)) => {
                    if needs {
                        St::Needs
                    } else if t.idle_secs() > 30.0 {
                        St::Idle
                    } else {
                        St::Running
                    }
                }
                Some((St::Idle, _)) => {
                    if needs {
                        St::Needs
                    } else {
                        St::Idle
                    }
                }
                Some((St::Needs, at)) => {
                    if !needs && running && at.elapsed().as_secs() > 3 {
                        St::Running
                    } else {
                        St::Needs
                    }
                }
                _ => {
                    if needs {
                        St::Needs
                    } else if running {
                        St::Running
                    } else {
                        St::Idle
                    }
                }
            };
            let active = self.chat.as_deref() == Some(id.as_str()) || self.bot.as_deref() == Some(id.as_str());
            let old = rt.st();
            let name = self
                .cfg
                .find_chat(id)
                .map(|(_, c)| c.name.clone())
                .or_else(|| self.cfg.bot(id).map(|b| b.name.clone()))
                .unwrap_or_default();
            // Quién avisa: proyecto (o bot) con su ícono.
            let (owner, icon, dir) = match self.cfg.find_chat(id) {
                Some((p, _)) => (p.name.clone(), p.icon.clone(), Some(config::expand(&p.path))),
                None => match self.cfg.bot(id) {
                    Some(b) => (b.name.clone(), b.icon.clone(), None),
                    None => (String::new(), None, None),
                },
            };
            let shell = self.cfg.find_chat(id).map(|(_, c)| c.is_shell()).unwrap_or(false);
            if shell {
                // Una terminal normal no "termina" ni pide permiso: sin avisos.
                rt.st = Some(if running { St::Running } else { St::Idle });
                rt.review = false;
                continue;
            }
            if active && focused {
                rt.review = false;
            } else {
                if old == St::Running && new == St::Idle && t.started.elapsed().as_secs() > 8 {
                    rt.review = true;
                    notes.push((owner.clone(), trf!("Terminó: {name}", "Finished: {name}"), icon.clone(), dir.clone()));
                }
                if new == St::Needs && old != St::Needs {
                    notes.push((owner.clone(), trf!("Pide permiso: {name}", "Needs permission: {name}"), icon.clone(), dir.clone()));
                }
                if bell && new != St::Needs {
                    rt.review = true;
                }
            }
            rt.st = Some(new);
        }
        if self.cfg.notify && !focused {
            for (owner, msg, icon, dir) in notes {
                let image = match crate::icons::kind(icon.as_deref()) {
                    crate::icons::Kind::Image => icon.as_deref().map(config::expand),
                    crate::icons::Kind::Detect => dir.as_deref().and_then(|d| self.icons.detected(d)),
                    _ => None,
                };
                let badge = crate::icons::kind(icon.as_deref());
                let emoji = match &badge {
                    crate::icons::Kind::Robot(r) => crate::icons::emoji(&r.style),
                    _ => "",
                };
                notify_rich(&format!("{emoji}{}{owner}", if emoji.is_empty() { "" } else { " " }), &msg, image.as_deref());
            }
        }
        // sub agentes y rama del chat activo
        if let Some(id) = self.chat.clone() {
            if let Some((p, c)) = self.cfg.find_chat(&id) {
                let cwd = Self::chat_cwd(p, c);
                let path = claude::session_path(&self.cfg.account_dir(&p.account), &cwd, &c.session_id);
                let rt = self.rt.entry(id).or_default();
                if rt.last_poll.map(|t| t.elapsed().as_secs_f32() > 1.5).unwrap_or(true) {
                    rt.last_poll = Some(Instant::now());
                    rt.tracker.poll(&path);
                }
                if rt.branch_at.map(|t| t.elapsed().as_secs() > 5).unwrap_or(true) {
                    rt.branch_at = Some(Instant::now());
                    rt.branch = git::branch(&cwd);
                }
            }
        }
    }

    /// Carpeta "actual" para la terminal rápida: la del chat o bot que se ve, o la del proyecto.
    fn current_dir(&self) -> PathBuf {
        if let Some(b) = self.bot.as_ref().and_then(|b| self.cfg.bot(b)) {
            return b.dir();
        }
        if let Some((p, c)) = self.chat.as_ref().and_then(|c| self.cfg.find_chat(c)) {
            return Self::chat_cwd(p, c);
        }
        if let Some(p) = self.project.as_ref().and_then(|p| self.cfg.project(p)) {
            return config::expand(&p.path);
        }
        dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"))
    }

    fn toggle_quick(&mut self, ctx: &egui::Context) {
        self.quick_open = !self.quick_open;
        self.quick_focus = self.quick_open;
        if self.quick_open && self.quick.as_ref().map(|t| !t.is_alive()).unwrap_or(true) {
            self.start_quick(false, ctx);
        }
        if self.quick_open {
            ctx.memory_mut(|m| {
                if let Some(f) = m.focused() {
                    m.surrender_focus(f);
                }
            });
        }
    }

    fn start_quick(&mut self, fresh: bool, ctx: &egui::Context) {
        let sh = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
        let cwd = self.current_dir();
        match Term::open("tonycode-quick-terminal", &sh, &["-l".to_string()], &cwd, &[], fresh, ctx.clone()) {
            Ok(t) => self.quick = Some(t),
            Err(e) => {
                crate::log::log(format!("terminal rápida: {e}"));
                self.toast(trf!("No se pudo abrir la terminal: {e}", "Could not open the terminal: {e}"));
                self.quick_open = false;
            }
        }
    }

    fn quick_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let here = self.current_dir();
        let mut close = false;
        let mut restart = false;
        let mut cd = false;
        egui::TopBottomPanel::bottom("quick_terminal")
            .resizable(true)
            .default_height(240.0)
            .height_range(120.0..=900.0)
            .frame(Frame::new().fill(term::bg()).stroke(egui::Stroke::new(1.0_f32, LINE)))
            .show_inside(ui, |ui| {
                Frame::new().fill(HEAD).inner_margin(Margin::symmetric(10, 4)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let col = if self.quick_focus { TEXT } else { MUTED };
                        ui.label(RichText::new(tr("Terminal", "Terminal")).small().strong().color(col));
                        ui.label(RichText::new(tr("Ctrl+` o Cmd+J", "Ctrl+` or Cmd+J")).small().color(DIM));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.small_button("✕").on_hover_text(tr("Ocultar (sigue corriendo)", "Hide (keeps running)")).clicked() {
                                close = true;
                            }
                            if ui.small_button("↻").on_hover_text(tr("Reiniciar", "Restart")).clicked() {
                                restart = true;
                            }
                            if ui.small_button(tr("Ir a la carpeta actual", "Go to current folder")).on_hover_text(config::short(&here)).clicked() {
                                cd = true;
                            }
                        });
                    });
                });
                let quick = self.quick_focus;
                let owns = self.term_owns_keys(ctx) && quick;
                let input = if quick { std::mem::take(&mut self.term_input) } else { Vec::new() };
                let style = self.term_style();
                if let Some(t) = self.quick.as_mut().filter(|t| t.is_alive()) {
                    let r = t.ui(ui, &style, input, owns);
                    if owns {
                        let cur = t.last_cursor.unwrap_or(r.rect);
                        ctx.output_mut(|o| o.ime = Some(egui::output::IMEOutput { rect: r.rect, cursor_rect: cur }));
                    }
                    if r.clicked() {
                        self.quick_focus = true;
                        ctx.memory_mut(|m| {
                            if let Some(f) = m.focused() {
                                m.surrender_focus(f);
                            }
                        });
                    }
                } else {
                    ui.add_space(20.0);
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new(tr("La terminal se cerró.", "The terminal closed.")).color(MUTED));
                        if ui.button(tr("Abrir de nuevo", "Open again")).clicked() {
                            restart = true;
                        }
                    });
                }
            });
        if cd {
            if let Some(t) = self.quick.as_mut() {
                let p = here.to_string_lossy().replace('\'', "'\\''");
                t.write(format!("cd '{p}'\r").as_bytes());
            }
            self.quick_focus = true;
        }
        if restart {
            if let Some(t) = self.quick.as_mut() {
                t.kill();
            }
            self.start_quick(true, ctx);
            self.quick_focus = true;
        }
        if close {
            self.quick_open = false;
            self.quick_focus = false;
        }
    }

    /// El teclado va a la terminal si hay chat activo y ningún campo de texto tiene el foco.
    fn term_owns_keys(&self, ctx: &egui::Context) -> bool {
        (self.chat.is_some() || self.bot.is_some() || (self.quick_open && self.quick_focus))
            && !self.pal
            && self.new_bot.is_none()
            && self.rename.is_none()
            && !self.confirm_revert
            && self.new_group.is_none()
            && ctx.memory(|m| m.focused().is_none())
    }

    fn grab_term_input(&mut self, ctx: &egui::Context) {
        // Esc con la búsqueda abierta la cierra (no se manda a la terminal).
        if self.find.is_some() && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.find = None;
        }
        if !self.term_owns_keys(ctx) {
            return;
        }
        let taken: Vec<egui::Event> = ctx.input_mut(|i| {
            let mut keep = Vec::new();
            let mut take = Vec::new();
            for e in i.events.drain(..) {
                match &e {
                    egui::Event::Text(_) | egui::Event::Paste(_) | egui::Event::Ime(_) => take.push(e),
                    egui::Event::Copy => take.push(e),
                    #[cfg(not(target_os = "macos"))]
                    egui::Event::Cut => take.push(e),
                    egui::Event::Key { modifiers, .. } if !modifiers.mac_cmd => take.push(e),
                    _ => keep.push(e),
                }
            }
            i.events = keep;
            take
        });
        self.term_input = taken;
    }

    /// Busca actualizaciones ahora. Con `auto`, si hay cambios hace pull + install solo.
    fn check_updates(&mut self, ctx: &egui::Context, auto: bool) {
        use std::sync::atomic::Ordering;
        if self.upd_checking.load(Ordering::SeqCst) || self.upd_term.as_ref().map(|t| t.is_alive()).unwrap_or(false) {
            return;
        }
        self.upd_checking.store(true, Ordering::SeqCst);
        self.upd_auto = auto;
        let st = self.upd.clone();
        let flag = self.upd_checking.clone();
        let c2 = ctx.clone();
        std::thread::spawn(move || {
            let r = updater::check();
            if let Ok(mut s) = st.lock() {
                *s = r;
            }
            flag.store(false, Ordering::SeqCst);
            c2.request_repaint();
        });
        self.toast(tr("Buscando actualizaciones...", "Checking for updates..."));
    }

    fn start_update(&mut self, ctx: &egui::Context) {
        let (prog, args) = updater::update_command();
        match Term::spawn_local(&prog, &args, &updater::source_dir(), &[], ctx.clone()) {
            Ok(t) => {
                self.upd_term = Some(t);
                self.upd_open = true;
            }
            Err(e) => {
                    crate::log::log(format!("update: {e}"));
                    self.toast(trf!("No se pudo iniciar la actualización: {e}", "Could not start the update: {e}"));
                },
        }
    }

    /// Cuando termina una búsqueda manual, decide qué hacer.
    fn after_check(&mut self, ctx: &egui::Context) {
        use std::sync::atomic::Ordering;
        if !self.upd_auto || self.upd_checking.load(Ordering::SeqCst) {
            return;
        }
        self.upd_auto = false;
        let upd = self.upd.lock().map(|u| u.clone()).unwrap_or_default();
        match upd {
            Upd::Available(_) => self.start_update(ctx),
            Upd::UpToDate => self.toast(trf!("Ya tienes la última versión ({})", "You already have the latest version ({})", updater::short_commit())),
            Upd::NoRepo => self.toast(tr("Esta instalación no viene de un clon git: clona el repo en ~/tonycode y corre install.sh", "This install is not from a git clone: clone the repo into ~/tonycode and run install.sh")),
            Upd::Error(e) => {
                    crate::log::log(format!("check: {e}"));
                    self.toast(trf!("No se pudo buscar actualizaciones: {e}", "Could not check for updates: {e}"));
                },
            Upd::Unknown => {}
        }
    }


    fn say(&mut self, text: &str) {
        if let Some(mut c) = self.speaking.take() {
            let _ = c.kill();
        }
        self.speaking = voice::speak(text, &self.cfg.voice_name, self.cfg.voice_rate);
    }

    fn stop_speaking(&mut self) {
        if let Some(mut c) = self.speaking.take() {
            let _ = c.kill();
        }
    }

    fn is_speaking(&mut self) -> bool {
        match &mut self.speaking {
            Some(c) => match c.try_wait() {
                Ok(None) => true,
                _ => {
                    self.speaking = None;
                    false
                }
            },
            None => false,
        }
    }

    /// Eventos de los hooks de Claude (terminó / pide permiso).
    fn process_events(&mut self) {
        if self.last_events.elapsed() < Duration::from_millis(500) {
            return;
        }
        self.last_events = Instant::now();
        let Ok(rd) = std::fs::read_dir(voice::events_dir()) else { return };
        let mut files: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.extension().map(|e| e == "json").unwrap_or(false)).collect();
        files.sort_by_key(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok());
        for f in files {
            let ev = std::fs::read_to_string(&f).ok().and_then(|s| serde_json::from_str::<voice::HookEvent>(&s).ok());
            let _ = std::fs::remove_file(&f);
            let Some(ev) = ev else { continue };
            let name = self
                .cfg
                .find_chat(&ev.chat)
                .map(|(_, c)| c.name.clone())
                .or_else(|| self.cfg.bot(&ev.chat).map(|b| b.name.clone()))
                .unwrap_or_default();
            let active = self.chat.as_deref() == Some(ev.chat.as_str()) || self.bot.as_deref() == Some(ev.chat.as_str());
            if let Some(rt) = self.rt.get_mut(&ev.chat) {
                let st = match ev.event.as_str() {
                    "UserPromptSubmit" | "PostToolUse" => Some(St::Running),
                    "Stop" => Some(St::Idle),
                    "Notification" => Some(St::Needs),
                    _ => None,
                };
                if let Some(st) = st {
                    rt.hooked = Some((st, Instant::now()));
                }
            }
            match ev.event.as_str() {
                "Stop" => {
                    let summary = voice::spoken_summary(&ev.text);
                    let rt = self.rt.entry(ev.chat.clone()).or_default();
                    rt.last_summary = Some(summary.clone());
                    if !active {
                        rt.review = true;
                    }
                    if self.cfg.voice_enabled && !summary.is_empty() {
                        let t = if active { summary } else { trf!("{name}: {summary}", "{name}: {summary}") };
                        self.say(&t);
                    }
                }
                "Notification" => {
                    if self.cfg.voice_enabled {
                        let t = trf!("{name} necesita tu permiso", "{name} needs your permission");
                        self.say(&t);
                    }
                }
                _ => {}
            }
        }
    }

    fn term_style(&self) -> term::Style {
        term::Style {
            size: self.cfg.term_size.clamp(9.0, 24.0),
            line: self.cfg.term_line.clamp(1.0, 1.6),
            cursor: match self.cfg.term_cursor.as_str() {
                "block" => term::CursorKind::Block,
                "underline" => term::CursorKind::Underline,
                _ => term::CursorKind::Bar,
            },
        }
    }

    fn shortcuts(&mut self, ctx: &egui::Context, acts: &mut Vec<Act>) {
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::K)) {
            self.pal = !self.pal;
            self.pal_q.clear();
            self.pal_focus = true;
        }
        if self.gh_open && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.gh_open = false;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Period)) {
            acts.push(Act::StopVoice);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::S)) {
            self.save_editor();
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Equals) || i.consume_key(Modifiers::COMMAND, Key::Plus)) {
            acts.push(Act::SetTermSize(self.cfg.term_size + 1.0));
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Minus)) {
            acts.push(Act::SetTermSize(self.cfg.term_size - 1.0));
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::Backtick) || i.consume_key(Modifiers::COMMAND, Key::J)) {
            self.toggle_quick(ctx);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F)) {
            let key = self.active_key();
            match (&mut self.find, key) {
                (Some(f), Some(k)) if f.key == k => f.focus = true,
                (_, Some(k)) => self.find = Some(crate::find::Find::new(&k)),
                _ => {}
            }
        }
        // Cmd+1..9: n-ésimo chat del proyecto actual.
        let nums = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9];
        for (n, k) in nums.iter().enumerate() {
            if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, *k)) {
                let id = self.project.as_ref().and_then(|p| self.cfg.find_project(p)).and_then(|(g, i)| self.cfg.groups[g].projects[i].chats.get(n)).map(|c| c.id.clone());
                if let Some(id) = id {
                    acts.push(Act::SelectChat(id));
                }
            }
        }
        // Cmd+Shift+[ / ]: chat anterior / siguiente (de todos los proyectos).
        let cs = Modifiers::COMMAND | Modifiers::SHIFT;
        let prev = ctx.input_mut(|i| i.consume_key(cs, Key::OpenBracket) || i.consume_key(cs, Key::OpenCurlyBracket));
        let next = ctx.input_mut(|i| i.consume_key(cs, Key::CloseBracket) || i.consume_key(cs, Key::CloseCurlyBracket));
        if prev || next {
            let all: Vec<String> = self.cfg.groups.iter().flat_map(|g| g.projects.iter()).flat_map(|p| p.chats.iter().map(|c| c.id.clone())).collect();
            if !all.is_empty() {
                let cur = self.chat.as_ref().and_then(|c| all.iter().position(|x| x == c));
                let i = match cur {
                    Some(i) if next => (i + 1) % all.len(),
                    Some(i) => (i + all.len() - 1) % all.len(),
                    None => 0,
                };
                acts.push(Act::SelectChat(all[i].clone()));
            }
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::T)) {
            if let Some(p) = self.project.clone() {
                acts.push(Act::NewChat(p));
            }
        }
    }

    fn save_editor(&mut self) {
        if let Some(ed) = &mut self.editor {
            match std::fs::write(&ed.path, &ed.text) {
                Ok(_) => {
                    ed.dirty = false;
                    let n = ed.path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                    self.toast(trf!("Guardado {n}", "Saved {n}"));
                }
                Err(e) => self.toast(trf!("No se pudo guardar: {e}", "Could not save: {e}")),
            }
        }
    }

    /// Revisa o crea el PR de una rama en segundo plano.
    fn spawn_pr(&mut self, id: String, cwd: PathBuf, branch: String, create: bool, ctx: &egui::Context) {
        let rt = self.rt.entry(id.clone()).or_default();
        if rt.pr_busy {
            return;
        }
        rt.pr_busy = true;
        rt.pr_at = Some(Instant::now());
        let bg = self.bg.clone();
        let c2 = ctx.clone();
        std::thread::spawn(move || {
            let mut msg = None;
            if create {
                let cmd = format!("git push -u origin {b} && gh pr create --fill --head {b}", b = git::q(&branch));
                match git::sh(&cwd, &cmd) {
                    Ok(_) => msg = Some(tr("PR creado", "PR created").to_string()),
                    Err(e) => {
                        crate::log::log(format!("crear PR {branch}: {e}"));
                        msg = Some(trf!("No se pudo crear el PR: {e}", "Could not create the PR: {e}"));
                    }
                }
            }
            let pr = git::pr_status(&cwd, &branch);
            if let Ok(mut v) = bg.lock() {
                v.push((id, pr, msg));
            }
            c2.request_repaint();
        });
    }

    /// Estado del PR del chat activo cada 2 minutos.
    fn pr_poll(&mut self, ctx: &egui::Context) {
        let Some(id) = self.chat.clone() else { return };
        let Some((_, c)) = self.cfg.find_chat(&id) else { return };
        if c.branch.is_none() {
            return;
        }
        let due = self.rt.get(&id).and_then(|r| r.pr_at).map(|t| t.elapsed().as_secs() > 120).unwrap_or(true);
        if due {
            self.apply(Act::CheckPr(id), ctx);
        }
    }

    fn drain_bg(&mut self) {
        let items: Vec<_> = self.bg.lock().map(|mut v| std::mem::take(&mut *v)).unwrap_or_default();
        for (id, pr, msg) in items {
            let rt = self.rt.entry(id).or_default();
            rt.pr_busy = false;
            rt.pr = pr;
            if let Some(m) = msg {
                self.toast(m);
            }
        }
    }

    /// Texto para pegar en un reporte de bug: versión, sistema, daemon, sesiones y el final del log.
    fn diagnostics(&self) -> String {
        let os = std::process::Command::new("sw_vers")
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().collect::<Vec<_>>().join(" "))
            .unwrap_or_else(|_| std::env::consts::OS.to_string());
        let daemon = match crate::daemon::hello() {
            Some(h) => format!("{} proto {} ({} sesiones)", h.version, h.proto, h.sessions),
            None => "no corre".into(),
        };
        let chats: usize = self.cfg.groups.iter().flat_map(|g| g.projects.iter()).map(|p| p.chats.len()).sum();
        let live = self.rt.values().filter(|r| r.term.as_ref().map(|t| t.is_alive()).unwrap_or(false)).count();
        format!(
            "tonycode {} ({})\nsistema: {os} {}\ndaemon: {daemon}\nproyectos: {} · chats: {chats} · bots: {} · sesiones vivas: {live}\nvoz: {} · idioma: {}\n\n--- log ---\n{}",
            env!("CARGO_PKG_VERSION"),
            updater::BUILT_COMMIT,
            std::env::consts::ARCH,
            self.cfg.groups.iter().map(|g| g.projects.len()).sum::<usize>(),
            self.cfg.bots.len(),
            self.cfg.voice_enabled,
            self.cfg.lang,
            crate::log::tail(80)
        )
    }

    /// Historial (.jsonl) de la sesión de Claude de un chat o bot. None para un Shell.
    fn transcript_path(&self, key: &str) -> Option<PathBuf> {
        if let Some((p, c)) = self.cfg.find_chat(key) {
            if c.is_shell() {
                return None;
            }
            let cwd = Self::chat_cwd(p, c);
            return Some(crate::find::transcript(&self.cfg.account_dir(&p.account), &cwd, &c.session_id));
        }
        let b = self.cfg.bots.iter().find(|b| b.id == key)?;
        Some(crate::find::transcript(&self.cfg.account_dir(&b.account), &b.dir(), &b.session_id))
    }

    /// Chat o bot que se está viendo.
    fn active_key(&self) -> Option<String> {
        self.bot.clone().or_else(|| self.chat.clone())
    }

    fn apply(&mut self, act: Act, ctx: &egui::Context) {
        match act {
            Act::SelectProject(path) => {
                self.project = Some(path.clone());
                let first = self.cfg.project(&path).and_then(|p| p.chats.first().map(|c| c.id.clone()));
                match first {
                    Some(id) => self.apply(Act::SelectChat(id), ctx),
                    None => {
                        let keep = self.new_wt;
                        self.new_wt = false;
                        self.apply(Act::NewChat(path), ctx);
                        self.new_wt = keep;
                    }
                }
            }
            Act::SelectChat(id) => {
                let Some((p, _)) = self.cfg.find_chat(&id) else { return };
                let ppath = p.path.clone();
                if self.chat.as_deref() != Some(&id) {
                    self.browse = None;
                    self.dir_cache = None;
                    self.diff = None;
                    if self.diff_open {
                        self.chat = Some(id.clone());
                        self.apply(Act::RefreshDiff, ctx);
                    }
                }
                self.project = Some(ppath);
                self.chat = Some(id.clone());
                self.bot = None;
                self.want_focus = true;
                if self.cfg.last_chat.as_deref() != Some(&id) {
                    self.cfg.last_chat = Some(id.clone());
                    self.cfg.save();
                }
                let rt = self.rt.entry(id.clone()).or_default();
                rt.review = false;
                if rt.term.is_none() && rt.st() != St::Exited && rt.err.is_none() {
                    self.start_chat(&id, ctx);
                }
            }
            Act::CreatePr(id) => {
                let Some((p, c)) = self.cfg.find_chat(&id) else { return };
                let (Some(branch), cwd) = (c.branch.clone(), Self::chat_cwd(p, c)) else {
                    self.toast(tr("Este chat no tiene rama propia", "This chat has no branch of its own"));
                    return;
                };
                self.spawn_pr(id, cwd, branch, true, ctx);
                self.toast(tr("Subiendo la rama y creando el PR...", "Pushing the branch and creating the PR..."));
            }
            Act::CheckPr(id) => {
                let Some((p, c)) = self.cfg.find_chat(&id) else { return };
                if let Some(branch) = c.branch.clone() {
                    let cwd = Self::chat_cwd(p, c);
                    self.spawn_pr(id, cwd, branch, false, ctx);
                }
            }
            Act::OpenPr(id) => {
                if let Some(pr) = self.rt.get(&id).and_then(|r| r.pr.clone()) {
                    term::open_url(&pr.url);
                }
            }
            Act::Cleanup(id) => self.cleanup = Some(id),
            Act::ConfirmCleanup(id) => {
                let Some((p, c)) = self.cfg.find_chat(&id) else { return };
                let (root, wt, branch) = (PathBuf::from(config::expand(&p.path)), c.worktree.clone(), c.branch.clone());
                if let Some(mut rt) = self.rt.remove(&id) {
                    if let Some(t) = rt.term.as_mut() {
                        t.kill();
                    }
                }
                let mut errs = Vec::new();
                if let Some(w) = &wt {
                    let w = config::expand(w);
                    if let Err(e) = git::run(&root, &["worktree", "remove", "--force", &w.to_string_lossy()]) {
                        errs.push(e);
                    }
                    let _ = git::run(&root, &["worktree", "prune"]);
                }
                if let Some(b) = &branch {
                    if let Err(e) = git::run(&root, &["branch", "-D", b]) {
                        errs.push(e);
                    }
                }
                for g in &mut self.cfg.groups {
                    for p in &mut g.projects {
                        p.chats.retain(|c| c.id != id);
                    }
                }
                if self.chat.as_deref() == Some(&id) {
                    self.chat = None;
                }
                self.cfg.save();
                if errs.is_empty() {
                    self.toast(tr("Worktree y rama eliminados", "Worktree and branch removed"));
                } else {
                    let e = errs.join(" / ");
                    crate::log::log(format!("limpieza de worktree: {e}"));
                    self.toast(trf!("Limpieza con errores: {e}", "Cleanup had errors: {e}"));
                }
            }
            Act::ToggleInbox => {
                self.cfg.inbox_collapsed = !self.cfg.inbox_collapsed;
                self.cfg.save();
            }
            Act::ToggleBots => {
                self.cfg.bots_collapsed = !self.cfg.bots_collapsed;
                self.cfg.save();
            }
            Act::SetBotExpanded(id, v) => {
                if let Some(b) = self.cfg.bots.iter_mut().find(|b| b.id == id) {
                    b.expanded = Some(v);
                }
                self.cfg.save();
            }
            Act::OpenIconPicker(t) => {
                let (cur, name) = match &t {
                    IconTarget::Project(p) => {
                        let pr = self.cfg.find_project(p).map(|(g, i)| &self.cfg.groups[g].projects[i]);
                        (pr.and_then(|p| p.icon.clone()), pr.map(|p| p.name.clone()).unwrap_or_default())
                    }
                    IconTarget::Bot(id) => {
                        let b = self.cfg.bots.iter().find(|b| &b.id == id);
                        (b.and_then(|b| b.icon.clone()), b.map(|b| b.name.clone()).unwrap_or_default())
                    }
                };
                let robot = cur.as_deref().and_then(crate::icons::parse_robot).unwrap_or(crate::icons::Robot {
                    style: "good".into(),
                    color: 0,
                    initials: initials(&name),
                });
                self.icon_pick = Some((t, robot));
            }
            Act::PickIconFile(t) => {
                if let Some(f) = rfd::FileDialog::new()
                    .set_title(tr("Elige una imagen (png, ico, jpg, webp)", "Choose an image (png, ico, jpg, webp)"))
                    .add_filter("Imagen", &["png", "ico", "jpg", "jpeg", "webp", "gif"])
                    .pick_file()
                {
                    let path = config::short(&f);
                    self.apply(Act::SetIcon(t, Some(path)), ctx);
                }
            }
            Act::SetIcon(t, v) => {
                match &t {
                    IconTarget::Project(p) => {
                        if let Some(p) = self.cfg.project_mut(p) {
                            p.icon = v;
                        }
                    }
                    IconTarget::Bot(id) => {
                        if let Some(b) = self.cfg.bots.iter_mut().find(|b| &b.id == id) {
                            b.icon = v;
                        }
                    }
                }
                self.icons.reset();
                self.icon_pick = None;
                self.cfg.save();
            }
            Act::NewShell(path) => {
                let id = uuid::Uuid::new_v4().to_string();
                if let Some(id) = self.create_chat(&path, id, Some("Shell".into()), false, None, None) {
                    if let Some(p) = self.cfg.project_mut(&path) {
                        if let Some(c) = p.chats.iter_mut().find(|c| c.id == id) {
                            c.kind = Some("shell".into());
                        }
                    }
                    self.cfg.save();
                    self.apply(Act::SelectChat(id), ctx);
                }
            }
            Act::NewChat(path) => {
                let id = uuid::Uuid::new_v4().to_string();
                if let Some(id) = self.create_chat(&path, id, None, self.new_wt, None, None) {
                    self.apply(Act::SelectChat(id), ctx);
                }
            }
            Act::Move(gi, pi, d) => {
                let len = self.cfg.groups[gi].projects.len() as i32;
                let j = pi as i32 + d;
                if j >= 0 && j < len {
                    self.cfg.groups[gi].projects.swap(pi, j as usize);
                    self.cfg.save();
                }
            }
            Act::MoveToGroup(path, gj) => {
                if let Some((gi, pi)) = self.cfg.find_project(&path) {
                    let p = self.cfg.groups[gi].projects.remove(pi);
                    self.cfg.groups[gj].projects.push(p);
                    self.cfg.save();
                }
            }
            Act::RemoveProject(path) => {
                if let Some((gi, pi)) = self.cfg.find_project(&path) {
                    let p = self.cfg.groups[gi].projects.remove(pi);
                    for c in &p.chats {
                        if let Some(mut rt) = self.rt.remove(&c.id) {
                            if let Some(t) = rt.term.as_mut() {
                                t.kill();
                            }
                        }
                        if self.chat.as_deref() == Some(&c.id) {
                            self.chat = None;
                        }
                    }
                    if self.project.as_deref() == Some(&path) {
                        self.project = None;
                    }
                    self.cfg.save();
                }
            }
            Act::AddProject(gi) => {
                if let Some(dir) = rfd::FileDialog::new().set_title(tr("Elige la carpeta del proyecto", "Choose the project folder")).pick_folder() {
                    let path = config::short(&dir);
                    if self.cfg.find_project(&path).is_some() {
                        self.toast(tr("Ese proyecto ya está agregado", "That project is already added"));
                        return;
                    }
                    let name = dir.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or(path.clone());
                    if self.cfg.groups.is_empty() {
                        self.cfg.groups.push(config::Group { name: "Proyectos".into(), projects: vec![] });
                    }
                    let gi = gi.min(self.cfg.groups.len() - 1);
                    self.cfg.groups[gi].projects.push(Project {
                        name,
                        path: path.clone(),
                        account: self.cfg.default_account.clone(),
                        gh: None,
                        icon: None,
                        expanded: None,
                        chats: vec![],
                    });
                    self.cfg.save();
                    self.project = Some(path);
                }
            }
            Act::AddGroup(name) => {
                if !name.trim().is_empty() {
                    self.cfg.groups.push(config::Group { name: name.trim().into(), projects: vec![] });
                    self.cfg.save();
                }
            }
            Act::DeleteGroup(gi) => {
                if self.cfg.groups.get(gi).map(|g| g.projects.is_empty()).unwrap_or(false) {
                    self.cfg.groups.remove(gi);
                    self.cfg.save();
                }
            }
            Act::SetAccount(path, a) => {
                if let Some(p) = self.cfg.project_mut(&path) {
                    if p.account != a {
                        p.account = a.clone();
                        self.cfg.save();
                        self.toast(trf!("Los chats usarán claude-{a}. Reinicia el chat para aplicarlo.", "Chats will use claude-{a}. Restart the chat to apply it."));
                    }
                }
            }
            Act::SetDefault(a) => {
                self.cfg.default_account = a;
                self.cfg.save();
            }
            Act::Restart(id) => {
                if let Some(rt) = self.rt.get_mut(&id) {
                    if let Some(t) = rt.term.as_mut() {
                        if !t.is_daemon() {
                            t.kill();
                        }
                    }
                    rt.term = None;
                    rt.err = None;
                    rt.st = None;
                }
                self.start_chat_ex(&id, true, ctx);
                self.want_focus = true;
            }
            Act::Stop(id) => {
                if let Some(rt) = self.rt.get_mut(&id) {
                    if let Some(t) = rt.term.as_mut() {
                        t.kill();
                    }
                    rt.term = None;
                    rt.st = Some(St::Off);
                }
            }
            Act::DeleteChat(id) => {
                if let Some(mut rt) = self.rt.remove(&id) {
                    if let Some(t) = rt.term.as_mut() {
                        t.kill();
                    }
                }
                let mut wt = None;
                for g in &mut self.cfg.groups {
                    for p in &mut g.projects {
                        if let Some(i) = p.chats.iter().position(|c| c.id == id) {
                            wt = p.chats.remove(i).worktree;
                        }
                    }
                }
                if self.chat.as_deref() == Some(&id) {
                    self.chat = None;
                }
                self.cfg.save();
                if let Some(w) = wt {
                    self.toast(trf!("Chat eliminado. El worktree sigue en {w}", "Chat deleted. The worktree is still at {w}"));
                }
            }
            Act::Rename(id, name) => {
                for g in &mut self.cfg.groups {
                    for p in &mut g.projects {
                        if let Some(c) = p.chats.iter_mut().find(|c| c.id == id) {
                            c.name = name.clone();
                        }
                    }
                }
                self.cfg.save();
            }
            Act::SetGh(alias) => {
                self.cfg.gh_active = Some(alias.clone());
                let host = self.gh_hosts.iter().find(|h| h.alias == alias).cloned();
                let mut applied = String::new();
                if let Some(path) = self.project.clone() {
                    if let Some(p) = self.cfg.project_mut(&path) {
                        p.gh = Some(alias.clone());
                    }
                    let root = config::expand(&path);
                    if let (Some(h), true) = (&host, git::is_repo(&root)) {
                        if !h.key.is_empty() {
                            let key = config::expand(&h.key);
                            let cmd = format!("ssh -i {} -o IdentitiesOnly=yes", key.display());
                            let _ = git::run(&root, &["config", "core.sshCommand", &cmd]);
                        }
                        if let Some(id) = self.cfg.gh_identities.iter().find(|i| i.host == alias).cloned() {
                            if let Some(u) = id.user {
                                let _ = git::run(&root, &["config", "user.name", &u]);
                            }
                            if let Some(e) = id.email {
                                let _ = git::run(&root, &["config", "user.email", &e]);
                            }
                        }
                        applied = format!(" y aplicada en {}", path);
                    }
                }
                self.cfg.save();
                let label = host.map(|h| h.label()).unwrap_or(alias);
                self.toast(format!("GitHub: {label} activa{applied}"));
            }
            Act::OpenLink(path) => {
                self.files = true;
                self.apply(Act::OpenFile(path), ctx);
            }
            Act::OpenFile(path) => {
                if self.editor.as_ref().map(|e| e.dirty).unwrap_or(false) {
                    self.toast(tr("Guarda (Cmd+S) o descarta el archivo actual primero", "Save (Cmd+S) or discard the current file first"));
                    return;
                }
                match std::fs::metadata(&path) {
                    Ok(m) if m.len() > 2_000_000 => self.toast(tr("Archivo muy grande para el editor", "File too large for the editor")),
                    _ => match std::fs::read_to_string(&path) {
                        Ok(text) => self.editor = Some(Editor { path, text, dirty: false }),
                        Err(_) => self.toast(tr("No es un archivo de texto", "Not a text file")),
                    },
                }
            }
            Act::RefreshDiff => {
                let Some(cwd) = self.active_cwd() else { return };
                let status: Vec<String> = git::run(&cwd, &["status", "--porcelain"])
                    .unwrap_or_default()
                    .lines()
                    .map(|s| s.to_string())
                    .collect();
                let raw = git::run(&cwd, &["diff", "HEAD"]).or_else(|_| git::run(&cwd, &["diff"])).unwrap_or_default();
                let lines = raw
                    .lines()
                    .take(5000)
                    .map(|l| {
                        let c = if l.starts_with("diff --git") {
                            TEXT
                        } else if l.starts_with("+++") || l.starts_with("---") || l.starts_with("index ") {
                            DIM
                        } else if l.starts_with('+') {
                            Color32::from_rgb(0xA6, 0xE3, 0xB8)
                        } else if l.starts_with('-') {
                            Color32::from_rgb(0xF4, 0xA3, 0xAA)
                        } else if l.starts_with("@@") {
                            Color32::from_rgb(0x6E, 0x8B, 0xC4)
                        } else {
                            Color32::from_gray(150)
                        };
                        (c, l.to_string())
                    })
                    .collect();
                self.diff = Some(DiffView { status, lines });
            }
            Act::Commit => {
                let Some(cwd) = self.active_cwd() else { return };
                let msg = self.commit_msg.trim().to_string();
                let r = git::run(&cwd, &["add", "-A"]).and_then(|_| git::run(&cwd, &["commit", "-m", &msg]));
                match r {
                    Ok(_) => {
                        self.commit_msg.clear();
                        self.toast(tr("Commit creado", "Commit created"));
                    }
                    Err(e) => {
                    crate::log::log(format!("commit: {e}"));
                    self.toast(trf!("Commit falló: {e}", "Commit failed: {e}"));
                },
                }
                self.apply(Act::RefreshDiff, ctx);
            }
            Act::SetTheme(t) => {
                term::set_theme(&t);
                self.cfg.term_theme = t;
                self.cfg.save();
            }
            Act::SetFont(f) => {
                self.font_name = setup_fonts(ctx, &f);
                self.cfg.term_font = f;
                self.cfg.save();
            }
            Act::SetTermSize(v) => {
                self.cfg.term_size = v.clamp(9.0, 24.0);
                self.cfg.save();
            }
            Act::SetTermLine(v) => {
                self.cfg.term_line = v.clamp(1.0, 1.6);
                self.cfg.save();
            }
            Act::SetCursor(c) => {
                self.cfg.term_cursor = c;
                self.cfg.save();
            }
            Act::PasteImage(key) => {
                // Claude Code toma la imagen del portapapeles cuando recibe Ctrl+V.
                if let Some(t) = self.rt.get_mut(&key).and_then(|r| r.term.as_mut()) {
                    t.write(&[0x16]);
                    self.want_focus = true;
                }
            }
            Act::SetExpanded(path, v) => {
                if let Some(p) = self.cfg.project_mut(&path) {
                    p.expanded = v;
                    self.cfg.save();
                }
            }
            Act::ExpandAll(v) => {
                for g in &mut self.cfg.groups {
                    for p in &mut g.projects {
                        p.expanded = v;
                    }
                }
                self.cfg.save();
            }
            Act::ToggleVoice => {
                self.cfg.voice_enabled = !self.cfg.voice_enabled;
                self.cfg.save();
                if self.cfg.voice_enabled {
                    self.toast(tr(
                        "Modo voz activado. Reinicia los chats abiertos (↻) para que lo tomen.",
                        "Voice mode on. Restart open chats (↻) so they pick it up.",
                    ));
                } else {
                    self.stop_speaking();
                }
            }
            Act::SetVoice(v) => {
                self.cfg.voice_name = v;
                self.cfg.save();
                self.say(tr("Hola, así sueno.", "Hi, this is how I sound."));
            }
            Act::SetVoiceRate(r) => {
                self.cfg.voice_rate = r;
                self.cfg.save();
            }
            Act::TestVoice => {
                self.say(tr("Listo. Arreglé el bug de agencias y los tests pasan.", "Done. I fixed the agencies bug and the tests pass."));
            }
            Act::Replay(id) => {
                if let Some(s) = self.rt.get(&id).and_then(|r| r.last_summary.clone()) {
                    self.say(&s);
                }
            }
            Act::StopVoice => self.stop_speaking(),
            Act::SetLang(l) => {
                crate::i18n::set_lang(&l);
                self.cfg.lang = l;
                self.cfg.save();
            }
            Act::SelectBot(id) => {
                self.bot = Some(id.clone());
                self.chat = None;
                self.files = false;
                self.diff_open = false;
                self.want_focus = true;
                let rt = self.rt.entry(id.clone()).or_default();
                rt.review = false;
                if rt.term.is_none() && rt.st() != St::Exited && rt.err.is_none() {
                    self.start_bot(&id, ctx);
                }
            }
            Act::EditBot(id) => {
                if let Some(b) = self.cfg.bots.iter().find(|b| b.id == id) {
                    self.new_bot = Some(NewBot {
                        editing: Some(id.clone()),
                        name: b.name.clone(),
                        account: b.account.clone(),
                        projects: b.projects.clone(),
                        worktree: b.use_worktree,
                        approve: b.allow_approve,
                    });
                }
            }
            Act::CreateBot => {
                let Some(nb) = self.new_bot.take() else { return };
                if let Some(id) = nb.editing.clone() {
                    let Some(b) = self.cfg.bots.iter_mut().find(|b| b.id == id) else { return };
                    let account_changed = b.account != nb.account;
                    if !nb.name.trim().is_empty() {
                        b.name = nb.name.trim().into();
                    }
                    b.account = nb.account;
                    b.projects = nb.projects;
                    b.use_worktree = nb.worktree;
                    b.allow_approve = nb.approve;
                    let bot = b.clone();
                    self.cfg.save();
                    // Reescribe su CLAUDE.md con la lista nueva. `./tc projects` y `./tc delegate`
                    // leen la configuración en el momento, así que el cambio aplica ya.
                    if let Err(e) = bots::prepare(&self.cfg, &bot) {
                        crate::log::log(format!("editar bot: {e}"));
                    }
                    let n = self.cfg.bot_projects(&bot).len();
                    self.toast(if account_changed {
                        trf!("Bot actualizado ({n} proyectos). Reinícialo para usar la cuenta nueva.", "Bot updated ({n} projects). Restart it to use the new account.")
                    } else {
                        trf!("Bot actualizado: ya puede delegar a {n} proyectos.", "Bot updated: it can now delegate to {n} projects.")
                    });
                    return;
                }
                let id = uuid::Uuid::new_v4().to_string();
                self.cfg.bots.push(config::Bot {
                    id: id.clone(),
                    name: if nb.name.trim().is_empty() { "Lead Bot".into() } else { nb.name.trim().into() },
                    account: nb.account,
                    session_id: id.clone(),
                    projects: nb.projects,
                    use_worktree: nb.worktree,
                    allow_approve: nb.approve,
                    expanded: None,
                    icon: None,
                });
                self.cfg.save();
                self.apply(Act::SelectBot(id), ctx);
            }
            Act::SetBotAccount(id, a) => {
                if let Some(b) = self.cfg.bots.iter_mut().find(|b| b.id == id) {
                    if b.account != a {
                        b.account = a.clone();
                        self.cfg.save();
                        self.toast(trf!("El bot usará claude-{a}. Reinícialo para aplicarlo.", "The bot will use claude-{a}. Restart it to apply."));
                    }
                }
            }
            Act::ToggleBotApprove(id) => {
                if let Some(b) = self.cfg.bots.iter_mut().find(|b| b.id == id) {
                    b.allow_approve = !b.allow_approve;
                    let on = b.allow_approve;
                    self.cfg.save();
                    self.toast(if on { tr("El bot puede responder prompts de permiso (reinícialo)", "The bot can answer permission prompts (restart it)") } else { tr("El bot ya no puede aprobar permisos (reinícialo)", "The bot can no longer approve permissions (restart it)") });
                }
            }
            Act::RestartBot(id) => {
                if let Some(rt) = self.rt.get_mut(&id) {
                    if let Some(t) = rt.term.as_mut() {
                        if !t.is_daemon() {
                            t.kill();
                        }
                    }
                    rt.term = None;
                    rt.err = None;
                    rt.st = None;
                }
                self.start_bot_ex(&id, true, ctx);
                self.want_focus = true;
            }
            Act::DeleteBot(id) => {
                if let Some(mut rt) = self.rt.remove(&id) {
                    if let Some(t) = rt.term.as_mut() {
                        t.kill();
                    }
                }
                self.cfg.bots.retain(|b| b.id != id);
                if self.bot.as_deref() == Some(&id) {
                    self.bot = None;
                }
                self.cfg.save();
                self.toast(tr("Bot eliminado (sus tareas siguen en cada proyecto)", "Bot deleted (its tasks remain in each project)"));
            }
            Act::Revert => {
                let Some(cwd) = self.active_cwd() else { return };
                match git::run(&cwd, &["restore", "--staged", "--worktree", "."]) {
                    Ok(_) => self.toast(tr("Cambios revertidos (los archivos nuevos sin seguimiento se conservan)", "Changes reverted (new untracked files are kept)")),
                    Err(e) => {
                    crate::log::log(format!("revert: {e}"));
                    self.toast(trf!("No se pudo revertir: {e}", "Could not revert: {e}"));
                },
                }
                self.apply(Act::RefreshDiff, ctx);
            }
        }
    }

    // ---------- UI ----------

    fn top_bar(&mut self, ctx: &egui::Context, acts: &mut Vec<Act>) {
        egui::TopBottomPanel::top("top")
            .exact_height(40.0)
            .frame(Frame::new().fill(PANEL).inner_margin(Margin::symmetric(12, 6)).stroke(egui::Stroke::new(1.0_f32, LINE)))
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.menu_button(RichText::new("tonycode ▾").strong().color(TEXT), |ui| {
                        ui.set_min_width(220.0);
                        let checking = self.upd_checking.load(std::sync::atomic::Ordering::SeqCst);
                        let busy = checking || self.upd_term.as_ref().map(|t| t.is_alive()).unwrap_or(false);
                        let label = if busy { tr("Actualizando...", "Updating...") } else { tr("Buscar actualización", "Check for updates") };
                        if ui.add_enabled(!busy, egui::Button::new(label)).clicked() {
                            self.check_updates(ctx, true);
                            ui.close_menu();
                        }
                        ui.menu_button(tr("Diagnóstico", "Diagnostics"), |ui| {
                            ui.set_min_width(220.0);
                            if ui.button(tr("Copiar diagnóstico", "Copy diagnostics")).clicked() {
                                ctx.copy_text(self.diagnostics());
                                self.toast(tr("Diagnóstico copiado al portapapeles", "Diagnostics copied to clipboard"));
                                ui.close_menu();
                            }
                            if ui.button(tr("Abrir carpeta de logs", "Open logs folder")).clicked() {
                                term::open_url(&crate::log::dir().to_string_lossy());
                                ui.close_menu();
                            }
                        });
                        ui.separator();
                        ui.menu_button(tr("Terminal", "Terminal"), |ui| {
                            ui.set_min_width(240.0);
                            ui.label(RichText::new(tr("Tema", "Theme")).small().color(MUTED));
                            for t in term::THEMES {
                                let on = self.cfg.term_theme == t.name;
                                ui.horizontal(|ui| {
                                    let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                                    ui.painter().rect_filled(r, 3.0, Color32::from_rgb((t.bg >> 16) as u8, (t.bg >> 8) as u8, t.bg as u8));
                                    for (i, c) in [t.ansi[1], t.ansi[2], t.ansi[4]].iter().enumerate() {
                                        let cr = egui::Rect::from_min_size(r.min + vec2(2.0 + i as f32 * 4.0, 5.0), vec2(3.0, 4.0));
                                        ui.painter().rect_filled(cr, 0.0, Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, *c as u8));
                                    }
                                    if ui.selectable_label(on, t.name).clicked() {
                                        acts.push(Act::SetTheme(t.name.to_string()));
                                    }
                                });
                            }
                            ui.separator();
                            ui.label(RichText::new(trf!("Fuente: {}", "Font: {}", self.font_name)).small().color(MUTED));
                            if ui.selectable_label(self.cfg.term_font == "auto", tr("Automática (la mejor instalada)", "Automatic (best installed)")).clicked() {
                                acts.push(Act::SetFont("auto".into()));
                            }
                            for f in self.fonts_avail.clone() {
                                if ui.selectable_label(self.cfg.term_font == f, f).clicked() {
                                    acts.push(Act::SetFont(f.to_string()));
                                }
                            }
                            ui.separator();
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(tr("Tamaño", "Size")).small().color(MUTED));
                                if ui.small_button("−").clicked() {
                                    acts.push(Act::SetTermSize(self.cfg.term_size - 1.0));
                                }
                                ui.label(format!("{:.0}", self.cfg.term_size));
                                if ui.small_button("+").clicked() {
                                    acts.push(Act::SetTermSize(self.cfg.term_size + 1.0));
                                }
                            });
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(tr("Interlineado", "Line height")).small().color(MUTED));
                                for (v, l) in [(1.0_f32, "1.0"), (1.15, "1.15"), (1.3, "1.3")] {
                                    if ui.selectable_label((self.cfg.term_line - v).abs() < 0.01, l).clicked() {
                                        acts.push(Act::SetTermLine(v));
                                    }
                                }
                            });
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(tr("Cursor", "Cursor")).small().color(MUTED));
                                for (k, l) in [("bar", tr("Barra", "Bar")), ("block", tr("Bloque", "Block")), ("underline", tr("Subrayado", "Underline"))] {
                                    if ui.selectable_label(self.cfg.term_cursor == k, l).clicked() {
                                        acts.push(Act::SetCursor(k.into()));
                                    }
                                }
                            });
                        });
                        ui.menu_button(tr("Voz", "Voice"), |ui| {
                            ui.set_min_width(280.0);
                            let mut on = self.cfg.voice_enabled;
                            if ui.checkbox(&mut on, tr("Leer un resumen cuando Claude termine", "Read a summary when Claude finishes")).changed() {
                                acts.push(Act::ToggleVoice);
                            }
                            ui.separator();
                            let lang = if crate::i18n::en() { "en" } else { "es" };
                            if self.voices_cache.as_ref().map(|(l, _)| l != lang).unwrap_or(true) {
                                self.voices_cache = Some((lang.to_string(), voice::voices(lang)));
                            }
                            ui.label(RichText::new(tr("Voz del sistema", "System voice")).small().color(MUTED));
                            if ui.selectable_label(self.cfg.voice_name.is_empty(), tr("Predeterminada", "Default")).clicked() {
                                acts.push(Act::SetVoice(String::new()));
                            }
                            let list = self.voices_cache.as_ref().map(|(_, v)| v.clone()).unwrap_or_default();
                            egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                                for (name, loc) in list {
                                    let t = format!("{name}  ({loc})");
                                    if ui.selectable_label(self.cfg.voice_name == name, t).clicked() {
                                        acts.push(Act::SetVoice(name.clone()));
                                    }
                                }
                            });
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(tr("Velocidad", "Speed")).small().color(MUTED));
                                for (r, l) in [(170_u32, tr("Pausada", "Slow")), (195, tr("Normal", "Normal")), (230, tr("Rápida", "Fast"))] {
                                    if ui.selectable_label(self.cfg.voice_rate == r, l).clicked() {
                                        acts.push(Act::SetVoiceRate(r));
                                    }
                                }
                            });
                            if ui.button(tr("Probar voz", "Test voice")).clicked() {
                                acts.push(Act::TestVoice);
                            }
                            ui.separator();
                            ui.label(
                                RichText::new(tr(
                                    "Dictar: escribe /voice tap una vez en Claude (por cuenta). Luego toca Espacio para hablar y otra vez para enviar.",
                                    "Dictation: type /voice tap once in Claude (per account). Then tap Space to talk and again to send.",
                                ))
                                .small()
                                .color(DIM),
                            );
                        });
                        ui.separator();
                        ui.label(RichText::new("Idioma / Language").small().color(MUTED));
                        ui.horizontal(|ui| {
                            for (code, name) in [("es", "Español"), ("en", "English")] {
                                if ui.selectable_label(self.cfg.lang == code, name).clicked() {
                                    acts.push(Act::SetLang(code.to_string()));
                                    ui.close_menu();
                                }
                            }
                        });
                        ui.separator();
                        ui.label(RichText::new(trf!("Versión {} · {}", "Version {} · {}", env!("CARGO_PKG_VERSION"), updater::short_commit())).small().color(DIM));
                        ui.label(RichText::new(config::short(&updater::source_dir())).small().monospace().color(DIM));
                    });
                    let crumb = match self.chat.as_ref().and_then(|id| self.cfg.find_chat(id)) {
                        Some((p, c)) => format!("{}  /  {}", p.name, c.name),
                        None => self.bot.as_ref().and_then(|b| self.cfg.bot(b)).map(|b| trf!("Bot  /  {}", "Bot  /  {}", b.name)).unwrap_or_default(),
                    };
                    ui.label(RichText::new(crumb).color(MUTED).small());
                    ui.add_space(24.0);
                    let b = egui::Button::new(RichText::new(tr("Ir a proyecto o chat                Cmd+K", "Go to project or chat                Cmd+K")).color(DIM).small())
                        .fill(FIELD)
                        .min_size(vec2(300.0, 26.0));
                    if ui.add(b).clicked() {
                        self.pal = true;
                        self.pal_q.clear();
                        self.pal_focus = true;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        for a in self.cfg.accounts.iter().rev() {
                            let on = self.cfg.default_account == a.name;
                            let t = RichText::new(format!("claude-{}", a.name)).small();
                            let t = if on { t.color(acct_color(&a.name)).strong() } else { t.color(MUTED) };
                            if ui.selectable_label(on, t).clicked() {
                                acts.push(Act::SetDefault(a.name.clone()));
                            }
                        }
                        ui.label(RichText::new(tr("Cuenta por defecto", "Default account")).small().color(MUTED));
                    });
                });
            });
    }

    fn status_bar(&mut self, ctx: &egui::Context) {
        let speaking = self.is_speaking();
        let mut stop_voice = false;
        let mut toggle_quick = false;
        egui::TopBottomPanel::bottom("status")
            .exact_height(26.0)
            .frame(Frame::new().fill(PANEL).inner_margin(Margin::symmetric(12, 3)).stroke(egui::Stroke::new(1.0_f32, LINE)))
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    let branch = self.chat.as_ref().and_then(|id| self.rt.get(id)).map(|r| r.branch.clone()).unwrap_or_default();
                    if !branch.is_empty() {
                        ui.label(RichText::new(trf!("rama {branch}", "branch {branch}")).small().color(MUTED));
                    }
                    let running = self.rt.values().filter(|r| r.st() == St::Running).count();
                    let agents: usize = self.rt.values().map(|r| r.tracker.running()).sum();
                    ui.label(RichText::new(trf!("{running} chats activos · {agents} sub agentes", "{running} active chats · {agents} subagents")).small().color(MUTED));
                    let need = self.rt.values().filter(|r| r.attention()).count();
                    if need > 0 {
                        ui.label(RichText::new(trf!("{need} te necesitan", "{need} need you")).small().color(NEED));
                    }
                    if speaking {
                        let b = egui::Button::new(RichText::new(tr("■ Detener voz", "■ Stop voice")).small().color(TEXT)).small();
                        if ui.add(b).on_hover_text("Cmd+.").clicked() {
                            stop_voice = true;
                        }
                        ctx.request_repaint_after(Duration::from_millis(400));
                    }
                    if let Some((m, t)) = &self.toast {
                        if t.elapsed().as_secs() < 6 {
                            ui.add_space(12.0);
                            ui.label(RichText::new(m).small().color(OK));
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let lbl = RichText::new(tr("Terminal", "Terminal")).small().color(if self.quick_open { TEXT } else { MUTED });
                        if ui.add(egui::Button::new(lbl).small().selected(self.quick_open)).on_hover_text(tr("Terminal general (Ctrl+` o Cmd+J)", "General terminal (Ctrl+` or Cmd+J)")).clicked() {
                            toggle_quick = true;
                        }
                        let acct = match self.bot.as_ref().and_then(|b| self.cfg.bot(b)) {
                            Some(b) => b.account.clone(),
                            None => self
                                .project
                                .as_ref()
                                .and_then(|p| self.cfg.project(p))
                                .map(|p| p.account.clone())
                                .unwrap_or(self.cfg.default_account.clone()),
                        };
                        ui.label(RichText::new(format!("claude-{acct}")).small().color(acct_color(&acct)));
                        dot(ui, acct_color(&acct));
                        let upd = self.upd.lock().map(|u| u.clone()).unwrap_or_default();
                        let gh = self.current_gh();
                        let label = match &gh {
                            Some(a) => {
                                let h = self.gh_hosts.iter().find(|h| &h.alias == a);
                                format!("GitHub: {}", h.map(|h| h.label()).unwrap_or(a.clone()))
                            }
                            None => tr("GitHub: elegir cuenta", "GitHub: choose account").into(),
                        };
                        if ui.selectable_label(self.gh_open, RichText::new(label).small()).clicked() {
                            self.gh_open = !self.gh_open;
                        }
                        match &upd {
                            Upd::Available(c) => {
                                let t = RichText::new(trf!("Actualización disponible ({})", "Update available ({})", c.len())).small().strong().color(OK);
                                if ui.selectable_label(self.upd_open, t).clicked() {
                                    self.upd_open = true;
                                }
                            }
                            other => {
                                let tip = match other {
                                    Upd::NoRepo => tr("El código fuente no tiene un remoto git configurado", "The source folder has no git remote configured").to_string(),
                                    Upd::UpToDate => tr("Al día con el repo", "Up to date with the repo").to_string(),
                                    Upd::Error(e) => trf!("No se pudo revisar: {e}", "Could not check: {e}"),
                                    _ => tr("Revisando...", "Checking...").to_string(),
                                };
                                let v = format!("v{} · {}", env!("CARGO_PKG_VERSION"), updater::short_commit());
                                let r = ui.add(egui::Label::new(RichText::new(v).small().color(DIM)).sense(Sense::click()));
                                if r.on_hover_text(trf!("{tip}\nClic para buscar y actualizar", "{tip}\nClick to check and update")).clicked() {
                                    self.check_updates(ctx, true);
                                }
                            }
                        }
                    });
                });
            });
        if stop_voice {
            self.stop_speaking();
        }
        if toggle_quick {
            self.toggle_quick(ctx);
        }
    }

    fn sidebar(&mut self, ctx: &egui::Context, acts: &mut Vec<Act>) {
        egui::SidePanel::left("side")
            .resizable(true)
            .default_width(280.0)
            .width_range(230.0..=640.0)
            .frame(Frame::new().fill(PANEL).inner_margin(Margin::same(10)).stroke(egui::Stroke::new(1.0_f32, LINE)))
            .show(ctx, |ui| {
                // Nada en la barra puede empujar su ancho: los textos largos se recortan con "…".
                // Así el panel se achica y agranda libremente y no queda franja negra.
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                let w = ui.available_width();
                ui.set_max_width(w);
                // Te necesita
                let mut inbox = Vec::new();
                for g in &self.cfg.groups {
                    for p in &g.projects {
                        for c in &p.chats {
                            if let Some(rt) = self.rt.get(&c.id) {
                                if rt.attention() {
                                    let why = if rt.st() == St::Needs { tr("pide permiso", "needs permission") } else { tr("terminó, revisar", "finished, review") };
                                    inbox.push((c.id.clone(), p.name.clone(), c.name.clone(), why, st_color(rt.st(), rt.review), p.icon.clone(), config::expand(&p.path)));
                                }
                            }
                        }
                    }
                }
                if !inbox.is_empty() {
                    let open = !self.cfg.inbox_collapsed;
                    ui.horizontal(|ui| {
                        let c = chevron(ui, open);
                        let h = ui.add(egui::Label::new(RichText::new(trf!("TE NECESITA  {}", "NEEDS YOU  {}", inbox.len())).small().strong().color(NEED)).sense(Sense::click()));
                        if c.clicked() || h.clicked() {
                            acts.push(Act::ToggleInbox);
                        }
                    });
                    if open {
                        // Con muchos avisos, la lista tiene su propio scroll para no empujar todo.
                        egui::ScrollArea::vertical().id_salt("inbox_scroll").max_height(230.0).auto_shrink([false, true]).show(ui, |ui| {
                        for (id, pn, cn, why, col, icon, pdir) in inbox {
                            // Dos líneas recortadas (nombre / proyecto · motivo); todo el bloque es clicable.
                            let fr = Frame::new()
                                .fill(Color32::from_rgb(0x1A, 0x1C, 0x20))
                                .corner_radius(4.0)
                                .inner_margin(Margin { left: 20, right: 6, top: 4, bottom: 4 })
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        // Ícono del proyecto a la izquierda, a la altura de las dos líneas.
                                        self.icons.paint(ui, icon.as_deref(), Some(&pdir), 22.0);
                                        ui.vertical(|ui| {
                                            ui.label(RichText::new(&cn).small().color(TEXT));
                                            ui.label(RichText::new(format!("{pn} · {why}")).small().color(MUTED));
                                        });
                                    });
                                });
                            let r = ui.interact(fr.response.rect, egui::Id::new(("inbox", &id)), egui::Sense::click());
                            if r.hovered() {
                                ui.painter().rect_stroke(r.rect, 4.0, egui::Stroke::new(1.0_f32, LINE), egui::StrokeKind::Inside);
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            ui.painter().circle_filled(r.rect.left_center() + vec2(10.0, 0.0), 3.5, col);
                            if r.clicked() {
                                acts.push(Act::SelectChat(id));
                            }
                        }
                        });
                    }
                    ui.add_space(10.0);
                }

                let bots_open = !self.cfg.bots_collapsed;
                ui.horizontal(|ui| {
                    let c = chevron(ui, bots_open);
                    let h = ui.add(egui::Label::new(RichText::new(tr("BOTS", "BOTS")).small().strong().color(DIM)).sense(Sense::click()));
                    if c.clicked() || h.clicked() {
                        acts.push(Act::ToggleBots);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.small_button("+ bot").clicked() {
                            self.new_bot = Some(NewBot {
                                editing: None,
                                name: String::new(),
                                account: self.cfg.default_account.clone(),
                                projects: vec![],
                                worktree: true,
                                approve: false,
                            });
                        }
                    });
                });
                if self.cfg.bots.is_empty() {
                    ui.label(RichText::new(tr("Un bot líder reparte tickets entre tus proyectos", "A lead bot splits tickets across your projects")).small().color(DIM));
                }
                let bots_list = if bots_open { self.cfg.bots.clone() } else { vec![] };
                for b in &bots_list {
                    let sel = self.bot.as_deref() == Some(b.id.as_str());
                    let (st, review) = self.rt.get(&b.id).map(|r| (r.st(), r.review)).unwrap_or((St::Off, false));
                    let tasks = self.bot_tasks(&b.id);
                    let attention = tasks.iter().any(|t| t.3 == St::Needs || t.4);
                    let expanded = b.expanded.unwrap_or(sel) && !tasks.is_empty();
                    ui.horizontal(|ui| {
                        if tasks.is_empty() {
                            ui.add_space(14.0 + ui.spacing().item_spacing.x);
                        } else if chevron(ui, expanded).on_hover_text(tr("Mostrar u ocultar sus tareas", "Show or hide its tasks")).clicked() {
                            acts.push(Act::SetBotExpanded(b.id.clone(), !expanded));
                        }
                        dot(ui, st_color(st, review));
                        self.icons.paint(ui, b.icon.as_deref(), None, 20.0);
                        let r = ui.selectable_label(sel, RichText::new(&b.name).color(if sel { TEXT } else { Color32::from_gray(200) }));
                        if r.clicked() {
                            acts.push(Act::SelectBot(b.id.clone()));
                        }
                        r.context_menu(|ui| {
                            if ui.button(tr("Editar bot (proyectos, nombre...)", "Edit bot (projects, name...)")).clicked() {
                                acts.push(Act::EditBot(b.id.clone()));
                                ui.close_menu();
                            }
                            ui.separator();
                            ui.label(RichText::new(tr("Cuenta Claude del bot", "Bot's Claude account")).small().color(MUTED));
                            for a in &self.cfg.accounts {
                                if ui.radio(b.account == a.name, format!("claude-{}", a.name)).clicked() {
                                    acts.push(Act::SetBotAccount(b.id.clone(), a.name.clone()));
                                    ui.close_menu();
                                }
                            }
                            ui.separator();
                            let lbl = if b.allow_approve { tr("Quitar permiso de aprobar", "Remove approval permission") } else { tr("Permitir que apruebe permisos", "Allow it to approve permissions") };
                            if ui.button(lbl).clicked() {
                                acts.push(Act::ToggleBotApprove(b.id.clone()));
                                ui.close_menu();
                            }
                            if ui.button(tr("Reiniciar sesión", "Restart session")).clicked() {
                                acts.push(Act::RestartBot(b.id.clone()));
                                ui.close_menu();
                            }
                            if ui.button(tr("Ícono...", "Icon...")).clicked() {
                                acts.push(Act::OpenIconPicker(IconTarget::Bot(b.id.clone())));
                                ui.close_menu();
                            }
                            ui.separator();
                            if ui.button(tr("Eliminar bot", "Delete bot")).clicked() {
                                acts.push(Act::DeleteBot(b.id.clone()));
                                ui.close_menu();
                            }
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let c = acct_color(&b.account);
                            let letter = b.account.chars().next().unwrap_or('?').to_ascii_uppercase().to_string();
                            ui.label(RichText::new(format!(" {letter} ")).small().strong().color(c).background_color(c.gamma_multiply(0.18)))
                                .on_hover_text(format!("claude-{}", b.account));
                            if !tasks.is_empty() {
                                let run = tasks.iter().filter(|t| t.3 == St::Running).count();
                                let need = tasks.iter().filter(|t| t.3 == St::Needs || t.4).count();
                                ui.label(RichText::new(tasks.len().to_string()).small().color(DIM))
                                    .on_hover_text(trf!("{} tareas", "{} tasks", tasks.len()));
                                if need > 0 {
                                    ui.label(RichText::new(format!("{need}!")).small().strong().color(NEED))
                                        .on_hover_text(trf!("{need} te necesitan", "{need} need you"));
                                }
                                if run > 0 {
                                    ui.label(RichText::new(run.to_string()).small().color(RUN))
                                        .on_hover_text(trf!("{run} trabajando", "{run} working"));
                                    dot(ui, RUN);
                                }
                            } else if attention {
                                dot(ui, NEED);
                            }
                        });
                    });
                    if expanded {
                        ui.indent(("bot_tasks", &b.id), |ui| {
                            for (id, proj, title, st, review) in &tasks {
                                ui.horizontal(|ui| {
                                    dot(ui, st_color(*st, *review));
                                    let t = RichText::new(format!("{proj} · {title}")).size(12.0).color(MUTED);
                                    if ui.selectable_label(false, t).clicked() {
                                        acts.push(Act::SelectChat(id.clone()));
                                    }
                                });
                            }
                        });
                    }
                }
                ui.add_space(10.0);

                ui.horizontal(|ui| {
                    ui.label(RichText::new(tr("PROYECTOS", "PROJECTS")).small().strong().color(DIM));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.small_button(tr("+ grupo", "+ group")).clicked() {
                            self.new_group = Some(String::new());
                        }
                        if ui.small_button(tr("+ proyecto", "+ project")).clicked() {
                            acts.push(Act::AddProject(0));
                        }
                        ui.menu_button(RichText::new("···").color(MUTED), |ui| {
                            if ui.button(tr("Expandir todos", "Expand all")).clicked() {
                                acts.push(Act::ExpandAll(Some(true)));
                                ui.close_menu();
                            }
                            if ui.button(tr("Colapsar todos", "Collapse all")).clicked() {
                                acts.push(Act::ExpandAll(Some(false)));
                                ui.close_menu();
                            }
                            if ui
                                .button(tr("Automático (abiertos y con chats activos)", "Automatic (selected and with open chats)"))
                                .clicked()
                            {
                                acts.push(Act::ExpandAll(None));
                                ui.close_menu();
                            }
                        });
                    });
                });
                let mut close_ng = false;
                if let Some(buf) = &mut self.new_group {
                    ui.horizontal(|ui| {
                        let r = ui.add(egui::TextEdit::singleline(buf).hint_text(tr("Nombre del grupo", "Group name")).desired_width(150.0));
                        r.request_focus();
                        if ui.small_button(tr("Crear", "Create")).clicked() || (r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))) {
                            acts.push(Act::AddGroup(buf.clone()));
                            close_ng = true;
                        }
                        if ui.small_button("x").clicked() {
                            close_ng = true;
                        }
                    });
                }
                if close_ng {
                    self.new_group = None;
                }
                ui.add_space(4.0);

                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    let ngroups = self.cfg.groups.len();
                    for (gi, g) in self.cfg.groups.iter().enumerate() {
                        let hr = ui.add(
                            egui::Label::new(RichText::new(format!("{}   {}", g.name, g.projects.len())).small().color(MUTED))
                                .sense(Sense::click()),
                        );
                        hr.context_menu(|ui| {
                            if ui.button(tr("Agregar proyecto aquí", "Add project here")).clicked() {
                                acts.push(Act::AddProject(gi));
                                ui.close_menu();
                            }
                            if g.projects.is_empty() && ui.button(tr("Eliminar grupo", "Delete group")).clicked() {
                                acts.push(Act::DeleteGroup(gi));
                                ui.close_menu();
                            }
                        });
                        let n = g.projects.len();
                        for (pi, p) in g.projects.iter().enumerate() {
                            let sel = self.project.as_deref() == Some(p.path.as_str());
                            let needy = p.chats.iter().any(|c| self.rt.get(&c.id).map(|r| r.attention()).unwrap_or(false));
                            let live = p.chats.iter().any(|c| {
                                self.rt.get(&c.id).and_then(|r| r.term.as_ref()).map(|t| t.is_alive()).unwrap_or(false)
                            });
                            let expanded = p.expanded.unwrap_or(sel || live || needy);
                            ui.horizontal(|ui| {
                                if chevron(ui, expanded)
                                    .on_hover_text(if expanded { tr("Ocultar chats", "Hide chats") } else { tr("Mostrar chats", "Show chats") })
                                    .clicked()
                                {
                                    acts.push(Act::SetExpanded(p.path.clone(), Some(!expanded)));
                                }
                                self.icons.paint(ui, p.icon.as_deref(), Some(&config::expand(&p.path)), 18.0);
                                let t = RichText::new(&p.name).color(if sel { TEXT } else { Color32::from_gray(200) });
                                let r = ui.selectable_label(sel, t);
                                if r.clicked() {
                                    acts.push(Act::SelectProject(p.path.clone()));
                                }
                                r.on_hover_text(&p.path).context_menu(|ui| {
                                    ui.label(RichText::new(tr("Cuenta Claude", "Claude account")).small().color(MUTED));
                                    for a in &self.cfg.accounts {
                                        if ui.radio(p.account == a.name, format!("claude-{}", a.name)).clicked() {
                                            acts.push(Act::SetAccount(p.path.clone(), a.name.clone()));
                                            ui.close_menu();
                                        }
                                    }
                                    ui.separator();
                                    ui.label(RichText::new(tr("Mover a grupo", "Move to group")).small().color(MUTED));
                                    for gj in 0..ngroups {
                                        if gj != gi && ui.button(&self.cfg.groups[gj].name).clicked() {
                                            acts.push(Act::MoveToGroup(p.path.clone(), gj));
                                            ui.close_menu();
                                        }
                                    }
                                    ui.separator();
                                    if ui.button(tr("Ícono...", "Icon...")).clicked() {
                                        acts.push(Act::OpenIconPicker(IconTarget::Project(p.path.clone())));
                                        ui.close_menu();
                                    }
                                    if ui.button(tr("Quitar de tonycode", "Remove from tonycode")).clicked() {
                                        acts.push(Act::RemoveProject(p.path.clone()));
                                        ui.close_menu();
                                    }
                                });
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if sel {
                                        if arrow_btn(ui, false, pi + 1 < n) {
                                            acts.push(Act::Move(gi, pi, 1));
                                        }
                                        if arrow_btn(ui, true, pi > 0) {
                                            acts.push(Act::Move(gi, pi, -1));
                                        }
                                    }
                                    let c = acct_color(&p.account);
                                    let letter = p.account.chars().next().unwrap_or('?').to_ascii_uppercase().to_string();
                                    ui.label(RichText::new(format!(" {letter} ")).small().strong().color(c).background_color(c.gamma_multiply(0.18)))
                                        .on_hover_text(format!("claude-{}", p.account));
                                    if !p.chats.is_empty() {
                                        ui.label(RichText::new(p.chats.len().to_string()).small().color(DIM));
                                    }
                                    if needy {
                                        dot(ui, NEED);
                                    }
                                });
                            });
                            if expanded {
                                ui.indent(("chats", &p.path), |ui| {
                                    for c in &p.chats {
                                        let rt = self.rt.get(&c.id);
                                        let st = rt.map(|r| r.st()).unwrap_or(St::Off);
                                        let review = rt.map(|r| r.review).unwrap_or(false);
                                        let on = self.chat.as_deref() == Some(c.id.as_str());
                                        ui.horizontal(|ui| {
                                            dot(ui, st_color(st, review));
                                            let wt = if c.worktree.is_some() { "  · wt" } else { "" };
                                            let t = RichText::new(format!("{}{}{wt}", if c.is_shell() { "$ " } else { "" }, c.name)).size(12.5).color(if on { TEXT } else { MUTED });
                                            let r = ui.selectable_label(on, t);
                                            if r.clicked() {
                                                acts.push(Act::SelectChat(c.id.clone()));
                                            }
                                            r.context_menu(|ui| {
                                                if ui.button(tr("Renombrar", "Rename")).clicked() {
                                                    self.rename = Some((c.id.clone(), c.name.clone()));
                                                    ui.close_menu();
                                                }
                                                if ui.button(tr("Reiniciar sesión", "Restart session")).clicked() {
                                                    acts.push(Act::Restart(c.id.clone()));
                                                    ui.close_menu();
                                                }
                                                if ui.button(tr("Detener", "Stop")).clicked() {
                                                    acts.push(Act::Stop(c.id.clone()));
                                                    ui.close_menu();
                                                }
                                                ui.separator();
                                                if ui.button(tr("Eliminar chat", "Delete chat")).clicked() {
                                                    acts.push(Act::DeleteChat(c.id.clone()));
                                                    ui.close_menu();
                                                }
                                            });
                                            if let Some(rt) = rt {
                                                if !rt.tracker.agents.is_empty() {
                                                    ui.label(RichText::new(format!("{} ag", rt.tracker.agents.len())).small().color(DIM));
                                                }
                                            }
                                        });
                                        if on {
                                            if let Some(rt) = rt {
                                                let ag = &rt.tracker.agents;
                                                let (shown, hidden) = agents_for_display(ag, 5);
                                                let chars = ((ui.available_width() - 30.0) / 6.8).max(12.0) as usize;
                                                for a in &shown {
                                                    let col = if a.done { OK } else { RUN };
                                                    ui.add(
                                                        egui::Label::new(
                                                            RichText::new(format!("  └ {}", ellip(&a.desc, chars))).monospace().size(11.0).color(col),
                                                        )
                                                        .extend(),
                                                    )
                                                    .on_hover_text(format!("{} · {}", a.kind, a.desc));
                                                }
                                                if hidden > 0 {
                                                    ui.label(RichText::new(trf!("    +{hidden} más", "    +{hidden} more")).small().color(DIM));
                                                }
                                            }
                                        }
                                    }
                                    if ui.add(egui::Button::new(RichText::new(tr("+ Nuevo chat", "+ New chat")).small().color(MUTED)).frame(false)).clicked() {
                                        acts.push(Act::NewChat(p.path.clone()));
                                    }
                                });
                                ui.add_space(4.0);
                            }
                        }
                        ui.add_space(10.0);
                    }
                    if self.cfg.groups.iter().all(|g| g.projects.is_empty()) {
                        ui.label(RichText::new(tr("Agrega tu primer proyecto con + proyecto", "Add your first project with + project")).small().color(DIM));
                    }
                });
            });
    }

    fn central(&mut self, ctx: &egui::Context, acts: &mut Vec<Act>) {
        egui::CentralPanel::default().frame(Frame::new().fill(term::bg())).show(ctx, |ui| {
            if self.quick_open {
                self.quick_panel(ui, ctx);
            }
            if let Some(bid) = self.bot.clone() {
                self.bot_view(ui, ctx, &bid, acts);
                return;
            }
            let Some(cid) = self.chat.clone() else {
                ui.centered_and_justified(|ui| {
                    ui.label(RichText::new(tr("Elige un proyecto o agrega uno con + proyecto\nCmd+K para buscar · Cmd+T nuevo chat", "Pick a project or add one with + project\nCmd+K to search · Cmd+T new chat")).color(DIM));
                });
                return;
            };
            let Some((p, c)) = self.cfg.find_chat(&cid).map(|(p, c)| (p.clone(), c.clone())) else { return };
            let cwd = Self::chat_cwd(&p, &c);
            let (st, review) = self.rt.get(&cid).map(|r| (r.st(), r.review)).unwrap_or((St::Off, false));

            Frame::new().fill(HEAD).inner_margin(Margin::symmetric(12, 7)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.allocate_ui_with_layout(vec2(ui.available_width(), 24.0), Layout::right_to_left(Align::Center), |ui| {
                        ui.menu_button("▾", |ui| {
                            ui.set_min_width(220.0);
                            if ui.button(tr("+ Shell (terminal normal)", "+ Shell (plain terminal)")).clicked() {
                                acts.push(Act::NewShell(p.path.clone()));
                                ui.close_menu();
                            }
                            ui.checkbox(&mut self.new_wt, tr("Chats nuevos con worktree propio", "New chats get their own worktree"));
                        });
                        if ui.button("+ Chat").on_hover_text("Cmd+T").clicked() {
                            acts.push(Act::NewChat(p.path.clone()));
                        }
                        if c.branch.is_some() {
                            let pr = self.rt.get(&c.id).and_then(|r| r.pr.clone());
                            let label = match &pr {
                                Some(p) => format!("PR · {}", p.state.to_lowercase()),
                                None => "PR".into(),
                            };
                            ui.menu_button(label, |ui| {
                                match &pr {
                                    Some(p) => {
                                        if ui.button(tr("Abrir PR en el navegador", "Open PR in browser")).on_hover_text(&p.url).clicked() {
                                            acts.push(Act::OpenPr(c.id.clone()));
                                            ui.close_menu();
                                        }
                                    }
                                    None => {
                                        if ui.button(tr("Subir rama y crear PR", "Push branch and create PR")).clicked() {
                                            acts.push(Act::CreatePr(c.id.clone()));
                                            ui.close_menu();
                                        }
                                    }
                                }
                                if ui.button(tr("Actualizar estado", "Refresh status")).clicked() {
                                    acts.push(Act::CheckPr(c.id.clone()));
                                    ui.close_menu();
                                }
                                ui.separator();
                                if ui.button(tr("Limpiar worktree y rama...", "Clean up worktree and branch...")).clicked() {
                                    acts.push(Act::Cleanup(c.id.clone()));
                                    ui.close_menu();
                                }
                            });
                        }
                        ui.separator();
                        for a in self.cfg.accounts.iter().rev() {
                            let on = p.account == a.name;
                            let t = RichText::new(&a.name).small();
                            let t = if on { t.color(acct_color(&a.name)).strong() } else { t.color(MUTED) };
                            if ui.selectable_label(on, t).on_hover_text(tr("Cuenta con la que arranca este proyecto", "Account this project starts with")).clicked() {
                                acts.push(Act::SetAccount(p.path.clone(), a.name.clone()));
                            }
                        }
                        ui.separator();
                        if ui.selectable_label(self.diff_open, tr("Cambios", "Changes")).clicked() {
                            self.diff_open = !self.diff_open;
                            if self.diff_open {
                                self.files = false;
                                acts.push(Act::RefreshDiff);
                            }
                        }
                        let has_sum = self.rt.get(&cid).and_then(|r| r.last_summary.as_ref()).is_some();
                        if has_sum
                            && ui
                                .button(tr("Escuchar", "Listen"))
                                .on_hover_text(tr("Lee en voz alta el resumen de la última respuesta", "Reads aloud the summary of the last reply"))
                                .clicked()
                        {
                            acts.push(Act::Replay(cid.clone()));
                        }
                        if ui
                            .button(tr("Pegar imagen", "Paste image"))
                            .on_hover_text(tr(
                                "Pega la imagen del portapapeles en Claude (igual que Ctrl+V). También puedes arrastrar imágenes o archivos a la terminal.",
                                "Pastes the clipboard image into Claude (same as Ctrl+V). You can also drag images or files onto the terminal.",
                            ))
                            .clicked()
                        {
                            acts.push(Act::PasteImage(cid.clone()));
                        }
                        if ui.selectable_label(self.files, tr("Archivos", "Files")).clicked() {
                            self.files = !self.files;
                            if self.files {
                                self.diff_open = false;
                            }
                        }
                        if ui.button("↻").on_hover_text(tr("Reiniciar sesión", "Restart session")).clicked() {
                            acts.push(Act::Restart(cid.clone()));
                        }
                    // Lo de la izquierda usa solo el espacio que sobra y se recorta.
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    dot(ui, st_color(st, review));
                    if self.icons.paint(ui, p.icon.as_deref(), Some(&config::expand(&p.path)), 20.0) {
                        ui.label(RichText::new(&p.name).color(MUTED)).on_hover_text(&p.path);
                        ui.label(RichText::new("/").color(DIM));
                    }
                    ui.add(egui::Label::new(RichText::new(&c.name).strong().color(TEXT)).truncate());
                    if let Some(b) = &c.branch {
                        ui.add(egui::Label::new(RichText::new(b).small().monospace().color(MUTED)).truncate()).on_hover_text(tr("Worktree propio", "Own worktree"));
                    }
                    if let Some(bn) = c.bot.as_ref().and_then(|b| self.cfg.bot(b)).map(|b| b.name.clone()) {
                        ui.add(egui::Label::new(RichText::new(trf!("delegado por {bn}", "delegated by {bn}")).small().color(OTHER)).truncate());
                    }
                    if !c.is_shell() {
                        ui.add(egui::Label::new(RichText::new(format!("↺ {}", &c.session_id[..8.min(c.session_id.len())])).small().color(DIM)).truncate())
                            .on_hover_text(trf!("Sesión {}\nSe retoma con claude --resume", "Session {}\nResumed with claude --resume", c.session_id));
                    }
                    });
                });
            });

            // Sub agentes
            if let Some(rt) = self.rt.get(&cid) {
                if !rt.tracker.agents.is_empty() {
                    let width = ui.available_width();
                    Frame::new().inner_margin(Margin::symmetric(12, 6)).fill(term::bg()).show(ui, |ui| {
                        ui.set_max_width(width - 24.0);
                        let ag = &rt.tracker.agents;
                        let running = ag.iter().filter(|a| !a.done).count();
                        let (shown, hidden) = agents_for_display(ag, 12);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(trf!("SUB AGENTES  {running} corriendo · {} listos", "SUBAGENTS  {running} running · {} done", ag.len() - running))
                                    .small()
                                    .strong()
                                    .color(DIM),
                            );
                        });
                        egui::ScrollArea::horizontal().id_salt("agents_strip").max_width(width - 24.0).show(ui, |ui| {
                          ui.horizontal(|ui| {
                            for a in &shown {
                                let col = if a.done { OK } else { RUN };
                                let kind = if a.kind == "general-purpose" { String::new() } else { format!("{} · ", a.kind) };
                                let txt = format!("{kind}{}", ellip(&a.desc, 34));
                                Frame::new()
                                    .fill(PANEL)
                                    .stroke(egui::Stroke::new(1.0_f32, LINE))
                                    .corner_radius(10)
                                    .inner_margin(Margin::symmetric(8, 2))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            dot(ui, col);
                                            ui.add(egui::Label::new(RichText::new(txt).small().color(TEXT)).extend())
                                                .on_hover_text(format!("{} · {}", a.kind, a.desc));
                                        });
                                    });
                            }
                            if hidden > 0 {
                                ui.label(RichText::new(trf!("+{hidden} más", "+{hidden} more")).small().color(DIM));
                            }
                          });
                        });
                    });
                }
            }

            if self.files {
                egui::SidePanel::left("files_panel")
                    .resizable(true)
                    .default_width(640.0)
                    .frame(Frame::new().fill(Color32::from_rgb(0x14, 0x15, 0x18)).stroke(egui::Stroke::new(1.0_f32, LINE)))
                    .show_inside(ui, |ui| self.files_ui(ui, &cwd, acts));
            }
            if self.diff_open {
                egui::SidePanel::right("diff_panel")
                    .resizable(true)
                    .default_width(680.0)
                    .frame(Frame::new().fill(Color32::from_rgb(0x14, 0x15, 0x18)).inner_margin(Margin::same(10)).stroke(egui::Stroke::new(1.0_f32, LINE)))
                    .show_inside(ui, |ui| self.diff_ui(ui, acts));
            }

            self.term_view(ui, ctx, &cid, &cwd, false, acts);
        });
    }

    fn term_view(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, key: &str, cwd: &Path, is_bot: bool, acts: &mut Vec<Act>) {
        // Panel de búsqueda (Cmd+F): busca en el historial, no mueve la terminal.
        if self.find.as_ref().map(|f| f.key == key).unwrap_or(false) {
            let due = self.find.as_ref().map(|f| f.due()).unwrap_or(false);
            if due {
                let path = self.transcript_path(key);
                let term = self.rt.get(key).and_then(|r| r.term.as_ref());
                if let Some(f) = self.find.as_mut() {
                    f.refresh(path.as_deref(), || term.map(|t| t.all_lines().0).unwrap_or_default());
                }
            }
            let mut close = false;
            if let Some(f) = self.find.as_mut() {
                egui::SidePanel::right(egui::Id::new(("find_panel", key)))
                    .resizable(true)
                    .default_width(420.0)
                    .width_range(280.0..=900.0)
                    .frame(Frame::new().fill(Color32::from_rgb(0x14, 0x15, 0x18)).inner_margin(Margin::same(10)).stroke(egui::Stroke::new(1.0_f32, LINE)))
                    .show_inside(ui, |ui| close = f.ui(ui));
            }
            if close {
                self.find = None;
            }
        }
        let want = std::mem::take(&mut self.want_focus);
        let quick = self.quick_open && self.quick_focus;
        let focused = self.term_owns_keys(ctx) && !quick;
        let input = if quick { Vec::new() } else { std::mem::take(&mut self.term_input) };
        let style = self.term_style();
        let rt = self.rt.entry(key.to_string()).or_default();
        match &mut rt.term {
            Some(t) if t.is_alive() => {
                let r = t.ui(ui, &style, input, focused);
                if let Some(f) = t.clicked_link.take() {
                    acts.push(Act::OpenLink(f));
                }
                if focused {
                    let cur = t.last_cursor.unwrap_or(r.rect);
                    ctx.output_mut(|o| o.ime = Some(egui::output::IMEOutput { rect: r.rect, cursor_rect: cur }));
                }
                let dropped: Vec<String> = ctx.input(|i| {
                    i.raw.dropped_files.iter().filter_map(|f| f.path.as_ref().map(|p| p.to_string_lossy().to_string())).collect()
                });
                if !dropped.is_empty() {
                    let txt = dropped
                        .iter()
                        .map(|p| if p.contains(' ') || p.contains('\'') { format!("'{}'", p.replace('\'', "'\\''")) } else { p.clone() })
                        .collect::<Vec<_>>()
                        .join(" ");
                    t.paste(&format!("{txt} "));
                }
                if r.clicked() || want {
                    self.quick_focus = false;
                    ctx.memory_mut(|m| {
                        if let Some(f) = m.focused() {
                            m.surrender_focus(f);
                        }
                    });
                }
            }
            _ => {
                ui.add_space(40.0);
                ui.vertical_centered(|ui| {
                    let msg = match (&rt.err, rt.st()) {
                        (Some(e), _) => trf!("No se pudo iniciar Claude:\n{e}", "Could not start Claude:\n{e}"),
                        (None, St::Exited) => tr("La sesión de Claude terminó.", "The Claude session ended.").into(),
                        _ => tr("Sesión detenida.", "Session stopped.").into(),
                    };
                    ui.label(RichText::new(msg).color(MUTED));
                    ui.add_space(8.0);
                    ui.label(RichText::new(config::short(cwd)).small().monospace().color(DIM));
                    ui.add_space(12.0);
                    if ui.button(tr("Iniciar sesión de Claude", "Start Claude session")).clicked() {
                        acts.push(if is_bot { Act::RestartBot(key.to_string()) } else { Act::Restart(key.to_string()) });
                    }
                });
            }
        }
    }

    fn bot_tasks(&self, bid: &str) -> Vec<(String, String, String, St, bool)> {
        let mut v = Vec::new();
        for g in &self.cfg.groups {
            for p in &g.projects {
                for c in p.chats.iter().filter(|c| c.bot.as_deref() == Some(bid)) {
                    let (st, review) = self.rt.get(&c.id).map(|r| (r.st(), r.review)).unwrap_or((St::Off, false));
                    v.push((c.id.clone(), p.name.clone(), c.name.clone(), st, review));
                }
            }
        }
        v
    }

    fn bot_view(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, bid: &str, acts: &mut Vec<Act>) {
        let Some(bot) = self.cfg.bot(bid).cloned() else { return };
        let (st, review) = self.rt.get(bid).map(|r| (r.st(), r.review)).unwrap_or((St::Off, false));
        let tasks = self.bot_tasks(bid);
        Frame::new().fill(HEAD).inner_margin(Margin::symmetric(12, 7)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                dot(ui, st_color(st, review));
                self.icons.paint(ui, bot.icon.as_deref(), None, 22.0);
                ui.label(RichText::new(&bot.name).strong().color(TEXT));
                ui.label(RichText::new("lead bot").small().color(OTHER));
                let scope = if bot.projects.is_empty() { tr("todos los proyectos", "all projects").to_string() } else { trf!("{} proyectos", "{} projects", bot.projects.len()) };
                ui.label(RichText::new(trf!("{} tareas · {scope}", "{} tasks · {scope}", tasks.len())).small().color(DIM));
                if bot.allow_approve {
                    ui.label(RichText::new(tr("puede aprobar permisos", "can approve permissions")).small().color(RUN));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("↻").on_hover_text(tr("Reiniciar sesión del bot", "Restart bot session")).clicked() {
                        acts.push(Act::RestartBot(bot.id.clone()));
                    }
                    if ui
                        .button(tr("Pegar imagen", "Paste image"))
                        .on_hover_text(tr("Pega la imagen del portapapeles en Claude (igual que Ctrl+V)", "Pastes the clipboard image into Claude (same as Ctrl+V)"))
                        .clicked()
                    {
                        acts.push(Act::PasteImage(bot.id.clone()));
                    }
                    ui.separator();
                    for a in self.cfg.accounts.iter().rev() {
                        let on = bot.account == a.name;
                        let t = RichText::new(&a.name).small();
                        let t = if on { t.color(acct_color(&a.name)).strong() } else { t.color(MUTED) };
                        if ui.selectable_label(on, t).on_hover_text(tr("Cuenta de Claude con la que trabaja el bot", "Claude account the bot works with")).clicked() {
                            acts.push(Act::SetBotAccount(bot.id.clone(), a.name.clone()));
                        }
                    }
                });
            });
        });
        if !tasks.is_empty() {
            Frame::new().inner_margin(Margin::symmetric(12, 6)).fill(term::bg()).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(tr("TAREAS", "TASKS")).small().strong().color(DIM));
                    for (id, proj, title, st, review) in &tasks {
                        Frame::new()
                            .fill(PANEL)
                            .stroke(egui::Stroke::new(1.0_f32, LINE))
                            .corner_radius(10)
                            .inner_margin(Margin::symmetric(8, 1))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    dot(ui, st_color(*st, *review));
                                    let b = egui::Button::new(RichText::new(format!("{proj} · {title}")).small().color(TEXT)).frame(false);
                                    if ui.add(b).on_hover_text(trf!("Abrir tarea {}", "Open task {}", &id[..8])).clicked() {
                                        acts.push(Act::SelectChat(id.clone()));
                                    }
                                });
                            });
                    }
                });
            });
        }
        let dir = bot.dir();
        self.term_view(ui, ctx, bid, &dir, true, acts);
    }

    fn files_ui(&mut self, ui: &mut egui::Ui, root: &Path, acts: &mut Vec<Act>) {
        ui.set_min_size(ui.available_size());
        let dir = self.browse.clone().filter(|d| d.starts_with(root)).unwrap_or_else(|| root.to_path_buf());
        let need = self.dir_cache.as_ref().map(|(d, _)| d != &dir).unwrap_or(true);
        if need {
            let mut entries: Vec<(String, bool)> = std::fs::read_dir(&dir)
                .map(|rd| {
                    rd.flatten()
                        .map(|e| (e.file_name().to_string_lossy().to_string(), e.file_type().map(|t| t.is_dir()).unwrap_or(false)))
                        .filter(|(n, _)| n != ".git" && n != ".DS_Store")
                        .collect()
                })
                .unwrap_or_default();
            entries.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.to_lowercase().cmp(&b.0.to_lowercase())));
            self.dir_cache = Some((dir.clone(), entries));
        }
        egui::SidePanel::left("file_list")
            .resizable(true)
            .default_width(210.0)
            .frame(Frame::new().inner_margin(Margin::same(8)))
            .show_inside(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tr("Archivos", "Files")).strong());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.small_button("x").clicked() {
                            self.files = false;
                        }
                        if ui.small_button("↻").clicked() {
                            self.dir_cache = None;
                        }
                    });
                });
                let rel = dir.strip_prefix(root).map(|r| r.display().to_string()).unwrap_or_default();
                ui.label(RichText::new(format!("./{rel}")).small().monospace().color(DIM));
                ui.add_space(4.0);
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    if dir != root {
                        if ui.selectable_label(false, RichText::new("..").color(MUTED)).clicked() {
                            self.browse = dir.parent().map(|p| p.to_path_buf());
                        }
                    }
                    if let Some((_, entries)) = &self.dir_cache {
                        for (name, is_dir) in entries {
                            let path = dir.join(name);
                            let open = self.editor.as_ref().map(|e| e.path == path).unwrap_or(false);
                            let t = if *is_dir {
                                RichText::new(format!("{name}/")).color(MUTED)
                            } else {
                                RichText::new(name).color(Color32::from_gray(200))
                            };
                            if ui.selectable_label(open, t).clicked() {
                                if *is_dir {
                                    self.browse = Some(path);
                                } else {
                                    acts.push(Act::OpenFile(path));
                                }
                            }
                        }
                    }
                });
            });
        egui::CentralPanel::default().frame(Frame::new().inner_margin(Margin::same(8))).show_inside(ui, |ui| {
            let mut save = false;
            let mut discard = false;
            if let Some(ed) = &mut self.editor {
                ui.horizontal(|ui| {
                    let rel = ed.path.strip_prefix(root).map(|r| r.display().to_string()).unwrap_or(ed.path.display().to_string());
                    ui.label(RichText::new(rel).small().monospace());
                    if ed.dirty {
                        ui.label(RichText::new(tr("● sin guardar", "● unsaved")).small().color(RUN));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add_enabled(ed.dirty, egui::Button::new(tr("Guardar", "Save"))).on_hover_text("Cmd+S").clicked() {
                            save = true;
                        }
                        if ed.dirty && ui.small_button(tr("Descartar", "Discard")).clicked() {
                            discard = true;
                        }
                    });
                });
                ui.add_space(4.0);
                egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
                    let r = ui.add(
                        egui::TextEdit::multiline(&mut ed.text)
                            .code_editor()
                            .desired_width(f32::INFINITY)
                            .desired_rows(40)
                            .frame(false),
                    );
                    if r.changed() {
                        ed.dirty = true;
                    }
                });
            } else {
                ui.centered_and_justified(|ui| {
                    ui.label(RichText::new(tr("Elige un archivo para editarlo", "Pick a file to edit")).color(DIM));
                });
            }
            if save {
                self.save_editor();
            }
            if discard {
                self.editor = None;
            }
        });
    }

    fn diff_ui(&mut self, ui: &mut egui::Ui, acts: &mut Vec<Act>) {
        ui.set_min_size(ui.available_size());
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr("Cambios", "Changes")).strong());
            let n = self.diff.as_ref().map(|d| d.status.len()).unwrap_or(0);
            ui.label(RichText::new(trf!("{n} archivos", "{n} files")).small().color(MUTED));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.small_button("x").clicked() {
                    self.diff_open = false;
                }
                if ui.small_button("↻").clicked() {
                    acts.push(Act::RefreshDiff);
                }
            });
        });
        ui.add_space(6.0);
        let has = self.diff.as_ref().map(|d| !d.status.is_empty()).unwrap_or(false);
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.commit_msg).hint_text(tr("Mensaje del commit", "Commit message")).desired_width(ui.available_width() - 170.0));
            if ui.add_enabled(has && !self.commit_msg.trim().is_empty(), egui::Button::new("Commit")).clicked() {
                acts.push(Act::Commit);
            }
            if ui.add_enabled(has, egui::Button::new(tr("Revertir", "Revert"))).clicked() {
                self.confirm_revert = true;
            }
        });
        ui.add_space(6.0);
        if let Some(d) = &self.diff {
            for s in &d.status {
                ui.label(RichText::new(s).small().monospace().color(MUTED));
            }
            ui.separator();
            egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
                for (c, l) in &d.lines {
                    ui.label(RichText::new(l).monospace().size(12.0).color(*c));
                }
                if d.status.is_empty() {
                    ui.label(RichText::new(tr("Sin cambios pendientes.", "No pending changes.")).color(DIM));
                }
            });
        }
    }

    fn modals(&mut self, ctx: &egui::Context, acts: &mut Vec<Act>) {
        if let Some((target, mut robot)) = self.icon_pick.clone() {
            let mut close = false;
            let detected = match &target {
                IconTarget::Project(p) => self.icons.detected(&config::expand(p)),
                IconTarget::Bot(_) => None,
            };
            egui::Modal::new(egui::Id::new("icon_pick")).show(ctx, |ui| {
                ui.set_width(620.0);
                ui.label(RichText::new(tr("Ícono", "Icon")).strong().size(16.0));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(84.0, 84.0), Sense::hover());
                    ui.painter().rect_filled(rect, 10.0, Color32::from_rgb(0x1A, 0x1C, 0x20));
                    crate::icons::draw_robot(ui.painter(), rect.shrink(8.0), &robot);
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        ui.label(RichText::new(tr("Robot", "Robot")).small().color(MUTED));
                        ui.horizontal_wrapped(|ui| {
                            for (key, es, en) in crate::icons::STYLES {
                                let r = crate::icons::Robot { style: key.to_string(), ..robot.clone() };
                                if crate::icons::robot_rect_preview(ui, &r, 48.0, robot.style == *key).on_hover_text(tr(es, en)).clicked() {
                                    robot.style = key.to_string();
                                }
                            }
                        });
                        ui.horizontal(|ui| {
                            for (i, c) in crate::icons::COLORS.iter().enumerate() {
                                let (rect, resp) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::click());
                                ui.painter().circle_filled(rect.center(), 8.0, Color32::from_rgb(c[0], c[1], c[2]));
                                if robot.color == i {
                                    ui.painter().circle_stroke(rect.center(), 9.5, egui::Stroke::new(1.5_f32, TEXT));
                                }
                                if resp.clicked() {
                                    robot.color = i;
                                }
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(tr("Iniciales", "Initials")).small().color(MUTED));
                            let mut ini = robot.initials.clone();
                            if ui.add(egui::TextEdit::singleline(&mut ini).desired_width(50.0).char_limit(3)).changed() {
                                robot.initials = ini.chars().filter(|c| !c.is_whitespace() && *c != ':').take(3).collect();
                            }
                            ui.label(RichText::new(tr("(vacío = sin iniciales)", "(empty = none)")).small().color(DIM));
                        });
                    });
                });
                ui.add_space(8.0);
                if ui.button(tr("Usar este robot", "Use this robot")).clicked() {
                    acts.push(Act::SetIcon(target.clone(), Some(robot.encode())));
                }
                ui.separator();
                ui.label(RichText::new(tr("O una imagen (logo de la empresa o del app)", "Or an image (company or app logo)")).small().color(MUTED));
                ui.horizontal_wrapped(|ui| {
                    if ui.button(tr("Elegir imagen...", "Choose image...")).clicked() {
                        acts.push(Act::PickIconFile(target.clone()));
                    }
                    if let IconTarget::Project(_) = &target {
                        let lbl = match &detected {
                            Some(_) => tr("Detectar automáticamente (favicon / ícono del app)", "Auto-detect (favicon / app icon)"),
                            None => tr("Detectar automáticamente (no se encontró)", "Auto-detect (none found)"),
                        };
                        let b = ui.button(lbl);
                        let b = match &detected {
                            Some(d) => b.on_hover_text(d.to_string_lossy()),
                            None => b,
                        };
                        if b.clicked() {
                            acts.push(Act::SetIcon(target.clone(), None));
                        }
                    }
                    if ui.button(tr("Sin ícono", "No icon")).clicked() {
                        acts.push(Act::SetIcon(target.clone(), Some(crate::icons::NONE.into())));
                    }
                });
                ui.add_space(8.0);
                if ui.button(tr("Cancelar", "Cancel")).clicked() {
                    close = true;
                }
            });
            if close {
                self.icon_pick = None;
            } else if let Some(p) = self.icon_pick.as_mut() {
                p.1 = robot;
            }
        }
        if let Some(id) = self.cleanup.clone() {
            let info = self.cfg.find_chat(&id).map(|(p, c)| {
                let cwd = Self::chat_cwd(p, c);
                let dirty = git::run(&cwd, &["status", "--porcelain"]).map(|s| !s.trim().is_empty()).unwrap_or(false);
                (c.name.clone(), c.branch.clone().unwrap_or_default(), dirty)
            });
            let merged = self.rt.get(&id).and_then(|r| r.pr.as_ref()).map(|p| p.state == "MERGED").unwrap_or(false);
            let mut close = info.is_none();
            if let Some((name, branch, dirty)) = info {
                egui::Modal::new(egui::Id::new("cleanup")).show(ctx, |ui| {
                    ui.set_width(440.0);
                    ui.label(RichText::new(trf!("Limpiar \"{name}\"", "Clean up \"{name}\"")).strong().size(16.0));
                    ui.add_space(6.0);
                    ui.label(trf!(
                        "Se detiene la sesión, se borra el worktree y la rama {branch}, y se quita el chat.",
                        "Stops the session, deletes the worktree and the branch {branch}, and removes the chat."
                    ));
                    if dirty {
                        ui.label(RichText::new(tr("Ojo: hay cambios sin commit que se van a perder.", "Careful: there are uncommitted changes that will be lost.")).color(NEED));
                    }
                    if !merged {
                        ui.label(RichText::new(tr("El PR no aparece como mergeado.", "The PR does not show as merged.")).small().color(MUTED));
                    }
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if ui.button(RichText::new(tr("Eliminar", "Delete")).color(NEED)).clicked() {
                            acts.push(Act::ConfirmCleanup(id.clone()));
                            close = true;
                        }
                        if ui.button(tr("Cancelar", "Cancel")).clicked() {
                            close = true;
                        }
                    });
                });
            }
            if close {
                self.cleanup = None;
            }
        }
        let mut nb_create = false;
        let mut nb_cancel = false;
        if let Some(nb) = &mut self.new_bot {
            let m = egui::Modal::new(egui::Id::new("new_bot")).show(ctx, |ui| {
                ui.set_width(460.0);
                let title = if nb.editing.is_some() { tr("Editar bot", "Edit bot") } else { tr("Nuevo bot líder", "New lead bot") };
                ui.label(RichText::new(title).strong().size(16.0));
                ui.add_space(6.0);
                ui.label(RichText::new(tr("Nombre", "Name")).small().color(MUTED));
                ui.add(egui::TextEdit::singleline(&mut nb.name).hint_text("Aceable Bot").desired_width(f32::INFINITY));
                ui.add_space(6.0);
                ui.label(RichText::new(tr("Cuenta de Claude con la que trabaja", "Claude account it works with")).small().color(MUTED));
                ui.horizontal(|ui| {
                    for a in &self.cfg.accounts {
                        let t = RichText::new(format!("claude-{}", a.name)).color(acct_color(&a.name));
                        if ui.radio(nb.account == a.name, t).clicked() {
                            nb.account = a.name.clone();
                        }
                    }
                });
                ui.add_space(6.0);
                ui.label(RichText::new(tr("Proyectos a los que puede delegar (ninguno marcado = todos)", "Projects it can delegate to (none checked = all)")).small().color(MUTED));
                egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                    for g in &self.cfg.groups {
                        if g.projects.is_empty() {
                            continue;
                        }
                        ui.label(RichText::new(&g.name).small().color(DIM));
                        for p in &g.projects {
                            let mut on = nb.projects.contains(&p.path);
                            if ui.checkbox(&mut on, format!("{}   (claude-{})", p.name, p.account)).changed() {
                                if on {
                                    nb.projects.push(p.path.clone());
                                } else {
                                    nb.projects.retain(|x| x != &p.path);
                                }
                            }
                        }
                    }
                });
                ui.add_space(6.0);
                ui.checkbox(&mut nb.worktree, tr("Cada tarea en su propio worktree (rama aparte)", "Each task in its own worktree (separate branch)"));
                ui.checkbox(&mut nb.approve, tr("Puede responder prompts de permiso", "Can answer permission prompts"));
                if nb.approve {
                    ui.label(RichText::new(tr("El bot podrá aceptar comandos en las tareas sin pasar por ti. Sus instrucciones le prohíben aprobar push, merge, deploy o borrados, pero es tu decisión.", "The bot will be able to accept commands in its tasks without going through you. Its instructions forbid approving push, merge, deploy or deletions, but it's your call.")).small().color(RUN));
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    let ok = if nb.editing.is_some() { tr("Guardar", "Save") } else { tr("Crear bot", "Create bot") };
                    if ui.button(RichText::new(ok).strong()).clicked() {
                        nb_create = true;
                    }
                    if ui.button(tr("Cancelar", "Cancel")).clicked() {
                        nb_cancel = true;
                    }
                });
            });
            if m.should_close() {
                nb_cancel = true;
            }
        }
        if nb_create {
            acts.push(Act::CreateBot);
        } else if nb_cancel {
            self.new_bot = None;
        }

        if self.pal {
            let q = self.pal_q.to_lowercase();
            let mut res: Vec<(String, String, Act)> = Vec::new();
            for g in &self.cfg.groups {
                for p in &g.projects {
                    if p.name.to_lowercase().contains(&q) {
                        res.push((trf!("PROYECTO   {}", "PROJECT   {}", p.name), g.name.clone(), Act::SelectProject(p.path.clone())));
                    }
                    for c in &p.chats {
                        if !q.is_empty() && c.name.to_lowercase().contains(&q) {
                            res.push((format!("CHAT          {}", c.name), p.name.clone(), Act::SelectChat(c.id.clone())));
                        }
                    }
                }
            }
            res.truncate(12);
            let mut pick: Option<usize> = None;
            let m = egui::Modal::new(egui::Id::new("palette")).show(ctx, |ui| {
                ui.set_width(520.0);
                let r = ui.add(egui::TextEdit::singleline(&mut self.pal_q).hint_text(tr("Proyecto o chat...", "Project or chat...")).desired_width(f32::INFINITY));
                if self.pal_focus {
                    r.request_focus();
                    self.pal_focus = false;
                }
                if ui.input(|i| i.key_pressed(Key::Enter)) && !res.is_empty() {
                    pick = Some(0);
                }
                ui.add_space(6.0);
                for (i, (label, sub, _)) in res.iter().enumerate() {
                    ui.horizontal(|ui| {
                        if ui.selectable_label(i == 0, RichText::new(label)).clicked() {
                            pick = Some(i);
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(RichText::new(sub).small().color(DIM));
                        });
                    });
                }
                if res.is_empty() {
                    ui.label(RichText::new(tr("Sin resultados", "No results")).color(DIM));
                }
            });
            if let Some(i) = pick {
                acts.push(res.swap_remove(i).2);
                self.pal = false;
            } else if m.should_close() {
                self.pal = false;
            }
        }

        let mut close_rename = false;
        if let Some((id, buf)) = &mut self.rename {
            let m = egui::Modal::new(egui::Id::new("rename")).show(ctx, |ui| {
                ui.set_width(320.0);
                ui.label(tr("Nombre del chat", "Chat name"));
                let r = ui.add(egui::TextEdit::singleline(buf).desired_width(f32::INFINITY));
                r.request_focus();
                ui.horizontal(|ui| {
                    if ui.button(tr("Guardar", "Save")).clicked() || ui.input(|i| i.key_pressed(Key::Enter)) {
                        acts.push(Act::Rename(id.clone(), buf.trim().to_string()));
                        close_rename = true;
                    }
                    if ui.button(tr("Cancelar", "Cancel")).clicked() {
                        close_rename = true;
                    }
                });
            });
            if m.should_close() {
                close_rename = true;
            }
        }
        if close_rename {
            self.rename = None;
            self.want_focus = true;
        }

        if self.confirm_revert {
            let m = egui::Modal::new(egui::Id::new("revert")).show(ctx, |ui| {
                ui.set_width(380.0);
                ui.label(RichText::new(tr("¿Revertir todos los cambios de este chat?", "Revert all changes in this chat?")).strong());
                ui.label(RichText::new(tr("Se descartan los cambios en archivos con seguimiento. No se puede deshacer.", "Changes to tracked files are discarded. This cannot be undone.")).small().color(MUTED));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button(RichText::new(tr("Revertir", "Revert")).color(NEED)).clicked() {
                        acts.push(Act::Revert);
                        self.confirm_revert = false;
                    }
                    if ui.button(tr("Cancelar", "Cancel")).clicked() {
                        self.confirm_revert = false;
                    }
                });
            });
            if m.should_close() {
                self.confirm_revert = false;
            }
        }

        if self.upd_open {
            let mut open = true;
            let upd = self.upd.lock().map(|u| u.clone()).unwrap_or_default();
            let mut start = false;
            let mut restart = false;
            egui::Window::new(tr("Actualizar tonycode", "Update tonycode"))
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.set_width(780.0);
                    if let Upd::Available(commits) = &upd {
                        ui.label(RichText::new(trf!("{} commits nuevos en el repo:", "{} new commits in the repo:", commits.len())).color(MUTED));
                        for c in commits.iter().take(12) {
                            ui.label(RichText::new(c).small().monospace());
                        }
                    }
                    ui.add_space(8.0);
                    match &mut self.upd_term {
                        None => {
                            ui.label(RichText::new(tr("Se hará git pull, se compilará y se reinstalará la app. Tus chats se retoman solos con --resume al volver a abrir.", "It will git pull, build and reinstall the app. Your chats resume automatically with --resume when it reopens.")).small().color(DIM));
                            ui.add_space(6.0);
                            if ui.button(RichText::new(tr("Actualizar ahora", "Update now")).strong()).clicked() {
                                start = true;
                            }
                        }
                        Some(t) => {
                            let alive = t.is_alive();
                            let ok = t.screen_text().contains("TONYCODE_UPDATE_OK");
                            ui.allocate_ui(vec2(780.0, 340.0), |ui| {
                                ui.set_min_size(vec2(780.0, 340.0));
                                let st = term::Style { size: 12.0, line: 1.1, cursor: term::CursorKind::Bar };
                                t.ui(ui, &st, vec![], false);
                            });
                            ui.add_space(6.0);
                            if alive {
                                ui.label(RichText::new(tr("Actualizando... (la compilación tarda un par de minutos)", "Updating... (the build takes a couple of minutes)")).small().color(RUN));
                            } else if ok {
                                let live = self.rt.values().filter(|r| r.term.as_ref().map(|t| t.is_alive()).unwrap_or(false)).count();
                                if live == 0 {
                                    ui.label(RichText::new(tr("Listo. Reiniciando...", "Done. Restarting...")).color(OK));
                                    restart = true;
                                } else {
                                    ui.label(
                                        RichText::new(trf!("Listo. Tienes {live} sesiones abiertas: se retoman solas al reiniciar.", "Done. You have {live} open sessions: they resume on restart.")).color(OK),
                                    );
                                    if ui.button(RichText::new(tr("Reiniciar tonycode", "Restart tonycode")).strong()).clicked() {
                                        restart = true;
                                    }
                                }
                            } else {
                                ui.label(RichText::new(tr("La actualización falló. Revisa la salida de arriba.", "The update failed. Check the output above.")).color(NEED));
                            }
                        }
                    }
                });
            if start {
                self.start_update(ctx);
            }
            if restart {
                self.cfg.save();
                self.rt.clear();
                updater::relaunch();
            }
            if !open {
                self.upd_open = false;
                if self.upd_term.as_ref().map(|t| !t.is_alive()).unwrap_or(false) {
                    self.upd_term = None;
                }
            }
        }

        if self.gh_open {
            let mut open = true;
            let cur = self.current_gh();
            egui::Window::new(tr("Cuenta de GitHub activa", "Active GitHub account"))
                .anchor(Align2::RIGHT_BOTTOM, [-12.0, -34.0])
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.set_width(380.0);
                    if self.gh_hosts.is_empty() {
                        ui.label(RichText::new(tr("No encontré hosts de GitHub en ~/.ssh/config", "No GitHub hosts found in ~/.ssh/config")).color(MUTED));
                    }
                    for h in &self.gh_hosts {
                        let on = cur.as_deref() == Some(h.alias.as_str());
                        ui.horizontal(|ui| {
                            if ui.radio(on, RichText::new(h.label()).strong()).clicked() {
                                acts.push(Act::SetGh(h.alias.clone()));
                            }
                            ui.label(RichText::new(&h.alias).small().monospace().color(MUTED));
                        });
                        ui.label(RichText::new(format!("      {}", h.key)).small().monospace().color(DIM));
                    }
                    ui.separator();
                    let proj = self.project.as_ref().and_then(|p| self.cfg.project(p)).map(|p| p.name.clone());
                    ui.label(
                        RichText::new(match proj {
                            Some(n) => trf!("Al elegir, se aplica git config core.sshCommand en {n}", "Choosing one sets git config core.sshCommand in {n}"),
                            None => tr("Elige un proyecto para aplicarla en su repo", "Pick a project to apply it to its repo").into(),
                        })
                        .small()
                        .color(MUTED),
                    );
                    if ui.small_button(tr("↻ Releer ~/.ssh/config", "↻ Reload ~/.ssh/config")).clicked() {
                        self.gh_hosts = ssh::github_hosts();
                    }
                });
            if !open {
                self.gh_open = false;
            }
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let mut acts = Vec::new();
        self.shortcuts(ctx, &mut acts);
        self.grab_term_input(ctx);
        self.scan(ctx);
        self.after_check(ctx);
        self.process_events();
        self.drain_bg();
        self.pr_poll(ctx);
        self.process_inbox(ctx);
        self.write_bot_status();
        self.top_bar(ctx, &mut acts);
        self.status_bar(ctx);
        self.sidebar(ctx, &mut acts);
        self.central(ctx, &mut acts);
        self.modals(ctx, &mut acts);
        for a in acts {
            self.apply(a, ctx);
        }
        if self.rt.values().any(|r| r.term.is_some()) {
            ctx.request_repaint_after(Duration::from_millis(700));
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.cfg.save();
        self.rt.clear();
    }
}

/// terminal-notifier (Homebrew), si está: permite mostrar la imagen del proyecto.
#[cfg(target_os = "macos")]
fn terminal_notifier() -> Option<PathBuf> {
    ["/opt/homebrew/bin/terminal-notifier", "/usr/local/bin/terminal-notifier"].iter().map(PathBuf::from).find(|p| p.exists())
}

/// Notificación con título (proyecto o bot) y, si se puede, su ícono.
fn notify_rich(title: &str, msg: &str, image: Option<&Path>) {
    #[cfg(target_os = "macos")]
    {
        if let Some(tn) = terminal_notifier() {
            let mut cmd = std::process::Command::new(tn);
            let group = format!("tonycode-{title}");
            cmd.args(["-title", "tonycode", "-subtitle", title, "-message", msg, "-group", group.as_str()]);
            if let Some(img) = image {
                let img = img.to_string_lossy().to_string();
                cmd.args(["-contentImage", img.as_str()]);
            }
            if cmd.spawn().is_ok() {
                return;
            }
        }
        let q = |s: &str| s.replace('\\', "").replace('"', "'");
        let _ = std::process::Command::new("osascript")
            .args(["-e", &format!("display notification \"{}\" with title \"tonycode\" subtitle \"{}\"", q(msg), q(title))])
            .spawn();
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (title, msg, image);
    }
}

#[allow(dead_code)]
fn notify(msg: &str) {
    #[cfg(target_os = "macos")]
    {
        let m = msg.replace('"', "'");
        let _ = std::process::Command::new("osascript")
            .args(["-e", &format!("display notification \"{m}\" with title \"tonycode\"")])
            .spawn();
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = msg;
    }
}

/// Fuentes monoespaciadas que se buscan en el sistema, en orden de preferencia para "auto".
/// Cada una: (nombre visible, [regular, negrita, cursiva, negrita cursiva]) con (ruta, índice en .ttc).
fn font_catalog() -> Vec<(&'static str, [(String, u32); 4])> {
    let home = config::home();
    let lib = |f: &str| home.join("Library/Fonts").join(f).to_string_lossy().to_string();
    let sys = |f: &str| format!("/Library/Fonts/{f}");
    let term = |f: &str| format!("/System/Applications/Utilities/Terminal.app/Contents/Resources/Fonts/{f}");
    vec![
        ("MesloLGS NF", [
            (lib("MesloLGS NF Regular.ttf"), 0), (lib("MesloLGS NF Bold.ttf"), 0),
            (lib("MesloLGS NF Italic.ttf"), 0), (lib("MesloLGS NF Bold Italic.ttf"), 0)]),
        ("JetBrainsMono Nerd Font", [
            (lib("JetBrainsMonoNerdFont-Regular.ttf"), 0), (lib("JetBrainsMonoNerdFont-Bold.ttf"), 0),
            (lib("JetBrainsMonoNerdFont-Italic.ttf"), 0), (lib("JetBrainsMonoNerdFont-BoldItalic.ttf"), 0)]),
        ("JetBrains Mono", [
            (lib("JetBrainsMono-Regular.ttf"), 0), (lib("JetBrainsMono-Bold.ttf"), 0),
            (lib("JetBrainsMono-Italic.ttf"), 0), (lib("JetBrainsMono-BoldItalic.ttf"), 0)]),
        ("SF Mono", [
            (term("SFMono-Regular.otf"), 0), (term("SFMono-Bold.otf"), 0),
            (term("SFMono-RegularItalic.otf"), 0), (term("SFMono-BoldItalic.otf"), 0)]),
        ("SF Mono ", [
            (sys("SF-Mono-Regular.otf"), 0), (sys("SF-Mono-Bold.otf"), 0),
            (sys("SF-Mono-RegularItalic.otf"), 0), (sys("SF-Mono-BoldItalic.otf"), 0)]),
        ("Menlo", [
            ("/System/Library/Fonts/Menlo.ttc".into(), 0), ("/System/Library/Fonts/Menlo.ttc".into(), 1),
            ("/System/Library/Fonts/Menlo.ttc".into(), 2), ("/System/Library/Fonts/Menlo.ttc".into(), 3)]),
    ]
}

/// Fuentes de la lista que existen en este equipo.
pub fn available_fonts() -> Vec<&'static str> {
    let mut v: Vec<&'static str> = font_catalog()
        .into_iter()
        .filter(|(_, f)| std::path::Path::new(&f[0].0).exists())
        .map(|(n, _)| n.trim_end())
        .collect();
    v.dedup();
    v
}

/// Carga fuentes: la monoespaciada elegida (con negrita/cursiva), respaldo de símbolos y emoji.
fn setup_fonts(ctx: &egui::Context, wanted: &str) -> String {
    let mut fonts = egui::FontDefinitions::default();
    let mut chosen = String::from("Hack");
    let mut styles: [Option<String>; 4] = [None, None, None, None];
    for (name, files) in font_catalog() {
        if !std::path::Path::new(&files[0].0).exists() {
            continue;
        }
        if wanted != "auto" && name.trim_end() != wanted {
            continue;
        }
        for (i, (path, idx)) in files.iter().enumerate() {
            let path = if std::path::Path::new(path).exists() { path.clone() } else { files[0].0.clone() };
            let idx = if std::path::Path::new(&files[i].0).exists() { *idx } else { files[0].1 };
            if let Ok(bytes) = std::fs::read(&path) {
                let key = format!("term-{i}");
                let mut fd = egui::FontData::from_owned(bytes);
                fd.index = idx;
                fonts.font_data.insert(key.clone(), std::sync::Arc::new(fd));
                styles[i] = Some(key);
            }
        }
        chosen = name.trim_end().to_string();
        break;
    }
    // Respaldo de símbolos embebido (✻ ❯ ✓ ⚠ ★ ...): no depende de las fuentes del sistema.
    fonts.font_data.insert(
        "tony-sym-mono".into(),
        std::sync::Arc::new(egui::FontData::from_static(include_bytes!("../assets/TonySymbolsMono.ttf"))),
    );
    fonts.font_data.insert(
        "tony-sym".into(),
        std::sync::Arc::new(egui::FontData::from_static(include_bytes!("../assets/TonySymbols.ttf"))),
    );
    for (name, path) in [("symbols", "/System/Library/Fonts/Apple Symbols.ttf"), ("sfns", "/System/Library/Fonts/SFNS.ttf")] {
        if let Ok(bytes) = std::fs::read(path) {
            fonts.font_data.insert(name.into(), std::sync::Arc::new(egui::FontData::from_owned(bytes)));
        }
    }
    let has = |n: &str, f: &egui::FontDefinitions| f.font_data.contains_key(n);
    // Cadena de respaldo común
    let mut fallback: Vec<String> = vec!["Hack".into(), "tony-sym-mono".into(), "tony-sym".into()];
    if has("symbols", &fonts) {
        fallback.push("symbols".into());
    }
    fallback.push("NotoEmoji-Regular".into());
    fallback.push("emoji-icon-font".into());
    let mono_main = styles[0].clone();
    let fam = |main: Option<String>| -> Vec<String> {
        let mut v = Vec::new();
        if let Some(m) = main {
            v.push(m);
        }
        v.extend(fallback.iter().cloned());
        v
    };
    fonts.families.insert(egui::FontFamily::Monospace, fam(mono_main.clone()));
    fonts.families.insert(egui::FontFamily::Name("tc-bold".into()), fam(styles[1].clone().or(mono_main.clone())));
    fonts.families.insert(egui::FontFamily::Name("tc-italic".into()), fam(styles[2].clone().or(mono_main.clone())));
    fonts.families.insert(egui::FontFamily::Name("tc-bolditalic".into()), fam(styles[3].clone().or(mono_main.clone())));
    // Interfaz: SF (si existe) + respaldo
    let prop = fonts.families.entry(egui::FontFamily::Proportional).or_default();
    let mut pv: Vec<String> = Vec::new();
    if std::path::Path::new("/System/Library/Fonts/SFNS.ttf").exists() {
        pv.push("sfns".into());
    }
    pv.extend(prop.iter().cloned());
    for extra in ["tony-sym", "tony-sym-mono"] {
        if !pv.iter().any(|x| x == extra) {
            let at = pv.iter().position(|n| n == "Ubuntu-Light").map(|i| i + 1).unwrap_or(pv.len());
            pv.insert(at, extra.into());
        }
    }
    fonts.families.insert(egui::FontFamily::Proportional, pv);
    ctx.set_fonts(fonts);
    chosen
}

fn setup_style(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = PANEL;
    v.window_fill = PANEL;
    v.extreme_bg_color = FIELD;
    v.faint_bg_color = HEAD;
    v.window_stroke = egui::Stroke::new(1.0_f32, LINE);
    v.selection.bg_fill = SEL;
    v.selection.stroke = egui::Stroke::new(1.0_f32, TEXT);
    v.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, LINE);
    v.widgets.inactive.weak_bg_fill = Color32::from_rgb(0x1E, 0x20, 0x24);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(0x26, 0x29, 0x2F);
    v.widgets.active.weak_bg_fill = SEL;
    v.override_text_color = None;
    ctx.set_visuals(v);
    ctx.style_mut(|s| {
        s.spacing.item_spacing = vec2(6.0, 4.0);
        s.spacing.button_padding = vec2(8.0, 3.0);
        // Borde de los paneles más fácil de agarrar para redimensionar.
        s.interaction.resize_grab_radius_side = 8.0;
    });
}

/// Recorta un texto a `n` caracteres con "…".
fn ellip(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(n.saturating_sub(1)).collect::<String>().trim_end())
    }
}

/// Sub agentes para mostrar: primero los que corren, luego los terminados más recientes.
fn agents_for_display(ag: &[claude::Agent], max: usize) -> (Vec<claude::Agent>, usize) {
    let mut v: Vec<claude::Agent> = ag.iter().rev().filter(|a| !a.done).cloned().collect();
    v.extend(ag.iter().rev().filter(|a| a.done).cloned());
    let hidden = v.len().saturating_sub(max);
    v.truncate(max);
    (v, hidden)
}

fn chrono_now() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let d = secs % 86400;
    format!("{:02}:{:02}:{:02} UTC", d / 3600, (d / 60) % 60, d % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ellip_cuts_with_ellipsis() {
        assert_eq!(ellip("hola", 10), "hola");
        assert_eq!(ellip("Fresh review of integrity", 8), "Fresh r…");
        assert_eq!(ellip("ñandú ñandú", 6).chars().count(), 6);
    }

    #[test]
    fn agents_running_first_and_capped() {
        let a = |id: &str, done: bool| claude::Agent { id: id.into(), kind: String::new(), desc: id.into(), done };
        let ag = vec![a("1", true), a("2", false), a("3", true), a("4", false), a("5", false)];
        let (v, hidden) = agents_for_display(&ag, 3);
        let ids: Vec<&str> = v.iter().map(|x| x.id.as_str()).collect();
        assert_eq!(ids, vec!["5", "4", "2"]);
        assert_eq!(hidden, 2);
    }
}
