use fancy_regex::Regex as FancyRegex;
use rapidfuzz::fuzz;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use crate::prepare::is_spanish;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "cls", rename_all = "snake_case")]
pub enum LineInfo {
    Player {
        name: String,
        champ: String,
        msg: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        scope: Option<String>,
        ts: String,
    },
    PingSpell {
        champ: String,
        spell: String,
        pinger: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        ts: Option<String>,
    },
    Ping,
    System,
    Other,
}

impl LineInfo {
    pub fn cls_str(&self) -> &'static str {
        match self {
            LineInfo::Player { .. } => "player",
            LineInfo::PingSpell { .. } => "ping_spell",
            LineInfo::Ping => "ping",
            LineInfo::System => "system",
            LineInfo::Other => "other",
        }
    }

    pub fn msg(&self) -> Option<&str> {
        match self {
            LineInfo::Player { msg, .. } => Some(msg),
            _ => None,
        }
    }

    pub fn name(&self) -> Option<&str> {
        match self {
            LineInfo::Player { name, .. } => Some(name),
            _ => None,
        }
    }

    pub fn champ(&self) -> Option<&str> {
        match self {
            LineInfo::Player { champ, .. } | LineInfo::PingSpell { champ, .. } => Some(champ),
            _ => None,
        }
    }
}

struct ClassifyData {
    champs: Vec<String>,
    champs_set: HashSet<String>,
    summs: Vec<String>,
    summs_set: HashSet<String>,
    ults: HashMap<String, String>,
    ult_owners: Vec<(String, String)>, // (ult_lower, champ) preserving insertion order
    status_words: Vec<String>,
}

fn data() -> &'static ClassifyData {
    static DATA: OnceLock<ClassifyData> = OnceLock::new();
    DATA.get_or_init(|| {
        let dir = crate::app_data_dir();
        let cd_raw = std::fs::read_to_string(dir.join("cooldowns.json")).expect("read cooldowns.json");
        let cd: Value = serde_json::from_str(&cd_raw).expect("parse cooldowns.json");
        let names_raw = std::fs::read_to_string(dir.join("names.json")).expect("read names.json");
        let names: Value = serde_json::from_str(&names_raw).expect("parse names.json");

        let mut champs: Vec<String> = cd["champions"]
            .as_object()
            .map(|m| m.keys().cloned().collect())
            .unwrap_or_default();
        champs.sort();
        let champs_set: HashSet<String> = champs.iter().cloned().collect();

        let mut summs: Vec<String> = cd["summoners"]
            .as_object()
            .map(|m| m.keys().cloned().collect())
            .unwrap_or_default();
        summs.sort();
        let summs_set: HashSet<String> = summs.iter().cloned().collect();

        let mut ults = HashMap::new();
        let mut ult_owner_map: HashMap<String, String> = HashMap::new();
        let mut ult_owner_order: Vec<String> = Vec::new();
        if let Some(ch_obj) = cd["champions"].as_object() {
            for (c, v) in ch_obj {
                if let Some(r_name) = v.get("spells").and_then(|s| s.get("R")).and_then(|r| r.get("name")).and_then(|n| n.as_str()) {
                    ults.insert(c.clone(), r_name.to_string());
                    let low = r_name.to_lowercase();
                    if !ult_owner_map.contains_key(&low) {
                        ult_owner_order.push(low.clone());
                    }
                    ult_owner_map.insert(low, c.clone());
                }
            }
        }
        let ult_owners: Vec<(String, String)> = ult_owner_order
            .into_iter()
            .map(|k| {
                let v = ult_owner_map[&k].clone();
                (k, v)
            })
            .collect();

        let mut sw_set: HashSet<String> = HashSet::new();
        if let Some(arr) = names["items"].as_array() {
            for x in arr {
                if let Some(s) = x.as_str() {
                    sw_set.insert(s.to_string());
                }
            }
        }
        if let Some(arr) = names["runes"].as_array() {
            for x in arr {
                if let Some(s) = x.as_str() {
                    sw_set.insert(s.to_string());
                }
            }
        }
        for s in &summs {
            sw_set.insert(s.clone());
        }
        for extra in [
            "Unleashed Teleport",
            "Hexflash",
            "R",
            "Q",
            "W",
            "E",
            "Alive",
            "Stealth Ward",
            "Control Ward",
            "Farsight Alteration",
            "Oracle Lens",
        ] {
            sw_set.insert(extra.to_string());
        }
        let mut status_words: Vec<String> = sw_set.into_iter().collect();
        status_words.sort();

        ClassifyData {
            champs,
            champs_set,
            summs,
            summs_set,
            ults,
            ult_owners,
            status_words,
        }
    })
}

pub fn champs() -> &'static [String] {
    &data().champs
}

pub fn summs_set() -> &'static HashSet<String> {
    &data().summs_set
}

pub fn fuzzy<'a>(name: &str, choices: &'a [String], cutoff: f64) -> Option<&'a str> {
    let mut best: Option<(&'a str, f64)> = None;
    let nc: Vec<char> = name.chars().collect();
    for ch in choices {
        let r = fuzz::ratio(nc.iter().copied(), ch.chars()) * 100.0;
        if best.map(|(_, br)| r > br).unwrap_or(true) {
            best = Some((ch.as_str(), r));
        }
    }
    best.and_then(|(s, r)| if r >= cutoff { Some(s) } else { None })
}

pub fn fix_champ(name: &str) -> String {
    let trimmed = name.trim();
    fuzzy(trimmed, &data().champs, 70.0)
        .map(|s| s.to_string())
        .unwrap_or_else(|| trimmed.to_string())
}

fn translate_digits(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'O' | 'o' => '0',
            'I' | 'l' | '|' => '1',
            'S' => '5',
            'Z' => '2',
            'B' => '8',
            _ => c,
        })
        .collect()
}

