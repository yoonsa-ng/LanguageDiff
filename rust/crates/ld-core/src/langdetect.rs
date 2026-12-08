use fancy_regex::Regex as FancyRegex;
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;
use unicode_normalization::UnicodeNormalization;

use crate::prepare::is_spanish;

pub const LATIN_LANGS: &[&str] = &[
    "en", "es", "pt", "fr", "de", "it", "pl", "tr", "vi", "nl", "ro", "cs", "hu",
];

struct LangIdModel {
    nb_classes: Vec<String>,
    nb_pc: Vec<f32>,
    nb_ptc: Vec<f32>, // row-major: feat * n_classes + cls
    tk_nextmove: Vec<u32>,
    tk_row: Vec<u32>,
    tk_output: Vec<i32>,
}

static MODEL: OnceLock<LangIdModel> = OnceLock::new();

fn model() -> &'static LangIdModel {
    MODEL.get_or_init(|| {
        let path = crate::rust_data_dir().join("langid_latin.bin");
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()));
        assert!(bytes.len() >= 28 && &bytes[..8] == b"LDLI0001", "invalid langid_latin.bin header");
        let mut off = 8;
        let read_u32 = |off: &mut usize| -> u32 {
            let v = u32::from_le_bytes(bytes[*off..*off + 4].try_into().unwrap());
            *off += 4;
            v
        };
        let n_classes = read_u32(&mut off) as usize;
        let n_features = read_u32(&mut off) as usize;
        let n_nextmove = read_u32(&mut off) as usize;
        let n_row = read_u32(&mut off) as usize;
        let n_output = read_u32(&mut off) as usize;

        let mut nb_classes = Vec::with_capacity(n_classes);
        for _ in 0..n_classes {
            let len = u16::from_le_bytes(bytes[off..off + 2].try_into().unwrap()) as usize;
            off += 2;
            let s = String::from_utf8(bytes[off..off + len].to_vec()).expect("valid utf8 class");
            off += len;
            nb_classes.push(s);
        }

        let read_f32_vec = |off: &mut usize, count: usize| -> Vec<f32> {
            let mut out = Vec::with_capacity(count);
            for _ in 0..count {
                out.push(f32::from_le_bytes(bytes[*off..*off + 4].try_into().unwrap()));
                *off += 4;
            }
            out
        };
        let read_u32_vec = |off: &mut usize, count: usize| -> Vec<u32> {
            let mut out = Vec::with_capacity(count);
            for _ in 0..count {
                out.push(u32::from_le_bytes(bytes[*off..*off + 4].try_into().unwrap()));
                *off += 4;
            }
            out
        };
        let read_i32_vec = |off: &mut usize, count: usize| -> Vec<i32> {
            let mut out = Vec::with_capacity(count);
            for _ in 0..count {
                out.push(i32::from_le_bytes(bytes[*off..*off + 4].try_into().unwrap()));
                *off += 4;
            }
            out
        };

        let nb_pc = read_f32_vec(&mut off, n_classes);
        let nb_ptc = read_f32_vec(&mut off, n_features * n_classes);
        let tk_nextmove = read_u32_vec(&mut off, n_nextmove);
        let tk_row = read_u32_vec(&mut off, n_row);
        let tk_output = read_i32_vec(&mut off, n_output);

        LangIdModel {
            nb_classes,
            nb_pc,
            nb_ptc,
            tk_nextmove,
            tk_row,
            tk_output,
        }
    })
}

fn langid_classify(text: &str) -> (&'static str, f64) {
    let m = model();
    let encoded_str: String = if text.chars().filter(|c| c.is_alphabetic()).all(|c| c.is_uppercase())
        && text.chars().any(|c| c.is_alphabetic())
    {
        text.to_lowercase().nfc().collect()
    } else {
        text.nfc().collect()
    };
    let bytes = encoded_str.as_bytes();

    let mut state: usize = 0;
    let mut counts: HashMap<usize, u32> = HashMap::new();
    for &b in bytes {
        let row_off = (m.tk_row[state] as usize) << 8;
        state = m.tk_nextmove[row_off + (b as usize)] as usize;
        let f = m.tk_output[state];
        if f >= 0 {
            *counts.entry(f as usize).or_insert(0) += 1;
        }
    }

    let n_cls = m.nb_classes.len();
    let mut scores = if counts.is_empty() {
        vec![0.0_f32; n_cls]
    } else {
        let mut s = m.nb_pc.clone();
        for (feat, cnt) in counts {
            let w = (cnt as f32).ln_1p();
            let row = &m.nb_ptc[feat * n_cls..(feat + 1) * n_cls];
            for (c, &ptc) in row.iter().enumerate() {
                s[c] += w * ptc;
            }
        }
        s
    };

    let scale = 1.0_f32 / ((bytes.len().max(1)) as f32).sqrt();
    for s in &mut scores {
        *s *= scale;
    }
    let max_s = scores.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let mut sum = 0.0_f32;
    for s in &mut scores {
        *s = (*s - max_s).exp();
        sum += *s;
    }
    for s in &mut scores {
        *s /= sum;
    }

    let (best_idx, &best_p) = scores
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.partial_cmp(b.1).unwrap_or(std::cmp::Ordering::Equal))
        .unwrap();
    (m.nb_classes[best_idx].as_str(), best_p as f64)
}

