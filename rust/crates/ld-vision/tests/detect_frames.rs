//! Opt-in: chat detection on whole-game-window frames. Each <name>_<w>x<h>_<anything>.bgr in LD_FRAMES_DIR is
//! searched in the usual chat area and, if that finds nothing, on the right side (printed as "anywhere").
//! LD_FRAMES_DIR=<dir> cargo test --release -p ld-vision --test detect_frames -- --ignored --nocapture
use ld_vision::capture::Frame;
use ld_vision::detect::{detect_chat, detect_chat_side};

#[test]
#[ignore]
fn detect_in_frames() {
    let dir = std::env::var("LD_FRAMES_DIR").expect("LD_FRAMES_DIR");
    let mut paths: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path())
        .filter(|p| p.extension().map(|x| x == "bgr").unwrap_or(false)).collect();
    paths.sort();
    for p in paths {
        let name = p.file_name().unwrap().to_string_lossy().to_string();
        let (w, h) = name.split('_').nth(1).unwrap().split_once('x').unwrap();
        let (w, h): (usize, usize) = (w.parse().unwrap(), h.parse().unwrap());
        let frame = Frame { width: w, height: h, bgr: std::fs::read(&p).unwrap() };
        let gr = (0, 0, w as i32, h as i32);
        let t = std::time::Instant::now();
        let usual = detect_chat(&frame, None, Some(2), None, Some(gr), true);
        let anywhere = if usual.is_none() {
            detect_chat_side(&frame, None, Some(2), None, Some(gr), false, true)
        } else {
            None
        };
        let fmt = |r: &Option<ld_vision::detect::ChatRegion>| r.as_ref().map(|r| format!(
            "x={:.2} top={:.2} bottom={:.2} pitch={:.1} guessed={}",
            r.x as f64 / w as f64, r.top as f64 / h as f64, r.bottom as f64 / h as f64, r.pitch, r.guessed));
        println!("{name} usual={:?} anywhere={:?} in {:?}", fmt(&usual), fmt(&anywhere), t.elapsed());
    }
}
