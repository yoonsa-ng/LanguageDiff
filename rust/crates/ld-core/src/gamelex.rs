use fancy_regex::Regex as FancyRegex;
use regex::Regex;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

static LEX_DATA: OnceLock<Value> = OnceLock::new();

pub fn lex_json() -> &'static Value {
    LEX_DATA.get_or_init(|| {
        let p = crate::app_data_dir().join("lexicon.json");
        let raw = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("failed to read {}: {e}", p.display()));
        serde_json::from_str(&raw).expect("invalid lexicon.json")
    })
}

pub fn nick_ko() -> Vec<(&'static str, &'static str)> {
    vec![
        ("리신", "Lee Sin"), ("미포", "Miss Fortune"), ("트페", "Twisted Fate"),
        ("블츠", "Blitzcrank"), ("블리츠", "Blitzcrank"), ("이렐", "Irelia"),
        ("케틀", "Caitlyn"), ("야스", "Yasuo"), ("문도", "Dr. Mundo"),
        ("말파", "Malphite"), ("쓰레쉬", "Thresh"), ("쓰랙", "Thresh"),
        ("노틸", "Nautilus"), ("카직", "Kha'Zix"), ("판테", "Pantheon"),
        ("아펠", "Aphelios"), ("세주", "Sejuani"), ("르블", "LeBlanc"),
        ("신짜오", "Xin Zhao"), ("짜오", "Xin Zhao"), ("자르반", "Jarvan IV"),
        ("잘반", "Jarvan IV"), ("이즈", "Ezreal"), ("트린", "Tryndamere"),
        ("카타", "Katarina"), ("갈리", "Galio"), ("그브", "Graves"),
        ("탐켄치", "Tahm Kench"), ("헤카", "Hecarim"), ("빅토", "Viktor"),
        ("볼베", "Volibear"), ("피들", "Fiddlesticks"), ("모데", "Mordekaiser"),
        ("블라디", "Vladimir"), ("드븐", "Draven"), ("칼리", "Kalista"),
        ("아트", "Aatrox"), ("쉔", "Shen"), ("마이", "Master Yi"),
        ("누누", "Nunu & Willump"), ("렉사이", "Rek'Sai"), ("벨베스", "Bel'Veth"),
        ("케넨", "Kennen"), ("트런", "Trundle"), ("제이스", "Jayce"),
        ("오리", "Orianna"), ("오리아나", "Orianna"), ("카시", "Cassiopeia"),
        ("애니비", "Anivia"), ("말자", "Malzahar"), ("마오", "Maokai"),
        ("자크", "Zac"), ("니달", "Nidalee"), ("세라", "Seraphine"),
        ("레나타", "Renata Glasc"),
        // items
        ("존야", "Zhonya's Hourglass"), ("수호천사", "Guardian Angel"), ("무대", "Infinity Edge"),
        ("라바돈", "Rabadon's Deathcap"), ("몰왕", "Blade of the Ruined King"), ("쇼진", "Spear of Shojin"),
        ("구인수", "Guinsoo's Rageblade"), ("내셔", "Nashor's Tooth"), ("루덴", "Luden's Companion"),
        ("리치베인", "Lich Bane"), ("가고일", "Gargoyle Stoneplate"), ("스태틱", "Statikk Shiv"),
        ("헤르메스", "Mercurial Scimitar"), ("밴시", "Banshee's Veil"), ("가엔", "Galeforce"),
        ("선혈", "Bloodthirster"), ("피바라기", "Bloodthirster"), ("얼심", "Frozen Heart"),
        ("가시갑옷", "Thornmail"), ("란두인", "Randuin's Omen"), ("드락사르", "Duskblade"),
    ]
}

pub fn nick_zh() -> Vec<(&'static str, &'static str)> {
    vec![
        ("馬渣", "Malzahar"), ("马渣", "Malzahar"), ("汎", "Vayne"),
        ("瞎子", "Lee Sin"), ("剑圣", "Master Yi"), ("蛮王", "Tryndamere"), ("寒冰", "Ashe"),
        ("卡牌", "Twisted Fate"), ("发条", "Orianna"), ("男枪", "Graves"), ("女枪", "Miss Fortune"),
        ("石头人", "Malphite"), ("机器人", "Blitzcrank"), ("日女", "Leona"), ("皇子", "Jarvan IV"),
        ("狗头", "Nasus"), ("鳄鱼", "Renekton"), ("酒桶", "Gragas"), ("螳螂", "Kha'Zix"),
        ("猴子", "Wukong"), ("光辉", "Lux"), ("小鱼人", "Fizz"), ("妖姬", "LeBlanc"),
        ("刀妹", "Irelia"), ("快乐风男", "Yasuo"), ("牛头", "Alistar"), ("德玛", "Garen"),
        ("小炮", "Tristana"), ("大嘴", "Kog'Maw"), ("狐狸", "Ahri"), ("奶妈", "Soraka"),
        ("风女", "Janna"), ("琴女", "Sona"), ("豹女", "Nidalee"), ("蜘蛛", "Elise"),
        ("猪妹", "Sejuani"), ("武器", "Jax"), ("青钢影", "Camille"), ("剑魔", "Aatrox"),
        ("男刀", "Talon"), ("狼人", "Warwick"), ("皎月", "Diana"), ("卡特", "Katarina"),
        ("轮子妈", "Sivir"), ("蛇女", "Cassiopeia"), ("火男", "Brand"), ("冰鸟", "Anivia"),
        ("死歌", "Karthus"), ("沙皇", "Azir"), ("盲仔", "Lee Sin"), ("劫", "Zed"),
        ("人马", "Hecarim"), ("天使", "Kayle"), ("老鼠", "Twitch"), ("EZ", "Ezreal"),
        ("璐璐", "Lulu"), ("布隆", "Braum"), ("锤石", "Thresh"), ("婕拉", "Zyra"),
        ("维克托", "Viktor"), ("阿卡丽", "Akali"),
        // items
        ("中亚", "Zhonya's Hourglass"), ("中娅", "Zhonya's Hourglass"), ("金身", "Zhonya's Hourglass"),
        ("水银", "Mercurial Scimitar"), ("复活甲", "Guardian Angel"), ("无尽", "Infinity Edge"),
        ("帽子", "Rabadon's Deathcap"), ("破败", "Blade of the Ruined King"), ("羊刀", "Guinsoo's Rageblade"),
        ("电刀", "Statikk Shiv"), ("巫妖", "Lich Bane"), ("饮血", "Bloodthirster"),
        ("冰心", "Frozen Heart"), ("反甲", "Thornmail"), ("兰顿", "Randuin's Omen"),
        ("女妖", "Banshee's Veil"), ("大天使", "Seraph's Embrace"),
    ]
}

