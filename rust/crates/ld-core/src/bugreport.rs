use serde_json::Value;
use std::io::Write;
use std::path::{Path, PathBuf};
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

use crate::paths::{is_packaged, logs_dir};
use crate::version::{APP_ID, APP_NAME, VERSION};

pub const SECRET_WORDS: &[&str] = &["key", "token", "secret", "password"];
pub const SEND_LOG_BYTES: usize = 4 * 1024 * 1024;
/// chat pictures in a report (the relay takes zips up to about 5 MB; the log compresses to well under 1 MB)
pub const CHAT_PICS_BYTES: usize = 3 * 1024 * 1024;

pub fn clean_config(cfg: &Value) -> Value {
    match cfg {
        Value::Object(map) => {
            let mut out = serde_json::Map::new();
            for (k, v) in map {
                if v.is_object() || v.is_array() {
                    out.insert(k.clone(), clean_config(v));
                } else if k.to_lowercase().ends_with("url") {
                    out.insert(k.clone(), v.as_str().map(|u| Value::String(bare_url(u))).unwrap_or_else(|| v.clone()));
                } else {
                    let low = k.to_lowercase();
                    let is_secret = SECRET_WORDS.iter().any(|w| low.contains(w));
                    let non_empty = match v {
                        Value::String(s) => !s.is_empty(),
                        Value::Null => false,
                        Value::Bool(b) => *b,
                        Value::Array(a) => !a.is_empty(),
                        Value::Object(o) => !o.is_empty(),
                        Value::Number(_) => true,
                    };
                    if is_secret && non_empty {
                        out.insert(k.clone(), Value::String("(removed)".to_string()));
                    } else {
                        out.insert(k.clone(), v.clone());
                    }
                }
            }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(items.iter().map(clean_config).collect()),
        _ => cfg.clone(),
    }
}

/// A web address without what could hold a key: no user and password before the host, no ?query or #part.
pub fn bare_url(url: &str) -> String {
    let cut = url.find(['?', '#']).map(|i| &url[..i]).unwrap_or(url);
    match cut.find("://") {
        Some(i) => {
            let (scheme, rest) = cut.split_at(i + 3);
            let host_end = rest.find('/').unwrap_or(rest.len());
            let host = &rest[..host_end];
            let host = host.rsplit_once('@').map(|(_, h)| h).unwrap_or(host);
            format!("{scheme}{host}{}", &rest[host_end..])
        }
        None => cut.to_string(),
    }
}

pub fn file_name() -> String {
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    format!("{APP_ID}-{VERSION}-report-{stamp}.zip")
}

pub fn desktop_dir() -> PathBuf {
    dirs::desktop_dir().unwrap_or_else(|| PathBuf::from("."))
}

pub fn system_info(screen_info: &str, game_rect_info: &str) -> String {
    let mode = if is_packaged() { "app" } else { "source" };
    let created = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
    format!(
        "{APP_NAME} {VERSION} ({mode})\nOS: {}\nArch: {}\nScreens: {screen_info}\nCreated: {created}\nLeague window: {game_rect_info}\n",
        std::env::consts::OS,
        std::env::consts::ARCH,
    )
}

pub fn zip_bytes(cfg: &Value, include_log: bool, log_limit: Option<usize>, info_text: &str) -> std::io::Result<Vec<u8>> {
    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut zw = ZipWriter::new(&mut buf);
        let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        zw.start_file("info.txt", opts)?;
        zw.write_all(info_text.as_bytes())?;

        if include_log {
            let cleaned = serde_json::to_string_pretty(&clean_config(cfg))?;
            zw.start_file("settings (keys removed).json", opts)?;
            zw.write_all(cleaned.as_bytes())?;

            let ldir = logs_dir();
            if ldir.is_dir() {
                let mut logs: Vec<PathBuf> = std::fs::read_dir(&ldir)?
                    .filter_map(|e| e.ok().map(|e| e.path()))
                    .filter(|p| {
                        p.file_name()
                            .and_then(|n| n.to_str())
                            .map(|n| n.contains(".log"))
                            .unwrap_or(false)
                    })
                    .collect();
                logs.sort();
                if log_limit.is_some() {
                    logs.retain(|p| p.file_name().and_then(|n| n.to_str()) == Some("debug.log"));
                }
                for f in logs {
                    if let Ok(mut data) = std::fs::read(&f) {
                        if let Some(lim) = log_limit {
                            if data.len() > lim {
                                data = data[data.len() - lim..].to_vec();
                            }
                        }
                        if let Some(name) = f.file_name().and_then(|n| n.to_str()) {
                            zw.start_file(format!("logs/{name}"), opts)?;
                            zw.write_all(&data)?;
                        }
                    }
                }
            }

            // pictures of the chat box and the overlay (the "chat pictures" setting)
            let stored = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
            // only while the setting is on: pictures saved before it was turned off stay out
            let pics = if cfg["chat_pictures"].as_bool().unwrap_or(true) { report_pics() } else { Vec::new() };
            for p in pics {
                let Ok(data) = std::fs::read(&p) else { continue };
                if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                    zw.start_file(format!("chat_pics/{name}"), stored)?;
                    zw.write_all(&data)?;
                }
            }
        }
        zw.finish()?;
    }
    Ok(buf.into_inner())
}

/// The chat and overlay pictures a report includes: newest first, up to CHAT_PICS_BYTES.
pub fn report_pics() -> Vec<PathBuf> {
    let pdir = logs_dir().join("chat_pics");
    let Ok(rd) = std::fs::read_dir(&pdir) else { return Vec::new() };
    let mut pics: Vec<PathBuf> = rd
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().map(|x| x == "jpg" || x == "png").unwrap_or(false))
        .collect();
    pics.sort();
    pics.reverse();
    let mut total = 0usize;
    let mut out = Vec::new();
    for p in pics {
        let len = std::fs::metadata(&p).map(|m| m.len() as usize).unwrap_or(0);
        if total + len > CHAT_PICS_BYTES {
            break;
        }
        total += len;
        out.push(p);
    }
    out
}

pub fn make_report_file(cfg: &Value, include_log: bool, info_text: &str) -> std::io::Result<PathBuf> {
    let out = desktop_dir().join(file_name());
    let bytes = zip_bytes(cfg, include_log, None, info_text)?;
    std::fs::write(&out, bytes)?;
    Ok(out)
}

pub fn show_in_explorer(path: &Path) {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        // one argument, /select,"<path>": newer Windows builds don't take the path as a separate
        // argument and say the folder is unavailable
        if path.exists() {
            let _ = std::process::Command::new("explorer")
                .raw_arg(format!("/select,\"{}\"", path.display()))
                .spawn();
        } else if let Some(dir) = path.parent() {
            let _ = std::process::Command::new("explorer").arg(dir).spawn();
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = path;
    }
}
