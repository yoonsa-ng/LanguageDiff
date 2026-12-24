use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

pub const MIN_R: f64 = 20.0;

const LEVEL_AT: &[(f64, u32)] = &[
    (0.0, 1), (2.0, 2), (3.5, 3), (4.5, 4), (5.5, 5), (6.5, 6),
    (8.0, 7), (9.5, 8), (11.0, 9), (13.0, 10), (15.5, 11), (18.0, 12),
    (20.0, 13), (22.5, 14), (25.0, 15), (28.0, 16), (31.0, 17), (35.0, 18),
];

struct CooldownData {
    summoners: HashMap<String, f64>,
    r_name: HashMap<String, String>,
    r_ranks: HashMap<String, Vec<f64>>,
}

fn cd() -> &'static CooldownData {
    static DATA: OnceLock<CooldownData> = OnceLock::new();
    DATA.get_or_init(|| {
        let p = crate::app_data_dir().join("cooldowns.json");
        let raw = std::fs::read_to_string(&p).expect("read cooldowns.json");
        let v: Value = serde_json::from_str(&raw).expect("parse cooldowns.json");

        let mut summoners = HashMap::new();
        if let Some(obj) = v["summoners"].as_object() {
            for (k, val) in obj {
                if let Some(n) = val.as_f64() {
                    summoners.insert(k.clone(), n);
                }
            }
        }
        let mut r_name = HashMap::new();
        let mut r_ranks = HashMap::new();
        if let Some(obj) = v["champions"].as_object() {
            for (c, val) in obj {
                let r = &val["spells"]["R"];
                if let Some(name) = r["name"].as_str() {
                    r_name.insert(c.clone(), name.to_string());
                }
                let ranks: Vec<f64> = if let Some(arr) = r.get("ranks").and_then(|x| x.as_array()) {
                    let v: Vec<f64> = arr.iter().filter_map(|x| x.as_f64()).collect();
                    if v.is_empty() {
                        vec![r["cooldown"].as_f64().unwrap_or(0.0)]
                    } else {
                        v
                    }
                } else {
                    vec![r["cooldown"].as_f64().unwrap_or(0.0)]
                };
                r_ranks.insert(c.clone(), ranks);
            }
        }
        CooldownData {
            summoners,
            r_name,
            r_ranks,
        }
    })
}

pub fn level_at(game_secs: f64) -> u32 {
    let m = game_secs / 60.0;
    if m < 0.0 {
        return 1;
    }
    LEVEL_AT
        .iter()
        .filter(|&&(t, _)| t <= m)
        .map(|&(_, lv)| lv)
        .max()
        .unwrap_or(1)
}

pub fn r_rank(champ: &str, level: u32) -> usize {
    let n = cd().r_ranks.get(champ).map(|v| v.len()).unwrap_or(1);
    let at: &[u32] = if n == 4 { &[1, 6, 11, 16] } else { &[6, 11, 16] };
    let count = at.iter().filter(|&&lv| level >= lv).count();
    count.max(1).min(n)
}

pub fn cooldown_of(
    champ: &str,
    spell: &str,
    overrides: Option<&HashMap<String, f64>>,
    game_secs: Option<f64>,
    level: Option<u32>,
) -> f64 {
    if let Some(ov) = overrides {
        if let Some(&val) = ov.get(spell) {
            return val;
        }
    }
    let data = cd();
    if spell == "R" {
        // 0 for a champion or spell the cooldown list does not have (a misread name): no timer starts for it
        let Some(ranks) = data.r_ranks.get(champ) else { return 0.0 };
        let eff_level = level.or_else(|| game_secs.map(level_at));
        let rank = eff_level.map(|lv| r_rank(champ, lv)).unwrap_or(1);
        return ranks.get(rank.saturating_sub(1)).or(ranks.last()).copied().unwrap_or(0.0);
    }
    data.summoners.get(spell).copied().unwrap_or(0.0)
}

pub fn spell_label(champ: &str, spell: &str, rank: Option<usize>, seen: bool) -> String {
    if spell == "R" {
        let r_str = rank.map(|r| r.to_string()).unwrap_or_default();
        let q = if seen || rank.is_none() { "" } else { "?" };
        let name = cd().r_name.get(champ).map(|s| s.as_str()).unwrap_or("");
        if name.is_empty() {
            format!("R{r_str}{q}")
        } else {
            format!("R{r_str}{q} ({name})")
        }
    } else {
        spell.to_string()
    }
}

pub fn fmt(secs: f64) -> String {
    // Python's round() uses round-half-to-even
    let s = secs.round_ties_even() as i64;
    format!("{}:{:02}", s / 60, s % 60)
}

#[derive(Debug, Clone)]
pub struct TimerView {
    pub champ: String,
    pub spell: String,
    pub label: String,
    pub rem: f64,
    pub state: &'static str,
    /// Game time (seconds) when it is back up, once the game clock is known: shown instead of a countdown, so
    /// the overlay does not have to redraw every second.
    pub up_at: Option<f64>,
}

/// What a list of timers looks like on the screen: the same key, the same picture. (With a game time to show, the
/// text never changes until the timer is done; a countdown changes every second.)
pub fn shown_key(list: &[TimerView]) -> String {
    list.iter()
        .map(|tv| {
            let when = tv.up_at.map(|u| u as i64).unwrap_or(-(tv.rem as i64) - 1);
            format!("{}:{}:{}:{};", tv.champ, tv.label, when, tv.state)
        })
        .collect()
}

