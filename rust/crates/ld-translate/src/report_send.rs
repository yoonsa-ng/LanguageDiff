use base64::Engine as _;
use serde_json::{json, Value};

use ld_core::bugreport::{file_name, zip_bytes, SEND_LOG_BYTES};
use ld_core::i18n::current;
use ld_core::version::{APP_ID, APP_NAME, REPORT_URL, VERSION};

pub fn send_report(
    cfg: &Value,
    message: &str,
    contact: &str,
    include_log: bool,
    info_text: &str,
    report_url: Option<&str>,
) -> Result<(), String> {
    let zip = zip_bytes(
        cfg,
        include_log,
        Some(SEND_LOG_BYTES),
        info_text,
    )
    .map_err(|e| e.to_string())?;

    let b64 = base64::engine::general_purpose::STANDARD.encode(zip);
    let contact_val = if contact.trim().is_empty() {
        Value::Null
    } else {
        Value::String(contact.trim().to_string())
    };
    let body = json!({
        "app": APP_NAME,
        "version": VERSION,
        "ui_language": current(),
        "message": message.trim(),
        "contact": contact_val,
        "attachment": {
            "filename": file_name(),
            "data": b64,
        }
    });

    let agent = ureq::AgentBuilder::new()
        .timeout(std::time::Duration::from_secs(60))
        .user_agent(&format!("{APP_ID}/{VERSION}"))
        .build();
    let url = report_url.unwrap_or(REPORT_URL);
    let resp = agent
        .post(url)
        .set("Content-Type", "application/json")
        .set("User-Agent", &format!("{APP_ID}/{VERSION}"))
        .send_json(body);

    let res: Value = match resp {
        Ok(r) => r.into_json::<Value>().unwrap_or_else(|_| json!({})),
        Err(ureq::Error::Status(code, r)) => {
            let err_json: Value = r.into_json::<Value>().unwrap_or_else(|_| json!({}));
            let msg = err_json["error"]
                .as_str()
                .map(|s| s.to_string())
                .unwrap_or_else(|| format!("HTTP {code}"));
            return Err(msg);
        }
        Err(ureq::Error::Transport(t)) => return Err(t.to_string()),
    };

    if !res["ok"].as_bool().unwrap_or(false) {
        let msg = res["error"].as_str().unwrap_or("unexpected reply");
        return Err(msg.to_string());
    }
    Ok(())
}
