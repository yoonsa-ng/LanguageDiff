//! Opt-in: how much memory each part of the app takes. cargo run --release -p ld-app --example mem
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX};
use windows::Win32::System::Threading::GetCurrentProcess;

fn mb() -> (f64, f64) {
    unsafe {
        let mut c = PROCESS_MEMORY_COUNTERS_EX::default();
        let n = std::mem::size_of_val(&c) as u32;
        let _ = GetProcessMemoryInfo(GetCurrentProcess(), &mut c as *mut _ as *mut PROCESS_MEMORY_COUNTERS, n);
        (c.PrivateUsage as f64 / 1048576.0, c.WorkingSetSize as f64 / 1048576.0)
    }
}

fn step(name: &str, last: &mut f64) {
    let (p, w) = mb();
    println!("{name:<28} private {p:7.1} MB  (+{:.1})   working set {w:7.1} MB", p - *last);
    *last = p;
}

fn main() {
    let mut last = 0.0;
    step("start", &mut last);
    let cfg = ld_core::config::load();
    step("config", &mut last);
    let mut tr = ld_translate::Translator::from_config(&cfg);
    step("translator", &mut last);
    let _ = tr.last_error.take();
    let b = ld_core::phrases::PhraseBook::open(ld_core::paths::phrasebook_path());
    step("phrase book", &mut last);
    let _ = ld_core::gamelex::expand_champ_short("mumu needs vision on drake");
    step("game words", &mut last);
    let _ = ld_core::langdetect::detect("hola amigo que tal estas");
    step("language detection", &mut last);
    b.add("hola amigo vamos dragon", "hello friend go dragon", "es", true);
    step("phrase book, a line", &mut last);
    let fs = ld_win::fonts::make_font_system();
    step("overlay fonts (one)", &mut last);
    let fs2 = ld_win::fonts::make_font_system();
    step("overlay fonts (second)", &mut last);
    let _ = ld_vision::ocr::get_ocr(Some(2));
    step("finder + latin reader", &mut last);
    for s in ["korean", "cjk", "cyrillic"] {
        let _ = ld_vision::ocr::get_rec(s, Some(2));
        step(s, &mut last);
    }
    drop((fs, fs2));
    step("fonts dropped", &mut last);
    let white = ld_vision::capture::Frame { width: 600, height: 300, bgr: vec![255; 600 * 300 * 3] };
    let _ = ld_vision::ocr::get_ocr(Some(2)).map(|e| e.lock().unwrap().detect(&white, 736).map(|b| b.len()));
    step("text finder, used", &mut last);
    ld_vision::ocr::unload_unused(std::time::Duration::ZERO, std::time::Duration::ZERO);
    step("models unloaded", &mut last);
    std::thread::sleep(std::time::Duration::from_secs(1));
    let t = std::time::Instant::now();
    let _ = ld_vision::ocr::get_ocr(Some(2));
    println!("latin again in {:.0} ms", t.elapsed().as_secs_f64() * 1e3);
    step("latin again", &mut last);
    ld_vision::ocr::unload_unused(std::time::Duration::ZERO, std::time::Duration::ZERO);
    step("unloaded again", &mut last);
}
