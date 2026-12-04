//! Opt-in: finds the game clock in raw BGR frames of a whole game window.
//! LD_CLOCK=<w>x<h>:<file.bgr>[;...] cargo test --release -p ld-vision --test find_clock -- --ignored --nocapture
use ld_vision::capture::Frame;
use ld_vision::clock::{clock_fallback, clock_strip, find_clock};

#[test]
#[ignore]
fn find_clock_in_frames() {
    // LD_CLOCK_DIR: every <name>_<w>x<h>_<anything>.bgr in that folder
    let items: Vec<(String, String)> = match std::env::var("LD_CLOCK_DIR") {
        Ok(dir) => {
            let mut v: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().map(|x| x == "bgr").unwrap_or(false)).map(|p| {
                let name = p.file_name().unwrap().to_string_lossy().to_string();
                (name.split('_').nth(1).unwrap().to_string(), p.to_string_lossy().to_string())
            }).collect();
            v.sort();
            v
        }
        Err(_) => std::env::var("LD_CLOCK").expect("LD_CLOCK").split(';').map(|i| {
            let (a, b) = i.split_once(':').unwrap();
            (a.to_string(), b.to_string())
        }).collect(),
    };
    for (size, path) in &items {
        let (size, path) = (size.as_str(), path.as_str());
        let (w, h) = size.split_once('x').unwrap();
        let (w, h): (usize, usize) = (w.parse().unwrap(), h.parse().unwrap());
        let frame = Frame { width: w, height: h, bgr: std::fs::read(path).unwrap() };
        let gr = (0, 0, w as i32, h as i32);
        let (sx, sy, sw, sh) = clock_strip(gr);
        let strip = frame.crop(sx as usize, sy as usize, sw as usize, sh as usize);
        let t = std::time::Instant::now();
        let got = find_clock(&strip, sx, sy, h as i32, Some(2));
        println!("{} {w}x{h}: {:?} in {:?} (fallback {:?})", std::path::Path::new(path).file_name().unwrap().to_string_lossy(), got, t.elapsed(), clock_fallback(gr));
    }
}
