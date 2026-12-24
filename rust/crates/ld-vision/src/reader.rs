//! Reads the chat box over time, each line only when it is new.
//!
//! Reading a line of text costs about a thousand times more than looking at its pixels, and a chat line does not
//! change once it is there: it only moves up when a new one comes. So every line read is remembered with the pixels
//! of its letters. While those are still there (or there, further up), its text is known. Only a row that starts
//! with something like a timestamp and is not known yet is read, a few times, as before.
use crate::capture::Frame;
use crate::detect::ChatRegion;
use crate::ocr::{assemble_lines, boxes_at, chat_scale, ocr_fragments_known, preprocess, read_small, Fragment};
use crate::pipeline::{assemble_chat_lines, read_crop, PipelineLine};
use ld_core::classify::Roster;

/// A line that shows the chat is really there: it has a timestamp, or (chat without timestamps) it reads as a
/// chat line.
pub fn is_real(l: &PipelineLine, no_stamps: bool) -> bool {
    if no_stamps {
        l.info.cls_str() != "other"
    } else {
        l.ts.is_some()
    }
}

pub fn text_mask_for(crop: &Frame) -> Vec<u8> {
    if crop.is_empty() {
        return Vec::new();
    }
    // bright pixels: the HSV value is just the largest of the three colours, so no full HSV conversion
    crop.bgr
        .chunks_exact(3)
        .map(|p| if p[0].max(p[1]).max(p[2]) >= 150 { 255 } else { 0 })
        .collect()
}

pub fn mask_diff_pct(a: &[u8], b: &[u8]) -> f64 {
    if a.len() != b.len() || a.is_empty() {
        return 100.0;
    }
    let diff = a.iter().zip(b).filter(|(x, y)| x != y).count();
    (diff as f64) * 100.0 / (a.len() as f64)
}

