//! Revisa si hay commits nuevos en el repo de tonycode y permite actualizar con un clic.

use crate::trf;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const BUILT_COMMIT: &str = env!("TONYCODE_COMMIT");

#[derive(Clone, Default)]
pub enum Upd {
    #[default]
    Unknown,
    NoRepo,
    UpToDate,
    Available(Vec<String>),
    Error(String),
}

/// Carpeta del código fuente: la que anotó install.sh, o donde se compiló.
pub fn source_dir() -> PathBuf {
    if let Ok(s) = std::fs::read_to_string(crate::config::app_dir().join("source_dir")) {
        let p = PathBuf::from(s.trim());
        if p.join(".git").exists() {
            return p;
        }
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Repo de GitHub donde CI publica los builds.
pub const REPO: &str = "oswaldosan/tonycode";

pub fn short_commit() -> String {
    BUILT_COMMIT.chars().take(7).collect()
}

fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let o = Command::new("git").args(args).current_dir(dir).output().map_err(|e| e.to_string())?;
    if o.status.success() {
        Ok(String::from_utf8_lossy(&o.stdout).trim().to_string())
    } else {
        Err(String::from_utf8_lossy(&o.stderr).trim().to_string())
    }
}

/// Consulta el remoto. Hay actualización si el remoto tiene commits que este binario no incluye.
pub fn check() -> Upd {
    let dir = source_dir();
    if !dir.join(".git").exists() {
        return Upd::NoRepo;
    }
    if git(&dir, &["rev-parse", "--abbrev-ref", "@{u}"]).is_err() {
        return Upd::NoRepo;
    }
    if let Err(e) = git(&dir, &["fetch", "--quiet"]) {
        return Upd::Error(trf!("git fetch falló: {e}", "git fetch failed: {e}"));
    }
    let base = if BUILT_COMMIT.is_empty() { "HEAD".to_string() } else { BUILT_COMMIT.to_string() };
    match git(&dir, &["log", "--oneline", "--no-decorate", &format!("{base}..@{{u}}")]) {
        Ok(out) if out.is_empty() => Upd::UpToDate,
        Ok(out) => Upd::Available(out.lines().map(|l| l.to_string()).collect()),
        Err(e) => Upd::Error(e),
    }
}

/// Hilo que revisa al iniciar y cada 30 minutos.
pub fn spawn_checker(state: Arc<Mutex<Upd>>, ctx: egui::Context) {
    std::thread::spawn(move || loop {
        let r = check();
        if let Ok(mut s) = state.lock() {
            *s = r;
        }
        ctx.request_repaint();
        std::thread::sleep(Duration::from_secs(30 * 60));
    });
}

/// Script de actualización: pull, y luego baja el build precompilado de CI (segundos).
/// Si ese build aún no existe (o no es Apple Silicon), compila con install.sh.
pub fn update_script(dir: &Path) -> String {
    format!(
        r#"set -e
cd '{dir}'
git pull --ff-only
SHA=$(git rev-parse --short=7 HEAD)
ZIP="tonycode-macos-arm64.zip"
TMP=$(mktemp -d)
OK=0
if [ "$(uname -m)" = "arm64" ] && [ "$(uname)" = "Darwin" ]; then
  echo "==> Buscando build precompilado b-$SHA"
  if curl -fsSL -o "$TMP/$ZIP" "https://github.com/{repo}/releases/download/b-$SHA/$ZIP" 2>/dev/null; then OK=1;
  elif command -v gh >/dev/null 2>&1 && gh release download "b-$SHA" -R {repo} -p "$ZIP" -D "$TMP" --clobber 2>/dev/null; then OK=1; fi
fi
if [ "$OK" = "1" ]; then
  ditto -x -k "$TMP/$ZIP" "$TMP/x"
  mkdir -p "$HOME/Applications"
  rm -rf "$HOME/Applications/tonycode.app"
  mv "$TMP/x/tonycode.app" "$HOME/Applications/tonycode.app"
  mkdir -p "$HOME/.tonycode" && pwd > "$HOME/.tonycode/source_dir"
  echo "==> Instalado el build precompilado"
else
  echo "==> No hay build precompilado para $SHA todavía; compilando"
  ./install.sh --no-open
fi
rm -rf "$TMP"
echo
echo TONYCODE_UPDATE_OK
"#,
        dir = dir.display().to_string().replace('\'', "'\\''"),
        repo = REPO
    )
}

/// Comando que actualiza. Imprime una marca al terminar bien.
pub fn update_command() -> (String, Vec<String>) {
    let sh = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
    (sh, vec!["-lc".into(), update_script(&source_dir())])
}

/// Relanza la app instalada y sale.
pub fn relaunch() {
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("sh").args(["-c", "sleep 1; open \"$HOME/Applications/tonycode.app\""]).spawn();
    }
    #[cfg(not(target_os = "macos"))]
    {
        if let Ok(exe) = std::env::current_exe() {
            let _ = Command::new("sh").args(["-c", &format!("sleep 1; '{}' &", exe.display())]).spawn();
        }
    }
    std::process::exit(0);
}
