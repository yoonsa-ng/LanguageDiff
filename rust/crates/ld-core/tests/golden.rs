use serde_json::Value;
use std::cell::Cell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use ld_core::bugreport::clean_config;
use ld_core::classify::{canon, classify, cls3, split_ts, LineInfo, Roster};
use ld_core::config::{defaults_value, load_from};
use ld_core::dedupe::{LineTracker, TrackedLine};
use ld_core::gamelex::{entities, general, whole};
use ld_core::i18n::{set_language, t, t_fmt};
use ld_core::langdetect::{base, detect};
use ld_core::lobby::{read_lines_from_fragments, LobbyChat, OcrFragment};
use ld_core::phrases::{romanise_ko, PhraseBook};
use ld_core::prepare::{is_spanish, jamo_message, normalise, postfix, prepare};
use ld_core::timers::{cooldown_of, fmt, level_at, r_rank, spell_label, Timers};
use ld_core::tone::{tag, TiltRadar};

fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("golden")
        .join("fixtures")
}

fn load_fixture(name: &str) -> Value {
    let p = fixtures_dir().join(name);
    let raw = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("read {}: {e}", p.display()));
    serde_json::from_str(&raw).expect("valid fixture json")
}

#[test]
fn golden_prepare() {
    let f = load_fixture("prepare.json");

    for item in f["is_spanish"].as_array().unwrap() {
        let inp = item["input"].as_str().unwrap();
        let exp = item["out"].as_bool().unwrap();
        assert_eq!(is_spanish(inp), exp, "is_spanish({inp:?})");
    }
    for item in f["normalise"].as_array().unwrap() {
        let inp = item["input"].as_str().unwrap();
        let exp = item["out"].as_str().unwrap();
        assert_eq!(normalise(inp), exp, "normalise({inp:?})");
    }
    for item in f["postfix"].as_array().unwrap() {
        let src = item["src"].as_str().unwrap();
        let out_in = item["out_in"].as_str().unwrap();
        let exp = item["out"].as_str().unwrap();
        assert_eq!(postfix(src, out_in), exp, "postfix({src:?}, {out_in:?})");
    }
    for item in f["jamo_message"].as_array().unwrap() {
        let inp = item["input"].as_str().unwrap();
        let exp = item["out"].as_str();
        assert_eq!(jamo_message(inp).as_deref(), exp, "jamo_message({inp:?})");
    }
    for item in f["gamelex_whole"].as_array().unwrap() {
        let inp = item["input"].as_str().unwrap();
        let exp = item["out"].as_str();
        assert_eq!(whole(inp), exp, "whole({inp:?})");
    }
    for item in f["gamelex_entities"].as_array().unwrap() {
        let text = item["text"].as_str().unwrap();
        let lang = item["lang"].as_str().unwrap();
        let exp = item["out"].as_str().unwrap();
        assert_eq!(entities(text, lang), exp, "entities({text:?}, {lang:?})");
    }
    for item in f["gamelex_general"].as_array().unwrap() {
        let text = item["text"].as_str().unwrap();
        let src = item["src"].as_str().unwrap();
        let exp = item["out"].as_str().unwrap();
        assert_eq!(general(text, src), exp, "general({text:?}, {src:?})");
    }
    for item in f["prepare"].as_array().unwrap() {
        let text = item["text"].as_str().unwrap();
        let src = item["src"].as_str().unwrap();
        let exp_arr = item["out"].as_array().unwrap();
        let exp0 = exp_arr[0].as_str().unwrap();
        let exp1 = exp_arr[1].as_str().unwrap();
        let (got0, got1) = prepare(text, src);
        assert_eq!((got0.as_str(), got1.as_str()), (exp0, exp1), "prepare({text:?}, {src:?})");
    }
}

#[test]
fn golden_langdetect() {
    let f = load_fixture("langdetect.json");
    for item in f.as_array().unwrap() {
        let inp = item["input"].as_str().unwrap();
        let exp_code = item["code"].as_str().unwrap();
        let exp_sure = item["sure"].as_bool().unwrap();
        let exp_base = item["base"].as_str().unwrap();
        let (code, sure) = detect(inp);
        assert_eq!(
            (code.as_str(), sure, base(&code).as_str()),
            (exp_code, exp_sure, exp_base),
            "detect({inp:?})"
        );
    }
}

