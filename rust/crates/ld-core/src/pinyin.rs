//! Chinese written in pinyin (Latin letters, no tones: "women tou ba", "laji jungle"), which Chinese players
//! type when their keyboard is not set to Chinese. Translation services do not read it (Google gives it back
//! unchanged; DeepL guesses, often wrongly: "ni zhen de hen cai" -> "You're really talented"), so the app sends
//! these lines only to AI models, and knows a few common chat words itself.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

/// The language code the app gives pinyin lines (base "zh").
pub const CODE: &str = "zh-Latn";

/// Every toneless pinyin syllable (ü written as v or u).
const SYLLABLES: &str = "a ai an ang ao ba bai ban bang bao bei ben beng bi bian biao bie bin bing bo bu ca cai can cang cao ce cen ceng \
cha chai chan chang chao che chen cheng chi chong chou chu chua chuai chuan chuang chui chun chuo ci cong cou cu cuan cui cun cuo \
da dai dan dang dao de dei den deng di dia dian diao die ding diu dong dou du duan dui dun duo e ei en eng er fa fan fang fei fen \
feng fo fou fu ga gai gan gang gao ge gei gen geng gong gou gu gua guai guan guang gui gun guo ha hai han hang hao he hei hen heng \
hong hou hu hua huai huan huang hui hun huo ji jia jian jiang jiao jie jin jing jiong jiu ju juan jue jun ka kai kan kang kao ke kei \
ken keng kong kou ku kua kuai kuan kuang kui kun kuo la lai lan lang lao le lei leng li lia lian liang liao lie lin ling liu lo long \
lou lu luan lun luo lv lve ma mai man mang mao me mei men meng mi mian miao mie min ming miu mo mou mu na nai nan nang nao ne nei \
nen neng ni nian niang niao nie nin ning niu nong nou nu nuan nuo nv nve o ou pa pai pan pang pao pei pen peng pi pian piao pie pin \
ping po pou pu qi qia qian qiang qiao qie qin qing qiong qiu qu quan que qun ran rang rao re ren reng ri rong rou ru rua ruan rui \
run ruo sa sai san sang sao se sen seng sha shai shan shang shao she shei shen sheng shi shou shu shua shuai shuan shuang shui shun \
shuo si song sou su suan sui sun suo ta tai tan tang tao te teng ti tian tiao tie ting tong tou tu tuan tui tun tuo wa wai wan wang \
wei wen weng wo wu xi xia xian xiang xiao xie xin xing xiong xiu xu xuan xue xun ya yan yang yao ye yi yin ying yo yong you yu yuan \
yue yun za zai zan zang zao ze zei zen zeng zha zhai zhan zhang zhao zhe zhei zhen zheng zhi zhong zhou zhu zhua zhuai zhuan zhuang \
zhui zhun zhuo zi zong zou zu zuan zui zun zuo";

/// Chat abbreviations of pinyin (sb = 傻逼): a line with one is pinyin.
const ABBREV: &[&str] = &["sb", "cnm", "cnmb", "nmsl", "nmb", "mdzz", "tmd", "wdnmd", "xswl", "yyds", "zz", "rnm"];
// (not "nt": in English chat it is "nice try" far more often)

/// Words a pinyin line may hold that say nothing either way: League and chat words in English, kept as written.
const NEUTRAL: &[&str] = &[
    "gg", "ff", "ok", "okk", "lol", "xd", "jg", "jungle", "jungler", "mid", "top", "bot", "adc", "ad", "ap", "sup", "supp",
    "support", "drake", "dragon", "baron", "herald", "gank", "ganks", "tower", "push", "lane", "ult", "flash", "tp", "go",
    "gogo", "gogogo", "plz", "pls", "noob", "report", "afk", "mia", "ss", "lag", "wp", "ty", "team",
    "nt", "duo", "ai",
];

