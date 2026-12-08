use chrono::Local;
use std::fs::{File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use ld_core::paths::logs_dir;

const MAX_BYTES: u64 = 5 * 1024 * 1024;
const BACKUPS: usize = 4;

struct LoggerState {
    enabled: bool,
    echo_stderr: bool,
    dir: PathBuf,
    writer: Option<BufWriter<File>>,
    bytes_written: u64,
}

static STATE: OnceLock<Mutex<LoggerState>> = OnceLock::new();

fn lock_state() -> &'static Mutex<LoggerState> {
    STATE.get_or_init(|| {
        Mutex::new(LoggerState {
            enabled: false,
            echo_stderr: false,
            dir: logs_dir(),
            writer: None,
            bytes_written: 0,
        })
    })
}

pub fn init(enabled: bool, echo_stderr: bool) {
    let mut g = lock_state().lock().unwrap_or_else(|e| e.into_inner());
    g.enabled = enabled;
    g.echo_stderr = echo_stderr;
    if enabled {
        let _ = std::fs::create_dir_all(&g.dir);
        open_writer(&mut g);
    }
}

pub fn set_enabled(enabled: bool) {
    let mut g = lock_state().lock().unwrap_or_else(|e| e.into_inner());
    g.enabled = enabled;
    if enabled && g.writer.is_none() {
        let _ = std::fs::create_dir_all(&g.dir);
        open_writer(&mut g);
    } else if !enabled {
        if let Some(mut w) = g.writer.take() {
            let _ = w.flush();
        }
    }
}

fn open_writer(g: &mut LoggerState) {
    let path = g.dir.join("debug.log");
    let existing_len = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    if existing_len >= MAX_BYTES {
        rotate_files(&g.dir);
    }
    if let Ok(file) = OpenOptions::new().create(true).append(true).open(&path) {
        let len = file.metadata().map(|m| m.len()).unwrap_or(0);
        g.bytes_written = len;
        g.writer = Some(BufWriter::new(file));
    }
}

fn rotate_files(dir: &PathBuf) {
    let oldest = dir.join(format!("debug.log.{BACKUPS}"));
    let _ = std::fs::remove_file(&oldest);
    for idx in (1..BACKUPS).rev() {
        let src = dir.join(format!("debug.log.{idx}"));
        let dst = dir.join(format!("debug.log.{}", idx + 1));
        if src.exists() {
            let _ = std::fs::rename(&src, &dst);
        }
    }
    let main = dir.join("debug.log");
    if main.exists() {
        let _ = std::fs::rename(&main, dir.join("debug.log.1"));
    }
}

fn write_line(level: &str, msg: &str) {
    let stamp = Local::now().format("%Y-%m-%d %H:%M:%S");
    let line = format!("[{stamp}] {level}: {msg}\n");
    let mut g = lock_state().lock().unwrap_or_else(|e| e.into_inner());
    if g.echo_stderr {
        eprint!("{line}");
    }
    if !g.enabled {
        return;
    }
    if g.writer.is_none() {
        open_writer(&mut g);
    }
    if g.bytes_written >= MAX_BYTES {
        if let Some(mut w) = g.writer.take() {
            let _ = w.flush();
        }
        rotate_files(&g.dir);
        open_writer(&mut g);
    }
    if let Some(ref mut w) = g.writer {
        if w.write_all(line.as_bytes()).is_ok() {
            let _ = w.flush();
            g.bytes_written += line.len() as u64;
        }
    }
}

pub fn info(msg: &str) {
    write_line("INFO", msg);
}

#[allow(dead_code)]
pub fn warn(msg: &str) {
    write_line("WARN", msg);
}

#[allow(dead_code)]
pub fn error(msg: &str) {
    write_line("ERROR", msg);
}
