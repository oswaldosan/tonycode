//! Pruebas de las piezas sin interfaz: protocolo del daemon, terminal, git, bots, actualizador.

use egui::{Key, Modifiers};

#[test]
fn frames_round_trip() {
    let mut buf = Vec::new();
    crate::daemon::write_frame(&mut buf, crate::daemon::OUTPUT, b"hola \x1b[31m").unwrap();
    crate::daemon::write_frame(&mut buf, crate::daemon::EXITED, b"").unwrap();
    let mut r = std::io::Cursor::new(buf);
    let (t, d) = crate::daemon::read_frame(&mut r).unwrap();
    assert_eq!((t, d.as_slice()), (crate::daemon::OUTPUT, &b"hola \x1b[31m"[..]));
    let (t, d) = crate::daemon::read_frame(&mut r).unwrap();
    assert_eq!((t, d.len()), (crate::daemon::EXITED, 0));
    assert!(crate::daemon::read_frame(&mut r).is_err());
}

#[test]
fn key_bytes_basics() {
    use crate::term::key_bytes;
    let none = Modifiers::NONE;
    assert_eq!(key_bytes(Key::Enter, none, false).unwrap(), b"\r");
    assert_eq!(key_bytes(Key::Enter, Modifiers::SHIFT, false).unwrap(), b"\x1b\r");
    assert_eq!(key_bytes(Key::ArrowUp, none, false).unwrap(), b"\x1b[A");
    assert_eq!(key_bytes(Key::ArrowUp, none, true).unwrap(), b"\x1bOA");
    assert_eq!(key_bytes(Key::C, Modifiers::CTRL, false).unwrap(), vec![3]);
    assert_eq!(key_bytes(Key::Tab, Modifiers::SHIFT, false).unwrap(), b"\x1b[Z");
    assert!(key_bytes(Key::C, Modifiers::MAC_CMD, false).is_none());
}

#[test]
fn token_and_links() {
    use crate::term::{classify, token_at, Link};
    let line = "  Ver https://github.com/oswaldosan/tonycode/pull/3. y src/main.rs:12:4 listo";
    assert_eq!(token_at(line, 10).as_deref(), Some("https://github.com/oswaldosan/tonycode/pull/3"));
    assert_eq!(token_at(line, 0), None);
    let dir = std::env::temp_dir().join("tc-links");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/main.rs"), "fn main() {}").unwrap();
    let col = line.find("src/").unwrap() + 2;
    let tok = token_at(line, col).unwrap();
    assert_eq!(tok, "src/main.rs:12:4");
    match classify(&tok, &dir) {
        Some(Link::File(p)) => assert_eq!(p, dir.join("src/main.rs")),
        _ => panic!("no reconoció el archivo"),
    }
    assert!(matches!(classify("https://x.y", &dir), Some(Link::Url(_))));
    assert!(classify("no-existe.rs", &dir).is_none());
}

#[test]
fn search_finds_all() {
    use crate::term::{find_all, find_in_line};
    assert_eq!(find_in_line("paso 1 listo, paso 2", "paso"), vec![0, 14]);
    assert_eq!(find_in_line("ñaño paso", "paso"), vec![5]);
    let lines = vec!["Hola".to_string(), "nada".into(), "hola HOLA".into()];
    assert_eq!(find_all(&lines, "hola"), vec![(0, 0), (2, 0), (2, 5)]);
}

#[test]
fn search_scrolls_history() {
    let ctx = egui::Context::default();
    let mut t = crate::term::Term::spawn_local(
        "/bin/sh",
        &["-c".into(), "for i in $(seq 1 120); do echo linea $i; done; echo fin-unico; sleep 2".into()],
        std::path::Path::new("/tmp"),
        &[],
        ctx,
    )
    .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(700));
    t.search = "linea 7".into();
    t.search_step(true);
    // linea 7 y linea 70..79: 11 resultados
    assert_eq!(t.search_hits, 11);
    t.search = "linea 3".into();
    t.search_step(true);
    assert!(t.parser.lock().unwrap().screen().scrollback() > 0, "debió subir al historial");
    t.search_close();
    assert_eq!(t.parser.lock().unwrap().screen().scrollback(), 0);
}

#[test]
fn pr_json() {
    let pr = crate::git::parse_pr(r#"{"state":"OPEN","url":"https://github.com/a/b/pull/1"}"#).unwrap();
    assert_eq!(pr.state, "OPEN");
    assert!(crate::git::parse_pr("no json").is_none());
    assert_eq!(crate::git::q("it's"), r#"'it'\''s'"#);
}

#[test]
fn wait_done_logic() {
    use crate::bots::{waiting_done, TaskStatus};
    let t = |s: &str| TaskStatus { id: "x".into(), project: String::new(), title: String::new(), state: s.into(), branch: String::new(), cwd: String::new(), agents_running: 0, last_lines: vec![] };
    let (a, b, c) = (t("idle"), t("needs"), t("running"));
    assert!(waiting_done(&[&a, &b]));
    assert!(!waiting_done(&[&a, &c]));
}

#[test]
fn task_diff_shows_changes() {
    let dir = std::env::temp_dir().join(format!("tc-diff-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let g = |a: &[&str]| crate::git::run(&dir, a).unwrap();
    g(&["init", "-q"]);
    g(&["-c", "user.email=t@t", "-c", "user.name=t", "commit", "-q", "--allow-empty", "-m", "init"]);
    std::fs::write(dir.join("a.txt"), "hola\n").unwrap();
    g(&["add", "a.txt"]);
    let out = crate::bots::task_diff(&dir, 50);
    assert!(out.contains("a.txt"), "{out}");
    assert!(out.contains("+hola"), "{out}");
}

#[test]
fn update_script_is_valid_shell() {
    let s = crate::updater::update_script(std::path::Path::new("/tmp/it's here"));
    assert!(s.contains("TONYCODE_UPDATE_OK"));
    assert!(s.contains("releases/download/b-$SHA"));
    let f = std::env::temp_dir().join("tc-update.sh");
    std::fs::write(&f, &s).unwrap();
    let ok = std::process::Command::new("bash").arg("-n").arg(&f).status().unwrap().success();
    assert!(ok, "script inválido:\n{s}");
}
