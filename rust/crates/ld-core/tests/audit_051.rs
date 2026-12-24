//! Problems found in the 0.5.1 audit (lines as they were read in real games, names changed).
use ld_core::classify::{classify, LineInfo};
use ld_core::timers::Timers;
use std::collections::HashMap;

#[test]
fn pings_with_an_unread_sender_are_not_chat() {
    match classify("02:39 [] (): 구ㄱ (KaiSa): Milio used Exhaustㅠ", None) {
        LineInfo::PingSpell { champ, spell, .. } => assert_eq!((champ.as_str(), spell.as_str()), ("Milio", "Exhaust")),
        other => panic!("{other:?}"),
    }
    for l in [
        "03:20 [] (): Mana |%",
        "11:29 [] (): 구] (Kai'Sa): Kraken Slayer Need 223 gold",
        "17:55 [ㄱ] (): Guinso's Rageblade - Can",
        "21:54 [] (): (Kai'Sa): R-8s.",
        "21:56 [] (): (KaiSa): R- 5s yx(Y(/Mㄴ을Cㄱ",
        "21:57 [] (): 구ㄱ (Kai'Sa): R - 4sn",
        "21:57 [] (): R -5s",
    ] {
        let got = classify(l, None);
        assert!(matches!(got, LineInfo::Ping), "{l}: {got:?}");
    }
}

#[test]
fn typed_chat_stays_chat() {
    for l in [
        "26:05 [ㄱ ]] (): i was tanking",
        "10:00 [Team] Ana (Lux): R - 5s wait for me",
        "10:01 [All] Ana (Lux): Milio used Exhaust lol",
        "10:02 [Team] Ana (Lux): need 300 gold then back",
    ] {
        let got = classify(l, None);
        assert!(matches!(got, LineInfo::Player { .. }), "{l}: {got:?}");
    }
}

#[test]
fn timers_survive_a_settings_change() {
    let new = |spells: Option<Vec<String>>| Timers::new(spells, HashMap::new(), 300.0, || 100.0);
    let mut t = new(None);
    assert!(t.start("Lux", "Flash", None, None, None));
    assert!(t.start("Lux", "Ignite", None, None, None));
    let mut after = new(None);
    after.carry_over(t);
    assert_eq!(after.view().len(), 2);
    // a spell turned off in the settings goes
    let mut only_flash = new(Some(vec!["Flash".to_string()]));
    only_flash.carry_over(after);
    let v = only_flash.view();
    assert_eq!(v.iter().map(|x| x.spell.as_str()).collect::<Vec<_>>(), ["Flash"]);
}
