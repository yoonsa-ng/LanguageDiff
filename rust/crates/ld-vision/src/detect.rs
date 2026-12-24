use rapidfuzz::fuzz;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::sync::OnceLock;

use crate::capture::Frame;
use crate::ocr::{ocr_fragments, Fragment};

pub const SEARCH: (f64, f64, f64, f64) = (0.0, 0.28, 0.42, 0.985);

/// Teamfight Tactics lets the player move the chat box anywhere (top left is common): while it is the game, the
/// search for the chat covers the whole left side, not just where League keeps it.
static TFT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_tft(on: bool) {
    TFT.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn is_tft() -> bool {
    TFT.load(std::sync::atomic::Ordering::Relaxed)
}

/// Where the chat search starts, as a share of the game's height.
fn search_top() -> f64 {
    if TFT.load(std::sync::atomic::Ordering::Relaxed) { 0.03 } else { SEARCH.1 }
}
pub const HELP_TEXT: &str = "type /help for a list of commands";
pub const PITCH_PER_HEIGHT: f64 = 0.83;

fn ts_rx() -> &'static Regex {
    static RX: OnceLock<Regex> = OnceLock::new();
    RX.get_or_init(|| {
        Regex::new(r"^\[?[\dOoIl|]{1,2}[:.;,]\s?[\dOoIl|SZB]\s?[\dOoIl|SZB]").unwrap()
    })
}

fn ampm_check(text: &str) -> bool {
    static AMPM: OnceLock<Regex> = OnceLock::new();
    static TRAIL_NUM: OnceLock<Regex> = OnceLock::new();
    let ampm = AMPM.get_or_init(|| Regex::new(r"^[AaPp](?:\.?\s?[Mm])?\.?$|^[AaPp]\.?\s?[Mm]\b").unwrap());
    let trail = TRAIL_NUM.get_or_init(|| Regex::new(r"^(?:\d|%|\s?[:.,/]\s?\d)").unwrap());
    let _ = trail;
    ampm.is_match(text.trim())
}

