use fancy_regex::Regex as FancyRegex;
use rapidfuzz::fuzz;
use regex::Regex;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use crate::gamelex::{self, alt_pattern};

static CHAMPS_DATA: OnceLock<(HashMap<String, String>, Vec<String>)> = OnceLock::new();

pub fn champs_map() -> &'static HashMap<String, String> {
    &champs_init().0
}

pub fn champ_names() -> &'static [String] {
    &champs_init().1
}

fn champs_init() -> &'static (HashMap<String, String>, Vec<String>) {
    CHAMPS_DATA.get_or_init(|| {
        let p = crate::app_data_dir().join("cooldowns.json");
        let raw = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("failed to read {}: {e}", p.display()));
        let v: Value = serde_json::from_str(&raw).expect("invalid cooldowns.json");
        let mut map = HashMap::new();
        let mut set = HashSet::new();
        if let Some(obj) = v.get("champions").and_then(|c| c.as_object()) {
            for c in obj.keys() {
                set.insert(c.clone());
                map.insert(c.to_lowercase(), c.clone());
                map.insert(c.to_lowercase().replace('\'', "").replace(' ', ""), c.clone());
            }
        }
        let mut list: Vec<String> = set.into_iter().collect();
        list.sort();
        (map, list)
    })
}

fn champ_rx() -> &'static FancyRegex {
    static RX: OnceLock<FancyRegex> = OnceLock::new();
    RX.get_or_init(|| {
        let mut vals: Vec<&str> = champ_names().iter().map(|s| s.as_str()).collect();
        vals.sort_by(|a, b| b.chars().count().cmp(&a.chars().count()));
        let alt = vals.into_iter().map(regex::escape).collect::<Vec<_>>().join("|");
        FancyRegex::new(&format!(r"(?<![\w'])({alt})(?![\w'])")).unwrap()
    })
}

fn multi_rx() -> &'static FancyRegex {
    static RX: OnceLock<FancyRegex> = OnceLock::new();
    RX.get_or_init(|| {
        let mut keys: Vec<&str> = champs_map()
            .keys()
            .map(|s| s.as_str())
            .filter(|k| k.contains(' ') || k.contains('\''))
            .collect();
        keys.sort_by(|a, b| b.chars().count().cmp(&a.chars().count()));
        let alt = keys.into_iter().map(regex::escape).collect::<Vec<_>>().join("|");
        FancyRegex::new(&format!(r"(?i)(?<![\w'])(?:{alt})(?![\w'])")).unwrap()
    })
}

fn html_escape_no_quote(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn html_unescape(s: &str) -> String {
    s.replace("&quot;", "\"")
        .replace("&#x27;", "'")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

pub fn keep_names<F>(text: &str, wrap: F, esc: bool) -> Option<String>
where
    F: Fn(&str) -> String,
{
    let rx = champ_rx();
    if !rx.is_match(text).unwrap_or(false) {
        return None;
    }
    let e = |x: &str| if esc { html_escape_no_quote(x) } else { x.to_string() };
    let mut out = String::with_capacity(text.len() + 32);
    let mut last = 0;
    for cap_res in rx.captures_iter(text) {
        let Ok(caps) = cap_res else { break };
        let Some(m) = caps.get(0) else { continue };
        out.push_str(&e(&text[last..m.start()]));
        let name = caps.get(1).unwrap().as_str();
        out.push_str(&wrap(&e(name)));
        last = m.end();
    }
    out.push_str(&e(&text[last..]));
    Some(out)
}

pub fn unmark(text: &str, open: &str, close: &str) -> String {
    html_unescape(&text.replace(open, "").replace(close, ""))
}

pub fn slang_es() -> &'static HashMap<&'static str, &'static str> {
    static MAP: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    MAP.get_or_init(|| {
        [
            ("q", "que"), ("pdo", "pedo"), ("yotengo", "yo tengo"), ("xq", "porque"), ("pq", "porque"), ("porq", "porque"), ("pk", "porque"),
            ("tmb", "también"), ("tb", "también"), ("x", "por"), ("d", "de"), ("k", "que"), ("ke", "que"),
            ("toy", "estoy"), ("ta", "está"), ("tas", "estás"), ("toi", "estoy"), ("vrg", "verga"),
            ("alv", "a la verga"), ("ntp", "no te preocupes"), ("nmms", "no mames"), ("nms", "no mames"),
            ("wey", "güey"), ("we", "güey"), ("bn", "bien"), ("mñn", "mañana"), ("msj", "mensaje"),
            ("sl", "solo"), ("pa", "para"), ("dnd", "donde"), ("aki", "aquí"), ("aca", "acá"),
            ("vamo", "vamos"), ("vmos", "vamos"), ("nd", "nada"), ("aver", "a ver"), ("tmr", "tu madre"),
            ("ctm", "concha tu madre"), ("hdp", "hijo de puta"), ("ptm", "puta madre"), ("pto", "puto"),
            ("pta", "puta"), ("osea", "o sea"), ("weon", "huevón"), ("wn", "huevón"),
            ("webada", "tontería"), ("huevada", "tontería"), ("mnto", "minuto"), ("min", "minuto"),
            ("despuesde", "después de"), ("compa", "amigo"), ("porfa", "por favor"), ("xfa", "por favor"),
            ("plis", "por favor"), ("nose", "no sé"), ("nc", "no sé"), ("ns", "no sé"), ("sip", "sí"), ("nop", "no"),
            ("nole", "no le"), ("nola", "no la"), ("nolo", "no lo"),
        ]
        .into_iter()
        .collect()
    })
}

pub fn lol_terms_es() -> &'static HashMap<&'static str, &'static str> {
    static MAP: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    MAP.get_or_init(|| {
        [
            ("carreando", "carrying"), ("carrear", "carry"), ("carreo", "carry"), ("gankeo", "gankeó"),
            ("gankear", "gank"), ("feedeando", "feeding"), ("feedear", "feed"), ("feeder", "feeder"),
            ("farmear", "farm"), ("pushear", "push"), ("rushear", "rush"), ("dodgeo", "me salgo"),
            ("dodgear", "salir"), ("dodgeas", "te sales"), ("otp", "one-trick"), ("main", "main"),
            ("tiltea", "tilts"), ("tilteado", "tilted"), ("supp", "support"), ("sup", "support"),
            ("jg", "jungler"), ("jungla", "jungle"), ("mid", "mid"), ("bot", "bot"), ("top", "top"),
            ("adc", "ADC"), ("ff", "surrender"), ("afk", "AFK"), ("lag", "LAG"), ("ult", "ultimate"),
            ("flash", "Flash"), ("ignite", "Ignite"), ("exhaust", "Exhaust"), ("cleanse", "Cleanse"),
            ("barrier", "Barrier"), ("teleport", "Teleport"), ("kitear", "kite"),
            // seen untranslated in a game (2026-12-06): "incarreables" = teammates nobody can carry
            ("incarreables", "uncarryable"), ("incarreable", "uncarryable"), ("incarriables", "uncarryable"),
            ("incarriable", "uncarryable"), ("incarryables", "uncarryable"), ("incarryable", "uncarryable"), ("kiteando", "kiting"), ("tankear", "tank"),
            ("tankeando", "tanking"), ("pokear", "poke"), ("pokeando", "poking"), ("baitear", "bait"),
            ("baiteando", "baiting"), ("smitear", "smite"), ("flashear", "flash"), ("flasheo", "flashed"),
            ("farmeo", "farm"), ("farmeando", "farming"), ("pusheo", "push"), ("pusheando", "pushing"),
            ("roamear", "roam"), ("roameando", "roaming"), ("wardear", "ward"), ("wardeo", "ward"),
            ("wardeando", "warding"), ("tradear", "trade"), ("tradeando", "trading"), ("stunear", "stun"),
            ("feedeo", "feeding"), ("intear", "feed on purpose"), ("inteando", "feeding on purpose"),
            ("inteo", "feeding on purpose"), ("gankea", "gank"), ("gankeen", "gank"),
            ("gankeame", "gank for me"), ("nashor", "Baron"), ("inhi", "inhibitor"), ("ulti", "ultimate"),
            ("ulty", "ultimate"), ("tryhardear", "tryhard"), ("nerfear", "nerf"), ("nerfearon", "nerfed"),
            ("buffear", "buff"), ("buffearon", "buffed"), ("trolear", "troll"), ("troleando", "trolling"),
            ("troleo", "trolling"), ("backear", "recall"), ("bakear", "recall"), ("carrea", "carry"),
            ("carreame", "carry me"), ("rushea", "rush"), ("suppo", "support"), ("split", "split push"),
            ("oneshot", "one-shot"), ("focusear", "focus"), ("focuseen", "focus"), ("dragon", "dragon"),
            ("heraldo", "Herald"),
            // from the AI-judged comparison of services (2026-12)
            ("wr", "win rate"), ("jgs", "junglers"), ("supps", "supports"), ("linea", "lane"), ("línea", "lane"),
            ("lineas", "lanes"), ("líneas", "lanes"), ("pokeo", "poke"), ("flameando", "flaming"), ("flamear", "flame"),
            ("flameas", "flame"), ("matakrakens", "Kraken Slayer"), ("ignición", "Ignite"),
            ("ignicion", "Ignite"),
            // agreed by several AI judges (2026-12-06)
            ("mamera", "pain in the ass"), ("wacho", "dude"), ("tanke", "tank"), ("papeo", "wreck"),
            ("tiremos", "let's go in"), ("vendio", "sold out"), ("vendió", "sold out"),
        ]
        .into_iter()
        .collect()
    })
}

