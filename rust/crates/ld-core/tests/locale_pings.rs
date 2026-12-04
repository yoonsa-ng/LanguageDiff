//! Spell pings as clients in other languages write them (wording from League's own string tables).
use ld_core::classify::{classify, LineInfo};

fn ping(line: &str) -> Option<(String, String)> {
    match classify(line, None) {
        LineInfo::PingSpell { champ, spell, .. } => Some((champ, spell)),
        _ => None,
    }
}

#[test]
fn pings_in_every_client_language() {
    let cases = [
        ("12:01 Faker (Ahri): Lux used Flash", "Lux", "Flash"),
        ("12:01 Faker (아리): 럭스 님이 점멸 사용", "Lux", "Flash"),
        ("12:01 Faker (아리): 가렌 님이 R - 데마시아의 정의 사용", "Garen", "R"),
        ("12:01 Faker (アーリ): ラックスがフラッシュを使用", "Lux", "Flash"),
        ("12:01 Faker (阿狸): 拉克丝已使用闪现", "Lux", "Flash"),
        ("12:01 Faker (阿璃): 拉克絲已使用閃現", "Lux", "Flash"),
        ("12:01 Faker (Ahri): Lux hat Blitz benutzt", "Lux", "Flash"),
        ("12:01 Faker (Ahri): Lux ha usado Destello.", "Lux", "Flash"),
        ("12:01 Faker (Ahri): Lux usó Ignición", "Lux", "Ignite"),
        ("12:01 Faker (Ahri): Lux a utilisé Saut éclair", "Lux", "Flash"),
        ("12:01 Faker (Ahri): Lux ha utilizzato Ustione", "Lux", "Ignite"),
        ("12:01 Faker (Ahri): Lux używa: Błysk", "Lux", "Flash"),
        ("12:01 Faker (Ahri): Lux usou Flash", "Lux", "Flash"),
        ("12:01 Faker (Ари): Люкс использует Скачок", "Lux", "Flash"),
        ("12:01 Faker (Ahri): Lux, Sıçra kullandı.", "Lux", "Flash"),
        ("12:01 Faker (Ahri): Lux đã sử dụng Tốc Biến", "Lux", "Flash"),
        ("12:01 Faker (Ahri): Miss Fortune usó R - Lluvia de balas", "Miss Fortune", "R"),
    ];
    let mut bad = Vec::new();
    for (line, champ, spell) in cases {
        let got = ping(line);
        if got.as_ref().map(|(c, s)| (c.as_str(), s.as_str())) != Some((champ, spell)) {
            bad.push(format!("{line} -> {got:?}"));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn chat_from_other_clients_is_still_chat() {
    assert!(matches!(classify("12:01 [All] Faker (아리): 안녕하세요", None), LineInfo::Player { .. }));
    assert!(ping("12:01 Faker (Ahri): gg wp").is_none());
}
