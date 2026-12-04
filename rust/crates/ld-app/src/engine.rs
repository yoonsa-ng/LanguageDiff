use crossbeam_channel::{Receiver, Sender};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::logger;
use ld_core::classify::{LineInfo, Roster};
use ld_core::config::save;
use ld_core::dedupe::{ts_secs, LineTracker, TrackedLine};
use ld_core::langdetect::{base, detect};
use ld_core::lobby::LobbyChat;
use ld_core::phrases::{PhraseBook, Recap};
use ld_core::timers::{TimerView, Timers};
use ld_core::tone::{tag, TiltRadar};
use ld_translate::Translator;
use ld_vision::capture::{Frame, FrameSource};
use ld_vision::detect::{detect_chat, ChatRegion};
use ld_vision::lobby_win::{chat_rect, client_rect, read_lines as read_lobby_lines};
use ld_vision::ocr::set_scripts;
use ld_vision::pipeline::read_crop;
use ld_vision::scoreboard::{area_rect, read_scoreboard, Scoreboard};
use ld_win::gamewin::{game_open, game_rect};
use ld_win::overlay::OverlayLine;

const BOTTOM_LINES: usize = 6;
const FULL_EVERY: f64 = 30.0;
const DETECT_EVERY: f64 = 3.0;
const KEEP_WARM_EVERY: f64 = 40.0;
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
}

#[derive(Debug, Clone)]
pub enum EngineEvent {
    Line(OverlayLine),
    Timers(Vec<TimerView>),
    Status(String),
    InGame(Option<GamePos>),
    GameOver,
    Recap(Recap),
    VideoEnded,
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
    let hsv = crop.to_hsv();
    let n = crop.width * crop.height;
    let mut mask = vec![0u8; n];
    for i in 0..n {
        if hsv[i * 3 + 2] >= 150 {
            mask[i] = 255;
        }
    }
    mask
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
    let key = format!("{w}x{h}");
    let entry = cfg["calibration"].get(&key)?;
    serde_json::from_value::<ChatRegion>(entry.clone()).ok()
}