fn laugh_rx() -> &'static Regex {
    static RX: OnceLock<Regex> = OnceLock::new();
    RX.get_or_init(|| {
        Regex::new(r"(?i)^(?:j+[aeiou]+)+j*$|^(?:[aeiou]*j+)+[aeiou]*$|^x+d+$|^a{3,}$|^[jsk]+$|^lo+l$|^(?:ha)+h?$").unwrap()
    })
}

fn en_words() -> &'static HashSet<&'static str> {
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| {
        "the an is are was were be been you your yours i me my we our they them it its it's this that to of and
or but not yes yeah yea ya go going gank help ward why what how where who when come on just im i'm dont don't can
can't cant please pls plz lets let's with for from have has had do does did will would should could get got push
back report all team play he she his her him only one two now here there time nice good bad well need want us so
too very much stop again more fight sorry thanks thanks thx ty mb die dead kill killed dive lane jungle support
bro man like fr lit god gud great useless trash garbage wtf fk fkn fuck shit sht dog easy diff believe lose win
won lost game end troll ez gg ggez ggs wp noob player players enemy enemies ally allies never ever
always again sure ok okay lol lmao omg idk tho though because cause yo hey hello hi bye guys guy ur u r im ill
should've wont won't isnt isn't doesnt doesn't didnt didn't any some
better jungler junglers feeder feeders master silver after over under other another whatever rather faster longer
tower towers power laner toplaner midlaner botlaner never their clear year water later winner loser killer
inhibitor nexus player"
            .split_whitespace()
            .collect()
    })
}

fn es_words() -> &'static HashSet<&'static str> {
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| {
        "el la los las un una unos unas es son que de del en y o pero si sí yo tu tú mi mis me te se nos le les
lo por para con sin como cuando donde qué cómo ya vamos va ven aqui aquí ahi ahí alla allá esta está estoy estas
estás eres soy somos fue era muy mas más bien mal todo toda todos todas nada nadie porque pues entonces ese esa
eso este esto hay tiene tengo tienen hace hacer hice puedo puede pueden quiero quiere quieres dale vamo vos sos
boludo güey wey pendejo pendejos culero mierda puta puto verga chingada chingado jajaja jaja gracias favor ayuda
ayer hoy siempre nunca otra otro otros vez veces solo sólo así asi aun aún tambien también ni nunca cada mucho
mucha poco menos mejor peor ganar gana ganen gano ganamos perder perdemos jugar juega jugaste juegan jugando
matar mata mato mates muerto muerta llegaba llega llegue llego sabe saben sabes quien quién quiere ayuda torre
basura malo mala buen bueno buena hablen habla hablo español verdad mente tuya tuyo suyo suya ves veo ver dice
dije decir sirve sirven pasa paso pasó porque qué cual cuál odio amor poder poderes entenderias entender
significa toca culpa nuestro nuestra equipo nosotros ustedes ellos ella él dios santo amigo hermano men
cierra hocico boca pelas tranqui tranquilo comentarios toxico tóxico tenganlo tomalo quieras destruida estaba
después despues antes ahora luego rapido rápido lento compa wey ps osea pa jala jalan maestria maestría sacas
imbeciles imbéciles bola madre maddre hola holaa buenas buenos saludos putos putas rata ratas ojala ojalá mueras
muere muérete vida perro perra manco mancos inutil inútil pinche cabron cabrón carajo joder coño pelotudo gil
forro culo chupa chupala mamon mamón cagada cagaste cagaron vengan ayuden ayudame ayúdame voy vas van cuidado
falta che weon huevon huevón yotengo callate cállate calla callense cállense cerebro neurona neuronas sigue siguen seguir hablas hablan hablar habls flamer flameas"
            .split_whitespace()
            .collect()
    })
}

