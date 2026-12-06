use serde_json::{json, Value};
use std::collections::HashSet;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread;

use ld_translate::offline::{
    direct_pack, download_pack_to, downloaded_packs_in, m2m_code, packs_into, route, M2M,
};
use ld_translate::report_send::send_report;
use ld_translate::{Endpoints, Translator};

#[derive(Debug, Clone)]
struct RecordedReq {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: String,
}

fn spawn_mock_server<F>(handler: F) -> (String, Arc<Mutex<Vec<RecordedReq>>>)
where
    F: Fn(&RecordedReq) -> (u16, String) + Send + Sync + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let log = Arc::new(Mutex::new(Vec::new()));
    let log_c = log.clone();
    let handler = Arc::new(handler);

    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut s) = stream else { break };
            let mut buf = Vec::new();
            let mut tmp = [0u8; 4096];
            // Read until end of headers, then Content-Length
            let mut header_end = None;
            while header_end.is_none() {
                let n = match s.read(&mut tmp) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                buf.extend_from_slice(&tmp[..n]);
                if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    header_end = Some(pos + 4);
                }
            }
            let Some(hend) = header_end else { continue };
            let head_str = String::from_utf8_lossy(&buf[..hend]).to_string();
            let mut lines = head_str.split("\r\n");
            let req_line = lines.next().unwrap_or("");
            let mut parts = req_line.split_whitespace();
            let method = parts.next().unwrap_or("").to_string();
            let path = parts.next().unwrap_or("").to_string();
            let mut headers = Vec::new();
            let mut content_len = 0usize;
            for l in lines {
                if let Some((k, v)) = l.split_once(':') {
                    if k.eq_ignore_ascii_case("content-length") {
                        content_len = v.trim().parse().unwrap_or(0);
                    }
                    headers.push((k.trim().to_lowercase(), v.trim().to_string()));
                }
            }
            while buf.len() < hend + content_len {
                let n = match s.read(&mut tmp) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                buf.extend_from_slice(&tmp[..n]);
            }
            let body = String::from_utf8_lossy(&buf[hend..(hend + content_len).min(buf.len())]).to_string();
            let rec = RecordedReq {
                method,
                path,
                headers,
                body,
            };
            log_c.lock().unwrap().push(rec.clone());
            let (status, resp_body) = handler(&rec);
            let reason = match status {
                200 => "OK",
                401 => "Unauthorized",
                403 => "Forbidden",
                429 => "Too Many Requests",
                456 => "Quota Exceeded",
                500 => "Internal Server Error",
                _ => "Error",
            };
            let resp = format!(
                "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{resp_body}",
                resp_body.len()
            );
            let _ = s.write_all(resp.as_bytes());
        }
    });
    (format!("http://{addr}"), log)
}

