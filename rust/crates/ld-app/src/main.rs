#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod chat_pics;
mod engine;
mod logger;

use cosmic_text::{Attrs, Buffer, Family, Metrics, Shaping, SwashCache, Weight};
use crossbeam_channel::{unbounded, Receiver, Sender};
use eframe::egui;
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};
use tiny_skia::{Color, Pixmap, Rect, Transform};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, FILETIME, HWND};
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentProcess, GetProcessTimes};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, KillTimer, MessageBoxW, SetTimer,
    TranslateMessage, MB_ICONINFORMATION, MB_OK, MSG, WM_TIMER,
};

use engine::{EngineCommand, EngineEvent, EngineHandle, GamePos};
use ld_core::bugreport::system_info;
use ld_core::config::load;
use ld_core::i18n::{set_language, t};
use ld_core::paths::phrasebook_path;
use ld_core::phrases::PhraseBook;
use ld_core::version::{APP_NAME, VERSION};
use ld_ui::{load_app_icon_rgba, SettingsApp, UiAction};
use ld_vision::capture::{list_monitors, Frame, FrameSource, ScreenSource, VideoSource};
use ld_vision::detect::{detect_chat, region_from_rect};
use ld_vision::ocr::get_ocr;
use ld_vision::pipeline::read_crop;
use ld_win::cpu::{keep_limited, limit, set_below_normal};
use ld_win::fonts::make_font_system;
use ld_win::hotkeys::Hotkeys;
use ld_win::overlay::{start_calibration, Overlay};
use ld_win::tray::{Tray, TrayAction};

struct CliArgs {
    replay: Option<String>,
    start: f64,
    quit_after: Option<f64>,
    snapshot: Option<PathBuf>,
    benchmark: bool,
    save_bench_png: Option<PathBuf>,
    help: bool,
}

fn parse_args() -> CliArgs {
    let mut out = CliArgs {
        replay: None,
        start: 0.0,
        quit_after: None,
        snapshot: None,
        benchmark: false,
        save_bench_png: None,
        help: false,
    };
    let args: Vec<String> = std::env::args().collect();
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => out.help = true,
            "--benchmark" => out.benchmark = true,
            "--save-bench-png" => {
                if i + 1 < args.len() {
                    i += 1;
                    out.save_bench_png = Some(PathBuf::from(&args[i]));
                }
            }
            "--replay" => {
                if i + 1 < args.len() {
                    i += 1;
                    out.replay = Some(args[i].clone());
                }
            }
            "--start" => {
                if i + 1 < args.len() {
                    i += 1;
                    out.start = args[i].parse().unwrap_or(0.0);
                }
            }
            "--quit-after" => {
                if i + 1 < args.len() {
                    i += 1;
                    out.quit_after = args[i].parse().ok();
                }
            }
            "--snapshot" => {
                if i + 1 < args.len() {
                    i += 1;
                    out.snapshot = Some(PathBuf::from(&args[i]));
                }
            }
            _ => {}
        }
        i += 1;
    }
    out
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn process_cpu_ms() -> f64 {
    unsafe {
        let mut creation = FILETIME::default();
        let mut exit = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        if GetProcessTimes(
            GetCurrentProcess(),
            &mut creation,
            &mut exit,
            &mut kernel,
            &mut user,
        )
        .is_ok()
        {
            let k = ((kernel.dwHighDateTime as u64) << 32) | (kernel.dwLowDateTime as u64);
            let u = ((user.dwHighDateTime as u64) << 32) | (user.dwLowDateTime as u64);
            // 100-nanosecond intervals -> milliseconds
            return ((k + u) as f64) / 10_000.0;
        }
        0.0
    }
}