pub fn row_profile_shifted(prev: &[u8], cur: &[u8], w: usize, h: usize, pitch: f64) -> Option<i32> {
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

/// letters are at least this bright (HSV value), and the outline around them at most `DARK`
const BRIGHT: u8 = 150;
const DARK: u8 = 100;
/// all lines are looked at again this often, changed or not
const FULL_EVERY: f64 = 12.0;
/// and for this long after the chat changed
const RECHECK_SECS: f64 = 8.0;
/// where the line reader finds chat, the text-finder model is only tried this often while no chat shows
const FINDER_EVERY: f64 = 180.0;
/// where no chat was read yet, the wait after the first try (each one after that waits twice as long)
const FINDER_FIRST: f64 = 5.0;
/// a line is read until two reads in a row agree (at least MIN_READS), at most MAX_READS times; one that still
/// misses something (no message, an empty name) is tried again, up to MAX_TRIES times, ever less often
const MIN_READS: usize = 3;
const MAX_READS: usize = 6;
const MAX_TRIES: usize = 16;
/// two reads with at least this score that agree are enough
const SURE: f64 = 0.93;
/// a line read with less than this score is tried again like one that misses something
const UNSURE: f64 = 0.85;
const MAX_ROWS: usize = 60;

/// The brightness (HSV value) of a crop.
struct Plane {
    w: usize,
    h: usize,
    v: Vec<u8>,
}

impl Plane {
    fn of(f: &Frame) -> Self {
        Self { w: f.width, h: f.height, v: f.bgr.chunks_exact(3).map(|p| p[0].max(p[1]).max(p[2])).collect() }
    }

    /// A letter's pixel: bright, with something dark at most `reach` px beside it.
    fn letter(&self, x: usize, y: usize, reach: usize) -> bool {
        let row = &self.v[y * self.w..(y + 1) * self.w];
        row[x] >= BRIGHT && row[x.saturating_sub(reach)..(x + reach + 1).min(self.w)].iter().any(|&v| v < DARK)
    }

    fn letters(&self, x0: usize, x1: usize, y: usize, reach: usize) -> usize {
        (x0..x1.min(self.w)).filter(|&x| self.letter(x, y, reach)).count()
    }
}

/// One letter's width of a line: where it is bright, and where the dark outline around that is.
struct Cell {
    on: Vec<(u16, i16)>,
    off: Vec<(u16, i16)>,
}

/// The pixels a line's letters take, from its top left.
struct Shape {
    cells: Vec<Cell>,
    points: usize,
    right: usize,
    height: usize,
    /// letter pixels just right of the text when it was read (the game's picture, not the line)
    after: usize,
}

impl Shape {
    fn of(p: &Plane, x0: usize, x1: usize, y0: i32, height: usize, pitch: f64) -> Self {
        let cw = ((0.5 * pitch) as usize).max(4);
        let (x0, x1) = (x0.min(p.w), x1.min(p.w));
        let mut cells: Vec<Cell> = (0..(x1 - x0).div_ceil(cw)).map(|_| Cell { on: Vec::new(), off: Vec::new() }).collect();
        let at = |x: i64, y: i64| (x >= 0 && y >= 0 && x < p.w as i64 && y < p.h as i64).then(|| p.v[y as usize * p.w + x as usize]);
        for dy in 0..height as i64 {
            let y = y0 as i64 + dy;
            for x in x0 as i64..x1 as i64 {
                let Some(v) = at(x, y) else { continue };
                let cell = &mut cells[(x as usize - x0) / cw];
                if v >= BRIGHT {
                    cell.on.push((x as u16, dy as i16));
                } else if v < DARK
                    && [(-1, 0), (1, 0), (0, -1), (0, 1)].iter().any(|&(a, b)| at(x + a, y + b).is_some_and(|n| n >= BRIGHT))
                {
                    cell.off.push((x as u16, dy as i16));
                }
            }
        }
        let mut s = Self { cells, points: 0, right: x1, height, after: 0 };
        s.count();
        s.after = s.after_now(p, y0, pitch);
        s
    }

    fn count(&mut self) {
        self.cells.retain(|c| !c.on.is_empty());
        self.points = self.cells.iter().map(|c| c.on.len() + c.off.len()).sum();
    }

    fn after_now(&self, p: &Plane, y0: i32, pitch: f64) -> usize {
        let y = |d: usize| y0 + d as i32;
        (0..self.height)
            .filter(|&d| y(d) >= 0 && (y(d) as usize) < p.h)
            .map(|d| p.letters(self.right, self.right + (2.5 * pitch) as usize, y(d) as usize, 2))
            .sum()
    }

    /// How much of the shape is not at `y0` (0..1), or None when it is not there.
    fn miss(&self, p: &Plane, y0: i32) -> Option<f64> {
        if self.points < 24 || y0 < -2 || y0 + self.height as i32 > p.h as i32 + 3 {
            return None;
        }
        let limit = (self.points as f64 * MISS_ALL) as usize;
        let mut total = 0;
        for c in &self.cells {
            let mut m = 0;
            for (list, on) in [(&c.on, true), (&c.off, false)] {
                for &(x, dy) in list {
                    let y = y0 + dy as i32;
                    let v = if y < 0 || y >= p.h as i32 { continue } else { p.v[y as usize * p.w + x as usize] };
                    if if on { v < BRIGHT - 15 } else { v > DARK + 30 } {
                        m += 1;
                    }
                }
            }
            total += m;
            let n = c.on.len() + c.off.len();
            if total > limit || (n >= 8 && m as f64 > MISS_CELL * n as f64) {
                return None;
            }
        }
        Some(total as f64 / self.points as f64)
    }

    /// Keeps only what is still so in this picture: the letters stay, the game behind them does not.
    /// (Not when less than `least` of it is.)
    fn keep(&mut self, p: &Plane, y0: i32, least: f64) -> bool {
        let at = |x: u16, dy: i16| {
            let y = y0 + dy as i32;
            (y >= 0 && y < p.h as i32).then(|| p.v[y as usize * p.w + x as usize])
        };
        let before = self.points;
        let (mut on, mut off) = (Vec::new(), Vec::new());
        for c in &self.cells {
            on.push(c.on.iter().copied().filter(|&(x, dy)| at(x, dy).is_none_or(|v| v >= BRIGHT - 15)).collect::<Vec<_>>());
            off.push(c.off.iter().copied().filter(|&(x, dy)| at(x, dy).is_none_or(|v| v <= DARK + 30)).collect::<Vec<_>>());
        }
        if (on.iter().chain(&off).map(Vec::len).sum::<usize>() as f64) < before as f64 * least {
            return false;
        }
        for ((c, on), off) in self.cells.iter_mut().zip(on).zip(off) {
            c.on = on;
            c.off = off;
        }
        self.count();
        true
    }
}

const MISS_ALL: f64 = 0.08;
const MISS_CELL: f64 = 0.25;

/// One read of a row: its text up to the first wide gap (what comes after can be the game's picture), and that rest.
struct ReadText {
    text: String,
    rest: String,
    score: f64,
}

/// A row of text that was read.
struct Row {
    /// top of the row in the crop when last seen; `frags` are measured from it
    y: i32,
    frags: Vec<Fragment>,
    shape: Shape,
    reads: Vec<ReadText>,
    settled: bool,
    /// not read again before this time
    next_read: f64,
    last_seen: f64,
    /// where it is in this picture
    at: Option<i32>,
}

impl Row {
    /// To be read (again) now.
    fn due(&self, now: f64) -> bool {
        !self.settled && now >= self.next_read
    }

    fn cy(&self, y: i32) -> f64 {
        let f = &self.frags[0];
        y as f64 + f.y + f.h * 0.5
    }

    fn placed(&self) -> Option<f64> {
        self.at.map(|y| self.cy(y))
    }

    fn frags_at(&self, y: i32) -> impl Iterator<Item = Fragment> + '_ {
        self.frags.iter().cloned().map(move |mut f| {
            f.y += y as f64;
            f
        })
    }
}

