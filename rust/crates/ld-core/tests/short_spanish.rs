//! Short Spanish chat lines from a test game that were shown untranslated (taken for English).
use ld_core::langdetect::detect;

#[test]
fn short_spanish_lines() {
    for s in ["callate", "no cerebro", "sigue sup daie", "tu si habls r u"] {
        assert_eq!(detect(s).0, "es", "{s}");
    }
    for s in ["report afk adc", "cant win no adc", "ok"] {
        assert_eq!(detect(s).0, "en", "{s}");
    }
}

#[test]
fn champion_nicknames_spelled_out() {
    assert_eq!(ld_core::gamelex::expand_champ_short("mumu"), "Amumu");
    assert_eq!(ld_core::gamelex::expand_champ_short("y yi gank"), "y Master Yi gank");
    assert_eq!(ld_core::gamelex::expand_champ_short("report afk adc"), "report afk adc");
}

#[test]
fn no_brain() {
    let (got, _) = ld_core::prepare::prepare("no cerebro", "es");
    assert!(got.contains("sin cerebro"), "{got}");
}

#[test]
fn glued_yo_tengo_lag() {
    assert_eq!(detect("yotengo lag").0, "es");
    let (got, _) = ld_core::prepare::prepare("yotengo lag", "es");
    assert!(got.contains("yo tengo LAG"), "{got}");
}
