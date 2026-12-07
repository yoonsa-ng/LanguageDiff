//! Opt-in: draws the overlay with two chat lines and saves it as a PNG, to look at its size at the
//! current display scale. LD_SNAP=<out.png> cargo test --release -p ld-win --test overlay_snapshot -- --ignored
use ld_win::overlay::{Overlay, OverlayLine};
use serde_json::json;

#[test]
#[ignore]
fn snapshot_at_display_scale() {
    let out = std::env::var("LD_SNAP").expect("LD_SNAP");
    unsafe {
        let _ = windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(
            windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        );
    }
    let cfg = json!({"overlay": {"width": 520, "font_size": 13, "max_lines": 8, "x": 2000, "y": 1300,
        "anchor": "bottom", "only_in_game": true, "hide_from_capture": false}, "translation": {"show_original": true}});
    let ov = Overlay::new(&cfg, (0, 0, 7680, 2160), |_, _| {}).unwrap();
    let line = |name: &str, orig: &str, text: &str| OverlayLine {
        ts: Some("01:02".into()), name: name.into(), champ: None, scope: Some("Team".into()),
        original: orig.into(), text: text.into(), translated: true, backend: Some("deepl".into()),
        uid: None, replaces: None, tone: None, tilted: false, t_arrived: 0.0,
    };
    ov.add_line(line("Player1", "vamos al dragon, el jungla no tiene flash", "let's go to dragon, the jungler has no flash"));
    ov.add_line(line("Player2", "obrigado pelo gank", "thanks for the gank"));
    ov.set_in_game(Some(true), false);
    println!("overlay width {} px", ov.width());
    ov.save_snapshot(std::path::Path::new(&out)).unwrap();
}

/// LD_SNAP_TIMERS=<out.png>: the timer box with three timers, as placed under a clock at right=3804, top=113.
#[test]
#[ignore]
fn timer_box_snapshot() {
    let out = std::env::var("LD_SNAP_TIMERS").expect("LD_SNAP_TIMERS");
    unsafe {
        let _ = windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(
            windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        );
    }
    let cfg = json!({"overlay": {"font_size": 13, "opacity": 0.45, "hide_from_capture": false},
        "timers": {"enabled": true, "under_clock": true}, "translation": {"show_original": true}});
    let tb = Overlay::new_timer_box(&cfg, (0, 0, 7680, 2160)).unwrap();
    tb.place_under_clock(3804, 113);
    tb.set_in_game(Some(true), false);
    let tv = |champ: &str, label: &str, state: &'static str, up: f64| ld_core::timers::TimerView {
        champ: champ.into(), spell: label.to_lowercase(), label: label.into(), rem: 100.0, state, up_at: Some(up),
    };
    let ult = |champ: &str, rank: usize, seen: bool| ld_core::timers::spell_label(champ, "R", Some(rank), seen);
    tb.refresh(vec![
        tv("Ahri", "Flash", "running", 612.0),
        tv("Garen", &ult("Garen", 2, true), "running", 545.0),
        tv("Aurelion Sol", &ult("Aurelion Sol", 3, false), "running", 1001.0),
        tv("Fiddlesticks", &ult("Fiddlesticks", 1, true), "running", 760.0),
        tv("Jinx", "Heal", "done", 400.0),
    ]);
    println!("timer box at {:?} width {}", tb.pos(), tb.width());
    tb.save_snapshot(std::path::Path::new(&out)).unwrap();
}

/// LD_PICS_IN=<lines.json> LD_PICS_OUT=<out.png>: the overlay with the given lines, for the README's pictures.
/// Each line: {"ts","name","champ","scope","orig","text","translated","backend"}.
#[test]
#[ignore]
fn readme_overlay_picture() {
    let lines: Vec<serde_json::Value> =
        serde_json::from_str(&std::fs::read_to_string(std::env::var("LD_PICS_IN").expect("LD_PICS_IN")).unwrap()).unwrap();
    let out = std::env::var("LD_PICS_OUT").expect("LD_PICS_OUT");
    unsafe {
        let _ = windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(
            windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        );
    }
    let cfg = json!({"overlay": {"width": 560, "font_size": 13, "max_lines": 8, "x": 2000, "y": 1300,
        "anchor": "bottom", "only_in_game": true, "hide_from_capture": false},
        "translation": {"show_original": true, "tone_badges": true}});
    let ov = Overlay::new(&cfg, (0, 0, 7680, 2160), |_, _| {}).unwrap();
    for l in &lines {
        let s = |k: &str| l[k].as_str().unwrap_or("").to_string();
        let text = s("text");
        let orig = s("orig");
        ov.add_line(OverlayLine {
            ts: Some(s("ts")), name: s("name"), champ: Some(s("champ")).filter(|c| !c.is_empty()),
            scope: Some(s("scope")), tone: ld_core::tone::tag(&text, Some(&orig)).map(|t| t.to_string()),
            original: orig, text, translated: l["translated"].as_bool().unwrap_or(true),
            backend: Some(s("backend")), uid: None, replaces: None, tilted: false, t_arrived: 0.0,
        });
    }
    ov.set_status("running");
    ov.set_in_game(Some(true), false);
    ov.save_snapshot(std::path::Path::new(&out)).unwrap();
}

#[test]
fn windows_spell_checker_knows_words() {
    use ld_win::spell::is_word;
    // only where Windows has the English dictionary (it does on a normal install)
    if is_word("hello", "en").is_none() {
        return;
    }
    assert_eq!(is_word("hello", "en"), Some(true));
    assert_eq!(is_word("free", "en"), Some(true));
    assert_eq!(is_word("herro", "en"), Some(false));
    assert_eq!(is_word("wasnt", "en"), Some(false));
    assert_eq!(is_word("hello", "xx"), None);
    println!("es {:?} pt {:?} fr {:?} de {:?}", is_word("hola", "es"), is_word("obrigado", "pt"), is_word("bonjour", "fr"), is_word("danke", "de"));
}
