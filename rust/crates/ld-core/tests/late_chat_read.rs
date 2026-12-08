//! A line first read badly (not recognised as chat), then read well: it still shows.
use ld_core::classify::classify;
use ld_core::dedupe::{LineTracker, TrackedLine};

fn line(text: &str) -> TrackedLine {
    let info = classify(text, None);
    TrackedLine { text: text.into(), ts: Some(text[..5].into()), cls: info.cls_str().into(), score: 0.9, y: Some(100.0), info: Some(info), uid: None, replaces: None }
}

#[test]
fn bad_reads_then_a_good_one() {
    let bad = "00:51 [] kelCa98 (g)E puta rata.";
    let good = "00:51 [팀] kelCa98 (): puta rata";
    assert_eq!(line(bad).cls, "other");
    assert_eq!(line(good).cls, "player");
    let mut t = LineTracker::new(&["player"], || 0.0);
    let mut shown = Vec::new();
    for f in [bad, bad, bad, good, good] {
        for l in t.update(&[line(f)]) {
            if l.cls == "player" {
                shown.push(l.text);
            }
        }
    }
    assert_eq!(shown, vec![good.to_string()]);
}

#[test]
fn glued_letters_do_not_replace_a_korean_line() {
    let good = "00:36 [팀] keCa98 (초가스): 재미있네요";
    let junk = "00:36 [팀] keCa98 (초가스): 재미있네요Tuno";
    let mut t = LineTracker::new(&["player"], || 0.0);
    let mut shown = Vec::new();
    for f in [good, junk, junk, junk] {
        for l in t.update(&[line(f)]) {
            shown.push(l.text);
        }
    }
    assert_eq!(shown, vec![good.to_string()]);
}

#[test]
fn trailing_marks_do_not_replace_a_line() {
    let good = "08:20 [Team] Kyroke (Orianna): mumu";
    let junk = "08:20 [Team] Kyroke (Orianna): mumu -i..--";
    let mut t = LineTracker::new(&["player"], || 0.0);
    let mut shown = Vec::new();
    for f in [good, junk, junk, junk] {
        for l in t.update(&[line(f)]) {
            shown.push(l.text);
        }
    }
    assert_eq!(shown, vec![good.to_string()]);
}

#[test]
fn background_read_as_text_does_not_replace_a_line() {
    // ":V" over snowy ground: first read "V", then "V——— / T7" (seen in a game, 2026-12-06)
    let good = "24:11 [All] BroderFail (Trundle): V";
    let junk = "24:11 [All] BroderFail (Trundle): V——— / T7";
    let mut t = LineTracker::new(&["player"], || 0.0);
    let mut shown = Vec::new();
    for f in [good, junk, junk, junk] {
        for l in t.update(&[line(f)]) {
            shown.push(l.text);
        }
    }
    assert_eq!(shown, vec![good.to_string()]);
}

#[test]
fn a_real_longer_read_still_replaces() {
    let short = "24:11 [All] BroderFail (Trundle): gg";
    let long = "24:11 [All] BroderFail (Trundle): gg wp ez game";
    let mut t = LineTracker::new(&["player"], || 0.0);
    let mut shown = Vec::new();
    for f in [short, long, long] {
        for l in t.update(&[line(f)]) {
            shown.push(l.text);
        }
    }
    assert_eq!(shown.last().map(String::as_str), Some(long));
}

#[test]
fn fading_tft_chat_does_not_replace_a_line() {
    // TFT's chat fading out, read as loose Korean letters (seen in a game, 2026-12-07)
    let good = "20:06 [All] Brugito: this is confusing";
    let junk = "20:06 [All] Brugito: this is confusing ㄱㅅㅈㅈ ㄳ ㄱㄱ스 ㅇ ㄱ";
    let mut t = LineTracker::new(&["player"], || 0.0);
    let mut shown = Vec::new();
    for f in [good, junk, junk, junk] {
        for l in t.update(&[line(f)]) {
            shown.push(l.text);
        }
    }
    assert_eq!(shown, vec![good.to_string()]);
}

#[test]
fn laughing_after_a_line_still_replaces() {
    let short = "20:06 [All] Brugito: this is confusing";
    let long = "20:06 [All] Brugito: this is confusing lol ㅋㅋㅋㅋ";
    let mut t = LineTracker::new(&["player"], || 0.0);
    let mut shown = Vec::new();
    for f in [short, long, long] {
        for l in t.update(&[line(f)]) {
            shown.push(l.text);
        }
    }
    assert_eq!(shown.last().map(String::as_str), Some(long));
}
