//! Opt-in: reads the same saved chat crops (see bench_crops.rs) with the text finder at several minimum sizes,
//! timing each and counting perfectly read chat lines against the messages that were in that game.
//! LD_CROPS=<dir> LD_TRUTH=<file, one exact chat line per line> LD_SIZES=736,544,... cargo test --release
//!   -p ld-vision --test bench_detsize -- --ignored --nocapture
use ld_vision::capture::Frame;
use ld_vision::detect::ChatRegion;
use ld_vision::ocr::get_ocr;
use ld_vision::pipeline::{read_crop, read_crop_rows};
use std::collections::HashSet;
use std::time::Instant;

#[test]
#[ignore]
fn sweep_detector_size() {
    let dir = std::path::PathBuf::from(std::env::var("LD_CROPS").expect("LD_CROPS"));
    let truth: HashSet<String> = std::fs::read_to_string(std::env::var("LD_TRUTH").expect("LD_TRUTH"))
        .unwrap()
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect();
    let sizes: Vec<usize> = std::env::var("LD_SIZES").unwrap_or("736".into()).split(',').map(|s| s.trim().parse().unwrap()).collect();
    let meta: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join("meta.json")).unwrap()).unwrap();
    let r = &meta["region"];
    let region = ChatRegion {
        x: r["x"].as_f64().unwrap() as i32,
        top: r["top"].as_f64().unwrap() as i32,
        bottom: r["bottom"].as_f64().unwrap() as i32,
        pitch: r["pitch"].as_f64().unwrap(),
        width: r["width"].as_f64().unwrap() as i32,
        guessed: false,
        no_stamps: false,
        manual: false,
    };
    let rect: Vec<i32> = meta["rect"].as_array().unwrap().iter().map(|v| v.as_i64().unwrap() as i32).collect();
    let base_scale = meta["scale"].as_f64().unwrap();
    // optional: try other crop enlargements too (LD_SCALES=1.0,1.53,2.0), each with every size
    let scales: Vec<f64> = std::env::var("LD_SCALES")
        .map(|v| v.split(',').map(|s| s.trim().parse().unwrap()).collect())
        .unwrap_or(vec![base_scale]);
    let crops: Vec<Frame> = meta["files"].as_array().unwrap().iter().map(|f| Frame {
        width: f["w"].as_u64().unwrap() as usize,
        height: f["h"].as_u64().unwrap() as usize,
        bgr: std::fs::read(dir.join(f["name"].as_str().unwrap())).unwrap(),
    }).collect();
    get_ocr(Some(2)).unwrap();
    let _ = read_crop(&crops[0], &region, rect[0], rect[1], base_scale, "raw", Some(2), None, None);
    let norm = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    for &scale in &scales {
    for &size in &sizes {
        let (mut ms, mut perfect, mut lines, mut junk) = (Vec::new(), 0usize, 0usize, 0usize);
        let mut found: HashSet<String> = HashSet::new();
        for c in &crops {
            let t0 = Instant::now();
            let out = if size == 0 {
                read_crop_rows(c, &region, rect[0], rect[1], scale, Some(2), None) // 0 = no text finder
            } else {
                read_crop(c, &region, rect[0], rect[1], scale, "raw", Some(2), None, Some(size))
            };
            ms.push(t0.elapsed().as_secs_f64() * 1000.0);
            for l in &out {
                let t = norm(&l.raw);
                if t.chars().count() <= 3 {
                    junk += 1;
                    continue;
                }
                lines += 1;
                if truth.contains(&t) {
                    perfect += 1;
                    found.insert(t);
                } else if std::env::var_os("LD_DUMP").is_some() {
                    println!("  MISS[{size}] {t}");
                }
            }
        }
        let avg = ms.iter().sum::<f64>() / ms.len() as f64;
        println!(
            "SCALE {scale:.2} SIZE {size:>4}: avg {avg:>4.0} ms | perfect lines {perfect:>3} of {lines:>3} read ({:.0}%) | messages ever read perfectly {}/{} | stray bits {junk}",
            100.0 * perfect as f64 / lines.max(1) as f64, found.len(), truth.len()
        );
    }
    }
}