/// Something bright where lines start, judged not to be a new line.
struct NotChat {
    cy: f64,
    look: Vec<bool>,
    seen: usize,
    /// times it was read all the same, to be sure
    tries: usize,
}

#[derive(Default)]
pub struct ChatReader {
    place: Option<(i32, i32, usize, usize, i32, i64)>,
    rows: Vec<Row>,
    not_chat: Vec<NotChat>,
    prev: Option<Vec<u8>>,
    last_full: f64,
    last_change: Option<f64>,
    /// when the text-finder model was used last, and how long to wait after it
    last_finder: Option<(f64, f64)>,
    /// the line reader read chat here
    proven: bool,
    /// the middle of one chat row: the others are whole row heights above and below it
    grid: Option<f64>,
    /// chat lines read here with a timestamp, and without one
    stamped: usize,
    unstamped: usize,
    n_read: usize,
    n_probe: usize,
    n_finder: usize,
}

impl ChatReader {
    pub fn new() -> Self {
        Self::default()
    }

    /// What was done since the last call, for the log.
    pub fn stats(&self) -> String {
        format!("text_reads={} probes={} finder={} rows={}", self.n_read, self.n_probe, self.n_finder, self.rows.len())
    }

    pub fn reset_stats(&mut self) {
        (self.n_read, self.n_probe, self.n_finder) = (0, 0, 0);
    }

    /// The next read looks at everything afresh (the chat's place changed).
    pub fn forget(&mut self) {
        *self = Self { n_read: self.n_read, n_probe: self.n_probe, n_finder: self.n_finder, ..Self::default() };
    }

    /// The chat lines in `crop` (its top left at `x`, `y` on the screen), or None when nothing changed and there is
    /// nothing to look at again. `pending`: lines wait for another read.
    #[allow(clippy::too_many_arguments)]
    pub fn tick(
        &mut self,
        now: f64,
        crop: &Frame,
        reg: &ChatRegion,
        x: i32,
        y: i32,
        pending: bool,
        threads: Option<usize>,
        roster: &mut Roster,
    ) -> Option<Vec<PipelineLine>> {
        if crop.is_empty() {
            return None;
        }
        let place = (x, y, crop.width, crop.height, reg.x, (reg.pitch * 100.0) as i64);
        if self.place != Some(place) {
            self.forget();
            self.place = Some(place);
        }
        let p = Plane::of(crop);
        let changed = match &self.prev {
            Some(q) => {
                let n = q.iter().zip(&p.v).filter(|(a, b)| (**a >= BRIGHT) != (**b >= BRIGHT)).count();
                n as f64 * 100.0 / p.v.len() as f64
            }
            None => 100.0,
        };
        let full = reg.guessed || now - self.last_full >= FULL_EVERY || pending;
        if changed >= 0.08 {
            self.last_change = Some(now);
        }
        if !(full || self.last_change.is_some_and(|t| now - t < RECHECK_SECS)) {
            return None;
        }
        if full {
            self.last_full = now;
        }

        let pitch = reg.pitch;
        self.place_rows(&p, now, pitch);
        self.learn_grid(pitch);
        let col = (reg.x - x) as f64;
        let starts = self.new_starts(crop, &p, col, reg, threads);
        let due = self.rows.iter().any(|r| r.at.is_some() && r.due(now));
        let scale = chat_scale(pitch);
        let mut known: Vec<Fragment> =
            self.rows.iter().filter(|r| !r.due(now)).filter_map(|r| r.at.map(|y| r.frags_at(y))).flatten().collect();
        if !starts.is_empty() || due {
            // rows still being read, each at its place (a read that failed would fail the same way again: from the
            // fourth on, the line is cut a little higher or lower)
            let nudge = |n: usize| if n < 3 { 0.0 } else { [0.08, -0.08, 0.14, -0.14][n % 4] * pitch };
            let mut rows: Vec<f64> = self.rows.iter().filter(|r| r.due(now)).filter_map(|r| r.placed().map(|c| c + nudge(r.reads.len()))).collect();
            rows.extend(&starts);
            let first = self.read_rows(crop, &p, now, reg, col, threads, roster, &rows, &known);
            // where a new line came, the rows it can go on in
            let more: Vec<f64> = if first.is_empty() { Vec::new() } else { self.wraps(&p, &first, col, pitch) };
            known = self.rows.iter().filter_map(|r| r.at.map(|y| r.frags_at(y))).flatten().collect();
            if !more.is_empty() {
                self.read_rows(crop, &p, now, reg, col, threads, roster, &more, &known);
                known = self.rows.iter().filter_map(|r| r.at.map(|y| r.frags_at(y))).flatten().collect();
            }
        }
        let frags = known;
        let rows = assemble_lines(frags, (4.0 * pitch).max(25.0));
        let mut lines = assemble_chat_lines(rows, crop, reg, x, y, Some(roster));

        if lines.iter().any(|l| is_real(l, reg.no_stamps)) {
            self.proven = true;
            if !starts.is_empty() {
                let (a, b): (Vec<_>, Vec<_>) = lines.iter().filter(|l| l.info.cls_str() != "other").partition(|l| l.ts.is_some());
                self.stamped = self.stamped.max(a.len());
                self.unstamped = self.unstamped.max(b.len());
            }
        } else if !self.not_chat.is_empty() && self.last_finder.is_none_or(|(t, wait)| now - t >= wait) {
            // no chat read, and something is there where lines start: the text-finder model, so an unusual screen
            // cannot leave the app blind
            let wait = if self.proven { FINDER_EVERY } else { self.last_finder.map_or(FINDER_FIRST, |(_, w)| (w * 2.0).min(FINDER_EVERY)) };
            self.last_finder = Some((now, wait));
            self.n_finder += 1;
            lines = read_crop(crop, reg, x, y, scale, "raw", threads, Some(roster), None);
        }
        self.prev = Some(p.v);
        Some(lines)
    }

