use fancy_regex::Regex as FancyRegex;
use regex::Regex;
use std::collections::HashMap;
use std::sync::OnceLock;

pub const SHOTCALL: &str = "Shotcall";
pub const QUESTION: &str = "Question";
pub const FLAME: &str = "Flame";

const FLAME_EN: &str = "idiot|idiots|stupid|dumb|dumbass|moron|retard\\w*|trash|garbage|useless|noob|noobs|nob|braindead|\
brain ?dead|clown|clowns|dog|dogshit|bot (?:player|tier)|worst|pathetic|loser|losers|shit\\w*|fuck\\w*|f+u+c*k+|\
wtf|stfu|kys|kill yourself|uninstall|report(?:ed)?|inting|int+ing|int+er|feeder|feeding|throwing|thrower|\
griefing|troll(?:ing)?|cancer|toxic|disgusting|hopeless|pig|monkey|bitch\\w*|bastard|asshole|cunt|whore|\
son of a|your (?:mother|mom|mum)|mother ?fucker|motherfucker|piece of shit|lunatic|so bad|are you blind|\
learn to play|l2p|go die|hope you die|die in real life|hate you|mf|jungle diff|mid diff|top diff|bot diff|adc diff|support diff|diff|ez|ezz+|\
get lost|shut up|fuck off|hand ?cam|0 iq|zero iq|no brain";

const FLAME_SRC: &str = "ㅅㅂ|ㅆㅂ|시발|씨발|씨벌|시벌|싸발|ㅂㅅ|병신|븅신|ㅄ|새끼|섀끼|ㅅㄲ|개새|존나|졸라|ㅈㄴ|미친|ㅁㅊ|꺼져|ㄲㅈ|\
닥쳐|ㄷㅊ|느금|니애미|니엄마|애미|애비|패드립|좆|ㅈ같|트롤|던지|던짐|\
傻逼|傻b|煞笔|沙比|sb|废物|垃圾|你妈|尼玛|nmsl|孤儿|演员|下饭|弱智|脑残|滚|菜狗|坑货|送死|\
puta|puto|mierda|manco|mancos|inutil|inútil|basura|malo|malisimo|pendejo|imbecil|imbécil|idiota|estupido|\
estúpido|tonto|ctm|csm|hdp|ptm|conchetumare|qlo|culiao|weon|weón|verga|cagada|cagaste|reportar|\
lixo|ruim|burro|merda|caralho|porra|fdp|\
сука|блять|бля|нуб|дебил|идиот|урод|мусор|тупой|даун|днище|рак|кретин";

const CALL_EN: &str = "go|let'?s|lets|group|grp|push|back|recall|reset|baron|nash|drag|dragon|drake|soul|herald|grubs?|\
void|elder|tower|turret|inhib|nexus|end|fight|engage|disengage|dont fight|don'?t fight|wait|ward|wards|\
sweep|split|splitpush|come|help|gank|focus|kill|take|def|defend|protect|peel|care|careful|watch out|\
no flash|no ult|no tp|missing|mia|ss|ult|tp|don'?t die|invade|contest|rotate|follow|all in|dive|retreat|run|\
bait|stop|play safe|surrender|ff|vote|open|camp|swap|lane swap|buff|scuttle|crab|vision|now|asap|hurry|ready|on my way|omw|coming|cooldown|summs|flash";

const Q_START: &str = "where|what|why|who|when|how|which|can|could|should|shall|will|would|does|did|is|are|am|was|\
were|have|has|any|anyone";

fn flame_en_rx() -> &'static FancyRegex {
    static RX: OnceLock<FancyRegex> = OnceLock::new();
    RX.get_or_init(|| FancyRegex::new(&format!(r"(?i)(?<![\w'])(?:{FLAME_EN})(?![\w'])")).unwrap())
}

fn flame_src_rx() -> &'static Regex {
    static RX: OnceLock<Regex> = OnceLock::new();
    RX.get_or_init(|| Regex::new(&format!(r"(?i)(?:{FLAME_SRC})")).unwrap())
}

fn call_rx() -> &'static FancyRegex {
    static RX: OnceLock<FancyRegex> = OnceLock::new();
    RX.get_or_init(|| FancyRegex::new(&format!(r"(?i)(?<![\w'])(?:{CALL_EN})(?![\w'])")).unwrap())
}

fn q_rx() -> &'static Regex {
    static RX: OnceLock<Regex> = OnceLock::new();
    RX.get_or_init(|| Regex::new(&format!(r"(?i)^\s*(?:{Q_START})\b")).unwrap())
}

fn q_src_rx() -> &'static Regex {
    static RX: OnceLock<Regex> = OnceLock::new();
    RX.get_or_init(|| {
        Regex::new(r"(?i)[?？]|(?:냐|니|나요|까|까요|죠|임\?|음\?|吗|呢|么|吧[?？]|qué|que onda|dónde|donde|por ?qué|cuándo|cómo|quién|onde|por que|quando|como|quem)\s*[?？]?\s*$").unwrap()
    })
}

