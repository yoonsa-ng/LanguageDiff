use crossbeam_channel::{Receiver, Sender};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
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
use ld_vision::reader::{is_real, ChatReader};
use ld_vision::scoreboard::{area_rect, read_scoreboard, Scoreboard};
use ld_win::gamewin::{game_foreground, game_minimized, game_open, game_rect};
use ld_win::overlay::OverlayLine;

const BOTTOM_LINES: usize = 6;
/// An unconfirmed place without one real chat line for this long (and this many looks) is given up.
const BLIND_SECS: f64 = 25.0;
const BLIND_READS: usize = 15;
/// While in a game, where it is is told again this often even if nothing moved (it puts the overlay back on top).
const POS_EVERY: f64 = 2.0;
/// TFT: how often to look for its round tracker / shop bar, and how long without them means the game is over
const TFT_VIEW_EVERY: f64 = 2.0;
const TFT_GONE_SECS: f64 = 20.0;
/// how often the screen's size is checked
const SCREEN_CHECK_EVERY: f64 = 2.0;
const DETECT_EVERY: f64 = 3.0;
/// how often to look whether the game or its client is there
const IDLE_LOOK: Duration = Duration::from_millis(1000);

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

#[derive(Debug, Clone, PartialEq)]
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

/// The engine's news for the app: each wakes it.
#[derive(Clone)]
pub struct EventTx(pub Sender<EngineEvent>);

impl EventTx {
    fn send(&self, ev: EngineEvent) -> Result<(), crossbeam_channel::SendError<EngineEvent>> {
        let r = self.0.send(ev);
        ld_core::wake::wake();
        r
    }
}

/// Set (and the app woken) when the engine's thread ends, however it ends.
struct EndMark(Arc<AtomicBool>);

impl Drop for EndMark {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
        ld_core::wake::wake();
    }
}

pub struct EngineHandle {
    pub cmd_tx: Sender<EngineCommand>,
    join: Option<std::thread::JoinHandle<()>>,
    ended: Arc<AtomicBool>,
}

impl EngineHandle {
    pub fn spawn(
        cfg: Value,
        source: Box<dyn FrameSource>,
        book: Arc<PhraseBook>,
        event_tx: EventTx,
        replay_mode: bool,
    ) -> Self {
        let (cmd_tx, cmd_rx) = crossbeam_channel::unbounded();
        let ended = Arc::new(AtomicBool::new(false));
        let mark = EndMark(ended.clone());
        let join = std::thread::Builder::new()
            .name("lolchat-engine".to_string())
            .spawn(move || {
                let _mark = mark;
                run_loop(cfg, source, book, cmd_rx, event_tx, replay_mode);
            })
            .expect("spawn engine thread");
        Self {
            cmd_tx,
            join: Some(join),
            ended,
        }
    }

