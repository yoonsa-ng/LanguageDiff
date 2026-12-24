//! Opt-in: times read_crop on chat crops saved from a recording (meta.json + crop*.bgr, written by a small
//! script), so the Rust and Python readers can be compared on the same pixels.
//! LD_CROPS=<dir> cargo test --release -p ld-vision --test bench_crops -- --ignored --nocapture
use ld_vision::capture::Frame;
use ld_vision::detect::ChatRegion;
use ld_vision::ocr::get_ocr;
use ld_vision::pipeline::read_crop;
use ld_vision::ocr::{preprocess, DET_MIN};
use std::time::Instant;

#[test]
#[ignore]
fn bench_saved_crops() {
    let dir = std::path::PathBuf::from(std::env::var("LD_CROPS").expect("LD_CROPS"));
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
    let scale = meta["scale"].as_f64().unwrap();
    let crops: Vec<Frame> = meta["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| Frame {
            width: f["w"].as_u64().unwrap() as usize,
            height: f["h"].as_u64().unwrap() as usize,
            bgr: std::fs::read(dir.join(f["name"].as_str().unwrap())).unwrap(),
        })
        .collect();
    let cold = Instant::now();
    get_ocr(Some(2)).unwrap();
    let _ = read_crop(&crops[0], &region, rect[0], rect[1], scale, "raw", Some(2), None, None); // warm-up
    println!("cold start (model load + first read) {} ms", cold.elapsed().as_millis());
    let mut times = Vec::new();
    let mut texts = Vec::new();
    for c in &crops {
        let t0 = Instant::now();
        let lines = read_crop(c, &region, rect[0], rect[1], scale, "raw", Some(2), None, None);
        times.push(t0.elapsed().as_secs_f64() * 1000.0);
        texts.push(lines.iter().map(|l| l.raw.clone()).collect::<Vec<_>>());
    }
    let avg = times.iter().sum::<f64>() / times.len() as f64;
    times.sort_by(|a, b| a.partial_cmp(b).unwrap());
    println!(
        "RUST frames={} crop={}x{} scale={:.2} avg_ms={:.0} median_ms={:.0} max_ms={:.0}",
        crops.len(), crops[0].width, crops[0].height, scale, avg, times[times.len() / 2], times[times.len() - 1]
    );
    // stage split: preprocess / detect (model + boxes) / recognise
    let (mut t_pre, mut t_det, mut t_rec, mut n_box) = (0.0, 0.0, 0.0, 0usize);
    let eng = get_ocr(Some(2)).unwrap();
    for c in &crops {
        let t0 = Instant::now();
        let img = preprocess(c, scale, "raw");
        t_pre += t0.elapsed().as_secs_f64() * 1000.0;
        let mut e = eng.lock().unwrap();
        let t1 = Instant::now();
        let boxes = e.detect(&img, DET_MIN).unwrap();
        t_det += t1.elapsed().as_secs_f64() * 1000.0;
        let parts: Vec<Frame> = boxes
            .iter()
            .map(|b| img.crop(b.x0 as usize, b.y0 as usize, (b.x1 - b.x0) as usize, (b.y1 - b.y0) as usize))
            .collect();
        n_box += parts.len();
        let t2 = Instant::now();
        let _ = e.rec_latin(&parts).unwrap();
        t_rec += t2.elapsed().as_secs_f64() * 1000.0;
    }
    let n = crops.len() as f64;
    println!("RUST stages per read: preprocess {:.0} ms, detect {:.0} ms, recognise {:.0} ms ({:.1} boxes)", t_pre / n, t_det / n, t_rec / n, n_box as f64 / n);
    std::fs::write(dir.join("rs_lines.json"), serde_json::to_string(&texts).unwrap()).unwrap();
}