pub fn zh_slang() -> Vec<(&'static str, &'static str)> {
    vec![
        ("寄了", "it's over (gg)"), ("寄", "it's over (gg)"), ("没闪现", "no Flash"), ("没闪", "no Flash"),
        ("没大", "no ult"), ("推塔", "push the tower"), ("推", "push"), ("送人头", "feeding"),
        ("别送", "stop feeding"), ("带飞", "carry"), ("挂机", "AFK"), ("开团", "engage"),
        ("集合", "group up"), ("稳住", "stay calm, hold"), ("来抓", "come gank"), ("抓", "gank"),
        ("反野", "invade the enemy jungle"), ("控龙", "take dragon"), ("大龙", "Baron"), ("小龙", "dragon"),
        ("先锋", "Rift Herald"), ("演员", "troll (losing on purpose)"), ("下饭", "throwing"),
        ("卖了", "sold us out"), ("坑", "troll"), ("菜", "trash"), ("闪现", "Flash"),
        ("大招", "ult"), ("惩戒", "Smite"), ("点燃", "Ignite"), ("传送", "Teleport"),
        ("秒退", "dodge (leave champ select)"), ("绝活", "one-trick"), ("本命", "main champion"),
        ("补位", "fill"), ("换位", "swap roles"), ("换线", "swap lanes"), ("净化", "Cleanse"),
        ("虚弱", "Exhaust"), ("治疗", "Heal"), ("屏障", "Barrier"),
        // from the AI-judged comparison of services (2026-12); traditional forms too (Taiwan chat)
        ("压人", "pressure them"), ("壓人", "pressure them"), ("毒瘤", "cancer"), ("走A", "orb walk"),
        ("走a", "orb walk"), ("跑速", "move speed"), ("物理防禦", "Armor"), ("物理防御", "Armor"),
        ("魔法防禦", "Magic Resist"), ("魔法防御", "Magic Resist"),
        // agreed by several AI judges (2026-12-06)
        ("趕緊投", "let's surrender"), ("赶紧投", "let's surrender"), ("投吧", "let's surrender"),
        ("快投", "surrender now"), ("魔法攻擊", "Ability Power"), ("魔法攻击", "Ability Power"),
    ]
}

pub fn champ_short() -> Vec<(&'static str, &'static str)> {
    vec![
        ("aniv", "Anivia"), ("blitz", "Blitzcrank"), ("cait", "Caitlyn"), ("cass", "Cassiopeia"),
        ("cassio", "Cassiopeia"), ("cho", "Cho'Gath"), ("eve", "Evelynn"), ("fid", "Fiddlesticks"),
        ("fiddle", "Fiddlesticks"), ("grag", "Gragas"), ("hec", "Hecarim"), ("heca", "Hecarim"),
        ("heim", "Heimerdinger"), ("heimer", "Heimerdinger"), ("irel", "Irelia"), ("j4", "Jarvan IV"),
        ("jarv", "Jarvan IV"), ("karth", "Karthus"), ("kass", "Kassadin"), ("kat", "Katarina"),
        ("kha", "Kha'Zix"), ("kog", "Kog'Maw"), ("liss", "Lissandra"), ("malph", "Malphite"),
        ("malp", "Malphite"), ("malz", "Malzahar"), ("mf", "Miss Fortune"), ("mord", "Mordekaiser"),
        ("morde", "Mordekaiser"), ("morg", "Morgana"), ("naut", "Nautilus"), ("nauti", "Nautilus"),
        ("noc", "Nocturne"), ("noct", "Nocturne"), ("nid", "Nidalee"), ("nida", "Nidalee"),
        ("ori", "Orianna"), ("pant", "Pantheon"), ("panth", "Pantheon"), ("raka", "Soraka"),
        ("renek", "Renekton"), ("rengo", "Rengar"), ("sej", "Sejuani"), ("seju", "Sejuani"),
        ("shyv", "Shyvana"), ("siv", "Sivir"), ("skar", "Skarner"), ("tris", "Tristana"),
        ("trist", "Tristana"), ("tryn", "Tryndamere"), ("trynd", "Tryndamere"), ("trynda", "Tryndamere"),
        ("veig", "Veigar"), ("vik", "Viktor"), ("vlad", "Vladimir"), ("voli", "Volibear"),
        ("wu", "Wukong"), ("wuk", "Wukong"), ("monkeyking", "Wukong"), ("ww", "Warwick"),
        ("xin", "Xin Zhao"), ("xz", "Xin Zhao"), ("xer", "Xerath"), ("yas", "Yasuo"),
        ("yasou", "Yasuo"), ("yi", "Master Yi"), ("yor", "Yorick"), ("zil", "Zilean"),
        ("daren", "Garen"), ("mumu", "Amumu"), ("teeto", "Teemo"), ("lb", "LeBlanc"), ("gp", "Gangplank"),
        ("asol", "Aurelion Sol"), ("tk", "Tahm Kench"), ("kaisa", "Kai'Sa"), ("velkoz", "Vel'Koz"),
        ("reksai", "Rek'Sai"), ("khazix", "Kha'Zix"), ("kogmaw", "Kog'Maw"), ("malza", "Malzahar"),
        ("kata", "Katarina"),
        // agreed by several AI judges (2026-12-06)
        ("kcata", "Katarina"), ("ramus", "Rammus"),
    ]
}

/// Champion nicknames spelled out ("mumu" -> "Amumu", "yi" -> "Master Yi"), for a line shown without
/// translating it (already in your language).
pub fn expand_champ_short(text: &str) -> String {
    static RX: OnceLock<regex::Regex> = OnceLock::new();
    let rx = RX.get_or_init(|| regex::Regex::new(r"[\p{L}\d']+").unwrap());
    // "mf" and "eve" are also everyday words in English chat
    let map: HashMap<&str, &str> = champ_short().into_iter().filter(|(k, _)| !["mf", "eve"].contains(k)).collect();
    rx.replace_all(text, |c: &regex::Captures| {
        let w = &c[0];
        map.get(w.to_lowercase().as_str()).map(|v| v.to_string()).unwrap_or_else(|| w.to_string())
    })
    .into_owned()
}