fn exclaim(key: &str) -> Option<&'static str> {
    match key {
        "ni yo" => Some("yo tampoco"),
        "yo tmb" => Some("yo también"),
        "pta" | "puta" | "ptm" => Some("puta madre"),
        "verga" => Some("a la verga"),
        "mierda" => Some("mierda"),
        "carajo" => Some("carajo"),
        "chale" => Some("chale"),
        _ => None,
    }
}

pub fn is_spanish(text: &str) -> bool {
    static WORDS_RX: OnceLock<Regex> = OnceLock::new();
    static STRETCH_RX: OnceLock<FancyRegex> = OnceLock::new();
    static ACCENT_RX: OnceLock<Regex> = OnceLock::new();
    static SUFFIX_RX: OnceLock<Regex> = OnceLock::new();

    let words_rx = WORDS_RX.get_or_init(|| Regex::new(r"[a-záéíóúñü']+").unwrap());
    let stretch_rx = STRETCH_RX.get_or_init(|| FancyRegex::new(r"(.)\1{2,}").unwrap());
    let accent_rx = ACCENT_RX.get_or_init(|| Regex::new(r"[áéíóúñ¿¡]").unwrap());
    let suffix_rx = SUFFIX_RX.get_or_init(|| {
        Regex::new(r"(?:ando|iendo|ción|cion|amos|emos|imos|aste|iste|aron|ieron|ado|ido|ada|ida|ito|ita|illo|illa|mente|ería|eria|aba|aban|ía|ían|ar|er|ir)$").unwrap()
    });

    let champs = champs_map();
    let laugh = laugh_rx();
    let low = text.to_lowercase();
    let words: Vec<&str> = words_rx
        .find_iter(&low)
        .map(|m| m.as_str())
        .filter(|w| !champs.contains_key(*w) && !laugh.is_match(w))
        .collect();
    if words.is_empty() {
        return false;
    }

    let es_set = es_words();
    let en_set = en_words();
    let slang = slang_es();
    let mut es = 0.0_f64;
    let mut en = 0.0_f64;

    for w in words {
        let w2 = stretch_rx.replace_all(w, "$1").into_owned();
        let w2s = w2.as_str();
        if es_set.contains(w2s) {
            es += 1.0;
        } else if en_set.contains(w2s) {
            en += 1.0;
        } else if slang.contains_key(w2s)
            || matches!(w2s, "carreando" | "gankeo" | "feedeando" | "tilteado")
            || w2s.starts_with("incarr") // "incarreables" alone is Spanish, not English
        {
            es += 1.0;
        } else if accent_rx.is_match(w2s) || (w2s.chars().count() >= 5 && suffix_rx.is_match(w2s)) {
            es += if w2s.chars().count() < 6 { 0.6 } else { 1.0 };
        }
    }
    es > en && es >= 1.0
}

pub fn is_english(text: &str) -> bool {
    !is_spanish(text)
}

pub fn normalise(text: &str) -> String {
    static STRETCH_RX: OnceLock<FancyRegex> = OnceLock::new();
    static NON_WORD_RX: OnceLock<Regex> = OnceLock::new();
    static TOKEN_RX: OnceLock<Regex> = OnceLock::new();

    let stretch_rx = STRETCH_RX.get_or_init(|| FancyRegex::new(r"(?i)([a-záéíóúñ])\1{2,}").unwrap());
    let non_word_rx = NON_WORD_RX.get_or_init(|| Regex::new(r"[^\w]").unwrap());
    let token_rx = TOKEN_RX.get_or_init(|| Regex::new(r"[A-Za-zÁÉÍÓÚáéíóúñÑü']+").unwrap());

    let mut t = text.trim().to_string();
    let letters: Vec<char> = t.chars().filter(|c| c.is_alphabetic()).collect();
    if !letters.is_empty() {
        let upper = letters.iter().filter(|c| c.is_uppercase()).count();
        if upper as f64 / letters.len() as f64 > 0.7 {
            t = t.to_lowercase();
        }
    }
    t = stretch_rx.replace_all(&t, "$1").into_owned();

    let stripped = t.to_lowercase();
    let stripped_trim = stripped.trim_matches(|c: char| " .!?¡¿".contains(c));
    if let Some(ex) = exclaim(stripped_trim) {
        return ex.to_string();
    }
    let alnum = non_word_rx.replace_all(&stripped, "");
    if let Some(ex) = exclaim(&alnum) {
        return ex.to_string();
    }

    let champs = champs_map();
    let mrx = multi_rx();
    let mut t_multi = String::with_capacity(t.len());
    let mut last = 0;
    for cap_res in mrx.captures_iter(&t) {
        let Ok(caps) = cap_res else { break };
        let Some(m) = caps.get(0) else { continue };
        t_multi.push_str(&t[last..m.start()]);
        let k = m.as_str().to_lowercase();
        t_multi.push_str(champs.get(&k).map(|s| s.as_str()).unwrap_or(m.as_str()));
        last = m.end();
    }
    t_multi.push_str(&t[last..]);

    // "no cerebro" is "no brain" (sin cerebro), not "in the brain"
    static NO_BRAIN_RX: OnceLock<Regex> = OnceLock::new();
    let no_brain = NO_BRAIN_RX.get_or_init(|| Regex::new(r"(?i)\bno\s+(cerebro|neuronas?)\b").unwrap());
    let t_multi = no_brain.replace_all(&t_multi, "sin $1").into_owned();

    let slang = slang_es();
    let lol = lol_terms_es();
    token_rx
        .replace_all(&t_multi, |caps: &regex::Captures<'_>| {
            let m = caps.get(0).unwrap();
            let w = m.as_str();
            let lw = w.to_lowercase();
            // "no lo vi", "ya la vi", "te vi": the verb (I saw), not the champion
            let saw = lw == "vi"
                && t_multi[..m.start()]
                    .split_whitespace()
                    .last()
                    .map(|p| {
                        matches!(p.to_lowercase().as_str(), "lo" | "la" | "los" | "las" | "le" | "les" | "te" | "me" | "no" | "ya" | "yo" | "se" | "nunca" | "si" | "sí" | "ni")
                    })
                    .unwrap_or(false);
            if saw {
                w.to_string()
            } else if let Some(c) = champs.get(&lw) {
                c.clone()
            } else if let Some(s) = slang.get(lw.as_str()) {
                (*s).to_string()
            } else if let Some(l) = lol.get(lw.as_str()) {
                (*l).to_string()
            } else {
                w.to_string()
            }
        })
        .into_owned()
}

