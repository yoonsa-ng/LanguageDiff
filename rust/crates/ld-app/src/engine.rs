use crossbeam_channel::{Receiver, Sender};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::logger;
use ld_core::classify::{LineInfo, Roster};
use ld_core::dedupe::{ts_secs, LineTracker, TrackedLine};
use ld_core::langdetect::{base, detect};
use ld_core::lobby::LobbyChat;
use ld_core::phrases::{ChatSummary, PhraseBook, Recap};
use ld_core::timers::{TimerView, Timers};
use ld_core::tone::{tag, TiltRadar};
use ld_translate::Translator;
use ld_vision::capture::{Frame, FrameSource};
use ld_vision::detect::{detect_chat, ChatRegion};
use ld_vision::lobby_win::{chat_rect, client_rect, read_lines as read_lobby_lines};
use ld_vision::ocr::set_scripts;
use ld_vision::pipeline::{read_crop, read_crop_rows};
use ld_vision::scoreboard::{area_rect, read_scoreboard, Scoreboard};
use ld_win::gamewin::{game_foreground, game_minimized, game_open, game_rect};
use ld_win::overlay::OverlayLine;

const BOTTOM_LINES: usize = 6;
/// A full read of the whole chat box this often, to pick up lines every faster read missed.
const FULL_EVERY: f64 = 12.0;
/// After the chat changes, keep reading this long: the newest line is often misread at first.
const RECHECK_SECS: f64 = 8.0;
/// TFT: how often to look for its round tracker / shop bar, and how long without them means the game is over
const TFT_VIEW_EVERY: f64 = 2.0;
const TFT_GONE_SECS: f64 = 20.0;
const DETECT_EVERY: f64 = 3.0;

/// Two chat times that differ in exactly one digit ("00:36" / "00:33", "01:58" / "09:58").
fn one_digit_off(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.chars().zip(b.chars()).filter(|(x, y)| x != y).count() == 1
}
/// Chat silent this long while confirmed: look once whether the player moved the chat box (HUD editing).
const KEEP_WARM_EVERY: f64 = 40.0;
const CLOCK_RETRY: f64 = 10.0;
const PERF_EVERY: f64 = 30.0;

#[derive(Debug, Clone)]
pub enum EngineCommand {
    TogglePause,
    Redetect,
    SetRegion(ChatRegion),
    UpdateConfig(Value),
    Stop,
}

#[derive(Debug, Clone)]
pub struct GamePos {
    pub is_game: bool,
    pub x: i32,
    pub width: i32,
    pub bottom: i32,
    #[allow(dead_code)]
    pub top: i32,
    pub rect_top: i32,
    pub pitch: f64,
    /// TFT: the overlay's bottom-left corner, in the empty space under the trait list (the chat box can be
    /// anywhere, and the space around it is the game's)
    pub tft_spot: Option<(i32, i32)>,
}

/// TFT's free space at the bottom left of the game, under the traits and left of the shop.
fn tft_spot(g_rect: Option<(i32, i32, i32, i32)>) -> Option<(i32, i32)> {
    let gr = g_rect.filter(|_| ld_vision::detect::is_tft())?;
    Some((gr.0 + (gr.2 as f64 * 0.01) as i32, gr.1 + (gr.3 as f64 * 0.97) as i32))
}

#[derive(Debug, Clone)]
pub enum EngineEvent {
    Line(OverlayLine),
    Timers(Vec<TimerView>),
    Status(String),
    InGame(Option<GamePos>),
    GameOver,
    Recap(Recap),
    /// the AI summary of the game's chat: Writing at game over, then the text (or why there is none)
    Summary(ChatSummary),
    VideoEnded,
    /// where the timer box goes (under the game clock), in pixels of the captured monitor
    ClockSpot(ld_vision::clock::ClockSpot),
    /// save a picture of the overlay next to this chat picture (file name of the chat picture)
    OverlayPic(String),
}

pub struct EngineHandle {
    pub cmd_tx: Sender<EngineCommand>,
    join: Option<std::thread::JoinHandle<()>>,
}

impl EngineHandle {
    pub fn spawn(
        cfg: Value,
        source: Box<dyn FrameSource>,
        book: Arc<PhraseBook>,
        event_tx: Sender<EngineEvent>,
        replay_mode: bool,
    ) -> Self {
        let (cmd_tx, cmd_rx) = crossbeam_channel::unbounded();
        let join = std::thread::Builder::new()
            .name("lolchat-engine".to_string())
            .spawn(move || {
                run_loop(cfg, source, book, cmd_rx, event_tx, replay_mode);
            })
            .expect("spawn engine thread");
        Self {
            cmd_tx,
            join: Some(join),
        }
    }

    /// The engine thread ended without being told to stop (it only does that on a crash, or when a replay ends).
    pub fn stopped_by_itself(&self) -> bool {
        self.join.as_ref().is_some_and(|j| j.is_finished())
    }

