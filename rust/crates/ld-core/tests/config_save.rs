//! Saves that change one part of the settings (dragging the overlay, the engine's calibration).
use ld_core::config::{load_from, update_saved};
use serde_json::json;
use std::time::Duration;

#[test]
fn a_missing_settings_file_does_not_hang_a_save() {
    // config.json gone, its backup there: loading puts it back, which must not wait on the save in progress
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    std::fs::write(dir.path().join("config.json.bak"), r#"{"overlay": {"max_lines": 5}}"#).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let p = path.clone();
    std::thread::spawn(move || {
        let r = update_saved(&p, |c| c["overlay"]["x"] = json!(10));
        let _ = tx.send(r.is_ok());
    });
    assert_eq!(rx.recv_timeout(Duration::from_secs(10)), Ok(true), "the save hung or failed");
    let saved = load_from(&path);
    assert_eq!(saved["overlay"]["x"], json!(10));
    assert_eq!(saved["overlay"]["max_lines"], json!(5));
}

#[test]
fn keys_from_the_environment_stay_off_disk() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    std::fs::write(&path, r#"{"translation": {"google_api_key": ""}}"#).unwrap();
    std::env::set_var("GOOGLE_API_KEY", "from-env-123");
    assert_eq!(load_from(&path)["translation"]["google_api_key"], json!("from-env-123"));
    update_saved(&path, |c| c["overlay"]["x"] = json!(1)).unwrap();
    // the settings window's copy holds the key from the environment: saving it keeps it off disk too
    let mut window = load_from(&path);
    window["overlay"]["y"] = json!(2);
    update_saved(&path, |disk| *disk = window.clone()).unwrap();
    std::env::remove_var("GOOGLE_API_KEY");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(!text.contains("from-env-123"), "the key from the environment was written");
    assert!(text.contains("\"y\": 2"));
}
