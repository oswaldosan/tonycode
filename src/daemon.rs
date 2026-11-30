//! Daemon de sesiones: un proceso de fondo dueño de las PTY. Las sesiones de Claude siguen
//! vivas aunque cierres o actualices tonycode; al volver, la app se reconecta y recupera la pantalla.
//!
//! Protocolo por socket Unix, tramas: [tipo u8][largo u32 BE][datos].

use crate::config;
use crate::log::log;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

#[cfg(unix)]
use std::os::unix::net::{UnixListener, UnixStream};

// cliente -> daemon
pub const SPAWN: u8 = 1;
pub const ATTACH: u8 = 2;
pub const INPUT: u8 = 3;
pub const RESIZE: u8 = 4;
pub const KILL: u8 = 5;
pub const LIST: u8 = 6;
pub const HELLO: u8 = 7;
pub const SHUTDOWN: u8 = 8;
// daemon -> cliente
pub const OK: u8 = 10;
pub const OUTPUT: u8 = 11;
pub const EXITED: u8 = 12;
pub const ERR: u8 = 13;
pub const LIST_R: u8 = 14;
pub const BACKLOG: u8 = 15;
pub const HELLO_R: u8 = 16;

/// Versión del protocolo. Si cambia, un daemon viejo sin sesiones se reemplaza.
pub const PROTO: &str = "1";
const BACKLOG_CAP: usize = 1_500_000;

pub fn sock_path() -> PathBuf {
    config::app_dir().join("daemon.sock")
}

pub fn write_frame(w: &mut impl Write, t: u8, data: &[u8]) -> std::io::Result<()> {
    let mut buf = Vec::with_capacity(5 + data.len());
    buf.push(t);
    buf.extend_from_slice(&(data.len() as u32).to_be_bytes());
    buf.extend_from_slice(data);
    w.write_all(&buf)?;
    w.flush()
}

pub fn read_frame(r: &mut impl Read) -> std::io::Result<(u8, Vec<u8>)> {
    let mut h = [0u8; 5];
    r.read_exact(&mut h)?;
    let len = u32::from_be_bytes([h[1], h[2], h[3], h[4]]) as usize;
    if len > 64 * 1024 * 1024 {
        return Err(std::io::Error::other("trama demasiado grande"));
    }
    let mut d = vec![0u8; len];
    r.read_exact(&mut d)?;
    Ok((h[0], d))
}

#[derive(Serialize, Deserialize, Clone)]
pub struct SpawnReq {
    pub key: String,
    pub program: String,
    pub args: Vec<String>,
    pub cwd: String,
    pub env: Vec<(String, String)>,
    pub rows: u16,
    pub cols: u16,
    /// Si ya existe una sesión con esta clave: false = reconectarse, true = cerrarla y crear otra.
    #[serde(default)]
    pub fresh: bool,
}

#[derive(Serialize, Deserialize, Default)]
pub struct Hello {
    pub proto: String,
    pub version: String,
    pub sessions: usize,
}

// ------------------------------------------------------------------ servidor

#[cfg(unix)]
struct Session {
    writer: Mutex<Box<dyn Write + Send>>,
    master: Mutex<Box<dyn portable_pty::MasterPty + Send>>,
    child: Mutex<Box<dyn portable_pty::Child + Send + Sync>>,
    /// Salida reciente (para repintar al reconectarse) y suscriptores, bajo el mismo candado.
    out: Mutex<(VecDeque<u8>, Vec<UnixStream>)>,
    alive: AtomicBool,
}

#[cfg(unix)]
fn sessions() -> &'static Mutex<HashMap<String, Arc<Session>>> {
    static S: OnceLock<Mutex<HashMap<String, Arc<Session>>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(HashMap::new()))
}

static CLIENTS: AtomicUsize = AtomicUsize::new(0);

fn version() -> String {
    format!("{} {}", env!("CARGO_PKG_VERSION"), env!("TONYCODE_COMMIT"))
}