    pub fn stop(&mut self) {
        let _ = self.cmd_tx.send(EngineCommand::Stop);
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

fn parse_scripts(cfg: &Value) -> Vec<String> {
    cfg["languages"]["read"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_else(|| vec!["latin".to_string()])
}

/// Looks for the chat in one side of the game window (`right`: where players who moved it put it). Only that
/// part of the screen is captured.
/// A line that shows the chat is really there: it has a timestamp, or (chat without timestamps) it reads as a
/// chat line.
fn is_real(l: &ld_vision::pipeline::PipelineLine, no_stamps: bool) -> bool {
    if no_stamps {
        l.info.cls_str() != "other"
    } else {
        l.ts.is_some()
    }
}

fn find_chat_side(
    source: &dyn FrameSource,
    mon_sz: (usize, usize),
    gr: (i32, i32, i32, i32),
    threads: Option<usize>,
    use_help: bool,
    right: bool,
) -> Option<ld_vision::detect::ChatRegion> {
    let (bx, by, bw, bh) =
        if right { ld_vision::detect::game_search_box_right(gr) } else { ld_vision::detect::game_search_box(gr) };
    if bx < 0 || by < 0 || bw <= 0 || bh <= 0 {
        return None;
    }
    let mut frame = Frame::zeros(mon_sz.0, mon_sz.1);
    frame.blit_at(bx as usize, by as usize, &source.grab(Some((bx as usize, by as usize, bw as usize, bh as usize))));
    ld_vision::detect::detect_chat_side(&frame, None, threads, None, Some(gr), use_help, right)
}

fn build_timers(cfg: &Value, clock: impl Fn() -> f64 + Send + Sync + 'static) -> Timers {
    let spells = match &cfg["timers"]["spells"] {
        Value::Array(arr) => Some(
            arr.iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .collect(),
        ),
        _ => None,
    };
    let mut overrides = HashMap::new();
    if let Some(obj) = cfg["timers"]["overrides"].as_object() {
        for (k, v) in obj {
            if let Some(s) = v.as_f64() {
                overrides.insert(k.clone(), s);
            }
        }
    }
    let flash_secs = cfg["timers"]["flash_seconds"].as_f64().unwrap_or(300.0);
    Timers::new(spells, overrides, flash_secs, clock)
}

fn text_mask_for(crop: &Frame) -> Vec<u8> {
    if crop.is_empty() {
        return Vec::new();
    }
    // bright pixels: the HSV value is just the largest of the three colours, so no full HSV conversion
    crop.bgr
        .chunks_exact(3)
        .map(|p| if p[0].max(p[1]).max(p[2]) >= 150 { 255 } else { 0 })
        .collect()
}

fn mask_diff_pct(a: &[u8], b: &[u8]) -> f64 {
    if a.len() != b.len() || a.is_empty() {
        return 100.0;
    }
    let diff = a.iter().zip(b).filter(|(x, y)| x != y).count();
    (diff as f64) * 100.0 / (a.len() as f64)
}

fn row_profile_shifted(prev: &[u8], cur: &[u8], w: usize, h: usize, pitch: f64) -> Option<i32> {
    if prev.len() != cur.len() || w == 0 || h < 8 {
        return None;
    }
    let row_energy = |m: &[u8]| -> Vec<f64> {
        (0..h)
            .map(|r| {
                let s = r * w;
                m[s..s + w].iter().filter(|&&v| v > 0).count() as f64
            })
            .collect()
    };
    let rp = row_energy(prev);
    let rc = row_energy(cur);
    let max_shift = ((4.0 * pitch) as usize).min(h / 2);
    let mut best_shift = 0_i32;
    let mut best_score = f64::NEG_INFINITY;
    for s in 0..=max_shift {
        let len = h - s;
        if len < 6 {
            continue;
        }
        let mut dot = 0.0_f64;
        let mut np = 0.0_f64;
        let mut nc = 0.0_f64;
        for i in 0..len {
            let a = rp[i + s];
            let b = rc[i];
            dot += a * b;
            np += a * a;
            nc += b * b;
        }
        if np < 10.0 || nc < 10.0 {
            continue;
        }
        let corr = dot / (np.sqrt() * nc.sqrt());
        if corr > best_score {
            best_score = corr;
            best_shift = s as i32;
        }
    }
    if best_score > 0.72 {
        Some(best_shift)
    } else {
        None
    }
}

fn tab_key_down() -> bool {
    #[cfg(target_os = "windows")]
    unsafe {
        use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_TAB};
        (GetAsyncKeyState(VK_TAB.0 as i32) as u16 & 0x8000) != 0
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

fn load_saved_region(cfg: &Value, w: usize, h: usize) -> Option<ChatRegion> {
    let key = calibration_key(w, h);
    let entry = cfg["calibration"].get(&key)?;
    serde_json::from_value::<ChatRegion>(entry.clone()).ok()
}

/// The saved chat place for this screen size; TFT's apart from League's (its chat box can be anywhere).
fn calibration_key(w: usize, h: usize) -> String {
    if ld_vision::detect::is_tft() { format!("tft-{w}x{h}") } else { format!("{w}x{h}") }
}

fn save_region_cfg(cfg: &mut Value, w: usize, h: usize, r: &ChatRegion) {
    let key = calibration_key(w, h);
    if !cfg["calibration"].is_object() {
        cfg["calibration"] = json!({});
    }
    if let Ok(v) = serde_json::to_value(r) {
        cfg["calibration"][key.clone()] = v.clone();
        // only the calibration: the engine's copy of the other settings may be older than what is on disk
        let _ = ld_core::config::update(|disk| {
            if !disk["calibration"].is_object() {
                disk["calibration"] = json!({});
            }
            disk["calibration"][key] = v;
        });
    }
}

fn run_loop(
    mut cfg: Value,
    source: Box<dyn FrameSource>,
    book: Arc<PhraseBook>,
    cmd_rx: Receiver<EngineCommand>,
    event_tx: Sender<EngineEvent>,
    replay_mode: bool,
) {
    // LD_CRASH_ENGINE_ONCE=1: the first engine crashes at once, to try the crash log and the restart
    static CRASHED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if std::env::var_os("LD_CRASH_ENGINE_ONCE").is_some() && !CRASHED.swap(true, std::sync::atomic::Ordering::SeqCst) {
        panic!("test crash (LD_CRASH_ENGINE_ONCE)");
    }
    set_scripts(&parse_scripts(&cfg));
    let t0 = Arc::new(Instant::now());
    let clk_src = t0.clone();
    let clock = move || clk_src.elapsed().as_secs_f64();

    let mut translator = Translator::from_config(&cfg);
    let mut tracker = LineTracker::new(&["player"], clock.clone());
    let mut radar = TiltRadar::new();
    let mut timers = build_timers(&cfg, clock.clone());
    let mut roster = Roster::new(2);
    let mut scoreboard = Scoreboard::new();
    let mut lobby_chat = LobbyChat::new();

    let mut paused = false;
    let mut region: Option<ChatRegion> = None;
    let mut prev_mask: Option<(Vec<u8>, usize, usize)> = None;
    let mut was_in_game = false;
    let mut tft_view_check = f64::NEG_INFINITY;
    let mut tft_seen: Option<f64> = None;
    // the game's chat, for the AI summary after it
    let mut chat_log: Vec<ld_translate::summary::ChatLine> = Vec::new();
    let mut logged_game_rect: Option<Option<(i32, i32, i32, i32)>> = None;
    let mut confirmed = false;
    let mut blind: usize = 0;
    let mut near_fails: usize = 0;
    let mut last_detect = t0.elapsed().as_secs_f64() - DETECT_EVERY;
    let mut detect_tries: u64 = 0;
    let mut last_confirm = t0.elapsed().as_secs_f64();
    // since when the confirmed chat showed no chat lines, and when it was last searched for elsewhere
    let mut silent_since: Option<f64> = None;
    let mut last_moved_check = 0.0_f64;
    // the game window the clock was found in (found once per window size), and when it was last looked for
    let mut clock_for: Option<(i32, i32, i32, i32)> = None;
    let mut guessed_for: Option<(i32, i32, i32, i32)> = None;
    let mut last_clock_try = f64::NEG_INFINITY;
    let mut last_full = t0.elapsed().as_secs_f64();
    let mut last_pic = f64::NEG_INFINITY;
    let mut last_change = f64::NEG_INFINITY;
    let mut last_warm = t0.elapsed().as_secs_f64();
    let mut last_perf = t0.elapsed().as_secs_f64();
    let mut last_sb_read = t0.elapsed().as_secs_f64() - 10.0;
    let mut last_status = String::new();
    let mut ocr_frames = 0_u64;
    // (timestamp, message) already shown: two reads of one line that the tracker kept apart show once
    let mut shown_msgs: std::collections::VecDeque<(String, String, String)> = std::collections::VecDeque::new();
    let mut ocr_ms_sum = 0.0_f64;

    let mut emit_status = |s: &str| {
        if last_status != s {
            last_status = s.to_string();
            let _ = event_tx.send(EngineEvent::Status(s.to_string()));
        }
    };

    emit_status("starting");

    loop {
        let iter_start = Instant::now();
        // Process commands
        while let Ok(cmd) = cmd_rx.try_recv() {
            match cmd {
                EngineCommand::Stop => return,
                EngineCommand::TogglePause => {
                    paused = !paused;
                    emit_status(if paused { "paused" } else { "watching chat" });
                }
                EngineCommand::Redetect => {
                    region = None;
                    prev_mask = None;
                    confirmed = false;
                    blind = 0;
                    last_detect = -DETECT_EVERY;
                    emit_status("looking for chat");
                }
                EngineCommand::SetRegion(r) => {
                    let (sw, sh) = source.size();
                    save_region_cfg(&mut cfg, sw, sh, &r);
                    tracker.pitch = r.pitch;
                    confirmed = false;
                    blind = 0;
                    region = Some(r);
                    prev_mask = None;
                    emit_status("chat found");
                }
                EngineCommand::UpdateConfig(new_cfg) => {
                    // the engine's calibration is the newest: the window's settings may have an older one
                    let calib = cfg["calibration"].take();
                    cfg = new_cfg;
                    if let Some(mine) = calib.as_object() {
                        if !cfg["calibration"].is_object() {
                            cfg["calibration"] = json!({});
                        }
                        for (k, v) in mine {
                            cfg["calibration"][k] = v.clone();
                        }
                    }
                    set_scripts(&parse_scripts(&cfg));
                    translator = Translator::from_config(&cfg);
                    timers = build_timers(&cfg, {
                        let c = t0.clone();
                        move || c.elapsed().as_secs_f64()
                    });
                    logger::set_enabled(cfg["debug_log"].as_bool().unwrap_or(true));
                }
            }
        }

        if source.is_ended() {
            let _ = event_tx.send(EngineEvent::VideoEnded);
            return;
        }

        let now = t0.elapsed().as_secs_f64();
        // "auto": pace by how long a read takes (busy at most half the time), between 2 per second and 1 every 2 seconds
        let auto_pace = !cfg["capture"]["fps"].is_number();
        let fps = cfg["capture"]["fps"].as_f64().unwrap_or(2.0).max(0.25);
        let period = Duration::from_secs_f64(1.0 / fps);

        if paused {
            emit_status("paused");
            std::thread::sleep(Duration::from_millis(200));
            continue;
        }

        if now - last_warm >= KEEP_WARM_EVERY {
            translator.keep_warm();
            last_warm = now;
        }

        let threads = Some(ld_vision::ocr::configured_threads(cfg["capture"]["ocr_threads"].as_u64()));
        // how long chat must stay quiet before looking for a moved chat box (and how often): longer is lighter
        let moved_check_after = cfg["capture"]["chat_search_secs"].as_f64().unwrap_or(45.0).clamp(20.0, 600.0);
        let max_lines = cfg["overlay"]["max_lines"].as_u64().unwrap_or(8) as usize;
        let max_lines = max_lines.max(BOTTOM_LINES);
        let mon_lt = source.left_top();
        let mon_sz = source.size();

        let mut in_game_live = replay_mode || game_open();
        // TFT's window stays open in its lobby: a game shows its round tracker or shop bar. Looked for only while
        // TFT is in front (another window over it hides them, which must not end the game).
        if in_game_live && !replay_mode && ld_win::gamewin::is_tft() {
            let front = game_foreground();
            if was_in_game && !front {
                // what is over TFT hides the game: the 20 s start again from when TFT is back in front
                tft_seen = Some(now);
            }
            if front && now - tft_view_check >= TFT_VIEW_EVERY {
                tft_view_check = now;
                // the part on this monitor (a window can hang over its edge)
                let inside = ld_win::gamewin::game_client_rect(mon_lt.0, mon_lt.1).and_then(|r| {
                    let (x0, y0) = (r.0.max(0), r.1.max(0));
                    let (x1, y1) = ((r.0 + r.2).min(mon_sz.0 as i32), (r.1 + r.3).min(mon_sz.1 as i32));
                    (x1 - x0 >= 200 && y1 - y0 >= 200).then_some((x0, y0, x1 - x0, y1 - y0))
                });
                if let Some(gr) = inside {
                    let (t, b) = ld_vision::detect::tft_view_strips(gr.2.max(0) as usize, gr.3.max(0) as usize);
                    let grab = |s: (usize, usize, usize, usize)| {
                        source.grab(Some((gr.0.max(0) as usize + s.0, gr.1.max(0) as usize + s.1, s.2, s.3)))
                    };
                    if ld_vision::detect::tft_in_game_strips(&grab(t), &grab(b)) {
                        if tft_seen.is_none() || !was_in_game {
                            logger::info("TFT: a game shows (round tracker or shop bar)");
                        }
                        tft_seen = Some(now);
                    }
                }
            }
            let recent = tft_seen.is_some_and(|t| now - t < TFT_GONE_SECS);
            if !recent && !(was_in_game && !front) {
                if was_in_game {
                    logger::info("TFT: no round tracker or shop bar for a while: back in the lobby");
                }
                tft_seen = None;
                in_game_live = false;
            }
        }
        let g_rect = if replay_mode {
            Some((0, 0, mon_sz.0 as i32, mon_sz.1 as i32))
        } else if in_game_live {
            game_rect(mon_lt.0, mon_lt.1, Some(mon_sz))
        } else {
            None
        };

        // Transition out of game -> finalize phrase recap
        if was_in_game && !in_game_live {
            logger::info("Game ended; finalizing recap");
            was_in_game = false;
            // TFT opened again within 20 s starts in its lobby, and League after it is League
            tft_seen = None;
            tracker.wall_clock = false;
            ld_vision::detect::set_tft(false);
            logged_game_rect = None;
            timers.reset_game_clock();
            clock_for = None;
            guessed_for = None;
            last_clock_try = f64::NEG_INFINITY;
            region = None;
            prev_mask = None;
            confirmed = false;
            blind = 0;
            near_fails = 0;
            scoreboard = Scoreboard::new();
            roster = Roster::new(2);
            // nothing of this game carries into the next: its timers, tilt and lines already seen
            timers = build_timers(&cfg, clock.clone());
            radar = TiltRadar::new();
            tracker = LineTracker::new(&["player"], clock.clone());
            shown_msgs.clear();
            let _ = event_tx.send(EngineEvent::GameOver);
            let _ = event_tx.send(EngineEvent::InGame(None));
            let lines = std::mem::take(&mut chat_log);
            if cfg["translation"]["chat_summary"].as_bool().unwrap_or(false) && !lines.is_empty() {
                let _ = event_tx.send(EngineEvent::Summary(ChatSummary::Writing));
                let (t, tx) = (cfg["translation"].clone(), event_tx.clone());
                let choice = cfg["translation"]["summary_ai"].as_str().unwrap_or("").to_string();
                let target = cfg["languages"]["target"].as_str().unwrap_or("en").to_string();
                // the model can take a while: the engine goes on reading meanwhile
                std::thread::spawn(move || {
                    let t0 = Instant::now();
                    let got = ld_translate::summary::summarize(&t, &choice, &target, &lines);
                    let ev = match got {
                        Ok(s) => {
                            logger::info(&format!(
                                "chat summary: {} lines, {} ms, {} characters",
                                lines.len(),
                                t0.elapsed().as_millis(),
                                s.chars().count()
                            ));
                            // the summary itself, kept in the log like the chat lines are
                            for line in s.lines().map(str::trim).filter(|l| !l.is_empty()) {
                                logger::info(&format!("SUMMARY {line}"));
                            }
                            ChatSummary::Text(s)
                        }
                        Err(e) => {
                            logger::warn(&format!("chat summary: {e}"));
                            ChatSummary::Failed(e)
                        }
                    };
                    let _ = tx.send(EngineEvent::Summary(ev));
                });
            }
            if cfg["translation"]["phrase_recap"].as_bool().unwrap_or(true) {
                let mut wfunc = |term: &str, src_lang: &str| translator.word(term, src_lang);
                let recap = book.finish(Some(&mut wfunc), None);
                if let Some(r) = recap {
                    logger::info(&format!("Recap: {} phrases", r.cards.len()));
                    for c in &r.cards {
                        logger::info(&format!(
                            "RECAP [{}] {} = {} (x{}{})",
                            c.lang,
                            c.term,
                            if c.meaning.is_empty() { &c.literal } else { &c.meaning },
                            c.count,
                            if c.mastered { ", mastered" } else { "" }
                        ));
                    }
                    let _ = event_tx.send(EngineEvent::Recap(r));
                }
            }
        }

        if !in_game_live {
            // Optionally read client lobby chat
            if cfg["translation"]["lobby_chat"].as_bool().unwrap_or(true) {
                if let Some(cl_rect) = client_rect(mon_lt.0, mon_lt.1, Some(mon_sz)) {
                    let cr = chat_rect(cl_rect);
                    let _ = event_tx.send(EngineEvent::InGame(Some(GamePos {
                        is_game: false,
                        x: cr.0,
                        width: cr.2,
                        bottom: cl_rect.1 + cl_rect.3,
                        top: cr.1,
                        rect_top: cr.1,
                        pitch: 14.0,
                        tft_spot: None,
                    })));
                    emit_status("reading the client's chat");
                    let crop = source.grab(Some((
                        cr.0.max(0) as usize,
                        cr.1.max(0) as usize,
                        cr.2.max(1) as usize,
                        cr.3.max(1) as usize,
                    )));
                    let raw_lines = read_lobby_lines(&crop, cl_rect.3, threads);
                    let pushed = lobby_chat.push_lines(&raw_lines);
                    if !pushed.is_empty() {
                        // what the lobby reader saw, for bug reports: the picture (same setting as in game) and
                        // each line as it was split into name and message
                        let now_l = t0.elapsed().as_secs_f64();
                        if cfg["chat_pictures"].as_bool().unwrap_or(true) && now_l - last_pic >= 3.0 {
                            crate::chat_pics::save(&crop);
                            last_pic = now_l;
                        }
                        for (n, m, _) in &raw_lines {
                            logger::info(&format!("LOBBYREAD {n} | {m}"));
                        }
                    }
                    let target_base = base(cfg["languages"]["target"].as_str().unwrap_or("en"));
                    for (who, msg) in pushed {
                        let (src, _) = detect(&msg);
                        let (tr_text, tr_ok) = if base(&src) != target_base {
                            let res = match ld_core::prepare::lone_buenas(&msg, None) {
                                Some(said) => translator.translate(said),
                                None => translator.translate(&msg),
                            };
                            if let Some(ref err) = translator.last_error {
                                logger::warn(&format!("translation backend: {err}"));
                                translator.last_error = None;
                            }
                            res
                        } else {
                            // already in your language: only champion nicknames are spelled out ("mumu" -> "Amumu")
                            (ld_core::gamelex::expand_champ_short(&msg), false)
                        };
                        logger::info(&format!(
                            "LOBBY [{who}]: {msg} => {tr_text} ({})",
                            if tr_ok { translator.used.as_deref().unwrap_or("ok") } else { "untranslated" }
                        ));
                        let tone = if cfg["translation"]["tone_badges"].as_bool().unwrap_or(true) {
                            tag(&tr_text, Some(&msg)).map(|s| s.to_string())
                        } else {
                            None
                        };
                        let _ = event_tx.send(EngineEvent::Line(OverlayLine {
                            ts: None,
                            name: who,
                            champ: None,
                            scope: Some("Lobby".to_string()),
                            original: msg,
                            text: tr_text,
                            translated: tr_ok,
                            backend: translator.used.clone(),
                            uid: None,
                            replaces: None,
                            tone,
                            tilted: false,
                            t_arrived: now,
                        }));
                    }
                    std::thread::sleep(pace(auto_pace, period, iter_start.elapsed()));
                    continue;
                }
            }
            let _ = event_tx.send(EngineEvent::InGame(None));
            emit_status("waiting for the game");
            std::thread::sleep(Duration::from_millis(500));
            continue;
        }

        // In-game
        if !replay_mode && logged_game_rect != Some(g_rect) {
            match g_rect {
                Some(gr) => logger::info(&format!(
                    "game window at {:?} (screen {}x{} at {},{})",
                    gr, mon_sz.0, mon_sz.1, mon_lt.0, mon_lt.1
                )),
                None => logger::info("game window open but not visible yet: waiting for it"),
            }
            logged_game_rect = Some(g_rect);
        }
        // the game is minimized (alt-tabbed): what is on the screen now is something else, so read nothing
        if !replay_mode && g_rect.is_none() && game_minimized() {
            std::thread::sleep(Duration::from_millis(500));
            continue;
        }
        if !was_in_game {
            was_in_game = true;
            let tft = !replay_mode && ld_win::gamewin::is_tft();
            ld_vision::detect::set_tft(tft);
            tracker.wall_clock = tft;
            if tft {
                logger::info("the game is Teamfight Tactics: looking for its chat anywhere on the left side");
            }
            confirmed = false;
            blind = 0;
            if let Some(saved) = load_saved_region(&cfg, mon_sz.0, mon_sz.1) {
                tracker.pitch = saved.pitch;
                region = Some(saved);
            }
        }

        // The timer box sits under the game clock: find the clock once per window size. Until it shows (loading
        // screen), place the box where the clock usually is and look again every CLOCK_RETRY seconds.
        if cfg["timers"]["enabled"].as_bool().unwrap_or(true) && cfg["timers"]["under_clock"].as_bool().unwrap_or(true) {
            if let Some(gr) = g_rect {
                if clock_for != Some(gr) && now - last_clock_try >= CLOCK_RETRY {
                    last_clock_try = now;
                    let (sx, sy, sw, sh) = ld_vision::clock::clock_strip(gr);
                    let strip = if sx >= 0 && sy >= 0 && sw > 0 && sh > 0 {
                        Some(source.grab(Some((sx as usize, sy as usize, sw as usize, sh as usize))))
                    } else {
                        None
                    };
                    match strip.and_then(|st| ld_vision::clock::find_clock(&st, sx, sy, gr.3, threads)) {
                        Some(spot) => {
                            clock_for = Some(gr);
                            logger::info(&format!("game clock found: timer box at right={} top={}", spot.right, spot.below));
                            if tracker.game_now().is_none() {
                                timers.set_game_now(spot.secs);
                            }
                            let _ = event_tx.send(EngineEvent::ClockSpot(spot));
                        }
                        None if guessed_for != Some(gr) => {
                            guessed_for = Some(gr);
                            let _ = event_tx.send(EngineEvent::ClockSpot(ld_vision::clock::clock_fallback(gr)));
                        }
                        None => {}
                    }
                }
            }
        }

        // Chat lives inside the game window: a region outside it (the window moved, or text elsewhere on the
        // screen was taken for chat) is dropped and looked for again.
        if let (Some(reg), Some(gr)) = (region.as_ref(), g_rect) {
            let inside = reg.x >= gr.0 - 8
                && reg.x < gr.0 + gr.2
                && reg.top >= gr.1 - 8
                && reg.bottom <= gr.1 + gr.3 + 8;
            if !inside {
                logger::info(&format!(
                    "chat region x={} top={} bottom={} is outside the game window {:?}: looking again",
                    reg.x, reg.top, reg.bottom, gr
                ));
                region = None;
                prev_mask = None;
                confirmed = false;
                last_detect = now - DETECT_EVERY;
            }
        }

        // Try auto-detection if no region yet
        if region.is_none() {
            emit_status("looking for chat");
            // Never search the whole screen while a game is open: other windows' text would be taken for chat.
            if let (Some(gr), true) = (g_rect, now - last_detect >= DETECT_EVERY) {
                last_detect = now;
                detect_tries += 1;
                // the usual left side every time; the right side (chat moved there) every third time
                let found = find_chat_side(source.as_ref(), mon_sz, gr, threads, true, false).or_else(|| {
                    if detect_tries % 3 == 0 {
                        find_chat_side(source.as_ref(), mon_sz, gr, threads, false, true)
                    } else {
                        None
                    }
                });
                if let Some(found) = found {
                    logger::info(&format!(
                        "Chat detected at x={} top={} bottom={} pitch={:.1} guessed={}",
                        found.x, found.top, found.bottom, found.pitch, found.guessed
                    ));
                    tracker.pitch = found.pitch;
                    confirmed = false;
                    blind = 0;
                    if !found.guessed {
                        save_region_cfg(&mut cfg, mon_sz.0, mon_sz.1, &found);
                    }
                    region = Some(found);
                }
            }
            if region.is_none() {
                if let Some(gr) = g_rect {
                    let gt = gr.1 + (gr.3 as f64 * 0.55) as i32;
                    let _ = event_tx.send(EngineEvent::InGame(Some(GamePos {
                        is_game: true,
                        x: gr.0 + (gr.2 as f64 * 0.02) as i32,
                        width: (gr.2 as f64 * 0.35) as i32,
                        top: gt,
                        rect_top: gt,
                        bottom: gr.1 + (gr.3 as f64 * 0.85) as i32,
                        pitch: 14.0,
                        tft_spot: tft_spot(g_rect),
                    })));
                }
                std::thread::sleep(pace(auto_pace, period, iter_start.elapsed()));
                continue;
            }
        }

        // Upgrade guessed (/help) region to exact timestamp-based region once chat lines appear
        if let Some(ref cur_reg) = region {
            if cur_reg.guessed && now - last_confirm >= 4.0 {
                last_confirm = now;
                let (cx, cy, cw, ch) = cur_reg.rect(max_lines);
                let pad_down = (12.0 * cur_reg.pitch).round() as usize;
                let bx0 = cx.saturating_sub(cw / 4);
                let by0 = cy.saturating_sub(ch / 2);
                // not past the guessed box's right edge: the found region takes this search box's width,
                // and a wider box is more to read on every frame (as in the Python app)
                let bx1 = (cx + cw).min(mon_sz.0);
                let by1 = (cy + ch + ch / 2 + pad_down).min(mon_sz.1);
                if bx1 > bx0 + 40 && by1 > by0 + 20 {
                    let mut frame = Frame::zeros(mon_sz.0, mon_sz.1);
                    let sub = source.grab(Some((bx0, by0, bx1 - bx0, by1 - by0)));
                    frame.blit_at(bx0, by0, &sub);
                    let search = (bx0 as i32, by0 as i32, (bx1 - bx0) as i32, (by1 - by0) as i32);
                    if let Some(mut r) = detect_chat(&frame, None, threads, Some(search), None, false) {
                        if (r.pitch - cur_reg.pitch).abs() < 0.25 * r.pitch {
                            r.width = r.width.max(cur_reg.width);
                        }
                        logger::info(&format!(
                            "Chat region confirmed by timestamps: x={} top={} bottom={} pitch={:.1} width={}",
                            r.x, r.top, r.bottom, r.pitch, r.width
                        ));
                        tracker.pitch = r.pitch;
                        prev_mask = None;
                        save_region_cfg(&mut cfg, mon_sz.0, mon_sz.1, &r);
                        region = Some(r);
                    }
                }
            }
        }

        let reg = region.as_ref().unwrap().clone();
        let (rx_base, ry_base, rw_base, rh_base) = reg.rect(max_lines);
        let _ = event_tx.send(EngineEvent::InGame(Some(GamePos {
            is_game: true,
            x: reg.x,
            width: reg.width,
            top: reg.top,
            rect_top: ry_base as i32,
            bottom: reg.bottom,
            pitch: reg.pitch,
            tft_spot: tft_spot(g_rect),
        })));
        emit_status("watching chat");

        // Optional Tab scoreboard reading for ultimate levels
        if cfg["timers"]["scoreboard_levels"].as_bool().unwrap_or(true)
            && !replay_mode
            && tab_key_down()
            && now - last_sb_read >= 0.8
        {
            last_sb_read = now;
            if let Some(gr) = g_rect {
                let (ax, ay, aw, ah) = area_rect(gr);
                let sb_crop = source.grab(Some((
                    ax.max(0) as usize,
                    ay.max(0) as usize,
                    aw.max(1) as usize,
                    ah.max(1) as usize,
                )));
                let entries = read_scoreboard(&sb_crop, Some(gr.3 as usize), threads);
                if !entries.is_empty() {
                    scoreboard.update(entries, tracker.game_now());
                }
            }
        }

        // Crop full chat vs bottom window (while guessed=/help, also include up to 8 lines below bottom)
        let extra_h = if reg.guessed { (8.0 * reg.pitch).round() as usize } else { 0 };
        let rx = rx_base.min(mon_sz.0);
        let ry = ry_base.min(mon_sz.1);
        let rw = rw_base.min(mon_sz.0.saturating_sub(rx));
        let rh = (rh_base + extra_h).min(mon_sz.1.saturating_sub(ry));
        let full_crop = source.grab(Some((rx, ry, rw, rh)));
        let cur_mask = text_mask_for(&full_crop);
        let changed = match prev_mask {
            Some((ref pm, pw, ph)) if pw == full_crop.width && ph == full_crop.height => {
                mask_diff_pct(pm, &cur_mask)
            }
            _ => 100.0,
        };

        let do_full = reg.guessed || now - last_full >= FULL_EVERY || tracker.has_pending();
        // keep reading for a few seconds after the chat changes: one bad read of a new line (a script the
        // pass missed, a blurred frame) would otherwise wait for the next message to be read again
        if changed >= 0.08 {
            last_change = now;
        }
        let should_read = changed >= 0.08 || do_full || now - last_change < RECHECK_SECS;

        if should_read && !full_crop.is_empty() {
            let shifted = match prev_mask {
                Some((ref pm, pw, ph)) if pw == full_crop.width && ph == full_crop.height => {
                    row_profile_shifted(pm, &cur_mask, full_crop.width, full_crop.height, reg.pitch)
                }
                _ => None,
            };
            let ocr_t0 = Instant::now();
            let scale = ld_vision::ocr::chat_scale(reg.pitch);
            let lines = if !do_full && shifted.unwrap_or(0) == 0 && rh > (BOTTOM_LINES as f64 * reg.pitch * 1.5) as usize {
                let bot_h = ((BOTTOM_LINES as f64 + 1.5) * reg.pitch).round() as usize;
                let y_off = full_crop.height.saturating_sub(bot_h);
                let bot_crop = full_crop.crop(0, y_off, full_crop.width, bot_h);
                let det_min = ((bot_h as f64) * scale * (1.0_f64).max(ld_vision::ocr::DET_MIN as f64 / (full_crop.height.max(1) as f64 * scale))).round() as usize;
                // lines cut on the chat's line grid (about half the work); the text-finder model only when
                // that reads nothing with a timestamp, so an unusual screen cannot leave the app blind
                let got = read_crop_rows(&bot_crop, &reg, rx as i32, (ry + y_off) as i32, scale, threads, Some(&mut roster));
                if got.iter().any(|l| is_real(l, reg.no_stamps)) {
                    got
                } else {
                    read_crop(&bot_crop, &reg, rx as i32, (ry + y_off) as i32, scale, "raw", threads, Some(&mut roster), Some(det_min))
                }
            } else {
                last_full = now;
                let got = read_crop_rows(&full_crop, &reg, rx as i32, ry as i32, scale, threads, Some(&mut roster));
                if got.iter().any(|l| is_real(l, reg.no_stamps)) {
                    got
                } else {
                    read_crop(&full_crop, &reg, rx as i32, ry as i32, scale, "raw", threads, Some(&mut roster), None)
                }
            };
            ocr_frames += 1;
            ocr_ms_sum += ocr_t0.elapsed().as_secs_f64() * 1000.0;

            let saw_real = lines.iter().any(|l| is_real(l, reg.no_stamps) && l.info.cls_str() != "other");
            if saw_real {
                silent_since = None;
            } else if confirmed {
                // Usually the chat just faded out. But players can move the chat box mid-game: after a quiet
                // stretch, search the game's chat area (not the whole screen) at most once per moved_check_after.
                let since = *silent_since.get_or_insert(now);
                if now - since >= moved_check_after && now - last_moved_check >= moved_check_after {
                    last_moved_check = now;
                    if let Some(gr) = g_rect {
                        // the usual side first, then the right side (above the minimap, top right)
                        let found = find_chat_side(source.as_ref(), mon_sz, gr, threads, false, false)
                            .or_else(|| find_chat_side(source.as_ref(), mon_sz, gr, threads, false, true));
                        {
                            if let Some(found) = found {
                                let moved = (found.x - reg.x).abs() as f64 > 2.0 * reg.pitch
                                    || (found.bottom - reg.bottom).abs() as f64 > 2.0 * reg.pitch;
                                if moved {
                                    logger::info(&format!(
                                        "chat moved: now at x={} top={} bottom={} (was x={} bottom={})",
                                        found.x, found.top, found.bottom, reg.x, reg.bottom
                                    ));
                                    tracker.pitch = found.pitch;
                                    save_region_cfg(&mut cfg, mon_sz.0, mon_sz.1, &found);
                                    region = Some(found);
                                    silent_since = None;
                                }
                            }
                        }
                    }
                }
            }
            if !saw_real {
                blind += 1;
                if !confirmed && blind >= 15 {
                    blind = 0;
                    near_fails += 1;
                    logger::info("No real chat lines in 15 reads; clearing unconfirmed region to re-detect");
                    region = None;
                    let _ = near_fails;
                }
            } else {
                blind = 0;
                near_fails = 0;
                if !confirmed {
                    confirmed = true;
                    logger::info("Chat confirmed: real chat lines read in this region");
                }
            }

            let tracked_in: Vec<TrackedLine> = lines
                .iter()
                // a line without a timestamp counts only where the chat has none
                .filter(|pl| pl.ts.is_some() || reg.no_stamps)
                .map(|pl| TrackedLine {
                    text: pl.text.clone(),
                    ts: pl.ts.clone(),
                    cls: pl.info.cls_str().to_string(),
                    score: pl.score,
                    y: Some(pl.y as f64),
                    info: Some(pl.info.clone()),
                    uid: None,
                    replaces: None,
                })
                .collect();

            let committed = tracker.update(&tracked_in);
            if std::env::var_os("LD_TRACE").is_some() {
                for l in &lines {
                    logger::info(&format!("READ {} | {:?} | {}", l.info.cls_str(), l.ts, l.text));
                }
                for c in &committed {
                    logger::info(&format!("COMMIT {:?} {}", c.replaces, c.text));
                }
            }
            let mut pic_name: Option<String> = None;
            // a picture of the chat box for bug reports: when new lines show, else now and then (at most every 3 s)
            if cfg["chat_pictures"].as_bool().unwrap_or(true)
                && now - last_pic >= 3.0
                && (!committed.is_empty() || now - last_pic >= 20.0)
            {
                pic_name = crate::chat_pics::save(&full_crop);
                last_pic = now;
            }
            let target_base = base(cfg["languages"]["target"].as_str().unwrap_or("en"));
            let others: Vec<String> = roster.reads.keys().cloned().collect();

            for item in committed {
                let Some(info) = item.info else { continue };
                match info {
                    LineInfo::PingSpell { champ, spell, ts, .. } => {
                        if cfg["timers"]["enabled"].as_bool().unwrap_or(true) {
                            let game_ts = ts.as_deref().map(|s| ts_secs(s) as f64);
                            let now_g = tracker.game_now();
                            let (lv, _) = scoreboard.level_of(&champ, now_g, &others);
                            timers.start(&champ, &spell, game_ts, now_g, lv);
                        }
                    }
                    LineInfo::Player { name, champ, msg, scope, ts } => {
                        let key_msg: String = msg.to_lowercase().chars().filter(|c| c.is_alphanumeric()).map(|c| if c == '0' { 'o' } else { c }).collect();
                        let ts_key = ts.clone();
                        let key_name: String = name.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
                        if key_msg.is_empty() {
                            continue; // only a stray mark was read ("|"): nothing to show
                        }
                        if item.replaces.is_none()
                            && shown_msgs.iter().any(|(t, m, n)| {
                                (*t == ts_key && ld_core::partial_ratio(m, &key_msg) >= 85.0)
                                    // the same line again with one digit of its time misread (00:36 -> 00:33)
                                    || (one_digit_off(t, &ts_key) && ld_core::ratio(m, &key_msg) >= 85.0)
                                    // the same line misread worse: same time, a similar name and a message
                                    // about two thirds alike ("tu flamer y hablas mucho" / "cu mamer y napias mucno")
                                    || (*t == ts_key
                                        && !key_msg.is_empty()
                                        && ld_core::ratio(n, &key_name) >= 40.0
                                        && ld_core::ratio(m, &key_msg) >= 60.0)
                            })
                        {
                            continue;
                        }
                        shown_msgs.push_back((ts_key, key_msg, key_name));
                        if shown_msgs.len() > 200 {
                            shown_msgs.pop_front();
                        }
                        let (src_lang, _) = detect(&msg);
                        let src_b = base(&src_lang);
                        let tr_t0 = Instant::now();
                        let (tr_text, tr_ok) = if src_b != target_base {
                            let game_secs = (!ts.is_empty()).then(|| ld_core::dedupe::ts_secs(&ts));
                            let res = match ld_core::prepare::lone_buenas(&msg, game_secs) {
                                Some(said) => translator.translate(said),
                                None => translator.translate(&msg),
                            };
                            if let Some(ref err) = translator.last_error {
                                logger::warn(&format!("translation backend: {err}"));
                                translator.last_error = None;
                            }
                            res
                        } else {
                            (msg.clone(), false)
                        };
                        logger::info(&format!(
                            "SHOW {ts} [{name}]: {msg} => {tr_text} ({}, {} ms)",
                            if tr_ok {
                                translator.used.as_deref().unwrap_or("ok")
                            } else {
                                "untranslated"
                            },
                            tr_t0.elapsed().as_millis()
                        ));
                        if cfg["translation"]["chat_summary"].as_bool().unwrap_or(false) {
                            chat_log.push(ld_translate::summary::ChatLine {
                                name: name.clone(),
                                champ: champ.clone(),
                                scope: scope.clone().unwrap_or_default(),
                                text: msg.clone(),
                                translation: if tr_ok { tr_text.clone() } else { String::new() },
                            });
                        }
                        // (pinyin lines are not in the phrase recap: its cards are for words in the language's own script)
                        if cfg["translation"]["phrase_recap"].as_bool().unwrap_or(true)
                            && src_lang != ld_core::pinyin::CODE
                            && src_b != target_base
                            && tr_ok
                        {
                            book.add(&msg, &tr_text, &src_b, tr_ok);
                        }
                        let tone = if cfg["translation"]["tone_badges"].as_bool().unwrap_or(true) {
                            tag(&tr_text, Some(&msg)).map(|s| s.to_string())
                        } else {
                            None
                        };
                        let tilted = if cfg["translation"]["tilt_radar"].as_bool().unwrap_or(true) {
                            radar.add(&name, &tr_text, Some(&msg), now)
                        } else {
                            false
                        };
                        let _ = event_tx.send(EngineEvent::Line(OverlayLine {
                            ts: (!ts.is_empty()).then_some(ts),
                            name,
                            champ: Some(champ),
                            scope,
                            original: msg,
                            text: tr_text,
                            translated: tr_ok,
                            backend: translator.used.clone(),
                            uid: item.uid,
                            replaces: item.replaces,
                            tone,
                            tilted,
                            t_arrived: now,
                        }));
                    }
                    _ => {}
                }
            }
            if let Some(name) = pic_name {
                // and of the overlay once it shows these lines (drawn on the main thread)
                let _ = event_tx.send(EngineEvent::OverlayPic(name));
            }
            prev_mask = if region.is_some() {
                Some((cur_mask, full_crop.width, full_crop.height))
            } else {
                None
            };
        }

        let active_timers = if cfg["timers"]["enabled"].as_bool().unwrap_or(true) {
            timers.set_game_now(tracker.game_now());
            timers.view()
        } else {
            Vec::new()
        };
        let _ = event_tx.send(EngineEvent::Timers(active_timers));

        if now - last_perf >= PERF_EVERY {
            let avg = if ocr_frames > 0 {
                ocr_ms_sum / (ocr_frames as f64)
            } else {
                0.0
            };
            logger::info(&format!(
                "PERF ocr_frames={ocr_frames} avg_ocr_ms={avg:.1}"
            ));
            ocr_frames = 0;
            ocr_ms_sum = 0.0;
            last_perf = now;
        }

        std::thread::sleep(pace(auto_pace, period, iter_start.elapsed()));
    }
}

/// How long to wait before the next chat check, given how long this one took.
fn pace(auto: bool, period: Duration, work: Duration) -> Duration {
    if !auto {
        return period.saturating_sub(work);
    }
    let target = (work * 2).clamp(Duration::from_millis(500), Duration::from_millis(2000));
    target.saturating_sub(work)
}
