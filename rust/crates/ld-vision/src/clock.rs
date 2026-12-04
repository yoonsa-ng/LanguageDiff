//! Finds the game clock (the "mm:ss" in the game's top-right stats bar) so the timer box can sit right under it.
//! Done once per game window size: the clock does not move while the window keeps its size. Works from screen
//! pixels only, at any resolution, HUD scale or client language (the clock is digits either way).
use regex::Regex;
use std::sync::OnceLock;

use crate::capture::Frame;
use crate::ocr::{ocr_fragments, preprocess};

/// Where to put the timer box, in the same pixels as the game rect it was found in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClockSpot {
    /// right edge of the clock's text: the timer box lines up its right side with it
    pub right: i32,
    /// just below the clock and the FPS / ping line under it, if that is shown
    pub below: i32,
    /// the game time the clock showed, in seconds
    pub secs: Option<f64>,
    /// false: not seen (loading screen, hidden HUD): a guess from the window size
    pub found: bool,
}

/// The part of the game window to read: its top-right corner.
pub fn clock_strip(game: (i32, i32, i32, i32)) -> (i32, i32, i32, i32) {
    let (gx, gy, gw, gh) = game;
    let w = ((gw as f64) * 0.30).min(gh as f64 * 0.75).round() as i32;
    let h = ((gh as f64) * 0.09).round() as i32;
    (gx + gw - w, gy, w, h)
}

/// A guess for when the clock is not seen: where it sits with the default HUD, scaled to the window.
pub fn clock_fallback(game: (i32, i32, i32, i32)) -> ClockSpot {
    let (gx, gy, gw, gh) = game;
    ClockSpot {
        right: gx + gw - (gh as f64 * 0.02).round() as i32,
        below: gy + (gh as f64 * 0.055).round() as i32,
        secs: None,
        found: false,
    }
}

fn clock_rx() -> &'static Regex {
    static RX: OnceLock<Regex> = OnceLock::new();
    // the clock may be read together with its icon ("O 12:34", "©12:34"): take the time at the end
    RX.get_or_init(|| Regex::new(r"(\d{1,3})\s?[:.]\s?([0-5]\d)$").unwrap())
}

/// Reads `strip` (the pixels of `clock_strip`, which starts at strip_x, strip_y) for the clock.
pub fn find_clock(strip: &Frame, strip_x: i32, strip_y: i32, game_h: i32, threads: Option<usize>) -> Option<ClockSpot> {
    if strip.width < 40 || strip.height < 16 {
        return None;
    }
    // the clock's digits are about 1.2% of the window's height: bring small windows up to a readable size
    let scale = (1440.0 / game_h.max(1) as f64).clamp(1.0, 3.0);
    let img = if scale > 1.01 { preprocess(strip, scale, "raw") } else { strip.clone() };
    let frags = ocr_fragments(&img, scale, threads, None, None).ok()?;
    // the clock: a time at the right of the top row (the stats bar is the top text in the corner)
    let clock = frags
        .iter()
        .filter_map(|f| {
            let t = f.text.trim();
            let c = clock_rx().captures(t)?;
            let m: f64 = c[1].parse().ok()?;
            let s: f64 = c[2].parse().ok()?;
            Some((f, m * 60.0 + s))
        })
        .filter(|(f, _)| f.y < strip.height as f64 * 0.6)
        .max_by(|a, b| (a.0.x + a.0.w).partial_cmp(&(b.0.x + b.0.w)).unwrap_or(std::cmp::Ordering::Equal))?;
    let (cf, secs) = clock;
    let right = cf.x + cf.w;
    // the FPS / ping line under the clock ends where the clock ends: go below it. Other text there (another
    // app's widget, a chat box moved to the corner) does not line up on the right and is left alone.
    let mut bottom = cf.y + cf.h;
    let mut rows: Vec<&crate::ocr::Fragment> = frags.iter().filter(|f| f.y > cf.y + cf.h * 0.5).collect();
    rows.sort_by(|a, b| a.y.partial_cmp(&b.y).unwrap_or(std::cmp::Ordering::Equal));
    for f in rows {
        let lined_up = (f.x + f.w - right).abs() <= cf.h * 0.6;
        let close = f.y - bottom <= cf.h * 1.2;
        if lined_up && close {
            bottom = bottom.max(f.y + f.h);
        }
    }
    Some(ClockSpot {
        right: strip_x + right.round() as i32,
        below: strip_y + (bottom + cf.h * 0.5).round() as i32,
        secs: Some(secs),
        found: true,
    })
}