pub fn postfix(src: &str, out_in: &str) -> String {
    static TOK_RX: OnceLock<Regex> = OnceLock::new();
    static GANAR_RX: OnceLock<Regex> = OnceLock::new();
    static GAIN_RX: OnceLock<Regex> = OnceLock::new();

    let tok_rx = TOK_RX.get_or_init(|| Regex::new(r"[A-Za-z']+").unwrap());
    let ganar_rx = GANAR_RX.get_or_init(|| {
        Regex::new(r"(?i)\bgan(?:ar|en|es|e|o|ó|amos|aste|aron|ando)\b").unwrap()
    });
    let gain_rx = GAIN_RX.get_or_init(|| Regex::new(r"\bgain(s|ed|ing)?\b").unwrap());

    let champs = champs_map();
    let mut out = out_in.to_string();

    let mut seen_champs: Vec<String> = Vec::new();
    for m in tok_rx.find_iter(src) {
        if let Some(ch) = champs.get(&m.as_str().to_lowercase()) {
            if !seen_champs.contains(ch) {
                seen_champs.push(ch.clone());
            }
        }
    }

    for ch in seen_champs {
        if !out.contains(&ch) {
            let ch_low = ch.to_lowercase();
            let mut best: Option<(String, f64)> = None;
            for m in tok_rx.find_iter(&out) {
                let tok = m.as_str();
                let r = fuzz::ratio(tok.to_lowercase().chars(), ch_low.chars()) * 100.0;
                if best.as_ref().map(|(_, br)| r > *br).unwrap_or(true) {
                    best = Some((tok.to_string(), r));
                }
            }
            if let Some((btok, score)) = best {
                if score >= 60.0 {
                    let b_rx = Regex::new(&format!(r"\b{}\b", regex::escape(&btok))).unwrap();
                    out = b_rx.replace(&out, ch.as_str()).into_owned();
                }
            }
        }
    }

    if ganar_rx.is_match(src) {
        out = gain_rx
            .replace_all(&out, |caps: &regex::Captures<'_>| {
                let suf = caps.get(1).map(|m| m.as_str()).unwrap_or("");
                let rep = match suf {
                    "s" => "s",
                    "ed" => "",
                    "ing" => "ning",
                    _ => "",
                };
                format!("win{rep}")
            })
            .into_owned();
    }
    out
}

