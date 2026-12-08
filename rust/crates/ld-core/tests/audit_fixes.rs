//! Fixes from the code audit of 0.4.0: each test is a case that went wrong before.

use ld_core::bugreport::{bare_url, clean_config};
use ld_core::config::{load_from, save_to, update_saved};
use ld_core::dedupe::LineTracker;
use ld_core::gamelex::general;
use ld_core::langdetect::detect;
use ld_core::prepare::{ko_normalise, normalise};
use ld_core::timers::cooldown_of;
use serde_json::json;

#[test]
fn a_bare_timestamp_has_no_message() {
    // "00:36 " is six characters: reading the seventh crashed the engine
    assert_eq!(LineTracker::body("00:36 "), "");
    assert_eq!(LineTracker::body("00:36 hi"), "hi");
}

#[test]
fn a_misread_champion_or_spell_has_no_cooldown() {
    assert_eq!(cooldown_of("Notachampion", "R", None, None, None), 0.0);
    assert_eq!(cooldown_of("Ahri", "Flaash", None, None, None), 0.0);
    assert!(cooldown_of("Ahri", "Flash", None, None, None) > 0.0);
}

#[test]
fn saving_one_part_keeps_the_rest() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    save_to(&json!({"translation": {"google_api_key": "k"}, "overlay": {"x": 1}}), &path).unwrap();
    // the overlay was dragged: only its place changes, the key the settings window saved stays
    update_saved(&path, |c| c["overlay"]["x"] = json!(500)).unwrap();
    let c = load_from(&path);
    assert_eq!(c["overlay"]["x"], json!(500));
    assert_eq!(c["translation"]["google_api_key"], json!("k"));
}

#[test]
fn report_settings_lose_keys_in_addresses_and_lists() {
    assert_eq!(bare_url("https://me:pw@proxy.example/v1?api_key=S#x"), "https://proxy.example/v1");
    assert_eq!(bare_url("http://127.0.0.1:1234/v1"), "http://127.0.0.1:1234/v1");
    let c = clean_config(&json!({"t": {"ai_base_url": "https://p.example/v1?key=S", "list": [{"api_key": "S"}]}}));
    let text = c.to_string();
    assert!(!text.contains('S'), "{text}");
}

#[test]
fn english_lines_stay_english() {
    for line in ["nt team", "duo bot", "join vc", "better jungler", "bro"] {
        assert_eq!(detect(line).0, "en", "{line}");
    }
    assert_ne!(detect("¯\\_(ツ)_/¯ ok").0, "ja");
    // Portuguese with "vc" still is
    assert_eq!(detect("vc é muito ruim").0, "pt");
}

#[test]
fn short_forms_need_a_whole_word() {
    // "g" (gg) inside words with accented or other letters
    assert_eq!(general("gánale", "es"), "gánale");
    assert_eq!(general("głupi", "pl"), "głupi");
    assert!(!general("this mf is trolling", "en").contains("Miss Fortune"));
}

#[test]
fn spanish_i_saw_is_not_vi() {
    assert!(normalise("no lo vi").ends_with("vi"), "{}", normalise("no lo vi"));
}

#[test]
fn korean_words_that_start_with_a_game_word_stay() {
    for w in ["궁금해", "용서해줘", "핑계"] {
        let (out, _) = ko_normalise(w);
        assert_eq!(out, w, "{w}");
    }
    // the game words themselves still are
    assert!(ko_normalise("궁 없음").0.contains("ult"));
}

#[test]
fn tft_chat_lines_have_no_champion() {
    use ld_core::classify::{canon, classify, LineInfo};
    match classify(&canon("12:04 [All] Kestrel: hola a todos"), None) {
        LineInfo::Player { name, champ, msg, scope, .. } => {
            assert_eq!((name.as_str(), champ.as_str(), msg.as_str()), ("Kestrel", "", "hola a todos"));
            assert_eq!(scope.as_deref(), Some("All"));
        }
        other => panic!("{other:?}"),
    }
    // League lines are as before
    assert!(matches!(classify(&canon("12:04 [All] Kestrel (Ahri): hola"), None), LineInfo::Player { champ, .. } if champ == "Ahri"));
    // no tag or no time: not chat
    assert!(!matches!(classify(&canon("Kestrel: hola"), None), LineInfo::Player { .. }));
    assert!(!matches!(classify(&canon("[All] Kestrel: hola"), None), LineInfo::Player { .. }));
}

#[test]
fn tft_line_with_brackets_in_the_message() {
    use ld_core::classify::classify;
    for (line, msg) in [
        ("20:06 [All] Brugito: (test) hi", "(test) hi"),
        ("20:06 [All] Brugito: (Ahri) is strong", "(Ahri) is strong"),
        ("20:06 [All] Brugito: lol (jk)", "lol (jk)"),
    ] {
        let c = ld_core::classify::canon(line);
        let info = classify(&c, None);
        assert_eq!(info.cls_str(), "player", "{line} -> {c}");
        assert!(c.ends_with(msg), "{line} -> {c}");
    }
}

#[test]
fn league_line_missing_its_colon_is_still_fixed() {
    let c = ld_core::classify::canon("12:34 [All] Faker (Ahri) gg wp");
    assert_eq!(ld_core::classify::classify(&c, None).cls_str(), "player", "{c}");
    assert!(c.contains("(Ahri): gg wp"), "{c}");
}

#[test]
fn u_vc_is_english_and_band_is_not_cut() {
    assert_ne!(ld_core::langdetect::detect("u vc?").0, "pt");
    assert_eq!(ld_core::langdetect::detect("vc é bom").0, "pt");
    let (out, _) = ld_core::prepare::ko_normalise("밴드");
    assert!(!out.contains(' '), "{out}");
}
