//! Chat read with timestamps turned off: lines are told apart by their text and where they sit.
use ld_core::dedupe::{LineTracker, TrackedLine};

fn line(text: &str, y: f64) -> TrackedLine {
    TrackedLine { text: text.into(), ts: None, cls: "player".into(), score: 0.9, y: Some(y), info: None, uid: None, replaces: None }
}

#[test]
fn untimed_lines_scroll_and_show_once() {
    let mut t = LineTracker::new(&[], || 0.0);
    let a = "[All] Davy (Kayle): hola a todos";
    let b = "[Team] Vinny (Rell): vamos dragon";
    let c = "[Team] Vinny (Rell): ahora";
    let frames: Vec<Vec<TrackedLine>> = vec![
        vec![line(a, 100.0), line(b, 120.0)],
        vec![line(a, 100.0), line(b, 120.0)],
        vec![line(a, 100.0), line(b, 120.0)],
        vec![line(a, 80.0), line(b, 100.0), line(c, 120.0)],
        vec![line(a, 80.0), line(b, 100.0), line(c, 120.0)],
        vec![line(a, 80.0), line(b, 100.0), line(c, 120.0)],
        // the same words said again: a new line at the bottom
        vec![line(a, 60.0), line(b, 80.0), line(c, 100.0), line(c, 120.0)],
        vec![line(a, 60.0), line(b, 80.0), line(c, 100.0), line(c, 120.0)],
        vec![line(a, 60.0), line(b, 80.0), line(c, 100.0), line(c, 120.0)],
    ];
    let mut shown: Vec<String> = Vec::new();
    for f in &frames {
        for l in t.update(f) {
            if l.replaces.is_none() {
                shown.push(l.text);
            }
        }
    }
    assert_eq!(shown, vec![a.to_string(), b.to_string(), c.to_string(), c.to_string()], "{shown:?}");
}