pub fn ko_slang_pairs() -> &'static Vec<(&'static str, &'static str)> {
    static PAIRS: OnceLock<Vec<(&'static str, &'static str)>> = OnceLock::new();
    PAIRS.get_or_init(|| {
        vec![
            ("ㅈㅈ", "gg"), ("ㄱㄱ", "let's go"), ("ㄱㄱㄱ", "let's go"), ("ㅇㅇ", "yes"),
            ("ㄴㄴ", "no"), ("ㅇㅋ", "ok"), ("ㅇㅋㅇㅋ", "ok ok"), ("ㅈㅅ", "sorry"),
            ("ㅁㅇ", "sorry"), ("ㅁㅇㅁㅇ", "sorry sorry"), ("ㄳ", "thanks"), ("ㄱㅅ", "thanks"),
            ("ㄱㅅㄱㅅ", "thanks"), ("ㅅㄱ", "good work"), ("ㅅㄱㅇ", "good work"), ("ㄱㄷ", "wait"),
            ("ㄱㄷㄱㄷ", "wait wait"), ("ㅊㅋ", "congrats"), ("ㅎㅇ", "hi"), ("ㅂㅇ", "bye"),
            ("ㅂㅂ", "bye"), ("노플", "no Flash"), ("노점멸", "no Flash"), ("노궁", "no ult"),
            ("노텔", "no Teleport"), ("플없", "no Flash"), ("궁없", "no ult"), ("ㄱㅊ", "it's fine"),
            ("ㄱㅊㄱㅊ", "it's fine"), ("ㄴㅇㅅ", "nice"), ("ㄷㄷ", "wow"), ("ㄷㄷㄷ", "wow"),
            ("ㅇㅈ", "agreed"), ("ㄹㅇ", "for real"), ("ㅁㄹ", "dunno"), ("ㅈㅂ", "please"),
            ("ㄴㄱ", "who"), ("ㅇㄷ", "where"), ("ㅇㄴ", "oh no"), ("ㅁㅊ", "crazy"),
            ("ㅁㅊㄴ", "lunatic"), ("ㄲㅈ", "get lost"), ("ㅆㅂ", "fuck"), ("ㅅㅂ", "fuck"),
            ("씨ㅂ", "fuck"), ("ㅆㅂㄹ", "fucker"), ("ㅅㅂㄹ", "fucker"), ("ㅂㅅ", "idiot"),
            ("ㅄ", "idiot"), ("ㅈㄴ", "fucking"), ("ㅈㄹ", "bullshit"), ("ㅈ같네", "fucked up"),
            ("ㅈ같다", "fucked up"), ("ㅈㅁ", "fucked"), ("ㄷㅊ", "shut up"), ("ㅌㅌ", "run"),
            ("ㄱㅁ", "come on"), ("ㅃㄹ", "hurry"), ("ㅈㄱ", "jungle"), ("ㅈㄱㄹ", "jungler"),
            ("ㅁㄷ", "mid"), ("ㅂㅌ", "bot"), ("ㅅㅍ", "support"), ("ㅈㄱㅊㅇ", "jungle diff"),
            ("ㅈㄱㅊ", "jungle diff"), ("ㅁㄷㅊㅇ", "mid diff"), ("ㅁㄷㅊ", "mid diff"),
            ("ㅌㅊㅇ", "top diff"), ("ㅌㅊ", "top diff"), ("ㅇㄷㅊㅇ", "ADC diff"),
            ("ㅇㄷㅊ", "ADC diff"), ("ㅅㅍㅊㅇ", "support diff"), ("ㅅㅍㅊ", "support diff"),
            ("ㅂㅌㅊㅇ", "bot diff"), ("ㅂㅌㅊ", "bot diff"), ("ㅍㅊㅇ", "support diff"),
            ("ㄱㅊㅇ", "gap diff"),
            ("눈깔에 좆 박았나", "are you fucking blind"), ("눈깔에좆박았나", "are you fucking blind"),
            ("눈깔에 좇 박았나", "are you fucking blind"), ("눈깔에좇박았나", "are you fucking blind"),
            ("눈깔에좆박았노", "are you fucking blind"), ("눈깔에좇박았노", "are you fucking blind"),
            ("눈깔 삐었냐", "are you blind"), ("눈깔 삐었나", "are you blind"), ("눈 없냐", "are you blind"),
            ("핑을 안보네", "ignores the pings"), ("핑을 안 보네", "ignores the pings"), ("핑 안보네", "ignores the pings"),
            ("핑을 안봐", "doesn't look at the pings"), ("핑을 안 봐", "doesn't look at the pings"),
            ("핑 안봐", "doesn't look at the pings"), ("핑 좀 봐", "look at the pings"), ("핑 봐", "look at the pings"),
            ("갱 좀", "gank please"), ("갱 와", "come gank"), ("갱와", "come gank"), ("갱감", "going to gank"), ("갱 감", "going to gank"),
            ("바론득", "got Baron"),
            ("갱 안와", "doesn't come gank"), ("갱은 안와", "doesn't come gank"),
            ("갱도 안와", "doesn't even come gank"), ("갱도 안 오냐", "won't even come gank"),
            ("씹네", "ignores me"), ("씹냐", "are you ignoring me"), ("씹지 마", "don't ignore me"),
            ("씹지마", "don't ignore me"), ("말을 먹어", "ignores what I say"),
            ("말을 먹네", "ignores what I say"), ("말을 씹어", "ignores what I say"),
            ("말을 씹네", "ignores what I say"), ("말 씹네", "ignores what I say"), ("말 씹냐", "are you ignoring me"),
            ("정글 차이", "jungle diff"), ("정글차이", "jungle diff"), ("정차", "jungle diff"),
            ("탑 차이", "top diff"), ("탑차이", "top diff"), ("미드 차이", "mid diff"), ("미드차이", "mid diff"),
            ("원딜 차이", "ADC diff"), ("원딜차이", "ADC diff"), ("서폿 차이", "support diff"),
            ("서폿차이", "support diff"), ("바텀 차이", "bot diff"), ("바텀차이", "bot diff"),
            ("봇 차이", "bot diff"), ("봇차이", "bot diff"), ("실력 차이", "skill diff"),
            ("실력차이", "skill diff"), ("차이", "diff"), ("정글러", "jungler"), ("정근러", "jungler"),
            ("정글", "jungle"), ("원딜", "ADC"), ("서폿", "support"), ("바텀", "bot lane"),
            ("봇", "bot lane"), ("탑", "top lane"), ("미드", "mid lane"), ("라인", "lane"),
            ("씨발놈아", "motherfucker"), ("씨발놈", "motherfucker"), ("씨발", "fuck"), ("시발", "fuck"),
            ("씨바", "fuck"), ("씨벌", "fuck"), ("씨팔", "fuck"), ("시바", "fuck"), ("십알", "fuck"),
            ("개씨발", "fucking"), ("개새끼", "son of a bitch"), ("새끼야", "you bastard"),
            ("새끼", "bastard"), ("병신", "idiot"), ("븅신", "idiot"), ("존나", "fucking"),
            ("졸라", "fucking"), ("좆같네", "fucked up"), ("좆같다", "fucked up"), ("좆같은", "fucking"),
            ("좇같네", "fucked up"), ("좆밥", "noob"), ("좆", "dick"), ("좇", "dick"), ("눈깔", "eyes"),
            ("꺼져", "get lost"), ("닥쳐", "shut up"), ("미친놈", "lunatic"), ("미친", "crazy"),
            ("또라이", "psycho"), ("패드립", "insulting your mom"), ("엠창", "on my mother's life"),
            ("노답", "hopeless"), ("에바", "too much"), ("개못하네", "so bad"), ("개못함", "so bad"),
            ("개못해", "so bad"), ("개찌는", "insanely good"), ("개쩌는", "insanely good"),
            ("개쩐다", "insane"), ("개쩌네", "insane"), ("개잘하네", "so good"), ("쩐다", "amazing"),
            ("쩌네", "amazing"), ("쩔어", "amazing"), ("나이스", "nice"), ("굿굿", "good good"),
            ("캐리", "carry"), ("하드캐리", "hard carry"), ("갓", "god-tier"),
            ("서렌 치자", "let's surrender"), ("서렌치자", "let's surrender"), ("서렌", "surrender"),
            ("항복", "surrender"), ("미아", "missing"), ("점멸", "Flash"), ("플래시", "Flash"),
            ("텔", "Teleport"), ("점화", "Ignite"), ("탈진", "Exhaust"), ("정화", "Cleanse"),
            ("유체화", "Ghost"), ("방어막", "Barrier"), ("강타", "Smite"), ("궁", "ult"),
            ("쿨", "cooldown"), ("스펠", "summoner spells"), ("한타", "teamfight"), ("갱", "gank"),
            ("와드", "ward"), ("핑와", "control ward"), ("제어와드", "control ward"), ("핑", "ping"),
            ("용", "dragon"), ("드래곤", "dragon"), ("바론", "Baron"), ("전령", "Herald"),
            ("유충", "Voidgrubs"), ("억제기", "inhibitor"), ("억제", "inhibitor"), ("포탑", "tower"),
            ("타워", "tower"), ("백도어", "backdoor"), ("다이브", "dive"), ("로밍", "roam"),
            ("킬각", "kill chance"), ("딜", "damage"), ("던짐", "throwing"), ("던지네", "is throwing"),
            ("트롤", "troll"), ("탈주", "left the game"), ("닷지", "dodge"), ("닷지해", "dodge"),
            ("닷지함", "I am dodging"), ("원챔", "one-trick"), ("원챔임", "I am a one-trick"),
            ("장인", "main (one-trick)"), ("모스트", "best champion"), ("주챔", "main champion"),
            ("픽", "pick"), ("밴", "ban"), ("스왑", "swap"), ("라인 스왑", "lane swap"),
            ("닷지각", "going to dodge"), ("템", "items"), ("레벨", "level"), ("렙", "level"),
            ("씨에스", "CS"), ("귀환", "recall"), ("부쉬", "bush"), ("풀숲", "bush"),
            ("딜교", "trade"), ("딜교환", "trade"), ("막타", "last hit"), ("디나이", "deny"),
            ("카정", "counter-jungle"), ("인베", "invade"), ("인베이드", "invade"),
            ("스플릿", "split push"), ("이니시", "engage"), ("이니시에이팅", "engage"),
            ("카이팅", "kiting"), ("포킹", "poke"), ("프리징", "freeze the wave"),
            ("페체", "facecheck"), ("페이스체크", "facecheck"), ("스펠체크", "summoner spell check"),
            ("리쉬", "leash"), ("리시", "leash"), ("커버", "cover"), ("합류", "join the fight"),
            ("솔킬", "solo kill"), ("갱승", "beat the gank"), ("꼴픽", "troll pick"), ("배달", "feeding"),
            ("버스 태워줘", "carry me"), ("버스 태워", "carry me"), ("버스", "carry"),
            ("탑승", "getting carried"), ("억까", "unfair blame"), ("인성질", "bad manners"),
            ("정치질", "blaming teammates"), ("지박령", "someone who never leaves lane"),
            ("추노", "chasing too far"), ("원코", "one combo"), ("잘라먹기", "pick-off"),
            ("치감", "anti-heal items"), ("죽밀라", "push the wave even if you die"),
            ("대포멸시", "missed the cannon minion"), ("평타싸개", "useless ADC"),
            ("와드싸개", "useless support"), ("탑신병자", "psycho top laner"),
            ("숟가락", "taking credit"), ("빨대", "leech"), ("입롤", "all talk, no skill"),
            ("즐겜", "playing for fun"), ("즐겜러", "casual player"), ("다인큐", "premade group"),
            ("왕귀", "late-game scaling"), ("날먹", "free ride"), ("쇼부", "all-in fight"),
            ("브실골", "low elo"), ("천상계", "high elo"), ("미드 모여", "group mid"),
            ("미드모여", "group mid"), ("피딩", "feeding"), ("패작", "griefing"), ("잠수", "AFK"),
            ("리폿", "report"), ("신고", "report"),
        ]
    })
}