fn pt_marks() -> &'static HashSet<&'static str> {
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| {
        [
            "vlw", "tmj", "blz", "nao", "não", "voce", "você", "vocês", "tbm", "mlk",
            "krl", "pqp", "agr", "dnv", "pfv", "pfvr", "cmg", "ctz", "ngm", "msm", "obrigado",
            "valeu", "fdp", "slk", "também", "muito", "jogo", "ganhar", "obg",
        ]
        .into_iter()
        .collect()
    })
}

/// English words that come with "vc" (voice chat): "join vc", "are you in vc", "get in vc".
const ENGLISH_NEAR_VC: &[&str] = &[
    "join", "in", "on", "get", "the", "you", "are", "come", "hop", "discord", "voice", "chat", "leave", "mic", "talk", "u",
];

pub fn detect(text: &str) -> (String, bool) {
    static HANGUL: OnceLock<Regex> = OnceLock::new();
    static KANA: OnceLock<Regex> = OnceLock::new();
    static HAN: OnceLock<Regex> = OnceLock::new();
    static CYR: OnceLock<Regex> = OnceLock::new();
    static LATIN: OnceLock<Regex> = OnceLock::new();
    static WORDS: OnceLock<Regex> = OnceLock::new();
    static PT_LAUGH: OnceLock<FancyRegex> = OnceLock::new();

    let hangul = HANGUL.get_or_init(|| Regex::new(r"[가-힯ᄀ-ᇿ㄰-㆏]").unwrap());
    let kana = KANA.get_or_init(|| Regex::new(r"[぀-ヿㇰ-ㇿｦ-ﾟ]").unwrap());
    let han = HAN.get_or_init(|| Regex::new(r"[一-鿿㐀-䶿]").unwrap());
    let cyr = CYR.get_or_init(|| Regex::new(r"[Ѐ-ӿ]").unwrap());
    let latin = LATIN.get_or_init(|| Regex::new(r"[A-Za-zÀ-ÖØ-öø-ÿĀ-ž]").unwrap());
    let words_rx = WORDS.get_or_init(|| Regex::new(r"[^\W\d_]{2,}").unwrap());
    let pt_laugh = PT_LAUGH.get_or_init(|| FancyRegex::new(r"(?i)(?<![a-z])k{4,}(?![a-z])").unwrap());

    // ツ, ・ and ー alone are faces and dots (¯\_(ツ)_/¯), not Japanese
    let c_ja = kana.find_iter(text).filter(|m| !matches!(m.as_str(), "ツ" | "・" | "ー" | "ｰ" | "･")).count();
    let c_ko = hangul.find_iter(text).count();
    let c_zh = han.find_iter(text).count();
    let c_ru = cyr.find_iter(text).count();
    let c_lat = latin.find_iter(text).count();

    if c_ja > 0 {
        return ("ja".to_string(), true);
    }
    for (code, cnt) in [("ko", c_ko), ("zh", c_zh), ("ru", c_ru)] {
        if cnt > 0 && (cnt as f64) >= 0.3 * (c_lat as f64) {
            return (code.to_string(), code == "ko" || code == "zh");
        }
    }

    let words: Vec<&str> = words_rx.find_iter(text).map(|m| m.as_str()).collect();
    let marks = pt_marks();
    // "vc" is "você", but in English "voice chat" ("join vc"): Portuguese only with no English word beside it
    let vc_pt = words.iter().any(|w| matches!(w.to_lowercase().as_str(), "vc" | "vcs"))
        // (split on spaces, so one-letter "u" counts: the word list holds only words of 2 letters or more)
        && !text.split_whitespace().any(|w| {
            ENGLISH_NEAR_VC.contains(&w.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase().as_str())
        });
    if vc_pt
        || words.iter().any(|w| marks.contains(w.to_lowercase().as_str()))
        || pt_laugh.is_match(text).unwrap_or(false)
    {
        return ("pt".to_string(), true);
    }

    // Chinese typed in pinyin ("women tou ba"): before the Latin-script guess, which calls it English
    if crate::pinyin::is_pinyin(text) && (crate::pinyin::is_sure_pinyin(text) || !is_spanish(text)) {
        return (crate::pinyin::CODE.to_string(), true);
    }

    let (lang, p) = if words.len() >= 2 {
        langid_classify(&text.to_lowercase())
    } else {
        ("en", 0.0)
    };
    if lang != "en" && lang != "es" && p >= 0.9 {
        return (lang.to_string(), true);
    }
    if is_spanish(text) {
        return ("es".to_string(), true);
    }
    if lang != "en" && p >= 0.6 {
        return (lang.to_string(), false);
    }
    ("en".to_string(), true)
}

pub fn base(code: &str) -> String {
    code.split('-').next().unwrap_or("").to_lowercase()
}
