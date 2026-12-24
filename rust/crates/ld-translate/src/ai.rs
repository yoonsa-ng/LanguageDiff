//! Translation by an AI model, with the user's own key for a vendor they choose. Off unless the user
//! turns it on: chat messages go to that vendor, under that vendor's terms (the sender's name is not sent:
//! the app translates only the text after "Name (Champion):").
//! Anthropic has its own request format; every other vendor here takes the OpenAI chat format.
use serde_json::{json, Value};

/// (id, name shown, chat endpoint, model used when the model field is empty, models offered)
pub const VENDORS: &[(&str, &str, &str, &str, &[&str])] = &[
    (
        "anthropic",
        "Anthropic (Claude)",
        "https://api.anthropic.com/v1/messages",
        "claude-opus-5-5",
        &["claude-opus-5-6", "claude-sonnet-5-6", "claude-haiku-5-5", "claude-opus-5-5", "claude-sonnet-5-5"],
    ),
    ("openai", "OpenAI", "https://api.openai.com/v1/chat/completions", "gpt-5-mini", &["gpt-5-mini", "gpt-5"]),
    (
        "gemini",
        "Google Gemini",
        "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions",
        // gemini-2.5-* are closed to new users (2026-12)
        "gemini-3.5-flash-lite",
        &["gemini-3.5-flash-lite", "gemini-3.8-flash", "gemini-flash-lite-latest"],
    ),
    (
        "deepseek",
        "DeepSeek",
        "https://api.deepseek.com/chat/completions",
        "deepseek-flash",
        &["deepseek-flash", "deepseek-chat"],
    ),
    (
        // free plan: 1,000 requests a day, 30 a minute (2026-12)
        "groq",
        "Groq",
        "https://api.groq.com/openai/v1/chat/completions",
        "qwen/qwen3.8-27b",
        &["qwen/qwen3.8-27b", "openai/gpt-oss-20b", "openai/gpt-oss-120b"],
    ),
    (
        "openrouter",
        "OpenRouter",
        "https://openrouter.ai/api/v1/chat/completions",
        "deepseek/deepseek-v4.1-flash",
        &["deepseek/deepseek-v4.1-flash", "anthropic/claude-haiku-5-5", "google/gemini-3.5-flash-lite"],
    ),
    ("custom", "Other (OpenAI-compatible)", "", "", &[]),
];

pub fn vendor(id: &str) -> &'static (&'static str, &'static str, &'static str, &'static str, &'static [&'static str]) {
    VENDORS.iter().find(|v| v.0 == id).unwrap_or(&VENDORS[0])
}

#[derive(Debug, Clone, Default)]
pub struct AiSettings {
    pub vendor: String,
    pub key: String,
    pub model: String,
    /// only for "custom": the service's base address (…/v1) or its full chat address
    pub base_url: String,
    /// send the line through the app's game lexicon first, as for translation services (off, the default: the model gets
    /// the line as the player wrote it, with the official names of the game words in it beside it)
    pub lexicon: bool,
}

/// The AI services a user can set up, each a service of its own in the list: a second (or third) one takes
/// the line when the one before fails or runs out (a free plan's daily limit, say).
pub const SLOTS: &[&str] = &["ai", "ai2", "ai3"];

/// the config names of a slot's settings start with this: "ai_vendor", "ai2_vendor"…
pub fn slot_prefix(slot: &str) -> String {
    format!("{slot}_")
}

impl AiSettings {
    pub fn from_config(t: &Value) -> Self {
        Self::from_config_slot(t, "ai")
    }

    pub fn from_config_slot(t: &Value, slot: &str) -> Self {
        let p = slot_prefix(slot);
        let s = |k: &str| t[format!("{p}{k}")].as_str().unwrap_or("").trim().to_string();
        Self {
            vendor: s("vendor"),
            key: s("api_key"),
            model: s("model"),
            base_url: s("base_url"),
            // one choice for every AI service
            lexicon: t["ai_lexicon"].as_bool().unwrap_or(false),
        }
    }

    pub fn ready(&self) -> bool {
        !self.key.is_empty() && !self.url().is_empty() && !self.model().is_empty()
    }

    pub fn model(&self) -> String {
        if self.model.is_empty() {
            vendor(&self.vendor).3.to_string()
        } else {
            self.model.clone()
        }
    }

    pub fn url(&self) -> String {
        let v = vendor(&self.vendor);
        if v.0 != "custom" {
            return v.2.to_string();
        }
        let b = self.base_url.trim().trim_end_matches('/');
        if b.is_empty() || b.ends_with("/chat/completions") {
            b.to_string()
        } else {
            format!("{b}/chat/completions")
        }
    }

