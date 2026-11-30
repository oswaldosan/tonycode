//! Registro en ~/.tonycode/logs/tonycode.log y captura de panics.

use crate::config;
use std::io::Write;
use std::path::PathBuf;

pub fn dir() -> PathBuf {
    config::app_dir().join("logs")
}

pub fn path() -> PathBuf {
    dir().join("tonycode.log")
}

/// Fecha y hora UTC legible sin dependencias extra.
pub fn utc_now() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let days = (secs / 86400) as i64;
    let rem = secs % 86400;
    // civil_from_days (Howard Hinnant)
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02} UTC", rem / 3600, (rem / 60) % 60, rem % 60)
}

pub fn log(msg: impl AsRef<str>) {
    let _ = std::fs::create_dir_all(dir());
    let p = path();
    if std::fs::metadata(&p).map(|m| m.len() > 1_000_000).unwrap_or(false) {
        let _ = std::fs::rename(&p, p.with_extension("log.1"));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&p) {
        let _ = writeln!(f, "[{}] [{}] {}", utc_now(), std::process::id(), msg.as_ref());
    }
}

/// Guarda cualquier panic en el log (con backtrace) antes de cerrar.
pub fn install_panic_hook() {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log(format!("PANIC: {info}\n{}", std::backtrace::Backtrace::force_capture()));
        prev(info);
    }));
}

/// Últimas `n` líneas del log.
pub fn tail(n: usize) -> String {
    let text = std::fs::read_to_string(path()).unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}

#[cfg(test)]
mod tests {
    #[test]
    fn utc_format() {
        let s = super::utc_now();
        assert_eq!(s.len(), 23, "{s}");
        assert!(s.starts_with("20"));
    }
}