fn thanks_rx() -> &'static Regex {
    static RX: OnceLock<Regex> = OnceLock::new();
    RX.get_or_init(|| {
        Regex::new(r"(?i)\b(?:thank you|thanks?|thx|tyvm|ty)\b(?:\s+(?:so|very)\s+much)?(?:\s+for\s+(?:the|your|ur|that)?\s*\w+(?:ing)?)?|\bfor\s+(?:the|your|ur)\s+help\b").unwrap()
    })
}

fn wordy_rx() -> &'static Regex {
    static RX: OnceLock<Regex> = OnceLock::new();
    // scripts written with spaces between words: a flame word in them must be a whole word ("рак" is not in
    // "дракон"); Korean, Chinese and Japanese have no spaces to go by
    RX.get_or_init(|| Regex::new(r"^[\p{Latin}\p{Cyrillic}]+$").unwrap())
}

pub fn flames_count(text: &str, original: Option<&str>) -> usize {
    let orig = original.unwrap_or("");
    let rx_en = flame_en_rx();
    let n1 = rx_en.find_iter(text).filter_map(|r| r.ok()).count();
    let n2 = rx_en.find_iter(orig).filter_map(|r| r.ok()).count();
    let mut n = n1.max(n2);

    let wrx = wordy_rx();
    for m in flame_src_rx().find_iter(orig) {
        let w = m.as_str();
        let a = m.start();
        let b = m.end();
        if wrx.is_match(w) {
            let prev_alnum = a > 0 && orig[..a].chars().next_back().map(|c| c.is_alphanumeric()).unwrap_or(false);
            let next_alnum = b < orig.len() && orig[b..].chars().next().map(|c| c.is_alphanumeric()).unwrap_or(false);
            if prev_alnum || next_alnum {
                continue;
            }
        }
        n += 1;
    }
    n
}

fn heat(text: &str, original: Option<&str>) -> usize {
    static BANG_RX: OnceLock<Regex> = OnceLock::new();
    static REP_RX: OnceLock<FancyRegex> = OnceLock::new();
    let bang_rx = BANG_RX.get_or_init(|| Regex::new(r"[!?！？]{3,}").unwrap());
    let rep_rx = REP_RX.get_or_init(|| FancyRegex::new(r"(\w)\1{4,}").unwrap());

    let src = match original {
        Some(o) if !o.is_empty() => o,
        _ => text,
    };
    let letters: Vec<char> = src.chars().filter(|c| c.is_alphabetic() && c.is_ascii()).collect();
    let caps = letters.len() >= 8
        && (letters.iter().filter(|c| c.is_uppercase()).count() as f64 / letters.len() as f64) > 0.7;
    (caps as usize)
        + (bang_rx.is_match(src) as usize)
        + (rep_rx.is_match(src).unwrap_or(false) as usize)
}

pub fn tag(text: &str, original: Option<&str>) -> Option<&'static str> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    if flames_count(t, original) > 0 {
        return Some(FLAME);
    }
    let tr = t.trim_end();
    if tr.ends_with('?')
        || tr.ends_with('？')
        || q_rx().is_match(t)
        || original.map(|o| q_src_rx().is_match(o)).unwrap_or(false)
    {
        return Some(QUESTION);
    }
    let cleaned = thanks_rx().replace_all(t, " ");
    if call_rx().is_match(&cleaned).unwrap_or(false) {
        return Some(SHOTCALL);
    }
    None
}

pub struct TiltRadar {
    pub log: HashMap<String, Vec<(f64, usize)>>,
    pub since: HashMap<String, f64>,
}

impl Default for TiltRadar {
    fn default() -> Self {
        Self::new()
    }
}

impl TiltRadar {
    pub const WINDOW: f64 = 120.0;
    pub const HOLD: f64 = 180.0;

    pub fn new() -> Self {
        Self {
            log: HashMap::new(),
            since: HashMap::new(),
        }
    }

    pub fn add(&mut self, name: &str, text: &str, original: Option<&str>, now: f64) -> bool {
        let f = flames_count(text, original);
        let score = if f > 0 { f + heat(text, original) } else { 0 };
        let mut h: Vec<(f64, usize)> = self
            .log
            .get(name)
            .map(|v| v.iter().copied().filter(|(t, _)| now - t < Self::WINDOW).collect())
            .unwrap_or_default();
        h.push((now, score));
        if h.len() > 20 {
            h = h[h.len() - 20..].to_vec();
        }
        let flames: Vec<(f64, usize)> = h.iter().copied().filter(|(_, s)| *s > 0).collect();
        let worse = flames.len() >= 2
            && now - flames[flames.len() - 2].0 < 40.0
            && flames[flames.len() - 1].1 > flames[flames.len() - 2].1;
        let total_score: usize = flames.iter().map(|(_, s)| *s).sum();
        if flames.len() >= 3 || worse || total_score >= 5 {
            self.since.insert(name.to_string(), now);
        }
        self.log.insert(name.to_string(), h);
        self.tilted(name, now)
    }

    pub fn tilted(&mut self, name: &str, now: f64) -> bool {
        let last_flame = self
            .log
            .get(name)
            .and_then(|v| v.iter().filter(|(_, s)| *s > 0).map(|(t, _)| *t).reduce(f64::max));
        if !self.since.contains_key(name) || last_flame.is_none() {
            return false;
        }
        if now - last_flame.unwrap() > Self::HOLD {
            self.since.remove(name);
            return false;
        }
        true
    }
}
