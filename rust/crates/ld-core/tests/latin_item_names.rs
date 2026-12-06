//! Spanish and Portuguese chat names items and summoner spells in the game's own words; the app puts in the
//! English name before translating ("Báculo del Vacío" came back as "Staff of the Void").
use ld_core::prepare::prepare;

#[test]
fn spanish_items_and_spells() {
    for (line, want) in [
        ("Báculo del Vacío", "Void Staff"),
        ("no tiene cota de espinas", "Thornmail"),
        ("compra baculo del vacio ya", "Void Staff"),
        ("Urgot usó Ignición", "Ignite"),
        ("Espera a Teleportación Desatada", "Unleashed Teleport"),
    ] {
        let (got, _) = prepare(line, "es");
        assert!(got.contains(want), "{line} -> {got}");
    }
    // everyday words that are also game names stay as they are
    let (got, _) = prepare("prende la camara", "es");
    assert!(!got.contains("Ignite"), "{got}");
}

#[test]
fn portuguese_items() {
    let (got, _) = prepare("faz mata-cráquens", "pt");
    assert!(got.contains("Kraken Slayer"), "{got}");
}

#[test]
fn name_hints_for_ai() {
    use ld_core::gamelex::name_hints;
    assert_eq!(name_hints("物理防禦146", "zh"), vec![("物理防禦".to_string(), "Armor".to_string())]);
    let h = name_hints("compra baculo del vacio ya", "es");
    assert_eq!(h, vec![("baculo del vacio".to_string(), "Void Staff".to_string())]);
    assert!(name_hints("hola que tal", "es").is_empty());
}
