//! Spell pings from game clients in other languages ("아리 님이 점멸 사용", "Ahri hat Blitz benutzt").
//! The wording and names come from League's own string tables (app/data/ping_locales.json, made by
//! tools/build_ping_locales.py). A matching line is rewritten into the English form ("Ahri used Flash"),
//! so the rest of the app handles it as it does pings from the English client.

use rapidfuzz::fuzz;
use regex::Regex;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::OnceLock;

struct Locale {
    used: Regex,
    used_slot: Regex,
}

struct Data {
    locales: Vec<Locale>,
    /// localized name (lowercase, no spaces) -> English name, across all languages
    names: HashMap<String, String>,
    keys: Vec<(Vec<char>, String)>,
}

fn key(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace() && !"'’.·・".contains(*c)).flat_map(|c| c.to_lowercase()).collect()
}

fn pattern(template: &str) -> Option<Regex> {
    let t = template.trim().trim_end_matches(['.', '。']);
    let mut rx = String::from("^");
    let mut rest = t;
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix('@') {
            let end = after.find('@')?;
            rx.push_str(match &after[..end] {
                "SrcNameWithColon" => r"(?P<src>.+?\)\S{0,2}\s*)",
                "DstName" => r"(?P<dst>.+?)",
                "DisplayName" => r"(?P<spell>.+?)",
                "SlotName" => r"(?P<slot>\S{1,3}?)",
                _ => return None,
            });
            rest = &after[end + 1..];
        } else {
            let c = rest.chars().next()?;
            if c.is_whitespace() {
                rx.push_str(r"\s*");
            } else if "-–—".contains(c) {
                rx.push_str(r"\s*[-–—=]\s*");
            } else {
                rx.push_str(&regex::escape(&c.to_string()));
            }
            rest = &rest[c.len_utf8()..];
        }
    }
    rx.push_str(r"\s*[.!。]?(?:\s*\(.*)?$");
    Regex::new(&rx).ok()
}

fn data() -> &'static Data {
    static D: OnceLock<Data> = OnceLock::new();
    D.get_or_init(|| {
        let mut d = Data { locales: Vec::new(), names: HashMap::new(), keys: Vec::new() };
        let p = crate::app_data_dir().join("ping_locales.json");
        let Ok(raw) = std::fs::read_to_string(&p) else { return d };
        let Ok(v) = serde_json::from_str::<Value>(&raw) else { return d };
        if let Some(locs) = v["locales"].as_object() {
            for l in locs.values() {
                if let (Some(u), Some(us)) = (
                    l["used"].as_str().and_then(pattern),
                    l["used_slot"].as_str().and_then(pattern),
                ) {
                    d.locales.push(Locale { used: u, used_slot: us });
                }
                if let Some(n) = l["names"].as_object() {
                    for (local, eng) in n {
                        if let Some(e) = eng.as_str() {
                            let k = key(local);
                            if k.chars().count() >= 1 {
                                d.names.entry(k).or_insert_with(|| e.to_string());
                            }
                        }
                    }
                }
            }
        }
        d.keys = d.names.iter().map(|(k, v)| (k.chars().collect(), v.clone())).collect();
        d
    })
}

/// English name for a champion, summoner spell or ult name as some client language writes it
/// (unchanged when it is not one of those).
pub fn english_name(s: &str) -> String {
    let d = data();
    let k = key(s);
    if let Some(e) = d.names.get(&k) {
        return e.clone();
    }
    // a misread character or two in a longer name
    let kc: Vec<char> = k.chars().collect();
    if kc.len() >= 3 {
        let mut best: Option<(&str, f64)> = None;
        for (lk, e) in &d.keys {
            if lk.len().abs_diff(kc.len()) > 2 {
                continue;
            }
            let r = fuzz::ratio(kc.iter().copied(), lk.iter().copied()) * 100.0;
            if best.map(|(_, b)| r > b).unwrap_or(true) {
                best = Some((e, r));
            }
        }
        if let Some((e, r)) = best {
            if r >= 80.0 {
                return e.to_string();
            }
        }
    }
    s.trim().to_string()
}

/// `Name (Champ)` with the champion name in English.
fn english_src(src: &str) -> String {
    let src = src.trim_end();
    if let (Some(open), Some(close)) = (src.rfind('('), src.rfind(')')) {
        if open < close {
            let champ = english_name(&src[open + 1..close]);
            return format!("{}({}){} ", &src[..open], champ, &src[close + 1..]);
        }
    }
    format!("{src} ")
}

/// The English form of a spell ping written by a client in another language, or None.
pub fn to_english(line: &str) -> Option<String> {
    let d = data();
    let mut first = None;
    for l in &d.locales {
        if let Some(c) = l.used_slot.captures(line) {
            let s = format!(
                "{}{} used R - {}",
                english_src(&c["src"]),
                english_name(&c["dst"]),
                english_name(&c["spell"])
            );
            return Some(s);
        }
        if let Some(c) = l.used.captures(line) {
            let spell = english_name(&c["spell"]);
            let known = spell != c["spell"].trim() || crate::classify::summs_set().contains(&spell);
            let s = format!("{}{} used {}", english_src(&c["src"]), english_name(&c["dst"]), spell);
            if known {
                return Some(s);
            }
            first.get_or_insert(s);
        }
    }
    first
}