fn ko_slang_map() -> &'static HashMap<&'static str, &'static str> {
    static MAP: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    MAP.get_or_init(|| ko_slang_pairs().iter().copied().collect())
}

const JAMO: &str = "ㄱㄲㄳㄴㄵㄶㄷㄸㄹㄺㄻㄼㄽㄾㄿㅀㅁㅂㅃㅄㅅㅆㅇㅈㅉㅊㅋㅌㅍㅎ";
const CHO: &[char] = &[
    'ㄱ', 'ㄲ', 'ㄴ', 'ㄷ', 'ㄸ', 'ㄹ', 'ㅁ', 'ㅂ', 'ㅃ', 'ㅅ', 'ㅆ', 'ㅇ', 'ㅈ', 'ㅉ', 'ㅊ', 'ㅋ', 'ㅌ', 'ㅍ', 'ㅎ',
];
const KO_PARTICLE_STR: &str = "은는이가을를에의도로으와과랑한좀만";

fn lookalike(c: char) -> Option<&'static str> {
    match c {
        '7' => Some("ㄱ"),
        'L' => Some("ㄴ"),
        'C' | 'c' => Some("ㄷ"),
        'E' => Some("ㅌ"),
        '2' | '己' => Some("ㄹ"),
        '口' | 'ㅁ' | '□' | 'ロ' => Some("ㅁ"),
        'H' => Some("ㅂ"),
        '^' | '人' | 'A' => Some("ㅅ"),
        'O' | 'o' | '0' | '°' | 'α' => Some("ㅇ"),
        'ス' => Some("ㅈ"),
        '大' | 'Ã' | 'Â' | 'Å' | 'À' | 'Á' | '×' | 'x' | 'X' => Some("ㅊ"),
        'ヨ' => Some("ㅋ"),
        'ㅡ' => Some(""),
        _ => None,
    }
}

fn as_jamo(tok: &str) -> Option<(String, HashSet<char>)> {
    let mut out = String::new();
    let mut kinds = HashSet::new();
    for ch in tok.chars() {
        if JAMO.contains(ch) || ch == '씨' {
            out.push(ch);
            kinds.insert('j');
        } else if let Some(rep) = lookalike(ch) {
            out.push_str(rep);
            kinds.insert(if "oOx0°2c".contains(ch) { 'l' } else { 'L' });
        } else if ('가'..='힣').contains(&ch) {
            let n = (ch as u32) - 0xAC00;
            let lead = (n / 588) as usize;
            let vowel = (n / 28) % 21;
            let tail = n % 28;
            if tail != 0 || !matches!(vowel, 18 | 13 | 19 | 20) {
                return None;
            }
            out.push(CHO[lead]);
            kinds.insert('s');
        } else if "~!?.,".contains(ch) {
            continue;
        } else {
            return None;
        }
    }
    Some((out, kinds))
}

fn lev1(a: &str, b: &str) -> bool {
    let ac: Vec<char> = a.chars().collect();
    let bc: Vec<char> = b.chars().collect();
    if ac.len().abs_diff(bc.len()) > 1 {
        return false;
    }
    if ac.len() == bc.len() {
        return ac.iter().zip(&bc).filter(|(x, y)| x != y).count() <= 1;
    }
    let (short, long) = if ac.len() < bc.len() { (&ac, &bc) } else { (&bc, &ac) };
    (0..long.len()).any(|i| {
        let mut s = Vec::with_capacity(long.len() - 1);
        s.extend_from_slice(&long[..i]);
        s.extend_from_slice(&long[i + 1..]);
        s == *short
    })
}

fn shorthand_candidates() -> &'static Vec<&'static str> {
    static SH: OnceLock<Vec<&'static str>> = OnceLock::new();
    SH.get_or_init(|| {
        let mut v: Vec<&'static str> = ko_slang_pairs()
            .iter()
            .map(|(k, _)| *k)
            .filter(|k| k.chars().all(|c| JAMO.contains(c) || c == '씨'))
            .collect();
        v.sort_by(|a, b| b.chars().count().cmp(&a.chars().count()));
        v
    })
}