    /// Finds the known rows in this picture: where they were, else (when something new shows) anywhere.
    fn place_rows(&mut self, p: &Plane, now: f64, pitch: f64) {
        for r in &mut self.rows {
            r.at = r.shape.miss(p, r.y).map(|_| r.y);
        }
        // two rows cannot be at one place: the one seen last stays
        let mut order: Vec<usize> = (0..self.rows.len()).filter(|&i| self.rows[i].at.is_some()).collect();
        order.sort_by(|&a, &b| self.rows[b].last_seen.total_cmp(&self.rows[a].last_seen));
        let mut used: Vec<f64> = Vec::new();
        for i in order {
            let cy = self.rows[i].placed().unwrap();
            if used.iter().any(|u| (u - cy).abs() < 0.5 * pitch) {
                self.rows[i].at = None;
            } else {
                used.push(cy);
            }
        }
        if self.rows.iter().any(|r| r.at.is_none()) {
            let mut found: Vec<(f64, usize, i32)> = Vec::new();
            for (i, r) in self.rows.iter().enumerate().filter(|(_, r)| r.at.is_none()) {
                for y in -2..=(p.h as i32 + 2 - r.shape.height as i32) {
                    if let Some(m) = r.shape.miss(p, y) {
                        if r.shape.after_now(p, y, pitch) <= r.shape.after + (0.6 * pitch) as usize {
                            found.push((m, i, y));
                        }
                    }
                }
            }
            found.sort_by(|a, b| a.0.total_cmp(&b.0));
            for (_, i, y) in found {
                let cy = self.rows[i].cy(y);
                if self.rows[i].at.is_none() && !used.iter().any(|u| (u - cy).abs() < 0.5 * pitch) {
                    self.rows[i].at = Some(y);
                    used.push(cy);
                }
            }
        }
        for r in &mut self.rows {
            if let Some(y) = r.at {
                r.y = y;
                r.last_seen = now;
            }
        }
    }

    /// Learns where the chat's rows are from the lines with a time that are known for sure.
    fn learn_grid(&mut self, pitch: f64) {
        let mut at: Vec<f64> = self
            .rows
            .iter()
            .filter(|r| r.settled && ld_core::classify::split_ts(&r.reads[r.reads.len() - 1].text).0.is_some())
            .filter_map(Row::placed)
            .collect();
        at.sort_by(f64::total_cmp);
        // the one most others are in step with
        let step = |a: f64, b: f64| {
            let k = (a - b) / pitch;
            (k - k.round()).abs() < 0.12
        };
        if let Some((n, g)) = at.iter().rev().map(|&g| (at.iter().filter(|&&a| step(a, g)).count(), g)).max_by_key(|x| x.0) {
            if n >= 3 && n * 3 >= at.len() * 2 {
                self.grid = Some(g);
            }
        }
    }