pub struct Timers {
    pub spells: Option<HashSet<String>>,
    pub overrides: HashMap<String, f64>,
    pub flash_secs: f64,
    clock: Box<dyn Fn() -> f64 + Send + Sync>,
    next_seq: u64,
    pub active: HashMap<(String, String), (f64, u64)>,
    pub rank: HashMap<(String, String), (usize, bool)>,
    pub finished: HashMap<(String, String), (f64, u64)>,
    /// game time minus this clock; kept steady so "up at" times do not jitter between seconds
    game_offset: Option<f64>,
}

impl Timers {
    /// Ties the timers to the game clock (game time now, from chat timestamps). Only a real jump (over 1.5 s,
    /// e.g. a better timestamp reading) moves it, so the shown times stay put.
    pub fn set_game_now(&mut self, game_now: Option<f64>) {
        let Some(g) = game_now else { return };
        let off = g - (self.clock)();
        if self.game_offset.map(|o| (o - off).abs() > 1.5).unwrap_or(true) {
            self.game_offset = Some(off);
        }
    }

    pub fn reset_game_clock(&mut self) {
        self.game_offset = None;
    }

    pub fn new(
        spells: Option<Vec<String>>,
        overrides: HashMap<String, f64>,
        flash_secs: f64,
        clock: impl Fn() -> f64 + Send + Sync + 'static,
    ) -> Self {
        Self {
            spells: spells.map(|v| v.into_iter().collect()),
            overrides,
            flash_secs,
            clock: Box::new(clock),
            next_seq: 0,
            active: HashMap::new(),
            rank: HashMap::new(),
            finished: HashMap::new(),
            game_offset: None,
        }
    }

    /// Takes over the timers running in `old` (the settings changed mid-game), except spells no longer timed.
    pub fn carry_over(&mut self, old: Timers) {
        let spells = self.spells.clone();
        let timed = |k: &(String, String)| spells.as_ref().is_none_or(|s| s.contains(&k.1));
        self.active = old.active.into_iter().filter(|(k, _)| timed(k)).collect();
        self.finished = old.finished.into_iter().filter(|(k, _)| timed(k)).collect();
        self.rank = old.rank;
        self.next_seq = old.next_seq;
        self.game_offset = old.game_offset;
    }

    pub fn start(
        &mut self,
        champ: &str,
        spell: &str,
        game_ts: Option<f64>,
        now_game: Option<f64>,
        level: Option<u32>,
    ) -> bool {
        if let Some(ref allowed) = self.spells {
            if !allowed.contains(spell) {
                return false;
            }
        }
        let key = (champ.to_string(), spell.to_string());
        let now = (self.clock)();
        if let Some(&(end, _)) = self.active.get(&key) {
            if end > now {
                return false;
            }
        }
        let when = game_ts.or(now_game);
        let mut dur = cooldown_of(champ, spell, Some(&self.overrides), when, level);
        if dur <= 0.0 {
            return false;
        }
        if spell == "R" && cooldown_of(champ, spell, Some(&self.overrides), None, None) < MIN_R {
            return false;
        }
        if spell == "R" && !self.overrides.contains_key(spell) {
            if let Some(lv) = level {
                self.rank.insert(key.clone(), (r_rank(champ, lv), true));
            } else {
                let rk = when.map(|w| r_rank(champ, level_at(w))).unwrap_or(1);
                self.rank.insert(key.clone(), (rk, false));
            }
        }
        if let (Some(gt), Some(ng)) = (game_ts, now_game) {
            dur -= (ng - gt).max(0.0).min(30.0);
        }
        self.next_seq += 1;
        let seq = self.next_seq;
        self.active.insert(key.clone(), (now + dur, seq));
        self.finished.remove(&key);
        true
    }

    pub fn view(&mut self) -> Vec<TimerView> {
        let now = (self.clock)();
        let off = self.game_offset;
        let mut out: Vec<(String, String, f64, &'static str, u64, Option<f64>)> = Vec::new();
        let mut active_keys: Vec<((String, String), (f64, u64))> =
            self.active.iter().map(|(k, v)| (k.clone(), *v)).collect();
        active_keys.sort_by_key(|(_, (_, seq))| *seq);
        for (key, (end, seq)) in active_keys {
            let rem = end - now;
            if rem <= 0.0 {
                self.active.remove(&key);
                self.next_seq += 1;
                let fseq = self.next_seq;
                self.finished.insert(key, (now, fseq));
            } else {
                out.push((key.0, key.1, rem, "run", seq, off.map(|o| (end + o).round())));
            }
        }
        let mut fin_keys: Vec<((String, String), (f64, u64))> =
            self.finished.iter().map(|(k, v)| (k.clone(), *v)).collect();
        fin_keys.sort_by_key(|(_, (_, seq))| *seq);
        for (key, (t, seq)) in fin_keys {
            if now - t > self.flash_secs {
                self.finished.remove(&key);
            } else {
                out.push((key.0, key.1, 0.0, "done", seq, None));
            }
        }
        out.sort_by(|a, b| {
            a.2.partial_cmp(&b.2)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.4.cmp(&b.4))
        });
        out.into_iter()
            .map(|(c, s, rem, state, _, up_at)| {
                let (rank, seen) = self
                    .rank
                    .get(&(c.clone(), s.clone()))
                    .map(|&(r, sn)| (Some(r), sn))
                    .unwrap_or((None, true));
                let label = spell_label(&c, &s, rank, seen);
                TimerView {
                    champ: c,
                    spell: s,
                    label,
                    rem,
                    state,
                    up_at,
                }
            })
            .collect()
    }
}