#[test]
fn golden_classify() {
    let f = load_fixture("classify.json");

    for item in f["split_ts"].as_array().unwrap() {
        let inp = item["input"].as_str().unwrap();
        let exp_arr = item["out"].as_array().unwrap();
        let exp_ts = exp_arr[0].as_str().map(|s| s.to_string());
        let exp_rest = exp_arr[1].as_str().unwrap().to_string();
        assert_eq!(split_ts(inp), (exp_ts, exp_rest), "split_ts({inp:?})");
    }
    for item in f["canon"].as_array().unwrap() {
        let inp = item["input"].as_str().unwrap();
        let exp = item["out"].as_str().unwrap();
        assert_eq!(canon(inp), exp, "canon({inp:?})");
    }
    for item in f["classify"].as_array().unwrap() {
        let inp = item["input"].as_str().unwrap();
        let exp_cls = item["cls"].as_str().unwrap();
        let exp_info = &item["info"];
        let exp_cls3 = item["cls3"].as_str().unwrap();
        let info = classify(inp, None);
        assert_eq!(info.cls_str(), exp_cls, "classify cls ({inp:?})");
        assert_eq!(cls3(info.cls_str()), exp_cls3, "cls3 ({inp:?})");
        match &info {
            LineInfo::Player { name, champ, msg, scope, ts } => {
                assert_eq!(name, exp_info["name"].as_str().unwrap(), "player name {inp:?}");
                assert_eq!(champ, exp_info["champ"].as_str().unwrap(), "player champ {inp:?}");
                assert_eq!(msg, exp_info["msg"].as_str().unwrap(), "player msg {inp:?}");
                assert_eq!(scope.as_deref(), exp_info["scope"].as_str(), "player scope {inp:?}");
                assert_eq!(ts, exp_info["ts"].as_str().unwrap(), "player ts {inp:?}");
            }
            LineInfo::PingSpell { champ, spell, pinger, ts } => {
                assert_eq!(champ, exp_info["champ"].as_str().unwrap(), "ping champ {inp:?}");
                assert_eq!(spell, exp_info["spell"].as_str().unwrap(), "ping spell {inp:?}");
                assert_eq!(pinger, exp_info["pinger"].as_str().unwrap(), "pinger {inp:?}");
                assert_eq!(ts.as_deref(), exp_info["ts"].as_str(), "ping ts {inp:?}");
            }
            _ => {}
        }
    }

    let mut roster = Roster::default();
    for step in f["roster_sequence"].as_array().unwrap() {
        let raw = step["raw"].as_str().unwrap();
        let c_line = canon(raw);
        assert_eq!(c_line, step["canon"].as_str().unwrap(), "roster canon {raw:?}");
        roster.observe(&c_line);
        let mut got_roster = roster.champs();
        got_roster.sort();
        let exp_roster: Vec<String> = step["roster"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect();
        assert_eq!(got_roster, exp_roster, "roster after {raw:?}");
        let info = classify(&c_line, Some(&roster));
        assert_eq!(info.cls_str(), step["cls"].as_str().unwrap(), "roster cls {raw:?}");
        if let LineInfo::PingSpell { champ, spell, .. } = info {
            assert_eq!(champ, step["info"]["champ"].as_str().unwrap(), "roster champ {raw:?}");
            assert_eq!(spell, step["info"]["spell"].as_str().unwrap(), "roster spell {raw:?}");
        }
    }
}

fn parse_tracked_line(v: &Value) -> TrackedLine {
    let cls = v["cls"].as_str().unwrap().to_string();
    let info = if let Some(obj) = v.get("info").and_then(|i| i.as_object()) {
        if cls == "player" {
            Some(LineInfo::Player {
                name: obj.get("name").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                champ: obj.get("champ").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                msg: obj.get("msg").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                scope: obj.get("scope").and_then(|x| x.as_str()).map(|s| s.to_string()),
                ts: v["ts"].as_str().unwrap_or("").to_string(),
            })
        } else {
            None
        }
    } else {
        None
    };
    TrackedLine {
        text: v["text"].as_str().unwrap().to_string(),
        ts: v["ts"].as_str().map(|s| s.to_string()),
        cls,
        score: v["score"].as_f64().unwrap(),
        y: v.get("y").and_then(|y| y.as_f64()),
        info,
        uid: v.get("uid").and_then(|u| u.as_u64()),
        replaces: v.get("replaces").and_then(|r| r.as_u64()),
    }
}

#[test]
fn golden_dedupe() {
    let f = load_fixture("dedupe.json");
    for (seq_name, seq) in f.as_object().unwrap() {
        let fast: Vec<String> = seq["fast_cls"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect();
        let fast_refs: Vec<&str> = fast.iter().map(|s| s.as_str()).collect();
        let clock_val = Arc::new(std::sync::Mutex::new(0.0_f64));
        let cv = clock_val.clone();
        let mut tracker = LineTracker::new(&fast_refs, move || *cv.lock().unwrap());

        for (i, step) in seq["steps"].as_array().unwrap().iter().enumerate() {
            *clock_val.lock().unwrap() = step["t"].as_f64().unwrap();
            let input: Vec<TrackedLine> = step["in"].as_array().unwrap().iter().map(parse_tracked_line).collect();
            let got = tracker.update(&input);
            let exp: Vec<TrackedLine> = step["out"].as_array().unwrap().iter().map(parse_tracked_line).collect();
            assert_eq!(got.len(), exp.len(), "{seq_name} step {i} len: got {got:?} vs exp {exp:?}");
            for (g, e) in got.iter().zip(&exp) {
                assert_eq!(g.text, e.text, "{seq_name} step {i} text");
                assert_eq!(g.cls, e.cls, "{seq_name} step {i} cls");
                assert_eq!(g.uid, e.uid, "{seq_name} step {i} uid");
                assert_eq!(g.replaces, e.replaces, "{seq_name} step {i} replaces");
            }
        }
    }
}

#[test]
fn golden_tone() {
    let f = load_fixture("tone.json");
    for item in f["tag"].as_array().unwrap() {
        let text = item["text"].as_str().unwrap();
        let orig = item["original"].as_str();
        let exp = item["out"].as_str();
        assert_eq!(tag(text, orig), exp, "tag({text:?}, {orig:?})");
    }

    let mut radar = TiltRadar::new();
    for step in f["tilt_radar"].as_array().unwrap() {
        let name = step["name"].as_str().unwrap();
        let text = step["text"].as_str().unwrap();
        let orig = step["original"].as_str();
        let now = step["now"].as_f64().unwrap();
        let exp = step["tilted"].as_bool().unwrap();
        assert_eq!(radar.add(name, text, orig, now), exp, "radar({name:?}, {now})");
    }
}

#[test]
fn golden_timers() {
    let f = load_fixture("timers.json");

    for item in f["level_at"].as_array().unwrap() {
        let gs = item["game_secs"].as_f64().unwrap();
        let exp = item["level"].as_u64().unwrap() as u32;
        assert_eq!(level_at(gs), exp, "level_at({gs})");
    }
    for item in f["r_rank"].as_array().unwrap() {
        let champ = item["champ"].as_str().unwrap();
        let lv = item["level"].as_u64().unwrap() as u32;
        let exp = item["rank"].as_u64().unwrap() as usize;
        assert_eq!(r_rank(champ, lv), exp, "r_rank({champ}, {lv})");
    }
    for item in f["cooldown_of"].as_array().unwrap() {
        let champ = item["champ"].as_str().unwrap();
        let spell = item["spell"].as_str().unwrap();
        let ov: Option<HashMap<String, f64>> = item.get("overrides").and_then(|o| {
            o.as_object().map(|m| {
                m.iter()
                    .map(|(k, v)| (k.clone(), v.as_f64().unwrap()))
                    .collect()
            })
        });
        let gs = item.get("game_secs").and_then(|v| v.as_f64());
        let lv = item.get("level").and_then(|v| v.as_u64()).map(|n| n as u32);
        let exp = item["out"].as_f64().unwrap();
        assert!(
            (cooldown_of(champ, spell, ov.as_ref(), gs, lv) - exp).abs() < 1e-6,
            "cooldown_of({champ}, {spell})"
        );
    }
    for item in f["spell_label"].as_array().unwrap() {
        let champ = item["champ"].as_str().unwrap();
        let spell = item["spell"].as_str().unwrap();
        let rank = item["rank"].as_u64().map(|n| n as usize);
        let seen = item["seen"].as_bool().unwrap();
        let exp = item["out"].as_str().unwrap();
        assert_eq!(spell_label(champ, spell, rank, seen), exp);
    }
    for item in f["fmt"].as_array().unwrap() {
        let s = item["secs"].as_f64().unwrap();
        let exp = item["out"].as_str().unwrap();
        assert_eq!(fmt(s), exp, "fmt({s})");
    }

    let check_timeline = |tm_val: &Value, spells: Option<Vec<String>>, overrides: HashMap<String, f64>| {
        let clk = Arc::new(std::sync::Mutex::new(0.0_f64));
        let c2 = clk.clone();
        let mut timers = Timers::new(spells, overrides, 2.0, move || *c2.lock().unwrap());
        for step in tm_val.as_array().unwrap() {
            *clk.lock().unwrap() = step["t"].as_f64().unwrap();
            match step["op"].as_str().unwrap() {
                "start" => {
                    let args = step["args"].as_array().unwrap();
                    let got = timers.start(
                        args[0].as_str().unwrap(),
                        args[1].as_str().unwrap(),
                        args[2].as_f64(),
                        args[3].as_f64(),
                        args[4].as_u64().map(|n| n as u32),
                    );
                    assert_eq!(got, step["ret"].as_bool().unwrap(), "timer start {args:?}");
                }
                "view" => {
                    let got = timers.view();
                    let exp = step["view"].as_array().unwrap();
                    assert_eq!(got.len(), exp.len(), "timer view len");
                    for (g, e) in got.iter().zip(exp) {
                        assert_eq!(g.champ, e["champ"].as_str().unwrap());
                        assert_eq!(g.spell, e["spell"].as_str().unwrap());
                        assert_eq!(g.label, e["label"].as_str().unwrap());
                        assert_eq!(g.state, e["state"].as_str().unwrap());
                        assert!((g.rem - e["rem"].as_f64().unwrap()).abs() < 1e-4);
                    }
                }
                other => panic!("unknown op {other}"),
            }
        }
    };

    check_timeline(&f["timeline"], None, HashMap::new());
    let mut ov = HashMap::new();
    ov.insert("Teleport".to_string(), 360.0);
    check_timeline(
        &f["filtered_timeline"],
        Some(vec!["Flash".to_string(), "R".to_string()]),
        ov,
    );
}

#[test]
fn golden_phrases() {
    let f = load_fixture("phrases.json");
    for item in f["romanise_ko"].as_array().unwrap() {
        let inp = item["input"].as_str().unwrap();
        let exp = item["out"].as_str().unwrap();
        assert_eq!(romanise_ko(inp), exp, "romanise_ko({inp:?})");
    }

    let tmp = tempfile::tempdir().unwrap();
    let book_path = tmp.path().join("phrasebook.json");
    let pb = PhraseBook::open(book_path);

    let mock_tr = |word: &str, lang: &str| -> Option<String> {
        if word == "skipme" || word == "zzzz" {
            Some(word.to_string())
        } else if let Some(m) = [("equipo", "team"), ("amigo", "friend"), ("paso", "what's up"), ("vas", "you go")]
            .iter()
            .find(|(w, _)| *w == word)
            .map(|(_, m)| *m)
        {
            // a Latin-script meaning has to match its line ("let's go team fast", "friend where are you going")
            Some(m.to_string())
        } else {
            Some(format!("tr_{lang}_{word}"))
        }
    };

    for row in f["g1_adds"].as_array().unwrap() {
        let arr = row.as_array().unwrap();
        pb.add(
            arr[0].as_str().unwrap(),
            arr[1].as_str().unwrap(),
            arr[2].as_str().unwrap(),
            arr[3].as_bool().unwrap(),
        );
    }
    let r1 = pb.finish(Some(mock_tr), Some(1700000000.0)).expect("g1_recap");
    let exp_r1: ld_core::phrases::Recap = serde_json::from_value(f["g1_recap"].clone()).unwrap();
    let first_key = f["first_key"].as_str().unwrap();
    assert_eq!(r1.cards[0].key, first_key);
    pb.set_known(first_key, true);
    let r1_after = pb.last().expect("last after set_known");
    assert_eq!(r1_after.cards, exp_r1.cards, "g1 cards");
    assert_eq!(r1_after.retired, exp_r1.retired, "g1 retired");
    let mut got_known1 = pb.known();
    got_known1.sort();
    let mut exp_known1: Vec<(String, String)> = f["known_after_1"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| {
            let a = v.as_array().unwrap();
            (a[0].as_str().unwrap().to_string(), a[1].as_str().unwrap().to_string())
        })
        .collect();
    exp_known1.sort();
    assert_eq!(got_known1, exp_known1);

    for row in f["g2_adds"].as_array().unwrap() {
        let arr = row.as_array().unwrap();
        pb.add(
            arr[0].as_str().unwrap(),
            arr[1].as_str().unwrap(),
            arr[2].as_str().unwrap(),
            arr[3].as_bool().unwrap(),
        );
    }
    let r2 = pb.finish(Some(mock_tr), Some(1700003600.0)).expect("g2_recap");
    let exp_r2: ld_core::phrases::Recap = serde_json::from_value(f["g2_recap"].clone()).unwrap();
    assert_eq!(r2.cards, exp_r2.cards, "g2 cards");
    assert_eq!(r2.retired, exp_r2.retired, "g2 retired");

    let r3 = pb.finish(Some(mock_tr), Some(1700007200.0));
    assert!(r3.is_none());

    pb.set_known(first_key, false);
    assert!(pb.known().is_empty());
}

#[test]
fn golden_lobby() {
    let f = load_fixture("lobby.json");
    for case in f["read_lines_cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let crop_w = case["crop_w"].as_f64().unwrap();
        let frags: Vec<OcrFragment> = serde_json::from_value(case["frags"].clone()).unwrap();
        let got = read_lines_from_fragments(&frags, crop_w);
        let exp = case["out"].as_array().unwrap();
        assert_eq!(got.len(), exp.len(), "lobby {name} len: {got:?}");
        for ((gn, gm, gy), e) in got.iter().zip(exp) {
            let ea = e.as_array().unwrap();
            assert_eq!(gn, ea[0].as_str().unwrap(), "lobby {name} name");
            assert_eq!(gm, ea[1].as_str().unwrap(), "lobby {name} msg");
            assert!((gy - ea[2].as_f64().unwrap()).abs() < 1e-6, "lobby {name} y");
        }
    }

    let mut lc = LobbyChat::new();
    for (i, step) in f["lobby_chat_sequence"].as_array().unwrap().iter().enumerate() {
        let input: Vec<(String, String, f64)> = step["in"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| {
                let a = r.as_array().unwrap();
                (
                    a[0].as_str().unwrap().to_string(),
                    a[1].as_str().unwrap().to_string(),
                    a[2].as_f64().unwrap(),
                )
            })
            .collect();
        let got = lc.push_lines(&input);
        let exp: Vec<(String, String)> = step["fresh"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| {
                let a = r.as_array().unwrap();
                (a[0].as_str().unwrap().to_string(), a[1].as_str().unwrap().to_string())
            })
            .collect();
        assert_eq!(got, exp, "lobby_chat_sequence step {i}");
    }
}

#[test]
fn golden_config_report_and_i18n() {
    let f = load_fixture("config_and_report.json");
    assert_eq!(defaults_value(), f["defaults"]);

    let tmp = tempfile::tempdir().unwrap();
    for case in f["merge_cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let p = tmp.path().join(format!("{name}.json"));
        std::fs::write(&p, serde_json::to_string(&case["user"]).unwrap()).unwrap();
        // Clear env vars so test is deterministic
        std::env::remove_var("DEEPL_API_KEY");
        std::env::remove_var("GOOGLE_API_KEY");
        std::env::remove_var("AZURE_TRANSLATOR_KEY");
        std::env::remove_var("AZURE_TRANSLATOR_REGION");
        let got = load_from(&p);
        assert_eq!(got, case["loaded"], "merge case {name}");
    }

    for case in f["clean_cases"].as_array().unwrap() {
        let got = clean_config(&case["input"]);
        assert_eq!(got, case["out"]);
    }

    set_language("ko");
    assert_eq!(t("Languages"), "언어");
    assert_eq!(t_fmt("Step {n}: {title}", &[("n", "1"), ("title", "Test")]), "1단계: Test");
    set_language("en");
    assert_eq!(t("Languages"), "Languages");
    let _ = Cell::new(0); // ensure Cell used if needed or remove unused import
}
