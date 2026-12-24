//! Opt-in: what reading a game's chat costs, on a recorded clip fed at 2 pictures a second (no waiting).
//! LD_CLIP=<video> [LD_START=0 LD_SECS=60 LD_MODE=old|new LD_SCRIPTS=korean,cjk LD_V=1] cargo run --release -p ld-app --example bench_read
//! `old` is how 0.5.1 read (every line again on every change), kept here to compare with.
use ld_core::classify::Roster;
use ld_core::dedupe::{LineTracker, TrackedLine};
use ld_vision::capture::Frame;
use ld_vision::detect::{detect_chat_side, ChatRegion};
use ld_vision::reader::ChatReader;
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
#[path = "common/mod.rs"]
mod common;
use common::{cpu_ms, env, Old};

fn main() {
    let clip = env("LD_CLIP", "");
    let (start, secs) = (env("LD_START", "0"), env("LD_SECS", "60"));
    let new = env("LD_MODE", "new") == "new";
    let verbose = std::env::var_os("LD_V").is_some();
    let scripts: Vec<String> = env("LD_SCRIPTS", "korean,cjk").split(',').map(String::from).collect();
    ld_vision::ocr::set_scripts(&scripts);
    let probe = Command::new("ffprobe").args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height", "-of", "csv=p=0", &clip]).output().expect("ffprobe");
    let s = String::from_utf8_lossy(&probe.stdout).to_string();
    let mut it = s.trim().split(',').map(|v| v.trim().parse::<usize>().unwrap());
    let (w, h) = (it.next().unwrap(), it.next().unwrap());
    let mut child = Command::new("ffmpeg")
        .args(["-threads", "2", "-ss", &start, "-t", &secs, "-i", &clip, "-vf", "fps=2", "-f", "rawvideo", "-pix_fmt", "bgr24", "-loglevel", "error", "-"])
        .stdout(Stdio::piped()).spawn().expect("ffmpeg");
    let mut out = child.stdout.take().unwrap();
    let t = Arc::new(Mutex::new(0.0_f64));
    let tc = t.clone();
    let mut tracker = LineTracker::new(&["player"], move || *tc.lock().unwrap());
    let mut roster = Roster::new(2);
    let mut region: Option<ChatRegion> = None;
    let mut old = Old::default();
    let mut reader = ChatReader::new();
    let th = Some(2);
    let _ = ld_vision::ocr::get_ocr(th);
    let (mut ticks, mut reads, mut spent, mut worst) = (0usize, 0usize, 0.0_f64, 0.0_f64);
    let mut first_tick = 0.0_f64;
    let mut last_det = -10.0;
    let mut buf = vec![0u8; w * h * 3];
    let mut n = 0usize;
    let mut shown = Vec::new();
    while out.read_exact(&mut buf).is_ok() {
        let now = n as f64 * 0.5;
        n += 1;
        *t.lock().unwrap() = now;
        let frame = Frame { width: w, height: h, bgr: std::mem::take(&mut buf) };
        if region.is_none() && now - last_det >= 2.0 {
            last_det = now;
            region = detect_chat_side(&frame, None, th, None, Some((0, 0, w as i32, h as i32)), false, false);
            if let Some(r) = &region {
                tracker.pitch = r.pitch;
                println!("region at {now}s: {r:?}");
            }
        }
        if let Some(reg) = region.clone() {
            let (rx, ry, rw, rh) = reg.rect(8);
            let crop = frame.crop(rx, ry, rw, rh);
            let c0 = cpu_ms();
            let t0 = std::time::Instant::now();
            let pending = tracker.has_pending();
            let got = if new {
                reader.tick(now, &crop, &reg, rx as i32, ry as i32, pending, th, &mut roster)
            } else {
                old.tick(now, &crop, &reg, rx as i32, ry as i32, pending, th, &mut roster)
            };
            if let Some(lines) = got {
                reads += 1;
                if verbose {
                    for l in &lines {
                        println!("  READ {now} y={} {} | {:.2} | {}", l.y, l.info.cls_str(), l.score, l.text);
                    }
                }
                let tl: Vec<TrackedLine> = lines.iter().filter(|p| p.ts.is_some() || reg.no_stamps).map(|p| TrackedLine {
                    text: p.text.clone(), ts: p.ts.clone(), cls: p.info.cls_str().into(), score: p.score, y: Some(p.y as f64), info: Some(p.info.clone()), uid: None, replaces: None,
                }).collect();
                for c in tracker.update(&tl) {
                    if c.cls != "other" {
                        shown.push(format!("{now:5.1} {} {}{}", c.cls, if c.replaces.is_some() { "(fix) " } else { "" }, c.text));
                    }
                }
            }
            let ms = t0.elapsed().as_secs_f64() * 1000.0;
            if ticks == 0 { first_tick = ms } else { worst = worst.max(ms) }
            spent += cpu_ms() - c0;
            ticks += 1;
        }
        buf = frame.bgr;
    }
    let _ = child.kill();
    for s in &shown {
        println!("LINE {s}");
    }
    println!("BENCH {} mode={} ticks={ticks} reads={reads} cpu_ms_per_tick={:.2} core_share={:.2}% first={first_tick:.0}ms worst={worst:.0}ms lines={} {}",
        std::path::Path::new(&clip).file_name().unwrap().to_string_lossy(), if new { "new" } else { "old" },
        spent / ticks.max(1) as f64, spent / ticks.max(1) as f64 / 5.0, shown.len(), reader.stats());
}