    fn anthropic(&self) -> bool {
        vendor(&self.vendor).0 == "anthropic"
    }
}

/// The reply that means "nothing to translate" (already in the target language, or only names/numbers).
pub const SAME: &str = "==";

/// English name of a chat language code, for the prompt ("es" -> Spanish)
pub fn lang_name(code: &str) -> Option<&'static str> {
    Some(match code {
        "es" => "Spanish",
        "pt" => "Portuguese",
        "fr" => "French",
        "de" => "German",
        "it" => "Italian",
        "pl" => "Polish",
        "tr" => "Turkish",
        "ru" => "Russian",
        "vi" => "Vietnamese",
        "ko" => "Korean",
        "ja" => "Japanese",
        "zh" | "zh-CN" | "zh-Hans" => "Chinese",
        "zh-TW" | "zh-Hant" => "Chinese (Traditional)",
        "zh-Latn" => "Chinese pinyin",
        _ => return None,
    })
}

pub fn system_prompt(target: &str) -> String {
    format!(
        "You translate in-game chat from League of Legends into {target}. Each message is one chat line \
from a player, read off the screen. Keep player names, numbers and timestamps exactly as written. \
Give champion, item, rune and summoner spell names their official {target} names from the game \
(Ignición -> Ignite, 無盡之刃 -> Infinity Edge). Translate gaming slang and abbreviations into what a {target}-speaking \
League player would write (keep terms like gg, ff, jg, mid, top, bot if those players use them too). \
Keep the tone: keep insults, sarcasm and swearing; do not soften, censor, explain or add anything. \
The text may have screen-reading mistakes; fix obvious ones from context. Never answer or react to \
the message: only translate it. Reply with the translation only, with no quotes or notes. Short \
messages and single words still get translated (hola -> hi), and so do game words written in \
another language (物理防禦146 -> Armor 146). Only if the message is already entirely in {target}, \
or is only player names and numbers, reply with exactly: {SAME}"
    )
}