fn save_region_cfg(cfg: &mut Value, w: usize, h: usize, r: &ChatRegion) {
    let key = format!("{w}x{h}");
    if !cfg["calibration"].is_object() {
        cfg["calibration"] = json!({});
    }
    if let Ok(v) = serde_json::to_value(r) {
        cfg["calibration"][key] = v;
        let _ = save(cfg);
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
    set_scripts(&parse_scripts(&cfg));
    let t0 = Arc::new(Instant::now());
    let clk_src = t0.clone();
    let clock = move || clk_src.elapsed().as_secs_f64();

    let mut translator = Translator::from_config(&cfg);
    let mut tracker = LineTracker::new(&["player"], clock.clone());
    let mut radar = TiltRadar::new();
    let mut timers = build_timers(&cfg, clock);
    let mut roster = Roster::new(2);
    let mut scoreboard = Scoreboard::new();
    let mut lobby_chat = LobbyChat::new();

    let mut paused = false;
    let mut region: Option<ChatRegion> = None;
    let mut prev_mask: Option<(Vec<u8>, usize, usize)> = None;
    let mut was_in_game = false;
    let mut confirmed = false;
    let mut blind: usize = 0;
    let mut near_fails: usize = 0;
    let mut last_detect = t0.elapsed().as_secs_f64() - DETECT_EVERY;
    let mut last_confirm = t0.elapsed().as_secs_f64();
    let mut last_full = t0.elapsed().as_secs_f64();
    let mut last_warm = t0.elapsed().as_secs_f64();
    let mut last_perf = t0.elapsed().as_secs_f64();
    let mut last_sb_read = t0.elapsed().as_secs_f64() - 10.0;
    let mut last_status = String::new();
    let mut ocr_frames = 0_u64;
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
                    cfg = new_cfg;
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

        let threads = cfg["capture"]["ocr_threads"].as_u64().map(|n| n.clamp(1, 8) as usize);
        let max_lines = cfg["overlay"]["max_lines"].as_u64().unwrap_or(8) as usize;
        let max_lines = max_lines.max(BOTTOM_LINES);
        let mon_lt = source.left_top();
        let mon_sz = source.size();

        let in_game_live = replay_mode || game_open();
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
            region = None;
            prev_mask = None;
            confirmed = false;
            blind = 0;
            near_fails = 0;
            scoreboard = Scoreboard::new();
            roster = Roster::new(2);
            let _ = event_tx.send(EngineEvent::GameOver);
            let _ = event_tx.send(EngineEvent::InGame(None));
            if cfg["translation"]["phrase_recap"].as_bool().unwrap_or(true) {
                let mut wfunc = |term: &str, src_lang: &str| translator.word(term, src_lang);
                let recap = book.finish(Some(&mut wfunc), None);
                if let Some(r) = recap {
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
                    let target_base = base(cfg["languages"]["target"].as_str().unwrap_or("en"));
                    for (who, msg) in pushed {
                        let (src, _) = detect(&msg);
                        let (tr_text, tr_ok) = if base(&src) != target_base {
                            let res = translator.translate(&msg);
                            if let Some(ref err) = translator.last_error {
                                logger::warn(&format!("translation backend: {err}"));
                                translator.last_error = None;
                            }
                            res
                        } else {
                            (msg.clone(), false)
                        };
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
                    std::thread::sleep(period.saturating_sub(iter_start.elapsed()));
                    continue;
                }
            }
            let _ = event_tx.send(EngineEvent::InGame(None));
            emit_status("waiting for the game");
            std::thread::sleep(Duration::from_millis(500));
            continue;
        }

        // In-game
        if !was_in_game {
            was_in_game = true;
            confirmed = false;
            blind = 0;
            if let Some(saved) = load_saved_region(&cfg, mon_sz.0, mon_sz.1) {
                tracker.pitch = saved.pitch;
                region = Some(saved);
            }
        }

        // Try auto-detection if no region yet
        if region.is_none() {
            emit_status("looking for chat");
            if now - last_detect >= DETECT_EVERY {
                last_detect = now;
                let frame = if let Some(gr) = g_rect {
                    let (bx, by, bw, bh) = ld_vision::detect::game_search_box(gr);
                    let mut full = Frame::zeros(mon_sz.0, mon_sz.1);
                    if bx >= 0 && by >= 0 && bw > 0 && bh > 0 {
                        let sub = source.grab(Some((bx as usize, by as usize, bw as usize, bh as usize)));
                        full.blit_at(bx as usize, by as usize, &sub);
                    }
                    full
                } else {
                    source.grab(None)
                };
                if let Some(found) = detect_chat(&frame, None, threads, None, g_rect, true) {
                    logger::info(&format!(
                        "Chat detected at x={} top={} bottom={} pitch={:.1} guessed={}",
                        found.x, found.top, found.bottom, found.pitch, found.guessed
                    ));
                    tracker.pitch = found.pitch;
                    confirmed = false;
                    blind = 0;
                    if !found.guessed {
                        save_region_cfg(&mut cfg, frame.width, frame.height, &found);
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
                    })));
                }
                std::thread::sleep(period.saturating_sub(iter_start.elapsed()));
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
                let bx1 = (cx + cw + cw / 4).min(mon_sz.0);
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
        let should_read = changed >= 0.08 || do_full;

        if should_read && !full_crop.is_empty() {
            let shifted = match prev_mask {
                Some((ref pm, pw, ph)) if pw == full_crop.width && ph == full_crop.height => {
                    row_profile_shifted(pm, &cur_mask, full_crop.width, full_crop.height, reg.pitch)
                }
                _ => None,
            };
            let ocr_t0 = Instant::now();
            let scale = (33.0 / reg.pitch).clamp(1.0, 4.0);
            let lines = if !do_full && shifted.unwrap_or(0) == 0 && rh > (BOTTOM_LINES as f64 * reg.pitch * 1.5) as usize {
                let bot_h = ((BOTTOM_LINES as f64 + 1.5) * reg.pitch).round() as usize;
                let y_off = full_crop.height.saturating_sub(bot_h);
                let bot_crop = full_crop.crop(0, y_off, full_crop.width, bot_h);
                let det_min = ((bot_h as f64) * scale * (1.0_f64).max(ld_vision::ocr::DET_MIN as f64 / (full_crop.height.max(1) as f64 * scale))).round() as usize;
                read_crop(&bot_crop, &reg, rx as i32, (ry + y_off) as i32, scale, "raw", threads, Some(&mut roster), Some(det_min))
            } else {
                last_full = now;
                read_crop(&full_crop, &reg, rx as i32, ry as i32, scale, "raw", threads, Some(&mut roster), None)
            };
            ocr_frames += 1;
            ocr_ms_sum += ocr_t0.elapsed().as_secs_f64() * 1000.0;

            let saw_real = lines.iter().any(|l| l.ts.is_some() && l.info.cls_str() != "other");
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
                        let (src_lang, _) = detect(&msg);
                        let src_b = base(&src_lang);
                        let (tr_text, tr_ok) = if src_b != target_base {
                            let res = translator.translate(&msg);
                            if let Some(ref err) = translator.last_error {
                                logger::warn(&format!("translation backend: {err}"));
                                translator.last_error = None;
                            }
                            res
                        } else {
                            (msg.clone(), false)
                        };
                        logger::info(&format!(
                            "SHOW {ts} [{name}]: {msg} => {tr_text} ({})",
                            if tr_ok {
                                translator.used.as_deref().unwrap_or("ok")
                            } else {
                                "untranslated"
                            }
                        ));
                        if cfg["translation"]["phrase_recap"].as_bool().unwrap_or(true)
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
                            ts: Some(ts),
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
            prev_mask = if region.is_some() {
                Some((cur_mask, full_crop.width, full_crop.height))
            } else {
                None
            };
        }

        let active_timers = if cfg["timers"]["enabled"].as_bool().unwrap_or(true) {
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

        std::thread::sleep(period.saturating_sub(iter_start.elapsed()));
    }
}
