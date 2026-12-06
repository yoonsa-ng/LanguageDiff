//! Opt-in: sends chat lines through each translation service with the app's own code, one service at a
//! time, and writes every answer with its time in milliseconds, to compare services' speed and quality.
//! LD_LINES = JSON list of {"msg"}, LD_CONFIG = a config.json with the keys, LD_BACKENDS = azure,deepl,google,ai (ai+azure = a chain, as in the app),
//! LD_OUT = where to write the results (JSON lines).
//! cargo test --release -p ld-translate --test bench_services -- --ignored --nocapture
use ld_translate::Translator;
use serde_json::{json, Value};
use std::io::Write;
use std::time::Instant;

#[test]
#[ignore]
fn time_services() {
    let lines: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(std::env::var("LD_LINES").unwrap()).unwrap()).unwrap();
    let cfg: Value = serde_json::from_str(&std::fs::read_to_string(std::env::var("LD_CONFIG").unwrap()).unwrap()).unwrap();
    let backends = std::env::var("LD_BACKENDS").unwrap();
    // a pause between lines, as in a game: services refuse lines sent back to back (DeepL 429, Google 503)
    let pace: u64 = std::env::var("LD_PACE_MS").ok().and_then(|s| s.parse().ok()).unwrap_or(0);
    let mut out = std::fs::File::create(std::env::var("LD_OUT").unwrap()).unwrap();
    for b in backends.split(',') {
        let chain: Vec<String> = b.split('+').map(String::from).collect();
        let mut tr = Translator::from_config(&cfg);
        tr.backends = chain.clone();
        let mut times = Vec::new();
        for (i, l) in lines.iter().enumerate() {
            let msg = l["msg"].as_str().unwrap();
            tr.last_error = None;
            let start = Instant::now();
            let (text, ok) = tr.translate(msg);
            let ms = start.elapsed().as_secs_f64() * 1000.0;
            let used = tr.used.clone().unwrap_or_default();
            if used == chain[0] {
                times.push(ms);
            }
            let rec = json!({
                "i": i, "backend": b, "msg": msg, "out": text, "ok": ok, "used": used,
                "ms": (ms * 10.0).round() / 10.0, "lang": tr.lang, "err": tr.last_error,
            });
            writeln!(out, "{rec}").unwrap();
            // (a chain keeps going, as the app does: the next service takes the line)
            if tr.last_error.is_some() && chain.len() == 1 {
                // the app rests a service for a minute after an error: start again, after a moment
                std::thread::sleep(std::time::Duration::from_secs(3));
                tr = Translator::from_config(&cfg);
                tr.backends = chain.clone();
            }
            std::thread::sleep(std::time::Duration::from_millis(pace));
        }
        times.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let pick = |q: f64| times.get(((times.len() as f64 - 1.0) * q).round() as usize).copied().unwrap_or(0.0);
        println!(
            "{b}: {} lines answered, median {:.0} ms, 90% under {:.0} ms, slowest {:.0} ms",
            times.len(),
            pick(0.5),
            pick(0.9),
            times.last().copied().unwrap_or(0.0)
        );
    }
}
