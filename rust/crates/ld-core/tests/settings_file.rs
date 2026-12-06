//! A save cut short (crash, power loss) must never cost the player their settings and keys.
use ld_core::config::{backup_path, load_from, save_to};
use serde_json::json;

fn with_key(k: &str) -> serde_json::Value {
    let mut c = load_from(&tempfile::tempdir().unwrap().path().join("fresh.json"));
    c["translation"]["deepl_api_key"] = json!(k);
    c
}

#[test]
fn a_save_keeps_the_previous_settings_as_backup() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("config.json");
    save_to(&with_key("first"), &p).unwrap();
    save_to(&with_key("second"), &p).unwrap();
    assert_eq!(load_from(&p)["translation"]["deepl_api_key"], "second");
    let bak: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(backup_path(&p)).unwrap()).unwrap();
    assert_eq!(bak["translation"]["deepl_api_key"], "first");
    assert!(!dir.path().join("config.json.tmp").exists());
}

#[test]
fn a_half_written_file_falls_back_to_the_backup_and_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("config.json");
    save_to(&with_key("good"), &p).unwrap();
    save_to(&with_key("good"), &p).unwrap(); // the backup now holds the key too
    std::fs::write(&p, "{\"translation\": {\"deepl_api_ke").unwrap(); // cut short
    let cfg = load_from(&p);
    assert_eq!(cfg["translation"]["deepl_api_key"], "good");
    // the broken file was kept aside, and the good settings are back in place
    let kept = std::fs::read_dir(dir.path()).unwrap().filter_map(|e| e.ok())
        .any(|e| e.file_name().to_string_lossy().contains("unreadable"));
    assert!(kept);
    assert_eq!(load_from(&p)["translation"]["deepl_api_key"], "good");
}

#[test]
fn a_missing_file_after_a_cut_save_falls_back_to_the_backup() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("config.json");
    save_to(&with_key("good"), &p).unwrap();
    save_to(&with_key("good"), &p).unwrap();
    std::fs::remove_file(&p).unwrap(); // between the two renames
    assert_eq!(load_from(&p)["translation"]["deepl_api_key"], "good");
}