/// English (and Spanish) words that are also pinyin syllables: they don't make a line pinyin by themselves.
const NOT_SIGNAL: &[&str] = &[
    "a", "an", "ban", "bang", "can", "die", "fan", "gang", "hang", "he", "hen", "long", "man", "me", "men", "pan", "pen",
    "sun", "ten", "tie", "lie", "pie", "run", "gun", "she", "you", "ma", "mama", "papa", "ha", "haha", "hahaha", "hehe",
    "la", "le", "lo", "te", "se", "si", "de", "que", "en", "ya", "e", "o", "ni", "ping", "mana", "huge", "change", "china",
    "banana", "zen", "yang", "sofa", "panda", "tofu", "kung", "fu", "dang", "bin", "wan", "sang", "hung", "ding", "che",
    // Spanish and Portuguese chat words that split into pinyin
    "pasa", "nada", "casa", "cada", "tanque", "dale", "sale", "ayuda", "dame", "nao", "lento", "mi", "tu", "pa",
];

fn syllables() -> &'static HashSet<&'static str> {
    static S: OnceLock<HashSet<&'static str>> = OnceLock::new();
    S.get_or_init(|| SYLLABLES.split_whitespace().collect())
}

/// The word split into pinyin syllables (the fewest), or None when it is not pinyin. A syllable that starts
/// with a vowel ("a", "en", "er") only starts the word: inside one, pinyin writes it with an apostrophe (xi'an),
/// so "tengo" (teng-o) and "bueno" (bu-en-o) are not pinyin.
pub fn split(word: &str) -> Option<Vec<&str>> {
    let w = word.as_bytes();
    if w.is_empty() || !w.iter().all(u8::is_ascii_lowercase) {
        return None;
    }
    let syl = syllables();
    // best[i]: (syllables, start of the last one) for the first i letters
    let mut best: Vec<Option<(usize, usize)>> = vec![None; w.len() + 1];
    best[0] = Some((0, 0));
    for i in 0..w.len() {
        let Some((n, _)) = best[i] else { continue };
        if i > 0 && b"aeiou".contains(&w[i]) {
            continue;
        }
        for len in 1..=6.min(w.len() - i) {
            if syl.contains(&word[i..i + len]) && best[i + len].is_none_or(|(b, _)| b > n + 1) {
                best[i + len] = Some((n + 1, i));
            }
        }
    }
    best[w.len()]?;
    let mut out = Vec::new();
    let mut end = w.len();
    while end > 0 {
        let (_, start) = best[end]?;
        out.push(&word[start..end]);
        end = start;
    }
    out.reverse();
    Some(out)
}

pub fn split_count(word: &str) -> Option<usize> {
    split(word).map(|s| s.len())
}

/// A syllable English and Spanish words seldom have: zh/ch/sh/x/q/j sounds, or finals like -ao, -ou, -uo, -ong.
fn telling(syl: &str) -> bool {
    ["zh", "ch", "sh", "x", "q", "j"].iter().any(|p| syl.starts_with(p))
        || ["ao", "ou", "iu", "ui", "ie", "uo", "ia", "ong", "eng", "ai", "ei"].iter().any(|f| syl.contains(f))
}

/// Champion names and nicknames in English: "yasuo", "lulu", "mumu" split into pinyin but say nothing.
fn champion_words() -> &'static HashSet<String> {
    static S: OnceLock<HashSet<String>> = OnceLock::new();
    S.get_or_init(|| {
        let mut set: HashSet<String> = crate::gamelex::champ_short().iter().map(|(k, _)| k.to_string()).collect();
        if let Some(m) = crate::gamelex::lex_json()["ko"]["champion"].as_object() {
            for name in m.values().filter_map(|v| v.as_str()) {
                set.extend(words(name));
            }
        }
        set
    })
}

fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| w.to_ascii_lowercase())
        .collect()
}

