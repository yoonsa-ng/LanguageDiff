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