fn shorthand(run: &str, min_len: usize) -> Option<&'static str> {
    let map = ko_slang_map();
    let run_len = run.chars().count();
    if let Some((&k, _)) = map.get_key_value(run) {
        if run_len >= min_len {
            return Some(k);
        }
    }
    let mut hits: Vec<&'static str> = Vec::new();
    let run_chars: Vec<char> = run.chars().collect();
    for &k in shorthand_candidates() {
        let k_chars: Vec<char> = k.chars().collect();
        let kl = k_chars.len();
        if kl < min_len.max(3) {
            continue;
        }
        let ok = if kl == 3 && run_len == 2 {
            (0..3).any(|n| {
                let mut sub = Vec::with_capacity(2);
                sub.extend_from_slice(&k_chars[..n]);
                sub.extend_from_slice(&k_chars[n + 1..]);
                sub == run_chars
            })
        } else if kl >= 4 && run_len >= 3 {
            lev1(k, run)
        } else {
            false
        };
        if ok && !hits.contains(&k) {
            hits.push(k);
        }
    }
    if hits.len() == 1 { Some(hits[0]) } else { None }
}

/// "응즈7츠o": a word glued to shorthand when the space was not read ("응 ㅈㄱㅊㅇ") -> ["응", "즈7츠o"]
fn split_glued(words: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    for w in words {
        let chars: Vec<char> = w.chars().collect();
        let mut done = false;
        if as_jamo(w).is_none() {
            for k in 1..chars.len() {
                if !chars[..k].iter().all(|c| ('가'..='힣').contains(c)) {
                    break;
                }
                let rest: String = chars[k..].iter().collect();
                if rest.chars().count() < 3 {
                    break;
                }
                if let Some((run, kinds)) = as_jamo(&rest) {
                    if !(kinds.len() == 1 && kinds.contains(&'s')) && shorthand(&run, 3).is_some() {
                        out.push(chars[..k].iter().collect());
                        out.push(rest);
                        done = true;
                        break;
                    }
                }
            }
        }
        if !done {
            out.push(w.to_string());
        }
    }
    out
}

fn jamo_fix(words_in: &[&str]) -> Vec<String> {
    let split = split_glued(words_in);
    let words: Vec<&str> = split.iter().map(|s| s.as_str()).collect();
    let words = &words[..];
    let mut out = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let mut j = i;
        let mut run = String::new();
        let mut kinds = HashSet::new();
        while j < words.len() {
            let Some((g, gk)) = as_jamo(words[j]) else {
                break;
            };
            run.push_str(&g);
            kinds.extend(gk);
            j += 1;
            if words[j - 1].chars().last().map(|c| "?!~.,".contains(c)).unwrap_or(false) {
                break;
            }
        }
        let tail = if j > i {
            let w = words[j - 1];
            let stripped = w.trim_end_matches(|c: char| "?!~.,".contains(c));
            &w[stripped.len()..]
        } else {
            ""
        };
        let only_latin = kinds.iter().all(|c| *c == 'l' || *c == 'L');
        let only_s = kinds.len() == 1 && kinds.contains(&'s');
        let only_l = kinds.len() == 1 && kinds.contains(&'l');
        if j > i && !run.is_empty() && !only_s && !only_l {
            let min_len = if only_latin { 3 } else { 1 };
            if let Some(hit) = shorthand(&run, min_len) {
                out.push(format!("{hit}{tail}"));
                i = j;
                continue;
            }
        }
        out.push(words[i].to_string());
        i += 1;
    }
    out
}

pub fn jamo_message(text: &str) -> Option<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let fixed = jamo_fix(&words);
    let unchanged = fixed.len() == words.len() && fixed.iter().zip(&words).all(|(a, b)| a == b);
    let map = ko_slang_map();
    if !unchanged && fixed.iter().all(|w| map.contains_key(w.trim_end_matches(|c: char| "?!~.,".contains(c)))) {
        Some(fixed.join(" "))
    } else {
        None
    }
}