pub fn general_map() -> &'static HashMap<String, String> {
    static MAP: OnceLock<HashMap<String, String>> = OnceLock::new();
    MAP.get_or_init(|| {
        let base = [
            ("ss", "missing"), ("mia", "missing"), ("oom", "out of mana"), ("mb", "my bad"),
            ("ff", "surrender"), ("ff15", "surrender at 15"), ("ff20", "surrender at 20"),
            ("gj", "good job"), ("wp", "well played"), ("nt", "nice try"), ("otp", "one-trick"),
            ("1trick", "one-trick"), ("dodge", "dodge"), ("gg", "gg"), ("g", "gg"),
            ("tp", "Teleport"), ("ulti", "ult"), ("ks", "kill steal"), ("brb", "be right back"),
            ("omw", "on my way"), ("otw", "on the way"), ("glhf", "good luck, have fun"),
            ("gl", "good luck"), ("hf", "have fun"), ("np", "no problem"), ("rdy", "ready"),
            ("cd", "cooldown"), ("cds", "cooldowns"), ("int", "feed on purpose"),
            ("inting", "feeding on purpose"), ("inter", "player feeding on purpose"),
            ("kys", "kill yourself"), ("fb", "first blood"), ("drag", "dragon"),
            ("drake", "dragon"), ("inhib", "inhibitor"), ("inhibs", "inhibitors"),
            ("lvl", "level"), ("bd", "backdoor"), ("bm", "bad manners"), ("aa", "auto attack"),
            ("op", "overpowered"), ("ez", "easy"), ("izi", "easy"), ("jgl", "jungler"),
            ("exh", "Exhaust"), ("ign", "Ignite"), ("qss", "Quicksilver Sash"),
            ("botrk", "Blade of the Ruined King"), ("bork", "Blade of the Ruined King"),
            ("zhonya", "Zhonya's Hourglass"), ("zhonyas", "Zhonya's Hourglass"),
            ("1v9", "carry the whole team"), ("solo bolo", "one-on-one fight"),
            ("hardstuck", "stuck at this rank"), ("smurf", "smurf"),
            // agreed by several AI judges (2026-12-06): Spanish chat
            ("cota de espina", "Thornmail"), ("que le den", "screw it"), ("de amadres", "a ton"),
            ("power spyke", "power spike"),
            // seen in a game (2026-12-06): "voy top" came back as "I'm going to the top" ("vete bot" stays with the
            // translator: it is "go bot" or "go away, bot", and only the game tells which)
            ("voy top", "I'm going top"), ("voy mid", "I'm going mid"), ("voy bot", "I'm going bot"),
            // seen in a game (2026-12-06): "dw" reached Korean as it was; chat short forms the translators don't know
            ("dw", "don't worry"), ("idk", "I don't know"), ("idc", "I don't care"), ("nvm", "never mind"),
            ("ty", "thank you"), ("thx", "thanks"), ("tbh", "to be honest"), ("ofc", "of course"),
            ("imo", "in my opinion"), ("wdym", "what do you mean"),
            // "im going ad" came out as "going to advertise" (광고하러): the build words, spelled out
            ("ad", "attack damage"), ("ap", "ability power"), ("ad carry", "ADC"), ("supp", "support"),
            ("sup", "support"), ("conq", "Conqueror"), ("mad", "angry"),
            // "can someone ward bot?" came back as building a "ward bot"
            ("ward bot", "ward bot lane"), ("ward top", "ward top lane"), ("ward mid", "ward mid lane"),
            // "why go top?" came back as 맨 위로 (to the very top)
            ("go top", "go top lane"), ("go mid", "go mid lane"), ("go bot", "go bot lane"),
            ("free drag", "free dragon"), ("free soul", "free dragon soul"),
        ];
        let mut m: HashMap<String, String> = base.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        // ("mf" and "eve" are everyday words in English chat: "this mf is trolling")
        for (k, v) in champ_short().into_iter().filter(|(k, _)| !["mf", "eve"].contains(k)) {
            m.insert(k.to_string(), v.to_string());
        }
        m
    })
}