#[test]
fn azure_deepl_google_payloads_and_fallback() {
    let (base_url, log) = spawn_mock_server(|req| {
        if req.path.starts_with("/translate?") {
            // Azure mock: returns untranslated if text contains "porque" alone, else translated
            let v: Value = serde_json::from_str(&req.body).unwrap();
            let txt = v[0]["Text"].as_str().unwrap();
            let out = if txt == "porque" {
                "porque"
            } else {
                "with Senna"
            };
            (
                200,
                json!([{
                    "detectedLanguage": {"language": "es", "score": 1.0},
                    "translations": [{"text": out, "to": "en"}]
                }])
                .to_string(),
            )
        } else if req.path == "/v2/translate" {
            let v: Value = serde_json::from_str(&req.body).unwrap();
            let txt = v["text"][0].as_str().unwrap();
            if txt.contains("<x>Senna</x>") {
                return (
                    200,
                    json!({"translations": [{"detected_source_language": "ES", "text": "with <x>Senna</x>"}]})
                        .to_string(),
                );
            }
            (
                200,
                json!({"translations": [{"detected_source_language": "ES", "text": "because"}]})
                    .to_string(),
            )
        } else if req.path == "/v2/usage" {
            (200, json!({"character_count": 123, "character_limit": 1000000}).to_string())
        } else if req.path == "/google" {
            (
                200,
                json!({"data": {"translations": [{"translatedText": "hello from google", "detectedSourceLanguage": "fr"}]}})
                    .to_string(),
            )
        } else if req.path.starts_with("/languages") {
            (200, "{}".to_string())
        } else {
            (404, "{}".to_string())
        }
    });

    let mut tr = Translator::new(
        vec!["azure".into(), "deepl".into(), "google".into()],
        "fake-deepl-key:fx".into(),
        "fake-google-key".into(),
        "fake-azure-key".into(),
        "eastus".into(),
        "en".into(),
    );
    tr.set_endpoints(Endpoints {
        azure_base: base_url.clone(),
        deepl_free_base: base_url.clone(),
        deepl_pro_base: base_url.clone(),
        google_url: format!("{base_url}/google"),
    });

    // 1. Azure dictionary markup & User-Agent
    let (out, ok) = tr.translate("con la senna");
    assert!(ok);
    assert_eq!(out, "with Senna");
    assert_eq!(tr.used.as_deref(), Some("azure"));
    {
        let reqs = log.lock().unwrap();
        let r = &reqs[0];
        assert_eq!(r.method, "POST");
        let v: Value = serde_json::from_str(&r.body).unwrap();
        assert!(v[0]["Text"].as_str().unwrap().contains("<mstrans:dictionary translation=\"Senna\">Senna</mstrans:dictionary>"), "azure body: {}", r.body);
        assert!(r.headers.iter().any(|(k, v)| k == "ocp-apim-subscription-key" && v == "fake-azure-key"));
        assert!(r.headers.iter().any(|(k, v)| k == "ocp-apim-subscription-region" && v == "eastus"));
        assert!(r.headers.iter().any(|(k, v)| k == "user-agent" && v == "LanguageDiff/1.0"));
    }

    // 2. Azure leaves "porque" untranslated -> falls back to DeepL!
    let (out2, ok2) = tr.translate("porque");
    assert!(ok2);
    assert_eq!(out2, "because");
    assert_eq!(tr.used.as_deref(), Some("deepl"));

    // 3. DeepL usage
    let (used_c, lim_c) = tr.deepl_usage().unwrap();
    assert_eq!((used_c, lim_c), (123, 1_000_000));

    // 4. DeepL <x> protection & Spanish context
    let mut tr_deepl = Translator::new(
        vec!["deepl".into()],
        "fake-deepl:fx".into(),
        "".into(),
        "".into(),
        "".into(),
        "en".into(),
    );
    tr_deepl.set_endpoints(Endpoints {
        azure_base: base_url.clone(),
        deepl_free_base: base_url.clone(),
        deepl_pro_base: base_url.clone(),
        google_url: format!("{base_url}/google"),
    });
    let (out3, ok3) = tr_deepl.translate("con la senna");
    assert!(ok3);
    assert_eq!(out3, "with Senna");
    {
        let reqs = log.lock().unwrap();
        let last = reqs.last().unwrap();
        let v: Value = serde_json::from_str(&last.body).unwrap();
        assert_eq!(v["tag_handling"], "xml");
        assert_eq!(v["ignore_tags"], json!(["x"]));
        assert!(v["context"].as_str().is_some());
    }

    // 5. Google form-encoded POST
    let mut tr_g = Translator::new(
        vec!["google".into()],
        "".into(),
        "fake-g-key".into(),
        "".into(),
        "".into(),
        "en".into(),
    );
    tr_g.set_endpoints(Endpoints {
        azure_base: base_url.clone(),
        deepl_free_base: base_url.clone(),
        deepl_pro_base: base_url,
        google_url: format!("{}/google", tr_deepl.endpoints.azure_base),
    });
    let (out4, ok4) = tr_g.translate("bonjour tout le monde");
    assert!(ok4);
    assert_eq!(out4, "hello from google");
    assert_eq!(tr_g.used.as_deref(), Some("google"));
}

