//! Terms several AI judges agreed the translation services got wrong (2026-12-06): the app fixes them first.
use ld_core::prepare::prepare;

fn prep(text: &str, lang: &str) -> String {
    prepare(text, lang).0
}

#[test]
fn spanish_terms() {
    assert!(prep("no tiene cota de espina", "es").contains("Thornmail"));
    assert!(prep("que mamera gente asi", "es").contains("pain in the ass"));
    assert!(prep("lo estan hackeando wacho", "es").contains("dude"));
    assert!(prep("empezo con e la kcata", "es").contains("Katarina"));
    assert!(prep("q pdo", "es").contains("pedo"));
}

#[test]
fn chinese_and_korean_terms() {
    assert!(prep("趕緊投阿", "zh-TW").contains("let's surrender"));
    assert!(prep("下去囉笨馬渣zzz", "zh-TW").contains("Malzahar"));
    assert!(prep("바론득", "ko").contains("got Baron"));
}

#[test]
fn spanish_spell_names() {
    // an article and one game name is just the name
    assert_eq!(prep("el ignite", "es"), "Ignite");
    assert_eq!(prep("la flash", "es"), "Flash");
    assert_eq!(prep("sin ignite", "es"), "sin Ignite");
    assert!(prep("tiene exhaust", "es").contains("Exhaust"));
    assert_eq!(prep("el jungla es malo", "es"), "el jungle es malo");
}

#[test]
fn spanish_seen_in_a_game() {
    assert!(prep("incarreables", "es").contains("uncarryable"));
    assert!(prep("q incarreables alv", "es").contains("uncarryable"));
    assert!(prep("nole puse el ignite", "es").contains("no le puse el Ignite"));
    use ld_core::prepare::lone_buenas;
    assert_eq!(lone_buenas("buenas", Some(30)), Some("hola"));
    assert_eq!(lone_buenas("Buenas!", None), Some("hola")); // lobby
    assert_eq!(lone_buenas("buenas", Some(591)), Some("buena")); // 09:51: "nice ones"
    assert_eq!(lone_buenas("buenas jugadas", Some(591)), None);
    assert_eq!(ld_core::langdetect::detect("incarreables").0, "es");
    assert!(prep("voy top", "es").contains("I'm going top"));
}

#[test]
fn english_chat_short_forms() {
    use ld_core::prepare::prepare;
    assert_eq!(prepare("dw", "en").0, "don't worry");
    assert_eq!(prepare("dw we got this", "en").0, "don't worry we got this");
    assert_eq!(prepare("idk ty", "en").0, "I don't know thank you");
    // inside a word it stays
    assert_eq!(prepare("dwarf", "en").0, "dwarf");
}

#[test]
fn english_build_words() {
    use ld_core::prepare::prepare;
    assert_eq!(prepare("im going ad", "en").0, "im going attack damage");
    assert_eq!(prepare("going AP", "en").0, "going ability power");
    assert_eq!(prepare("ad carry", "en").0, "ADC");
    assert_eq!(prepare("adc", "en").0, "adc");
}

#[test]
fn worth_in_korean() {
    use ld_core::gamelex::whole_in;
    assert_eq!(whole_in("worth", "ko"), Some("이득"));
    assert_eq!(whole_in("Worth it!", "ko"), Some("이득"));
    assert_eq!(whole_in("so worth", "ko"), Some("개이득"));
    assert_eq!(whole_in("sooo worth it", "ko"), Some("개이득"));
    // only the whole line, and only into Korean
    assert_eq!(whole_in("not worth it", "ko"), None);
    assert_eq!(whole_in("worth", "es"), None);
}

#[test]
fn whole_lines_from_a_na_game_in_korean() {
    use ld_core::gamelex::whole_in;
    use ld_core::prepare::prepare;
    assert_eq!(whole_in("worth———?", "ko"), Some("이득"));
    assert_eq!(whole_in("worrth", "ko"), Some("이득"));
    assert_eq!(whole_in("go dragon", "ko"), Some("용 가자"));
    assert_eq!(whole_in("sup diff", "ko"), Some("서폿 차이"));
    assert_eq!(whole_in("what do you want", "ko"), None);
    assert_eq!(prepare("sup diff", "en").0, "support diff");
    assert_eq!(prepare("conq daren is good", "en").0, "Conqueror Garen is good");
}