pub fn pt_slang() -> &'static HashMap<String, &'static str> {
    static MAP: OnceLock<HashMap<String, &'static str>> = OnceLock::new();
    MAP.get_or_init(|| {
        [
            ("vc", "você"), ("vcs", "vocês"), ("q", "que"), ("tbm", "também"), ("tb", "também"),
            ("mt", "muito"), ("mto", "muito"), ("pq", "porque"), ("pfv", "por favor"),
            ("pfvr", "por favor"), ("vlw", "valeu"), ("tmj", "tamo junto"), ("blz", "beleza"),
            ("msm", "mesmo"), ("cmg", "comigo"), ("ctz", "certeza"), ("dnv", "de novo"),
            ("td", "tudo"), ("hj", "hoje"), ("agr", "agora"), ("ngm", "ninguém"),
            ("sla", "sei lá"), ("pdc", "pode crer"), ("fdp", "filho da puta"),
            ("pqp", "puta que pariu"), ("krl", "caralho"), ("slk", "você é louco"),
            ("mlk", "moleque"), ("nd", "nada"), ("gankar", "gank"), ("gankou", "ganked"),
            ("farmar", "farm"), ("feedar", "feed"), ("feedando", "feeding"),
            ("intar", "feed on purpose"), ("intando", "feeding on purpose"),
            ("pushar", "push"), ("carregar", "carry"), ("tiltado", "tilted"),
            ("nerfar", "nerf"), ("bufar", "buff"), ("trollar", "troll"),
            ("trollando", "trolling"), ("dropar", "drop"), ("jungle", "jungle"),
            ("jg", "jungler"), ("sup", "support"), ("adc", "ADC"), ("ult", "ultimate"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect()
    })
}

pub fn ja_slang() -> &'static HashMap<String, &'static str> {
    static MAP: OnceLock<HashMap<String, &'static str>> = OnceLock::new();
    MAP.get_or_init(|| {
        [
            ("ドラ", "dragon"), ("フラ", "Flash"), ("フラッシュなし", "no Flash"), ("フラなし", "no Flash"),
            ("イグ", "Ignite"), ("テレポ", "Teleport"), ("クレ", "Cleanse"), ("サレ", "surrender"),
            ("サレンダー", "surrender"), ("サポ", "support"), ("ジャグ", "jungler"), ("ジャングラー", "jungler"),
            ("インヒビ", "inhibitor"), ("インヒ", "inhibitor"), ("スカトル", "Scuttle Crab"),
            ("ヘラルド", "Rift Herald"), ("赤バフ", "red buff"), ("青バフ", "blue buff"),
            ("ピンク", "control ward"), ("ピンクワード", "control ward"), ("ミア", "missing"),
            ("ウルト", "ult"), ("ウルトなし", "no ult"), ("集合", "group up"), ("ガンク", "gank"),
            ("ロームして", "roam"), ("ファーム", "farm"), ("重症", "Grievous Wounds"),
            ("砂時計", "Zhonya's Hourglass"), ("王剣", "Blade of the Ruined King"), ("黒斧", "Black Cleaver"),
            ("血剣", "Bloodthirster"), ("重傷剣", "Executioner's Calling"), ("青鎌", "Essence Reaper"),
            ("サッシュ", "Quicksilver Sash"), ("足袋", "Plated Steelcaps"), ("ガンプラ", "Gangplank"),
            ("ジェイフォー", "Jarvan IV"), ("毒ハゲ", "Singed"), ("青ハゲ", "Ryze"),
            ("かかし", "Fiddlesticks"), ("フィドル", "Fiddlesticks"), ("Q太郎", "Aatrox"),
            ("乙", "good game"), ("おつ", "good game"), ("おつかれ", "good game"), ("お疲れ", "good game"),
            ("お疲れ様", "good game"), ("お疲れ様でした", "good game"), ("ドンマイ", "don't worry about it"),
            ("ないす", "nice"), ("ナイス", "nice"), ("すまん", "sorry"), ("ごめん", "sorry"), ("ksk", "damn"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect()
    })
}

const KO_PARTICLES: &str = "은는이가을를에의도로으와과랑한좀만";
// also plain words: 회복 recovery (Heal), 방어막 any shield (Barrier)
const KO_SKIP: &[&str] = &["바이", "에코", "애니", "세트", "오른", "자야", "나르", "회복", "방어막"];

fn is_ko_particle(ch: char) -> bool {
    KO_PARTICLES.contains(ch)
}

pub fn alt_pattern<'a, I>(keys: I) -> String
where
    I: IntoIterator<Item = &'a str>,
{
    let mut v: Vec<&'a str> = keys.into_iter().collect();
    v.sort_by(|a, b| b.chars().count().cmp(&a.chars().count()));
    v.into_iter().map(regex::escape).collect::<Vec<_>>().join("|")
}

fn names_for(lang: &str) -> HashMap<String, String> {
    let lex = lex_json();
    let Some(entry) = lex.get(lang).and_then(|v| v.as_object()) else {
        return HashMap::new();
    };
    let mut d = HashMap::new();
    if let Some(items) = entry.get("item").and_then(|v| v.as_object()) {
        for (k, v) in items {
            if let Some(vs) = v.as_str() {
                d.insert(k.clone(), vs.to_string());
            }
        }
    }
    for kind in ["spell", "champion"] {
        if let Some(names) = entry.get(kind).and_then(|v| v.as_object()) {
            for (k, v) in names {
                if let Some(vs) = v.as_str() {
                    d.insert(k.clone(), vs.to_string());
                }
            }
        }
    }
    if lang == "ko" {
        let spaced: Vec<(String, String)> = d
            .iter()
            .filter(|(k, _)| k.contains(' '))
            .map(|(k, v)| (k.replace(' ', ""), v.clone()))
            .collect();
        for (k, v) in spaced {
            d.insert(k, v);
        }
        for k in KO_SKIP {
            d.remove(*k);
        }
        for (k, v) in nick_ko() {
            d.insert(k.to_string(), v.to_string());
        }
    } else if lang == "ja" {
        let dotted: Vec<(String, String)> = d
            .iter()
            .filter(|(k, _)| k.contains('・'))
            .map(|(k, v)| (k.replace('・', ""), v.clone()))
            .collect();
        for (k, v) in dotted {
            d.insert(k, v);
        }
    } else if lang == "zh" || lang == "zh-TW" {
        // a spell inside a slang phrase ("没闪现" no Flash) is left to the phrase
        let slang = zh_slang();
        d.retain(|k, _| !slang.iter().any(|(s, _)| s.contains(k.as_str())));
        for (k, v) in nick_zh() {
            d.insert(k.to_string(), v.to_string());
        }
    }
    d
}

struct LangEntities {
    rx: FancyRegex,
    names: HashMap<String, String>,
    low_names: HashMap<String, String>,
}

fn lang_entities(lang: &str) -> Option<&'static LangEntities> {
    static CACHE: OnceLock<HashMap<String, LangEntities>> = OnceLock::new();
    let map = CACHE.get_or_init(|| {
        let mut m = HashMap::new();
        for l in ["ko", "ru", "zh", "zh-TW", "ja", "es", "pt"] {
            let names = names_for(l);
            if names.is_empty() {
                continue;
            }
            let alt = alt_pattern(names.keys().map(|s| s.as_str()));
            // Spanish and Portuguese chat often drops accents and capitals ("baculo del vacio")
            let latin_alt = || alt_pattern(names.keys().map(|s| s.as_str())).chars().map(accent_class).collect::<String>();
            let pat = match l {
                "es" | "pt" => format!(r"(?i)(?<![\wÀ-ÿ])({})(?![\wÀ-ÿ])", latin_alt()),
                "ko" => format!(r"(?<![가-힣])({alt})(?![가-힣])|(?<![가-힣])({alt})(?=[{KO_PARTICLES}])"),
                "ru" => format!(r"(?i)(?<![\w])({alt})(?![\w])"),
                _ => format!("({alt})"),
            };
            let rx = FancyRegex::new(&pat).expect("valid entity regex");
            let low_names = names.iter().map(|(k, v)| (fold(k), v.clone())).collect();
            m.insert(l.to_string(), LangEntities { rx, names, low_names });
        }
        m
    });
    map.get(lang)
}

/// lower case without accents: "Báculo del Vacío" -> "baculo del vacio"
fn fold(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            _ => c,
        })
        .collect()
}

/// a letter of a name in a pattern that also matches it without its accent ("í" -> "[ií]")
fn accent_class(c: char) -> String {
    let set = match c.to_lowercase().next().unwrap_or(c) {
        'a' | 'á' | 'à' | 'â' | 'ã' => "aáàâã",
        'e' | 'é' | 'ê' => "eéê",
        'i' | 'í' => "ií",
        'o' | 'ó' | 'ô' | 'õ' => "oóôõ",
        'u' | 'ú' | 'ü' => "uúü",
        'c' | 'ç' => "cç",
        _ => return c.to_string(),
    };
    format!("[{set}]")
}

fn spaced(s: &str, a: usize, b: usize, term: &str) -> String {
    let before = match s[..a].chars().next_back() {
        Some(c) if !c.is_whitespace() => " ",
        _ => "",
    };
    let after = match s[b..].chars().next() {
        Some(c) if !c.is_whitespace() && !is_ko_particle(c) && !matches!(c, '.' | ',' | '!' | '?') => " ",
        _ => "",
    };
    format!("{before}{term}{after}")
}

fn fancy_replace_all<F>(rx: &FancyRegex, text: &str, mut f: F) -> String
where
    F: FnMut(&fancy_regex::Captures<'_>) -> String,
{
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for cap_res in rx.captures_iter(text) {
        let Ok(caps) = cap_res else { break };
        let Some(m) = caps.get(0) else { continue };
        out.push_str(&text[last..m.start()]);
        out.push_str(&f(&caps));
        last = m.end();
    }
    out.push_str(&text[last..]);
    out
}

/// The game names in a line with their official English names ("物理防禦" -> "Armor"), for an AI model that
/// gets the line as written: a note beside the line instead of a rewrite of it.
pub fn name_hints(text: &str, lang: &str) -> Vec<(String, String)> {
    let key = if lang == "zh-CN" { "zh" } else { lang };
    let mut out: Vec<(String, String)> = Vec::new();
    if key.starts_with("zh") {
        // the hand-written list's official names (Flash, Armor, Baron), not its slang meanings
        for (k, v) in zh_slang() {
            if v.starts_with(|c: char| c.is_ascii_uppercase()) && text.contains(k) && !out.iter().any(|(_, e)| e == v) {
                out.push((k.to_string(), v.to_string()));
            }
        }
    }
    let Some(ent) = lang_entities(key) else {
        return out;
    };
    for caps in ent.rx.captures_iter(text).flatten() {
        let Some(m) = caps.get(1).or_else(|| caps.get(2)) else { continue };
        let found = m.as_str();
        let english = ent.names.get(found).or_else(|| ent.low_names.get(&fold(found))).cloned();
        if let Some(e) = english {
            if fold(&e) != fold(found) && !out.iter().any(|(f, _)| f == found) {
                out.push((found.to_string(), e));
            }
        }
    }
    out
}

pub fn entities(text: &str, lang: &str) -> String {
    let key = if lang == "zh-CN" { "zh" } else { lang };
    let Some(ent) = lang_entities(key) else {
        return text.to_string();
    };
    if matches!(key, "ru" | "es" | "pt") {
        fancy_replace_all(&ent.rx, text, |caps| {
            let m = caps.get(0).unwrap().as_str();
            ent.low_names.get(&fold(m)).cloned().unwrap_or_else(|| m.to_string())
        })
    } else {
        fancy_replace_all(&ent.rx, text, |caps| {
            let full = caps.get(0).unwrap();
            let grp = caps.get(1).or_else(|| caps.get(2)).unwrap().as_str();
            let term = ent.names.get(grp).map(|s| s.as_str()).unwrap_or(grp);
            spaced(text, full.start(), full.end(), term)
        })
    }
}

pub fn zh_normalise(text: &str) -> String {
    static SIX_RX: OnceLock<FancyRegex> = OnceLock::new();
    static ZH_RX: OnceLock<Regex> = OnceLock::new();
    static ZH_ALONE_RX: OnceLock<FancyRegex> = OnceLock::new();
    static MULTI_SPACE: OnceLock<Regex> = OnceLock::new();

    let six_rx = SIX_RX.get_or_init(|| FancyRegex::new(r"(?<![0-9])6{3,}(?![0-9])").unwrap());
    let slang_map: HashMap<&str, &str> = zh_slang().into_iter().collect();

    let t = fancy_replace_all(six_rx, text, |_| " well played ".to_string());
    let t = entities(&t, "zh");

    let zh_alone_rx = ZH_ALONE_RX.get_or_init(|| {
        let alone: Vec<&str> = zh_slang()
            .into_iter()
            .map(|(k, _)| k)
            .filter(|k| k.chars().count() == 1)
            .collect();
        let alt = alt_pattern(alone);
        FancyRegex::new(&format!(r"(?<![一-\u{{9fff}}])({alt})(?![一-\u{{9fff}}])")).unwrap()
    });
    let t = fancy_replace_all(zh_alone_rx, &t, |caps| {
        let m = caps.get(0).unwrap();
        let k = caps.get(1).unwrap().as_str();
        spaced(&t, m.start(), m.end(), slang_map[k])
    });

    let zh_rx = ZH_RX.get_or_init(|| {
        let multi: Vec<&str> = zh_slang()
            .into_iter()
            .map(|(k, _)| k)
            .filter(|k| k.chars().count() != 1)
            .collect();
        Regex::new(&format!("({})", alt_pattern(multi))).unwrap()
    });
    let t = {
        let mut out = String::with_capacity(t.len());
        let mut last = 0;
        for caps in zh_rx.captures_iter(&t) {
            let m = caps.get(0).unwrap();
            let k = caps.get(1).unwrap().as_str();
            out.push_str(&t[last..m.start()]);
            out.push_str(&spaced(&t, m.start(), m.end(), slang_map[k]));
            last = m.end();
        }
        out.push_str(&t[last..]);
        out
    };

    let t = general(&t, "zh");
    let ms = MULTI_SPACE.get_or_init(|| Regex::new(r"\s{2,}").unwrap());
    ms.replace_all(&t, " ").trim().to_string()
}

fn ja_char_class(c: char) -> Option<&'static str> {
    if ('ァ'..='ヺ').contains(&c) || c == 'ー' {
        Some("ァ-ヺー")
    } else if ('ぁ'..='ん').contains(&c) {
        Some("ぁ-ん")
    } else if ('一'..='龯').contains(&c) {
        Some("一-龯")
    } else {
        None
    }
}

fn ja_edge(term: &str) -> String {
    let chars: Vec<char> = term.chars().collect();
    let first = ja_char_class(chars[0]);
    let last = ja_char_class(*chars.last().unwrap());
    if first == Some("一-龯") && chars.len() > 1 {
        return regex::escape(term);
    }
    let before = match first {
        Some("ぁ-ん") | Some("一-龯") => format!("(?<![{}])", first.unwrap()),
        _ => String::new(),
    };
    let after = match last {
        Some(l) => format!("(?![{l}])"),
        None => "(?![A-Za-z])".to_string(),
    };
    format!("{before}{}{after}", regex::escape(term))
}

pub fn ja_normalise(text: &str) -> (String, String) {
    static JA_RX: OnceLock<FancyRegex> = OnceLock::new();
    static JA_LAUGH: OnceLock<FancyRegex> = OnceLock::new();
    static JA_CLAP: OnceLock<FancyRegex> = OnceLock::new();
    static MULTI_SPACE: OnceLock<Regex> = OnceLock::new();

    let ja_laugh = JA_LAUGH.get_or_init(|| {
        FancyRegex::new(r"(?:(?<=[ぁ-んァ-ヺー一-龯。！？!?\s])|^)(?:[wｗ]{1,}|草+|大草原)[。!！]*$").unwrap()
    });
    let ja_clap = JA_CLAP.get_or_init(|| FancyRegex::new(r"(?<![0-9])8{3,}(?![0-9])").unwrap());
    let ja_rx = JA_RX.get_or_init(|| {
        let mut keys: Vec<&str> = ja_slang().keys().map(|s| s.as_str()).collect();
        keys.sort_by(|a, b| b.chars().count().cmp(&a.chars().count()));
        let pat = keys.into_iter().map(ja_edge).collect::<Vec<_>>().join("|");
        FancyRegex::new(&format!("({pat})")).unwrap()
    });
    let ms = MULTI_SPACE.get_or_init(|| Regex::new(r"\s{2,}").unwrap());

    let mut t = text.trim().to_string();
    let mut emote = String::new();
    if ja_laugh.is_match(&t).unwrap_or(false) {
        t = ja_laugh.replace(&t, "").trim().to_string();
        emote = "lol".to_string();
    }
    t = fancy_replace_all(ja_clap, &t, |_| " well played ".to_string());
    t = entities(&t, "ja");
    let map = ja_slang();
    t = fancy_replace_all(ja_rx, &t, |caps| {
        let m = caps.get(0).unwrap();
        let k = caps.get(1).unwrap().as_str();
        spaced(&t, m.start(), m.end(), map[k])
    });
    t = general(&t, "ja");
    let collapsed = ms.replace_all(&t, " ").trim().to_string();
    let out = if collapsed.is_empty() {
        if emote.is_empty() { text.trim().to_string() } else { String::new() }
    } else {
        collapsed
    };
    (out, emote)
}

pub fn pt_normalise(text: &str) -> String {
    static PT_RX: OnceLock<FancyRegex> = OnceLock::new();
    let rx = PT_RX.get_or_init(|| {
        let alt = alt_pattern(pt_slang().keys().map(|s| s.as_str()));
        FancyRegex::new(&format!(r"(?i)(?<![\wÀ-ÿ])({alt})(?![\wÀ-ÿ])")).unwrap()
    });
    let map = pt_slang();
    let replaced = fancy_replace_all(rx, text, |caps| {
        let k = caps.get(1).unwrap().as_str().to_lowercase();
        map.get(k.as_str()).copied().unwrap_or(k.as_str()).to_string()
    });
    general(&entities(&replaced, "pt"), "pt")
}

fn keep_rx() -> Option<&'static FancyRegex> {
    static KEEP: OnceLock<Option<FancyRegex>> = OnceLock::new();
    KEEP.get_or_init(|| {
        let mut names: HashSet<String> = HashSet::new();
        if let Some(obj) = lex_json().as_object() {
            for val in obj.values() {
                if let Some(lang_obj) = val.as_object() {
                    for kind in ["champion", "item", "spell"] {
                        if let Some(items) = lang_obj.get(kind).and_then(|v| v.as_object()) {
                            for v in items.values() {
                                if let Some(s) = v.as_str() {
                                    names.insert(s.to_string());
                                }
                            }
                        }
                    }
                }
            }
        }
        let gm = general_map();
        for v in gm.values() {
            names.insert(v.clone());
        }
        let word_rx = Regex::new(r"[A-Za-z0-9]+").unwrap();
        let filtered: Vec<String> = names
            .into_iter()
            .filter(|n| {
                let low = n.to_lowercase();
                !gm.contains_key(&low)
                    && word_rx.find_iter(n).any(|m| gm.contains_key(&m.as_str().to_lowercase()))
            })
            .collect();
        if filtered.is_empty() {
            None
        } else {
            let alt = alt_pattern(filtered.iter().map(|s| s.as_str()));
            Some(FancyRegex::new(&format!(r"(?i)(?<![A-Za-z0-9])({alt})(?![A-Za-z0-9])")).unwrap())
        }
    })
    .as_ref()
}

