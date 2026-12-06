//! Faces typed in chat (":V", ":D") keep their colon; a stray mark read after the name is still dropped.
use ld_core::classify::{classify, strip_stray};

fn msg(line: &str) -> String {
    match classify(line, None) {
        ld_core::classify::LineInfo::Player { msg, .. } => msg,
        other => panic!("not a player line: {other:?}"),
    }
}

#[test]
fn faces_keep_their_colon() {
    for face in [":V", ":v", ":D", ":c", ":3", ":P", ":)", ";)", ":'v", ":(", ":v xd"] {
        assert_eq!(msg(&format!("24:11 [All] BroderFail (Trundle): {face}")), face);
    }
}

#[test]
fn stray_marks_still_go() {
    assert_eq!(strip_stray(": hola"), "hola");
    assert_eq!(strip_stray(":hola"), "hola");
    assert_eq!(strip_stray("| gg"), "gg");
    assert_eq!(strip_stray(". vamos"), "vamos");
}
