use chrono::{DateTime, Local};
use fancy_regex::Regex as FancyRegex;
use rapidfuzz::fuzz;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use crate::gamelex;
use crate::langdetect::base;
use crate::prepare::{champs_map, ko_slang_pairs};

pub const MASTERED: usize = 10;
pub const SHOW: usize = 5;
pub const WORDS: usize = 2;
pub const SPARE: usize = 8;
pub const ONCE_LOOKUPS: usize = 12;

const INI: &[&str] = &[
    "g", "kk", "n", "d", "tt", "r", "m", "b", "pp", "s", "ss", "", "j", "jj", "ch", "k", "t", "p", "h",
];
const MED: &[&str] = &[
    "a", "ae", "ya", "yae", "eo", "e", "yeo", "ye", "o", "wa", "wae", "oe", "yo", "u", "wo", "we", "wi", "yu", "eu", "ui", "i",
];
const FIN: &[&str] = &[
    "", "k", "k", "k", "n", "n", "n", "t", "l", "k", "m", "l", "l", "l", "p", "l", "m", "p", "p", "t", "t", "ng", "t", "t", "k", "t", "p", "t",
];

fn romanise_word(word: &str) -> String {
    let mut out = Vec::new();
    for ch in word.chars() {
        let code = ch as u32;
        if (0xAC00..=0xD7A3).contains(&code) {
            let c = (code - 0xAC00) as usize;
            out.push(format!("{}{}{}", INI[c / 588], MED[(c % 588) / 28], FIN[c % 28]));
        } else {
            out.push(ch.to_string());
        }
    }
    if out.len() > 1 { out.join("-") } else { out.concat() }
}

pub fn romanise_ko(text: &str) -> String {
    text.split_whitespace()
        .map(romanise_word)
        .collect::<Vec<_>>()
        .join(" ")
}

fn lang_code(code: &str) -> String {
    let b = base(code);
    if b.starts_with("zh") { "zh".to_string() } else { b }
}

fn stop_words() -> &'static HashMap<&'static str, HashSet<&'static str>> {
    static STOP: OnceLock<HashMap<&'static str, HashSet<&'static str>>> = OnceLock::new();
    STOP.get_or_init(|| {
        let mut m = HashMap::new();
        m.insert(
            "es",
            "que los las del con por para una uno unos unas como pero mas más muy sus les nos este esta esto
            ese esa eso estos estas hay son está esta estan están fue ser era soy eres tiene tengo tienen hace
            hacer todo toda todos todas otro otra cuando donde quien porque pues bueno sea sin sobre entre hasta
            desde algo ella ellos yo tu tú mi mis te ti él usted ustedes lo le se ya si sí no"
                .split_whitespace()
                .collect(),
        );
        m.insert(
            "pt",
            "que os as dos das com por para uma uns umas como mas mais muito seu sua seus nos este esta isso
            esse essa isto tem tenho são está esta estão foi ser era sou ele ela eles elas voce você vc todo toda
            todos quando onde quem porque pois sem sobre entre até desde algo meu minha teu nao não sim aqui"
                .split_whitespace()
                .collect(),
        );
        m.insert(
            "en",
            "the and for are but not you your all any can had her was one our out his has him how its let
            who did get got this that with have from they will just what when there their them then than been
            were would could should into some like only also very much more here why yes now too way see
            well want know think going come back still even never always really okay yeah sure"
                .split_whitespace()
                .collect(),
        );
        m
    })
}

fn game_words_set() -> &'static HashSet<&'static str> {
    static GW: OnceLock<HashSet<&'static str>> = OnceLock::new();
    GW.get_or_init(|| {
        "mid bot top adc jg jgl jungle sup supp support ff afk lag ult ulti flash main otp gank ganks
        farm lane team op nerf buff ward wards drag dragon baron nash herald gg wp gj ez ggwp lol xd ok okay noob feed
        feeder int inting tilt carry push tp ignite smite heal exhaust ghost barrier cleanse tower inhib nexus elder
        soul grubs rift report lp elo mmr rank ranked solo duo flex free"
            .split_whitespace()
            .collect()
    })
}