pub fn general(text: &str, src: &str) -> String {
    static GEN_RX: OnceLock<FancyRegex> = OnceLock::new();
    let gen_rx = GEN_RX.get_or_init(|| {
        let alt = alt_pattern(general_map().keys().map(|s| s.as_str()));
        // any letter is a boundary, not just a-z: "g" in "gánale" or "głupi" is not "gg"
        FancyRegex::new(&format!(r"(?i)(?<![\p{{L}}\p{{N}}])({alt})(?![\p{{L}}\p{{N}}])")).unwrap()
    });
    let gm = general_map();
    let skip_mb = src == "es";

    let sub = |part: &str| -> String {
        fancy_replace_all(gen_rx, part, |caps| {
            let full = caps.get(0).unwrap().as_str();
            let low = caps.get(1).unwrap().as_str().to_lowercase();
            if skip_mb && low == "mb" {
                full.to_string()
            } else {
                gm.get(&low).cloned().unwrap_or_else(|| full.to_string())
            }
        })
    };

    let Some(keep) = keep_rx() else {
        return sub(text);
    };
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for mat_res in keep.find_iter(text) {
        let Ok(m) = mat_res else { break };
        out.push_str(&sub(&text[last..m.start()]));
        out.push_str(m.as_str());
        last = m.end();
    }
    out.push_str(&sub(&text[last..]));
    out
}