fn ts_matches_fragment(text: &str) -> bool {
    let t = text.trim();
    let Some(m) = ts_rx().find(t) else { return false };
    let rest = &t[m.end()..];
    if rest.chars().next().map(|c| c.is_ascii_digit() || c == '%').unwrap_or(false) {
        return false;
    }
    static BAD_CONT: OnceLock<Regex> = OnceLock::new();
    static AMPM_FOLLOW: OnceLock<Regex> = OnceLock::new();
    let bad = BAD_CONT.get_or_init(|| Regex::new(r"^\s?[:.,/]\s?\d").unwrap());
    let apm = AMPM_FOLLOW.get_or_init(|| Regex::new(r"^\s?[AaPp]\.?\s?[Mm]\b").unwrap());
    if bad.is_match(rest) || apm.is_match(rest) {
        return false;
    }
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatRegion {
    pub x: i32,
    pub top: i32,
    pub bottom: i32,
    pub pitch: f64,
    pub width: i32,
    pub guessed: bool,
    /// the chat has no timestamps (the player turned them off): it was found by its "Name (Champion)" lines
    #[serde(default)]
    pub no_stamps: bool,
    /// marked by the player: the app does not replace it with a place it finds itself
    #[serde(default)]
    pub manual: bool,
}

/// A row that starts like a chat line: "[All] ..." or "Name (Champion) ...". Used to find chat without
/// timestamps, and to tell a new line from a wrapped one there.
pub fn starts_chat_line(text: &str) -> bool {
    static RX: OnceLock<Regex> = OnceLock::new();
    // League's "Name (Champion)", or TFT's "[All] Name:" (no champion)
    RX.get_or_init(|| {
        Regex::new(r"^(?:(?:\[[^\]]{1,14}\]\s*)?[^()\[\]]{1,30}?\s?\([^()\d]{2,24}\)|\[(?:All|Team|Party)\]\s*[^\[\]():]{2,24}?\s*:)")
            .unwrap()
    })
        .is_match(text.trim())
}

impl ChatRegion {
    pub fn rect(&self, max_lines: usize) -> (usize, usize, usize, usize) {
        let top = (self.top as f64)
            .min(self.bottom as f64 - (max_lines as f64) * self.pitch)
            as i32;
        let rx = (self.x - 6).max(0) as usize;
        let ry = top.max(0) as usize;
        let rw = self.width.max(1) as usize;
        // measured from where the area really starts: a chat near the top of the screen (TFT) must not push
        // the area down below the chat, into the typing box and the trait list
        let rh = ((self.bottom - top.max(0)) as f64 + 1.2 * self.pitch).max(1.0) as usize;
        (rx, ry, rw, rh)
    }
}

pub fn find_column(ts: &[(f64, f64, f64)], min_pitch: f64, max_pitch: f64) -> Option<(Vec<(f64, f64, f64)>, f64)> {
    let mut best: Option<(Vec<(f64, f64, f64)>, f64)> = None;
    for &(x0, _, _) in ts {
        let mut col: Vec<(f64, f64, f64)> = ts
            .iter()
            .copied()
            .filter(|t| (t.0 - x0).abs() <= (0.4 * t.2).max(5.0))
            .collect();
        if col.len() < 3 {
            continue;
        }
        col.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
        let d: Vec<f64> = col
            .windows(2)
            .map(|w| w[1].1 - w[0].1)
            .filter(|&gap| gap > 4.0)
            .collect();
        if d.len() < 2 {
            continue;
        }
        // The line pitch: the gap that most other gaps are a whole multiple of. Taking the middle gap fails when
        // most messages wrap to two lines (it comes out doubled).
        let fits = |p: f64, g: f64| {
            let r = (g / p).round();
            (1.0..=4.0).contains(&r) && (g / p - r).abs() < 0.22
        };
        // half a gap too: when every message wraps, no two timestamps are one line apart
        let Some(pitch) = d
            .iter()
            .flat_map(|&g| [g, g * 0.5])
            .filter(|&p| p >= min_pitch && p <= max_pitch)
            .map(|p| {
                // average the gaps that are one line apart, for a steadier value
                let ones: Vec<f64> = d.iter().copied().filter(|&g| (g / p - 1.0).abs() < 0.22).collect();
                let p = if ones.is_empty() { p } else { ones.iter().sum::<f64>() / ones.len() as f64 };
                (p, d.iter().filter(|&&g| fits(p, g)).count())
            })
            // most gaps explained; on a tie the larger pitch (half of a one-line gap also explains every gap)
            .max_by(|a, b| a.1.cmp(&b.1).then(a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal)))
            .filter(|&(_, n)| n >= 2)
            .map(|(p, _)| p)
        else {
            continue;
        };
        let mut chain = vec![col[0]];
        for &c in &col[1..] {
            let g = (c.1 - chain.last().unwrap().1) / pitch;
            let rg = g.round();
            // up to 4 lines apart: a message can wrap, and a timestamp between can be misread
            if (g - rg).abs() < 0.3 && (1.0..=4.0).contains(&rg) {
                chain.push(c);
            } else if chain.len() < 3 {
                chain = vec![c];
            } else {
                break;
            }
        }
        if chain.len() >= 3 && best.as_ref().map(|b| chain.len() > b.0.len()).unwrap_or(true) {
            best = Some((chain, pitch));
        }
    }
    best
}

pub fn is_help(text: &str) -> bool {
    let t = text.to_lowercase();
    let t = t.trim();
    t.chars().count() >= 18 && fuzz::ratio(t.chars(), HELP_TEXT.chars()) * 100.0 >= 72.0
}

fn clock_time(idx: usize, frags: &[Fragment]) -> bool {
    static FIRST_WORD: OnceLock<Regex> = OnceLock::new();
    let fw = FIRST_WORD.get_or_init(|| Regex::new(r"^\S+\s*").unwrap());
    let d = &frags[idx];
    let after_first = fw.replace(d.text.trim(), "");
    if ampm_check(&after_first) {
        return true;
    }
    let right = d.x + d.w;
    let cy = d.y + d.h * 0.5;
    frags.iter().enumerate().any(|(j, o)| {
        if j == idx {
            return false;
        }
        let ocy = o.y + o.h * 0.5;
        ampm_check(&o.text)
            && (ocy - cy).abs() < 0.5 * d.h
            && -0.2 * d.h <= o.x - right
            && o.x - right <= 1.5 * d.h
    })
}