    /// The middles of the rows where a line starts that is not known yet.
    fn new_starts(&mut self, crop: &Frame, p: &Plane, col: f64, reg: &ChatRegion, threads: Option<usize>) -> Vec<f64> {
        let pitch = reg.pitch;
        let reach = ((pitch / 9.0).round() as usize).max(1);
        let (x0, x1) = ((col - 0.5 * pitch).max(0.0) as usize, ((col + 3.0 * pitch) as usize).min(p.w));
        let ink: Vec<usize> = (0..p.h).map(|y| p.letters(x0, x1, y, reach)).collect();
        let half = (0.5 * pitch) as usize;
        let band = |c: usize| c.saturating_sub(half)..(c + half + 1).min(p.h);
        // where the chat's rows are: known, or the places in step that hold the most letters
        let grid = self.grid.unwrap_or_else(|| {
            let steps = (pitch.round() as usize).max(1) * 2;
            let core = |g: f64| -> usize {
                let rows = (0..).map(|k| g + k as f64 * pitch).take_while(|c| *c < p.h as f64);
                rows.map(|c| ink[(c - 0.25 * pitch).max(0.0) as usize..((c + 0.25 * pitch) as usize).min(p.h)].iter().sum::<usize>()).sum()
            };
            (0..steps).map(|i| i as f64 * pitch / steps as f64).max_by_key(|&g| core(g)).unwrap_or(0.0)
        });
        let row_near = |c: f64| grid + ((c - grid) / pitch).round() * pitch;
        let mut free: Vec<(usize, usize)> = (half.min(p.h)..p.h.saturating_sub(half / 2))
            .filter(|&c| !self.rows.iter().filter_map(Row::placed).any(|r| (r - c as f64).abs() < 0.75 * pitch))
            .map(|c| (ink[band(c)].iter().sum::<usize>(), c))
            .filter(|&(n, _)| n as f64 >= 1.5 * pitch)
            .collect();
        // what is on a row before anything between two
        let off = |c: usize| (row_near(c as f64 + 0.5) - c as f64 - 0.5).abs() > (0.12 * pitch).max(0.6);
        free.sort_by_key(|&(n, c)| (off(c), std::cmp::Reverse(n)));
        let mut spots: Vec<usize> = Vec::new();
        for (_, c) in free {
            if spots.iter().all(|&s| s.abs_diff(c) as f64 >= 0.85 * pitch) {
                spots.push(c);
            }
        }
        // chat with timestamps: a new line starts with one. (A place marked by hand can have either: known once
        // lines were read there.)
        let stamps = !reg.no_stamps || (self.stamped >= 3 && self.unstamped == 0);
        let mut new = Vec::new();
        let mut ask: Vec<(f64, Vec<bool>)> = Vec::new();
        let mut not_chat = Vec::new();
        for c in spots {
            let look: Vec<bool> = band(c).flat_map(|y| (x0..x1).map(move |x| (x, y))).map(|(x, y)| p.letter(x, y, reach)).collect();
            // the middle of its letters, or of the row
            let (sum, at) = band(c).fold((0, 0), |(s, a), y| (s + ink[y], a + y * ink[y]));
            let mut cy = at as f64 / sum.max(1) as f64 + 0.5;
            if (row_near(cy) - cy).abs() < 0.3 * pitch {
                cy = row_near(cy);
            }
            let known = self.not_chat.iter().position(|n| (n.cy - cy).abs() < 2.0 && alike(&n.look, &look));
            match known {
                Some(i) => {
                    let mut n = self.not_chat.swap_remove(i);
                    n.seen += 1;
                    // it stays there like text does: read it a few times to be sure
                    if (n.tries == 0 && n.seen == 3) || (1..3).contains(&n.tries) || (n.tries == 3 && n.seen >= 12) {
                        n.tries += 1;
                        new.push(cy);
                    }
                    not_chat.push(n);
                }
                None => ask.push((cy, look)),
            }
        }
        if !stamps {
            for (cy, look) in ask.drain(..) {
                new.push(cy);
                not_chat.push(NotChat { cy, look, seen: 0, tries: 1 });
            }
        }
        if !ask.is_empty() {
            self.n_probe += ask.len();
            let scale = chat_scale(pitch);
            let px0 = (col - 0.6 * pitch).max(0.0) as usize;
            let h = (1.12 * pitch).round() as usize;
            let crops: Vec<Frame> = ask
                .iter()
                .map(|(c, _)| preprocess(&crop.crop(px0, (c - 0.56 * pitch).max(0.0) as usize, (5.0 * pitch) as usize, h), scale, "raw"))
                .collect();
            let texts = read_small(&crops, threads).unwrap_or_default();
            for (i, (cy, look)) in ask.into_iter().enumerate() {
                let start = texts.get(i).is_none_or(|(t, _)| maybe_stamp(t));
                if start {
                    new.push(cy);
                }
                not_chat.push(NotChat { cy, look, seen: 0, tries: start as usize });
            }
        }
        self.not_chat = not_chat;
        new
    }

    /// Reads the rows around `centres`. Gives the middles of those where a chat line with a time was read for the
    /// first time.
    #[allow(clippy::too_many_arguments)]
    fn read_rows(
        &mut self,
        crop: &Frame,
        p: &Plane,
        now: f64,
        reg: &ChatRegion,
        col: f64,
        threads: Option<usize>,
        roster: &Roster,
        centres: &[f64],
        known: &[Fragment],
    ) -> Vec<f64> {
        self.n_read += centres.len();
        let pitch = reg.pitch;
        let scale = chat_scale(pitch);
        let (nw, nh) = ((crop.width as f64 * scale).round() as usize, (crop.height as f64 * scale).round() as usize);
        let big = crop.resize_bicubic_rows(nw, nh, |y| centres.iter().any(|c| (y as f64 / scale - c).abs() < 0.75 * pitch));
        let at: Vec<f64> = centres.iter().map(|c| c * scale).collect();
        let mut boxes = boxes_at(&big, pitch * scale, &at);
        // text after a gap wider than a line has is dropped later on: not read in the first place
        let mut end = (f64::NAN, 0.0, false);
        boxes.retain(|b| {
            if b.y0 != end.0 {
                end = (b.y0, b.x1, false);
                return b.x0 <= (col + 2.5 * pitch) * scale;
            }
            end.2 |= b.x0 - end.1 > (4.0 * pitch).max(25.0) * scale;
            end.1 = b.x1;
            !end.2
        });
        // (what is known on the rows read now is not told: it is what is being read)
        let known: Vec<Fragment> =
            known.iter().filter(|f| !centres.iter().any(|c| (f.y + f.h * 0.5 - c).abs() < 0.4 * pitch)).cloned().collect();
        let Ok(mut frags) = ocr_fragments_known(&big, scale, threads, pitch, boxes, &known) else { return Vec::new() };
        for f in &mut frags {
            if let Some(at) = lost_gap(&f.text) {
                f.text.insert(at, ' ');
            }
        }
        mend_colons(&mut frags, pitch);
        self.learn(p, now, &frags, &known, reg, col, roster)
    }

