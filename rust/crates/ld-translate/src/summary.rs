//! A short summary of a game's chat after it ends, written by one of the player's AI services
//! (the one they picked in the settings, or the first one that is set up).

use serde_json::Value;
use std::time::Duration;

use crate::ai::{self, AiSettings, SLOTS};

/// One chat line of the game: who wrote it, the champion they played and the chat it was in ("Team", "All"; empty
/// when not read), what they wrote, and the app's translation (empty when it was not translated).
#[derive(Debug, Clone, Default)]
pub struct ChatLine {
    pub name: String,
    pub champ: String,
    pub scope: String,
    pub text: String,
    pub translation: String,
}

/// At most this many lines (the last ones) go to the model: a long game's chat stays a small request.
const MAX_LINES: usize = 300;

/// The AI service that writes the summary: `choice` ("ai", "ai2", "ai3") when it is set up, else the first one that is.
pub fn pick_slot(t: &Value, choice: &str) -> Option<(String, AiSettings)> {
    let ready = |slot: &str| Some(AiSettings::from_config_slot(t, slot)).filter(|a| a.ready());
    if SLOTS.contains(&choice) {
        if let Some(a) = ready(choice) {
            return Some((choice.to_string(), a));
        }
    }
    SLOTS.iter().find_map(|s| ready(s).map(|a| (s.to_string(), a)))
}

pub fn system_prompt(target: &str) -> String {
    format!(
        "You summarize the in-game chat of one League of Legends game for a player, in {target}. The lines were read \
off the screen (a few may have reading mistakes); each has the player's name, what they wrote, and sometimes a machine \
translation. A line may start with [Team] (your team's chat, so the writer is on your team) or [All] (chat both teams see), and the champion the writer played is in brackets after the name: say who played what when it helps (\"Kestrel (Varus) called dragon\"). Write 3 to 6 short bullet points in {target}: what happened in the chat (plans and calls, blame and \
arguments, jokes, who was friendly or tilted), with player names as written. Keep the tone honest: say when someone \
insulted or flamed, without repeating slurs. Only use what is in the chat; do not guess at the game itself. Reply with \
the bullet points only, each starting with \"- \"."
    )
}

/// The chat as the model reads it: one line each, "[Team] name (champion): text (= translation)".
pub fn chat_text(lines: &[ChatLine]) -> String {
    let start = lines.len().saturating_sub(MAX_LINES);
    lines[start..]
        .iter()
        .map(|l| {
            let mut who = String::new();
            if !l.scope.is_empty() {
                who.push_str(&format!("[{}] ", l.scope));
            }
            who.push_str(if l.name.is_empty() { "?" } else { l.name.as_str() });
            if !l.champ.is_empty() {
                who.push_str(&format!(" ({})", l.champ));
            }
            if l.translation.is_empty() || l.translation == l.text {
                format!("{who}: {}", l.text)
            } else {
                format!("{who}: {} (= {})", l.text, l.translation)
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Asks the chosen AI service for the summary, in the language with this code ("en", "ko"…). Blocks up to a minute.
pub fn summarize(t: &Value, choice: &str, target: &str, lines: &[ChatLine]) -> Result<String, String> {
    let (slot, ai) = pick_slot(t, choice).ok_or_else(|| "no AI service is set up".to_string())?;
    let chat = chat_text(lines);
    let (url, headers, body) =
        ai::chat_request(&ai, &system_prompt(ld_core::languages::target_name(target)), &chat, 1024);
    let agent = crate::http_agent(Duration::from_secs(60), "LanguageDiff/1.0");
    let mut req = agent.post(&url);
    for (k, v) in &headers {
        req = req.set(k, v);
    }
    let r: Value = match req.send_json(body) {
        Ok(res) => res.into_json::<Value>().map_err(|e| e.to_string())?,
        Err(ureq::Error::Status(c, _)) => return Err(format!("{slot}: HTTP {c}")),
        Err(ureq::Error::Transport(e)) => return Err(format!("{slot}: {e}")),
    };
    if !url.starts_with("http://127.0.0.1") {
        ld_core::usage::add(&slot, chat.chars().count() as u64);
    }
    ai::reply_text(&ai, &r).map_err(|why| format!("{slot}: {why}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn line(name: &str, text: &str, tr: &str) -> ChatLine {
        ChatLine { name: name.into(), text: text.into(), translation: tr.into(), ..Default::default() }
    }

    #[test]
    fn chat_lines() {
        let s = chat_text(&[line("Ana", "hola equipo", "hi team"), line("Bo", "gg", ""), line("", "x", "x")]);
        assert_eq!(s, "Ana: hola equipo (= hi team)\nBo: gg\n?: x");
        let many: Vec<_> = (0..MAX_LINES + 5).map(|i| line("p", &i.to_string(), "")).collect();
        let s = chat_text(&many);
        assert_eq!(s.lines().count(), MAX_LINES);
        assert!(s.starts_with("p: 5\n"));
    }

    #[test]
    fn picks_the_chosen_or_first_ready() {
        let t = json!({"ai2_vendor": "groq", "ai2_api_key": "k2", "ai3_vendor": "deepseek", "ai3_api_key": "k3"});
        assert_eq!(pick_slot(&t, "ai3").unwrap().0, "ai3");
        assert_eq!(pick_slot(&t, "ai").unwrap().0, "ai2"); // not set up: the first one that is
        assert_eq!(pick_slot(&t, "").unwrap().0, "ai2");
        assert!(pick_slot(&json!({}), "ai").is_none());
    }
}

/// A real summary from the AI service in the config at LD_CONFIG (keys are never printed):
/// cargo test --release -p ld-translate --lib summary::live -- --ignored --nocapture
#[cfg(test)]
mod live {
    use super::*;

    #[test]
    #[ignore]
    fn live() {
        let path = std::env::var("LD_CONFIG").expect("LD_CONFIG");
        let cfg: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let l = |n: &str, t: &str, tr: &str| ChatLine { name: n.into(), text: t.into(), translation: tr.into(), ..Default::default() };
        let chat = [
            l("Kurai", "jungla no ayuda nunca", "jungle never helps"),
            l("Kurai", "reportad al jg", "report the jg"),
            l("Mintu", "drake in 30s, group bot", ""),
            l("소나기", "바론 하자", "let's do Baron"),
            l("Mintu", "nice baron gg", ""),
            l("Kurai", "ff 15 este equipo es malisimo", "ff 15 this team is terrible"),
        ];
        let target = cfg["languages"]["target"].as_str().unwrap_or("en").to_string();
        let choice = cfg["translation"]["summary_ai"].as_str().unwrap_or("").to_string();
        let slot = pick_slot(&cfg["translation"], &choice).map(|s| s.0);
        let t0 = std::time::Instant::now();
        let got = summarize(&cfg["translation"], &choice, &target, &chat);
        println!("slot {slot:?}, {} ms\n{got:?}", t0.elapsed().as_millis());
        assert!(got.is_ok());
    }
}

#[cfg(test)]
mod who_played_what {
    use super::*;
    #[test]
    fn lines_carry_the_chat_and_the_champion() {
        let l = ChatLine { name: "Kestrel".into(), champ: "Varus".into(), scope: "Team".into(), text: "go dragon".into(), translation: String::new() };
        assert_eq!(chat_text(&[l]), "[Team] Kestrel (Varus): go dragon");
        let l = ChatLine { name: "Ondina".into(), text: "gg".into(), ..Default::default() };
        assert_eq!(chat_text(&[l]), "Ondina: gg");
    }
}
