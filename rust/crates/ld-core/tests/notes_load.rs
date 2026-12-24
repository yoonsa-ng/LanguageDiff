//! Notes are made ready one language at a time.
use ld_core::phrases::load_notes;

#[test]
fn every_language_loads_and_finds_its_own_words() {
    for lang in ["en", "es", "pt", "fr", "de", "it", "pl", "tr", "vi", "ru", "ko", "zh", "ja"] {
        let notes = load_notes(lang);
        for n in notes.iter().filter(|n| n.entry.auto) {
            assert_eq!(n.find_in(&n.entry.term), Some((0, n.entry.term.len())), "{lang}: {}", n.entry.term);
        }
        println!("{lang}: {} notes", notes.len());
    }
    let ko = load_notes("ko");
    assert!(ko.len() > 100);
    let hit = ko.iter().filter(|n| n.find_in("아 정글 갱좀").is_some()).count();
    assert!(hit > 0);
    assert!(load_notes("xx").is_empty() && load_notes("_about").is_empty());
}