pub fn render_synthetic_chat_frame() -> Frame {
    let w = 1920_u32;
    let h = 1080_u32;
    let mut pm = Pixmap::new(w, h).expect("pixmap");
    pm.fill(Color::from_rgba8(16, 20, 28, 255));

    // Chat background panel at bottom-left matching typical LoL chat position
    let mut bg = tiny_skia::Paint::default();
    bg.set_color(Color::from_rgba8(10, 14, 20, 235));
    if let Some(r) = Rect::from_xywh(34.0, 760.0, 520.0, 150.0) {
        pm.fill_rect(r, &bg, Transform::identity(), None);
    }

    let mut font_sys = make_font_system();
    let mut swash = SwashCache::new();
    let lines = [
        ("04:12 [Team] Faker (Ahri): vamos baron ahora mismo", [220, 235, 255]),
        ("04:18 [All] Caps (Sylas): nice play mid bro", [255, 195, 165]),
        ("04:24 [Team] Keria (Thresh): care top jungle coming", [220, 235, 255]),
        ("04:31 [Team] Zeus (Aatrox): Gnar used Flash", [255, 225, 130]),
    ];

    let data = pm.data_mut();
    for (idx, (text, rgb)) in lines.iter().enumerate() {
        let mut buf = Buffer::new(&mut font_sys, Metrics::new(12.0, 14.0));
        buf.set_size(&mut font_sys, Some(500.0), None);
        let attrs = Attrs::new().family(Family::SansSerif).weight(Weight::NORMAL);
        buf.set_text(&mut font_sys, text, attrs, Shaping::Advanced);
        buf.shape_until_scroll(&mut font_sys, false);
        let base_x = 46_i32;
        let base_y = 776_i32 + (idx as i32) * 14;
        for run in buf.layout_runs() {
            for glyph in run.glyphs.iter() {
                let physical = glyph.physical((base_x as f32, base_y as f32 + run.line_y), 1.0);
                if let Some(img) = swash.get_image(&mut font_sys, physical.cache_key) {
                    let gx0 = physical.x + img.placement.left;
                    let gy0 = physical.y - img.placement.top;
                    let gw = img.placement.width as i32;
                    let gh = img.placement.height as i32;
                    for py in 0..gh {
                        let dy = gy0 + py;
                        if dy < 0 || dy >= h as i32 {
                            continue;
                        }
                        for px in 0..gw {
                            let dx = gx0 + px;
                            if dx < 0 || dx >= w as i32 {
                                continue;
                            }
                            let a = img.data[(py * gw + px) as usize];
                            if a == 0 {
                                continue;
                            }
                            let off = ((dy as u32 * w + dx as u32) * 4) as usize;
                            let af = a as f32 / 255.0;
                            data[off] = ((rgb[0] as f32) * af + (data[off] as f32) * (1.0 - af)) as u8;
                            data[off + 1] = ((rgb[1] as f32) * af + (data[off + 1] as f32) * (1.0 - af)) as u8;
                            data[off + 2] = ((rgb[2] as f32) * af + (data[off + 2] as f32) * (1.0 - af)) as u8;
                        }
                    }
                }
            }
        }
    }

    let mut bgr = vec![0u8; (w * h * 3) as usize];
    for (i, px) in data.chunks_exact(4).enumerate() {
        bgr[i * 3] = px[2];
        bgr[i * 3 + 1] = px[1];
        bgr[i * 3 + 2] = px[0];
    }
    Frame {
        width: w as usize,
        height: h as usize,
        bgr,
    }
}

fn save_frame_png(frame: &Frame, path: &Path) -> Result<(), String> {
    let mut rgb = vec![0u8; frame.width * frame.height * 3];
    for (dst, src) in rgb.chunks_exact_mut(3).zip(frame.bgr.chunks_exact(3)) {
        dst[0] = src[2];
        dst[1] = src[1];
        dst[2] = src[0];
    }
    let img = image::RgbImage::from_raw(frame.width as u32, frame.height as u32, rgb)
        .ok_or_else(|| "invalid frame dimensions".to_string())?;
    img.save(path).map_err(|e| format!("save png: {e}"))
}

fn run_benchmark(save_png: Option<&Path>) -> Result<(), String> {
    let frame = render_synthetic_chat_frame();
    if let Some(p) = save_png {
        save_frame_png(&frame, p)?;
        println!("Saved benchmark frame to {}", p.display());
    }

    let cold_t0 = Instant::now();
    let _ = get_ocr(Some(2))?;
    let det_cold = detect_chat(&frame, None, Some(2), None, None, true)
        .ok_or("detect_chat returned None on synthetic benchmark frame")?;
    let cold_ms = cold_t0.elapsed().as_secs_f64() * 1000.0;

    let (rx, ry, rw, rh) = det_cold.rect(6);
    let crop = frame.crop(rx, ry, rw, rh);
    let scale = ld_vision::ocr::chat_scale(det_cold.pitch);
    // 1 warm-up read
    let warm_lines = read_crop(&crop, &det_cold, rx as i32, ry as i32, scale, "raw", Some(2), None, None);

    let iters = 5;
    let mut wall_sum = 0.0_f64;
    let cpu_start = process_cpu_ms();
    for _ in 0..iters {
        let t0 = Instant::now();
        let _ = read_crop(&crop, &det_cold, rx as i32, ry as i32, scale, "raw", Some(2), None, None);
        wall_sum += t0.elapsed().as_secs_f64() * 1000.0;
    }
    let cpu_ms = (process_cpu_ms() - cpu_start) / (iters as f64);
    let wall_ms = wall_sum / (iters as f64);

    println!("RUST_BENCHMARK cold_init_plus_detect_ms={cold_ms:.1} warm_ocr_wall_ms={wall_ms:.1} warm_ocr_cpu_ms={cpu_ms:.1} lines={}", warm_lines.len());
    Ok(())
}

