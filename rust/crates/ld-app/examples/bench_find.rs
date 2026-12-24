//! Opt-in: what looking for the chat in a 4K game costs (the usual side, and the right side).
//! LD_CLIP=<video> [LD_START LD_SECS LD_SCRIPTS] cargo run --release -p ld-app --example bench_find
use ld_vision::capture::Frame;
use std::io::Read;
use std::process::{Command, Stdio};
#[path = "common/mod.rs"]
#[allow(dead_code)]
mod common;
use common::{cpu_ms, env};

fn main() {
    let (clip, start, secs) = (env("LD_CLIP", ""), env("LD_START", "0"), env("LD_SECS", "30"));
    let scripts: Vec<String> = env("LD_SCRIPTS", "korean").split(',').map(String::from).collect();
    ld_vision::ocr::set_scripts(&scripts);
    let (w, h) = (3840usize, 2160usize);
    let mut child = Command::new("ffmpeg")
        .args(["-threads", "2", "-ss", &start, "-t", &secs, "-i", &clip, "-vf", "fps=1/7,scale=3840:2160", "-f", "rawvideo", "-pix_fmt", "bgr24", "-loglevel", "error", "-"])
        .stdout(Stdio::piped()).spawn().expect("ffmpeg");
    let mut out = child.stdout.take().unwrap();
    let mut buf = vec![0u8; w * h * 3];
    let gr = (0, 0, w as i32, h as i32);
    let mut t = 0.0;
    while out.read_exact(&mut buf).is_ok() {
        let f = Frame { width: w, height: h, bgr: std::mem::take(&mut buf) };
        for right in [false, true] {
            let b = if right { ld_vision::detect::game_search_box_right(gr) } else { ld_vision::detect::game_search_box(gr) };
            let area = f.crop(b.0 as usize, b.1 as usize, b.2 as usize, b.3 as usize);
            let all: Vec<f64> = (0..).map(|i| 14.0 * 1.13_f64.powi(i)).take_while(|p| *p < 52.0).collect();
            let (c0, w0) = (cpu_ms(), std::time::Instant::now());
            let a = ld_vision::detect::maybe_chat(&area, &[22.2], Some(2));
            let (c1, w1) = (cpu_ms(), w0.elapsed().as_millis());
            let m = ld_vision::detect::maybe_chat(&area, &all, Some(2));
            println!("{t} right={right} quick one pitch: {a} cpu {:.0} wall {w1}; all: {m} cpu {:.0} wall {}", c1 - c0, cpu_ms() - c1, w0.elapsed().as_millis() - w1);
            let (c0, w0) = (cpu_ms(), std::time::Instant::now());
            let r = ld_vision::detect::detect_chat_side(&f, None, Some(2), None, Some(gr), false, right);
            println!("{t} right={right} cpu {:.0} ms wall {} ms {:?}", cpu_ms() - c0, w0.elapsed().as_millis(), r.map(|r| (r.x, r.top, r.bottom, r.pitch)));
        }
        buf = f.bgr;
        t += 7.0;
    }
}