pub fn ko_normalise(text: &str) -> (String, String) {
    static KO_LAUGH: OnceLock<Regex> = OnceLock::new();
    static KO_CRY: OnceLock<Regex> = OnceLock::new();
    static KO_CHYEO: OnceLock<FancyRegex> = OnceLock::new();
    static KO_BREAK: OnceLock<FancyRegex> = OnceLock::new();
    static KO_SUFFIX_RX: OnceLock<FancyRegex> = OnceLock::new();
    static KO_RX: OnceLock<FancyRegex> = OnceLock::new();

    let ko_laugh = KO_LAUGH.get_or_init(|| Regex::new(r"^[ㅋㅎ]{2,}[.!?~]*$").unwrap());
    let ko_cry = KO_CRY.get_or_init(|| Regex::new(r"^[ㅠㅜ]{2,}[.!?~]*$").unwrap());
    let ko_chyeo = KO_CHYEO.get_or_init(|| FancyRegex::new(r"(?<![가-힣])쳐(?=[가-힣])").unwrap());
    let ko_break = KO_BREAK.get_or_init(|| FancyRegex::new(r"(?<=[가-힣])[-.·_*](?=[가-힣])").unwrap());
    let ko_suffix_rx = KO_SUFFIX_RX.get_or_init(|| {
        let alt = alt_pattern(["새끼", "새끼야"]);
        FancyRegex::new(&format!(r"(?<=[가-힣])({alt})")).unwrap()
    });
    let ko_rx = KO_RX.get_or_init(|| {
        let alt = alt_pattern(ko_slang_pairs().iter().map(|(k, _)| *k));
        // everyday words that start with a one-syllable game word: 궁금 is not "ult 금", 용서 not "dragon 서"
        let words = "궁금|궁전|궁합|궁리|궁궐|용서|용기|용돈|용량|용어|용사|용건|용품|용의|핑계|핑크|딜러|쿨하|쿨해|갓난|                     밴드|템포|텔레|탑재|갱신|갱년|봇물|픽업";
        FancyRegex::new(&format!(r"(?<![가-힣a-zA-Z])(?!(?:{words}))({alt})(?![ㄱ-ㅎ])")).unwrap()
    });

    let words: Vec<&str> = text.split_whitespace().collect();
    let laugh = words.iter().any(|w| ko_laugh.is_match(w));
    let cry = words.iter().any(|w| ko_cry.is_match(w));
    let filtered: Vec<&str> = words
        .into_iter()
        .filter(|w| !ko_laugh.is_match(w) && !ko_cry.is_match(w))
        .collect();
    let fixed = jamo_fix(&filtered);
    let joined = fixed.join(" ");
    // "바론ㄱ" / "바론7" (ㄱ misread): "Baron, let's go"
    static GO_RX: OnceLock<Regex> = OnceLock::new();
    let go_rx = GO_RX.get_or_init(|| Regex::new(r"([가-힣])[ㄱ7]([\s!?.~]|$)").unwrap());
    let joined = go_rx.replace_all(&joined, "$1 ㄱㄱ$2").into_owned();
    // "땡기다" (to crave) read as "팽기다", which is not a word; "술이 땡기네" with 술 read as 줄
    static TTAENG_RX: OnceLock<Regex> = OnceLock::new();
    let ttaeng_rx = TTAENG_RX.get_or_init(|| Regex::new(r"[팽맹]기([는네다고지게요던냐니]|$)").unwrap());
    let joined = ttaeng_rx.replace_all(&joined, "땡기$1").into_owned();
    let joined = joined.replace("줄이 땡기", "술이 땡기");
    let core = ko_chyeo.replace_all(&joined, "").into_owned();
    let core = ko_break.replace_all(&core, "").into_owned();
    let core = gamelex::entities(&core, "ko");
    let map = ko_slang_map();

    let mut core_suf = String::with_capacity(core.len());
    let mut last = 0;
    for cap_res in ko_suffix_rx.captures_iter(&core) {
        let Ok(caps) = cap_res else { break };
        let Some(m) = caps.get(0) else { continue };
        let k = caps.get(1).unwrap().as_str();
        core_suf.push_str(&core[last..m.start()]);
        core_suf.push(' ');
        core_suf.push_str(map[k]);
        last = m.end();
    }
    core_suf.push_str(&core[last..]);

    let mut core_slang = String::with_capacity(core_suf.len());
    let mut last = 0;
    for cap_res in ko_rx.captures_iter(&core_suf) {
        let Ok(caps) = cap_res else { break };
        let Some(m) = caps.get(0) else { continue };
        let k = caps.get(1).unwrap().as_str();
        core_slang.push_str(&core_suf[last..m.start()]);
        core_slang.push_str(map[k]);
        if let Some(next_ch) = core_suf[m.end()..].chars().next() {
            if ('가'..='힣').contains(&next_ch) && !KO_PARTICLE_STR.contains(next_ch) {
                core_slang.push(' ');
            }
        }
        last = m.end();
    }
    core_slang.push_str(&core_suf[last..]);

    let core_final = gamelex::general(&core_slang, "ko");
    let emote = if laugh {
        "lol"
    } else if cry {
        "T_T"
    } else {
        ""
    };
    (core_final, emote.to_string())
}

/// A lone "buenas": a greeting early in the game or in the lobby ("hola"), and "nice ones" later ("buena"):
/// the same word, told apart by the game clock (in seconds; None in the lobby). Google gave "hello good".
pub fn lone_buenas(msg: &str, game_secs: Option<i32>) -> Option<&'static str> {
    let t = msg.trim().to_lowercase();
    if !matches!(t.trim_end_matches(['!', '.', ' ']), "buenas" | "buenass" | "buenaas" | "buenasss") {
        return None;
    }
    Some(if game_secs.is_none_or(|s| s < 180) { "hola" } else { "buena" })
}

/// "el Ignite", "la Flash": an article and one game name is the name ("the Ignite" read oddly).
fn bare_name_es(text: &str) -> String {
    let t = text.trim();
    if let Some((art, rest)) = t.split_once(' ') {
        let rest = rest.trim();
        if matches!(art.to_lowercase().as_str(), "el" | "la" | "los" | "las")
            && rest.chars().next().is_some_and(char::is_uppercase)
            && !rest.contains(' ')
        {
            return rest.to_string();
        }
    }
    text.to_string()
}

pub fn prepare(text: &str, src: &str) -> (String, String) {
    match src {
        "es" => (bare_name_es(&gamelex::general(&gamelex::entities(&normalise(text), "es"), "es")), String::new()),
        "ko" => ko_normalise(text),
        "zh" | "zh-TW" => (gamelex::zh_normalise(text), String::new()),
        "pt" => (gamelex::pt_normalise(text), String::new()),
        "ja" => gamelex::ja_normalise(text),
        "ru" => (gamelex::general(&gamelex::entities(text, src), src), String::new()),
        // pinyin goes to the AI model as written
        crate::pinyin::CODE => (text.to_string(), String::new()),
        _ => (gamelex::general(text, src), String::new()),
    }
}

pub fn looks_broken(src: &str, out: &str) -> bool {
    static WORD_CHAR: OnceLock<Regex> = OnceLock::new();
    static WORDS_RX: OnceLock<Regex> = OnceLock::new();
    let wc = WORD_CHAR.get_or_init(|| Regex::new(r"\w").unwrap());
    let wrx = WORDS_RX.get_or_init(|| Regex::new(r"\w+").unwrap());

    if out.is_empty() || !wc.is_match(out) || out.contains('♪') || out.contains('⁇') {
        return true;
    }
    let low = out.to_lowercase();
    let words: Vec<&str> = wrx.find_iter(&low).map(|m| m.as_str()).collect();
    if words.len() >= 3 {
        let mut counts: HashMap<&str, usize> = HashMap::new();
        for &w in &words {
            *counts.entry(w).or_insert(0) += 1;
        }
        let max_c = counts.values().copied().max().unwrap_or(0);
        if max_c >= 3 && (counts.len() as f64) <= (words.len() as f64) / 2.0 {
            return true;
        }
    }
    (out.chars().count() as f64) < 0.4 * (src.chars().count() as f64) && src.chars().count() > 12
}

pub fn same_text(a: &str, b: &str) -> bool {
    static NON_W: OnceLock<Regex> = OnceLock::new();
    let rx = NON_W.get_or_init(|| Regex::new(r"\W").unwrap());
    rx.replace_all(&a.to_lowercase(), "") == rx.replace_all(&b.to_lowercase(), "")
}