    /// The rows under `lines` with something bright where rows start, that are not known: a long message goes on there.
    fn wraps(&self, p: &Plane, lines: &[f64], col: f64, pitch: f64) -> Vec<f64> {
        let mut out: Vec<f64> = Vec::new();
        for c in lines {
            for k in 1..=3 {
                let y = c + k as f64 * pitch;
                if y + 0.3 * pitch > p.h as f64
                    || self.rows.iter().filter_map(Row::placed).chain(out.iter().copied()).any(|r| (r - y).abs() < 0.55 * pitch)
                    || self.ink(p, y, col, pitch) < 1.2 * pitch
                {
                    break;
                }
                out.push(y);
            }
        }
        out
    }

    /// Letter pixels at the start of the row around `c`.
    fn ink(&self, p: &Plane, c: f64, col: f64, pitch: f64) -> f64 {
        let reach = ((pitch / 9.0).round() as usize).max(1);
        let (x0, x1) = ((col - 0.5 * pitch).max(0.0) as usize, (col + 3.0 * pitch) as usize);
        let (y0, y1) = ((c - 0.5 * pitch).max(0.0) as usize, ((c + 0.5 * pitch) as usize).min(p.h));
        (y0..y1).map(|y| p.letters(x0, x1, y, reach)).sum::<usize>() as f64
    }

