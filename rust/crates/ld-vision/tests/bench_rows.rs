//! Opt-in: times the line-by-line reader (what the app uses in a game) on saved chat crops (see bench_crops).
//! LD_CROPS=<dir> cargo test --release -p ld-vision --test bench_rows -- --ignored --nocapture
use ld_vision::capture::Frame;
use ld_vision::detect::ChatRegion;
use ld_vision::pipeline::read_crop_rows;
use std::time::Instant;

#[test]
#[ignore]
fn bench_rows_saved_crops() {
    let dir = std::path::PathBuf::from(std::env::var("LD_CROPS").expect("LD_CROPS"));
    let meta: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join("meta.json")).unwrap()).unwrap();
    let region: ChatRegion = serde_json::from_value(meta["region"].clone()).unwrap();
    let rect: Vec<i32> = meta["rect"].as_array().unwrap().iter().map(|v| v.as_i64().unwrap() as i32).collect();
    let scale = meta["scale"].as_f64().unwrap();
    let crops: Vec<Frame> = meta["files"].as_array().unwrap().iter().map(|f| Frame {
        width: f["w"].as_u64().unwrap() as usize,
        height: f["h"].as_u64().unwrap() as usize,
        bgr: std::fs::read(dir.join(f["name"].as_str().unwrap())).unwrap(),
    }).collect();
    let _ = read_crop_rows(&crops[0], &region, rect[0], rect[1], scale, Some(2), None); // warm-up
    let mut times = Vec::new();
    for _ in 0..2 {
        for c in &crops {
            let t0 = Instant::now();
            let _ = read_crop_rows(c, &region, rect[0], rect[1], scale, Some(2), None);
            times.push(t0.elapsed().as_secs_f64() * 1000.0);
        }
    }
    let avg = times.iter().sum::<f64>() / times.len() as f64;
    times.sort_by(|a, b| a.partial_cmp(b).unwrap());
    println!("ROWS reads={} avg_ms={:.0} median_ms={:.0} max_ms={:.0}", times.len(), avg, times[times.len() / 2], times[times.len() - 1]);
}
