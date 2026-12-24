//! Opt-in: scores both chat readers (text finder vs line grid) on hand-labelled frames exported to raw crops
//! (items.json + <name>.bgr). LD_TS=<dir> cargo test --release -p ld-vision --test eval_testset -- --ignored --nocapture
use ld_vision::capture::Frame;
use ld_vision::detect::ChatRegion;
use ld_vision::ocr::{chat_scale, get_ocr};
use ld_vision::pipeline::{read_crop, read_crop_rows};
use rapidfuzz::fuzz;
use std::time::Instant;

#[test]
#[ignore]
fn eval_both_readers() {
    let dir = std::path::PathBuf::from(std::env::var("LD_TS").expect("LD_TS"));
    let items: Vec<serde_json::Value> = serde_json::from_str(&std::fs::read_to_string(dir.join("items.json")).unwrap()).unwrap();
    get_ocr(Some(2)).unwrap();
    let norm = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    for rows in [false, true] {
        let (mut gt_n, mut found, mut exact, mut ms, mut cer_sum) = (0usize, 0usize, 0usize, 0.0f64, 0.0f64);
        for it in &items {
            let r = &it["region"];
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
            let rect: Vec<i32> = it["rect"].as_array().unwrap().iter().map(|v| v.as_i64().unwrap() as i32).collect();
            let crop = Frame {
                width: it["w"].as_u64().unwrap() as usize,
                height: it["h"].as_u64().unwrap() as usize,
                bgr: std::fs::read(dir.join(format!("{}.bgr", it["name"].as_str().unwrap()))).unwrap(),
            };
            let scale = chat_scale(region.pitch);
            let t0 = Instant::now();
            let out = if rows {
                read_crop_rows(&crop, &region, rect[0], rect[1], scale, Some(2), None)
            } else {
                read_crop(&crop, &region, rect[0], rect[1], scale, "raw", Some(2), None, None)
            };
            ms += t0.elapsed().as_secs_f64() * 1000.0;
            let got: Vec<String> = out.iter().map(|l| norm(&l.raw)).collect();
            for g in it["gt"].as_array().unwrap() {
                let g = norm(g.as_str().unwrap());
                gt_n += 1;
                let best = got.iter().map(|o| fuzz::ratio(g.chars(), o.chars())).fold(0.0, f64::max);
                if best >= 0.6 {
                    found += 1;
                    cer_sum += 1.0 - best;
                }
                if got.iter().any(|o| *o == g) {
                    exact += 1;
                } else if std::env::var_os("LD_DUMP").is_some() && rows {
                    let near = got.iter().max_by(|a, b| fuzz::ratio(g.chars(), a.chars()).partial_cmp(&fuzz::ratio(g.chars(), b.chars())).unwrap());
                    println!("  want {g}\n  got  {}", near.map(String::as_str).unwrap_or("-"));
                }
            }
        }
        println!(
            "{}: {:.0} ms/frame | lines found {found}/{gt_n} ({:.1}%) | exact {exact}/{gt_n} ({:.1}%) | similarity of found {:.1}%",
            if rows { "LINE GRID  " } else { "TEXT FINDER" },
            ms / items.len() as f64,
            100.0 * found as f64 / gt_n as f64,
            100.0 * exact as f64 / gt_n as f64,
            100.0 * (1.0 - cer_sum / found.max(1) as f64)
        );
    }
}
