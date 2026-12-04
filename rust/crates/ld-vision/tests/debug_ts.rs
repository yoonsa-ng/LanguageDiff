//! Opt-in: what OCR reads in the chat search box of given frames (name_<w>x<h>_....bgr).
use ld_vision::capture::Frame;
use ld_vision::detect::game_search_box;
use ld_vision::ocr::ocr_fragments;

#[test]
#[ignore]
fn debug_timestamps() {
    // LD_DEBUG_DIR=<dir> LD_DEBUG_ONLY=<name prefix>,<name prefix>
    let dir = std::env::var("LD_DEBUG_DIR").unwrap();
    let only: Vec<String> = std::env::var("LD_DEBUG_ONLY").unwrap().split(',').map(|s| s.to_string()).collect();
    let mut names: Vec<String> = std::fs::read_dir(&dir).unwrap().flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.ends_with(".bgr") && only.iter().any(|o| n.starts_with(o.as_str()))).collect();
    names.sort();
    for name in names {
        let p = std::path::Path::new(&dir).join(&name);
        let (w, h) = name.split('_').nth(1).unwrap().split_once('x').unwrap();
        let (w, h): (usize, usize) = (w.parse().unwrap(), h.parse().unwrap());
        let frame = Frame { width: w, height: h, bgr: std::fs::read(p).unwrap() };
        let (bx, by, bw, bh) = game_search_box((0, 0, w as i32, h as i32));
        let scale = ((1.5 * 1080.0 / h as f64) * 100.0).round() / 100.0;
        let sub = frame.crop(bx as usize, by as usize, bw as usize, bh as usize);
        let reg = sub.resize((sub.width as f64 * scale) as usize, (sub.height as f64 * scale) as usize, true);
        let frags = ocr_fragments(&reg, scale, Some(2), None, None).unwrap();
        println!("== {name} scale {scale} frags {}", frags.len());
        let all = std::env::var("LD_DEBUG_ALL").is_ok();
        let mut v: Vec<_> = frags.iter().filter(|f| all || f.text.chars().take(3).any(|c| c.is_ascii_digit())).collect();
        v.sort_by(|a, b| a.y.partial_cmp(&b.y).unwrap());
        for f in v {
            println!("  x={:.0} y={:.0} h={:.1} {:?}", f.x + bx as f64, f.y + by as f64, f.h, f.text.chars().take(60).collect::<String>());
        }
    }
}