fn check_single_instance() -> bool {
    unsafe {
        let name = wide("Local\\lolchat-overlay");
        let _h = CreateMutexW(None, false, PCWSTR(name.as_ptr()));
        GetLastError() != ERROR_ALREADY_EXISTS
    }
}

fn extract_hotkeys(cfg: &Value) -> HashMap<String, String> {
    let mut out = HashMap::new();
    if let Some(obj) = cfg["hotkeys"].as_object() {
        for (k, v) in obj {
            if let Some(s) = v.as_str() {
                if !s.trim().is_empty() {
                    out.insert(k.clone(), s.trim().to_string());
                }
            }
        }
    }
    out
}

/// Top-left of the monitor being captured, in screen pixels (engine positions are relative to it).
fn capture_monitor_origin(cfg: &Value) -> (i32, i32) {
    let mons = list_monitors();
    let mon = cfg["capture"]["monitor"].as_u64().unwrap_or(1) as usize;
    mons.get(mon.saturating_sub(1).min(mons.len().saturating_sub(1))).map(|m| (m.left, m.top)).unwrap_or((0, 0))
}

fn follow_chat(ov: &Overlay, cfg: &Value, gp: &GamePos) {
    if !cfg["overlay"]["auto_position"].as_bool().unwrap_or(true) {
        return;
    }
    let w = ov.width();
    let mons = list_monitors();
    let mon = cfg["capture"]["monitor"].as_u64().unwrap_or(1) as usize;
    let m = mons[mon.saturating_sub(1).min(mons.len().saturating_sub(1))];
    let ml = m.left;
    let mt = m.top;
    let mw = m.width as i32;
    let mh = m.height as i32;
    let gap = 16_i32;

    if !gp.is_game {
        let lobby_gap = 6_i32;
        if gp.bottom + lobby_gap + 64 <= mh - 40 {
            ov.place(ml + gp.x, mt + gp.bottom + lobby_gap, "top");
        } else if gp.top >= 80 {
            ov.place(ml + gp.x, mt + gp.top - gap, "bottom");
        } else if gp.x + gp.width + gap + w <= mw {
            ov.place(ml + gp.x + gp.width + gap, mt + gp.bottom, "bottom");
        } else {
            ov.place(ml + gp.x, mt + gp.bottom, "bottom");
        }
        return;
    }

    if let Some((x, y)) = gp.tft_spot {
        ov.place(ml + x, mt + y, "bottom");
        return;
    }
    let side = cfg["overlay"]["auto_side"].as_str().unwrap_or("above");
    if side == "below" {
        let gap_b = (gp.pitch * 4.2).round() as i32;
        if gp.bottom + gap_b + 80 <= mh {
            ov.place(ml + gp.x, mt + gp.bottom + gap_b, "top");
        } else {
            let y = gp.rect_top - (gp.pitch * 0.5).round() as i32;
            ov.place(ml + gp.x, mt + y, "bottom");
        }
    } else {
        let y = gp.rect_top - (gp.pitch * 0.5).round() as i32;
        if y >= 80 {
            ov.place(ml + gp.x, mt + y, "bottom");
        } else {
            let gap_b = (gp.pitch * 4.2).round() as i32;
            ov.place(ml + gp.x, mt + gp.bottom + gap_b, "top");
        }
    }
}

fn set_dragged(c: &mut Value, x: i32, y: i32) {
    if !c["overlay"].is_object() {
        c["overlay"] = json!({});
    }
    c["overlay"]["x"] = json!(x);
    c["overlay"]["y"] = json!(y);
    c["overlay"]["auto_position"] = Value::Bool(false);
}

struct AppRuntime {
    cfg: Value,
    source: Arc<dyn FrameSource>,
    overlay: Overlay,
    /// the timers, in their own box under the game clock
    timer_box: Overlay,
    tray: Option<Tray>,
    hotkeys: Option<Hotkeys>,
    hotkey_tx: Sender<String>,
    hotkey_rx: Receiver<String>,
    drag_rx: mpsc::Receiver<(i32, i32)>,
    tray_rx: Receiver<TrayAction>,
    engine_rx: Receiver<EngineEvent>,
    engine_handle: EngineHandle,
    /// for starting the engine again after a crash
    engine_tx: Sender<EngineEvent>,
    engine_restarts: u32,
    replay: bool,
    ui_action_rx: mpsc::Receiver<UiAction>,
    book: Arc<PhraseBook>,
    paused: bool,
    status_key: String,
    move_mode: bool,
    last_game_pos: Option<GamePos>,
    started_at: Instant,
    quit_after: Option<f64>,
    snapshot: Option<PathBuf>,
    should_quit: bool,
    pending_open_recap: bool,
    pending_open_report: bool,
    pending_show_settings: bool,
    /// the settings window is open (it closes for the game, to free its memory, and comes back after)
    ui_open: bool,
    ui_minimized: bool,
    /// asks the window to close: a game started
    close_ui: bool,
    /// the window was closed for a game: bring it back (minimized or not, as it was) when the game ends
    closed_for_game: Option<bool>,
    /// chat picture whose overlay picture is still to be saved
    pending_overlay_pic: Option<String>,
    /// the engine's last timer list: kept between its updates (it sends one per chat read, slower than this
    /// window's ticks), so the timer box does not blink off when a tick has no new list
    last_timers: Vec<ld_core::timers::TimerView>,
    reopen_minimized: Option<bool>,
    /// a recap that came while the window was closed
    pending_recap: Option<ld_core::phrases::Recap>,
    /// the AI summary of the last game's chat, and whether it came while the window was closed (to open it)
    last_summary: Option<ld_core::phrases::ChatSummary>,
    pending_summary: bool,
}

