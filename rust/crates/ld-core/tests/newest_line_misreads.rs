//! The newest chat line is often read with a garbled timestamp or without the colon after the
//! champion. These still count as chat on the first read, so the line is not held back.
use ld_core::classify::{canon, classify};

fn cls(raw: &str) -> (String, Option<String>) {
    let info = classify(&canon(raw), None);
    (info.cls_str().to_string(), info.msg().map(|s| s.to_string()))
}

#[test]
fn garbled_timestamp_before_tag() {
    for raw in [
        "0038 [] kelCa98 (0μ): yo soy peruviana",
        "00°50 [팀] keICa98 (아무무): 안녕하세요",
        "00°54[팀] keICa98 (아무무): 저는 김치맨입니다",
        "'00:50 [팀]kelCa98 (아무무): 안녕하세요",
        "09-29 [팀] ke|Ca98 (아무무): 재미없나요",
    ] {
        assert_eq!(cls(raw).0, "player", "{raw}");
    }
}

#[test]
fn missing_colon_after_champ_with_tag() {
    let (c, m) = cls("00:58 [팀] kelCa98 (아무무) 김치를 아주 좋아하죠");
    assert_eq!(c, "player");
    assert_eq!(m.as_deref(), Some("김치를 아주 좋아하죠"));
    assert_eq!(cls("00:23 [] kelCa98 (0) hablas espanol?").0, "player");
}

#[test]
fn numbers_in_messages_are_not_timestamps() {
    // no tag after the digits: not a timestamp
    assert_ne!(cls("1230 gold left").0, "player");
}

#[test]
fn next_line_read_into_this_one_is_cut() {
    let (c, m) = cls("24:10 [팀] One on 00 (트리스타나): yotengo lag 24:14아군의항복투표가3/1표로부결됐습니다Y");
    assert_eq!(c, "player");
    assert_eq!(m.as_deref(), Some("yotengo lag"));
    let (_, m) = cls("24:10 [Team] Ahri (Ahri): zed flash 24:14");
    assert_eq!(m.as_deref(), Some("zed flash 24:14"));
}

#[test]
fn korean_champion_read_as_letters() {
    for raw in ["24:10 [] One on 00 (EELF): yo tengo lag", "24:10 [E!] One on 00 (EJEFLF): yo tengo lag"] {
        let (c, m) = cls(raw);
        assert_eq!(c, "player", "{raw}");
        assert_eq!(m.as_deref(), Some("yo tengo lag"));
    }
}