/// `tonycode daemon`
#[cfg(unix)]
pub fn run() -> i32 {
    use std::os::unix::fs::PermissionsExt;
    let path = sock_path();
    let _ = std::fs::create_dir_all(config::app_dir());
    if UnixStream::connect(&path).is_ok() {
        return 0; // ya hay uno corriendo
    }
    let _ = std::fs::remove_file(&path);
    let listener = match UnixListener::bind(&path) {
        Ok(l) => l,
        Err(e) => {
            log(format!("daemon: no pude abrir el socket: {e}"));
            return 1;
        }
    };
    let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    log(format!("daemon iniciado ({})", version()));
    // Se apaga solo si pasa 1 hora sin sesiones ni clientes.
    std::thread::spawn(|| {
        let mut idle = 0;
        loop {
            std::thread::sleep(Duration::from_secs(60));
            let n = sessions().lock().map(|s| s.len()).unwrap_or(0);
            if n == 0 && CLIENTS.load(Ordering::SeqCst) == 0 {
                idle += 1;
                if idle >= 60 {
                    log("daemon: sin sesiones por 1 hora, me apago");
                    let _ = std::fs::remove_file(sock_path());
                    std::process::exit(0);
                }
            } else {
                idle = 0;
            }
        }
    });
    for s in listener.incoming().flatten() {
        std::thread::spawn(move || handle(s));
    }
    0
}

#[cfg(unix)]
fn handle(mut s: UnixStream) {
    CLIENTS.fetch_add(1, Ordering::SeqCst);
    let mut bound: Option<Arc<Session>> = None;
    while let Ok((t, d)) = read_frame(&mut s) {
        match t {
            HELLO => {
                let n = sessions().lock().map(|m| m.len()).unwrap_or(0);
                let h = Hello { proto: PROTO.into(), version: version(), sessions: n };
                let _ = write_frame(&mut s, HELLO_R, serde_json::to_string(&h).unwrap_or_default().as_bytes());
            }
            LIST => {
                let keys: Vec<String> = sessions()
                    .lock()
                    .map(|m| m.iter().filter(|(_, v)| v.alive.load(Ordering::SeqCst)).map(|(k, _)| k.clone()).collect())
                    .unwrap_or_default();
                let _ = write_frame(&mut s, LIST_R, serde_json::to_string(&keys).unwrap_or_default().as_bytes());
            }
            SHUTDOWN => {
                if sessions().lock().map(|m| m.is_empty()).unwrap_or(false) {
                    log("daemon: apagado pedido por la app");
                    let _ = std::fs::remove_file(sock_path());
                    std::process::exit(0);
                }
            }
            SPAWN => {
                let Ok(req) = serde_json::from_slice::<SpawnReq>(&d) else {
                    let _ = write_frame(&mut s, ERR, b"solicitud invalida");
                    continue;
                };
                let existing = sessions().lock().ok().and_then(|m| m.get(&req.key).cloned()).filter(|x| x.alive.load(Ordering::SeqCst));
                let (sess, existed) = match existing {
                    Some(x) if !req.fresh => (x, true),
                    other => {
                        if let Some(old) = other {
                            kill_session(&req.key, &old);
                        }
                        match create(&req) {
                            Ok(x) => (x, false),
                            Err(e) => {
                                log(format!("daemon: no pude crear la sesion {}: {e}", req.key));
                                let _ = write_frame(&mut s, ERR, e.as_bytes());
                                continue;
                            }
                        }
                    }
                };
                let _ = write_frame(&mut s, OK, if existed { b"existed" } else { b"new" });
                subscribe(&sess, &s);
                bound = Some(sess);
            }
            ATTACH => {
                let key = String::from_utf8_lossy(&d).to_string();
                match sessions().lock().ok().and_then(|m| m.get(&key).cloned()).filter(|x| x.alive.load(Ordering::SeqCst)) {
                    Some(sess) => {
                        let _ = write_frame(&mut s, OK, b"existed");
                        subscribe(&sess, &s);
                        bound = Some(sess);
                    }
                    None => {
                        let _ = write_frame(&mut s, ERR, b"no existe");
                    }
                }
            }
            INPUT => {
                if let Some(b) = &bound {
                    if let Ok(mut w) = b.writer.lock() {
                        let _ = w.write_all(&d);
                        let _ = w.flush();
                    }
                }
            }
            RESIZE => {
                if let (Some(b), Ok(v)) = (&bound, serde_json::from_slice::<(u16, u16)>(&d)) {
                    if let Ok(m) = b.master.lock() {
                        let _ = m.resize(portable_pty::PtySize { rows: v.0.max(1), cols: v.1.max(1), pixel_width: 0, pixel_height: 0 });
                    }
                }
            }
            KILL => {
                if let Some(b) = bound.take() {
                    let key = sessions().lock().ok().and_then(|m| m.iter().find(|(_, v)| Arc::ptr_eq(v, &b)).map(|(k, _)| k.clone()));
                    if let Some(k) = key {
                        kill_session(&k, &b);
                    }
                }
            }
            _ => {}
        }
    }
    CLIENTS.fetch_sub(1, Ordering::SeqCst);
}

