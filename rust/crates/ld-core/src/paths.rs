use std::path::PathBuf;

/// Whether the binary is running from a packaged release layout (`app/data` or `models` beside the exe,
/// and no `lolchat.py` in the parent repo).
pub fn is_packaged() -> bool {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            // Packaged layout has `app/data/cooldowns.json` and `rust/data/i18n.json` right beside the exe,
            // and no `lolchat.py` in that folder.
            if dir.join("app").join("data").join("cooldowns.json").is_file() && !dir.join("lolchat.py").is_file() {
                return true;
            }
        }
    }
    false
}

/// Base directory for user-writable files (`config.json`, `logs/`, `phrasebook.json`, `offline/`).
pub fn home_dir() -> PathBuf {
    let dir = if is_packaged() {
        let appdata = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .or_else(dirs::config_dir)
            .unwrap_or_else(|| PathBuf::from("."));
        let home = appdata.join("LanguageDiff");
        let old = appdata.join("LoLChatTranslator");
        if old.is_dir() && !home.exists() {
            if std::fs::rename(&old, &home).is_err() {
                return ensure_dir(old);
            }
        }
        home
    } else {
        dev_repo_root().unwrap_or_else(|| PathBuf::from("."))
    };
    ensure_dir(dir)
}

fn ensure_dir(p: PathBuf) -> PathBuf {
    let _ = std::fs::create_dir_all(&p);
    p
}

pub fn dev_repo_root() -> Option<PathBuf> {
    if let Ok(mut cur) = std::env::current_dir() {
        for _ in 0..6 {
            if cur.join("lolchat.py").is_file() {
                return Some(cur);
            }
            if !cur.pop() {
                break;
            }
        }
    }
    #[cfg(any(debug_assertions, test))]
    {
        let manifest_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..").join("..");
        if manifest_root.join("lolchat.py").is_file() {
            return manifest_root.canonicalize().ok().or(Some(manifest_root));
        }
    }
    None
}

pub fn config_path() -> PathBuf {
    home_dir().join("config.json")
}

pub fn logs_dir() -> PathBuf {
    let p = home_dir().join("logs");
    let _ = std::fs::create_dir_all(&p);
    p
}

pub fn phrasebook_path() -> PathBuf {
    home_dir().join("phrasebook.json")
}

pub fn offline_dir() -> PathBuf {
    home_dir().join("offline")
}