pub fn split_ts(text: &str) -> (Option<String>, String) {
    static TS_RX: OnceLock<FancyRegex> = OnceLock::new();
    let rx = TS_RX.get_or_init(|| {
        let d = r"[\dOoIl|SZB]";
        FancyRegex::new(&format!(
            r"^\s*\[?([\dOoIl|]{{1,2}})\s?[:.;,]\s?({d})\s?({d})(?=[\s\]\[]|$)(?!\s?[AaPp]\.?\s?[Mm]\b)\]?\s*"
        ))
        .unwrap()
    });
    // OCR often loses or garbles the colon of the newest line ("0038 [", "00°50 [", "00F23[", "'00:50"):
    // only digits, and only when the [Team]-style tag follows, so a number in a message never counts.
    static TS_LOOSE_RX: OnceLock<FancyRegex> = OnceLock::new();
    let loose = TS_LOOSE_RX.get_or_init(|| {
        FancyRegex::new(r#"^\s*['"`‘’.,]?\s*(\d{2})\s?[:;.,°ºF·•'"\-~*]?\s?(\d)(\d)\s?(?=\[)"#).unwrap()
    });
    let caps = match rx.captures(text) {
        Ok(Some(c)) => c,
        _ => match loose.captures(text) {
            Ok(Some(c)) => c,
            _ => return (None, text.trim().to_string()),
        },
    };
    let m0 = caps.get(0).unwrap();
    let mm_s = translate_digits(caps.get(1).unwrap().as_str());
    let ss_s = format!(
        "{}{}",
        translate_digits(caps.get(2).unwrap().as_str()),
        translate_digits(caps.get(3).unwrap().as_str())
    );
    let Ok(mm_num) = mm_s.parse::<u32>() else {
        return (None, text.trim().to_string());
    };
    let Ok(ss_num) = ss_s.parse::<u32>() else {
        return (None, text.trim().to_string());
    };
    if ss_num > 59 {
        return (None, text.trim().to_string());
    }
    (Some(format!("{mm_num:02}:{ss_s}")), text[m0.end()..].trim().to_string())
}

fn homo_char(c: char) -> char {
    match c {
        'А' => 'A', 'В' => 'B', 'Е' => 'E', 'К' => 'K', 'М' => 'M', 'Н' => 'H',
        'О' => 'O', 'Р' => 'P', 'С' => 'C', 'Т' => 'T', 'Х' => 'X',
        'а' => 'a', 'е' => 'e', 'о' => 'o', 'р' => 'p', 'с' => 'c', 'у' => 'y',
        'х' => 'x', 'і' => 'i', 'ј' => 'j', 'ѕ' => 's', 'ԁ' => 'd', 'ԛ' => 'q',
        'ԝ' => 'w', 'І' => 'I', 'Ј' => 'J', 'Ѕ' => 'S', 'У' => 'Y',
        'ч' => 'u', 'п' => 'n', 'т' => 'm',
        _ => c,
    }
}

fn translate_homo(s: &str) -> String {
    s.chars().map(homo_char).collect()
}

fn latinise(t: &str) -> String {
    static BRACK_RX: OnceLock<Regex> = OnceLock::new();
    static PAREN_RX: OnceLock<Regex> = OnceLock::new();
    let brack_rx = BRACK_RX.get_or_init(|| Regex::new(r"^\s*\[[^\]]{1,8}\]").unwrap());
    let paren_rx = PAREN_RX.get_or_init(|| Regex::new(r"\(([^()]{2,22})\)").unwrap());

    let t1 = brack_rx.replace_all(t, |caps: &regex::Captures<'_>| translate_homo(caps.get(0).unwrap().as_str()));
    paren_rx
        .replace(&t1, |caps: &regex::Captures<'_>| format!("({})", translate_homo(caps.get(1).unwrap().as_str())))
        .into_owned()
}

const VERBS: &str = r"(?:is on |is asking|is defending|is going|has (?:slain|shut|crushed|drawn|targeted|stolen|destroyed|marked)|signals |purchased |wants to |is (?:dominating|unstoppable|legendary|godlike|on a)|I?is on a )";

fn fix_rules() -> &'static Vec<(FancyRegex, &'static str)> {
    static RULES: OnceLock<Vec<(FancyRegex, &'static str)>> = OnceLock::new();
    RULES.get_or_init(|| {
        [
            (r"\bIs on\b", "is on"),
            (r"\bvas?y\b", "way"),
            (r"\b(thar|thae|thzt|chat|thac)\b(?= enem)", "that"),
            (r"\bc?n[ae]?m[il1]es\b|\bcncmies\b|\benemics\b|\bcnemies\b", "enemies"),
            (r"\barc\b(?= missing)", "are"),
            (r"\bonomy\b|\bcnomy\b|\benery\b", "enemy"),
            (r"\bretr[ec]at\b|\bretrest\b", "retreat"),
            (r"\btarg[eo]?c?ed\b|\btargoted\b", "targeted"),
            (r"\bultimace\b", "ultimate"),
            (r"\bsign?ais\b", "signals"),
            (r"\bco be\b", "to be"),
            (r"\bst[eo]l[eo]n\b|\bsteleri\b", "stolen"),
            (r"\bshu[ert]\b(?= down)", "shut"),
            (r"\bu[s5][e3]d\b", "used"),
            (r"\bFl[a4]sh\b|\bFiash\b|\bF1ash\b", "Flash"),
            (r"^[\[(|]?(T[a-z3]{2}m|Tearn|T[a-z]a?rn|[TFtfI1|]eam|eam)[\])|]?(?=\s)", "[Team]"),
            (r"^[\[(|]?(A[l1I|T]{2}|AII|AIl|AlI|A[il1I.|n]{1,3})[\])|T]?(?=\s)", "[All]"),
        ]
        .into_iter()
        .map(|(pat, rep)| (FancyRegex::new(pat).expect(pat), rep))
        .collect()
    })
}

pub fn canon(text: &str) -> String {
    static WS_RX: OnceLock<Regex> = OnceLock::new();
    static CYR_RX: OnceLock<Regex> = OnceLock::new();
    static PAREN_CHAMP_RX: OnceLock<Regex> = OnceLock::new();
    static OPEN_CHAMP_RX: OnceLock<FancyRegex> = OnceLock::new();
    static SPLIT_CHAMP_RX: OnceLock<Regex> = OnceLock::new();
    static STRAY_GLYPH_RX: OnceLock<FancyRegex> = OnceLock::new();
    static SEMI_RX: OnceLock<Regex> = OnceLock::new();
    static COLON_VERB_RX: OnceLock<FancyRegex> = OnceLock::new();
    static COLON_NORM_RX: OnceLock<Regex> = OnceLock::new();
    static USED_RX: OnceLock<FancyRegex> = OnceLock::new();
    static SCOPE_STRAY_RX: OnceLock<Regex> = OnceLock::new();
    static MISSING_COLON_CHECK: OnceLock<Regex> = OnceLock::new();
    static MISSING_COLON_FIX: OnceLock<Regex> = OnceLock::new();
    static PUNCT_SPACE_RX: OnceLock<FancyRegex> = OnceLock::new();

    let ws_rx = WS_RX.get_or_init(|| Regex::new(r"\s+").unwrap());
    let cyr_rx = CYR_RX.get_or_init(|| Regex::new(r"[Ѐ-ӿ]").unwrap());
    let paren_champ_rx = PAREN_CHAMP_RX.get_or_init(|| Regex::new(r"\(([^()]{2,22})\)").unwrap());
    let open_champ_rx = OPEN_CHAMP_RX.get_or_init(|| FancyRegex::new(r"\(([^()\s:;]{2,20})(?=[:;,]?\s)").unwrap());
    let split_champ_rx = SPLIT_CHAMP_RX.get_or_init(|| Regex::new(r"\(([A-Z][\w']+)\) ([A-Z][\w']+)\)").unwrap());
    let stray_glyph_rx = STRAY_GLYPH_RX.get_or_init(|| {
        FancyRegex::new(r"\)\s+(?:[iIl|]|IM|M)(?=\s*:|\s+(?:is|has|signals|purchased|wants)\b)").unwrap()
    });
    let semi_rx = SEMI_RX.get_or_init(|| Regex::new(r"\)\s*[;,.]\s").unwrap());
    let colon_verb_rx = COLON_VERB_RX.get_or_init(|| FancyRegex::new(&format!(r"\)\s*[:;]\s*(?={VERBS})")).unwrap());
    let colon_norm_rx = COLON_NORM_RX.get_or_init(|| Regex::new(r"\)\s*:\s*").unwrap());
    let used_rx = USED_RX.get_or_init(|| {
        FancyRegex::new(r"(?:\s*[-–.,:;)\]]\s*|\s+)(?:used|usea|usod|uscd|uaed|usd|usec|ussd|useo)\b\s?[!.,:;|)\]]?\s+(?:[a-z1|]\s+(?=[A-Z]))?").unwrap()
    });
    let scope_stray_rx = SCOPE_STRAY_RX.get_or_init(|| Regex::new(r"^(\[\w+\]\s*)[(\[]").unwrap());
    // a chat line starts with its [Team]/[All]/[팀]/[전체]… tag (sometimes read as "[]"); pings never do
    static TAG_RX: OnceLock<Regex> = OnceLock::new();
    let tag_rx = TAG_RX.get_or_init(|| Regex::new(r"^\[[^\]]{0,6}\]").unwrap());
    let missing_colon_check = MISSING_COLON_CHECK.get_or_init(|| Regex::new(r"\)\s*:").unwrap());
    let missing_colon_fix = MISSING_COLON_FIX.get_or_init(|| Regex::new(r"\)[^\s:]?\s").unwrap());
    let punct_space_rx = PUNCT_SPACE_RX.get_or_init(|| FancyRegex::new(r"(?<![:\s])\s+([!.?,])(?=\s|$)").unwrap());

    let collapsed = ws_rx.replace_all(text, " ");
    let (ts, mut t) = split_ts(&collapsed);
    t = t
        .replace('（', "(")
        .replace('）', ")")
        .replace('：', ":")
        .replace('【', "(")
        .replace('「', "[");
    if cyr_rx.is_match(&t) {
        t = latinise(&t);
    }
    for (rx, rep) in fix_rules() {
        t = rx.replace_all(&t, *rep).into_owned();
    }

    if let Some(caps) = paren_champ_rx.captures(&t) {
        let full = caps.get(0).unwrap();
        let fixed = fix_champ(caps.get(1).unwrap().as_str());
        t = format!("{}({fixed}){}", &t[..full.start()], &t[full.end()..]);
    } else if let Ok(Some(caps)) = open_champ_rx.captures(&t) {
        let full = caps.get(0).unwrap();
        let fixed = fix_champ(caps.get(1).unwrap().as_str());
        t = format!("{}({fixed}){}", &t[..full.start()], &t[full.end()..]);
    }

    t = split_champ_rx.replace(&t, "($1 $2)").into_owned();
    t = stray_glyph_rx.replace(&t, ")").into_owned();
    t = semi_rx.replace(&t, "): ").into_owned();
    t = colon_verb_rx.replace(&t, ") ").into_owned();
    t = colon_norm_rx.replace(&t, "): ").into_owned();
    t = used_rx.replace_all(&t, " used ").into_owned();

    if tag_rx.is_match(&t) {
        t = scope_stray_rx.replace(&t, "$1").into_owned();
        // TFT's "[All] Name: (test) hi" has its colon already, before the bracket
        let colon_first = match (t.find(':'), t.find('(')) {
            (Some(c), Some(b)) => c < b,
            _ => false,
        };
        if !missing_colon_check.is_match(&t) && !colon_first {
            t = missing_colon_fix.replace(&t, "): ").into_owned();
        }
    }
    t = punct_space_rx.replace_all(&t, "$1").into_owned();

    // two rows read as one: the next line's timestamp in the middle, then its [tag] or a game message
    // ("yotengo lag 24:14 아군의항복투표가3/1표로부결됐습니다"). A time typed in chat ("flash 24:14") stays.
    static NEXT_LINE_RX: OnceLock<Regex> = OnceLock::new();
    let next_line_rx = NEXT_LINE_RX
        .get_or_init(|| Regex::new(r"\s\d{1,2}[:.]\d{2}\s*(?:\[|[가-힣]{4}[^\s]*[가-힣]{4})").unwrap());
    if ts.is_some() {
        if let Some(m) = next_line_rx.find(&t) {
            t.truncate(m.start());
        }
    }

    match ts {
        Some(ts_s) => format!("{ts_s} {t}"),
        None => t,
    }
}

fn broken_scope(name: &str) -> (Option<String>, String) {
    static BRACK_CLOSED_RX: OnceLock<Regex> = OnceLock::new();
    static BRACK_RX: OnceLock<Regex> = OnceLock::new();
    static A_RX: OnceLock<Regex> = OnceLock::new();
    let brack_closed_rx = BRACK_CLOSED_RX.get_or_init(|| Regex::new(r"^[^\[\]]{0,3}\[+\s*([^\]]{1,12}?)\]\s*(.*)$").unwrap());
    let brack_rx = BRACK_RX.get_or_init(|| Regex::new(r"^[^\[\]]{0,3}\[+\s*([^\]\s]*)[\]\s|]*\s*(.*)$").unwrap());
    let a_rx = A_RX.get_or_init(|| Regex::new(r"^[aá]").unwrap());

    if name.contains('[') && name.contains(']') {
        if let Some(caps) = brack_closed_rx.captures(name) {
            let tag: String = caps
                .get(1)
                .unwrap()
                .as_str()
                .chars()
                .filter(|c| !c.is_whitespace())
                .collect::<String>()
                .to_lowercase();
            let rest = caps.get(2).unwrap().as_str().trim_matches(|c: char| "[] ".contains(c)).to_string();
            let scope = if tag.starts_with('t') || tag.contains("eam") || tag.contains("arn") {
                Some("Team".to_string())
            } else if a_rx.is_match(&tag) {
                Some("All".to_string())
            } else if tag.starts_with('p') {
                Some("Party".to_string())
            } else {
                None
            };
            let final_name = if rest.is_empty() { name.to_string() } else { rest };
            return (scope, final_name);
        }
    }

    if !name.contains('[') {
        let delim = if name.contains(']') { ']' } else { ' ' };
        let (tag_raw, rest) = name.split_once(delim).unwrap_or((name, ""));
        let tag = tag_raw.trim_matches(|c: char| "[]()|Dj1".contains(c)).to_lowercase();
        let scope = if tag.starts_with('t') || tag.contains("eam") || tag.contains("arn") {
            "Team"
        } else if tag.starts_with('p') {
            "Party"
        } else {
            "All"
        };
        return (Some(scope.to_string()), rest.trim().to_string());
    }
    let Some(caps) = brack_rx.captures(name) else {
        return (None, name.trim_matches(|c: char| "[] ".contains(c)).to_string());
    };
    let tag = caps.get(1).unwrap().as_str().to_lowercase();
    let rest = caps.get(2).unwrap().as_str().trim_matches(|c: char| "[] ".contains(c)).to_string();
    let scope = if tag.starts_with('t') || tag.contains("eam") || tag.contains("arn") {
        Some("Team".to_string())
    } else if a_rx.is_match(&tag) {
        Some("All".to_string())
    } else if tag.starts_with('p') {
        Some("Party".to_string())
    } else {
        None
    };
    let final_name = if rest.is_empty() { name.to_string() } else { rest };
    (scope, final_name)
}

fn ping_body_rx() -> &'static Regex {
    static RX: OnceLock<Regex> = OnceLock::new();
    RX.get_or_init(|| {
        Regex::new(
            r"(\bAl[il1]ve$)|([Ss]pawning\b)|([Rr]es?p\w{2,5}ing\b)|(\(in \d+s?\)?$)|(True Damage)|(\b\d+s - \d+)|(^Wait\W*[Ff]or\b)|(^[QWER] ?- )|(^[QWER] ?[-–] ?\d+ ?s)|(Can purchase)|( - Can$)|(\bNeed \d+ ?gold)|(^(Mana|Health|Energy) [\d|IlO]+ ?%)|(^Ping is \d+ ?ms)|(\d+ charges?$)|(Not learned yet)|(Not enough (Mana|Energy))|(^NO [QWER]$)|( - Ready$)|(^Ready$)|(^signals )|(^Smite - )|( - \d+s\b)|(^Level \d+)|(^\d+ ?[Gg]old)|(Quest Complete)|(^(?:[A-Z][\w']+ ){1,3}[-–]? ?Ready$)",
        )
        .unwrap()
    })
}

pub fn is_status_ping(msg: &str) -> bool {
    if ping_body_rx().is_match(msg) {
        return true;
    }
    let d = data();
    let left = msg.split(" - ").next().unwrap_or(msg);
    let words: Vec<&str> = left.split_whitespace().collect();
    for k in [1, 2, 3] {
        if words.len() <= k {
            break;
        }
        let ch = words[..k].join(" ");
        if d.champs_set.contains(&ch)
            || (ch.chars().count() >= 4 && fuzzy(&ch, &d.champs, 85.0).is_some())
        {
            let rest = words[k..].join(" ");
            let first = rest.split_whitespace().next().unwrap_or("");
            if fuzzy(&rest, &d.status_words, 80.0).is_some()
                || matches!(first, "R" | "Q" | "W" | "E")
            {
                return true;
            }
        }
    }
    fuzzy(msg, &d.status_words, 85.0).is_some()
}

pub fn strip_stray(msg_in: &str) -> String {
    static RX1: OnceLock<FancyRegex> = OnceLock::new();
    static RX2: OnceLock<FancyRegex> = OnceLock::new();
    static RX3: OnceLock<FancyRegex> = OnceLock::new();

    let rx1 = RX1.get_or_init(|| FancyRegex::new(r"^(?:[Il|1]\s*)?[;:|,.'`]+\s*(?=\S)").unwrap());
    let rx2 = RX2.get_or_init(|| FancyRegex::new(r"^(?:il|l|\||1)\s+(?=[a-záéíóúñ])").unwrap());
    let rx3 = RX3.get_or_init(|| FancyRegex::new(r"(?<=\w) [:;](?=[a-záéíóúñ]{3,})").unwrap());

    // a face the player typed (":V", ":D", ":c", ";)") keeps its colon: only a mark with space or text after it is noise
    static FACE: OnceLock<FancyRegex> = OnceLock::new();
    let face = FACE.get_or_init(|| FancyRegex::new(r"^[:;]['’-]?[vVDcC3pPoO()\[\]/|]+(?=\s|$)").unwrap());
    let mut msg = if face.is_match(msg_in).unwrap_or(false) {
        msg_in.to_string()
    } else {
        rx1.replace(msg_in, "").into_owned()
    };
    msg = rx2.replace(&msg, "").into_owned();
    msg = rx3.replace_all(&msg, " ").into_owned();

    if msg.starts_with("i ") || msg.starts_with("I ") || msg.starts_with("l ") {
        if is_spanish(&msg[2..]) {
            msg = msg[2..].to_string();
        }
    }
    strip_junk_tail(&msg)
}

/// Drops noise read past the end of a Latin-script message as loose Korean letters and quote marks
/// ("tu flamer y hablas mucho‘ㄱ“ㄱㅎ“흐ㄱㅈㄱ"). Laughter and crying ("jaja ㅋㅋㅋ", "ㅠㅠ") stay.
pub fn strip_junk_tail(msg: &str) -> String {
    let is_latin = |c: char| c.is_ascii_alphanumeric() || ('À'..='ɏ').contains(&c);
    let Some((cut, last)) = msg.char_indices().filter(|&(_, c)| is_latin(c)).last() else {
        return msg.to_string();
    };
    let tail = &msg[cut + last.len_utf8()..];
    let (mut jamo, mut syll, mut sym, mut laugh) = (0, 0, 0, 0);
    for c in tail.chars().filter(|c| !c.is_whitespace()) {
        match c {
            'ㅋ' | 'ㅎ' | 'ㅠ' | 'ㅜ' => {
                jamo += 1;
                laugh += 1;
            }
            'ㄱ'..='ㅣ' => jamo += 1,
            '가'..='힣' => syll += 1,
            '?' | '!' | '.' | '~' => {}
            _ if !c.is_alphanumeric() => sym += 1,
            _ => return msg.to_string(),
        }
    }
    // glued straight onto the last word ("wTFㄱㄱㅅㄱ"): nobody types Korean letters without a space there
    let glued = tail.chars().next().is_some_and(|c| !c.is_whitespace());
    if jamo >= 2 && jamo > laugh && syll <= 1 && (sym >= 1 || glued && jamo >= 3) && jamo + syll + sym >= 3 {
        return msg[..cut + last.len_utf8()].trim_end().to_string();
    }
    msg.to_string()
}

pub fn norm_spell(champ: &str, spell: &str) -> String {
    static UPGRADE_RX: OnceLock<Regex> = OnceLock::new();
    let upgrade_rx = UPGRADE_RX.get_or_init(|| Regex::new(r"^(?:Unl\w*|Primal) ").unwrap());

    if spell.starts_with('R') {
        let second = spell.chars().nth(1);
        if second.is_none() || matches!(second, Some(' ' | '-' | '–' | '.' | ',' | '=')) {
            return "R".to_string();
        }
    }
    let d = data();
    if let Some(ult) = d.ults.get(champ) {
        if fuzz::ratio(spell.to_lowercase().chars(), ult.to_lowercase().chars()) * 100.0 >= 70.0 {
            return "R".to_string();
        }
    }
    let s = upgrade_rx.replace(spell, "");
    if let Some(summ) = fuzzy(&s, &d.summs, 60.0) {
        return summ.to_string();
    }
    if let Some(ult) = d.ults.get(champ) {
        if spell.chars().count() >= 6
            && crate::partial_ratio(&spell.to_lowercase(), &ult.to_lowercase()) >= 75.0
        {
            return "R".to_string();
        }
    }
    spell.to_string()
}

pub fn ult_owner(spell: &str) -> (Option<String>, f64) {
    static R_PREFIX_RX: OnceLock<Regex> = OnceLock::new();
    let rx = R_PREFIX_RX.get_or_init(|| Regex::new(r"^R\s*[-–]?\s*").unwrap());
    let name = rx
        .replace(spell, "")
        .trim_matches(|c: char| " .!".contains(c))
        .to_lowercase();
    if name.chars().count() < 5 {
        return (None, 0.0);
    }
    let d = data();
    let nc: Vec<char> = name.chars().collect();
    let mut best: Option<(&str, f64)> = None;
    for (ult_low, owner) in &d.ult_owners {
        let r = fuzz::ratio(nc.iter().copied(), ult_low.chars()) * 100.0;
        if best.map(|(_, br)| r > br).unwrap_or(true) {
            best = Some((owner.as_str(), r));
        }
    }
    match best {
        Some((owner, score)) => (Some(owner.to_string()), score),
        None => (None, 0.0),
    }
}

fn ping_spell_rx() -> &'static Regex {
    static RX: OnceLock<Regex> = OnceLock::new();
    RX.get_or_init(|| {
        Regex::new(
            r"^(?P<pinger>.+?) ?\((?P<pchamp>[^)]+)\)\S{0,2} (?P<champ>\S.*?):? used (?P<spell>R\b.*?|[A-ZÀ-Ý]\S{0,2}\s*[-–=]\s.*?|[A-Z][\w ]+?)[.!]?(?: ?\(.*)?$",
        )
        .unwrap()
    })
}

pub struct Roster {
    pub min_reads: usize,
    pub reads: HashMap<String, usize>,
    pub last_secs: Option<i32>,
}

impl Default for Roster {
    fn default() -> Self {
        Self::new(2)
    }
}

impl Roster {
    pub fn new(min_reads: usize) -> Self {
        Self {
            min_reads,
            reads: HashMap::new(),
            last_secs: None,
        }
    }

    pub fn observe(&mut self, text: &str) {
        let (ts, t) = split_ts(text);
        if let Some(ts_s) = ts {
            let mm: i32 = ts_s[..2].parse().unwrap_or(0);
            let ss: i32 = ts_s[3..].parse().unwrap_or(0);
            let secs = mm * 60 + ss;
            if let Some(prev) = self.last_secs {
                if secs < prev - 300 {
                    self.reads.clear();
                    self.last_secs = None;
                }
            }
            self.last_secs = Some(match self.last_secs {
                Some(prev) => prev.max(secs),
                None => secs,
            });
        }
        let t = if ping_spell_rx().is_match(&t) { t } else { crate::locale_ping::to_english(&t).unwrap_or(t) };
        if !t.starts_with('[') {
            if let Some(caps) = ping_spell_rx().captures(&t) {
                let ch = caps.name("champ").unwrap().as_str().trim();
                if data().champs_set.contains(ch) {
                    *self.reads.entry(ch.to_string()).or_insert(0) += 1;
                }
            }
        }
    }

    pub fn champs(&self) -> Vec<String> {
        self.reads
            .iter()
            .filter_map(|(c, &n)| if n >= self.min_reads { Some(c.clone()) } else { None })
            .collect()
    }
}

pub fn match_champ(name_in: &str, roster: Option<&Roster>) -> (Option<String>, f64) {
    static LEAD_NON_ALPHA: OnceLock<Regex> = OnceLock::new();
    static LEAD_PREFIX: OnceLock<FancyRegex> = OnceLock::new();

    let lead_non_alpha = LEAD_NON_ALPHA.get_or_init(|| Regex::new(r"^[^A-Za-z]+").unwrap());
    let lead_prefix = LEAD_PREFIX.get_or_init(|| FancyRegex::new(r"^[A-Za-z]{1,2}\s*[:;]?\s+(?=[A-Z])").unwrap());

    let name = name_in.replace('"', "'").replace('`', "'").trim().to_string();
    let c1 = lead_non_alpha.replace(&name, "").into_owned();
    let c2 = lead_prefix.replace(&c1, "").into_owned();

    let mut cands: Vec<String> = Vec::new();
    for raw in [name, c1, c2] {
        let s = raw.trim_matches(|c: char| " .:;-".contains(c)).to_string();
        if !s.is_empty() && !cands.contains(&s) {
            cands.push(s);
        }
    }

    let d = data();
    for c in &cands {
        if d.champs_set.contains(c) {
            return (Some(c.clone()), 100.0);
        }
    }

    let mut best: Option<String> = None;
    let mut score = 0.0_f64;
    for c in &cands {
        for cand in [c.as_str(), &c.replace(' ', "")] {
            let cc: Vec<char> = cand.chars().collect();
            let mut local_best: Option<(&str, f64)> = None;
            for ch in &d.champs {
                let r = fuzz::ratio(cc.iter().copied(), ch.chars()) * 100.0;
                if local_best.map(|(_, br)| r > br).unwrap_or(true) {
                    local_best = Some((ch.as_str(), r));
                }
            }
            if let Some((bch, r)) = local_best {
                if r > score {
                    best = Some(bch.to_string());
                    score = r;
                }
            }
        }
    }

    let pool: Vec<String> = roster.map(|r| r.champs()).unwrap_or_default();
    if !pool.is_empty() {
        let mut rb: Option<String> = None;
        let mut rs = 0.0_f64;
        for c in &cands {
            let cc: Vec<char> = c.chars().collect();
            let mut local_best: Option<(&str, f64)> = None;
            for ch in &pool {
                let r = fuzz::ratio(cc.iter().copied(), ch.chars()) * 100.0;
                if local_best.map(|(_, br)| r > br).unwrap_or(true) {
                    local_best = Some((ch.as_str(), r));
                }
            }
            if let Some((bch, r)) = local_best {
                if r > rs {
                    rb = Some(bch.to_string());
                    rs = r;
                }
            }
        }
        if rs >= 50.0 && rs >= score - 20.0 {
            return (rb, rs);
        }
    }
    if score >= 60.0 { (best, score) } else { (None, score) }
}

pub fn classify(line: &str, roster: Option<&Roster>) -> LineInfo {
    classify_with(line, roster, true)
}

/// `classify`; with `need_ts` false a player line needs no timestamp (chat read where timestamps are off).
pub fn classify_with(line: &str, roster: Option<&Roster>, need_ts: bool) -> LineInfo {
    static B_FOR_R: OnceLock<Regex> = OnceLock::new();
    static PING_ANY: OnceLock<Regex> = OnceLock::new();
    static SYSTEM: OnceLock<Regex> = OnceLock::new();
    static PLAYER: OnceLock<Regex> = OnceLock::new();
    static TAG_WORD: OnceLock<Regex> = OnceLock::new();
    static PING_FALLBACK_MSG: OnceLock<Regex> = OnceLock::new();
    static PING_FALLBACK_LINE: OnceLock<Regex> = OnceLock::new();

    let b_for_r = B_FOR_R.get_or_init(|| Regex::new(r" used [BP8]\.?\s*[-–]\s*| used [BP8]\.\s+").unwrap());
    let ping_any = PING_ANY.get_or_init(|| {
        Regex::new(r"^(?P<pinger>.+?) \((?P<pchamp>[^)]+)\) (signals|is on the way|is on his way|is asking for|has targeted|purchased|is defending|wants to push|wants to fist bump|[A-Z][a-z]+ Quest Complete|is going to|has marked|pinged)").unwrap()
    });
    let system = SYSTEM.get_or_init(|| {
        Regex::new(r"(has slain|has shut down|killing spree|rampage|unstoppable|dominating|godlike|legendary|first blood|has stolen|Bounty|Bounties|destroyed|captured|crushed|Baron Nashor|Drake|Dragon|Voidgrubs|Rift Herald|Atakhan|Type /help|fist bump|has been slain|executed|\bAce\b|has left|reconnected|disconnected|surrender|Surrender|You must wait|double kill|triple kill|quadra kill|penta kill|Welcome to|minions have spawned|has spawned|is on fire|Your team|The enemy team|Victory|Defeat|has been muted|chat is disabled|/mute|/ignore)").unwrap()
    });
    let player = PLAYER.get_or_init(|| {
        Regex::new(r"^(?:\[(?P<scope>All|Team|Party)\]\s*)?(?P<name>[^():]{1,24}?) ?\((?P<champ>[^)]*)\): ?(?P<msg>.+)$").unwrap()
    });
    let tag_word = TAG_WORD.get_or_init(|| Regex::new(r"^[\[(|D]?(?:A[lIi1|T]{1,2}|Á[lIi1]{0,2}|T[ea]{1,2}[mrn]{1,2}i?)[\])jl|1]?\s+\S").unwrap());
    let ping_fallback_msg = PING_FALLBACK_MSG.get_or_init(|| Regex::new(r"^[A-Z][\w'.]*(?: [\w'.]+){0,2} used \S").unwrap());
    let ping_fallback_line = PING_FALLBACK_LINE.get_or_init(|| Regex::new(r"^.{1,30} \([^)]+\) ").unwrap());

    let (ts, t_raw) = split_ts(line);
    let mut t = b_for_r.replace_all(&t_raw, " used R - ").into_owned();
    if !ping_spell_rx().is_match(&t) {
        if let Some(e) = crate::locale_ping::to_english(&t) {
            t = e;
        }
    }

    if !t.starts_with('[') {
        if let Some(caps) = ping_spell_rx().captures(&t) {
            let (mut champ, cscore) = match_champ(caps.name("champ").unwrap().as_str(), roster);
            let raw_spell = caps.name("spell").unwrap().as_str().trim();
            let mut spell = champ.as_deref().map(|c| norm_spell(c, raw_spell));
            let (owner, oscore) = ult_owner(raw_spell);
            if (spell.as_deref() == Some("R") || champ.is_none())
                && owner.is_some()
                && owner != champ
                && cscore < 100.0
                && (oscore >= 85.0 || (oscore >= 75.0 && oscore > cscore))
            {
                champ = owner;
                spell = Some("R".to_string());
            }
            let d = data();
            if let (Some(c), Some(sp)) = (champ, spell) {
                if sp == "R" || d.summs_set.contains(&sp) {
                    return LineInfo::PingSpell {
                        champ: c,
                        spell: sp,
                        pinger: caps.name("pinger").unwrap().as_str().to_string(),
                        ts,
                    };
                }
            }
        }
    }

    if ping_any.is_match(&t) {
        return LineInfo::Ping;
    }

    if let Some(caps) = player.captures(&t) {
        let msg = strip_stray(caps.name("msg").unwrap().as_str().trim());
        let scope_opt = caps.name("scope").map(|m| m.as_str().to_string());
        if scope_opt.is_none() && is_status_ping(&msg) {
            return LineInfo::Ping;
        }
        // a ping whose sender was read as junk, in front of the champion ("구ㄱ (Kai'Sa): Milio used Exhaustㅠ"):
        // read again as the ping it is. Never with a readable chat tag: that is what a player typed.
        if scope_opt.is_none() {
            static JUNK_SENDER_RX: OnceLock<Regex> = OnceLock::new();
            let junk_sender_rx = JUNK_SENDER_RX
                .get_or_init(|| Regex::new(r"^[^\s(]{0,4}\s?\((?P<champ>[^()]{2,20})\)\s?:?\s*(?P<rest>\S.*)$").unwrap());
            if let Some(j) = junk_sender_rx.captures(&msg) {
                if let (Some(champ), sc) = match_champ(&j["champ"], roster) {
                    if sc >= 80.0 {
                        // single Korean letters at the end of an English ping are misread specks
                        let rest = j["rest"].trim_end_matches(|c: char| ('ㄱ'..='ㅣ').contains(&c) || c == ' ');
                        let again = format!("{} x ({champ}) {rest}", ts.as_deref().unwrap_or(""));
                        let got = classify_with(again.trim(), roster, need_ts);
                        if matches!(got, LineInfo::PingSpell { .. }) || is_status_ping(rest) {
                            return if matches!(got, LineInfo::PingSpell { .. }) { got } else { LineInfo::Ping };
                        }
                    }
                }
            }
        }
        if scope_opt.is_none() && system.is_match(&msg) && msg.split_whitespace().count() <= 6 {
            return LineInfo::System;
        }
        // two chat lines read as one ("... 03#14[팀] kelCa98 (사일러스): 봇갱좀"): not a message of its own
        static MERGED_RX: OnceLock<Regex> = OnceLock::new();
        let merged_rx = MERGED_RX.get_or_init(|| Regex::new(r"\[[^\]]{0,6}\]\s*\S{2,24}\s*\([^)]{0,16}\)\s*:").unwrap());
        if merged_rx.is_match(&msg) {
            return LineInfo::Other;
        }
        let mut champ = caps.name("champ").unwrap().as_str().to_string();
        if !data().champs_set.contains(&champ) {
            // a client in another language writes the champion's name in that language
            champ = crate::locale_ping::english_name(&champ);
        }
        // misread further than a fuzzy match over every champion allows ("Orianna" -> "Onama"): the closest of
        // the champions already seen in this game, when it is close enough to be that one
        if !data().champs_set.contains(&champ) && champ.chars().filter(|c| c.is_alphabetic()).count() >= 4 {
            if let Some(pool) = roster.map(|r| r.champs()).filter(|p| !p.is_empty()) {
                if let Some(c) = fuzzy(champ.trim(), &pool, 50.0) {
                    champ = c.to_string();
                }
            }
        }
        // a champion name in a script the reading pass does not read (a Korean client's "(사일러스)" on a line
        // read as Latin text) comes out empty or as a symbol or two: still a chat line when the rest is there
        // ...or as a few wrong letters ("(트리스타나)" -> "(EELF)"), when the tag was not readable either ("[팀]" ->
        // "[]", "[E!]"): a client in a script this pass does not read, and the line is chat all the same
        static UNREAD_TAG_RX: OnceLock<Regex> = OnceLock::new();
        let unread_tag = scope_opt.is_none()
            && UNREAD_TAG_RX
                .get_or_init(|| Regex::new(r"^\[[^A-Za-z\]]{0,4}[A-Za-z]{0,2}[^A-Za-z\]]{0,3}\]\s*\S").unwrap())
                .is_match(caps.name("name").unwrap().as_str().trim());
        let unread_champ = (champ.chars().filter(|c| c.is_ascii_alphabetic()).count() <= 2
            || (unread_tag && champ.chars().count() <= 14))
            && ts.is_some()
            && !caps.name("name").unwrap().as_str().trim().is_empty();
        if unread_champ && !data().champs_set.contains(&champ) {
            champ = String::new();
        }
        if (!data().champs_set.contains(&champ) && !unread_champ) || (need_ts && ts.is_none()) {
            return LineInfo::Other;
        }
        if scope_opt.is_none() && ping_fallback_msg.is_match(&msg) {
            return LineInfo::Ping;
        }
        let mut name = caps.name("name").unwrap().as_str().trim().to_string();
        let mut scope = scope_opt;
        if scope.is_none() {
            static BROKEN_EAM_RX: OnceLock<Regex> = OnceLock::new();
            let broken_eam_rx = BROKEN_EAM_RX.get_or_init(|| Regex::new(r"^(?i)\[?\s*(?:[TFtfI1|]?eam)\s*\]\s+\S").unwrap());
            if !name.contains('[') && !name.contains(']') && !tag_word.is_match(&name) && !broken_eam_rx.is_match(&name) {
                return LineInfo::Ping;
            }
            let (s, n) = broken_scope(&name);
            scope = s;
            name = n;
        }
        static DUP_SCOPE_RX: OnceLock<Regex> = OnceLock::new();
        let dup_scope_rx = DUP_SCOPE_RX.get_or_init(|| {
            Regex::new(r"^(?i)(?:\[?\s*(?:[TFtfI1|]?eam|T[a-z3]{2}m|Tearn|A[l1I|]{1,2}|Party)\s*\]\s*)+").unwrap()
        });
        let stripped = dup_scope_rx.replace(&name, "").trim().to_string();
        if !stripped.is_empty() {
            name = stripped;
        }
        return LineInfo::Player {
            name,
            champ,
            msg,
            scope,
            ts: ts.unwrap_or_default(),
        };
    }

    // Teamfight Tactics: players have no champion ("[All] Name: message"). Only with the chat tag, so a League
    // system line ("Name: ...") never counts
    static TFT_RX: OnceLock<Regex> = OnceLock::new();
    let tft_rx = TFT_RX.get_or_init(|| {
        Regex::new(r"^\[(?P<scope>All|Team|Party)\]\s*(?P<name>[^\[\]():;]{2,24}?)\s*[:;]\s*(?P<msg>\S.*)$").unwrap()
    });
    if let Some(caps) = tft_rx.captures(&t) {
        let msg = strip_stray(caps.name("msg").unwrap().as_str().trim());
        let name = caps.name("name").unwrap().as_str().trim().to_string();
        if (ts.is_some() || !need_ts) && !system.is_match(&msg) && !name.is_empty() {
            return LineInfo::Player {
                name,
                champ: String::new(),
                msg,
                scope: Some(caps.name("scope").unwrap().as_str().to_string()),
                ts: ts.unwrap_or_default(),
            };
        }
    }

    if system.is_match(&t) {
        return LineInfo::System;
    }
    if ping_fallback_line.is_match(&t) {
        return LineInfo::Ping;
    }
    LineInfo::Other
}

pub fn cls3(c: &str) -> &str {
    match c {
        "player" | "ping_spell" => c,
        _ => "dropped",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn team_broken_scope_variants() {
        let cases = [
            "00:36 [T Feam] kelCa98 (Rumble): ojala te mueras",
            "00:38 [T eam] kelCa98 (Rumble): puta rata",
            "00:36 Feam] kelCa98 (Rumble): hola",
            "00:38 eam] kelCa98 (Rumble): hola",
            "00:36 [Team] Feam] kelCa98 (Rumble): hola",
            "00:38 [Team] eam] kelCa98 (Rumble): hola",
        ];
        for raw in cases {
            let c = canon(raw);
            match classify(&c, None) {
                LineInfo::Player { name, champ, scope, .. } => {
                    assert_eq!(scope.as_deref(), Some("Team"), "failed scope for raw={raw} canon={c}");
                    assert_eq!(name, "kelCa98", "failed name for raw={raw} canon={c}");
                    assert_eq!(champ, "Rumble");
                }
                other => panic!("expected Player for raw={raw} canon={c}, got {other:?}"),
            }
        }
    }
}