fn timestamps(
    frame: &Frame,
    box_rect: (usize, usize, usize, usize),
    scale: f64,
    threads: Option<usize>,
    helps: &mut Vec<(f64, f64, f64)>,
    chat_rows: &mut Vec<(f64, f64, f64)>,
) -> Vec<(f64, f64, f64)> {
    let (x0, y0, x1, y1) = box_rect;
    let tile = (1500.0 / scale) as usize;
    let step = ((tile as f64 * 0.85) as usize).max(1);
    let end_x = (x1.saturating_sub(tile / 6)).max(x0 + 1);
    let mut ts: Vec<(f64, f64, f64)> = Vec::new();

    let mut tx = x0;
    while tx < end_x {
        let tw = x1.min(tx + tile).saturating_sub(tx);
        let th = y1.saturating_sub(y0);
        if tw < 40 || th == 0 {
            tx += step;
            continue;
        }
        let sub = frame.crop(tx, y0, tw, th);
        let rw = ((sub.width as f64 * scale).round() as usize).max(1);
        let rh = ((sub.height as f64 * scale).round() as usize).max(1);
        let reg = sub.resize(rw, rh, scale >= 1.0);
        let Ok(frags) = ocr_fragments(&reg, scale, threads, None, None) else {
            tx += step;
            continue;
        };
        // rows that start like a chat line (for chat without timestamps): the fragments of one row, left to right
        let mut order: Vec<&Fragment> = frags.iter().collect();
        order.sort_by(|a, b| (a.y + a.h * 0.5).partial_cmp(&(b.y + b.h * 0.5)).unwrap_or(std::cmp::Ordering::Equal));
        let mut rows: Vec<Vec<&Fragment>> = Vec::new();
        for f in order {
            let cy = f.y + f.h * 0.5;
            match rows.last_mut() {
                Some(r) if (r[0].y + r[0].h * 0.5 - cy).abs() < 0.45 * r[0].h => r.push(f),
                _ => rows.push(vec![f]),
            }
        }
        for mut r in rows {
            r.sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal));
            let text: String = r.iter().map(|f| f.text.trim()).collect::<Vec<_>>().join(" ");
            if starts_chat_line(&text) {
                let f = r[0];
                chat_rows.push((f.x + tx as f64, f.y + y0 as f64 + f.h * 0.5, f.h));
            }
        }
        for (idx, d) in frags.iter().enumerate() {
            if is_help(&d.text) {
                helps.push((d.x + tx as f64, d.y + y0 as f64 + d.h * 0.5, d.h));
            }
            if ts_matches_fragment(&d.text) && !clock_time(idx, &frags) {
                let t = (d.x + tx as f64, d.y + y0 as f64 + d.h * 0.5, d.h);
                if !ts
                    .iter()
                    .any(|u| (t.0 - u.0).abs() < 0.6 * t.2 && (t.1 - u.1).abs() < 0.5 * t.2)
                {
                    ts.push(t);
                }
            }
        }
        tx += step;
    }
    ts
}

