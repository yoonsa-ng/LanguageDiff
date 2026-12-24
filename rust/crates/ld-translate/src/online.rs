use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ld_core::gamelex;
use ld_core::langdetect::{base, detect};
use ld_core::languages::{service_code, target_name};
use ld_core::prepare::{jamo_message, keep_names, prepare, same_text, unmark};

pub const DEEPL_CONTEXT: &str = "In-game chat from League of Legends between players from Latin America. Short, informal \
messages with gaming slang, insults and abbreviations (jg = jungler, sup = support, \
ff = surrender, q = que, xq = porque, alv = a la verga, wey = dude). Names of League of \
Legends champions are proper nouns.";

#[derive(Debug, Clone)]
pub struct Endpoints {
    pub azure_base: String,
    pub deepl_free_base: String,
    pub deepl_pro_base: String,
    pub google_url: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            azure_base: "https://api.cognitive.microsofttranslator.com".to_string(),
            deepl_free_base: "https://api-free.deepl.com".to_string(),
            deepl_pro_base: "https://api.deepl.com".to_string(),
            google_url: "https://translation.googleapis.com/language/translate/v2".to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ChainOutcome {
    Same,
    Text(String),
}

#[derive(Debug)]
enum BackendError {
    HttpStatus(u16),
    Other(String),
}

impl std::fmt::Display for BackendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BackendError::HttpStatus(code) => write!(f, "HTTP {code}"),
            BackendError::Other(msg) => write!(f, "{msg}"),
        }
    }
}

pub struct Translator {
    pub backends: Vec<String>,
    pub target: String,
    pub deepl_key: String,
    pub google_key: String,
    pub azure_key: String,
    pub azure_region: String,
    pub endpoints: Endpoints,
    /// the AI model the user set up with their own key (backend "ai")
    pub ai: crate::ai::AiSettings,
    /// a second and third AI service ("ai2", "ai3"), tried in their own places in the list
    pub ai_more: Vec<crate::ai::AiSettings>,
    agent: ureq::Agent,
    /// AI models answer slower than translation services: their own, longer timeout (5 s: a chat line
    /// is stale after that, and a slow model then gives the line to the next service)
    ai_agent: ureq::Agent,
    cache: HashMap<(String, String), String>,
    word_cache: HashMap<(String, String, String), Option<String>>,
    off_until: HashMap<String, f64>,
    pub last_error: Option<String>,
    pub used: Option<String>,
    /// an online service answered with the line unchanged (nothing to translate: "xd dinger top"); the
    /// offline packs are then not asked, which only made a slow guess ("xd ginger top")
    same_seen: bool,
    pub lang: Option<String>,
    pub detected: Option<String>,
    clock: Arc<dyn Fn() -> f64 + Send + Sync>,
}

impl Translator {
    pub fn new(
        backends: Vec<String>,
        deepl_key: String,
        google_key: String,
        azure_key: String,
        azure_region: String,
        target: String,
    ) -> Self {
        let start = Instant::now();
        Self::with_clock(
            backends,
            deepl_key,
            google_key,
            azure_key,
            azure_region,
            target,
            Arc::new(move || start.elapsed().as_secs_f64()),
        )
    }

    pub fn with_clock(
        backends: Vec<String>,
        deepl_key: String,
        google_key: String,
        azure_key: String,
        azure_region: String,
        target: String,
        clock: Arc<dyn Fn() -> f64 + Send + Sync>,
    ) -> Self {
        let agent = crate::http_agent(Duration::from_secs(5), "LanguageDiff/1.0");
        Self {
            backends,
            target,
            deepl_key,
            google_key,
            azure_key,
            azure_region,
            endpoints: Endpoints::default(),
            ai: crate::ai::AiSettings::default(),
            ai_more: Vec::new(),
            agent,
            ai_agent: crate::http_agent(Duration::from_secs(5), "LanguageDiff/1.0"),
            cache: HashMap::new(),
            word_cache: HashMap::new(),
            off_until: HashMap::new(),
            last_error: None,
            used: None,
            same_seen: false,
            lang: None,
            detected: None,
            clock,
        }
    }