/// A line of Chinese written in pinyin: every word is pinyin (or a League word kept in English), and some of it
/// can only be pinyin ("laji", "women tou ba", "sb adc"). Lines with other letters or scripts are not.
pub fn is_pinyin(text: &str) -> bool {
    telling_words(text).is_some_and(|n| n >= 1)
}

/// Sure enough to override a Spanish guess ("ni zhen de hen cai", "ni hao" have the Spanish word "ni"): two words
/// only pinyin has, or one with nothing else but words that are also English or Spanish.
pub fn is_sure_pinyin(text: &str) -> bool {
    sure_counts(text).is_some_and(|(telling, plain)| telling >= 2 || plain == 0)
}

fn telling_words(text: &str) -> Option<usize> {
    sure_counts(text).map(|(t, _)| t)
}

/// (words only pinyin has, other pinyin words not in NOT_SIGNAL), when the line reads as pinyin.
fn sure_counts(text: &str) -> Option<(usize, usize)> {
    if text.chars().any(|c| c.is_alphabetic() && !c.is_ascii_alphabetic()) {
        return None;
    }
    let (mut signal, mut telling_n, mut plain) = (0usize, 0usize, 0usize);
    for w in &words(text) {
        if w.chars().all(|c| c.is_ascii_digit()) || NEUTRAL.contains(&w.as_str()) || champion_words().contains(w) {
            continue;
        }
        if ABBREV.contains(&w.as_str()) {
            signal += 2;
            telling_n += 1;
            continue;
        }
        let syls = split(w)?;
        if NOT_SIGNAL.contains(&w.as_str()) {
            continue;
        }
        // "xiexie", "tou", "zhen" count fully; "ma", "malo" (no telling sound) only a little
        if syls.iter().any(|s| telling(s)) {
            signal += 2;
            telling_n += 1;
        } else {
            signal += 1;
            plain += 1;
        }
    }
    // at least one word only pinyin has: two plain ones ("hace esa") are Spanish more often
    (signal >= 2 && telling_n >= 1).then_some((telling_n, plain))
}

/// Common pinyin chat words in English, for when no AI model is on: a line made only of these (and League words)
/// is glossed word by word. Insults are kept as insults.
const GLOSS: &[(&str, &str)] = &[
    ("nihao", "hello"), ("ni hao", "hello"), ("xiexie", "thanks"), ("xie xie", "thanks"), ("duibuqi", "sorry"),
    ("laji", "trash"), ("la ji", "trash"), ("sb", "idiot"), ("mdzz", "idiot"), ("tmd", "damn"), ("cnm", "fuck you"),
    ("cnmb", "fuck you"), ("nmsl", "your mom's dead"), ("cai", "bad"), ("hao cai", "so bad"), ("haocai", "so bad"),
    ("tou", "surrender"), ("toule", "surrender"), ("tou le", "surrender"), ("touba", "let's surrender"),
    ("tou ba", "let's surrender"), ("women tou ba", "let's surrender"), ("kuai tou", "surrender now"),
    ("kuaitou", "surrender now"), ("dalong", "Baron"), ("da long", "Baron"), ("xiaolong", "Dragon"),
    ("xiao long", "Dragon"), ("jiayou", "come on"), ("jia you", "come on"), ("haode", "okay"), ("hao de", "okay"),
    ("hao", "ok"), ("kuaidian", "hurry up"), ("kuai dian", "hurry up"), ("bangwo", "help me"), ("bang wo", "help me"),
    ("women", "we"), ("nimen", "you guys"), ("zou", "go"), ("zoule", "gone"), ("bu yao", "don't"), ("buyao", "don't"),
];

fn gloss_map() -> &'static HashMap<&'static str, &'static str> {
    static M: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    M.get_or_init(|| GLOSS.iter().copied().collect())
}