/// The screen (or a replay video) for the engine; kept by the app so a new engine can be started on it.
struct SharedSource(Arc<dyn FrameSource>);
impl FrameSource for SharedSource {
    fn size(&self) -> (usize, usize) {
        self.0.size()
    }
    fn left_top(&self) -> (i32, i32) {
        self.0.left_top()
    }
    fn grab(&self, rect: Option<(usize, usize, usize, usize)>) -> Frame {
        self.0.grab(rect)
    }
    fn is_ended(&self) -> bool {
        self.0.is_ended()
    }
    fn video_time(&self) -> Option<f64> {
        self.0.video_time()
    }
}

impl AppRuntime {
    /// The engine stopped by itself (a crash; the panic hook logged it): start a new one on the same screen with the
    /// current settings, so translation and timers come back. At most 5 times, so a crash that repeats does not loop.
    fn restart_engine_if_crashed(&mut self) {
        if self.replay || !self.engine_handle.stopped_by_itself() || self.engine_restarts >= 5 {
            return;
        }
        self.engine_restarts += 1;
        logger::error(&format!("engine stopped unexpectedly: starting it again ({} of 5)", self.engine_restarts));
        self.engine_handle = EngineHandle::spawn(
            self.cfg.clone(),
            Box::new(SharedSource(self.source.clone())),
            self.book.clone(),
            self.engine_tx.clone(),
            false,
        );
        if self.paused {
            let _ = self.engine_handle.cmd_tx.send(EngineCommand::TogglePause);
        }
    }

    /// Something needs the settings window: the player asked for it, a recap came, or a game it was closed for ended.
    fn wants_window(&self) -> bool {
        self.pending_show_settings || self.pending_open_recap || self.pending_open_report
            || self.pending_recap.is_some() || self.pending_summary || self.reopen_minimized.is_some()
    }

