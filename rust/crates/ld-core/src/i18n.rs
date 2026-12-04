use serde::Deserialize;
use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

pub const UI_LANGUAGES: &[(&str, &str)] = &[
    ("en", "English"),
    ("ko", "한국어"),
    ("es", "Español"),
    ("pt", "Português (Brasil)"),
    ("ja", "日本語"),
    ("zh", "简体中文"),
];

#[derive(Deserialize)]
struct I18nData {
    strings: HashMap<String, HashMap<String, String>>,
}

static DATA: OnceLock<HashMap<String, HashMap<String, String>>> = OnceLock::new();
static LANG: RwLock<String> = RwLock::new(String::new());

fn strings() -> &'static HashMap<String, HashMap<String, String>> {
    DATA.get_or_init(|| {
        let p = crate::rust_data_dir().join("i18n.json");
        let raw = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("failed to read {}: {e}", p.display()));
        let parsed: I18nData = serde_json::from_str(&raw).expect("invalid i18n.json");
        parsed.strings
    })
}

pub fn system_language() -> &'static str {
    #[cfg(target_os = "windows")]
    {
        extern "system" {
            fn GetUserDefaultUILanguage() -> u16;
        }
        let lcid = unsafe { GetUserDefaultUILanguage() } & 0x3FF;
        match lcid {
            0x12 => "ko",
            0x0A => "es",
            0x16 => "pt",
            0x11 => "ja",
            0x04 => "zh",
            _ => "en",
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        "en"
    }
}

pub fn set_language(code: &str) -> String {
    let resolved = if code.is_empty() || code == "auto" {
        system_language()
    } else if UI_LANGUAGES.iter().any(|(c, _)| *c == code) {
        code
    } else {
        "en"
    };
    if let Ok(mut g) = LANG.write() {
        *g = resolved.to_string();
    }
    resolved.to_string()
}

pub fn current() -> String {
    let g = LANG.read().ok().map(|s| s.clone()).unwrap_or_default();
    if g.is_empty() {
        "en".to_string()
    } else {
        g
    }
}

pub fn t(text: &str) -> String {
    let lang = current();
    if lang != "en" {
        if let Some(map) = strings().get(&lang) {
            if let Some(tr) = map.get(text) {
                return tr.clone();
            }
        }
    }
    text.to_string()
}

pub fn t_fmt(text: &str, args: &[(&str, &str)]) -> String {
    let mut out = t(text);
    for (k, v) in args {
        out = out.replace(&format!("{{{k}}}"), v);
    }
    out
}