#[test]
fn champion_typos_are_not_recap_phrases() {
    // "daren" (Garen) showed up as a phrase to learn
    assert!(ld_core::gamelex::general_map().contains_key("daren"));
    assert_eq!(ld_core::prepare::prepare("hes mad", "en").0, "hes angry");
}

#[test]
fn feeding_someone_in_korean() {
    use ld_core::gamelex::whole_in;
    assert_eq!(whole_in("why did you feed hjim", "ko"), Some("왜 이리 키웠어"));
    assert_eq!(whole_in("why u keep feeding her?", "ko"), Some("왜 이리 키웠어"));
    assert_eq!(whole_in("stop feeding", "ko"), Some("그만 좀 키워"));
    assert_eq!(whole_in("dont feed him", "ko"), Some("키워주지 마"));
    assert_eq!(whole_in("hes so fed", "ko"), Some("걔 엄청 컸어"));
    // longer lines go to the translator (with 피딩 put in)
    assert_eq!(whole_in("im sure i wanted to feed him", "ko"), None);
}

/// LD_BOOK=<phrasebook.json>: a phrase book with one game of friendly Spanish chat, for the README's recap picture.
#[test]
#[ignore]
fn readme_phrase_book() {
    let book = ld_core::phrases::PhraseBook::open(std::path::PathBuf::from(std::env::var("LD_BOOK").unwrap()));
    let lines = [
        ("vamos al dragon", "let's go to dragon"),
        ("vamos al dragon ya", "let's go to dragon now"),
        ("cuidado mid, no hay vision", "careful mid, there's no vision"),
        ("buena jugada", "good play"),
        ("buena jugada equipo", "good play team"),
        ("no tengo flash", "I don't have Flash"),
        ("ayuda bot por favor", "help bot please"),
        ("cuidado con el jungla", "watch out for the jungler"),
        ("bien jugado", "well played"),
        ("que buena partida", "what a good game"),
    ];
    for (o, s) in lines {
        book.add(o, s, "es", true);
    }
    let r = book.finish(None::<fn(&str, &str) -> Option<String>>, None);
    println!("{:?}", r.map(|r| r.cards.iter().map(|c| format!("{} = {}", c.term, c.meaning)).collect::<Vec<_>>()));
}

#[test]
fn words_the_dictionary_does_not_know_are_not_recap_phrases() {
    fn check(w: &str, _lang: &str) -> Option<bool> {
        Some(!matches!(w, "herro" | "wasnt"))
    }
    ld_core::phrases::set_word_check(check);
    let dir = std::env::temp_dir().join(format!("ld_book_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let book = ld_core::phrases::PhraseBook::open(dir.join("phrasebook.json"));
    book.add("herro there", "hello there", "en", true);
    book.add("it wasnt me, honestly", "not me", "en", true);
    let r = book.finish(None::<fn(&str, &str) -> Option<String>>, None);
    let terms: Vec<String> = r.map(|r| r.cards.into_iter().map(|c| c.term).collect()).unwrap_or_default();
    assert!(!terms.iter().any(|t| t == "herro" || t == "wasnt"), "{terms:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn spanish_league_slang_gets_explained_cards() {
    let dir = std::env::temp_dir().join(format!("ld_book_es_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let book = ld_core::phrases::PhraseBook::open(dir.join("phrasebook.json"));
    book.add("son incarreables", "they are uncarryable", "es", true);
    book.add("el jungla esta feedeando", "the jungler is feeding", "es", true);
    book.add("me gankearon otra vez", "they ganked me again", "es", true);
    let r = book.finish(None::<fn(&str, &str) -> Option<String>>, None).unwrap();
    for t in ["incarreable", "jungla", "feedear", "gankear"] {
        let c = r.cards.iter().find(|c| c.term == t).unwrap_or_else(|| panic!("no card for {t}"));
        assert!(!c.literal.is_empty() && !c.meaning.is_empty(), "{t} has no explanation");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn lines_from_the_second_na_game() {
    use ld_core::gamelex::whole_in;
    use ld_core::prepare::prepare;
    assert_eq!(whole_in("supp gap", "ko"), Some("서폿 차이"));
    assert_eq!(whole_in("jungle gap", "ko"), Some("정글 차이"));
    assert_eq!(whole_in("ez", "ko"), Some("쉽네"));
    assert_eq!(prepare("why go top?", "en").0, "why go top lane?");
    assert_eq!(prepare("free drag?", "en").0, "free dragon?");
}