    fn drain(&mut self, mut settings: Option<&mut SettingsApp>, ctx: Option<&egui::Context>) {
        self.restart_engine_if_crashed();
        while let Ok((x, y)) = self.drag_rx.try_recv() {
            set_dragged(&mut self.cfg, x, y);
            if let Some(app) = settings.as_deref_mut() {
                set_dragged(&mut app.cfg, x, y);
                set_dragged(&mut app.saved_cfg, x, y);
            }
        }
        // 1. Engine events
        let mut latest_timers = None;
        while let Ok(ev) = self.engine_rx.try_recv() {
            match ev {
                EngineEvent::Line(line) => {
                    self.overlay.add_line(line);
                }
                EngineEvent::Timers(ts) => {
                    latest_timers = Some(ts);
                }
                EngineEvent::ClockSpot(spot) => {
                    let (ml, mt) = capture_monitor_origin(&self.cfg);
                    self.timer_box.place_under_clock(ml + spot.right, mt + spot.below);
                }
                EngineEvent::Status(s) => {
                    self.status_key = s.clone();
                    self.overlay.set_status(&s);
                    if let Some(ref mut tray) = self.tray {
                        let _ = tray.set_status(&s);
                    }
                    if let Some(&mut ref mut app) = settings {
                        app.status_text = t(&s);
                    }
                }
                EngineEvent::InGame(gp) => {
                    match gp {
                        Some(pos) => {
                            follow_chat(&self.overlay, &self.cfg, &pos);
                            let entering = pos.is_game && !self.last_game_pos.as_ref().map(|p| p.is_game).unwrap_or(false);
                            if entering && self.ui_open && self.closed_for_game.is_none() {
                                self.close_ui = true;
                            }
                            self.last_game_pos = Some(pos);
                            self.overlay.set_in_game(Some(true), false);
                            self.timer_box.set_in_game(Some(true), false);
                        }
                        None => {
                            let was_lobby = self
                                .last_game_pos
                                .as_ref()
                                .map(|p| !p.is_game)
                                .unwrap_or(false);
                            if self.last_game_pos.as_ref().map(|p| p.is_game).unwrap_or(false) {
                                if let Some(min) = self.closed_for_game.take() {
                                    self.reopen_minimized = Some(min);
                                }
                            }
                            self.last_game_pos = None;
                            self.overlay.set_in_game(Some(false), was_lobby);
                            self.timer_box.set_in_game(Some(false), false);
                        }
                    }
                }
                EngineEvent::GameOver => {
                    self.overlay.game_over();
                    self.timer_box.game_over();
                    self.last_timers.clear();
                    if let Some(min) = self.closed_for_game.take() {
                        self.reopen_minimized = Some(min);
                    }
                }
                EngineEvent::Recap(recap) => {
                    if let Some(&mut ref mut app) = settings {
                        app.open_recap(Some(recap));
                    } else {
                        self.pending_recap = Some(recap);
                    }
                }
                EngineEvent::Summary(sum) => {
                    use ld_core::phrases::ChatSummary;
                    let done = !matches!(sum, ChatSummary::Writing);
                    self.last_summary = Some(sum.clone());
                    if let Some(&mut ref mut app) = settings {
                        app.set_summary(Some(sum), done);
                    } else if done {
                        self.pending_summary = true;
                    }
                }
                EngineEvent::OverlayPic(name) => {
                    self.pending_overlay_pic = Some(name);
                }
                EngineEvent::VideoEnded => {
                    self.finish_before_quit();
                    self.should_quit = true;
                }
            }
        }
        if let Some(ts) = latest_timers {
            self.last_timers = ts;
        }
        let latest_timers = self.last_timers.clone();
        self.timer_box.refresh(latest_timers.clone());
        self.overlay.refresh(latest_timers);
        if let Some(name) = self.pending_overlay_pic.take() {
            let _ = self.overlay.save_snapshot(&chat_pics::overlay_path(&name));
        }

        // 2. Tray & Hotkeys
        let mut actions: Vec<TrayAction> = Vec::new();
        while let Ok(a) = self.tray_rx.try_recv() {
            actions.push(a);
        }
        while let Ok(hk) = self.hotkey_rx.try_recv() {
            match hk.as_str() {
                "toggle_overlay" => actions.push(TrayAction::ToggleOverlay),
                "pause" => actions.push(TrayAction::Pause),
                "move_mode" => actions.push(TrayAction::Move),
                "recalibrate" => actions.push(TrayAction::MarkChat),
                "quit" => actions.push(TrayAction::Quit),
                _ => {}
            }
        }
        while let Ok(ua) = self.ui_action_rx.try_recv() {
            match ua {
                UiAction::Saved(new_cfg) => {
                    self.apply_new_config(new_cfg);
                }
                UiAction::ToggleMoveMode => actions.push(TrayAction::Move),
                UiAction::Recalibrate => actions.push(TrayAction::Redetect),
                UiAction::MarkChat => actions.push(TrayAction::MarkChat),
                UiAction::OpenRecap => actions.push(TrayAction::Recap),
                UiAction::Quit => actions.push(TrayAction::Quit),
            }
        }

        for act in actions {
            match act {
                TrayAction::Settings => {
                    self.pending_show_settings = true;
                }
                TrayAction::Recap => {
                    self.pending_open_recap = true;
                }
                TrayAction::Report => {
                    self.pending_open_report = true;
                }
                TrayAction::ToggleOverlay => {
                    let vis = self.overlay.toggle_visible();
                    if self.timer_box.toggle_visible() != vis {
                        self.timer_box.toggle_visible();
                    }
                    if let Some(ref mut tray) = self.tray {
                        let _ = tray.set_overlay_shown(vis);
                    }
                }
                TrayAction::Pause => {
                    self.paused = !self.paused;
                    let _ = self.engine_handle.cmd_tx.send(EngineCommand::TogglePause);
                    if let Some(ref mut tray) = self.tray {
                        let _ = tray.set_paused(self.paused);
                    }
                }
                TrayAction::Move => {
                    let (mm, _) = self.overlay.toggle_move_mode();
                    self.move_mode = mm;
                    if let Some(&mut ref mut app) = settings {
                        app.move_mode_active = mm;
                    }
                }
                TrayAction::Redetect => {
                    let _ = self.engine_handle.cmd_tx.send(EngineCommand::Redetect);
                }
                TrayAction::MarkChat => {
                    let mons = list_monitors();
                    let mon = self.cfg["capture"]["monitor"].as_u64().unwrap_or(1) as usize;
                    let m = mons[mon.saturating_sub(1).min(mons.len().saturating_sub(1))];
                    let frame = self.source.grab(None);
                    let tx = self.engine_handle.cmd_tx.clone();
                    let sh = frame.height;
                    let _ = start_calibration(
                        frame,
                        (m.left, m.top, m.width as i32, m.height as i32),
                        move |rect| {
                            if let Some(r) = rect {
                                let reg = region_from_rect(r, sh);
                                let _ = tx.send(EngineCommand::SetRegion(reg));
                            }
                        },
                    );
                }
                TrayAction::Quit => {
                    self.finish_before_quit();
                    self.should_quit = true;
                }
            }
        }

        if let Some(app) = settings {
            if let Some(r) = self.pending_recap.take() {
                app.open_recap(Some(r));
            }
            if self.pending_summary {
                self.pending_summary = false;
                app.set_summary(self.last_summary.clone(), true);
            }
            if self.pending_open_recap {
                self.pending_open_recap = false;
                let last = self.book.last();
                app.open_recap(last);
                app.set_summary(self.last_summary.clone(), false);
            }
            if self.pending_open_report {
                self.pending_open_report = false;
                app.report.open_fresh();
            }
            if self.pending_show_settings {
                self.pending_show_settings = false;
                if let Some(c) = ctx {
                    c.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    c.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    c.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
            }
        }

        if let Some(qa) = self.quit_after {
            if self.started_at.elapsed().as_secs_f64() >= qa {
                self.finish_before_quit();
                self.should_quit = true;
            }
        }
    }

    fn apply_new_config(&mut self, new_cfg: Value) {
        let old_mon = self.cfg["capture"]["monitor"].as_u64();
        self.cfg = new_cfg.clone();
        self.overlay.apply_settings(&self.cfg);
        self.timer_box.apply_settings(&self.cfg);
        if let Some(ref gp) = self.last_game_pos {
            follow_chat(&self.overlay, &self.cfg, gp);
        }
        let hk_map = extract_hotkeys(&self.cfg);
        if let Some(ref mut tray) = self.tray {
            let _ = tray.rebuild(&hk_map);
        }
        self.hotkeys.take();
        self.hotkeys = Some(Hotkeys::start(hk_map, self.hotkey_tx.clone()));
        let new_mon = self.cfg["capture"]["monitor"].as_u64();
        if !self.replay && new_mon != old_mon {
            // another screen to read: a new engine on it (the old one reads only the screen it started on)
            logger::info(&format!("capture monitor changed to {}: reading that screen now", new_mon.unwrap_or(1)));
            self.engine_handle.stop();
            self.source = Arc::new(ScreenSource::new(new_mon.unwrap_or(1) as usize));
            self.engine_handle = EngineHandle::spawn(
                new_cfg,
                Box::new(SharedSource(self.source.clone())),
                self.book.clone(),
                self.engine_tx.clone(),
                false,
            );
            if self.paused {
                let _ = self.engine_handle.cmd_tx.send(EngineCommand::TogglePause);
            }
            return;
        }
        let _ = self.engine_handle.cmd_tx.send(EngineCommand::UpdateConfig(new_cfg));
    }

    fn finish_before_quit(&self) {
        if let Some(ref snap) = self.snapshot {
            let _ = self.overlay.save_snapshot(snap);
        }
    }
}

fn main() {
    unsafe {
        use windows::Win32::UI::HiDpi::{
            SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        };
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    let args = parse_args();
    if args.help {
        println!("{APP_NAME} {VERSION}");
        println!("Usage: LanguageDiff.exe [--replay <video> --start <secs> --quit-after <secs> --snapshot <path>] [--benchmark] [--help]");
        return;
    }

    if args.benchmark {
        if let Err(e) = run_benchmark(args.save_bench_png.as_deref()) {
            eprintln!("Benchmark failed: {e}");
            std::process::exit(1);
        }
        return;
    }

    if args.replay.is_none() && !check_single_instance() {
        let cfg = load();
        set_language(cfg["app"]["ui_language"].as_str().unwrap_or("auto"));
        let msg = wide(&t("LanguageDiff is already running: look for its icon in the tray (bottom right)."));
        let title = wide(APP_NAME);
        unsafe {
            MessageBoxW(HWND::default(), PCWSTR(msg.as_ptr()), PCWSTR(title.as_ptr()), MB_OK | MB_ICONINFORMATION);
        }
        return;
    }

    let cfg = load();
    set_language(cfg["app"]["ui_language"].as_str().unwrap_or("auto"));
    logger::init(
        cfg["debug_log"].as_bool().unwrap_or(true),
        args.replay.is_some(),
    );
    logger::info(&format!("Starting {APP_NAME} {VERSION}"));
    // a crash in any thread goes into the log (the app has no console to print it to), so bug reports show it
    // made-up words and misspellings stay out of the phrase recap
    ld_core::phrases::set_word_check(ld_win::spell::is_word);
    std::panic::set_hook(Box::new(|info| {
        let thread = std::thread::current();
        logger::error(&format!("crash in thread {}: {info}", thread.name().unwrap_or("unnamed")));
    }));

    set_below_normal();
    limit();
    keep_limited(60.0);

    let mons = list_monitors();
    let screen_desc = mons
        .iter()
        .enumerate()
        .map(|(i, m)| format!("#{}: {}x{}@{},{}", i + 1, m.width, m.height, m.left, m.top))
        .collect::<Vec<_>>()
        .join("; ");
    let info_text = system_info(&screen_desc, "none");

    let mon_idx = cfg["capture"]["monitor"].as_u64().unwrap_or(1) as usize;
    let active_mon = mons[mon_idx.saturating_sub(1).min(mons.len().saturating_sub(1))];
    let fps = cfg["capture"]["fps"].as_f64().unwrap_or(2.0).max(1.0) as u32;

    let src: Arc<dyn FrameSource> = if let Some(ref vid) = args.replay {
        Arc::new(
            VideoSource::new(vid, args.start, fps).unwrap_or_else(|e| {
                eprintln!("VideoSource error: {e}");
                std::process::exit(1);
            }),
        )
    } else {
        Arc::new(ScreenSource::new(mon_idx))
    };

    // the dragged overlay's place: saved by itself (the rest of the settings as they are on disk), and told to the
    // app so its copy of the settings, and the settings window's, have it too
    let (drag_tx, drag_rx) = mpsc::channel::<(i32, i32)>();
    let overlay = Overlay::new(
        &cfg,
        (
            active_mon.left,
            active_mon.top,
            active_mon.width as i32,
            active_mon.height as i32,
        ),
        move |x, y| {
            let _ = ld_core::config::update(|c| set_dragged(c, x, y));
            let _ = drag_tx.send((x, y));
        },
    )
    .expect("create overlay");
    let timer_box = Overlay::new_timer_box(
        &cfg,
        (active_mon.left, active_mon.top, active_mon.width as i32, active_mon.height as i32),
    )
    .expect("create timer box");

    let (tray_tx, tray_rx) = unbounded();
    let hk_map = extract_hotkeys(&cfg);
    let tray = if args.replay.is_some() {
        None
    } else {
        match Tray::new(&hk_map, tray_tx.clone()) {
            Ok(t) => Some(t),
            Err(e) => {
                logger::warn(&format!("Tray icon unavailable: {e}"));
                None
            }
        }
    };

    let (hotkey_tx, hotkey_rx) = unbounded();
    let hotkeys = if args.replay.is_none() {
        Some(Hotkeys::start(hk_map, hotkey_tx.clone()))
    } else {
        None
    };

    let book = Arc::new(PhraseBook::open(phrasebook_path()));
    let (engine_tx, engine_rx) = unbounded();
    let engine_handle = EngineHandle::spawn(
        cfg.clone(),
        Box::new(SharedSource(src.clone())),
        book.clone(),
        engine_tx.clone(),
        args.replay.is_some(),
    );

    let (ui_action_tx, ui_action_rx) = mpsc::channel();
    let runtime = Rc::new(RefCell::new(AppRuntime {
        cfg: cfg.clone(),
        source: src,
        overlay,
        timer_box,
        tray,
        hotkeys,
        hotkey_tx,
        hotkey_rx,
        drag_rx,
        tray_rx,
        engine_rx,
        engine_handle,
        engine_tx,
        engine_restarts: 0,
        replay: args.replay.is_some(),
        ui_action_rx,
        book: book.clone(),
        paused: false,
        status_key: "starting".to_string(),
        move_mode: false,
        last_game_pos: None,
        started_at: Instant::now(),
        quit_after: args.quit_after,
        snapshot: args.snapshot,
        should_quit: false,
        pending_open_recap: false,
        pending_open_report: false,
        pending_show_settings: false,
        ui_open: false,
        ui_minimized: false,
        close_ui: false,
        closed_for_game: None,
        pending_overlay_pic: None,
        last_timers: Vec::new(),
        reopen_minimized: None,
        pending_recap: None,
        last_summary: None,
        pending_summary: false,
    }));

    if args.replay.is_some() {
        run_headless_loop(&runtime);
    } else {
      // The settings window closes while a game is on, so its graphics memory is free for the game: the
      // windowless loop keeps the overlay, tray and hotkeys going, and the window comes back after the game.
      let mut start_minimized = false;
      loop {
        let stop_bg = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stop_bg_c = stop_bg.clone();

        let mut viewport = egui::ViewportBuilder::default()
            .with_title(t("LanguageDiff — Settings"))
            .with_inner_size([740.0, 660.0])
            .with_min_inner_size([620.0, 520.0]);
        if let Some(pos) = ld_ui::winpos::get("settings") {
            viewport = viewport.with_position(pos);
        }
        if let Some(icon) = load_app_icon_rgba() {
            viewport = viewport.with_icon(Arc::new(icon));
        }

        let native_opts = eframe::NativeOptions {
            viewport,
            ..Default::default()
        };

        let rt_ui = runtime.clone();
        let cfg = runtime.borrow().cfg.clone();
        let (book, info_text, ui_action_tx) = (book.clone(), info_text.clone(), ui_action_tx.clone());
        let mut first_frame = true;
        let mut closing_for_game = false;
        let _ = eframe::run_native(
            "LanguageDiff",
            native_opts,
            Box::new(move |cc| {
                let wake_ctx = cc.egui_ctx.clone();
                std::thread::Builder::new()
                    .name("lolchat-wake".to_string())
                    .spawn(move || {
                        while !stop_bg_c.load(std::sync::atomic::Ordering::Relaxed) {
                            std::thread::sleep(Duration::from_millis(160));
                            wake_ctx.request_repaint();
                        }
                    })
                    .ok();

                let tick = Box::new(move |ctx: &egui::Context, app: &mut SettingsApp| {
                    if let Ok(mut rt) = rt_ui.try_borrow_mut() {
                        if closing_for_game {
                            // frames still run until the window is gone: keep the "closed for the game" mark,
                            // or the loop below takes the close for the player's and quits the app
                            rt.drain(Some(app), Some(ctx));
                            return;
                        }
                        if std::mem::take(&mut first_frame) && start_minimized {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                        }
                        rt.ui_open = true;
                        rt.ui_minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
                        // open: nothing to bring back after the game (also when opened from the tray mid-game)
                        rt.closed_for_game = None;
                        rt.reopen_minimized = None;
                        let t0 = std::time::Instant::now();
                        rt.drain(Some(app), Some(ctx));
                        let ms = t0.elapsed().as_millis();
                        if ms >= 1000 {
                            logger::warn(&format!("slow update: {ms} ms"));
                        }
                        if rt.should_quit {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        } else if std::mem::take(&mut rt.close_ui) && app.close_for_game() {
                            rt.closed_for_game = Some(rt.ui_minimized);
                            closing_for_game = true;
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    }
                });
                Ok(Box::new(SettingsApp::new(
                    cfg,
                    book,
                    info_text,
                    ui_action_tx,
                    Some(tick),
                )))
            }),
        );
        stop_bg.store(true, std::sync::atomic::Ordering::Relaxed);
        runtime.borrow_mut().ui_open = false;
        if runtime.borrow().should_quit || runtime.borrow().closed_for_game.is_none() {
            break; // closed by the player: quit, as before
        }
        logger::info("Settings window closed for the game");
        run_headless_until(&runtime, |rt| rt.should_quit || rt.wants_window());
        let mut rt = runtime.borrow_mut();
        if rt.should_quit {
            break;
        }
        let asked = rt.pending_show_settings || rt.pending_open_recap || rt.pending_open_report;
        start_minimized = !asked && rt.reopen_minimized.unwrap_or(false);
        logger::info("Settings window back");
        rt.reopen_minimized = None;
      }
    }

    {
        let mut rt = runtime.borrow_mut();
        rt.finish_before_quit();
        rt.engine_handle.stop();
        rt.hotkeys.take();
    }
    logger::info("Exited cleanly");
}

fn run_headless_loop(runtime: &Rc<RefCell<AppRuntime>>) {
    run_headless_until(runtime, |rt| rt.should_quit);
}

/// Feeds the overlay, tray and hotkeys without the settings window, until `done` says to stop.
fn run_headless_until(runtime: &Rc<RefCell<AppRuntime>>, done: impl Fn(&AppRuntime) -> bool) {
    unsafe {
        let hwnd = runtime.borrow().overlay.hwnd();
        let timer_id = SetTimer(hwnd, 1, 120, None);
        let mut msg = MSG::default();
        loop {
            match GetMessageW(&mut msg, HWND::default(), 0, 0).0 {
                -1 => break,
                // a quit message left by the settings window's loop when it closed: not ours, keep going
                0 => continue,
                _ => {}
            }
            let mut stop = false;
            if msg.message == WM_TIMER {
                let mut rt = runtime.borrow_mut();
                let t0 = std::time::Instant::now();
                rt.drain(None, None);
                let ms = t0.elapsed().as_millis();
                if ms >= 1000 {
                    logger::warn(&format!("slow update without the window: {ms} ms"));
                }
                stop = done(&rt);
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
            if stop {
                break;
            }
        }
        if timer_id != 0 {
            let _ = KillTimer(hwnd, timer_id);
        }
    }
}
