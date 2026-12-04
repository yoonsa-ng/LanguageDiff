//! Opt-in: finds the chat in each <name>_<w>x<h>_<anything>.bgr in LD_FRAMES_DIR (whole game window) and reads it,
//! printing each line with its type. LD_ONLY=<prefix>,<prefix> limits the files.
use ld_core::classify::Roster;
use ld_vision::capture::Frame;
use ld_vision::detect::detect_chat;
use ld_vision::ocr::chat_scale;
use ld_vision::pipeline::read_crop_rows;

#[test]
#[ignore]
fn read_frames() {
    let dir = std::env::var("LD_FRAMES_DIR").expect("LD_FRAMES_DIR");
    let only: Vec<String> = std::env::var("LD_ONLY").map(|s| s.split(',').map(|x| x.to_string()).collect()).unwrap_or_default();
    let mut names: Vec<String> = std::fs::read_dir(&dir).unwrap().flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.ends_with(".bgr") && (only.is_empty() || only.iter().any(|o| n.starts_with(o.as_str())))).collect();
    names.sort();
    for name in names {
        let (w, h) = name.split('_').nth(1).unwrap().split_once('x').unwrap();
        let (w, h): (usize, usize) = (w.parse().unwrap(), h.parse().unwrap());
        let frame = Frame { width: w, height: h, bgr: std::fs::read(std::path::Path::new(&dir).join(&name)).unwrap() };
        let Some(reg) = detect_chat(&frame, None, Some(2), None, Some((0, 0, w as i32, h as i32)), true) else {
            println!("== {name}: no chat found");
            continue;
        };
        println!("== {name}: x={} top={} bottom={} pitch={:.1} no_stamps={} guessed={}", reg.x, reg.top, reg.bottom, reg.pitch, reg.no_stamps, reg.guessed);
        let (x, y, cw, ch) = reg.rect(8);
        let crop = frame.crop(x, y, cw, ch);
        let mut roster = Roster::new(2);
        for l in read_crop_rows(&crop, &reg, x as i32, y as i32, chat_scale(reg.pitch), Some(2), Some(&mut roster)) {
            println!("   {:<10} {:?}", l.info.cls_str(), l.text.chars().take(90).collect::<String>());
        }
    }
}
