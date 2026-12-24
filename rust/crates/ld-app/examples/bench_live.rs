//! Opt-in: reading sharp chat, as on a live screen: known lines drawn over a recorded game's moving picture, at the
//! size of a 4K game. Says what it costs and which lines were shown right.
//! LD_CLIP=<video> [LD_START LD_SECS LD_MODE=old|new LD_GAP=6 (seconds between lines) LD_SCRIPTS]
use cosmic_text::{Attrs, Buffer, Family, FontSystem, Metrics, Shaping, SwashCache};
use ld_core::classify::Roster;
use ld_core::dedupe::{LineTracker, TrackedLine};
use ld_vision::capture::Frame;
use ld_vision::detect::ChatRegion;
use ld_vision::reader::ChatReader;
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
#[path = "common/mod.rs"]
mod common;
use common::{cpu_ms, env, Old};

const CHAT: &[(&str, &str)] = &[
    ("[Team] Ana (Ahri)", "vamos al baron ahora mismo"),
    ("[All] Leo (Sylas)", "nice play mid"),
    ("Mina (Thresh)", "signals to retreat"),
    ("[Team] 미드라이너 (아리)", "정글 뭐함 진짜"),
    ("[Team] Nick (Aatrox)", "tp en 20 no peleen"),
    ("[Team] Nick (Aatrox)", "Gnar used Flash"),
    ("[Team] Ana (Ahri)", "gg"),
    ("[Team] 원딜장인 (징크스)", "바텀 갱 와주세요 제발"),
    ("[All] Omar (Sion)", "jungle diff"),
    ("Mina (Thresh)", "is on the way"),
    ("[Team] Nick (Aatrox)", "gg wp"),
    ("[Team] Leo (Sylas)", "que hace este tipo en mi linea"),
    ("[All] Omar (Sion)", "report bot please"),
    ("[Team] 미드라이너 (아리)", "ㅋㅋㅋㅋ 이겼다"),
];

struct Pen {
    fs: FontSystem,
    sw: SwashCache,
}

impl Pen {
    /// The line's letters as (x, y, strength), once.
    fn glyphs(&mut self, text: &str, size: f32) -> Vec<(i32, i32, u8)> {
        let mut b = Buffer::new(&mut self.fs, Metrics::new(size, size * 1.2));
        b.set_size(&mut self.fs, Some(2000.0), None);
        b.set_text(&mut self.fs, text, Attrs::new().family(Family::SansSerif), Shaping::Advanced);
        b.shape_until_scroll(&mut self.fs, false);
        let mut out = Vec::new();
        for run in b.layout_runs() {
            for g in run.glyphs {
                let p = g.physical((0.0, run.line_y), 1.0);
                if let Some(i) = self.sw.get_image(&mut self.fs, p.cache_key) {
                    let (w, h) = (i.placement.width as i32, i.placement.height as i32);
                    for y in 0..h {
                        for x in 0..w {
                            let a = i.data[(y * w + x) as usize];
                            if a > 20 {
                                out.push((p.x + i.placement.left + x, p.y - i.placement.top + y, a));
                            }
                        }
                    }
                }
            }
        }
        out
    }
}

fn blend(f: &mut Frame, x: i32, y: i32, rgb: [u8; 3], a: u8) {
    if x < 0 || y < 0 || x >= f.width as i32 || y >= f.height as i32 {
        return;
    }
    let o = (y as usize * f.width + x as usize) * 3;
    for c in 0..3 {
        f.bgr[o + c] = ((rgb[2 - c] as u32 * a as u32 + f.bgr[o + c] as u32 * (255 - a as u32)) / 255) as u8;
    }
}