    pub fn from_config(cfg: &Value) -> Self {
        let t = &cfg["translation"];
        let backends: Vec<String> = t["backend"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_else(|| vec!["google".into(), "azure".into(), "deepl".into(), "argos".into()]);
        let mut tr = Self::new(
            backends,
            t["deepl_api_key"].as_str().unwrap_or("").to_string(),
            t["google_api_key"].as_str().unwrap_or("").to_string(),
            t["azure_key"].as_str().unwrap_or("").to_string(),
            t["azure_region"].as_str().unwrap_or("").to_string(),
            cfg["languages"]["target"].as_str().unwrap_or("en").to_string(),
        );
        tr.ai = crate::ai::AiSettings::from_config(t);
        tr.ai_more = crate::ai::SLOTS[1..].iter().map(|s| crate::ai::AiSettings::from_config_slot(t, s)).collect();
        tr
    }

    pub fn set_endpoints(&mut self, endpoints: Endpoints) {
        self.endpoints = endpoints;
    }

    pub fn backend(&self) -> &str {
        self.backends.first().map(|s| s.as_str()).unwrap_or("")
    }

    pub fn argos_available() -> bool {
        crate::offline::installed()
    }

    pub fn is_backend_off(&self, name: &str) -> bool {
        let now = (self.clock)();
        self.off_until.get(name).map(|&t| now < t).unwrap_or(false)
    }

    fn deepl_base(&self) -> &str {
        if self.deepl_key.ends_with(":fx") {
            &self.endpoints.deepl_free_base
        } else {
            &self.endpoints.deepl_pro_base
        }
    }

    fn request_json_with_header(
        &self,
        method: &str,
        url: &str,
        body: Option<&Value>,
        headers: &[(&str, &str)],
        capture_header: Option<&str>,
    ) -> Result<(Value, Option<String>), BackendError> {
        let mut req = self.agent.request(method, url).set("User-Agent", "LanguageDiff/1.0");
        for (k, v) in headers {
            req = req.set(k, v);
        }
        let resp = match body {
            Some(b) => req.send_json(b.clone()),
            None => req.call(),
        };
        match resp {
            Ok(r) => {
                let hdr = capture_header.and_then(|h| r.header(h).map(|s| s.to_string()));
                let val = r
                    .into_json::<Value>()
                    .map_err(|e| BackendError::Other(e.to_string()))?;
                Ok((val, hdr))
            }
            Err(ureq::Error::Status(code, _)) => Err(BackendError::HttpStatus(code)),
            Err(ureq::Error::Transport(t)) => Err(BackendError::Other(t.to_string())),
        }
    }

    fn request_json(
        &self,
        method: &str,
        url: &str,
        body: Option<&Value>,
        headers: &[(&str, &str)],
    ) -> Result<Value, BackendError> {
        self.request_json_with_header(method, url, body, headers, None)
            .map(|(v, _)| v)
    }

    pub fn deepl_usage(&self) -> Result<(u64, u64), String> {
        let url = format!("{}/v2/usage", self.deepl_base());
        let auth = format!("DeepL-Auth-Key {}", self.deepl_key);
        let r = self
            .request_json(
                "GET",
                &url,
                None,
                &[("Authorization", &auth), ("Content-Type", "application/json")],
            )
            .map_err(|e| e.to_string())?;
        let count = r["character_count"].as_u64().ok_or("missing character_count")?;
        let limit = r["character_limit"].as_u64().ok_or("missing character_limit")?;
        Ok((count, limit))
    }

    pub fn keep_warm(&mut self) {
        let now = (self.clock)();
        for name in self.backends.clone() {
            let off = self.off_until.get(&name).copied().unwrap_or(0.0);
            if now < off {
                continue;
            }
            if name == "deepl" && !self.deepl_key.is_empty() {
                let _ = self.deepl_usage();
                return;
            }
            if name == "azure" && !self.azure_key.is_empty() {
                let url = format!(
                    "{}/languages?api-version=3.0&scope=dictionary",
                    self.endpoints.azure_base
                );
                let _ = self.request_json("GET", &url, None, &[]);
                return;
            }
        }
    }

    fn call_deepl(&mut self, text: &str, src: Option<&str>, to: &str) -> Result<Option<ChainOutcome>, BackendError> {
        let Some(code) = service_code(to, "deepl") else {
            return Ok(None);
        };
        let marked = keep_names(text, |n| format!("<x>{n}</x>"), true);
        let mut body = json!({
            "text": [marked.as_deref().unwrap_or(text)],
            "target_lang": code,
        });
        if marked.is_some() {
            body["tag_handling"] = json!("xml");
            body["ignore_tags"] = json!(["x"]);
        }
        if let Some(s) = src {
            body["source_lang"] = json!(base(s).to_uppercase());
            if s == "es" {
                body["context"] = json!(DEEPL_CONTEXT);
            }
        }
        let url = format!("{}/v2/translate", self.deepl_base());
        let auth = format!("DeepL-Auth-Key {}", self.deepl_key);
        let r = self.request_json(
            "POST",
            &url,
            Some(&body),
            &[("Authorization", &auth), ("Content-Type", "application/json")],
        )?;
        let item = &r["translations"][0];
        let det_raw = item["detected_source_language"].as_str().unwrap_or("");
        let det = base(det_raw);
        self.detected = if det.is_empty() { None } else { Some(det.clone()) };
        if src.is_none() && det == base(to) {
            return Ok(Some(ChainOutcome::Same));
        }
        let raw_text = item["text"].as_str().unwrap_or("").to_string();
        let out = if marked.is_some() {
            unmark(&raw_text, "<x>", "</x>")
        } else {
            raw_text
        };
        Ok(Some(ChainOutcome::Text(out)))
    }

    fn call_azure(&mut self, text: &str, src: Option<&str>, to: &str) -> Result<Option<ChainOutcome>, BackendError> {
        let Some(code) = service_code(to, "azure") else {
            return Ok(None);
        };
        let marked = keep_names(
            text,
            |n| format!("<mstrans:dictionary translation=\"{n}\">{n}</mstrans:dictionary>"),
            false,
        );
        let mut url = format!(
            "{}/translate?api-version=3.0&to={code}&textType=plain",
            self.endpoints.azure_base
        );
        if let Some(s) = src {
            url.push_str(&format!("&from={}", base(s)));
        }
        let mut headers = vec![
            ("Ocp-Apim-Subscription-Key", self.azure_key.as_str()),
            ("Content-Type", "application/json"),
        ];
        if !self.azure_region.is_empty() {
            headers.push(("Ocp-Apim-Subscription-Region", self.azure_region.as_str()));
        }
        let body = json!([{"Text": marked.as_deref().unwrap_or(text)}]);
        let (r, metered) = self.request_json_with_header(
            "POST",
            &url,
            Some(&body),
            &headers,
            Some("x-metered-usage"),
        )?;
        if !self.endpoints.azure_base.starts_with("http://127.0.0.1") {
            let billed = metered
                .as_deref()
                .and_then(|s| s.trim().parse::<u64>().ok())
                .filter(|&n| n > 0)
                .unwrap_or_else(|| text.chars().count() as u64);
            ld_core::usage::add("azure", billed);
        }
        let item = &r[0];
        let det_raw = item["detectedLanguage"]["language"].as_str().unwrap_or("");
        let det = base(det_raw);
        self.detected = if det.is_empty() { None } else { Some(det.clone()) };
        if src.is_none() && det == base(to) {
            return Ok(Some(ChainOutcome::Same));
        }
        let out = item["translations"][0]["text"]
            .as_str()
            .unwrap_or("")
            .to_string();
        Ok(Some(ChainOutcome::Text(out)))
    }

    fn call_google(&mut self, text: &str, src: Option<&str>, to: &str) -> Result<Option<ChainOutcome>, BackendError> {
        let Some(code) = service_code(to, "google") else {
            return Ok(None);
        };
        // English into another language: champion and spell names and game words marked to be left alone
        let marked = if src.is_none_or(|s| base(s) == "en") { gamelex::protect(text, to) } else { None };
        let mut form: Vec<(&str, String)> = vec![
            ("q", marked.clone().unwrap_or_else(|| text.to_string())),
            ("target", code.to_string()),
            ("format", if marked.is_some() { "html" } else { "text" }.to_string()),
            ("key", self.google_key.clone()),
        ];
        if let Some(s) = src {
            form.push(("source", base(s)));
        }
        let form_refs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let resp = self
            .agent
            .post(&self.endpoints.google_url)
            .set("User-Agent", "LanguageDiff/1.0")
            .send_form(&form_refs);
        let r: Value = match resp {
            Ok(res) => res
                .into_json::<Value>()
                .map_err(|e| BackendError::Other(e.to_string()))?,
            Err(ureq::Error::Status(c, _)) => return Err(BackendError::HttpStatus(c)),
            Err(ureq::Error::Transport(t)) => return Err(BackendError::Other(t.to_string())),
        };
        if !self.endpoints.google_url.starts_with("http://127.0.0.1") {
            ld_core::usage::add("google", text.chars().count() as u64);
        }
        let item = &r["data"]["translations"][0];
        let det_raw = item["detectedSourceLanguage"].as_str().unwrap_or("");
        let det = base(det_raw);
        self.detected = if det.is_empty() { None } else { Some(det.clone()) };
        if src.is_none() && det == base(to) {
            return Ok(Some(ChainOutcome::Same));
        }
        let raw = item["translatedText"].as_str().unwrap_or("");
        let out = if marked.is_some() { gamelex::unprotect(raw, to) } else { raw.to_string() };
        Ok(Some(ChainOutcome::Text(out)))
    }

    /// the settings of AI service "ai", "ai2" or "ai3"
    fn ai_for(&self, name: &str) -> Option<&crate::ai::AiSettings> {
        match name {
            "ai" => Some(&self.ai),
            _ => {
                let i = crate::ai::SLOTS.iter().position(|s| *s == name)?;
                self.ai_more.get(i - 1)
            }
        }
    }

    fn call_ai(&mut self, name: &str, text: &str, src: Option<&str>, to: &str) -> Result<Option<ChainOutcome>, BackendError> {
        let Some(ai) = self.ai_for(name).cloned() else {
            return Ok(None);
        };
        // a line sent as written gets the official names of the game words in it beside it
        let names = if ai.lexicon { Vec::new() } else { gamelex::name_hints(text, src.unwrap_or("")) };
        let (url, headers, body) = crate::ai::request(&ai, src, target_name(to), text, &names);
        let mut req = self.ai_agent.post(&url).set("User-Agent", "LanguageDiff/1.0");
        for (k, v) in &headers {
            req = req.set(k, v);
        }
        let r: Value = match req.send_json(body) {
            Ok(res) => res.into_json::<Value>().map_err(|e| BackendError::Other(e.to_string()))?,
            Err(ureq::Error::Status(c, _)) => return Err(BackendError::HttpStatus(c)),
            Err(ureq::Error::Transport(t)) => return Err(BackendError::Other(t.to_string())),
        };
        if !url.starts_with("http://127.0.0.1") {
            ld_core::usage::add(name, text.chars().count() as u64);
        }
        match crate::ai::read_reply(&ai, text, &r) {
            crate::ai::Reply::Text(s) => Ok(Some(ChainOutcome::Text(s))),
            // models sometimes call a short foreign line "nothing to translate" ("de nada"): when the app
            // already knows the line is in another language, the next service takes it
            crate::ai::Reply::Same if src.is_some_and(|s| base(s) != base(to)) && text.chars().any(char::is_alphabetic) => {
                self.last_error = Some(format!("{name}: left a foreign line untranslated"));
                Ok(None)
            }
            crate::ai::Reply::Same => Ok(Some(ChainOutcome::Same)),
            // declined or not a translation: the next service in the list takes the line
            crate::ai::Reply::Unusable(why) => {
                self.last_error = Some(format!("{name}: {why}"));
                Ok(None)
            }
        }
    }

    fn online(&mut self, name: &str, text: &str, mut src: Option<&str>, to: &str) -> Result<Option<ChainOutcome>, BackendError> {
        let has_key = match name {
            "deepl" => !self.deepl_key.is_empty(),
            "azure" => !self.azure_key.is_empty(),
            "google" => !self.google_key.is_empty(),
            n if n.starts_with("ai") => self.ai_for(n).is_some_and(|a| a.ready()),
            _ => false,
        };
        if !has_key {
            return Ok(None);
        }
        // pinyin: only AI models read it (Google gives it back as it is, DeepL guesses wrong meanings)
        if src == Some(ld_core::pinyin::CODE) && !name.starts_with("ai") {
            return Ok(None);
        }
        // an AI model can be given the line as written: it knows the slang and the game's names itself
        let (prepared, laugh) = if self.ai_for(name).is_some_and(|a| !a.lexicon) {
            (text.to_string(), String::new())
        } else {
            prepare(text, src.unwrap_or(""))
        };
        if prepared.trim().is_empty() {
            return Ok(None);
        }
        if matches!(src, Some("ko" | "zh" | "ja")) && !gamelex::has_cjk(&prepared) {
            if base(to) == "en" {
                let s = if laugh.is_empty() {
                    prepared.trim().to_string()
                } else {
                    format!("{} {laugh}", prepared.trim()).trim().to_string()
                };
                return Ok(Some(ChainOutcome::Text(s)));
            }
            src = Some("en");
        }

        let res = match name {
            "deepl" => self.call_deepl(&prepared, src, to)?,
            "azure" => self.call_azure(&prepared, src, to)?,
            "google" => self.call_google(&prepared, src, to)?,
            n if n.starts_with("ai") => self.call_ai(n, &prepared, src, to)?,
            _ => None,
        };
        match res {
            None => Ok(None),
            Some(ChainOutcome::Same) => Ok(Some(ChainOutcome::Same)),
            Some(ChainOutcome::Text(out)) => {
                // the same text back means "not translated" — unless the lexicon already made the line
                // English ("Báculo del Vacío" -> "Void Staff")
                if same_text(&out, &prepared) && same_text(&prepared, text) {
                    self.same_seen = true;
                    return Ok(None);
                }
                // "lag" went to the translator as "LAG" ("yo tengo lag" came back as "I have a problem")
                let out = if text.contains("LAG") { out } else { out.replace("LAG", "lag") };
                let final_out = if laugh.is_empty() {
                    out
                } else {
                    format!("{} {laugh}", out.trim_end()).trim().to_string()
                };
                Ok(Some(ChainOutcome::Text(final_out)))
            }
        }
    }

    fn chain(&mut self, text: &str, src: Option<&str>, to: &str, guess: Option<&str>, allow_offline: bool) -> Option<ChainOutcome> {
        let backends = self.backends.clone();
        for name in &backends {
            if name == "argos" {
                continue;
            }
            let now = (self.clock)();
            if now < self.off_until.get(name).copied().unwrap_or(0.0) {
                continue;
            }
            match self.online(name, text, src, to) {
                Ok(Some(out)) => {
                    self.used = Some(name.clone());
                    return Some(out);
                }
                Ok(None) => continue,
                Err(BackendError::HttpStatus(code)) => {
                    self.last_error = Some(format!("{name} HTTP {code}"));
                    // a wrong key or no quota left stays off until the settings change; Google also answers 403 to
                    // a short burst over its per-minute limit, so it rests 5 minutes instead
                    let until = if code == 403 && name == "google" {
                        (self.clock)() + 300.0
                    } else if matches!(code, 401 | 403 | 456) {
                        f64::INFINITY
                    } else {
                        (self.clock)() + 60.0
                    };
                    self.off_until.insert(name.clone(), until);
                }
                Err(BackendError::Other(e)) => {
                    self.last_error = Some(format!("{name}: {e}"));
                    self.off_until.insert(name.clone(), (self.clock)() + 60.0);
                }
            }
        }

        // (not pinyin: the offline Chinese models read Chinese characters, not Latin letters)
        let eff_src = src.or(guess).unwrap_or("");
        if allow_offline && !self.same_seen && eff_src != "zh-Latn" && backends.iter().any(|b| b == "argos") {
            match offline_checked(text, eff_src, to) {
                Ok(Some(out)) => {
                    self.used = Some("argos".to_string());
                    return Some(ChainOutcome::Text(out));
                }
                Ok(None) => {}
                Err(e) => {
                    self.last_error = Some(format!("offline: {e}"));
                }
            }
        }
        None
    }

    pub fn word(&mut self, text: &str, src: &str) -> Option<String> {
        let key = (text.to_string(), src.to_string(), self.target.clone());
        if let Some(cached) = self.word_cache.get(&key) {
            return cached.clone();
        }
        let target = self.target.clone();
        self.same_seen = false;
        let val = match self.chain(text, Some(src), &target, None, true) {
            Some(ChainOutcome::Text(s)) => Some(s),
            _ => None,
        };
        // a word no service could do now (offline, timed out) is tried again next time
        if val.is_some() {
            if self.word_cache.len() >= 5000 {
                self.word_cache.clear(); // a long session: start the cache again rather than grow
            }
            self.word_cache.insert(key, val.clone());
        }
        val
    }

    pub fn translate(&mut self, text: &str) -> (String, bool) {
        self.used = None;
        self.detected = None;
        self.lang = None;
        self.same_seen = false;

        if let Some(meaning) = gamelex::whole(text) {
            if base(&self.target) == "en" {
                let is_ja = text.chars().any(|c| "乙おつオツｵﾂ".contains(c));
                self.lang = if is_ja {
                    Some("ja".to_string())
                } else if gamelex::has_cjk(text) || text.trim().chars().all(|c| c.is_ascii_digit()) {
                    Some("zh".to_string())
                } else {
                    None
                };
                return (meaning.to_string(), true);
            }
        }

        if let Some(said) = gamelex::whole_in(text, &self.target) {
            self.lang = Some("en".to_string());
            self.used = Some("lexicon".to_string());
            return (said.to_string(), true);
        }

        if text.chars().filter(|c| c.is_alphanumeric()).count() < 2 {
            return (text.to_string(), false);
        }

        let (lang, sure) = if jamo_message(text).is_some() {
            ("ko".to_string(), true)
        } else {
            detect(text)
        };
        self.lang = if sure || matches!(lang.as_str(), "ko" | "zh" | "zh-TW" | "ja") {
            Some(lang.clone())
        } else {
            None
        };
        self.detected = None;

        if base(&lang) == base(&self.target) {
            return (text.to_string(), false);
        }

        let cache_key = (text.to_string(), self.target.clone());
        if let Some(cached) = self.cache.get(&cache_key) {
            return (cached.clone(), true);
        }

        let target = self.target.clone();
        // pinyin made only of common chat words: the app's own list, before any AI model ("tou" is surrender
        // in League chat; a model may read it as "steal")
        if lang == ld_core::pinyin::CODE && base(&target) == "en" {
            if let Some(g) = ld_core::pinyin::gloss(text) {
                self.used = Some("lexicon".to_string());
                if self.cache.len() >= 5000 {
                    self.cache.clear(); // a long session: start the cache again rather than grow
                }
                self.cache.insert(cache_key, g.clone());
                return (g, true);
            }
        }
        let outcome = if lang == "es" && base(&target) != "en" {
            let mut out: Option<ChainOutcome> = None;
            if let Some(ChainOutcome::Text(en)) = self.chain(text, Some("es"), "en", None, false) {
                let used_first = self.used.clone();
                if let Some(ChainOutcome::Text(t2)) = self.chain(&en, Some("en"), &target, None, false) {
                    self.used = match (&used_first, &self.used) {
                        (Some(u1), Some(u2)) => Some(format!("{u1}+{u2}")),
                        _ => used_first,
                    };
                    out = Some(ChainOutcome::Text(t2));
                } else {
                    self.used = used_first;
                }
            }
            if (out.is_none() || out == Some(ChainOutcome::Same))
                && !self.same_seen
                && self.backends.iter().any(|b| b == "argos")
            {
                match offline_checked(text, "es", &target) {
                    Ok(Some(off)) => {
                        self.used = Some("argos".to_string());
                        out = Some(ChainOutcome::Text(off));
                    }
                    Ok(None) => {}
                    Err(e) => {
                        self.last_error = Some(format!("offline: {e}"));
                    }
                }
            }
            out
        } else if base(&lang) == "en" {
            let only_names = gamelex::names_in(text, &target);
            if only_names != text && !only_names.chars().any(|c| c.is_ascii_alphabetic()) {
                // nothing left to translate ("flash" alone -> 점멸)
                self.used = Some("lexicon".to_string());
                Some(ChainOutcome::Text(only_names))
            } else {
                // a shouted line goes in lower case: "DONT GANK US" came back as "don't gank the United States"
                let letters: Vec<char> = text.chars().filter(|c| c.is_alphabetic()).collect();
                let shouted = letters.len() >= 4 && letters.iter().all(|c| !c.is_lowercase());
                let text_in = if shouted { text.to_lowercase() } else { text.to_string() };
                let text_in = gamelex::plain_en(&text_in, &target);
                self.chain(&text_in, if sure { Some(lang.as_str()) } else { None }, &target, Some(lang.as_str()), true)
            }
        } else {
            self.chain(text, if sure { Some(lang.as_str()) } else { None }, &target, Some(lang.as_str()), true)
        };

        if self.lang.is_none() && !sure {
            if let Some(ref d) = self.detected {
                self.lang = Some(d.clone());
            }
        }

        match outcome {
            Some(ChainOutcome::Text(s)) => {
                // game names in the target language's own words, not the English ones
                let s = gamelex::post_fix(&gamelex::localise(&s, &target), text, &target);
                if self.cache.len() >= 5000 {
                    self.cache.clear(); // a long session: start the cache again rather than grow
                }
                self.cache.insert(cache_key, s.clone());
                (s, true)
            }
            _ => (text.to_string(), false),
        }
    }
}

/// The offline models, given the line the way the online services get it (slang spelled out, game names kept)
/// and kept out of the chat when they give back something broken or the line unchanged.
fn offline_checked(text: &str, src: &str, to: &str) -> Result<Option<String>, String> {
    let (prepared, laugh) = prepare(text, src);
    if prepared.trim().is_empty() {
        return Ok(None);
    }
    let with_laugh = |out: String| {
        if laugh.is_empty() { out } else { format!("{} {laugh}", out.trim_end()).trim().to_string() }
    };
    // Korean, Chinese or Japanese made all English by the lexicon needs no model ("ㅈㄱㅊㅇ" -> "gg")
    let mut src = src;
    if matches!(src, "ko" | "zh" | "ja") && !gamelex::has_cjk(&prepared) {
        if base(to) == "en" {
            return Ok(Some(with_laugh(prepared.trim().to_string())));
        }
        src = "en";
    }
    let Some(out) = crate::offline::translate_offline(&prepared, src, to)? else { return Ok(None) };
    if ld_core::prepare::looks_broken(&prepared, &out) || (same_text(&out, &prepared) && same_text(&prepared, text)) {
        return Ok(None);
    }
    Ok(Some(with_laugh(out)))
}
