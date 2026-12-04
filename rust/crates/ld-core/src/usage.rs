use chrono::Local;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use crate::paths::home_dir;

pub const AZURE_FREE_LIMIT: u64 = 2_000_000;
pub const GOOGLE_FREE_LIMIT: u64 = 500_000;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct UsageFile {
    #[serde(default)]
    month: String,
    #[serde(default)]
    azure: u64,
    #[serde(default)]
    google: u64,
}

fn lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

fn current_month() -> String {
    Local::now().format("%Y-%m").to_string()
}

fn load_month(path: &Path, month: &str) -> UsageFile {
    let mut data: UsageFile = std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    if data.month != month {
        data = UsageFile {
            month: month.to_string(),
            azure: 0,
            google: 0,
        };
    }
    data
}

fn save_atomic(path: &Path, data: &UsageFile) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let Ok(json) = serde_json::to_string_pretty(data) else {
        return;
    };
    let tmp = path.with_extension("tmp");
    if std::fs::write(&tmp, &json).is_ok() {
        if std::fs::rename(&tmp, path).is_err() {
            let _ = std::fs::copy(&tmp, path);
            let _ = std::fs::remove_file(&tmp);
        }
    }
}

pub fn usage_path() -> PathBuf {
    home_dir().join("usage.json")
}

pub fn add_in(path: &Path, month: &str, service: &str, chars: u64) {
    if chars == 0 {
        return;
    }
    let _g = lock().lock().unwrap();
    let mut data = load_month(path, month);
    match service {
        "azure" => data.azure = data.azure.saturating_add(chars),
        "google" => data.google = data.google.saturating_add(chars),
        _ => return,
    }
    save_atomic(path, &data);
}

pub fn get_in(path: &Path, month: &str, service: &str) -> u64 {
    let _g = lock().lock().unwrap();
    let data = load_month(path, month);
    match service {
        "azure" => data.azure,
        "google" => data.google,
        _ => 0,
    }
}

pub fn add(service: &str, chars: u64) {
    add_in(&usage_path(), &current_month(), service, chars);
}

pub fn get(service: &str) -> u64 {
    get_in(&usage_path(), &current_month(), service)
}

pub fn format_commas(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_commas_basic() {
        assert_eq!(format_commas(0), "0");
        assert_eq!(format_commas(42), "42");
        assert_eq!(format_commas(999), "999");
        assert_eq!(format_commas(1000), "1,000");
        assert_eq!(format_commas(522632), "522,632");
        assert_eq!(format_commas(2000000), "2,000,000");
    }

    #[test]
    fn monthly_usage_accumulates_and_resets() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("usage.json");

        assert_eq!(get_in(&path, "2026-12", "azure"), 0);
        add_in(&path, "2026-12", "azure", 120);
        add_in(&path, "2026-12", "azure", 80);
        add_in(&path, "2026-12", "google", 45);
        assert_eq!(get_in(&path, "2026-12", "azure"), 200);
        assert_eq!(get_in(&path, "2026-12", "google"), 45);

        // New month resets counters cleanly
        assert_eq!(get_in(&path, "2027-01", "azure"), 0);
        add_in(&path, "2027-01", "azure", 10);
        assert_eq!(get_in(&path, "2027-01", "azure"), 10);
        assert_eq!(get_in(&path, "2027-01", "google"), 0);
    }
}