/// Whether chat with timestamps could be in `area`: rows of letters below each other that start with a time. About
/// a hundredth of the work of the real search, so the search only has to run when this says yes. `pitches`: the row
/// heights to try.
pub fn maybe_chat(area: &Frame, pitches: &[f64], threads: Option<usize>) -> bool {
    let (w, h) = (area.width, area.height);
    if w < 60 || h < 40 {
        return false;
    }
    let v: Vec<u8> = area.bgr.chunks_exact(3).map(|p| p[0].max(p[1]).max(p[2])).collect();
    let mut sums: Vec<(usize, Vec<u32>)> = Vec::new();
    let mut asked: Vec<(f64, f64)> = Vec::new();
    for &p in pitches {
        let reach = ((p / 9.0).round() as usize).max(1);
        if !sums.iter().any(|s| s.0 == reach) {
            sums.push((reach, letter_sums(&v, w, h, reach)));
        }
        let sum = &sums.iter().find(|s| s.0 == reach).unwrap().1;
        // letter pixels in a box (what is outside the area counts as empty)
        let count = |x0: f64, y0: f64, x1: f64, y1: f64| -> f64 {
            let cx = |x: f64| x.round().clamp(0.0, w as f64) as usize;
            let cy = |y: f64| y.round().clamp(0.0, h as f64) as usize;
            let (x0, x1, y0, y1) = (cx(x0), cx(x1), cy(y0), cy(y1));
            let at = |x: usize, y: usize| sum[y * (w + 1) + x] as i64;
            (at(x1, y1) - at(x0, y1) - at(x1, y0) + at(x0, y0)) as f64
        };
        let (dx, dy) = ((p / 6.0).max(1.0), (p / 8.0).max(1.0));
        // (rows, x, their middles)
        let mut columns: Vec<(usize, f64, Vec<f64>)> = Vec::new();
        let mut x = 0.0;
        while x + 3.0 * p < w as f64 {
            // rows with letters where a time would be, more after it, nothing left of it, and a gap above and below
            let mut rows: Vec<(f64, f64)> = Vec::new();
            let mut c = 0.5 * p;
            while c < h as f64 {
                let n = count(x, c - 0.42 * p, x + 2.4 * p, c + 0.42 * p);
                if n >= 1.2 * p
                    && count(x - 0.9 * p, c - 0.42 * p, x - 0.15 * p, c + 0.42 * p) <= 0.12 * n
                    && count(x, c - 0.58 * p, x + 2.4 * p, c - 0.45 * p) <= 0.12 * n
                    && count(x + 2.6 * p, c - 0.42 * p, x + 7.0 * p, c + 0.42 * p) >= 1.5 * p
                {
                    match rows.last_mut() {
                        Some(r) if c - r.0 < 0.6 * p => {
                            if n > r.1 {
                                *r = (c, n);
                            }
                        }
                        _ => rows.push((c, n)),
                    }
                }
                c += dy;
            }
            // those in step with each other (a message can take up to 4 rows)
            let mut chain: Vec<f64> = Vec::new();
            let mut best: Vec<f64> = Vec::new();
            for &(c, _) in &rows {
                let k = chain.last().map_or(1.0, |l| (c - l) / p);
                if !((k - k.round()).abs() < 0.3 && (1.0..=4.0).contains(&k.round())) {
                    chain.clear();
                }
                chain.push(c);
                if chain.len() > best.len() {
                    best = chain.clone();
                }
            }
            if best.len() >= 3 {
                columns.push((best.len(), x, best));
            }
            x += dx;
        }
        columns.sort_by(|a, b| b.0.cmp(&a.0));
        let mut tried: Vec<f64> = Vec::new();
        for (_, x, rows) in columns {
            if tried.len() >= 4 {
                break;
            }
            if tried.iter().any(|t| (t - x).abs() < 0.6 * p) {
                continue;
            }
            tried.push(x);
            let scale = crate::ocr::chat_scale(p);
            let mut spots: Vec<f64> = rows
                .iter()
                .rev() // the lowest ones are the newest
                .filter(|c| !asked.iter().any(|a| (a.0 - x).abs() < 0.6 * p && (a.1 - **c).abs() < 0.4 * p))
                .copied()
                .collect();
            // three at first, and three more when one of those is a time
            let mut stamps = 0;
            for _ in 0..2 {
                let some: Vec<f64> = spots.drain(..spots.len().min(3)).collect();
                if some.is_empty() {
                    break;
                }
                let crops: Vec<Frame> = some
                    .iter()
                    .map(|c| {
                        let (x0, y0) = ((x - 0.4 * p).max(0.0) as usize, (c - 0.56 * p).max(0.0) as usize);
                        crate::ocr::preprocess(&area.crop(x0, y0, (4.6 * p) as usize, (1.12 * p).round() as usize), scale, "raw")
                    })
                    .collect();
                asked.extend(some.iter().map(|&c| (x, c)));
                let Ok(texts) = crate::ocr::read_small(&crops, threads) else { return true };
                stamps += texts.iter().filter(|(t, _)| crate::reader::maybe_stamp(t)).count();
                if stamps == 0 {
                    break;
                }
            }
            if stamps >= 3 {
                return true;
            }
        }
    }
    false
}

