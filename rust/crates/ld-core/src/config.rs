use serde_json::{json, Map, Value};
use std::path::Path;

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

pub fn load_from(path: &Path) -> Value {
    let exists = path.exists();
    let user: Value = if exists {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_else(|| Value::Object(Map::new()))
    } else {
        Value::Object(Map::new())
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
    } else {
        let _ = save_to(&cfg, path);
    }
    apply_env_overrides(&mut cfg);
    cfg
}

pub fn apply_env_overrides(cfg: &mut Value) {
    if let Some(tr) = cfg.get_mut("translation").and_then(|v| v.as_object_mut()) {
        let overrides = [
            ("deepl_api_key", "DEEPL_API_KEY"),
            ("google_api_key", "GOOGLE_API_KEY"),
            ("azure_key", "AZURE_TRANSLATOR_KEY"),
            ("azure_region", "AZURE_TRANSLATOR_REGION"),
        ];
        for (field, env_name) in overrides {
            let cur = tr.get(field).and_then(|v| v.as_str()).unwrap_or("");
            let val = std::env::var(env_name).unwrap_or_else(|_| cur.to_string());
            tr.insert(field.to_string(), Value::String(val.trim().to_string()));
        }
    }
}

pub fn load() -> Value {
    load_from(&crate::paths::config_path())
}

pub fn save_to(cfg: &Value, path: &Path) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string_pretty(cfg)?;
    std::fs::write(path, text)
}

pub fn save(cfg: &Value) -> std::io::Result<()> {
    save_to(cfg, &crate::paths::config_path())
}