#[test]
fn error_backoff_and_same_and_pivot() {
    let clk = Arc::new(Mutex::new(10.0_f64));
    let clk_c = clk.clone();

    let (base_url, _log) = spawn_mock_server(|req| {
        if req.path.starts_with("/translate?") {
            (401, r#"{"error":"bad key"}"#.to_string())
        } else if req.path == "/v2/translate" {
            let v: Value = serde_json::from_str(&req.body).unwrap();
            let tgt = v["target_lang"].as_str().unwrap();
            let txt = v["text"][0].as_str().unwrap();
            if txt.contains("429me") {
                return (429, "{}".to_string());
            }
            if txt.contains("already_en") {
                return (
                    200,
                    json!({"translations": [{"detected_source_language": "EN", "text": txt}]}).to_string(),
                );
            }
            if tgt == "EN-US" {
                (
                    200,
                    json!({"translations": [{"detected_source_language": "ES", "text": "let us go"}]})
                        .to_string(),
                )
            } else if tgt == "FR" {
                (
                    200,
                    json!({"translations": [{"detected_source_language": "EN", "text": "allons-y"}]})
                        .to_string(),
                )
            } else {
                (200, json!({"translations": [{"text": "ok"}]}).to_string())
            }
        } else {
            (200, "{}".to_string())
        }
    });

    let mut tr = Translator::with_clock(
        vec!["azure".into(), "deepl".into()],
        "fake-deepl:fx".into(),
        "".into(),
        "bad-azure".into(),
        "".into(),
        "fr".into(),
        Arc::new(move || *clk_c.lock().unwrap()),
    );
    tr.set_endpoints(Endpoints {
        azure_base: base_url.clone(),
        deepl_free_base: base_url.clone(),
        deepl_pro_base: base_url.clone(),
        google_url: format!("{base_url}/google"),
    });

    // Spanish into French: Azure returns 401 -> disabled forever; DeepL pivots es -> en -> fr
    let (out, ok) = tr.translate("vamos equipo rapido");
    assert!(ok);
    assert_eq!(out, "allons-y");
    assert_eq!(tr.used.as_deref(), Some("deepl+deepl"));
    assert!(tr.is_backend_off("azure"));

    // Advancing clock by 1000s still keeps Azure disabled (401 = infinite)
    *clk.lock().unwrap() = 1010.0;
    assert!(tr.is_backend_off("azure"));

    // 429 disables DeepL for 60s
    let (_, ok2) = tr.translate("bonjour 429me");
    assert!(!ok2);
    assert!(tr.is_backend_off("deepl"));
    *clk.lock().unwrap() = 1050.0;
    assert!(tr.is_backend_off("deepl"));
    *clk.lock().unwrap() = 1071.0;
    assert!(!tr.is_backend_off("deepl"));

    // Korean shorthand "ㅈㄱㅊㅇ" into English needs no HTTP call
    let mut tr_en = Translator::new(
        vec!["azure".into()],
        "".into(),
        "".into(),
        "fake-azure".into(),
        "".into(),
        "en".into(),
    );
    let (ko_out, ko_ok) = tr_en.translate("ㅈㄱㅊㅇ");
    assert!(ko_ok);
    assert_eq!(ko_out, "jungle diff");
}

#[test]
fn offline_routing_and_report_send() {
    assert_eq!(direct_pack("es", "en"), Some("es_en"));
    assert_eq!(direct_pack("en", "pt"), Some("en_pb"));
    assert_eq!(direct_pack("es", "pt"), Some("es_pt"));
    assert_eq!(direct_pack("ko", "en"), None);
    assert_eq!(m2m_code("zh-Hans"), Some("zh"));
    assert!(!packs_into("en").is_empty());

    let mut have = HashSet::new();
    have.insert("es_en".to_string());
    have.insert(M2M.to_string());
    assert_eq!(route("es", "en", Some(&have)).as_deref(), Some("es_en"));
    assert_eq!(route("ru", "en", Some(&have)).as_deref(), Some(M2M));
    assert_eq!(route("ko", "en", Some(&have)).as_deref(), Some(M2M));
    assert_eq!(route("en", "en", Some(&have)), None);

    // Mock report endpoint
    let (base_url, log) = spawn_mock_server(|req| {
        if req.path == "/v1/report" {
            (200, json!({"ok": true}).to_string())
        } else {
            (404, "{}".to_string())
        }
    });
    let cfg = json!({
        "translation": {"azure_key": "secret-123", "azure_region": "eastus"}
    });
    send_report(&cfg, "something broke", "a@b.com", true, "info", Some(&format!("{base_url}/v1/report"))).unwrap();
    let reqs = log.lock().unwrap();
    assert_eq!(reqs.len(), 1);
    let body: Value = serde_json::from_str(&reqs[0].body).unwrap();
    assert_eq!(body["message"], "something broke");
    assert!(!reqs[0].body.contains("secret-123"));

    // Mock download_pack_to with a tiny synthetic argosmodel zip
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let mut zip_buf = std::io::Cursor::new(Vec::new());
    {
        let mut zw = zip::ZipWriter::new(&mut zip_buf);
        let opts = zip::write::SimpleFileOptions::default();
        zw.start_file("translate-es_en-1_9/model/model.bin", opts).unwrap();
        zw.write_all(b"dummy-bin").unwrap();
        zw.start_file("translate-es_en-1_9/sentencepiece.model", opts).unwrap();
        zw.write_all(b"dummy-sp").unwrap();
        zw.finish().unwrap();
    }
    let zip_bytes = zip_buf.into_inner();
    thread::spawn(move || {
        if let Ok((mut s, _)) = listener.accept() {
            let mut tmp = [0u8; 1024];
            let _ = s.read(&mut tmp);
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                zip_bytes.len()
            );
            let _ = s.write_all(head.as_bytes());
            let _ = s.write_all(&zip_bytes);
        }
    });

    let tmp_dir = tempfile::tempdir().unwrap();
    let cancel = std::sync::atomic::AtomicBool::new(false);
    download_pack_to(
        tmp_dir.path(),
        "es_en",
        &format!("http://{addr}/"),
        &format!("http://{addr}/"),
        |_, _| {},
        &cancel,
    )
    .unwrap();
    assert!(downloaded_packs_in(tmp_dir.path()).contains("es_en"));
}