/// Whole English chat lines with a set wording in the target language, where a translator's literal answer reads
/// wrong to a player ("worth" came back as 가치, a player says 이득).
pub fn whole_in(text: &str, target: &str) -> Option<&'static str> {
    static KO_RX: OnceLock<Vec<(Regex, &'static str)>> = OnceLock::new();
    let table = match target.split('-').next().unwrap_or(target) {
        "ko" => KO_RX.get_or_init(|| {
            vec![
                (Regex::new(r"(?i)^(?:so+|super|totally|very)\s+wor+th(?:\s+it)?[\s!?.~—–-]*$").unwrap(), "개이득"),
                (Regex::new(r"(?i)^wor+th(?:\s+it)?[\s!?.~—–-]*$").unwrap(), "이득"),
                // feeding someone in League is making them strong: 키우다, not 먹이를 주다
                (Regex::new(r"(?i)^(?:why|y|wtf)\s+(?:did|do|would)?\s*(?:you|u|ya)\s+(?:keep\s+)?(?:feed|feeding|fed|int|inting)\s+(?:him|her|them|it|\w+)[\s!?.]*$").unwrap(), "왜 이리 키웠어"),
                (Regex::new(r"(?i)^(?:pls\s+|please\s+)?stop\s+(?:feeding|feed|inting)(?:\s+(?:him|her|them|it|\w+))?(?:\s+(?:pls|please))?[\s!.]*$").unwrap(), "그만 좀 키워"),
                (Regex::new(r"(?i)^(?:dont|don't|do\s+not|pls\s+dont|pls\s+don't)\s+(?:feed|int)(?:\s+(?:him|her|them|it|\w+))?[\s!.]*$").unwrap(), "키워주지 마"),
                (Regex::new(r"(?i)^(?:he|she|they)(?:'?s|\s+is|\s+are|\s+r)\s+(?:so\s+|super\s+|too\s+)?fed[\s!.]*$").unwrap(), "걔 엄청 컸어"),
                (Regex::new(r"(?i)^(?:let'?s\s+)?go\s+(?:drag|dragon|drake)[\s!.]*$").unwrap(), "용 가자"),
                (Regex::new(r"(?i)^(?:let'?s\s+)?go\s+(?:baron|nash|nashor)[\s!.]*$").unwrap(), "바론 가자"),
                (Regex::new(r"(?i)^(?:let'?s\s+)?go\s+(?:herald|harold)[\s!.]*$").unwrap(), "전령 가자"),
                (Regex::new(r"(?i)^top\s+(?:diff|gap)[\s!.]*$").unwrap(), "탑 차이"),
                (Regex::new(r"(?i)^(?:jg|jgl|jng|jungle|jungler|jngler)\s+(?:diff|gap)[\s!.]*$").unwrap(), "정글 차이"),
                (Regex::new(r"(?i)^mid\s+(?:diff|gap)[\s!.]*$").unwrap(), "미드 차이"),
                (Regex::new(r"(?i)^(?:adc|bot|ad)\s+(?:diff|gap)[\s!.]*$").unwrap(), "원딜 차이"),
                (Regex::new(r"(?i)^(?:sup|supp|support)\s+(?:diff|gap)[\s!.]*$").unwrap(), "서폿 차이"),
                (Regex::new(r"(?i)^(?:ez+|izi|easy|ez game|so ez)[\s!.]*$").unwrap(), "쉽네"),
                (Regex::new(r"(?i)^(?:so\s+)?tilted[\s!.]*$").unwrap(), "멘탈 나갔네"),
                (Regex::new(r"(?i)^(?:(?:we\s+)?need\s+(?:more\s+)?vision|vision\s+needed|vision)(?:\s+(?:pls|please))?[\s!.]*$").unwrap(), "시야 필요"),
                (Regex::new(r"(?i)^(?:omg\s+)?holy+[\s!.]*$").unwrap(), "헐"),
                (Regex::new(r"(?i)^(?:true|tru|tr[eu]+)[\s!.]*$").unwrap(), "ㅇㅈ"),
                (Regex::new(r"(?i)^stop(?:\s+it)?[\s!.]*$").unwrap(), "그만해"),
                (Regex::new(r"(?i)^care(?:ful)?[\s!.]*$").unwrap(), "조심해"),
                (Regex::new(r"(?i)^kek+w?[\s!.]*$").unwrap(), "ㅋㅋ"),
            ]
        }),
        _ => return None,
    };
    let t = text.trim();
    table.iter().find(|(rx, _)| rx.is_match(t)).map(|(_, said)| *said)
}