    /// The engine thread ended without being told to stop (it only does that on a crash, or when a replay ends).
    pub fn stopped_by_itself(&self) -> bool {
        self.join.is_some() && self.ended.load(Ordering::SeqCst)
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
/// part of the screen is captured. `like`: the row height chat with timestamps would have; a quick look for that
/// first, and the real search (ten times the work) only when that sees something.
fn find_chat_side(
    source: &dyn FrameSource,
    mon_sz: (usize, usize),
    gr: (i32, i32, i32, i32),
    threads: Option<usize>,
    use_help: bool,
    right: bool,
    like: Option<f64>,
) -> Option<ld_vision::detect::ChatRegion> {
    let (bx, by, bw, bh) =
        if right { ld_vision::detect::game_search_box_right(gr) } else { ld_vision::detect::game_search_box(gr) };
    if bx < 0 || by < 0 || bw <= 0 || bh <= 0 {
        return None;
    }
    let area = source.grab(Some((bx as usize, by as usize, bw as usize, bh as usize)));
    if like.is_some_and(|p| !ld_vision::detect::maybe_chat(&area, &[p], threads)) {
        return None;
    }
    let mut frame = Frame::zeros(mon_sz.0, mon_sz.1);
    frame.blit_at(bx as usize, by as usize, &area);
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

/// Saves a place the app found itself, once chat was read there: never over one the player marked, and not
/// when it is the one saved already.
fn save_found_region(cfg: &mut Value, w: usize, h: usize, r: &ChatRegion) {
    if let Some(s) = load_saved_region(cfg, w, h) {
        if s.manual || (s.x, s.top, s.bottom, s.width) == (r.x, r.top, r.bottom, r.width) {
            return;
        }
    }
    save_region_cfg(cfg, w, h, r);
}

fn run_loop(
    mut cfg: Value,
    source: Box<dyn FrameSource>,
    book: Arc<PhraseBook>,
    cmd_rx: Receiver<EngineCommand>,
    event_tx: EventTx,
    replay_mode: bool,
) {
    // LD_CRASH_ENGINE_ONCE=1: the first engine crashes at once, to try the crash log and the restart
    static CRASHED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if std::env::var_os("LD_CRASH_ENGINE_ONCE").is_some() && !CRASHED.swap(true, std::sync::atomic::Ordering::SeqCst) {
        panic!("test crash (LD_CRASH_ENGINE_ONCE)");
    }
    if !replay_mode {
        // the settings given may be older than the chat place saved since
        cfg["calibration"] = ld_core::config::load()["calibration"].take();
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
    let mut reader = ChatReader::new();
    let mut was_in_game = false;
    let mut tft_view_check = f64::NEG_INFINITY;
    let mut tft_seen: Option<f64> = None;
    // the game's chat, for the AI summary after it
    let mut chat_log: Vec<ld_translate::summary::ChatLine> = Vec::new();
    let mut logged_game_rect: Option<Option<(i32, i32, i32, i32)>> = None;
    let mut confirmed = false;
    // looks at an unconfirmed place without a real chat line, and since when
    let mut blind: usize = 0;
    let mut blind_since: Option<f64> = None;
    // where the chat was before it seemed to move: back to it when no chat is read at the new place
    let mut moved_from: Option<ChatRegion> = None;
    let mut mark_noted = false;
    let mut last_screen_check = 0.0_f64;
    let mut last_detect = t0.elapsed().as_secs_f64() - DETECT_EVERY;
    let mut detect_tries: u64 = 0;
    let mut last_confirm = t0.elapsed().as_secs_f64();
    // since when the confirmed chat showed no chat lines, and when it was last searched for elsewhere
    let mut silent_since: Option<f64> = None;
    let mut last_moved_check = 0.0_f64;
    let mut moved_wait = 1.0_f64;
    let mut moved_checks = 0_usize;
    // the game window the clock was found in (found once per window size), and when it was last looked for
    let mut clock_for: Option<(i32, i32, i32, i32)> = None;
    let mut guessed_for: Option<(i32, i32, i32, i32)> = None;
    let mut last_clock_try = f64::NEG_INFINITY;
    let mut last_pic = f64::NEG_INFINITY;
    let mut last_warm = t0.elapsed().as_secs_f64();
    let mut last_unload = 0.0_f64;
    // the client's window was in front, and its chat as it was read last (and when)
    let mut last_client = f64::NEG_INFINITY;
    let mut lobby_seen: Option<(Frame, f64)> = None;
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

    // the game's place and the timers are told when they change, so nothing wakes the window for nothing
    let mut told_pos: Option<(Option<GamePos>, f64)> = None;
    let pos_tx = event_tx.clone();
    let mut tell_pos = |pos: Option<GamePos>, now: f64| {
        let same = told_pos.as_ref().is_some_and(|(p, t)| *p == pos && (pos.is_none() || now - t < POS_EVERY));
        if !same {
            let _ = pos_tx.send(EngineEvent::InGame(pos.clone()));
            told_pos = Some((pos, now));
        }
    };
    let mut told_timers = String::new();
    let timers_tx = event_tx.clone();
    let mut tell_timers = |list: Vec<TimerView>| {
        let key = ld_core::timers::shown_key(&list);
        if key != told_timers {
            told_timers = key;
            let _ = timers_tx.send(EngineEvent::Timers(list));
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
                    // the player asks for a search: a place marked by hand gives way to what it finds
                    let (sw, sh) = source.size();
                    if let Some(mut s) = load_saved_region(&cfg, sw, sh).filter(|s| s.manual) {
                        s.manual = false;
                        save_region_cfg(&mut cfg, sw, sh, &s);
                    }
                    region = None;
                    moved_from = None;
                    reader.forget();
                    confirmed = false;
                    blind = 0;
                    blind_since = None;
                    last_detect = -DETECT_EVERY;
                    emit_status("looking for chat");
                }
                EngineCommand::SetRegion(r) => {
                    let (sw, sh) = source.size();
                    save_region_cfg(&mut cfg, sw, sh, &r);
                    tracker.pitch = r.pitch;
                    confirmed = false;
                    blind = 0;
                    blind_since = None;
                    moved_from = None;
                    mark_noted = false;
                    region = Some(r);
                    reader.forget();
                    emit_status("chat found");
                }
                EngineCommand::UpdateConfig(new_cfg) => {
                    // the engine's calibration is the newest: the window's settings may have an older one
                    let calib = cfg["calibration"].take();
                    cfg = new_cfg;
                    if calib.is_object() {
                        cfg["calibration"] = calib;
                    }
                    set_scripts(&parse_scripts(&cfg));
                    translator = Translator::from_config(&cfg);
                    let running = std::mem::replace(&mut timers, build_timers(&cfg, clock.clone()));
                    timers.carry_over(running);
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

        // paused during a game: nothing is read, but the timers go on and the end of the game is noticed (below)
        if paused && !was_in_game {
            emit_status("paused");
            rest(&cmd_rx, Duration::from_millis(200));
            continue;
        }

        // a new resolution, or the screen moved: the places found on the old one no longer hold
        let screen_check = if was_in_game { SCREEN_CHECK_EVERY } else { 3.0 * SCREEN_CHECK_EVERY };
        if !replay_mode && now - last_screen_check >= screen_check {
            last_screen_check = now;
            if source.refresh() {
                let ((w, h), (l, t)) = (source.size(), source.left_top());
                logger::info(&format!("the screen changed: now {w}x{h} at {l},{t}"));
                region = if was_in_game { load_saved_region(&cfg, w, h) } else { None };
                if let Some(ref r) = region {
                    tracker.pitch = r.pitch;
                }
                moved_from = None;
                reader.forget();
                confirmed = false;
                blind = 0;
                blind_since = None;
                clock_for = None;
                guessed_for = None;
                last_clock_try = f64::NEG_INFINITY;
                last_detect = now - DETECT_EVERY;
            }
        }

        // the connection to the translator is kept open while there is chat to translate
        if !paused && now - last_warm >= KEEP_WARM_EVERY && (was_in_game || now - last_client < 60.0) {
            translator.keep_warm();
            last_warm = now;
        }
        // reading models not needed for a while give their memory back (in a game, the readers stay longer: a
        // line in another script can come any time)
        if now - last_unload >= 15.0 {
            last_unload = now;
            let readers = if was_in_game || now - last_client < 60.0 { 600.0 } else { 30.0 };
            ld_vision::ocr::unload_unused(Duration::from_secs(30), Duration::from_secs_f64(readers));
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
            reader.forget();
            confirmed = false;
            blind = 0;
            blind_since = None;
            moved_from = None;
            silent_since = None;
            mark_noted = false;
            scoreboard = Scoreboard::new();
            roster = Roster::new(2);
            // nothing of this game carries into the next: its timers, tilt and lines already seen
            timers = build_timers(&cfg, clock.clone());
            radar = TiltRadar::new();
            tracker = LineTracker::new(&["player"], clock.clone());
            shown_msgs.clear();
            let _ = event_tx.send(EngineEvent::GameOver);
            tell_pos(None, now);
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

        if paused {
            emit_status("paused");
            if was_in_game {
                tell_timers(timers_now(&cfg, &mut timers, &tracker));
            }
            rest(&cmd_rx, Duration::from_millis(500));
            continue;
        }

        if !in_game_live {
            // Optionally read client lobby chat
            if cfg["translation"]["lobby_chat"].as_bool().unwrap_or(true) {
                if let Some(cl_rect) = client_rect(mon_lt.0, mon_lt.1, Some(mon_sz)) {
                    let cr = chat_rect(cl_rect);
                    tell_pos(Some(GamePos {
                        is_game: false,
                        x: cr.0,
                        width: cr.2,
                        bottom: cl_rect.1 + cl_rect.3,
                        top: cr.1,
                        rect_top: cr.1,
                        pitch: 14.0,
                        tft_spot: None,
                    }), now);
                    emit_status("reading the client's chat");
                    let crop = source.grab(Some((
                        cr.0.max(0) as usize,
                        cr.1.max(0) as usize,
                        cr.2.max(1) as usize,
                        cr.3.max(1) as usize,
                    )));
                    last_client = now;
                    // the same picture says the same: read only when it changed (and now and then when it did a little)
                    let changed = lobby_seen.as_ref().map_or(f64::INFINITY, |(f, _)| changed_pixels(f, &crop));
                    let read_ago = lobby_seen.as_ref().map_or(f64::INFINITY, |(_, t)| now - t);
                    if changed < 1.0 || (changed < 40.0 && read_ago < 10.0) {
                        rest(&cmd_rx, pace(auto_pace, period, iter_start.elapsed()));
                        continue;
                    }
                    let raw_lines = read_lobby_lines(&crop, cl_rect.3, threads);
                    lobby_seen = Some((crop.clone(), now));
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
                    rest(&cmd_rx, pace(auto_pace, period, iter_start.elapsed()));
                    continue;
                }
            }
            tell_pos(None, now);
            emit_status("waiting for the game");
            lobby_seen = None;
            rest(&cmd_rx, IDLE_LOOK);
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
            rest(&cmd_rx, Duration::from_millis(500));
            continue;
        }
        // the game is on another screen than the one read: say so, and read nothing (what is here is not the game)
        if !replay_mode && g_rect.is_none() {
            if game_rect(mon_lt.0, mon_lt.1, None).is_some() {
                let (w, h) = (mon_sz.0 as i32, mon_sz.1 as i32);
                tell_pos(Some(GamePos {
                    is_game: true,
                    x: w / 50,
                    width: w * 35 / 100,
                    top: h * 55 / 100,
                    rect_top: h * 55 / 100,
                    bottom: h * 85 / 100,
                    pitch: 14.0,
                    tft_spot: None,
                }), now);
                emit_status("the game is on another screen: choose that screen in the settings");
            }
            rest(&cmd_rx, Duration::from_millis(500));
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
            blind_since = None;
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
                moved_from = None;
                reader.forget();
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
                // (League: a quick look for chat of the size it had last time, and every sixth time the real
                // search, for chat of any size)
                let size = load_saved_region(&cfg, mon_sz.0, mon_sz.1).map_or(11.5 * gr.3 as f64 / 1080.0, |r| r.pitch);
                let quick = |real: bool| (!real && !ld_vision::detect::is_tft()).then_some(size);
                let left = quick(detect_tries % 6 == 1);
                let found = find_chat_side(source.as_ref(), mon_sz, gr, threads, true, false, left).or_else(|| {
                    if detect_tries % 3 == 0 {
                        let right = quick(detect_tries % 12 == 3);
                        find_chat_side(source.as_ref(), mon_sz, gr, threads, false, true, right)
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
                    blind_since = None;
                    region = Some(found); // saved once chat is read there
                }
            }
            if region.is_none() {
                if let Some(gr) = g_rect {
                    let gt = gr.1 + (gr.3 as f64 * 0.55) as i32;
                    tell_pos(Some(GamePos {
                        is_game: true,
                        x: gr.0 + (gr.2 as f64 * 0.02) as i32,
                        width: (gr.2 as f64 * 0.35) as i32,
                        top: gt,
                        rect_top: gt,
                        bottom: gr.1 + (gr.3 as f64 * 0.85) as i32,
                        pitch: 14.0,
                        tft_spot: tft_spot(g_rect),
                    }), now);
                }
                rest(&cmd_rx, pace(auto_pace, period, iter_start.elapsed()));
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
                        reader.forget();
                        confirmed = false; // saved once chat is read there
                        blind = 0;
                        blind_since = None;
                        region = Some(r);
                    }
                }
            }
        }

        let reg = region.as_ref().unwrap().clone();
        let (rx_base, ry_base, rw_base, rh_base) = reg.rect(max_lines);
        tell_pos(Some(GamePos {
            is_game: true,
            x: reg.x,
            width: reg.width,
            top: reg.top,
            rect_top: ry_base as i32,
            bottom: reg.bottom,
            pitch: reg.pitch,
            tft_spot: tft_spot(g_rect),
        }), now);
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
        // each line is read when it is new, and known by its pixels after that
        let ocr_t0 = Instant::now();
        let read = reader.tick(now, &full_crop, &reg, rx as i32, ry as i32, tracker.has_pending(), threads, &mut roster);
        ocr_frames += 1;
        ocr_ms_sum += ocr_t0.elapsed().as_secs_f64() * 1000.0;

        if let Some(lines) = read {
            let saw_real = lines.iter().any(|l| is_real(l, reg.no_stamps) && l.info.cls_str() != "other");
            if saw_real {
                silent_since = None;
                moved_wait = 1.0;
            } else if confirmed && !reg.manual {
                // Usually the chat just faded out. But players can move the chat box mid-game: after a quiet
                // stretch, search the game's chat area (not the whole screen) at most once per moved_check_after.
                let since = *silent_since.get_or_insert(now);
                if now - since >= moved_check_after && now - last_moved_check >= moved_check_after * moved_wait {
                    last_moved_check = now;
                    moved_checks += 1;
                    if let Some(gr) = g_rect {
                        // the usual side first, then the right side (above the minimap, top right)
                        // (it keeps its size when it is moved)
                        let quick = !reg.no_stamps && !ld_vision::detect::is_tft();
                        let like = (quick && moved_checks % 4 != 0).then_some(reg.pitch);
                        // no quick look for this chat: after the first search, search half as often
                        moved_wait = if quick { 1.0 } else { 2.0 };
                        let found = find_chat_side(source.as_ref(), mon_sz, gr, threads, false, false, like)
                            .or_else(|| find_chat_side(source.as_ref(), mon_sz, gr, threads, false, true, like));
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
                                    // trusted, and saved, only once chat is read there
                                    moved_from = Some(reg.clone());
                                    region = Some(found);
                                    confirmed = false;
                                    blind = 0;
                                    blind_since = None;
                                    silent_since = None;
                                }
                            }
                        }
                    }
                }
            }
            if !saw_real {
                blind += 1;
                let since = *blind_since.get_or_insert(now);
                if !confirmed && blind >= BLIND_READS && now - since >= BLIND_SECS {
                    blind = 0;
                    blind_since = None;
                    if reg.manual {
                        if !mark_noted {
                            mark_noted = true;
                            logger::info("No real chat lines for a while; the player marked this place, so it stays");
                        }
                    } else if let Some(old) = moved_from.take() {
                        logger::info(&format!("no chat at the new place: back to x={} bottom={}", old.x, old.bottom));
                        tracker.pitch = old.pitch;
                        region = Some(old);
                        confirmed = true;
                    } else {
                        logger::info("No real chat lines for a while; clearing unconfirmed region to re-detect");
                        region = None;
                    }
                }
            } else {
                blind = 0;
                blind_since = None;
                if !confirmed {
                    confirmed = true;
                    moved_from = None;
                    if !reg.guessed && !reg.manual {
                        save_found_region(&mut cfg, mon_sz.0, mon_sz.1, &reg);
                    }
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
        }

        tell_timers(timers_now(&cfg, &mut timers, &tracker));

        if now - last_perf >= PERF_EVERY {
            let avg = if ocr_frames > 0 {
                ocr_ms_sum / (ocr_frames as f64)
            } else {
                0.0
            };
            logger::info(&format!(
                "PERF ocr_frames={ocr_frames} avg_ocr_ms={avg:.1} {}",
                reader.stats()
            ));
            reader.reset_stats();
            ocr_frames = 0;
            ocr_ms_sum = 0.0;
            last_perf = now;
        }

        rest(&cmd_rx, pace(auto_pace, period, iter_start.elapsed()));
    }
}

/// The timers to show now (none while they are turned off).
fn timers_now(cfg: &Value, timers: &mut Timers, tracker: &LineTracker) -> Vec<ld_core::timers::TimerView> {
    if !cfg["timers"]["enabled"].as_bool().unwrap_or(true) {
        return Vec::new();
    }
    timers.set_game_now(tracker.game_now());
    timers.view()
}

/// Waits, at most until the app says something.
fn rest(cmd_rx: &Receiver<EngineCommand>, time: Duration) {
    let t0 = Instant::now();
    let mut sel = crossbeam_channel::Select::new();
    sel.recv(cmd_rx);
    // (also "ready" when the app's end is gone: nothing will come then)
    if sel.ready_timeout(time).is_ok() && cmd_rx.is_empty() {
        std::thread::sleep(time.saturating_sub(t0.elapsed()));
    }
}

/// How many pixels differ visibly between two pictures (infinite when their sizes do).
fn changed_pixels(a: &Frame, b: &Frame) -> f64 {
    if (a.width, a.height) != (b.width, b.height) {
        return f64::INFINITY;
    }
    a.bgr.chunks_exact(3).zip(b.bgr.chunks_exact(3)).filter(|(p, q)| p.iter().zip(*q).any(|(x, y)| x.abs_diff(*y) > 16)).count() as f64
}

/// How long to wait before the next chat check, given how long this one took.
fn pace(auto: bool, period: Duration, work: Duration) -> Duration {
    if !auto {
        return period.saturating_sub(work);
    }
    let target = (work * 2).clamp(Duration::from_millis(500), Duration::from_millis(2000));
    target.saturating_sub(work)
}