#[test]
#[ignore]
fn live_appdata_tls_translation_smoke() {
    let appdata = std::env::var_os("APPDATA").expect("APPDATA missing");
    let cfg_path = std::path::PathBuf::from(appdata)
        .join("LanguageDiff")
        .join("config.json");
    let raw = std::fs::read_to_string(&cfg_path).expect("read AppData config.json");
    let cfg: serde_json::Value = serde_json::from_str(&raw).expect("parse AppData config.json");
    let mut tr = Translator::from_config(&cfg);
    let (out, did) = tr.translate("ojala te mueras en la vida real");
    println!(
        "LIVE_TLS_SMOKE did={did} used={:?} err={:?} out={out:?}",
        tr.used, tr.last_error
    );
    assert!(did, "translation failed: {:?}", tr.last_error);
    assert!(
        out.to_lowercase().contains("die") || out.to_lowercase().contains("real life"),
        "unexpected translation: {out:?}"
    );
}

#[test]
fn ai_model_payload_reply_and_fallback() {
    // an OpenAI-compatible service: "hola" is translated, "sure" gets a chatty answer (not a translation)
    let (base, log) = spawn_mock_server(|req| {
        let v: Value = serde_json::from_str(&req.body).unwrap_or(json!({}));
        let line = v["messages"][1]["content"].as_str().unwrap_or("").trim_start_matches("(Spanish) ").to_string();
        let answer = match line.as_str() {
            "hola amigo" => "hello friend".to_string(),
            "buenas noches" => "==".to_string(),
            _ => "Sure! Here you go:\nhello\nAnything else?".to_string(),
        };
        (200, json!({"choices": [{"message": {"content": answer}, "finish_reason": "stop"}]}).to_string())
    });
    let mut tr = Translator::new(vec!["ai".into()], String::new(), String::new(), String::new(), String::new(), "en".into());
    tr.ai = ld_translate::ai::AiSettings {
        vendor: "custom".into(),
        key: "test-key".into(),
        model: "test-model".into(),
        base_url: format!("{base}/v1"),
        lexicon: true,
    };
    let (out, ok) = tr.translate("hola amigo");
    assert!(ok);
    assert_eq!(out, "hello friend");
    assert_eq!(tr.used.as_deref(), Some("ai"));
    let req = log.lock().unwrap()[0].clone();
    assert_eq!(req.path, "/v1/chat/completions");
    assert!(req.headers.iter().any(|(k, v)| k == "authorization" && v == "Bearer test-key"));
    let body: Value = serde_json::from_str(&req.body).unwrap();
    assert_eq!(body["model"], "test-model");
    assert_eq!(body["messages"][1]["content"], "(Spanish) hola amigo");
    assert!(body["messages"][0]["content"].as_str().unwrap().contains("into English"));

    // a chatty answer is not used: the line stays untranslated (no other service set up)
    let (out, ok) = tr.translate("hola que tal estas hoy");
    assert!(!ok);
    assert_eq!(out, "hola que tal estas hoy");
    assert!(tr.last_error.as_deref().unwrap_or("").contains("not a translation"));
}

#[test]
fn line_made_english_by_the_lexicon_is_kept() {
    // the service gives back what it got: "Báculo del Vacío" was already "Void Staff" when sent
    let (base_url, _log) = spawn_mock_server(|req| {
        let v: Value = serde_json::from_str(&req.body).unwrap_or(json!([{"Text": ""}]));
        let txt = v[0]["Text"].as_str().unwrap_or("").to_string();
        (
            200,
            json!([{"detectedLanguage": {"language": "en", "score": 1.0}, "translations": [{"text": txt, "to": "en"}]}])
                .to_string(),
        )
    });
    let mut tr = Translator::new(
        vec!["azure".into()],
        String::new(),
        String::new(),
        "fake-azure-key".into(),
        "eastus".into(),
        "en".into(),
    );
    tr.set_endpoints(Endpoints {
        azure_base: base_url.clone(),
        deepl_free_base: base_url.clone(),
        deepl_pro_base: base_url.clone(),
        google_url: format!("{base_url}/google"),
    });
    let (out, ok) = tr.translate("compra el Báculo del Vacío");
    assert!(ok, "{out}");
    assert!(out.contains("Void Staff"), "{out}");
}
