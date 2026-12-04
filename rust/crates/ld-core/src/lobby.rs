use rapidfuzz::fuzz;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OcrFragment {
    pub text: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub score: f64,
}

pub fn read_lines_from_fragments(frags_in: &[OcrFragment], crop_w: f64) -> Vec<(String, String, f64)> {
    static LINE_RX: OnceLock<Regex> = OnceLock::new();
    static SYS_RX: OnceLock<Regex> = OnceLock::new();
    static OURS_RX: OnceLock<Regex> = OnceLock::new();

    let line_rx = LINE_RX.get_or_init(|| Regex::new(r"^\s*([^:：]{2,30}?)\s*[:：]\s*(.+)$").unwrap());
    let sys_rx = SYS_RX.get_or_init(|| {
        Regex::new(r"(?i)\b(?:joined|left)\b[^:]{0,12}\b(?:lobby|party|room)\b|\bse\s+(?:ha\s+)?uni[oó]\b|\b(?:sali[oó]|abandon[oó])\b[^:]{0,15}\b(?:sala|grupo|lobby)\b|has (?:joined|left)|was kicked|is now the|assigned|pick your champion|ban a champion|choose your loadout|lock in|declare your").unwrap()
    });
    let ours_rx = OURS_RX.get_or_init(|| {
        Regex::new(r"(?i)\[\s*Lobby\s*\]|LoL chat|LanguageDiff|reading the client").unwrap()
    });

    let mut frags: Vec<&OcrFragment> = frags_in.iter().filter(|f| f.score >= 0.6).collect();
    if frags.is_empty() {
        return Vec::new();
    }
    frags.sort_by(|a, b| {
        let ca = a.y + a.h / 2.0;
        let cb = b.y + b.h / 2.0;
        ca.partial_cmp(&cb).unwrap_or(std::cmp::Ordering::Equal)
    });

    let mut groups: Vec<(f64, Vec<&OcrFragment>)> = Vec::new();
    for f in frags {
        let cy = f.y + f.h / 2.0;
        if let Some(last) = groups.last_mut() {
            if (cy - last.0).abs() < 0.5 * f.h {
                last.1.push(f);
                continue;
            }
        }
        groups.push((cy, vec![f]));
    }
    if groups.is_empty() {
        return Vec::new();
    }

    let left = groups
        .iter()
        .flat_map(|(_, g)| g.iter().map(|f| f.x))
        .fold(f64::INFINITY, f64::min);

    let mut rows: Vec<(f64, f64, String)> = Vec::new();
    for (cy, mut g) in groups {
        g.sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal));
        if g[0].x - left > 0.06 * crop_w {
            continue;
        }
        let max_h = g.iter().map(|f| f.h).fold(0.0_f64, f64::max);
        let text = g
            .iter()
            .map(|f| f.text.trim())
            .collect::<Vec<_>>()
            .join(" ");
        rows.push((cy, max_h, text));
    }

    let mut out: Vec<(String, String, f64)> = Vec::new();
    let mut last: Option<(usize, f64)> = None;
    for (cy, h, txt) in rows {
        if ours_rx.is_match(&txt) {
            last = None;
            continue;
        }
        if sys_rx.is_match(&txt) {
            last = None;
        } else if let Some(caps) = line_rx.captures(&txt) {
            let name = caps.get(1).unwrap().as_str().trim().to_string();
            let msg = caps
                .get(2)
                .unwrap()
                .as_str()
                .trim_matches(|c: char| " :;：".contains(c))
                .to_string();
            out.push((name, msg, cy));
            last = Some((out.len() - 1, cy));
        } else if let Some(n) = out
            .iter()
            .map(|(n, _, _)| n)
            .filter(|n| n.chars().count() >= 3 && txt.starts_with(&format!("{n} ")))
            .max_by_key(|n| n.chars().count())
            .cloned()
        {
            let mut rest = txt[n.len()..].trim().to_string();
            let mut full_n = n;
            if rest.starts_with('(') {
                if let Some(close) = rest.find(')') {
                    full_n = format!("{full_n} {}", &rest[..=close]);
                    rest = rest[close + 1..].trim().to_string();
                }
            }
            let cleaned = rest.trim_matches(|c: char| " :;".contains(c)).to_string();
            out.push((full_n, cleaned, cy));
            last = Some((out.len() - 1, cy));
        } else if let Some((idx, last_y)) = last {
            if cy - last_y < 1.8 * h {
                out[idx].1.push(' ');
                out[idx].1.push_str(&txt);
                last = Some((idx, cy));
            } else {
                last = None;
            }
        } else {
            last = None;
        }
    }
    out
}

fn tag_rx() -> &'static Regex {
    static RX: OnceLock<Regex> = OnceLock::new();
    RX.get_or_init(|| Regex::new(r"\s*#\s*\S+$").unwrap())
}

fn who(name: &str) -> String {
    static PAREN_RX: OnceLock<Regex> = OnceLock::new();
    static WS_RX: OnceLock<Regex> = OnceLock::new();
    let paren_rx = PAREN_RX.get_or_init(|| Regex::new(r"\(.*$").unwrap());
    let ws_rx = WS_RX.get_or_init(|| Regex::new(r"\s+").unwrap());

    let s1 = tag_rx().replace(name, "");
    let s2 = paren_rx.replace(&s1, "");
    ws_rx.replace_all(&s2, "").to_lowercase()
}

fn same_line(a: &(String, String), b: &(String, String)) -> bool {
    let r_who = fuzz::ratio(who(&a.0).chars(), who(&b.0).chars()) * 100.0;
    let r_msg = fuzz::ratio(a.1.chars(), b.1.chars()) * 100.0;
    r_who >= 70.0 && r_msg >= 85.0
}

pub struct LobbyChat {
    pub prev: Vec<(String, String)>,
    pub shown: Vec<(String, String)>,
}

impl Default for LobbyChat {
    fn default() -> Self {
        Self::new()
    }
}

impl LobbyChat {
    pub fn new() -> Self {
        Self {
            prev: Vec::new(),
            shown: Vec::new(),
        }
    }

    pub fn push_lines(&mut self, lines: &[(String, String, f64)]) -> Vec<(String, String)> {
        let cur: Vec<(String, String)> = lines
            .iter()
            .map(|(n, m, _)| (tag_rx().replace(n, "").into_owned(), m.clone()))
            .collect();
        if cur.is_empty() {
            return Vec::new();
        }
        let mut start: Option<usize> = None;
        for k in 0..self.prev.len() {
            let tail = &self.prev[k..];
            if tail.len() > cur.len() {
                continue;
            }
            let hits: Vec<bool> = tail.iter().zip(&cur).map(|(p, c)| same_line(p, c)).collect();
            let hit_count = hits.iter().filter(|&&b| b).count();
            // Python round(0.7 * len(hits)): round-half-to-even
            let thresh = ((0.7 * hits.len() as f64).round_ties_even() as usize).max(1);
            if *hits.last().unwrap_or(&false) && hit_count >= thresh {
                start = Some(tail.len());
                break;
            }
        }
        let fresh: Vec<(String, String)> = match start {
            None => cur
                .iter()
                .filter(|c| !self.shown.iter().any(|p| same_line(p, c)))
                .cloned()
                .collect(),
            Some(s) => cur[s..].to_vec(),
        };
        self.prev = cur;
        self.shown.extend(fresh.iter().cloned());
        if self.shown.len() > 300 {
            let drop_n = self.shown.len() - 300;
            self.shown.drain(..drop_n);
        }
        fresh
    }
}