    /// Remembers what was just read (`frags` without the ones known before). Gives the middles of the new lines that
    /// start with a time (all new lines, where chat has none).
    #[allow(clippy::too_many_arguments)]
    fn learn(&mut self, p: &Plane, now: f64, frags: &[Fragment], known: &[Fragment], reg: &ChatRegion, col: f64, roster: &Roster) -> Vec<f64> {
        let pitch = reg.pitch;
        let mut fresh: Vec<&Fragment> =
            frags.iter().filter(|f| !known.iter().any(|k| (k.x - f.x).abs() < 0.01 && (k.y - f.y).abs() < 0.01 && k.text == f.text)).collect();
        fresh.sort_by(|a, b| (a.y + a.h * 0.5).total_cmp(&(b.y + b.h * 0.5)));
        let mut groups: Vec<Vec<&Fragment>> = Vec::new();
        for f in fresh {
            let cy = f.y + f.h * 0.5;
            match groups.last_mut() {
                Some(g) if (g[0].y + g[0].h * 0.5 - cy).abs() < 0.5 * pitch => g.push(f),
                _ => groups.push(vec![f]),
            }
        }
        let mut new = Vec::new();
        for mut g in groups {
            g.sort_by(|a, b| a.x.total_cmp(&b.x));
            if g[0].x > col + 2.5 * pitch {
                continue;
            }
            let n_core = 1 + g.windows(2).take_while(|w| w[1].x - (w[0].x + w[0].w) <= 1.2 * pitch).count();
            let join = |g: &[&Fragment]| g.iter().map(|f| f.text.trim()).collect::<Vec<_>>().join(" ");
            let core = &g[..n_core];
            let read = ReadText { text: join(core), rest: join(&g[n_core..]), score: core.iter().map(|f| f.score).fold(1.0, f64::min) };
            let top = core.iter().map(|f| f.y).fold(f64::INFINITY, f64::min).floor() as i32;
            let bottom = core.iter().map(|f| f.y + f.h).fold(0.0, f64::max).ceil() as i32;
            let cy = g[0].y + g[0].h * 0.5;
            let from = |top: i32, n: usize| -> Vec<Fragment> {
                g[..n].iter().map(|f| Fragment { y: f.y - top as f64, ..(*f).clone() }).collect()
            };
            if let Some(r) = self.rows.iter_mut().find(|r| r.placed().is_some_and(|c| (c - cy).abs() < 0.5 * pitch)) {
                if !r.due(now) {
                    continue;
                }
                let y = r.y;
                r.shape.keep(p, y, 0.6);
                // what comes after a wide gap belongs to the line only when it is read the same again
                let rest_stays = !read.rest.is_empty() && r.reads.last().is_some_and(|q| plain(&q.rest) == plain(&read.rest));
                r.reads.push(read);
                let n = r.reads.len();
                // the text read most often is the row's (one that misses something only when all do)
                let votes = |t: &str| r.reads.iter().filter(|q| q.text == t).count();
                let rank = |q: &ReadText| (!unfinished(&q.text), votes(&q.text));
                let best = r.reads.iter().max_by(|a, b| rank(a).cmp(&rank(b)).then(a.score.total_cmp(&b.score))).unwrap().text.clone();
                if best == r.reads[n - 1].text {
                    r.frags = from(y, if rest_stays { g.len() } else { n_core });
                }
                let (a, b) = (&r.reads[n - 2], &r.reads[n - 1]);
                // read alike and surely, or often enough; a ping or a game message is not shown, so twice is enough
                let agree = (plain(&a.text) == plain(&b.text) && (n >= MIN_READS || a.score.min(b.score) >= SURE))
                    || (only_noted(&a.text, roster) && only_noted(&b.text, roster));
                let top = r.reads.iter().filter(|q| q.text == best).map(|q| q.score).fold(0.0, f64::max);
                r.settled = if unfinished(&best) || top < UNSURE {
                    n >= MAX_TRIES
                } else if misread(&best, roster) {
                    n >= MAX_READS + 3
                } else {
                    agree || n >= MAX_READS
                };
                // the first reads one after the other, then after 1, 2, 3... seconds
                r.next_read = if n < MAX_READS { now } else { now + (n - MAX_READS + 1) as f64 };
                continue;
            }
            let x1 = core.iter().map(|f| f.x + f.w).fold(0.0, f64::max);
            let shape = Shape::of(p, core[0].x.max(0.0) as usize, x1.ceil() as usize, top, (bottom - top).max(1) as usize, pitch);
            if reg.no_stamps || ld_core::classify::split_ts(&read.text).0.is_some() {
                new.push(cy);
            }
            let mut row = Row { y: top, frags: from(top, g.len()), shape, reads: vec![read], settled: false, next_read: now, last_seen: now, at: Some(top) };
            // the same line as one known, with other pixels (it faded, or the game behind it is bright now)
            let text = &row.reads[0].text;
            if let Some(twin) = self.rows.iter().position(|r| r.at.is_none() && r.settled && same_line(&r.reads[r.reads.len() - 1].text, text)) {
                let mut t = self.rows.swap_remove(twin);
                // its letters, less what the picture behind them changes (all new when hardly anything is left)
                let y = (row.y as f64 + row.frags[0].y - t.frags[0].y).round() as i32;
                if t.shape.keep(p, y, 0.5) {
                    row = Row { y, at: Some(y), last_seen: now, ..t };
                } else {
                    let dy = row.frags[0].y - t.frags[0].y;
                    row.frags = t.frags.into_iter().map(|f| Fragment { y: f.y + dy, ..f }).collect();
                    row.reads = t.reads;
                    row.settled = true;
                }
            }
            self.rows.push(row);
        }
        if self.rows.len() > MAX_ROWS {
            self.rows.sort_by(|a, b| b.last_seen.total_cmp(&a.last_seen));
            self.rows.truncate(MAX_ROWS);
        }
        // what was looked at and turned out to be a line is one now
        let rows: Vec<f64> = self.rows.iter().filter_map(Row::placed).collect();
        self.not_chat.retain(|n| !rows.iter().any(|r| (r - n.cy).abs() < 0.5 * pitch));
        new
    }
}

/// Where a space is missing after the time a line starts with ("10:00Name").
fn lost_gap(t: &str) -> Option<usize> {
    let b = t.as_bytes();
    let time = b.len() > 5 && b[2] == b':' && [0, 1, 3, 4].iter().all(|&i| b[i].is_ascii_digit());
    let next = t.get(5..)?.chars().next()?;
    (time && next.is_alphabetic() && !next.is_lowercase()).then_some(5)
}

/// Puts the colon back in lines that lost it (`lost_colon`); a line can be in several pieces.
fn mend_colons(frags: &mut [Fragment], pitch: f64) {
    let mid = |f: &Fragment| f.y + f.h * 0.5;
    let mut order: Vec<usize> = (0..frags.len()).collect();
    order.sort_by(|&a, &b| mid(&frags[a]).total_cmp(&mid(&frags[b])));
    let mut rows: Vec<Vec<usize>> = Vec::new();
    for i in order {
        match rows.last_mut() {
            Some(r) if mid(&frags[i]) - mid(&frags[r[0]]) < 0.5 * pitch => r.push(i),
            _ => rows.push(vec![i]),
        }
    }
    for mut row in rows {
        row.sort_by(|&a, &b| frags[a].x.total_cmp(&frags[b].x));
        let line = row.iter().map(|&i| frags[i].text.as_str()).collect::<Vec<_>>().join(" ");
        let Some(mut at) = lost_colon(&line) else { continue };
        for i in row {
            let t = &mut frags[i].text;
            if at <= t.len() {
                let spaced = at == t.len() || t[at..].starts_with(' ');
                t.insert_str(at, if spaced { ":" } else { ": " });
                break;
            }
            at -= t.len() + 1;
        }
    }
}