/// A dictionary check for recap words, set by the app (Windows' spell checker): Some(false) keeps a word out of
/// the recap ("herro", "wasnt"); None (no dictionary for that language) lets it in.
static WORD_CHECK: OnceLock<fn(&str, &str) -> Option<bool>> = OnceLock::new();

pub fn set_word_check(f: fn(&str, &str) -> Option<bool>) {
    let _ = WORD_CHECK.set(f);
}

fn not_a_word(w: &str, lang: &str) -> bool {
    WORD_CHECK.get().and_then(|f| f(w, lang)) == Some(false)
}

fn is_game_word(w: &str) -> bool {
    game_words_set().contains(w)
        || gamelex::general_map().contains_key(w)
        || champs_map().contains_key(w)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct NoteEntry {
    pub term: String,
    #[serde(default)]
    pub reading: String,
    #[serde(default)]
    pub literal: String,
    #[serde(default)]
    pub meaning: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub auto: bool,
}

#[derive(Clone)]
pub struct CompiledNote {
    pub entry: NoteEntry,
    find: Finder,
}

/// How a note's words are found in a line.
#[derive(Clone)]
enum Finder {
    /// just these letters (Korean and Chinese words, which have no upper case)
    Plain(String),
    Rx(Box<FancyRegex>),
}

impl CompiledNote {
    /// Where the first one is (from byte, to byte).
    pub fn find_in(&self, text: &str) -> Option<(usize, usize)> {
        match &self.find {
            Finder::Plain(w) => text.find(w.as_str()).map(|i| (i, i + w.len())),
            Finder::Rx(rx) => rx.find(text).ok().flatten().map(|m| (m.start(), m.end())),
        }
    }
}

/// The notes of one language ("ko"), made ready when its first line comes: all of them together took 16 MB.
pub fn load_notes(only: &str) -> Vec<CompiledNote> {
    let p = crate::app_data_dir().join("phrase_notes.json");
    let raw = std::fs::read_to_string(&p).expect("read phrase_notes.json");
    let v: Value = serde_json::from_str(&raw).expect("parse phrase_notes.json");
    let mut noted: Vec<CompiledNote> = Vec::new();

    if !only.starts_with('_') {
        let lang = only;
        if let Some(arr) = v[only].as_array() {
            for item in arr {
                let term = item["term"].as_str().unwrap_or("").to_string();
                let pat_raw = item
                    .get("match")
                    .and_then(|m| m.as_str())
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| regex::escape(&term));
                let pat = if matches!(lang, "ko" | "zh" | "ja") {
                    format!("(?i){pat_raw}")
                } else {
                    format!(r"(?i)(?<![\w'])(?:{pat_raw})(?![\w'])")
                };
                let entry = NoteEntry {
                    term,
                    reading: item["reading"].as_str().unwrap_or("").to_string(),
                    literal: item["literal"].as_str().unwrap_or("").to_string(),
                    meaning: item["meaning"].as_str().unwrap_or("").to_string(),
                    note: item["note"].as_str().unwrap_or("").to_string(),
                    kind: item["kind"].as_str().unwrap_or("").to_string(),
                    auto: false,
                };
                let rx = FancyRegex::new(&pat).unwrap_or_else(|e| panic!("bad note regex {pat}: {e}"));
                noted.push(CompiledNote { entry, find: Finder::Rx(Box::new(rx)) });
            }
        }
    }

    let ko_slang: Vec<(&str, &str)> = ko_slang_pairs().iter().copied().collect();
    let zh_slang = gamelex::zh_slang();
    let nick_ko = gamelex::nick_ko();
    let nick_zh = gamelex::nick_zh();

    let sources: [(&str, Vec<(&str, &str)>, &str); 4] = [
        ("ko", ko_slang, "slang"),
        ("zh", zh_slang, "slang"),
        ("ko", nick_ko, "nickname"),
        ("zh", nick_zh, "nickname"),
    ];

    let by_hand = noted.len();
    for (lang, mut table, kind) in sources {
        if lang != only {
            continue;
        }
        table.sort_by(|a, b| b.0.chars().count().cmp(&a.0.chars().count()));
        for (term, meaning) in table {
            if term.chars().count() < 2 {
                continue;
            }
            if noted[..by_hand].iter().any(|n| n.find_in(term) == Some((0, term.len()))) {
                continue;
            }
            let entry = NoteEntry {
                term: term.to_string(),
                reading: if lang == "ko" { romanise_ko(term) } else { String::new() },
                literal: String::new(),
                meaning: meaning.to_string(),
                note: if kind == "nickname" {
                    format!("What players call {meaning}: a nickname or a shortened name.")
                } else {
                    String::new()
                },
                kind: kind.to_string(),
                auto: true,
            };
            let no_case = term.chars().all(|c| c.to_lowercase().eq([c]) && c.to_uppercase().eq([c]));
            let find = if no_case {
                Finder::Plain(term.to_string())
            } else {
                Finder::Rx(Box::new(FancyRegex::new(&format!("(?i){}", regex::escape(term))).unwrap()))
            };
            noted.push(CompiledNote { entry, find });
        }
    }
    noted
}