/// For every point, how many letter pixels are left of and above it: bright ones with something dark beside them.
fn letter_sums(v: &[u8], w: usize, h: usize, reach: usize) -> Vec<u32> {
    let mut sum = vec![0u32; (w + 1) * (h + 1)];
    for y in 0..h {
        let row = &v[y * w..(y + 1) * w];
        let (above, below) = sum.split_at_mut((y + 1) * (w + 1));
        let above = &above[y * (w + 1)..];
        let mut n = 0u32;
        for x in 0..w {
            if row[x] >= 150 && row[x.saturating_sub(reach)..(x + reach + 1).min(w)].iter().any(|&d| d < 100) {
                n += 1;
            }
            below[x + 1] = above[x + 1] + n;
        }
    }
    sum
}

pub fn pitch_range(screen_h: usize) -> (f64, f64) {
    // players can make chat a lot bigger than the default (about 16 px apart at 1080p)
    (7.0, 2.2 * 11.5 * screen_h as f64 / 1080.0)
}

/// The right side of the game window, for players who moved the chat there (above the minimap, or the top
/// right). Searched less often than the usual left side.
pub const SEARCH_RIGHT: (f64, f64, f64, f64) = (0.55, 0.08, 1.0, 0.985);

pub fn game_search_box_right(game: (i32, i32, i32, i32)) -> (i32, i32, i32, i32) {
    let (gx, gy, gw, gh) = game;
    let x0 = gx + (gw as f64 * SEARCH_RIGHT.0) as i32;
    let y0 = gy + (gh as f64 * SEARCH_RIGHT.1) as i32;
    let x1 = gx + (gw as f64 * SEARCH_RIGHT.2) as i32;
    let y1 = gy + (gh as f64 * SEARCH_RIGHT.3) as i32;
    (x0, y0, x1 - x0, y1 - y0)
}

pub fn game_search_box(game: (i32, i32, i32, i32)) -> (i32, i32, i32, i32) {
    let (gx, gy, gw, gh) = game;
    let x0 = gx + (gw as f64 * SEARCH.0) as i32;
    let y0 = gy + (gh as f64 * search_top()) as i32;
    let x1 = gx + (gw as f64 * SEARCH.2) as i32;
    let y1 = gy + (gh as f64 * SEARCH.3) as i32;
    (x0, y0, x1 - x0, y1 - y0)
}

fn from_help(
    helps: &[(f64, f64, f64)],
    ts: &[(f64, f64, f64)],
    screen_h: usize,
    width_cap: f64,
) -> Option<ChatRegion> {
    let &(x, cy, h) = helps
        .iter()
        .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))?;
    let (lo, hi) = pitch_range(screen_h);
    // a guess from the /help line's height: kept near the default size (the timestamps refine it later)
    let hi = hi.min(1.5 * 11.5 * screen_h as f64 / 1080.0);
    let pitch = (PITCH_PER_HEIGHT * h)
        .max(11.0 * screen_h as f64 / 1080.0)
        .max(lo)
        .min(hi);
    let mut bottom = cy;
    for t in ts {
        if (t.0 - x).abs() <= (0.6 * h).max(5.0) && cy < t.1 && t.1 < cy + 4.0 * pitch {
            bottom = bottom.max(t.1);
        }
    }
    Some(ChatRegion {
        x: x.round() as i32,
        top: (cy - pitch * 0.5) as i32,
        bottom: (bottom + pitch * 0.5) as i32,
        pitch,
        width: width_cap as i32,
        guessed: true,
        no_stamps: false,
        manual: false,
    })
}