/// The line in English from the word list above, when every pinyin word in it is on the list
/// ("laji jungle" -> "trash jungle"); None otherwise.
pub fn gloss(text: &str) -> Option<String> {
    let ws = words(text);
    let map = gloss_map();
    if let Some(m) = map.get(ws.join(" ").as_str()) {
        return Some(m.to_string());
    }
    let mut out = Vec::new();
    let mut i = 0;
    let mut known = false;
    while i < ws.len() {
        // the longest phrase of up to three words first ("women tou ba", "tou ba")
        let hit = (1..=3.min(ws.len() - i)).rev().find_map(|n| map.get(ws[i..i + n].join(" ").as_str()).map(|m| (n, *m)));
        if let Some((n, m)) = hit {
            out.push(m.to_string());
            known = true;
            i += n;
        } else if NEUTRAL.contains(&ws[i].as_str()) || ws[i].chars().all(|c| c.is_ascii_digit()) {
            out.push(ws[i].clone());
            i += 1;
        } else {
            return None;
        }
    }
    known.then(|| out.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_pinyin() {
        for l in ["ni hao", "laji jungle", "women tou ba", "ni zhen de hen cai", "kuai dian lai bot",
                  "wo bu xiang wan le", "sb adc", "nimen shi zhu ma", "dalong", "xiexie", "nihao!!", "jg laji"] {
            assert!(is_pinyin(l), "{l}");
        }
    }

    #[test]
    fn leaves_other_lines() {
        for l in ["tengo drake", "a bueno", "que malo", "QUE RISA", "ahaha", "mumu", "sigue sup daie", "yo tengo lag",
                  "nice ult", "report yasuo 0/9", "xd dinger top", "que hace esa lulu",
                  "gg", "gg wp", "go baron", "he can ban", "a long gank", "jajaja", "que te pasa", "no mana",
                  "report jungle", "haha", "ok", "noob adc", "hola", "you", "lol", "need help mid", "ni modo",
                  "me la pela", "huge mana", "español", "123", "ff 15"] {
            assert!(!is_pinyin(l), "{l}");
        }
    }

    #[test]
    fn splits() {
        assert_eq!(split_count("xiexie"), Some(2));
        assert_eq!(split_count("zhuang"), Some(1));
        assert_eq!(split_count("women"), Some(2));
        assert_eq!(split_count("gank"), None);
        assert_eq!(split_count("Ni"), None); // words are lowercased first
    }

    #[test]
    fn glosses() {
        assert_eq!(gloss("laji jungle").as_deref(), Some("trash jungle"));
        assert_eq!(gloss("women tou ba").as_deref(), Some("let's surrender"));
        assert_eq!(gloss("ni hao").as_deref(), Some("hello"));
        assert_eq!(gloss("sb adc").as_deref(), Some("idiot adc"));
        assert_eq!(gloss("ni zhen de hen cai"), None); // not every word known: no guess
        assert_eq!(gloss("gg"), None);
    }
}

/// The lines of a test file (LD_LINES: a JSON list of {"msg"}) that read as pinyin, to look over by hand:
/// cargo test --release -p ld-core --lib pinyin::scan -- --ignored --nocapture
#[cfg(test)]
mod scan {
    #[test]
    #[ignore]
    fn scan() {
        let path = std::env::var("LD_LINES").expect("LD_LINES");
        let lines: Vec<serde_json::Value> = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let hits: Vec<&str> = lines.iter().filter_map(|l| l["msg"].as_str()).filter(|m| super::is_pinyin(m)).collect();
        println!("{} of {} lines read as pinyin", hits.len(), lines.len());
        for h in hits {
            println!("  {h}");
        }
    }
}

#[cfg(test)]
mod detect_tests {
    #[test]
    fn detector_marks_pinyin() {
        for l in ["women tou ba", "laji jungle", "ni zhen de hen cai", "xiexie", "sb adc", "ni hao"] {
            assert_eq!(crate::langdetect::detect(l).0, super::CODE, "{l}");
        }
        for l in ["que malo", "nice ult", "report yasuo 0/9", "tengo drake"] {
            assert_ne!(crate::langdetect::detect(l).0, super::CODE, "{l}");
        }
    }
}
