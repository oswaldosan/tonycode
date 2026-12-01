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
fn find_transcript_and_matches() {
    use crate::find::{matches, parse_transcript, snippet, Kind};
    let body = [
        r#"{"type":"user","message":{"role":"user","content":"Revisa el PR de Ravindran"}}"#,
        r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Listo, aprobé los 2 PRs."},{"type":"tool_use","name":"Bash","input":{"command":"gh pr view 3587"}}]}}"#,
        r#"{"type":"user","message":{"content":[{"type":"tool_result","content":"state: OPEN"}]}}"#,
        r#"{"type":"user","isMeta":true,"message":{"content":"meta"}}"#,
        "no es json",
    ]
    .join("\n");
    let e = parse_transcript(&body);
    let kinds: Vec<Kind> = e.iter().map(|x| x.kind).collect();
    assert_eq!(kinds, vec![Kind::User, Kind::Claude, Kind::Tool, Kind::Output]);
    assert_eq!(e[2].text, "Bash: gh pr view 3587");
    assert_eq!(matches("Ravi y RAVI, ñandú ÑANDÚ", "ravi").len(), 2);
    assert_eq!(matches("ñandú ÑANDÚ", "ñandú").len(), 2);
    let long = format!("{} Ravindran {}", "a ".repeat(100), "b ".repeat(200));
    let sn = snippet(&long, "ravi");
    assert!(sn.contains("Ravindran") && sn.starts_with('…') && sn.ends_with('…'), "{sn}");
}

#[test]
fn terminal_text_is_readable() {
    let ctx = egui::Context::default();
    let t = crate::term::Term::spawn_local(
        "/bin/sh",
        &["-c".into(), "for i in $(seq 1 120); do echo linea $i; done; sleep 2".into()],
        std::path::Path::new("/tmp"),
        &[],
        ctx,
    )
    .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(700));
    let (lines, _) = t.all_lines();
    let e = crate::find::from_lines(&lines);
    assert!(e.iter().any(|x| x.text == "linea 1") && e.iter().any(|x| x.text == "linea 120"));
    // Leer el historial no mueve la vista de la terminal.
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

#[test]
fn icons_robot_and_detect() {
    use crate::icons::{detect, load, parse_robot, Robot};
    let r = Robot { style: "evil".into(), color: 3, initials: "AB".into() };
    assert_eq!(parse_robot(&r.encode()), Some(r));
    assert_eq!(parse_robot("robot:cute:1:").unwrap().initials, "");
    assert!(parse_robot("~/logo.png").is_none());
    let dir = std::env::temp_dir().join(format!("tc-icon-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("public")).unwrap();
    assert!(detect(&dir).is_none());
    std::fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/icon.png"), dir.join("public/favicon.png")).unwrap();
    let found = detect(&dir).unwrap();
    assert!(found.ends_with("public/favicon.png"));
    let img = load(&found, 48).unwrap();
    assert!(img.size[0] <= 48 && img.size[1] <= 48);
}
