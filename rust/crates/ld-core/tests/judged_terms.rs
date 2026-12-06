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
