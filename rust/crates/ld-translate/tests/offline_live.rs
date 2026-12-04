//! Opt-in: downloads the M2M-100 ONNX model (~635 MB) into the user's offline folder through the app's own
//! downloader, then translates real chat lines with it. Run with:
//!   cargo test --release -p ld-translate --test offline_live -- --ignored --nocapture
use std::sync::atomic::AtomicBool;

use ld_translate::offline;

#[test]
#[ignore]
fn m2m_onnx_download_and_translate() {
    assert!(offline::libraries_ok(), "onnxruntime.dll not found");
    if offline::pack_dir(offline::M2M).is_none() {
        let cancel = AtomicBool::new(false);
        let mut last = 0u64;
        offline::download_pack(
            offline::M2M,
            |done, total| {
                if done >= last + 50_000_000 || done == total {
                    last = done;
                    println!("download {} / {} MB", done / 1_000_000, total / 1_000_000);
                }
            },
            &cancel,
        )
        .expect("download");
    }
    assert!(offline::installed_packs().contains(offline::M2M), "model not counted as installed");
    let cases = [
        ("es", "tienes razon"),
        ("es", "eres una maquina"),
        ("es", "para que te hago caso"),
        ("pt", "obrigado pelo gank"),
        ("ko", "정글 갱 좀 와주세요"),
        ("ja", "ドラゴン行こう"),
        ("zh", "我们打小龙吧"),
    ];
    let mut ok = 0;
    for (src, text) in cases {
        let t0 = std::time::Instant::now();
        let out = offline::translate_offline(text, src, "en").expect("translate");
        println!("{src}: {text} -> {out:?} ({} ms)", t0.elapsed().as_millis());
        if out.as_deref().is_some_and(|o| !o.trim().is_empty()) {
            ok += 1;
        }
    }
    assert_eq!(ok, cases.len(), "some lines came back empty");
}
