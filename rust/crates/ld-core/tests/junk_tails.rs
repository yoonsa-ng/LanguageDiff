//! Noise read past the end of a Spanish line on a Korean client, as loose Korean letters and quotes.
use ld_core::classify::strip_junk_tail;

#[test]
fn junk_letter_tails_dropped() {
    assert_eq!(strip_junk_tail("tu flamer y hablas mucho‘ㄱ“ㄱㅎ“흐ㄱㅈㄱ"), "tu flamer y hablas mucho");
    assert_eq!(strip_junk_tail("tu basura much ㅂ>ㅎ -ㄱ“ㄹ ㄳ ‘"), "tu basura much");
    assert_eq!(strip_junk_tail("wTFㄱㄱㅅㄱ"), "wTF");
}

#[test]
fn real_endings_kept() {
    for s in ["jaja ㅋㅋㅋ", "gg ㅠㅠ", "lol ㅋㅋ ㅎㅎ!!", "y yi?", "report adc", "정글 차이 jg diff", "mid 갱 ㄱㄱ",
              "안녕하세요", "ok ^^", "bot 와드 좀", "ggㅋㅋㅋ", "go ㄱㄱ", "drag ㄱㄱㄱ"] {
        assert_eq!(strip_junk_tail(s), s, "{s}");
    }
}
