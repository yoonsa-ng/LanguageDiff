pub mod bugreport;
pub mod classify;
pub mod config;
pub mod dedupe;
pub mod gamelex;
pub mod i18n;
pub mod langdetect;
pub mod languages;
pub mod lobby;
pub mod locale_ping;
pub mod ort_env;
pub mod paths;
pub mod phrases;
pub mod pinyin;
pub mod prepare;
pub mod timers;
pub mod tone;
pub mod usage;
pub mod version;
pub mod wake;

use rapidfuzz::fuzz;
use std::path::PathBuf;

/// Similarity of two strings, 0–100.
pub fn ratio(a: &str, b: &str) -> f64 {
    fuzz::ratio(a.chars(), b.chars()) * 100.0
}

pub fn partial_ratio(a: &str, b: &str) -> f64 {
    let ac: Vec<char> = a.chars().collect();
    let bc: Vec<char> = b.chars().collect();
    let (short, long) = if ac.len() <= bc.len() { (&ac, &bc) } else { (&bc, &ac) };
    let m = short.len();
    let n = long.len();
    if m == 0 || n == 0 {
        return if m == n { 100.0 } else { 0.0 };
    }
    let mut best = 0.0_f64;
    let m_i = m as isize;
    let n_i = n as isize;
    for start in -(m_i - 1)..=(n_i - 1) {
        let lo = start.max(0) as usize;
        let hi = (start + m_i).min(n_i) as usize;
        if lo < hi {
            let r = fuzz::ratio(short.iter().copied(), long[lo..hi].iter().copied()) * 100.0;
            if r > best {
                best = r;
            }
        }
    }
    best
}

/// Locate the `app/data` directory (packaged release next to exe, cwd, or dev workspace root).
pub fn app_data_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let p = dir.join("app").join("data");
            if p.join("cooldowns.json").is_file() {
                return p;
            }
            let p2 = dir.join("data");
            if p2.join("cooldowns.json").is_file() {
                return p2;
            }
        }
    }
    if let Ok(mut cur) = std::env::current_dir() {
        for _ in 0..6 {
            let p = cur.join("app").join("data");
            if p.join("cooldowns.json").is_file() {
                return p;
            }
            if !cur.pop() {
                break;
            }
        }
    }
    #[cfg(any(debug_assertions, test))]
    {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("..")
            .join("app")
            .join("data")
    }
    #[cfg(not(any(debug_assertions, test)))]
    {
        PathBuf::from("app").join("data")
    }
}

/// Locate the `rust/data` directory (`i18n.json`, `langid_latin.bin`).
pub fn rust_data_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let p = dir.join("rust").join("data");
            if p.join("i18n.json").is_file() {
                return p;
            }
            let p2 = dir.join("data");
            if p2.join("i18n.json").is_file() {
                return p2;
            }
        }
    }
    if let Ok(mut cur) = std::env::current_dir() {
        for _ in 0..6 {
            let p = cur.join("rust").join("data");
            if p.join("i18n.json").is_file() {
                return p;
            }
            let p2 = cur.join("data");
            if p2.join("i18n.json").is_file() {
                return p2;
            }
            if !cur.pop() {
                break;
            }
        }
    }
    #[cfg(any(debug_assertions, test))]
    {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("data")
    }
    #[cfg(not(any(debug_assertions, test)))]
    {
        PathBuf::from("rust").join("data")
    }
}
