use rapidfuzz::fuzz;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{HashSet, VecDeque};
use std::sync::OnceLock;

use crate::classify::LineInfo;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrackedLine {
    pub text: String,
    pub ts: Option<String>,
    pub cls: String,
    pub score: f64,
    #[serde(default)]
    pub y: Option<f64>,
    #[serde(default)]
    pub info: Option<LineInfo>,
    #[serde(default)]
    pub uid: Option<u64>,
    #[serde(default)]
    pub replaces: Option<u64>,
}

pub fn ts_secs(ts: &str) -> i32 {
    let (m, s) = ts.split_once(':').unwrap_or(("0", "0"));
    m.parse::<i32>().unwrap_or(0) * 60 + s.parse::<i32>().unwrap_or(0)
}

fn ratio(a: &str, b: &str) -> f64 {
    fuzz::ratio(a.chars(), b.chars()) * 100.0
}

fn partial_ratio(a: &str, b: &str) -> f64 {
    crate::partial_ratio(a, b)
}

/// `Entry::sec` of a line read without a timestamp
const NO_TS: i32 = i32::MIN / 2;
/// lines without timestamps are matched only against lines seen within this many reads
const NO_TS_FRAMES: usize = 10;

struct Entry {
    id: u64,
    ts: String,
    sec: i32,
    body: String,
    reads: Vec<TrackedLine>,
    emitted: bool,
    age: usize,
    y: Option<f64>,
    frame: usize,
    uid: u64,
    shown: Option<TrackedLine>,
    follow: usize,
    fixes: usize,
}

pub struct LineTracker {
    pub sim: f64,
    pub pitch: f64,
    pub window: i32,
    pub reads: usize,
    pub max_wait: usize,
    pub urgent: HashSet<String>,
    pub fast: HashSet<String>,
    pub follow: usize,
    pub max_fixes: usize,
    /// TFT stamps chat with the time of day ("20:32" = hours:minutes), not the game time (minutes:seconds):
    /// its clock moves one step a minute
    pub wall_clock: bool,
    memory: usize,
    uid: u64,
    next_entry_id: u64,
    clock: Box<dyn Fn() -> f64 + Send + Sync>,
    seen: VecDeque<Entry>,
    anchor: Option<(f64, f64)>,
    prev_ts: HashSet<i32>,
    frame_no: usize,
    shift: f64,
    pub added: usize,
}

impl LineTracker {
    pub fn new(
        fast_cls: &[&str],
        clock: impl Fn() -> f64 + Send + Sync + 'static,
    ) -> Self {
        Self {
            sim: 75.0,
            pitch: 11.0,
            window: 90, // seconds: lines older than this when first read are skipped (slow reads and a chat found late both need room)
            reads: 2,
            max_wait: 2,
            urgent: ["ping_spell".to_string()].into_iter().collect(),
            fast: fast_cls.iter().map(|s| s.to_string()).collect(),
            follow: 2,
            max_fixes: 3,
            wall_clock: false,
            memory: 400,
            uid: 0,
            next_entry_id: 0,
            clock: Box::new(clock),
            seen: VecDeque::with_capacity(400),
            anchor: None,
            prev_ts: HashSet::new(),
            frame_no: 0,
            shift: 0.0,
            added: 0,
        }
    }

    pub fn body(text: &str) -> &str {
        let chars: Vec<(usize, char)> = text.char_indices().collect();
        if chars.len() >= 6 {
            let p5 = &text[..chars[5].0];
            if p5.matches(':').count() == 1
                && chars[0].1.is_ascii_digit()
                && chars[1].1.is_ascii_digit()
            {
                // a bare time ("00:36 ") has no message after it
                return chars.get(6).map(|c| &text[c.0..]).unwrap_or("");
            }
        }
        text
    }

    fn info_msg(ln: &TrackedLine) -> &str {
        ln.info.as_ref().and_then(|i| i.msg()).unwrap_or("")
    }

    fn info_name(ln: &TrackedLine) -> &str {
        ln.info.as_ref().and_then(|i| i.name()).unwrap_or("")
    }

    fn info_champ(ln: &TrackedLine) -> Option<&str> {
        ln.info.as_ref().and_then(|i| i.champ())
    }

    fn no_ws(s: &str) -> String {
        s.split_whitespace().collect()
    }