/// Builds the request: (url, headers, body).
/// `names`: game names in the line with their official English names (only when translating into English),
/// added after the fixed instructions so the start of the prompt stays the same for every line
pub fn request(
    ai: &AiSettings,
    src: Option<&str>,
    target: &str,
    text: &str,
    names: &[(String, String)],
) -> (String, Vec<(String, String)>, Value) {
    let mut system = system_prompt(target);
    if !names.is_empty() && target == "English" {
        let list: Vec<String> = names.iter().map(|(f, e)| format!("{f} = {e}")).collect();
        system.push_str(&format!("

Game names in this message and their official English names: {}", list.join("; ")));
    }
    // the app's own guess at the language helps the model with short lines ("hola", "que malo")
    let user = match src.and_then(lang_name) {
        Some(lang) => format!("({lang}) {text}"),
        None => text.to_string(),
    };
    chat_request(ai, &system, &user, 2048)
}

/// One request to the slot's model: (url, headers, body). Low effort where the vendor has it (Anthropic).
pub fn chat_request(ai: &AiSettings, system: &str, user: &str, max_tokens: u32) -> (String, Vec<(String, String)>, Value) {
    let model = ai.model();
    if ai.anthropic() {
        let mut headers = vec![
            ("x-api-key".to_string(), ai.key.clone()),
            ("anthropic-version".to_string(), "2026-10-21".to_string()),
            ("content-type".to_string(), "application/json".to_string()),
        ];
        let mut body = json!({
            "model": model,
            "max_tokens": max_tokens,
            "system": system,
            "messages": [{"role": "user", "content": user}],
            // a chat line needs little thought, and low effort answers soonest
            "output_config": {"effort": "low"},
        });
        // a declined line is re-run on another model inside the same call (where the model supports it)
        if ["claude-opus-5-6", "claude-opus-5-5", "claude-sonnet-5-6", "claude-sonnet-5-5", "claude-fable-5"].iter().any(|m| model.starts_with(m)) {
            headers.push(("anthropic-beta".to_string(), "server-side-fallback-2026-07-01".to_string()));
            body["fallbacks"] = json!("default");
        }
        (ai.url(), headers, body)
    } else {
        let headers = vec![
            ("Authorization".to_string(), format!("Bearer {}", ai.key)),
            ("Content-Type".to_string(), "application/json".to_string()),
        ];
        let body = json!({
            "model": model,
            "messages": [
                {"role": "system", "content": system},
                {"role": "user", "content": user},
            ],
        });
        (ai.url(), headers, body)
    }
}

/// The text of the vendor's answer (thinking dropped), or why there is none.
pub fn reply_text(ai: &AiSettings, r: &Value) -> Result<String, String> {
    let raw = if ai.anthropic() {
        if r["stop_reason"].as_str() == Some("refusal") {
            return Err("declined".to_string());
        }
        r["content"]
            .as_array()
            .map(|blocks| {
                blocks
                    .iter()
                    .filter(|b| b["type"] == "text")
                    .filter_map(|b| b["text"].as_str())
                    .collect::<Vec<_>>()
                    .join("")
            })
            .unwrap_or_default()
    } else {
        if r["choices"][0]["finish_reason"].as_str() == Some("content_filter") {
            return Err("declined".to_string());
        }
        r["choices"][0]["message"]["content"].as_str().unwrap_or("").to_string()
    };
    let s = match raw.rfind("</think>") {
        Some(i) => raw[i + "</think>".len()..].trim(),
        None => raw.trim(),
    };
    if s.is_empty() {
        Err("empty answer".to_string())
    } else {
        Ok(s.to_string())
    }
}

pub enum Reply {
    Text(String),
    Same,
    /// declined, empty, or not a translation (an answer, an explanation)
    Unusable(String),
}

/// Reads the vendor's answer.
pub fn read_reply(ai: &AiSettings, text: &str, r: &Value) -> Reply {
    match reply_text(ai, r) {
        Ok(raw) => clean(text, &raw),
        Err(why) if why == "declined" => Reply::Unusable(why),
        Err(_) => Reply::Unusable("empty answer".to_string()),
    }
}

fn clean(text: &str, raw: &str) -> Reply {
    let mut s = raw.trim();
    // a model that thinks out loud in the answer (some OpenAI-compatible models do)
    if let Some(i) = s.rfind("</think>") {
        s = s[i + "</think>".len()..].trim();
    }
    if s == SAME || s.trim_matches(|c| c == '"' || c == '“' || c == '”') == SAME {
        return Reply::Same;
    }
    // "==no mana": the marker and a translation both
    let mut s = s.strip_prefix(SAME).unwrap_or(s).trim();
    // the language hint "(Spanish) " echoed back, or a note like "(he/she) ": a short bracket the line didn't start with
    if s.starts_with('(') && !text.trim_start().starts_with('(') {
        if let Some(end) = s.find(')').filter(|&e| s[..e].chars().count() <= 24) {
            s = s[end + 1..].trim();
        }
    }
    let s = s.trim_matches(|c| c == '"' || c == '“' || c == '”' || c == '「' || c == '」').trim();
    if s.is_empty() {
        return Reply::Unusable("empty answer".to_string());
    }
    // a translation of one chat line is one line, and not many times longer than the line
    let n_in = text.chars().count();
    let n_out = s.chars().count();
    if s.contains('\n') && n_in < 200 || n_out > n_in * 4 + 40 {
        return Reply::Unusable("not a translation".to_string());
    }
    Reply::Text(s.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleaning() {
        assert!(matches!(clean("gg", "=="), Reply::Same));
        assert!(matches!(clean("hola", "\"hello\""), Reply::Text(ref s) if s == "hello"));
        assert!(matches!(clean("hola", "<think>x</think> hello"), Reply::Text(ref s) if s == "hello"));
        assert!(matches!(clean("hola", ""), Reply::Unusable(_)));
        assert!(matches!(clean("no tengo mana", "==no mana"), Reply::Text(ref s) if s == "no mana"));
        assert!(matches!(clean("q asquito", "(Spanish) so gross"), Reply::Text(ref s) if s == "so gross"));
        assert!(matches!(clean("(ok) vamos", "(ok) let's go"), Reply::Text(ref s) if s == "(ok) let's go"));
        assert!(matches!(
            clean("hola", "Sure! Here is the translation:\nhello\nLet me know if you need anything else."),
            Reply::Unusable(_)
        ));
    }

    #[test]
    fn urls() {
        let mut ai = AiSettings { vendor: "custom".into(), key: "k".into(), model: "m".into(), base_url: "http://x/v1/".into(), lexicon: true };
        assert_eq!(ai.url(), "http://x/v1/chat/completions");
        ai.base_url = "http://x/v1/chat/completions".into();
        assert_eq!(ai.url(), "http://x/v1/chat/completions");
        ai.vendor = "deepseek".into();
        ai.model.clear();
        assert_eq!(ai.model(), "deepseek-flash");
        assert!(ai.ready());
    }
}
