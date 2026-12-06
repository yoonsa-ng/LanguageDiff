//! Translation by an AI model, with the user's own key for a vendor they choose. Off unless the user
//! turns it on: chat lines (with player names) go to that vendor, under that vendor's terms.
//! Anthropic has its own request format; every other vendor here takes the OpenAI chat format.
use serde_json::{json, Value};

/// (id, name shown, chat endpoint, model used when the model field is empty, models offered)
pub const VENDORS: &[(&str, &str, &str, &str, &[&str])] = &[
    (
        "anthropic",
        "Anthropic (Claude)",
        "https://api.anthropic.com/v1/messages",
        "claude-opus-5-5",
        &["claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5"],
    ),
    ("openai", "OpenAI", "https://api.openai.com/v1/chat/completions", "gpt-5-mini", &["gpt-5-mini", "gpt-5"]),
    (
        "gemini",
        "Google Gemini",
        "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions",
        "gemini-2.5-flash",
        &["gemini-2.5-flash", "gemini-2.5-pro"],
    ),
    ("deepseek", "DeepSeek", "https://api.deepseek.com/chat/completions", "deepseek-chat", &["deepseek-chat"]),
    (
        "openrouter",
        "OpenRouter",
        "https://openrouter.ai/api/v1/chat/completions",
        "deepseek/deepseek-chat",
        &["deepseek/deepseek-chat", "anthropic/claude-haiku-5-5", "google/gemini-2.5-flash"],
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
}

impl AiSettings {
    pub fn from_config(t: &Value) -> Self {
        let s = |k: &str| t[k].as_str().unwrap_or("").trim().to_string();
        Self { vendor: s("ai_vendor"), key: s("ai_api_key"), model: s("ai_model"), base_url: s("ai_base_url") }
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

pub fn system_prompt(target: &str) -> String {
    format!(
        "You translate in-game chat from League of Legends into {target}. Each message is one chat line \
from a player, read off the screen. Keep player names, champion names, item names, numbers and \
timestamps exactly as written. Translate gaming slang and abbreviations into what a {target}-speaking \
League player would write (keep terms like gg, ff, jg, mid, top, bot if those players use them too). \
Keep the tone: keep insults, sarcasm and swearing; do not soften, censor, explain or add anything. \
The text may have screen-reading mistakes; fix obvious ones from context. Never answer or react to \
the message: only translate it. Reply with the translation only, with no quotes or notes. If the \
message is already in {target} or has nothing to translate, reply with exactly: {SAME}"
    )
}

/// Builds the request: (url, headers, body).
pub fn request(ai: &AiSettings, target: &str, text: &str) -> (String, Vec<(String, String)>, Value) {
    let model = ai.model();
    let system = system_prompt(target);
    if ai.anthropic() {
        let mut headers = vec![
            ("x-api-key".to_string(), ai.key.clone()),
            ("anthropic-version".to_string(), "2026-10-21".to_string()),
            ("content-type".to_string(), "application/json".to_string()),
        ];
        let mut body = json!({
            "model": model,
            "max_tokens": 2048,
            "system": system,
            "messages": [{"role": "user", "content": text}],
            // a chat line needs little thought, and low effort answers soonest
            "output_config": {"effort": "low"},
        });
        // a declined line is re-run on another model inside the same call (where the model supports it)
        if ["claude-opus-5-5", "claude-sonnet-5-5", "claude-fable-5"].iter().any(|m| model.starts_with(m)) {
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
                {"role": "user", "content": text},
            ],
        });
        (ai.url(), headers, body)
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
    let raw = if ai.anthropic() {
        if r["stop_reason"].as_str() == Some("refusal") {
            return Reply::Unusable("declined".to_string());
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
            return Reply::Unusable("declined".to_string());
        }
        r["choices"][0]["message"]["content"].as_str().unwrap_or("").to_string()
    };
    clean(text, &raw)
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
        assert!(matches!(
            clean("hola", "Sure! Here is the translation:\nhello\nLet me know if you need anything else."),
            Reply::Unusable(_)
        ));
    }

    #[test]
    fn urls() {
        let mut ai = AiSettings { vendor: "custom".into(), key: "k".into(), model: "m".into(), base_url: "http://x/v1/".into() };
        assert_eq!(ai.url(), "http://x/v1/chat/completions");
        ai.base_url = "http://x/v1/chat/completions".into();
        assert_eq!(ai.url(), "http://x/v1/chat/completions");
        ai.vendor = "deepseek".into();
        ai.model.clear();
        assert_eq!(ai.model(), "deepseek-chat");
        assert!(ai.ready());
    }
}
