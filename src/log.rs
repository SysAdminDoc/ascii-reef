//! A small log in %LOCALAPPDATA%\AsciiReef. Errors always go there; the
//! rest only when the ASCIIREEF_DEBUG environment variable is set. A screen
//! saver has nowhere else to say what went wrong.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

use windows::Win32::System::SystemInformation::GetLocalTime;

const MAX_BYTES: u64 = 512 * 1024;

static VERBOSE: OnceLock<bool> = OnceLock::new();
static BROKEN: AtomicBool = AtomicBool::new(false);

pub fn dir() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(PathBuf::from(base).join("AsciiReef"))
}

pub fn path() -> Option<PathBuf> {
    dir().map(|d| d.join("AsciiReef.log"))
}

pub fn verbose() -> bool {
    *VERBOSE.get_or_init(|| std::env::var_os("ASCIIREEF_DEBUG").is_some_and(|v| !v.is_empty() && v != "0"))
}

fn stamp() -> String {
    let t = unsafe { GetLocalTime() };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds
    )
}

fn write(level: &str, msg: &str) {
    if BROKEN.load(Ordering::Relaxed) {
        return;
    }
    let (Some(dir), Some(path)) = (dir(), path()) else { return };
    let ok = (|| -> std::io::Result<()> {
        fs::create_dir_all(&dir)?;
        if fs::metadata(&path).map(|m| m.len() > MAX_BYTES).unwrap_or(false) {
            let _ = fs::rename(&path, dir.join("AsciiReef.old.log"));
        }
        let mut f = OpenOptions::new().create(true).append(true).open(&path)?;
        writeln!(f, "{} [{}] {:<5} {}", stamp(), std::process::id(), level, msg)
    })();
    if ok.is_err() {
        // read-only profile or similar: stop trying for this run
        BROKEN.store(true, Ordering::Relaxed);
    }
}

pub fn error(msg: impl AsRef<str>) {
    write("ERROR", msg.as_ref());
}

pub fn warn(msg: impl AsRef<str>) {
    write("WARN", msg.as_ref());
}

pub fn info(msg: impl AsRef<str>) {
    if verbose() {
        write("INFO", msg.as_ref());
    }
}