pub fn detect_chat(
    frame: &Frame,
    scale: Option<f64>,
    threads: Option<usize>,
    search: Option<(i32, i32, i32, i32)>,
    game: Option<(i32, i32, i32, i32)>,
    use_help: bool,
) -> Option<ChatRegion> {
    detect_chat_side(frame, scale, threads, search, game, use_help, false)
}

/// `detect_chat`, searching the right side of the game window (`game_search_box_right`) when `right`.
pub fn detect_chat_side(
    frame: &Frame,
    scale: Option<f64>,
    threads: Option<usize>,
    search: Option<(i32, i32, i32, i32)>,
    game: Option<(i32, i32, i32, i32)>,
    use_help: bool,
    right: bool,
) -> Option<ChatRegion> {
    let w = frame.width;
    let mut h = frame.height;
    let boxes: Vec<(usize, usize, usize, usize)> = if let Some(g) = game {
        let (bx, by, bw, bh) = if right { game_search_box_right(g) } else { game_search_box(g) };
        h = g.3.max(1) as usize;
        vec![(
            bx.max(0) as usize,
            by.max(0) as usize,
            (bx + bw).max(0).min(w as i32) as usize,
            (by + bh).max(0).min(frame.height as i32) as usize,
        )]
    } else if let Some(s) = search {
        vec![(
            (s.0 - 10).max(0) as usize,
            (s.1 - 10).max(0) as usize,
            ((s.0 + s.2 + 10) as usize).min(w),
            ((s.1 + s.3 + 10) as usize).min(frame.height),
        )]
    } else {
        let mut b = vec![(
            (w as f64 * SEARCH.0) as usize,
            (h as f64 * search_top()) as usize,
            (w as f64 * SEARCH.2) as usize,
            (h as f64 * SEARCH.3) as usize,
        )];
        if w as f64 / h.max(1) as f64 > 2.0 {
            b.push((
                ((w as f64 * SEARCH.2) as usize).saturating_sub(200),
                (h as f64 * SEARCH.1) as usize,
                w,
                (h as f64 * SEARCH.3) as usize,
            ));
        }
        b
    };

    let target_s = ((1.5 * 1080.0 / h as f64) * 100.0).round() / 100.0;
    let scales: Vec<f64> = if let Some(sc) = scale {
        vec![sc]
    } else if game.is_some() {
        vec![target_s]
    } else {
        let mut set: HashSet<i64> = HashSet::new();
        let mut v = Vec::new();
        for s in [target_s, 1.5] {
            let key = (s * 100.0).round() as i64;
            if set.insert(key) {
                v.push(s);
            }
        }
        v.sort_by(|a, b| {
            (a - target_s)
                .abs()
                .partial_cmp(&(b - target_s).abs())
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        v
    };

    let (min_p, max_p) = pitch_range(h);
    let mut found: Option<(Vec<(f64, f64, f64)>, f64)> = None;
    let mut helps = Vec::new();
    let mut all_ts = Vec::new();
    let mut chat_rows = Vec::new();

    'outer: for &bx in &boxes {
        for &s in &scales {
            let ts = timestamps(frame, bx, s, threads, &mut helps, &mut chat_rows);
            all_ts.extend_from_slice(&ts);
            if let Some(f) = find_column(&ts, min_p, max_p) {
                found = Some(f);
                break 'outer;
            }
        }
    }

    let base_w = game.map(|g| g.2 as f64).unwrap_or(w as f64);
    // no timestamps: a column of rows that start like chat lines ("Name (Champion) ..."), at least 4 of them
    let mut no_stamps = false;
    if found.is_none() {
        let mut dedup: Vec<(f64, f64, f64)> = Vec::new();
        for t in chat_rows {
            if !dedup.iter().any(|u| (t.0 - u.0).abs() < 0.6 * t.2 && (t.1 - u.1).abs() < 0.5 * t.2) {
                dedup.push(t);
            }
        }
        if let Some(f) = find_column(&dedup, min_p, max_p).filter(|f| f.0.len() >= 4) {
            found = Some(f);
            no_stamps = true;
        }
    }
    if let Some((chain, pitch)) = found {
        let mut xs: Vec<f64> = chain.iter().map(|c| c.0).collect();
        xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let x = xs[xs.len() / 2].round() as i32;
        let top = (chain[0].1 - pitch * 0.5) as i32;
        let bottom = (chain.last().unwrap().1 + pitch * 0.5) as i32;
        let mut width = ((base_w * 0.4).min(pitch * 56.0)) as i32;
        if let Some(s) = search {
            width = width.max(s.0 + s.2 - x + 6);
        }
        return Some(ChatRegion {
            x,
            top,
            bottom,
            pitch,
            width,
            guessed: false,
            no_stamps,
            manual: false,
        });
    }

    if !use_help {
        return None;
    }
    let mut r = from_help(&helps, &all_ts, h, base_w * 0.4)?;
    if let Some(s) = search {
        r.width = r.width.max(s.0 + s.2 - r.x + 6);
    }
    Some(r)
}

pub fn region_from_rect(rect: (i32, i32, i32, i32), screen_h: usize) -> ChatRegion {
    let (x, y, w, h) = rect;
    let pitch = 11.0 * screen_h as f64 / 1080.0;
    ChatRegion {
        x: x + 4,
        top: y,
        bottom: y + h - (1.2 * pitch) as i32,
        pitch,
        width: w,
        guessed: false,
        // marked by hand: the player says this is chat, so lines are read with or without timestamps
        no_stamps: true,
        manual: true,
    }
}

/// The share (0..1) of `strip`'s span from `from` to `to` (fractions of its width) crossed by its strongest
/// straight horizontal edge. TFT's shop bar (bottom) and round tracker (top middle) have one; scenery
/// hardly ever does.
pub fn straight_edge_score(strip: &Frame, from: f64, to: f64) -> f64 {
    let (w, h) = (strip.width, strip.height);
    if w < 50 || h < 4 {
        return 0.0;
    }
    let gray = strip.to_gray();
    let (x0, x1) = ((w as f64 * from) as usize, (w as f64 * to) as usize);
    let mut best = 0.0_f64;
    for y in 0..h - 2 {
        let (mut up, mut down, mut n) = (0usize, 0usize, 0usize);
        for x in (x0..x1).step_by(2) {
            let a = gray[y * w + x] as i32;
            let b = gray[(y + 2) * w + x] as i32;
            n += 1;
            if b - a >= 18 {
                up += 1;
            } else if a - b >= 18 {
                down += 1;
            }
        }
        best = best.max(up.max(down) as f64 / n.max(1) as f64);
    }
    best
}

/// Whether a TFT game (not the lobby) shows in `game` (the game window's picture): its shop bar or its round
/// tracker.
pub fn tft_in_game_view(game: &Frame) -> bool {
    let (w, h) = (game.width, game.height);
    if w < 200 || h < 200 {
        return false;
    }
    let (t, b) = tft_view_strips(w, h);
    tft_in_game_strips(&game.crop(t.0, t.1, t.2, t.3), &game.crop(b.0, b.1, b.2, b.3))
}

/// Where (x, y, w, h, in a `w`x`h` game window) the round tracker's strip (top) and the shop bar's strip
/// (bottom) are.
pub fn tft_view_strips(w: usize, h: usize) -> ((usize, usize, usize, usize), (usize, usize, usize, usize)) {
    let bottom = h * 78 / 100;
    ((0, 0, w, h * 6 / 100), (0, bottom, w, h - bottom))
}

/// `tft_in_game_view` from the two strips alone (cheaper to grab than the whole window).
pub fn tft_in_game_strips(top: &Frame, bottom: &Frame) -> bool {
    straight_edge_score(bottom, 0.20, 0.78) >= TFT_EDGE_MIN || straight_edge_score(top, 0.40, 0.60) >= TFT_EDGE_MIN
}

pub const TFT_EDGE_MIN: f64 = 0.92;