#[cfg(unix)]
fn kill_session(key: &str, s: &Arc<Session>) {
    if let Ok(mut c) = s.child.lock() {
        let _ = c.kill();
    }
    s.alive.store(false, Ordering::SeqCst);
    if let Ok(mut m) = sessions().lock() {
        if m.get(key).map(|x| Arc::ptr_eq(x, s)).unwrap_or(false) {
            m.remove(key);
        }
    }
}

#[cfg(unix)]
fn subscribe(sess: &Arc<Session>, s: &UnixStream) {
    let Ok(mut sub) = s.try_clone() else { return };
    let _ = sub.set_write_timeout(Some(Duration::from_secs(2)));
    if let Ok(mut out) = sess.out.lock() {
        let backlog: Vec<u8> = out.0.iter().copied().collect();
        if write_frame(&mut sub, BACKLOG, &backlog).is_ok() {
            out.1.push(sub);
        }
    }
}

#[cfg(unix)]
fn create(req: &SpawnReq) -> Result<Arc<Session>, String> {
    use portable_pty::{CommandBuilder, PtySize, native_pty_system};
    let pair = native_pty_system()
        .openpty(PtySize { rows: req.rows.max(5), cols: req.cols.max(20), pixel_width: 0, pixel_height: 0 })
        .map_err(|e| e.to_string())?;
    let mut cmd = CommandBuilder::new(&req.program);
    cmd.args(&req.args);
    cmd.cwd(&req.cwd);
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");
    for (k, v) in &req.env {
        cmd.env(k, v);
    }
    let child = pair.slave.spawn_command(cmd).map_err(|e| e.to_string())?;
    drop(pair.slave);
    let mut reader = pair.master.try_clone_reader().map_err(|e| e.to_string())?;
    let writer = pair.master.take_writer().map_err(|e| e.to_string())?;
    let sess = Arc::new(Session {
        writer: Mutex::new(writer),
        master: Mutex::new(pair.master),
        child: Mutex::new(child),
        out: Mutex::new((VecDeque::new(), Vec::new())),
        alive: AtomicBool::new(true),
    });
    if let Ok(mut m) = sessions().lock() {
        m.insert(req.key.clone(), sess.clone());
    }
    let key = req.key.clone();
    let s2 = sess.clone();
    std::thread::spawn(move || {
        let mut buf = [0u8; 16384];
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if let Ok(mut out) = s2.out.lock() {
                        out.0.extend(&buf[..n]);
                        let extra = out.0.len().saturating_sub(BACKLOG_CAP);
                        if extra > 0 {
                            out.0.drain(..extra);
                        }
                        out.1.retain_mut(|sub| write_frame(sub, OUTPUT, &buf[..n]).is_ok());
                    }
                }
            }
        }
        s2.alive.store(false, Ordering::SeqCst);
        if let Ok(mut c) = s2.child.lock() {
            let _ = c.wait();
        }
        if let Ok(mut out) = s2.out.lock() {
            for sub in out.1.iter_mut() {
                let _ = write_frame(sub, EXITED, b"");
            }
            out.1.clear();
        }
        if let Ok(mut m) = sessions().lock() {
            if m.get(&key).map(|x| Arc::ptr_eq(x, &s2)).unwrap_or(false) {
                m.remove(&key);
            }
        }
    });
    Ok(sess)
}