/// English gaming words with an everyday meaning that a translator takes, in plain English it gets right.
/// ("u got fed on ahri" came back as 굶주렸어, starved)
pub fn plain_en(text: &str, target: &str) -> String {
    if to_key(target) != "ko" {
        return text.to_string();
    }
    static FED: OnceLock<Regex> = OnceLock::new();
    static TILTED: OnceLock<Regex> = OnceLock::new();
    let fed = FED.get_or_init(|| Regex::new(r"(?i)\b(got|gets?|getting|is|are|was|were|so|too|super|very)\s+fed\b").unwrap());
    let tilted = TILTED.get_or_init(|| Regex::new(r"(?i)\btilted\b").unwrap());
    let s = fed.replace_all(text, "$1 strong");
    tilted.replace_all(&s, "frustrated").into_owned()
}

/// Words a translator gets wrong for League chat in the target language, swapped in its answer to `src`.
pub fn post_fix(text: &str, src: &str, target: &str) -> String {
    match to_key(target).as_str() {
        // "free drag?" came back as 무료 드래곤 (free of charge): a player says 공짜
        // "report" came back as 신고: a player says 리폿. Only for a line about reporting: 신고 is also "wearing" (신발을 신고)
        "ko" => {
            static FREE: OnceLock<FancyRegex> = OnceLock::new();
            static REPORT: OnceLock<Regex> = OnceLock::new();
            static SAID: OnceLock<FancyRegex> = OnceLock::new();
            // 무료하다 is "to be bored"
            let free = FREE.get_or_init(|| FancyRegex::new(r"무료(?![하한함해했])").unwrap());
            let report = REPORT.get_or_init(|| Regex::new(r"(?i)report|репорт|denunc|举报|舉報|通報").unwrap());
            let said = SAID.get_or_init(|| FancyRegex::new(r"신고(?! 있)|보고서|보고(?=하|해|할|했|합|$|[.!])").unwrap());
            let s = free.replace_all(text, "공짜").into_owned();
            if report.is_match(src) { said.replace_all(&s, "리폿").into_owned() } else { s }
        }
        _ => text.to_string(),
    }
}

pub fn whole(text: &str) -> Option<&'static str> {
    static RX1: OnceLock<Regex> = OnceLock::new();
    static RX2: OnceLock<Regex> = OnceLock::new();
    static RX3: OnceLock<Regex> = OnceLock::new();
    let rx1 = RX1.get_or_init(|| Regex::new(r"^6{3,}[!.~]*$").unwrap());
    let rx2 = RX2.get_or_init(|| Regex::new(r"(?i)^g$").unwrap());
    let rx3 = RX3.get_or_init(|| Regex::new(r"^(?:乙|おつ|ｵﾂ|オツ)[。!！wｗ]*$").unwrap());

    let t = text.trim();
    if rx1.is_match(t) {
        Some("well played")
    } else if rx2.is_match(t) {
        Some("gg")
    } else if rx3.is_match(t) {
        Some("good game")
    } else {
        None
    }
}

pub fn has_cjk(text: &str) -> bool {
    static RX: OnceLock<Regex> = OnceLock::new();
    let rx = RX.get_or_init(|| Regex::new(r"[一-\u{9fff}぀-ヿ가-힣ㄱ-ㅎ]").unwrap());
    rx.is_match(text)
}

/// The lexicon's key for a translation target ("zh-CN" and "zh-Hans" are "zh"; "zh-TW" keeps its own names).
fn to_key(target: &str) -> String {
    let t = target.trim();
    let low = t.to_ascii_lowercase();
    if low == "zh-tw" || low == "zh-hant" || low == "zh-hk" {
        return "zh-TW".to_string();
    }
    low.split(['-', '_']).next().unwrap_or("").to_string()
}

struct ToNames {
    rx: FancyRegex,
    names: HashMap<String, String>,
}

fn to_names(key: &str) -> Option<&'static ToNames> {
    static CACHE: OnceLock<std::sync::Mutex<HashMap<String, Option<&'static ToNames>>>> = OnceLock::new();
    let mut cache = CACHE.get_or_init(Default::default).lock().unwrap();
    *cache.entry(key.to_string()).or_insert_with(|| {
        let to = lex_json().get(key)?.get("to")?.as_object()?;
        let names: HashMap<String, String> =
            to.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect();
        if names.is_empty() {
            return None;
        }
        // Latin letters on either side end a match, other scripts do not: "Yasuo가", "用Flash" still match
        let pat = format!(r"(?<![A-Za-z0-9])(?:{})(?![A-Za-z0-9])", alt_pattern(names.keys().map(|s| s.as_str())));
        let rx = FancyRegex::new(&pat).ok()?;
        Some(&*Box::leak(Box::new(ToNames { rx, names })))
    })
}

/// A translation into another language than English often keeps the game's English names ("Yasuo", "Flash"),
/// or gets them from the app's own lexicon, which writes them in English before translating: put in the names
/// that language's client shows ("야스오", "점멸", "Destello"). Case-sensitive, not inside a longer Latin word.
pub fn localise(text: &str, target: &str) -> String {
    let key = to_key(target);
    if key == "en" || key.is_empty() {
        return text.to_string();
    }
    let Some(t) = to_names(&key) else {
        return text.to_string();
    };
    fancy_replace_all(&t.rx, text, |c| {
        let m = c.get(0).unwrap().as_str();
        t.names.get(m).cloned().unwrap_or_else(|| m.to_string())
    })
}

/// Game words a translator takes in their everyday sense, with the word players of that language use.
/// (word, the target language's word, whether it is a noun). A verb goes to the translator already in the target
/// language ("daddy will 캐리" -> 아빠는 캐리 할 거예요); a noun goes in English, marked, and is swapped after
/// ("that gank" -> 그 gank 때문에 -> 그 갱 때문에), since a Korean noun inside an English line throws Google off.
fn jargon(key: &str) -> &'static [(&'static str, &'static str, bool)] {
    match key {
        // seen in games (2026-12-06): "carry" came back as 안아줄게 (carry in arms), "feed him" as 먹이를 줬어,
        // "support gap" as 지원 격차
        "ko" => &[
            ("carry", "캐리", false), ("carrying", "캐리", false), ("carried", "캐리", false), ("carries", "캐리", false),
            ("feed", "피딩", false), ("feeding", "피딩", false),
            // seen in games (2026-12-18): "jng" as 징, "3 drakes" as three male ducks. Not "drag"
            // ("let me drag this out") or "vision" ("no vision in river" lost its verb): those only as whole lines
            ("jg", "정글", true), ("jgl", "정글", true), ("jng", "정글", true), ("jungle", "정글", true),
            ("drake", "용", true), ("drakes", "용", true), ("adc", "원딜", true),
            ("conqueror", "정복자", true), ("feeder", "피더", true), ("gank", "갱", true), ("ganks", "갱", true),
            ("ganked", "갱 당함", false), ("ganking", "갱", true), ("support", "서폿", true), ("jungler", "정글러", true),
        ],
        _ => &[],
    }
}