/// A word looked up on its own can come back with another language's meaning ("dame" read as French: "ladies",
/// while its line said "give me a minute"). The meaning has to share a word with how its example line was
/// translated; a word without a translated example, or a meaning made only of small words, is let through.
fn fits_example(meaning: &str, example_tr: Option<&str>) -> bool {
    const SMALL: &[&str] = &[
        "the", "a", "an", "to", "of", "and", "or", "is", "are", "be", "it", "s", "i", "you", "me", "my", "your",
        "we", "us", "he", "she", "they", "in", "on", "at", "for", "with", "this", "that", "let", "do", "not",
    ];
    let Some(ex) = example_tr else { return true };
    let words = |s: &str| -> Vec<String> {
        s.to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(str::to_string)
            .collect()
    };
    let ex_words = words(ex);
    let content: Vec<String> = words(meaning).into_iter().filter(|w| !SMALL.contains(&w.as_str())).collect();
    if content.is_empty() || ex_words.is_empty() {
        return true;
    }
    // same word, or the same stem ("play" / "playing", "die" / "dies")
    let stem = |w: &str| w.chars().take(4).collect::<String>();
    content.iter().any(|m| {
        ex_words.iter().any(|e| {
            e == m
                || (m.chars().count() >= 2 && e.starts_with(m.as_str()))          // "go" / "going"
                || (m.chars().count() >= 3 && e.chars().count() >= 3 && stem(e) == stem(m))
        })
    })
}

#[cfg(test)]
mod fits_example_tests {
    use super::fits_example;