// ------------------------------------------------------------------ cliente

static SPAWNED: AtomicBool = AtomicBool::new(false);

/// Conecta con el daemon; si no está corriendo, lo arranca (una vez por ejecución).
#[cfg(unix)]
pub fn connect() -> Option<UnixStream> {
    if std::env::var("TONYCODE_NO_DAEMON").is_ok() {
        return None;
    }
    if let Ok(s) = UnixStream::connect(sock_path()) {
        return Some(s);
    }
    if !SPAWNED.swap(true, Ordering::SeqCst) {
        start_daemon();
    }
    for _ in 0..40 {
        std::thread::sleep(Duration::from_millis(50));
        if let Ok(s) = UnixStream::connect(sock_path()) {
            return Some(s);
        }
    }
    log("no pude conectar con el daemon de sesiones; uso sesiones locales");
    None
}

#[cfg(unix)]
fn start_daemon() {
    use std::os::unix::process::CommandExt;
    let Ok(exe) = std::env::current_exe() else { return };
    let r = std::process::Command::new(exe)
        .arg("daemon")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .process_group(0)
        .spawn();
    if let Err(e) = r {
        log(format!("no pude arrancar el daemon: {e}"));
    }
}

/// Pide algo simple al daemon y devuelve la respuesta.
#[cfg(unix)]
fn ask(t: u8, d: &[u8], expect: u8) -> Option<Vec<u8>> {
    let mut s = UnixStream::connect(sock_path()).ok()?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
    write_frame(&mut s, t, d).ok()?;
    let (rt, rd) = read_frame(&mut s).ok()?;
    (rt == expect).then_some(rd)
}

/// Al abrir la app: si el daemon que corre es de otra versión de protocolo y no tiene
/// sesiones, lo reemplaza por uno nuevo.
#[cfg(unix)]
pub fn ensure_fresh() {
    if std::env::var("TONYCODE_NO_DAEMON").is_ok() {
        return;
    }
    if let Some(d) = ask(HELLO, b"", HELLO_R) {
        if let Ok(h) = serde_json::from_slice::<Hello>(&d) {
            if h.proto != PROTO && h.sessions == 0 {
                log(format!("daemon con protocolo {} lo reemplazo por {}", h.proto, PROTO));
                let _ = ask(SHUTDOWN, b"", 255);
                std::thread::sleep(Duration::from_millis(200));
            }
        }
    }
}

/// Sesiones vivas en el daemon (sin arrancarlo si no existe).
#[cfg(unix)]
pub fn list() -> Vec<String> {
    if std::env::var("TONYCODE_NO_DAEMON").is_ok() {
        return vec![];
    }
    ask(LIST, b"", LIST_R).and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default()
}

#[cfg(unix)]
pub fn hello() -> Option<Hello> {
    ask(HELLO, b"", HELLO_R).and_then(|d| serde_json::from_slice(&d).ok())
}

#[cfg(not(unix))]
pub fn run() -> i32 {
    1
}
#[cfg(not(unix))]
pub fn ensure_fresh() {}
#[cfg(not(unix))]
pub fn list() -> Vec<String> {
    vec![]
}
#[cfg(not(unix))]
pub fn hello() -> Option<Hello> {
    None
}