/// Where the colon after the name is missing in a line with a channel tag ("14:56 [All] Name (Ashe)hi", also without
/// the time): only what a player wrote has a tag.
fn lost_colon(t: &str) -> Option<usize> {
    static RX: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let rx = RX.get_or_init(|| regex::Regex::new(r"^(?:\[?\d\d:\d\d\]? ?)?\[[^\]\[()\d]{1,12}\][^()\[\]:：]{1,24}[(（][^()（）]{1,20}[)）]").unwrap());
    let end = rx.find(t)?.end();
    // (the message can start in the next piece)
    t[end..].trim_start().chars().next().is_some_and(|c| c.is_alphanumeric()).then_some(end)
}

/// A line's letters and digits only.
fn plain(t: &str) -> String {
    t.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Two reads of one line: the same time, and nearly the same text.
fn same_line(a: &str, b: &str) -> bool {
    let time = |t: &str| ld_core::classify::split_ts(t).0;
    time(a).is_some() && time(a) == time(b) && ld_core::ratio(&plain(a), &plain(b)) >= 85.0
}

/// A line the app does nothing with (a ping, a kill, a purchase).
fn only_noted(t: &str, roster: &Roster) -> bool {
    let info = ld_core::classify::classify_with(&ld_core::classify::canon(t), Some(roster), true);
    matches!(info.cls_str(), "ping" | "system")
}

/// Starts with a time like every chat line (or with a channel, like what players write), but the rest is nothing
/// chat has: some of it was read wrong.
fn misread(t: &str, roster: &Roster) -> bool {
    static TAG: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let tag = TAG.get_or_init(|| regex::Regex::new(r"^\[[^\]\[()\d]{1,12}\]\s*[^\s(（]").unwrap());
    let t = ld_core::classify::canon(t);
    (ld_core::classify::split_ts(&t).0.is_some() || tag.is_match(&t)) && ld_core::classify::classify_with(&t, Some(roster), true).cls_str() == "other"
}

/// Two looks at the same spot show the same thing.
fn alike(a: &[bool], b: &[bool]) -> bool {
    let (mut both, mut any) = (0, 0);
    for (a, b) in a.iter().zip(b) {
        both += (*a && *b) as usize;
        any += (*a || *b) as usize;
    }
    a.len() == b.len() && both * 10 >= any * 8
}

/// The start of a row could be a timestamp ("04:12", "[04:12"), also when read badly. Numbers on the game's picture
/// have no colon ("1312", "12/40").
pub(crate) fn maybe_stamp(t: &str) -> bool {
    let c: Vec<char> = t.chars().filter(|c| !c.is_whitespace()).take(7).collect();
    let digit = |c: &char| c.is_ascii_digit() || "OoIlSZB|".contains(*c);
    c.iter().filter(|c| digit(c)).count() >= 3
        && !c.contains(&'/')
        && c.windows(3).any(|w| digit(&w[0]) && ":;.,".contains(w[1]) && digit(&w[2]))
}

/// A chat line read in part: nothing but its time, no message after the name, or brackets with nothing in them.
fn unfinished(t: &str) -> bool {
    let t = t.trim_end();
    let letters = t.chars().filter(|c| c.is_alphanumeric()).count();
    letters <= 5 || t.contains("()") || t.contains("[]") || t.ends_with([':', '：', ')', ']'])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(text: &str, x: f64, y: f64) -> Fragment {
        Fragment { text: text.into(), x, y, w: 50.0, h: 12.0, score: 0.95 }
    }

    /// The reader can leave out the colon after a name: it comes back, also when the line is in several pieces, and
    /// other lines stay as they are.
    #[test]
    fn colons_come_back() {
        let mut f = vec![
            piece("[팀]바람고양이", 0.0, 0.0),
            piece("(야스오)강포탑끼고 사림", 60.0, 1.0),
            piece("[Team] Nick (Aatrox)", 0.0, 20.0),
            piece("tp en 20", 60.0, 20.0),
            piece("14:56 [All] Name (Ashe)hi", 0.0, 40.0),
            piece("14:57 Name (Ashe) is on the way", 0.0, 60.0),
            piece("[Team] Nick (Aatrox): ok (really) yes", 0.0, 80.0),
        ];
        mend_colons(&mut f, 14.5);
        let t: Vec<&str> = f.iter().map(|f| f.text.as_str()).collect();
        assert_eq!(t, [
            "[팀]바람고양이",
            "(야스오): 강포탑끼고 사림",
            "[Team] Nick (Aatrox):",
            "tp en 20",
            "14:56 [All] Name (Ashe): hi",
            "14:57 Name (Ashe) is on the way",
            "[Team] Nick (Aatrox): ok (really) yes",
        ]);
    }
}
