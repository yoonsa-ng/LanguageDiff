use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

pub fn defaults_value() -> Value {
    json!({
        "app": {
            "setup_done": false,
            "ui_language": "auto"
        },
        "languages": {
            "target": "en",
            "read": ["latin"]
        },
        "translation": {
            "backend": ["google", "azure", "deepl", "argos"],
            "deepl_api_key": "",
            "azure_key": "",
            "azure_region": "",
            "google_api_key": "",
            "ai_vendor": "anthropic",
            "ai_api_key": "",
            "ai_model": "",
            "ai_base_url": "",
            "show_original": true,
            "lobby_chat": true,
            "tone_badges": true,
            "tilt_radar": true,
            "phrase_recap": true,
            "chat_summary": false,
            "summary_ai": ""
        },
        "overlay": {
            "x": null,
            "y": null,
            "auto_position": true,
            "auto_side": "above",
            "anchor": "bottom",
            "width": 520,
            "max_lines": 8,
            "opacity": 0.45,
            "font_size": 13,
            "line_seconds": 25,
            "hide_from_capture": true,
            "clear_after_game": true,
            "only_in_game": true
        },
        "hotkeys": {
            "toggle_overlay": "ctrl+shift+o",
            "recalibrate": "ctrl+shift+r",
            "pause": "ctrl+shift+p",
            "move_mode": "ctrl+shift+l",
            "quit": "ctrl+shift+q"
        },
        "timers": {
            "enabled": true,
            "spells": "all",
            "overrides": {},
            "scoreboard_levels": true,
            "under_clock": true
        },
        "capture": {
            "monitor": 1,
            "fps": "auto",
            "ocr_threads": "auto",
            "chat_search_secs": 45
        },
        "calibration": {},
        "debug_log": true,
        "chat_pictures": true
    })
}

pub fn merge_values(base: &Value, over: &Value) -> Value {
    match (base, over) {
        (Value::Object(b), Value::Object(o)) => {
            let mut out = b.clone();
            for (k, v) in o {
                let merged = if let (Some(bv @ Value::Object(_)), Value::Object(_)) = (out.get(k), v) {
                    merge_values(bv, v)
                } else {
                    v.clone()
                };
                out.insert(k.clone(), merged);
            }
            Value::Object(out)
        }
        _ => over.clone(),
    }
}

/// The settings file's backup: the settings as they were before the last save.
pub fn backup_path(path: &Path) -> PathBuf {
    path.with_extension("json.bak")
}

fn read_json(path: &Path) -> Option<Value> {
    let v: Value = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
    v.is_object().then_some(v)
}

pub fn load_from(path: &Path) -> Value {
    let mut cfg = load_inner(path, true);
    apply_env_overrides(&mut cfg);
    cfg
}

/// The settings on disk (or in the backup), without keys from environment variables. `write` puts a missing
/// file back from the backup or the defaults; `update_saved` passes false, as it holds the save lock already.
fn load_inner(path: &Path, write: bool) -> Value {
    let bak = backup_path(path);
    // a save cut short (crash, power loss) leaves no file or an unreadable one: the backup has the settings
    // (keys included) from the save before
    let (user, exists): (Value, bool) = match read_json(path) {
        Some(v) => (v, true),
        None => {
            if path.exists() {
                // kept aside, never overwritten: whatever was in it can still be got back by hand
                let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
                let _ = std::fs::copy(path, path.with_extension(format!("unreadable-{stamp}.json")));
            }
            match read_json(&bak) {
                Some(v) => {
                    if write {
                        let _ = save_to(&v, path);
                    }
                    (v, true)
                }
                None => (Value::Object(Map::new()), path.exists()),
            }
        }
    };
    let mut cfg = merge_values(&defaults_value(), &user);
    if exists {
        if let Some(obj) = user.as_object() {
            if !obj.contains_key("app") {
                if let Some(app_obj) = cfg.get_mut("app").and_then(|v| v.as_object_mut()) {
                    app_obj.insert("setup_done".to_string(), Value::Bool(true));
                }
            }
        }
    } else if write {
        let _ = save_to(&cfg, path);
    }
    cfg
}

const ENV_KEYS: [(&str, &str); 4] = [
    ("deepl_api_key", "DEEPL_API_KEY"),
    ("google_api_key", "GOOGLE_API_KEY"),
    ("azure_key", "AZURE_TRANSLATOR_KEY"),
    ("azure_region", "AZURE_TRANSLATOR_REGION"),
];

/// Keys given by environment variables stay off disk: where `cfg` holds one, what `disk` had is kept instead.
fn keep_env_keys_off(cfg: &mut Value, disk: &Value) {
    let Some(tr) = cfg.get_mut("translation").and_then(|v| v.as_object_mut()) else { return };
    for (field, env_name) in ENV_KEYS {
        let Ok(env_val) = std::env::var(env_name) else { continue };
        if tr.get(field).and_then(|v| v.as_str()) == Some(env_val.trim()) {
            let old = disk["translation"][field].as_str().unwrap_or("").to_string();
            tr.insert(field.to_string(), Value::String(old));
        }
    }
}

pub fn apply_env_overrides(cfg: &mut Value) {
    if let Some(tr) = cfg.get_mut("translation").and_then(|v| v.as_object_mut()) {
        for (field, env_name) in ENV_KEYS {
            let cur = tr.get(field).and_then(|v| v.as_str()).unwrap_or("");
            let val = std::env::var(env_name).unwrap_or_else(|_| cur.to_string());
            tr.insert(field.to_string(), Value::String(val.trim().to_string()));
        }
    }
}

pub fn load() -> Value {
    load_from(&crate::paths::config_path())
}

/// Writes the settings so a crash or power loss part way never leaves a half-written file: the new settings go
/// to a temporary file first, the old ones become the backup, then the new file takes their place.
pub fn save_to(cfg: &Value, path: &Path) -> std::io::Result<()> {
    let _g = SAVE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    write_file(cfg, path)
}

/// One save at a time: the settings window, the engine (calibration) and the overlay (dragged) all save, and two
/// saves at once would share the temporary file.
static SAVE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Changes a part of the saved settings and keeps the rest as it is on disk: for the parts the app changes by
/// itself (the calibration, the dragged overlay), so its own, older copy of the settings never undoes what the
/// settings window saved.
pub fn update_saved(path: &Path, change: impl FnOnce(&mut Value)) -> std::io::Result<()> {
    let _g = SAVE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let disk = load_inner(path, false);
    let mut cfg = disk.clone();
    change(&mut cfg);
    keep_env_keys_off(&mut cfg, &disk);
    write_file(&cfg, path)
}

pub fn update(change: impl FnOnce(&mut Value)) -> std::io::Result<()> {
    update_saved(&crate::paths::config_path(), change)
}

/// Saves the settings window's settings, keeping the calibration the engine saved meanwhile (the window's copy
/// of it is older).
pub fn save_from_window(cfg: &Value) -> std::io::Result<()> {
    update(|disk| {
        let calib = disk["calibration"].take();
        *disk = cfg.clone();
        if calib.is_object() {
            disk["calibration"] = calib;
        }
    })
}

fn write_file(cfg: &Value, path: &Path) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string_pretty(cfg)?;
    let tmp = path.with_extension("json.tmp");
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
    }
    if read_json(path).is_some() {
        std::fs::rename(path, backup_path(path))?;
    }
    std::fs::rename(&tmp, path)
}

pub fn save(cfg: &Value) -> std::io::Result<()> {
    save_to(cfg, &crate::paths::config_path())
}
