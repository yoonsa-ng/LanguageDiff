//! Opt-in: finds the game clock in raw BGR frames of a whole game window.
//! LD_CLOCK=<w>x<h>:<file.bgr>[;...] cargo test --release -p ld-vision --test find_clock -- --ignored --nocapture
use ld_vision::capture::Frame;
use ld_vision::clock::{clock_fallback, clock_strip, find_clock};

#[test]
#[ignore]
fn find_clock_in_frames() {
    for item in std::env::var("LD_CLOCK").expect("LD_CLOCK").split(';') {
        let (size, path) = item.split_once(':').unwrap();
        let (w, h) = size.split_once('x').unwrap();
        let (w, h): (usize, usize) = (w.parse().unwrap(), h.parse().unwrap());
        let frame = Frame { width: w, height: h, bgr: std::fs::read(path).unwrap() };
        let gr = (0, 0, w as i32, h as i32);
        let (sx, sy, sw, sh) = clock_strip(gr);
        let strip = frame.crop(sx as usize, sy as usize, sw as usize, sh as usize);
        let t = std::time::Instant::now();
        let got = find_clock(&strip, sx, sy, h as i32, Some(2));
        println!("{w}x{h}: {:?} in {:?} (fallback {:?})", got, t.elapsed(), clock_fallback(gr));
    }
}