    fn hangul_count(s: &str) -> usize {
        static HANGUL: OnceLock<Regex> = OnceLock::new();
        let rx = HANGUL.get_or_init(|| Regex::new(r"[가-힣ㄱ-ㅎㅏ-ㅣ]").unwrap());
        rx.find_iter(s).count()
    }

    fn more_text(&self, new: &TrackedLine, old: &TrackedLine) -> bool {
        static TS_IN_MSG: OnceLock<Regex> = OnceLock::new();
        let ts_rx = TS_IN_MSG.get_or_init(|| Regex::new(r"\d{1,2}:\d").unwrap());

        if !self.fast.contains(&new.cls) || new.score < 0.6 {
            return false;
        }
        let nmsg = Self::info_msg(new);
        if ts_rx.is_match(nmsg) {
            return false;
        }
        if old.cls != new.cls {
            if old.cls != "other" {
                return false;
            }
            let ob = Self::body(&old.text).split(':').next().unwrap_or("");
            let nb = Self::body(&new.text).split(':').next().unwrap_or("");
            return ratio(ob, nb) >= 80.0;
        }
        let omsg = Self::info_msg(old);
        let hangul = Self::hangul_count(nmsg);
        let n_no_ws = Self::no_ws(nmsg);
        if hangul >= 2
            && (hangul as f64) >= 0.5 * (n_no_ws.chars().count() as f64)
            && Self::hangul_count(omsg) == 0
            && new.score >= 0.75
            && Self::info_champ(new).is_some()
            && Self::info_champ(new) == Self::info_champ(old)
            && Self::name_ratio(new, old) >= 40.0
        {
            return true;
        }
        if !Self::same_name(new, old) {
            return false;
        }
        // loose Korean letters the line did not have ("this is confusing" -> "this is confusing ㄱㅅㅈㅈ ㄳ ㄱㄱ스",
        // "뭔 사람이 없노" -> "뭔사람이 없ㄴ ㄴㄱ ㄱㅈ ㄱ"): fading TFT chat read as text, not more of the message.
        // "ㅋㅋㅋ" is one letter repeated, so it still counts.
        let loose = |s: &str| -> (usize, usize) {
            let mut j: Vec<char> = s.chars().filter(|c| ('\u{3131}'..='\u{318E}').contains(c)).collect();
            let n = j.len();
            j.sort_unstable();
            j.dedup();
            (n, j.len())
        };
        let (new_jamo, new_kinds) = loose(nmsg);
        if new_jamo >= 3 && new_kinds >= 3 && loose(omsg).0 == 0 {
            return false;
        }
        // TFT shows a message whole, so a longer read only counts when what it adds is words: its fading chat
        // and busy board add marks, digits and loose letters ("143", "* X ( = ]", "112_ㄱ>ㄱ2ㄱ1", "MM ㄱ이ㄴV")
        let mut tft_rest = false;
        if self.wall_clock {
            let old_words: HashSet<&str> = omsg.split_whitespace().collect();
            let (mut letters, mut other) = (0usize, 0usize);
            for w in nmsg.split_whitespace().filter(|w| !old_words.contains(w)) {
                for c in w.chars() {
                    if c.is_alphabetic() && !('\u{3131}'..='\u{318E}').contains(&c) {
                        letters += 1;
                    } else {
                        other += 1;
                    }
                }
            }
            let long_word = nmsg
                .split_whitespace()
                .filter(|w| !old_words.contains(w))
                .any(|w| w.chars().filter(|c| c.is_alphabetic()).count() >= 3);
            if !long_word || (letters as f64) < 0.8 * ((letters + other) as f64) {
                return false;
            }
            // the rest of a wrapped line read late ("...make the chat" -> "...make the chat smaller"): it may add
            // less than other longer reads must; the checks below still apply
            let (n, o) = (Self::no_ws(nmsg).chars().count(), Self::no_ws(omsg).chars().count());
            tft_rest = n >= o + 3 && partial_ratio(omsg, nmsg) >= 90.0;
        }
        // the same Korean message with letters glued to its end ("재미있네요" -> "재미있네요Tuno"): a misread
        // of something next to the line, not more of the message
        // ...and any message with only marks after it ("mumu" -> "mumu -i..--", "ty." -> "ty…'--")
        let o_trim = omsg.trim().trim_end_matches(|c: char| !c.is_alphanumeric());
        if !o_trim.is_empty() {
            if let Some(rest) = nmsg.trim().strip_prefix(o_trim) {
                let glued_latin = Self::hangul_count(o_trim) >= 2
                    && !rest.starts_with(char::is_whitespace)
                    && Self::hangul_count(rest) == 0;
                // ...or mostly marks with a letter or two ("V" -> "V——— / T7": the background read as text)
                let alnum = rest.chars().filter(|c| c.is_alphanumeric()).count();
                let marks = rest.chars().filter(|c| !c.is_alphanumeric() && !c.is_whitespace()).count();
                let marks_only = alnum <= 1 || (marks >= 3 && marks > alnum);
                if glued_latin || marks_only {
                    return false;
                }
            }
        }
        let n = n_no_ws.chars().count() as f64;
        let o = Self::no_ws(omsg).chars().count() as f64;
        if !tft_rest && !(n >= 1.3 * o + 2.0 && n <= 2.0 * o + 8.0 && partial_ratio(omsg, nmsg) >= 55.0) {
            return false;
        }
        let squash = n_no_ws;
        let old_squash = Self::no_ws(omsg);
        for e in &self.seen {
            if !e.emitted {
                continue;
            }
            let Some(ref other) = e.shown else { continue };
            if e.uid == old.uid.unwrap_or(0) && other.text == old.text {
                continue;
            }
            let m = Self::no_ws(Self::info_msg(other));
            if m.chars().count() >= 4
                && partial_ratio(&m, &squash) >= 70.0
                && partial_ratio(&m, &old_squash) < 60.0
            {
                return false;
            }
        }
        true
    }