struct NamesIn {
    rx: Regex,
    // lower case -> (the name as the game writes it, or the game word; the word in the target language)
    by_low: HashMap<String, (String, String)>,
    jargon: std::collections::HashSet<String>,
    // game words kept in English for the translator: the word -> the target language's word, put in after
    after: HashMap<String, String>,
}

fn names_table(target: &str) -> Option<&'static NamesIn> {
    static CACHE: OnceLock<std::sync::Mutex<HashMap<String, Option<&'static NamesIn>>>> = OnceLock::new();
    let key = to_key(target);
    if key == "en" || key.is_empty() {
        return None;
    }
    let mut cache = CACHE.get_or_init(Default::default).lock().unwrap();
    *cache.entry(key.clone()).or_insert_with(|| {
        let mut by_low: HashMap<String, (String, String)> = HashMap::new();
        if let Some(t) = to_names(&key) {
            for (name, said) in &t.names {
                if !name.contains(' ') && !name.contains('\'') && name.chars().count() >= 2 {
                    by_low.insert(name.to_lowercase(), (name.clone(), said.clone()));
                }
            }
        }
        let mut jargon_set = std::collections::HashSet::new();
        let mut after = HashMap::new();
        for (w, said, noun) in jargon(&key) {
            by_low.insert(w.to_string(), (w.to_string(), said.to_string()));
            if *noun {
                after.insert(w.to_string(), said.to_string());
            } else {
                jargon_set.insert(w.to_string());
            }
        }
        if by_low.is_empty() {
            return None;
        }
        let alt = alt_pattern(by_low.keys().map(|s| s.as_str()));
        let rx = Regex::new(&format!(r"(?i)\b({alt})\b")).ok()?;
        Some(&*Box::leak(Box::new(NamesIn { rx, by_low, jargon: jargon_set, after })))
    })
}

/// An English chat line going into another language, with champions, summoner spells and one-word items in
/// any case ("this varus", "no flash", "heal me") and game words ("carry") all put in that language's own words.
/// Only used where nothing is left to translate ("flash" alone -> 점멸); a line with other words goes to the
/// translator with `protect`, since Korean words inside an English line throw a translator off.
pub fn names_in(text: &str, target: &str) -> String {
    let Some(t) = names_table(target) else {
        return text.to_string();
    };
    t.rx
        .replace_all(text, |c: &regex::Captures| {
            let w = &c[1];
            t.by_low.get(&w.to_lowercase()).map(|(_, said)| said.clone()).unwrap_or_else(|| w.to_string())
        })
        .into_owned()
}

const KEEP_OPEN: &str = "<span translate=\"no\" class=\"notranslate\">";

/// The line as HTML for a translator that leaves marked words alone, with each name (as the game writes it,
/// "Flash", "Varus") and game word (in the target language, "캐리") marked; None when the line has none.
/// A translator reads "flash" as a camera flash (플래시) and "varus" as a medical word (내반증); with the name
/// marked it keeps the sentence around it ("상대 원딜은 Flash 없어"), and `localise` then puts in 점멸.
pub fn protect(text: &str, target: &str) -> Option<String> {
    let t = names_table(target)?;
    if !t.rx.is_match(text) {
        return None;
    }
    let esc = |x: &str| x.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let mut out = String::with_capacity(text.len() + 64);
    let mut last = 0;
    for c in t.rx.captures_iter(text) {
        let m = c.get(0).unwrap();
        out.push_str(&esc(&text[last..m.start()]));
        let low = c[1].to_lowercase();
        let (name, said) = &t.by_low[&low];
        let keep = if t.jargon.contains(&low) {
            said
        } else if t.after.contains_key(&low) {
            &low
        } else {
            name
        };
        out.push_str(KEEP_OPEN);
        out.push_str(&esc(keep));
        out.push_str("</span>");
        last = m.end();
    }
    out.push_str(&esc(&text[last..]));
    Some(out)
}

/// The form of a Korean particle that goes after `word`: 이/은/을 after a final consonant, else 가/는/를.
fn particle_for(word: &str, p: &str) -> &'static str {
    let closed = word.chars().last().is_some_and(|c| ('가'..='힣').contains(&c) && (c as u32 - 0xAC00) % 28 != 0);
    match (p, closed) {
        ("은" | "는", true) => "은",
        ("은" | "는", false) => "는",
        ("이" | "가", true) => "이",
        ("이" | "가", false) => "가",
        (_, true) => "을",
        (_, false) => "를",
    }
}

/// A translator's HTML answer to `protect`ed text, back to plain text: names stay as they were marked (`localise`
/// puts in the target language's names), game words kept in English get the target language's word.
pub fn unprotect(html: &str, target: &str) -> String {
    static KEPT: OnceLock<Regex> = OnceLock::new();
    static TAG: OnceLock<Regex> = OnceLock::new();
    let kept = KEPT.get_or_init(|| Regex::new(r"<span[^>]*>([^<]*)</span>(?:( ?)(은|는|이|가|을|를)(\s|$|[.,!?]))?").unwrap());
    let tag = TAG.get_or_init(|| Regex::new(r"</?span[^>]*>").unwrap());
    let swapped = match names_table(target) {
        Some(t) if !t.after.is_empty() => kept
            .replace_all(html, |c: &regex::Captures| {
                let w = &c[1];
                let Some(said) = t.after.get(&w.to_lowercase()) else { return c[0].to_string() };
                // the particle fits the English word the translator saw ("jg 가"): the Korean one's, joined (정글이)
                match c.get(3) {
                    Some(p) => format!("{said}{}{}", particle_for(said, p.as_str()), &c[4]),
                    None => said.clone(),
                }
            })
            .into_owned(),
        _ => html.to_string(),
    };
    let plain = tag.replace_all(&swapped, "");
    let mut s = plain
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&");
    // a space the markup left before a Korean particle ("Flash 없어" is fine, "Garen 은" is not)
    static PARTICLE: OnceLock<Regex> = OnceLock::new();
    let particle = PARTICLE.get_or_init(|| Regex::new(r"([A-Za-z]) (은|는|이|가|을|를|에게|한테|의|도)(\s|$|[.,!?])").unwrap());
    s = particle.replace_all(&s, "$1$2$3").into_owned();
    s
}