    #[test]
    fn meaning_must_match_its_line() {
        assert!(!fits_example("ladies", Some("OK, give me a minute")));
        assert!(fits_example("give me", Some("OK, give me a minute")));
        assert!(fits_example("let's play", Some("j wanna play another one?")));
        assert!(fits_example("ok", Some("OK, give me a minute")));
        assert!(fits_example("team", Some("ggwp, team")));
        assert!(fits_example("die", Some("I hope you die in real life")));
        assert!(fits_example("ladies", None));
        assert!(fits_example("you go", Some("friend where are you going")));
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RecapCard {
    pub key: String,
    pub lang: String,
    pub term: String,
    pub reading: String,
    pub literal: String,
    pub meaning: String,
    pub note: String,
    pub kind: String,
    pub count: usize,
    pub seen: usize,
    pub mastered: bool,
    pub example: String,
    pub example_tr: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub known: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// The AI summary of the last game's chat, shown above the phrase recap.
#[derive(Debug, Clone, PartialEq)]
pub enum ChatSummary {
    /// the game ended and the AI service is writing it
    Writing,
    Text(String),
    /// why there is none (no AI service set up, an error…)
    Failed(String),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Recap {
    pub cards: Vec<RecapCard>,
    pub show: usize,
    pub retired: Vec<String>,
    pub when: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct TermRecord {
    seen: usize,
    games: usize,
    #[serde(default, skip_serializing_if = "is_false")]
    known: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    shown: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct BookFile {
    #[serde(default)]
    terms: HashMap<String, TermRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last: Option<Recap>,
    #[serde(default, skip_serializing_if = "HashSet::is_empty")]
    ignored_langs: HashSet<String>,
}

#[derive(Clone)]
struct GameItem {
    lang: String,
    term: String,
    entry: Option<NoteEntry>,
    count: usize,
    example: String,
    example_tr: Option<String>,
    order: usize,
}

struct PhraseBookInner {
    path: PathBuf,
    book: BookFile,
    game: HashMap<String, GameItem>,
    game_order: Vec<String>,
}

pub struct PhraseBook {
    /// language -> its notes, once a line in it came
    notes: Mutex<HashMap<String, Arc<Vec<CompiledNote>>>>,
    inner: Mutex<PhraseBookInner>,
}

impl PhraseBook {
    pub fn open(path: PathBuf) -> Self {
        let book: BookFile = std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Self {
            notes: Mutex::default(),
            inner: Mutex::new(PhraseBookInner {
                path,
                book,
                game: HashMap::new(),
                game_order: Vec::new(),
            }),
        }
    }

    pub fn last(&self) -> Option<Recap> {
        self.inner.lock().unwrap().book.last.clone()
    }

    pub fn add(&self, original: &str, shown: &str, lang_in: &str, translated: bool) {
        static HANGUL_W: OnceLock<Regex> = OnceLock::new();
        static LATIN_W: OnceLock<Regex> = OnceLock::new();
        static WS_W: OnceLock<Regex> = OnceLock::new();
        let hangul_w = HANGUL_W.get_or_init(|| Regex::new(r"^[가-힣]{2,}$").unwrap());
        let latin_w = LATIN_W.get_or_init(|| Regex::new(r"[^\W\d_]{3,}").unwrap());
        let ws_w = WS_W.get_or_init(|| Regex::new(r"\S+").unwrap());

        let lang = lang_code(lang_in);
        if original.is_empty() || lang.is_empty() {
            return;
        }
        let mut inner = self.inner.lock().unwrap();
        if inner.book.ignored_langs.contains(&lang) {
            return;
        }
        let mut spans: Vec<(usize, usize)> = Vec::new();
        let notes = self.notes.lock().unwrap().entry(lang.clone()).or_insert_with(|| Arc::new(load_notes(&lang))).clone();
        for cn in notes.iter() {
            if let Some((from, to)) = cn.find_in(original) {
                if cn.entry.auto && spans.iter().any(|&(a, b)| a < to && from < b) {
                    continue;
                }
                spans.push((from, to));
                let key = format!("{lang}:{}", cn.entry.term);
                Self::count_item(
                    &mut inner,
                    key,
                    &lang,
                    &cn.entry.term,
                    original,
                    shown,
                    translated,
                    Some(cn.entry.clone()),
                );
            }
        }
        if matches!(lang.as_str(), "zh" | "ja") {
            return;
        }
        let rx = if lang == "ko" { ws_w } else { latin_w };
        let stop = stop_words().get(lang.as_str());
        for m in rx.find_iter(original) {
            if spans.iter().any(|&(a, b)| a <= m.start() && m.start() < b) {
                continue;
            }
            let w = m
                .as_str()
                .trim_matches(|c: char| ".,!?~;:\"'()[]".contains(c))
                .to_lowercase();
            if lang == "ko" {
                if !hangul_w.is_match(&w) {
                    continue;
                }
            } else {
                let unique_chars: HashSet<char> = w.chars().collect();
                if stop.map(|s| s.contains(w.as_str())).unwrap_or(false)
                    || unique_chars.len() < 2
                    || is_game_word(&w)
                    || not_a_word(&w, &lang)
                {
                    continue;
                }
            }
            let key = format!("{lang}:w:{w}");
            Self::count_item(&mut inner, key, &lang, &w, original, shown, translated, None);
        }
    }

    fn count_item(
        inner: &mut PhraseBookInner,
        key: String,
        lang: &str,
        term: &str,
        original: &str,
        shown: &str,
        translated: bool,
        entry: Option<NoteEntry>,
    ) {
        if let Some(g) = inner.game.get_mut(&key) {
            g.count += 1;
            if translated && g.example_tr.is_none() {
                g.example = original.to_string();
                g.example_tr = Some(shown.to_string());
            }
        } else {
            let order = inner.game_order.len();
            inner.game_order.push(key.clone());
            inner.game.insert(
                key,
                GameItem {
                    lang: lang.to_string(),
                    term: term.to_string(),
                    entry,
                    count: 1,
                    example: original.to_string(),
                    example_tr: if translated { Some(shown.to_string()) } else { None },
                    order,
                },
            );
        }
    }

    pub fn finish<F>(&self, mut word_translator: Option<F>, now_secs: Option<f64>) -> Option<Recap>
    where
        F: FnMut(&str, &str) -> Option<String>,
    {
        let (game, order, mut book, path) = {
            let mut inner = self.inner.lock().unwrap();
            // the game is over: the notes get ready again with the next one's lines
            self.notes.lock().unwrap().clear();
            let game = std::mem::take(&mut inner.game);
            let order = std::mem::take(&mut inner.game_order);
            if game.is_empty() {
                return None;
            }
            (game, order, inner.book.clone(), inner.path.clone())
        };

        let mut ranked: Vec<(i64, String, GameItem, usize)> = Vec::new();
        let mut once: Vec<(i64, String, GameItem, usize)> = Vec::new();

        for key in &order {
            let g = game[key].clone();
            let rec = book.terms.get(key);
            let before = rec.map(|r| r.seen).unwrap_or(0);
            if before >= MASTERED || rec.map(|r| r.known).unwrap_or(false) {
                continue;
            }
            if g.entry.is_none() && g.count < 2 {
                once.push((0, key.clone(), g, before));
                continue;
            }
            let mult = match &g.entry {
                Some(e) => if e.auto { 2 } else { 3 },
                None => 1,
            };
            let score = (g.count as i64) * mult;
            ranked.push((score, key.clone(), g, before));
        }
        ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.2.order.cmp(&b.2.order)));

        let noted: Vec<_> = ranked.iter().filter(|r| r.2.entry.is_some()).cloned().collect();
        let words: Vec<_> = ranked.iter().filter(|r| r.2.entry.is_none()).cloned().collect();
        let mut cards: Vec<RecapCard> = Vec::new();
        let mut tried: HashSet<String> = HashSet::new();

        Self::take_rows(&noted, SHOW - WORDS, &mut cards, &mut tried, &mut word_translator);
        let lim_w = cards.len() + WORDS;
        Self::take_rows(&words[..words.len().min(8)], lim_w, &mut cards, &mut tried, &mut word_translator);
        Self::take_rows(&noted, SHOW, &mut cards, &mut tried, &mut word_translator);
        Self::take_rows(&words[..words.len().min(12)], SHOW, &mut cards, &mut tried, &mut word_translator);
        let once_slice = &once[..once.len().min(ONCE_LOOKUPS)];
        Self::take_rows(once_slice, SHOW, &mut cards, &mut tried, &mut word_translator);

        let shown_keys: HashSet<String> = cards.iter().map(|c| c.key.clone()).collect();
        Self::take_rows(&noted, SHOW + SPARE, &mut cards, &mut tried, &mut word_translator);
        Self::take_rows(&words[..words.len().min(16)], SHOW + SPARE, &mut cards, &mut tried, &mut word_translator);
        Self::take_rows(once_slice, SHOW + SPARE, &mut cards, &mut tried, &mut word_translator);

        let mut retired = Vec::new();
        for key in &order {
            let g = &game[key];
            let t = book.terms.entry(key.clone()).or_default();
            let was = t.seen;
            t.seen += g.count;
            t.games += 1;
            if shown_keys.contains(key) {
                t.shown = true;
            }
            if was < MASTERED && MASTERED <= t.seen && (g.entry.is_some() || t.shown) {
                retired.push(
                    g.entry
                        .as_ref()
                        .map(|e| e.term.clone())
                        .unwrap_or_else(|| g.term.clone()),
                );
            }
        }
        retired.truncate(12);

        let when = match now_secs {
            Some(ts) => {
                let dt = DateTime::from_timestamp(ts as i64, 0)
                    .unwrap_or_else(|| DateTime::from_timestamp(0, 0).unwrap())
                    .with_timezone(&Local);
                dt.format("%Y-%m-%d %H:%M").to_string()
            }
            None => Local::now().format("%Y-%m-%d %H:%M").to_string(),
        };

        let recap = Recap {
            cards: cards.clone(),
            show: SHOW,
            retired: retired.clone(),
            when,
        };
        book.last = Some(recap.clone());
        let mut inner = self.inner.lock().unwrap();
        // "I know this" clicks saved while the words above were being looked up must survive this save
        for (k, t) in &inner.book.terms {
            if t.known {
                book.terms.entry(k.clone()).or_default().known = true;
            }
        }
        inner.book = book;
        Self::save_inner(&path, &inner.book);

        if cards.is_empty() && retired.is_empty() { None } else { Some(recap) }
    }

    fn take_rows<F>(
        rows: &[(i64, String, GameItem, usize)],
        limit: usize,
        cards: &mut Vec<RecapCard>,
        tried: &mut HashSet<String>,
        word_translator: &mut Option<F>,
    ) where
        F: FnMut(&str, &str) -> Option<String>,
    {
        for (_, key, g, before) in rows {
            if cards.len() >= limit {
                return;
            }
            if tried.contains(key) {
                continue;
            }
            tried.insert(key.clone());
            let e = if let Some(ref ent) = g.entry {
                ent.clone()
            } else {
                let meaning = word_translator
                    .as_mut()
                    .and_then(|f| f(&g.term, &g.lang));
                let m_raw = meaning.as_deref().unwrap_or("");
                let m_clean = m_raw.trim_matches(|c: char| " .!?".contains(c)).to_lowercase();
                let t_low = g.term.to_lowercase();
                // a word the translation of its line kept as it is ("kill" in "top give more kills") is
                // already in your language: nothing to learn
                let kept = g.example_tr.as_deref().map(|ex| {
                    ex.to_lowercase()
                        .split(|c: char| !c.is_alphanumeric())
                        .any(|w| w == t_low || w.strip_suffix('s') == Some(t_low.as_str()))
                });
                if m_clean.is_empty()
                    || kept == Some(true)
                    // the translator answered with no words at all ("♪ ♪ ♪ ♪")
                    || !m_clean.chars().any(char::is_alphabetic)
                    || m_clean == t_low
                    || (g.count < 2
                        && fuzz::ratio(m_clean.chars(), t_low.chars()) * 100.0 >= 80.0)
                    // false friends happen between Latin-script languages; Korean/Japanese/Chinese words are
                    // often translated freely in their line (이렇게 "like this" in "why are you so bad")
                    || (g.term.chars().all(|c| !c.is_alphabetic() || c.is_ascii() || ('\u{c0}'..='\u{24f}').contains(&c))
                        && !fits_example(&m_clean, g.example_tr.as_deref()))
                {
                    continue;
                }
                NoteEntry {
                    term: g.term.clone(),
                    reading: if g.lang == "ko" { romanise_ko(&g.term) } else { String::new() },
                    literal: String::new(),
                    meaning: m_raw.trim().to_string(),
                    note: String::new(),
                    kind: "word".to_string(),
                    auto: false,
                }
            };
            let seen = before + g.count;
            cards.push(RecapCard {
                key: key.clone(),
                lang: g.lang.clone(),
                term: e.term,
                reading: e.reading,
                literal: e.literal,
                meaning: e.meaning,
                note: e.note,
                kind: if e.kind.is_empty() { "word".to_string() } else { e.kind },
                count: g.count,
                seen: seen.min(MASTERED),
                mastered: seen >= MASTERED,
                example: g.example.clone(),
                example_tr: g.example_tr.clone(),
                known: false,
            });
        }
    }

    pub fn set_known(&self, key: &str, known: bool) {
        let mut inner = self.inner.lock().unwrap();
        {
            let t = inner.book.terms.entry(key.to_string()).or_default();
            t.known = known;
        }
        if let Some(ref mut last) = inner.book.last {
            for c in &mut last.cards {
                if c.key == key {
                    c.known = known;
                }
            }
        }
        let path = inner.path.clone();
        Self::save_inner(&path, &inner.book);
    }

    pub fn known(&self) -> Vec<(String, String)> {
        let inner = self.inner.lock().unwrap();
        inner
            .book
            .terms
            .iter()
            .filter(|(_, t)| t.known)
            .map(|(k, _)| (k.clone(), k.split(':').last().unwrap_or(k).to_string()))
            .collect()
    }

    pub fn ignored_langs(&self) -> Vec<String> {
        let inner = self.inner.lock().unwrap();
        let mut list: Vec<String> = inner.book.ignored_langs.iter().cloned().collect();
        list.sort();
        list
    }

    pub fn is_lang_ignored(&self, lang: &str) -> bool {
        let code = lang_code(lang);
        let inner = self.inner.lock().unwrap();
        inner.book.ignored_langs.contains(&code)
    }

    pub fn set_lang_ignored(&self, lang: &str, ignored: bool) {
        let code = lang_code(lang);
        if code.is_empty() {
            return;
        }
        let mut inner = self.inner.lock().unwrap();
        if ignored {
            inner.book.ignored_langs.insert(code);
        } else {
            inner.book.ignored_langs.remove(&code);
        }
        let path = inner.path.clone();
        Self::save_inner(&path, &inner.book);
    }

    fn save_inner(path: &PathBuf, book: &BookFile) {
        let Ok(json) = serde_json::to_string_pretty(book) else {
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignored_language_persists_and_skips_collection() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("phrasebook.json");

        {
            let pb = PhraseBook::open(path.clone());
            assert!(!pb.is_lang_ignored("es"));
            pb.set_lang_ignored("es", true);
            assert!(pb.is_lang_ignored("es"));
            pb.add("ojala te mueras", "I hope you die", "es", true);
            pb.add("잘했어", "well played", "ko", true);
            assert!(!pb.inner.lock().unwrap().game.keys().any(|k| k.starts_with("es:")));
            assert!(pb.inner.lock().unwrap().game.keys().any(|k| k.starts_with("ko:")));
        }

        let pb2 = PhraseBook::open(path);
        assert!(pb2.is_lang_ignored("es"));
        assert_eq!(pb2.ignored_langs(), vec!["es".to_string()]);
        pb2.set_lang_ignored("es", false);
        assert!(!pb2.is_lang_ignored("es"));
    }
}