    fn similar_msg(a: &TrackedLine, b: &TrackedLine) -> bool {
        let ma = Self::info_msg(a);
        let mb = Self::info_msg(b);
        ma.is_empty() || mb.is_empty() || ratio(ma, mb) >= 45.0
    }

    fn name_ratio(a: &TrackedLine, b: &TrackedLine) -> f64 {
        let na = Self::info_name(a);
        let nb = Self::info_name(b);
        if na.is_empty() || nb.is_empty() { 100.0 } else { ratio(na, nb) }
    }

    fn same_name(a: &TrackedLine, b: &TrackedLine) -> bool {
        let na = Self::info_name(a);
        let nb = Self::info_name(b);
        na.is_empty() || nb.is_empty() || ratio(na, nb) >= 80.0
    }

    fn shorter(new: &TrackedLine, old: &TrackedLine) -> bool {
        let n = Self::no_ws(Self::info_msg(new)).chars().count() as f64;
        let o = Self::no_ws(Self::info_msg(old)).chars().count() as f64;
        n < 0.8 * o
    }

    fn same_msg(a: &str, b: &str) -> bool {
        let ma = a.split_once("): ").map(|(_, r)| r.trim()).unwrap_or("");
        let mb = b.split_once("): ").map(|(_, r)| r.trim()).unwrap_or("");
        if ma.is_empty() || mb.is_empty() {
            ma.is_empty() && mb.is_empty() && ratio(a, b) >= 90.0
        } else {
            ratio(ma, mb) >= 70.0
        }
    }