fn main() {
    let clip = env("LD_CLIP", "");
    let (start, secs) = (env("LD_START", "0"), env("LD_SECS", "60"));
    let gap: f64 = env("LD_GAP", "6").parse().unwrap();
    let new = env("LD_MODE", "new") == "new";
    let scripts: Vec<String> = env("LD_SCRIPTS", "korean").split(',').map(String::from).collect();
    ld_vision::ocr::set_scripts(&scripts);
    let reg = ChatRegion { x: 59, top: 1263, bottom: 1349, pitch: 21.52, width: 1205, guessed: false, no_stamps: false, manual: false };
    let (rx, ry, w, h) = reg.rect(15);
    // the picture behind: a part of the recorded game without chat, drawn twice as big
    let vf = format!("fps=2,crop={}:{}:700:350,scale={w}:{h}", (w / 2) & !1, (h / 2) & !1);
    let mut child = Command::new("ffmpeg")
        .args(["-threads", "2", "-ss", &start, "-t", &secs, "-i", &clip, "-vf", &vf, "-f", "rawvideo", "-pix_fmt", "bgr24", "-loglevel", "error", "-"])
        .stdout(Stdio::piped()).spawn().expect("ffmpeg");
    let mut out = child.stdout.take().unwrap();
    let th = Some(env("LD_TH", "2").parse::<usize>().unwrap());
    let mut pen = Pen { fs: ld_win::fonts::make_font_system(), sw: SwashCache::new() };
    let t = Arc::new(Mutex::new(0.0_f64));
    let tc = t.clone();
    let mut tracker = LineTracker::new(&["player"], move || *tc.lock().unwrap());
    tracker.pitch = reg.pitch;
    let mut roster = Roster::new(2);
    let mut old = Old::default();
    let mut reader = ChatReader::new();
    let _ = ld_vision::ocr::get_ocr(th);
    // (shown at, letters, text)
    let mut lines: Vec<(f64, Vec<(i32, i32, u8)>, String)> = Vec::new();
    let mut buf = vec![0u8; w * h * 3];
    let (mut n, mut reads, mut spent, mut shown) = (0usize, 0usize, 0.0, Vec::<(f64, String)>::new());
    let mut next = 0.0;
    let mut busy = 0;
    let mut quiet: Vec<f64> = Vec::new();
    while out.read_exact(&mut buf).is_ok() {
        let now = n as f64 * 0.5;
        n += 1;
        *t.lock().unwrap() = now;
        while gap > 0.0 && now >= next {
            let (who, msg) = CHAT[lines.len() % CHAT.len()];
            let sep = if who.starts_with('[') { ": " } else { " " };
            let ts = 720 + now as i32;
            let text = format!("{:02}:{:02} {who}{sep}{msg}", ts / 60, ts % 60);
            lines.push((now, pen.glyphs(&text, 17.0), text));
            next += gap;
        }
        let mut f = Frame { width: w, height: h, bgr: std::mem::take(&mut buf) };
        // the chat fades out when nobody writes for 10 s
        if lines.last().is_some_and(|l| now - l.0 < 10.0) {
            for (i, l) in lines.iter().rev().take(15).enumerate() {
                let y0 = (reg.bottom - ry as i32) as f64 - (i as f64 + 1.0) * reg.pitch;
                let (x0, y0) = (6, y0.round() as i32);
                for (dx, dy) in [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1), (2, 2)] {
                    for &(x, y, a) in &l.1 {
                        blend(&mut f, x0 + x + dx, y0 + y + dy, [6, 8, 12], (a as u32 * 220 / 255) as u8);
                    }
                }
                for &(x, y, a) in &l.1 {
                    blend(&mut f, x0 + x, y0 + y, [235, 232, 222], a);
                }
            }
        }
        if n == 40 {
            if let Ok(p) = std::env::var("LD_PNG") {
                let rgb: Vec<u8> = f.bgr.chunks_exact(3).flat_map(|p| [p[2], p[1], p[0]]).collect();
                image::RgbImage::from_raw(w as u32, h as u32, rgb).unwrap().save(p).unwrap();
            }
        }
        let c0 = cpu_ms();
        let w0 = std::time::Instant::now();
        let r0 = reader.stats();
        let pending = tracker.has_pending();
        let got = if new {
            reader.tick(now, &f, &reg, rx as i32, ry as i32, pending, th, &mut roster)
        } else {
            old.tick(now, &f, &reg, rx as i32, ry as i32, pending, th, &mut roster)
        };
        if let Some(ls) = got {
            reads += 1;
            let tl: Vec<TrackedLine> = ls.iter().filter(|p| p.ts.is_some()).map(|p| TrackedLine {
                text: p.text.clone(), ts: p.ts.clone(), cls: p.info.cls_str().into(), score: p.score, y: Some(p.y as f64), info: Some(p.info.clone()), uid: None, replaces: None,
            }).collect();
            for c in tracker.update(&tl) {
                if c.cls != "other" {
                    shown.push((now, c.text));
                }
            }
        }
        if new && r0.split(" rows").next() == reader.stats().split(" rows").next() {
            quiet.push(w0.elapsed().as_secs_f64() * 1000.0);
        }
        let d = cpu_ms() - c0;
        busy += (d > 16.0) as usize;
        if std::env::var_os("LD_DBG").is_some() {
            println!("DBG {now} tick cpu {d:.0} ms");
        }
        spent += d;
        buf = f.bgr;
    }
    let _ = child.kill();
    let norm = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    let (mut right, mut late) = (0, 0.0);
    for l in &lines {
        match shown.iter().find(|s| norm(&s.1) == norm(&l.2)) {
            Some(s) => {
                right += 1;
                late += s.0 - l.0;
            }
            None => println!("NOT SHOWN RIGHT {:.1} {}  (nearest: {})", l.0, l.2,
                shown.iter().max_by(|a, b| ld_core::ratio(&a.1, &l.2).total_cmp(&ld_core::ratio(&b.1, &l.2))).map(|s| s.1.as_str()).unwrap_or("-")),
        }
    }
    println!("ticks without reading: {} of {n}, {:.2} ms each", quiet.len(), quiet.iter().sum::<f64>() / quiet.len().max(1) as f64);
    println!("LIVE mode={} gap={gap} ticks={n} reads={reads} busy_ticks={busy} cpu_ms_per_tick={:.2} core_share={:.2}% drawn={} right={right} avg_delay={:.2}s {}",
        if new { "new" } else { "old" }, spent / n as f64, spent / n as f64 / 5.0, lines.len(), late / right.max(1) as f64, reader.stats());
}
