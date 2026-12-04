//! Korean shorthand as the screen reader misreads it (seen in a test game).
use ld_core::prepare::prepare;

#[test]
fn misread_shorthand_is_repaired() {
    for (read, want) in [
        ("응즈7츠o", "jungle diff"),
        ("응 즈7츠o", "jungle diff"),
        ("미드 갱감 ㄱ드", "wait"),
        ("바론7", "let's go"),
        ("바론ㄱ", "let's go"),
    ] {
        let (got, _) = prepare(read, "ko");
        assert!(got.contains(want), "{read} -> {got}");
    }
}

#[test]
fn craving_read_as_paeng() {
    for read in ["님들이 너무 못해서 술이 팽기는군요", "줄이 팽기는군요", "술이 맹기는군요"] {
        let (got, _) = prepare(read, "ko");
        assert!(got.contains("술이 땡기는군요"), "{read} -> {got}");
    }
}