    fn other_ping(a: &str, b: &str) -> bool {
        static USED_RX: OnceLock<Regex> = OnceLock::new();
        let rx = USED_RX.get_or_init(|| Regex::new(r"([^\s:|][^:|]*?)\s+used\s+(.+?)\W*$").unwrap());
        let (Some(ma), Some(mb)) = (rx.captures(a), rx.captures(b)) else {
            return false;
        };
        let champ = |caps: &regex::Captures<'_>| -> String {
            caps.get(1)
                .unwrap()
                .as_str()
                .split_whitespace()
                .last()
                .unwrap_or("")
                .to_lowercase()
        };
        let sa = ma.get(2).unwrap().as_str().to_lowercase();
        let sb = mb.get(2).unwrap().as_str().to_lowercase();
        ratio(&sa, &sb) < 60.0 || ratio(&champ(&ma), &champ(&mb)) < 50.0
    }

    pub fn has_pending(&self) -> bool {
        self.seen.iter().any(|e| !e.emitted)
    }

    pub fn game_now(&self) -> Option<f64> {
        let rate = if self.wall_clock { 1.0 / 60.0 } else { 1.0 };
        self.anchor.map(|(g, t0)| g + ((self.clock)() - t0) * rate)
    }

    fn find(&self, sec: i32, body: &str, used: Option<&HashSet<u64>>, y: Option<f64>) -> (Option<usize>, f64) {
        let mut best_idx: Option<usize> = None;
        let mut best_r = 0.0_f64;

        for (idx, e) in self.seen.iter().enumerate() {
            if used.map(|u| u.contains(&e.id)).unwrap_or(false) || Self::other_ping(&e.body, body) {
                continue;
            }
            if sec == NO_TS || e.sec == NO_TS {
                // chat without timestamps: the same text on the same row (after scrolling), or nearly the same
                // text seen in the last few reads. Older lines are not matched, so "gg" said again is new.
                if sec != e.sec {
                    continue;
                }
                let gap_f = self.frame_no.saturating_sub(e.frame);
                if gap_f > NO_TS_FRAMES {
                    continue;
                }
                let r = ratio(&e.body, body);
                let same_row = match (y, e.y) {
                    (Some(yc), Some(ye)) => {
                        let shift = if gap_f == 1 { self.shift } else { 0.0 };
                        (ye + shift - yc).abs() < 0.6 * self.pitch
                    }
                    _ => false,
                };
                let matches = (same_row && r >= 60.0) || r >= 90.0;
                let score = r + if same_row { 100.0 } else { 0.0 };
                if matches && score > best_r {
                    best_idx = Some(idx);
                    best_r = score;
                }
                continue;
            }
            let d = (e.sec - sec).abs();
            let r = ratio(&e.body, body);
            let gap_f = self.frame_no.saturating_sub(e.frame);
            let same_row = match (y, e.y) {
                (Some(yc), Some(ye)) if (1..=4).contains(&gap_f) => {
                    let shift = if gap_f == 1 { self.shift } else { 0.0 };
                    (ye + shift - yc).abs() < 0.6 * self.pitch
                }
                _ => false,
            };
            let other_ts = d > 0 && !Self::same_msg(&e.body, body);
            let matches = (d == 0 && (r >= self.sim || (same_row && r >= 35.0)))
                || (!other_ts && ((d <= 10 && r >= 85.0) || r >= 95.0));
            let score = r + if same_row { 100.0 } else { 0.0 };
            if matches && score > best_r {
                best_idx = Some(idx);
                best_r = score;
            }
        }
        let cleaned = if best_r > 100.0 { best_r - 100.0 } else { best_r };
        (best_idx, cleaned)
    }

    pub fn update(&mut self, lines: &[TrackedLine]) -> Vec<TrackedLine> {
        let now = (self.clock)();
        self.frame_no += 1;

        let secs: Vec<i32> = lines
            .iter()
            .filter_map(|ln| ln.ts.as_deref().map(ts_secs))
            .collect();
        let stable: Vec<i32> = secs
            .iter()
            .copied()
            .filter(|s| self.prev_ts.contains(s))
            .collect();
        self.prev_ts = secs.into_iter().collect();

        if let Some(&newest) = stable.iter().max() {
            let newest_f = newest as f64;
            let g = self.game_now();
            if g.map(|gv| newest_f > gv + 2.0 || newest_f < gv - 120.0).unwrap_or(true) {
                self.anchor = Some((newest_f, now));
            }
        }
        let g = self.game_now();

        self.shift = 0.0;
        let mut dys: Vec<f64> = Vec::new();
        for ln in lines {
            if let Some(y) = ln.y {
                let ts = ln.ts.clone().unwrap_or_default();
                let body = Self::body(&ln.text);
                for e in &self.seen {
                    if e.frame + 1 == self.frame_no
                        && e.y.is_some()
                        && e.ts == ts
                        && ratio(&e.body, body) >= 85.0
                    {
                        dys.push(y - e.y.unwrap());
                        break;
                    }
                }
            }
        }
        if !dys.is_empty() {
            dys.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            self.shift = dys[dys.len() / 2];
        }

        let mut out = Vec::new();
        let mut used: HashSet<u64> = HashSet::new();

        for ln in lines {
            let ts = ln.ts.clone().unwrap_or_default();
            let ts = &ts;
            let sec = if ts.is_empty() {
                // only chat read where timestamps are off gets here without one (classified as chat anyway)
                if ln.cls == "other" {
                    continue;
                }
                NO_TS
            } else {
                ts_secs(ts)
            };
            let body = Self::body(&ln.text).to_string();
            let y = ln.y;
            let (mut found_idx, _) = self.find(sec, &body, Some(&used), y);
            if found_idx.is_none() {
                let (twin, tr) = self.find(sec, &body, None, None);
                if twin.is_some() && tr < 90.0 {
                    continue;
                }
            }
            if let Some(idx) = found_idx.take() {
                let id = self.seen[idx].id;
                used.insert(id);
                self.seen[idx].y = y;
                self.seen[idx].frame = self.frame_no;
                if !self.seen[idx].emitted {
                    self.seen[idx].reads.push(ln.clone());
                    continue;
                }
                let mut shown_clone = self.seen[idx].shown.clone().unwrap();
                shown_clone.uid = Some(self.seen[idx].uid);
                let mut better = false;
                // committed from reads that did not look like chat (a misread name or champion), now read as
                // chat: show it then, as a new line (nothing was shown for it before)
                if (shown_clone.cls == "other" || shown_clone.cls == "ping") && ln.cls == "player" {
                    let uid = self.seen[idx].uid;
                    self.seen[idx].shown = Some(ln.clone());
                    self.seen[idx].body = Self::body(&ln.text).to_string();
                    let mut emitted = ln.clone();
                    emitted.uid = Some(uid);
                    out.push(emitted);
                    continue;
                }
                if self.seen[idx].follow > 0 {
                    self.seen[idx].follow -= 1;
                    better = ln.cls == shown_clone.cls
                        && ln.score > shown_clone.score + 0.02
                        && ratio(&ln.text, &shown_clone.text) < 97.0
                        && Self::same_name(ln, &shown_clone)
                        && Self::similar_msg(ln, &shown_clone)
                        && !Self::shorter(ln, &shown_clone);
                }
                if !better
                    && self.seen[idx].fixes < self.max_fixes
                    && self.more_text(ln, &shown_clone)
                {
                    better = true;
                    self.seen[idx].fixes += 1;
                }
                if better {
                    self.seen[idx].shown = Some(ln.clone());
                    self.seen[idx].body = Self::body(&ln.text).to_string();
                    let mut emitted = ln.clone();
                    let uid = self.seen[idx].uid;
                    emitted.replaces = Some(uid);
                    emitted.uid = Some(uid);
                    out.push(emitted);
                }
                continue;
            }
            if let (Some(gv), false) = (g, sec == NO_TS) {
                let sf = sec as f64;
                if !(gv - (self.window as f64) <= sf && sf <= gv + 5.0) {
                    continue;
                }
            }
            self.next_entry_id += 1;
            let id = self.next_entry_id;
            if self.seen.len() == self.memory {
                self.seen.pop_front();
            }
            self.seen.push_back(Entry {
                id,
                ts: ts.clone(),
                sec,
                body,
                reads: vec![ln.clone()],
                emitted: false,
                age: 0,
                y,
                frame: self.frame_no,
                uid: 0,
                shown: None,
                follow: 0,
                fixes: 0,
            });
            self.added += 1;
            used.insert(id);
        }

        for e in &mut self.seen {
            if e.emitted {
                continue;
            }
            e.age += 1;
            let fast = e.reads.iter().any(|x| self.fast.contains(&x.cls));
            let urgent = e.reads.iter().any(|x| self.urgent.contains(&x.cls));
            if e.reads.len() >= self.reads || e.age > self.max_wait || fast || urgent {
                let best = e
                    .reads
                    .iter()
                    .enumerate()
                    .max_by(|(ia, a), (ib, b)| {
                        let ka = (
                            self.urgent.contains(&a.cls),
                            self.fast.contains(&a.cls),
                            a.cls != "other",
                            a.score,
                        );
                        let kb = (
                            self.urgent.contains(&b.cls),
                            self.fast.contains(&b.cls),
                            b.cls != "other",
                            b.score,
                        );
                        ka.partial_cmp(&kb)
                            .unwrap_or(std::cmp::Ordering::Equal)
                            // Python max() keeps the first item on ties; reverse index tie-break
                            .then_with(|| ib.cmp(ia))
                    })
                    .unwrap()
                    .1
                    .clone();
                self.uid += 1;
                e.emitted = true;
                e.body = Self::body(&best.text).to_string();
                e.uid = self.uid;
                e.shown = Some(best.clone());
                e.follow = if self.fast.contains(&best.cls) && e.reads.len() < self.reads {
                    self.follow
                } else {
                    0
                };
                let mut emitted = best;
                emitted.uid = Some(self.uid);
                out.push(emitted);
            }
        }
        out
    }
}
