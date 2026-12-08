use eframe::egui;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Instant;

use crate::azure_regions::{display_label, normalize_region, REGIONS};
use crate::fonts::{install_fonts, load_app_icon_rgba};
use crate::key_guide::KeyGuideState;
use crate::recap::{recap_lang_label, recap_lang_options, RecapState};
use crate::report::ReportState;
use ld_core::i18n::{set_language, t, t_fmt, UI_LANGUAGES};
use ld_core::languages::{target_name, READ, TARGETS};
use ld_core::phrases::{PhraseBook, Recap, MASTERED};
use ld_core::usage::{format_commas, AZURE_FREE_LIMIT, GOOGLE_FREE_LIMIT};
use ld_translate::offline;
use ld_translate::Translator;
use ld_vision::capture::{list_monitors, MonitorRect};

#[derive(Debug, Clone)]
pub enum UiAction {
    Saved(Value),
    ToggleMoveMode,
    Recalibrate,
    MarkChat,
    OpenRecap,
    Quit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    Languages,
    Translation,
    Overlay,
    Timers,
    Hotkeys,
    Performance,
    Recap,
}

#[derive(Debug, Clone)]
struct KeyTestResult {
    service: String,
    ok: bool,
    message: String,
}

#[derive(Debug, Clone)]
enum OfflineEvent {
    Progress { done: u64, total: u64, label: String },
    Done { ok: bool, message: String },
}

pub struct SettingsApp {
    pub cfg: Value,
    pub saved_cfg: Value,
    pub tab: SettingsTab,
    pub status_text: String,
    pub move_mode_active: bool,
    pub info_text: String,
    pub book: Arc<PhraseBook>,

    // Sub-windows
    pub recap: RecapState,
    pub report: ReportState,
    pub guide: KeyGuideState,

    // Transient UI state
    saved_flash_until: Option<Instant>,
    /// autosave: the settings as last seen, and when they last changed (saved once they rest a moment)
    last_seen_cfg: Value,
    changed_at: Instant,
    confirm_quit: bool,
    allow_close_now: bool,
    show_deepl_key: bool,
    show_azure_key: bool,
    show_google_key: bool,
    deepl_test_msg: String,
    deepl_testing: bool,
    azure_test_msg: String,
    azure_testing: bool,
    google_test_msg: String,
    google_testing: bool,
    /// per AI service line ("ai", "ai2", "ai3"): show the key, the Test answer, a test running
    show_ai_key: [bool; 3],
    ai_test_msg: [String; 3],
    ai_testing: [bool; 3],
    /// how many AI service lines are shown (1 to 3)
    ai_lines: usize,
    /// the services row being dragged (by its handle) to a new place in the order
    drag_service: Option<usize>,
    test_rx: mpsc::Receiver<KeyTestResult>,
    test_tx: mpsc::Sender<KeyTestResult>,

    // Offline packs UI state
    offline_checks: HashMap<String, bool>,
    offline_status: String,
    offline_busy: bool,
    offline_progress: f32,
    offline_cancel: Arc<AtomicBool>,
    offline_confirm: bool,
    offline_pending_dl: Vec<String>,
    offline_pending_rm: Vec<String>,
    offline_pending_mb: u32,
    offline_rx: mpsc::Receiver<OfflineEvent>,
    offline_tx: mpsc::Sender<OfflineEvent>,

    // Window icon shared across main & child viewports
    app_icon: Option<Arc<egui::IconData>>,

    // Timers override input
    new_ov_key: String,
    new_ov_secs: String,

    // Hotkeys capture state
    listening_hotkey: Option<String>,
    hotkey_error: String,

    // Performance monitor list
    monitors: Vec<MonitorRect>,

    // Recap known words list cache
    known_cache: Vec<(String, String)>,

    // Callbacks / host channel
    action_tx: mpsc::Sender<UiAction>,
    on_tick: Option<Box<dyn FnMut(&egui::Context, &mut SettingsApp)>>,
    fonts_installed: bool,
}

impl SettingsApp {
    pub fn new(
        cfg: Value,
        book: Arc<PhraseBook>,
        info_text: String,
        action_tx: mpsc::Sender<UiAction>,
        on_tick: Option<Box<dyn FnMut(&egui::Context, &mut SettingsApp)>>,
    ) -> Self {
        let (test_tx, test_rx) = mpsc::channel();
        let (offline_tx, offline_rx) = mpsc::channel();
        let monitors = list_monitors();
        let installed = offline::installed_packs();
        let mut offline_checks = HashMap::new();
        for id in installed {
            offline_checks.insert(id, true);
        }
        let app_icon = load_app_icon_rgba().map(Arc::new);
        let known_cache: Vec<(String, String)> = book
            .known()
            .into_iter()
            .collect();

        let mut me = Self {
            saved_cfg: cfg.clone(),
            cfg,
            tab: SettingsTab::Languages,
            status_text: t("starting"),
            move_mode_active: false,
            info_text,
            book,
            recap: RecapState::default(),
            report: ReportState::default(),
            guide: KeyGuideState::default(),
            saved_flash_until: None,
            last_seen_cfg: Value::Null, // set on the first frame
            changed_at: Instant::now(),
            confirm_quit: false,
            allow_close_now: false,
            show_deepl_key: false,
            show_azure_key: false,
            show_google_key: false,
            deepl_test_msg: String::new(),
            deepl_testing: false,
            azure_test_msg: String::new(),
            azure_testing: false,
            google_test_msg: String::new(),
            google_testing: false,
            show_ai_key: [false; 3],
            ai_test_msg: Default::default(),
            ai_testing: [false; 3],
            ai_lines: 1,
            drag_service: None,
            test_rx,
            test_tx,
            offline_checks,
            offline_status: String::new(),
            offline_busy: false,
            offline_progress: 0.0,
            offline_cancel: Arc::new(AtomicBool::new(false)),
            offline_confirm: false,
            offline_pending_dl: Vec::new(),
            offline_pending_rm: Vec::new(),
            offline_pending_mb: 0,
            offline_rx,
            offline_tx,
            app_icon,
            new_ov_key: String::new(),
            new_ov_secs: "300".to_string(),
            listening_hotkey: None,
            hotkey_error: String::new(),
            monitors,
            known_cache,
            action_tx,
            on_tick,
            fonts_installed: false,
        };
        me.demo_from_env();
        me
    }

    /// For the README's pictures (developer use, never set by the app): LD_SETTINGS_TAB opens a tab
    /// (languages, translation, overlay, timers, hotkeys, performance, recap), LD_DEMO_SUMMARY=<file> shows that
    /// text as the last game's chat summary, LD_DEMO_RECAP opens the last game's recap.
    fn demo_from_env(&mut self) {
        if let Ok(tab) = std::env::var("LD_SETTINGS_TAB") {
            self.tab = match tab.as_str() {
                "translation" => SettingsTab::Translation,
                "overlay" => SettingsTab::Overlay,
                "timers" => SettingsTab::Timers,
                "hotkeys" => SettingsTab::Hotkeys,
                "performance" => SettingsTab::Performance,
                "recap" => SettingsTab::Recap,
                _ => SettingsTab::Languages,
            };
        }
        if let Some(text) = std::env::var("LD_DEMO_SUMMARY").ok().and_then(|p| std::fs::read_to_string(p).ok()) {
            self.recap.summary = Some(ld_core::phrases::ChatSummary::Text(text.trim().to_string()));
        }
        if std::env::var("LD_DEMO_RECAP").is_ok() {
            let last = self.book.last();
            self.recap.show_recap(last);
        }
    }

    pub fn is_dirty(&self) -> bool {
        self.cfg != self.saved_cfg
    }

    pub fn refresh_known(&mut self) {
        self.known_cache = self
            .book
            .known()
            .into_iter()
            .collect();
    }

    /// Lets the window close without quitting the app (a game started). False while there are unsaved
    /// changes: the window then stays open so they are not lost.
    pub fn close_for_game(&mut self) -> bool {
        if self.is_dirty() {
            return false;
        }
        self.allow_close_now = true;
        true
    }

    /// Changes save themselves once the settings rest for a moment (so typing a key saves once, at the end).
    /// Hotkeys that clash wait until they are fixed (the Hotkeys tab shows why).
    fn autosave(&mut self, ctx: &egui::Context) {
        const REST: std::time::Duration = std::time::Duration::from_millis(800);
        if self.cfg != self.last_seen_cfg {
            self.last_seen_cfg = self.cfg.clone();
            self.changed_at = Instant::now();
        }
        if !self.is_dirty() {
            return;
        }
        let waited = self.changed_at.elapsed();
        if waited < REST {
            ctx.request_repaint_after(REST - waited);
        } else if self.validate_hotkeys().is_none() {
            self.save_config();
        }
    }

    pub fn open_recap(&mut self, recap: Option<Recap>) {
        self.recap.show_recap(recap);
    }

    /// the AI summary of the last game's chat; `open` shows the recap window for it
    pub fn set_summary(&mut self, summary: Option<ld_core::phrases::ChatSummary>, open: bool) {
        self.recap.summary = summary;
        if open {
            self.recap.open = true;
        }
    }

    fn save_config(&mut self) -> bool {
        if let Some(err) = self.validate_hotkeys() {
            self.hotkey_error = err;
            self.tab = SettingsTab::Hotkeys;
            return false;
        }
        self.hotkey_error.clear();
        // the welcome note goes once a translation service has a key (settings save as they change, so not on the first save)
        let tr = &self.cfg["translation"];
        let has_key = ["deepl_api_key", "azure_key", "google_api_key", "ai_api_key", "ai2_api_key", "ai3_api_key"]
            .iter()
            .any(|k| !tr[*k].as_str().unwrap_or("").trim().is_empty());
        if has_key {
            if let Some(app) = self.cfg.get_mut("app").and_then(|v| v.as_object_mut()) {
                app.insert("setup_done".to_string(), Value::Bool(true));
            }
        }
        let ui_lang = self.cfg["app"]["ui_language"].as_str().unwrap_or("auto");
        set_language(ui_lang);
        let _ = ld_core::config::save_from_window(&self.cfg);
        self.saved_cfg = self.cfg.clone();
        self.saved_flash_until = Some(Instant::now() + std::time::Duration::from_secs(2));
        let _ = self.action_tx.send(UiAction::Saved(self.cfg.clone()));
        true
    }

    fn validate_hotkeys(&self) -> Option<String> {
        let keys = [
            "toggle_overlay",
            "pause",
            "move_mode",
            "recalibrate",
            "quit",
        ];
        let mut seen: HashSet<String> = HashSet::new();
        for k in keys {
            let combo = self.cfg["hotkeys"][k]
                .as_str()
                .unwrap_or("")
                .trim()
                .to_lowercase();
            if combo.is_empty() {
                continue;
            }
            if !seen.insert(combo.clone()) {
                return Some(t_fmt("{combo} is used for two actions.", &[("combo", &combo)]));
            }
            if let Err(err) = ld_win::hotkeys::parse(&combo) {
                return Some(t_fmt(
                    "Hotkey for “{name}”: {err}",
                    &[("name", k), ("err", &err)],
                ));
            }
        }
        None
    }

    fn spawn_key_test(&mut self, service: &str) {
        let tx = self.test_tx.clone();
        let cfg = self.cfg.clone();
        let svc = service.to_string();
        if svc == "deepl" {
            let key = cfg["translation"]["deepl_api_key"].as_str().unwrap_or("").trim().to_string();
            if key.is_empty() {
                self.deepl_test_msg = t("no key entered");
                return;
            }
            self.deepl_testing = true;
            self.deepl_test_msg = t("testing…");
            std::thread::spawn(move || {
                let tr = Translator::new(
                    vec!["deepl".to_string()],
                    key,
                    String::new(),
                    String::new(),
                    String::new(),
                    "en".to_string(),
                );
                let start = Instant::now();
                let usage = tr.deepl_usage();
                let ms = start.elapsed().as_millis();
                let msg = match usage {
                    Ok((used, limit)) => (
                        true,
                        if limit > 0 {
                            t_fmt(
                                "✔ works — {used} of {limit} characters used",
                                &[("used", &format_commas(used)), ("limit", &format_commas(limit))],
                            )
                        } else {
                            t("✔ works")
                        },
                    ),
                    Err(e) => {
                        let m = if e.contains("403") || e.contains("401") {
                            t("× key not accepted")
                        } else if e.contains("456") {
                            t("× free characters used up")
                        } else {
                            format!("× {e}")
                        };
                        (false, m)
                    }
                };
                let _ = tx.send(KeyTestResult {
                    service: "deepl".to_string(),
                    ok: msg.0,
                    message: if msg.0 { format!("{} ({ms} ms)", msg.1) } else { msg.1 },
                });
            });
        } else if svc == "azure" {
            let key = cfg["translation"]["azure_key"].as_str().unwrap_or("").trim().to_string();
            let region = cfg["translation"]["azure_region"].as_str().unwrap_or("").trim().to_string();
            if key.is_empty() {
                self.azure_test_msg = t("no key entered");
                return;
            }
            self.azure_testing = true;
            self.azure_test_msg = t("testing…");
            std::thread::spawn(move || {
                let mut tr = Translator::new(
                    vec!["azure".to_string()],
                    String::new(),
                    String::new(),
                    key,
                    region,
                    "en".to_string(),
                );
                let start = Instant::now();
                let (out, ok) = tr.translate("hola");
                let ms = start.elapsed().as_millis();
                let last_err = tr.last_error.as_deref().unwrap_or("");
                let message = if ok && !out.is_empty() {
                    let used = ld_core::usage::get("azure");
                    t_fmt(
                        "✔ works — {used} of {limit} characters used this month (this PC)",
                        &[
                            ("used", &format_commas(used)),
                            ("limit", &format_commas(AZURE_FREE_LIMIT)),
                        ],
                    )
                } else if last_err.contains("401") || last_err.contains("403") {
                    t("× key not accepted (or wrong region)")
                } else if last_err.contains("403001") {
                    t("× free characters used up")
                } else if !last_err.is_empty() {
                    format!("× {last_err}")
                } else {
                    t("× key not accepted (or wrong region)")
                };
                let ok = ok && !out.is_empty();
                let message = if ok { format!("{message} ({ms} ms)") } else { message };
                let _ = tx.send(KeyTestResult { service: "azure".to_string(), ok, message });
            });
        } else if let Some(slot) = ai_slot_index(&svc) {
            let ai = ld_translate::ai::AiSettings::from_config_slot(&cfg["translation"], &svc);
            if ai.key.is_empty() {
                self.ai_test_msg[slot] = t("no key entered");
                return;
            }
            if ai.url().is_empty() {
                self.ai_test_msg[slot] = t("× enter the service's address");
                return;
            }
            self.ai_testing[slot] = true;
            self.ai_test_msg[slot] = t("testing…");
            let svc = svc.to_string();
            std::thread::spawn(move || {
                let mut tr = Translator::new(
                    vec!["ai".to_string()],
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                    "en".to_string(),
                );
                tr.ai = ai;
                let line = "gg ez, el jungla no sabe jugar xd";
                let start = Instant::now();
                let (out, ok) = tr.translate(line);
                let ms = start.elapsed().as_millis().to_string();
                let last_err = tr.last_error.as_deref().unwrap_or("").to_string();
                let message = if ok && !out.is_empty() {
                    t_fmt("✔ works — “{src}” → “{out}” ({ms} ms)", &[("src", line), ("out", &out), ("ms", &ms)])
                } else if last_err.contains("401") || last_err.contains("403") {
                    t("× key not accepted")
                } else if last_err.contains("404") {
                    t("× model or address not found")
                } else if !last_err.is_empty() {
                    format!("× {last_err}")
                } else {
                    t("× no answer")
                };
                let _ = tx.send(KeyTestResult { service: svc, ok: ok && !out.is_empty(), message });
            });
        } else if svc == "google" {
            let key = cfg["translation"]["google_api_key"].as_str().unwrap_or("").trim().to_string();
            if key.is_empty() {
                self.google_test_msg = t("no key entered");
                return;
            }
            self.google_testing = true;
            self.google_test_msg = t("testing…");
            std::thread::spawn(move || {
                let mut tr = Translator::new(
                    vec!["google".to_string()],
                    String::new(),
                    key,
                    String::new(),
                    String::new(),
                    "en".to_string(),
                );
                let start = Instant::now();
                let (out, ok) = tr.translate("hola");
                let ms = start.elapsed().as_millis();
                let last_err = tr.last_error.as_deref().unwrap_or("");
                let message = if ok && !out.is_empty() {
                    let used = ld_core::usage::get("google");
                    t_fmt(
                        "✔ works — {used} of {limit} characters used this month (this PC)",
                        &[
                            ("used", &format_commas(used)),
                            ("limit", &format_commas(GOOGLE_FREE_LIMIT)),
                        ],
                    )
                } else if !last_err.is_empty() {
                    format!("× {last_err}")
                } else {
                    t("× key not accepted")
                };
                let ok = ok && !out.is_empty();
                let message = if ok { format!("{message} ({ms} ms)") } else { message };
                let _ = tx.send(KeyTestResult { service: "google".to_string(), ok, message });
            });
        }
    }

    /// one AI service line: company, address (other companies), model, key and Test
    fn ai_slot_ui(&mut self, ui: &mut egui::Ui, slot: usize) {
        use ld_translate::ai::{vendor, VENDORS};
        let name = ld_translate::ai::SLOTS[slot];
        let p = ld_translate::ai::slot_prefix(name);
        let (k_vendor, k_model, k_url, k_key) =
            (format!("{p}vendor"), format!("{p}model"), format!("{p}base_url"), format!("{p}api_key"));
        let tr_cfg = &mut self.cfg["translation"];
        let mut vid = tr_cfg[&k_vendor].as_str().unwrap_or("anthropic").to_string();
        let before = vid.clone();
        ui.horizontal(|ui| {
            ui.label(t("Company:"));
            egui::ComboBox::from_id_salt(format!("settings_{name}_vendor"))
                .selected_text(if vendor(&vid).0 == "custom" { t("Other (OpenAI-compatible)") } else { vendor(&vid).1.to_string() })
                .width(240.0)
                .show_ui(ui, |ui| {
                    for v in VENDORS {
                        let label = if v.0 == "custom" { t("Other (OpenAI-compatible)") } else { v.1.to_string() };
                        ui.selectable_value(&mut vid, v.0.to_string(), label);
                    }
                });
        });
        if vid != before {
            // another company's model names mean nothing here
            tr_cfg[&k_model] = Value::String(String::new());
        }
        tr_cfg[&k_vendor] = Value::String(vid.clone());
        let v = vendor(&vid);
        if v.0 == "custom" {
            ui.horizontal(|ui| {
                ui.label(t("Address:"));
                let mut url = tr_cfg[&k_url].as_str().unwrap_or("").to_string();
                if ui
                    .add(egui::TextEdit::singleline(&mut url).hint_text("https://…/v1").desired_width(300.0))
                    .changed()
                {
                    tr_cfg[&k_url] = Value::String(url);
                }
            });
        }
        ui.horizontal(|ui| {
            ui.label(t("Model:"));
            let mut model = tr_cfg[&k_model].as_str().unwrap_or("").to_string();
            if ui
                .add(egui::TextEdit::singleline(&mut model).hint_text(v.3).desired_width(240.0))
                .changed()
            {
                tr_cfg[&k_model] = Value::String(model.clone());
            }
            if !v.4.is_empty() {
                egui::ComboBox::from_id_salt(format!("settings_{name}_model"))
                    .selected_text(t("choose…"))
                    .show_ui(ui, |ui| {
                        for m in v.4 {
                            if ui.selectable_label(model == *m, *m).clicked() {
                                tr_cfg[&k_model] = Value::String(m.to_string());
                            }
                        }
                    });
            }
        });
        ui.horizontal(|ui| {
            ui.label(t("API key:"));
            let mut key = self.cfg["translation"][&k_key].as_str().unwrap_or("").to_string();
            if ui
                .add(egui::TextEdit::singleline(&mut key).password(!self.show_ai_key[slot]).desired_width(240.0))
                .changed()
            {
                self.cfg["translation"][&k_key] = Value::String(key);
            }
            ui.checkbox(&mut self.show_ai_key[slot], t("show"));
            if ui.add_enabled(!self.ai_testing[slot], egui::Button::new(t("Test"))).clicked() {
                self.spawn_key_test(name);
            }
            if ui.button(t("Get a free key…")).clicked() {
                self.guide.open_for(name, "");
            }
        });
        if !self.ai_test_msg[slot].is_empty() {
            ui.add(egui::Label::new(&self.ai_test_msg[slot]).wrap());
        }
    }

    fn drain_key_tests(&mut self) {
        while let Ok(res) = self.test_rx.try_recv() {
            match res.service.as_str() {
                "deepl" => {
                    self.deepl_testing = false;
                    self.deepl_test_msg = res.message;
                }
                "azure" => {
                    self.azure_testing = false;
                    self.azure_test_msg = res.message;
                }
                "google" => {
                    self.google_testing = false;
                    self.google_test_msg = res.message;
                }
                other => {
                    if let Some(slot) = ai_slot_index(other) {
                        self.ai_testing[slot] = false;
                        self.ai_test_msg[slot] = res.message;
                    }
                }
            }
            let _ = res.ok;
        }
    }

    fn drain_offline(&mut self) {
        while let Ok(ev) = self.offline_rx.try_recv() {
            match ev {
                OfflineEvent::Progress { done, total, label } => {
                    self.offline_progress = if total > 0 {
                        (done as f32 / total as f32).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    self.offline_status = label;
                }
                OfflineEvent::Done { ok, message } => {
                    self.offline_busy = false;
                    self.offline_progress = if ok { 1.0 } else { 0.0 };
                    self.offline_status = message;
                    let inst = offline::installed_packs();
                    self.offline_checks.clear();
                    for id in inst {
                        self.offline_checks.insert(id, true);
                    }
                }
            }
        }
    }

    fn spawn_offline_apply(&mut self, to_dl: Vec<String>, to_rm: Vec<String>) {
        if self.offline_busy {
            return;
        }
        self.offline_busy = true;
        self.offline_progress = 0.0;
        self.offline_cancel = Arc::new(AtomicBool::new(false));
        let cancel = self.offline_cancel.clone();
        let tx = self.offline_tx.clone();
        let total_dl = to_dl.len();
        self.offline_status = if total_dl > 0 {
            t_fmt(
                "Downloading {name} ({i} of {n})…",
                &[
                    ("name", &to_dl[0]),
                    ("i", "1"),
                    ("n", &total_dl.to_string()),
                ],
            )
        } else {
            String::new()
        };

        std::thread::spawn(move || {
            for pid in to_rm {
                offline::remove_pack(&pid);
            }
            for (idx, pid) in to_dl.iter().enumerate() {
                if cancel.load(Ordering::Relaxed) {
                    let _ = tx.send(OfflineEvent::Done {
                        ok: false,
                        message: t("Cancel"),
                    });
                    return;
                }
                let display_name = if pid == offline::M2M {
                    "M2M-100".to_string()
                } else if let Some(o) = offline::opus(&pid) {
                    format!("Opus-MT {} → {}", o.from, o.to)
                } else {
                    pid.clone()
                };
                let label = t_fmt(
                    "Downloading {name} ({i} of {n})…",
                    &[
                        ("name", &display_name),
                        ("i", &(idx + 1).to_string()),
                        ("n", &total_dl.to_string()),
                    ],
                );
                let tx_p = tx.clone();
                let lbl_p = label.clone();
                let res = offline::download_pack(
                    pid,
                    move |done, total| {
                        let _ = tx_p.send(OfflineEvent::Progress {
                            done,
                            total,
                            label: lbl_p.clone(),
                        });
                    },
                    &cancel,
                );
                if let Err(err) = res {
                    let msg = if err == "cancelled" {
                        t("Cancel")
                    } else {
                        t_fmt("Download failed: {err}", &[("err", &err)])
                    };
                    let _ = tx.send(OfflineEvent::Done {
                        ok: false,
                        message: msg,
                    });
                    return;
                }
            }
            let _ = tx.send(OfflineEvent::Done {
                ok: true,
                message: String::new(),
            });
        });
    }

    fn draw_sub_viewports(&mut self, ctx: &egui::Context) {
        if self.guide.open {
            let title = t_fmt("Get a free {name} key", &[("name", &crate::key_guide::guide_name(&self.guide.service))]);
            let mut open = self.guide.open;
            let mut applied = None;
            let mut vb = egui::ViewportBuilder::default()
                .with_title(title)
                .with_inner_size([640.0, 720.0]);
            if let Some(ref icon) = self.app_icon {
                vb = vb.with_icon(icon.clone());
            }
            ctx.show_viewport_immediate(
                egui::ViewportId::from_hash_of("ld_key_guide"),
                vb,
                |vctx, _| {
                    if vctx.input(|i| i.viewport().close_requested()) {
                        open = false;
                    }
                    applied = self.guide.draw(vctx);
                },
            );
            if !self.guide.open || !open {
                self.guide.open = false;
            }
            if let Some((svc, key, region)) = applied {
                if crate::key_guide::is_ai(&svc) {
                    // for an AI service the guide gives the company in place of a region
                    let p = ld_translate::ai::slot_prefix(&svc);
                    self.cfg["translation"][format!("{p}vendor")] = Value::String(region);
                    self.cfg["translation"][format!("{p}model")] = Value::String(String::new());
                    self.cfg["translation"][format!("{p}api_key")] = Value::String(key);
                    self.spawn_key_test(&svc);
                } else if svc == "azure" {
                    self.cfg["translation"]["azure_key"] = Value::String(key);
                    self.cfg["translation"]["azure_region"] = Value::String(region);
                    self.spawn_key_test("azure");
                } else if svc == "google" {
                    self.cfg["translation"]["google_api_key"] = Value::String(key);
                    self.spawn_key_test("google");
                } else {
                    self.cfg["translation"]["deepl_api_key"] = Value::String(key);
                    self.spawn_key_test("deepl");
                }
            }
        }

        if self.recap.open {
            let mut open = self.recap.open;
            let mut vb = egui::ViewportBuilder::default()
                .with_title(t("Last game's phrases"))
                .with_inner_size([560.0, 620.0])
                .with_always_on_top();
            if let Some(pos) = crate::winpos::get("recap") {
                vb = vb.with_position(pos);
            }
            if let Some(ref icon) = self.app_icon {
                vb = vb.with_icon(icon.clone());
            }
            ctx.show_viewport_immediate(
                egui::ViewportId::from_hash_of("ld_recap"),
                vb,
                |vctx, _| {
                    if vctx.input(|i| i.viewport().close_requested()) {
                        open = false;
                    }
                    crate::winpos::track("recap", vctx);
                    self.recap.draw(vctx, &self.book);
                },
            );
            if !self.recap.open || !open {
                self.recap.open = false;
                self.refresh_known();
            }
        }

        if self.report.open {
            let mut open = self.report.open;
            let cfg_c = self.cfg.clone();
            let info = self.info_text.clone();
            let mut vb = egui::ViewportBuilder::default()
                .with_title(t("Report a problem"))
                .with_inner_size([540.0, 520.0]);
            if let Some(ref icon) = self.app_icon {
                vb = vb.with_icon(icon.clone());
            }
            ctx.show_viewport_immediate(
                egui::ViewportId::from_hash_of("ld_report"),
                vb,
                |vctx, _| {
                    if vctx.input(|i| i.viewport().close_requested()) {
                        open = false;
                    }
                    self.report.draw(vctx, &cfg_c, &info);
                },
            );
            if !self.report.open || !open {
                self.report.open = false;
            }
        }
    }


    fn draw_languages_tab(&mut self, ui: &mut egui::Ui) {
        ui.heading(t("Languages"));
        ui.add_space(6.0);

        // UI language selector
        let mut ui_lang = self.cfg["app"]["ui_language"]
            .as_str()
            .unwrap_or("auto")
            .to_string();
        let prev_ui = ui_lang.clone();
        let ui_label = if ui_lang == "auto" {
            t("Same as Windows")
        } else {
            UI_LANGUAGES
                .iter()
                .find(|(c, _)| *c == ui_lang)
                .map(|(_, n)| (*n).to_string())
                .unwrap_or_else(|| ui_lang.clone())
        };
        ui.horizontal(|ui| {
            ui.label(t("App language:"));
            egui::ComboBox::from_id_salt("ui_lang_combo")
                .selected_text(ui_label)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut ui_lang, "auto".to_string(), t("Same as Windows"));
                    for &(code, name) in UI_LANGUAGES {
                        ui.selectable_value(&mut ui_lang, code.to_string(), name);
                    }
                });
        });
        if ui_lang != prev_ui {
            self.cfg["app"]["ui_language"] = Value::String(ui_lang.clone());
            set_language(&ui_lang);
        }

        ui.add_space(6.0);
        // Target translation language
        let mut target = self.cfg["languages"]["target"]
            .as_str()
            .unwrap_or("en")
            .to_string();
        let tgt_label = target_name(&target).to_string();
        ui.horizontal(|ui| {
            ui.label(t("Translate chat into:"));
            egui::ComboBox::from_id_salt("target_lang_combo")
                .selected_text(t(&tgt_label))
                .show_ui(ui, |ui| {
                    for spec in TARGETS {
                        ui.selectable_value(&mut target, spec.code.to_string(), t(spec.name));
                    }
                });
        });
        self.cfg["languages"]["target"] = Value::String(target);
        ui.label(egui::RichText::new(t("Messages already in this language are shown as they are.")).small().weak());

        ui.add_space(10.0);
        ui.group(|ui| {
            ui.set_min_width(ui.available_width());
            ui.strong(t("Chat languages to read"));
            ui.add_space(4.0);
            let mut active: Vec<String> = self.cfg["languages"]["read"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_else(|| vec!["latin".to_string()]);

            for spec in READ {
                let mut checked = active.iter().any(|k| k == spec.key);
                let label = if spec.available {
                    t(spec.label)
                } else {
                    format!("{} {}", t(spec.label), t("(coming soon)"))
                };
                let note = match spec.key {
                    "korean" => Some("Keep chat timestamps on in League if you can: Korean chat is much harder to find without them."),
                    "cjk" => Some("Keep chat timestamps on in League if you can: Chinese and Japanese chat is much harder to find without them."),
                    _ => None,
                };
                let resp = ui
                    .horizontal(|ui| {
                        let resp = ui.add_enabled(spec.available, egui::Checkbox::new(&mut checked, label));
                        if let Some(n) = note {
                            ui.separator();
                            ui.label(egui::RichText::new(t(n)).small().weak());
                        }
                        resp
                    })
                    .inner;
                if resp.changed() {
                    if checked && !active.iter().any(|k| k == spec.key) {
                        active.push(spec.key.to_string());
                    } else if !checked && active.len() > 1 {
                        active.retain(|k| k != spec.key);
                    }
                }
            }
            if active.is_empty() {
                active.push("latin".to_string());
            }
            self.cfg["languages"]["read"] = Value::Array(active.into_iter().map(Value::String).collect());

            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(t_fmt(
                    "Each extra script adds a little reading work, so only tick what you see in your games. Chat timestamps in League ({path}) make chat lines easiest to find, but chat without them is read too. Cooldown timers work in every game client language; on a Korean, Japanese, Chinese or Russian client, tick that script too.",
                    &[("path", "Esc -> Interface -> Chat -> Show Timestamps")],
                ))
                .small()
                .weak(),
            );
        });

        if !best_before_others(&self.cfg) {
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(
                    egui::Color32::from_rgb(130, 190, 255),
                    best_tip(&best_translator(&self.cfg)),
                );
                if ui.link(t("Go to Translation settings")).clicked() {
                    self.tab = SettingsTab::Translation;
                }
            });
        }
    }

    fn draw_translation_tab(&mut self, ui: &mut egui::Ui) {
        ui.heading(t("Translation"));
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new(t("Online services translate much better than the offline one. Free plans: DeepL API Free gives a one-time 1,000,000 characters; Azure Translator F0 gives 2,000,000 characters every month."))
                .small()
                .weak(),
        );
        ui.add_space(8.0);

        // Online services order & keys
        ui.group(|ui| {
            ui.set_min_width(ui.available_width());
            ui.strong(t("Online services, tried from the top"));
            ui.label(
                egui::RichText::new(t("If the first service fails, runs out of free characters or leaves a message untranslated, the next one takes over. Untick a service to stop using it."))
                    .small()
                    .weak(),
            );
            ui.add_space(4.0);

            let mut active: Vec<String> = self.cfg["translation"]["backend"]
                .as_array()
                .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())
                .unwrap_or_else(|| vec!["google".into(), "azure".into(), "deepl".into(), "argos".into()]);
            // Ensure google / known items appear in order selector cleanly
            // an AI line that is set up or ticked stays shown
            for (i, slot) in ld_translate::ai::SLOTS.iter().enumerate().skip(1) {
                let p = ld_translate::ai::slot_prefix(slot);
                let used = active.iter().any(|x| x == slot)
                    || !self.cfg["translation"][format!("{p}api_key")].as_str().unwrap_or("").is_empty();
                if used {
                    self.ai_lines = self.ai_lines.max(i + 1);
                }
            }
            let mut all_known: Vec<&str> = vec!["azure", "deepl", "google"];
            all_known.extend(&ld_translate::ai::SLOTS[..self.ai_lines]);
            all_known.push("argos");
            let mut order: Vec<String> = active.clone();
            for k in all_known {
                if !order.iter().any(|x| x == k) {
                    order.push(k.to_string());
                }
            }

            let mut swap_req: Option<(usize, usize)> = None;
            // rows can be dragged by their handle: the row rects say where the pointer would drop it
            let mut row_rects: Vec<egui::Rect> = Vec::with_capacity(order.len());
            let mut drag_started: Option<usize> = None;
            for (i, svc) in order.iter().enumerate() {
                let mut enabled = active.iter().any(|x| x == svc);
                let label = match svc.as_str() {
                    "azure" => "Azure Translator".to_string(),
                    "deepl" => "DeepL".to_string(),
                    "google" => "Google Translate".to_string(),
                    // a set-up AI line says which company and model it uses
                    s if s.starts_with("ai") && ai_chosen(&self.cfg, s).is_some() => {
                        let what = ai_chosen(&self.cfg, s).unwrap_or_default();
                        if s == "ai" {
                            // "modelo de IA" is lowercase in the field labels: a row starts with a capital
                            let name = t("AI model");
                            let mut c = name.chars();
                            let name = c.next().map(|f| f.to_uppercase().chain(c).collect::<String>()).unwrap_or(name);
                            format!("{name}: {what}")
                        } else {
                            format!("{}: {what}", t_fmt("AI model {n}", &[("n", &s[2..])]))
                        }
                    }
                    "ai" => t("AI model (your own key)"),
                    "ai2" | "ai3" => t_fmt("AI model {n} (your own key)", &[("n", &svc[2..])]),
                    "argos" => t("Offline translator"),
                    other => other.to_string(),
                };
                let row = ui.horizontal(|ui| {
                    // three short lines, drawn (not a font glyph, which the app fonts may not have)
                    let (rect, handle) = ui.allocate_exact_size(egui::vec2(14.0, 16.0), egui::Sense::drag());
                    let col = if handle.hovered() || handle.dragged() {
                        ui.visuals().strong_text_color()
                    } else {
                        ui.visuals().weak_text_color()
                    };
                    for k in -1..=1 {
                        let y = rect.center().y + k as f32 * 4.0;
                        ui.painter().hline(rect.left() + 2.0..=rect.right() - 2.0, y, egui::Stroke::new(1.5_f32, col));
                    }
                    let handle = handle
                        .on_hover_cursor(egui::CursorIcon::Grab)
                        .on_hover_text(t("Drag to change the order"));
                    if handle.drag_started() {
                        drag_started = Some(i);
                    }
                    if handle.dragged() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                    }
                    if ui.checkbox(&mut enabled, label).changed() {
                        if enabled && svc.starts_with("ai") && !active.iter().any(|x| x == svc) {
                            // someone who sets up an AI model wants it to take the lines first; a second
                            // AI service goes right after the first
                            let at = active.iter().rposition(|x| x.starts_with("ai")).map_or(0, |i| i + 1);
                            active.insert(at, svc.clone());
                        } else if enabled && !active.iter().any(|x| x == svc) {
                            active.push(svc.clone());
                        } else if !enabled {
                            active.retain(|x| x != svc);
                        }
                    }
                    if *svc == best_translator(&self.cfg) {
                        let note = if svc == "deepl" {
                            t("recommended for Korean; free characters run out")
                        } else {
                            t("recommended: the most accurate translator in our tests")
                        };
                        ui.label(
                            egui::RichText::new(format!(
                                "({})",
                                note
                            ))
                            .small()
                            .weak(),
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add_enabled(i + 1 < order.len(), egui::Button::new(t("Move down"))).clicked() {
                            swap_req = Some((i, i + 1));
                        }
                        if ui.add_enabled(i > 0, egui::Button::new(t("Move up"))).clicked() {
                            swap_req = Some((i, i - 1));
                        }
                    });
                });
                row_rects.push(row.response.rect);
            }
            if drag_started.is_some() {
                self.drag_service = drag_started;
            }
            let mut move_req: Option<(usize, usize)> = None;
            if let Some(from) = self.drag_service {
                let pointer = ui.ctx().pointer_interact_pos();
                // the gap the row would drop into: before the first row whose middle is below the pointer
                let to = pointer.map(|p| row_rects.iter().take_while(|r| r.center().y < p.y).count());
                if let (Some(to), Some(first), Some(last)) = (to, row_rects.first(), row_rects.last()) {
                    let y = if to < row_rects.len() { row_rects[to].top() - 1.0 } else { last.bottom() + 1.0 };
                    let x = first.left()..=first.right();
                    ui.painter().hline(x, y, egui::Stroke::new(2.0_f32, ui.visuals().selection.bg_fill));
                    if ui.input(|i| i.pointer.any_released()) {
                        let to = if to > from { to - 1 } else { to };
                        if to != from {
                            move_req = Some((from, to));
                        }
                    }
                }
                if !ui.input(|i| i.pointer.any_down()) {
                    self.drag_service = None;
                }
            }
            if let Some((from, to)) = move_req {
                let svc = order.remove(from);
                order.insert(to, svc);
                active = order
                    .into_iter()
                    .filter(|s| active.iter().any(|x| x == s))
                    .collect();
            } else if let Some((a, b)) = swap_req {
                order.swap(a, b);
                active = order
                    .into_iter()
                    .filter(|s| active.iter().any(|x| x == s))
                    .collect();
            }
            // Google tested best of the translators: suggest it before Azure and DeepL (AI lines may stay first)
            let mut probe = self.cfg.clone();
            probe["translation"]["backend"] = Value::Array(active.iter().cloned().map(Value::String).collect());
            let best = best_translator(&self.cfg);
            if !best_before_others(&probe) {
                ui.add_space(4.0);
                let key_field = if best == "deepl" { "deepl_api_key" } else { "google_api_key" };
                let has_gkey = !self.cfg["translation"][key_field]
                    .as_str()
                    .unwrap_or("")
                    .trim()
                    .is_empty();
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(
                        egui::Color32::from_rgb(130, 190, 255),
                        best_tip(&best_translator(&self.cfg)),
                    );
                    if has_gkey {
                        let button = if best == "deepl" {
                            t("Put DeepL before Azure and Google")
                        } else {
                            t("Put Google before Azure and DeepL")
                        };
                        if ui.small_button(button).clicked() {
                            active.retain(|x| *x != best);
                            let at = active
                                .iter()
                                .position(|x| matches!(x.as_str(), "azure" | "deepl" | "google"))
                                .unwrap_or(active.len());
                            active.insert(at, best.to_string());
                        }
                    } else if best == "deepl" {
                        if ui.link(t("How to get a free DeepL key (1,000,000 characters once), step by step")).clicked() {
                            self.guide.open_for("deepl", "");
                        }
                    } else if ui
                        .link(t("How to get a free Google Cloud Translate key (500,000 characters every month), step by step"))
                        .clicked()
                    {
                        self.guide.open_for("google", "");
                    }
                });
            }
            self.cfg["translation"]["backend"] =
                Value::Array(active.into_iter().map(Value::String).collect());
        });

        ui.add_space(6.0);
        // Azure credentials
        ui.group(|ui| {
            ui.set_min_width(ui.available_width());
            ui.strong("Azure Translator");
            ui.horizontal(|ui| {
                ui.label(t("Key:"));
                let mut akey = self.cfg["translation"]["azure_key"].as_str().unwrap_or("").to_string();
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut akey)
                        .password(!self.show_azure_key)
                        .desired_width(240.0),
                );
                if resp.changed() {
                    self.cfg["translation"]["azure_key"] = Value::String(akey);
                }
                ui.checkbox(&mut self.show_azure_key, t("show"));
                if ui.add_enabled(!self.azure_testing, egui::Button::new(t("Test"))).clicked() {
                    self.spawn_key_test("azure");
                }
            });
            ui.horizontal(|ui| {
                ui.label(t("Region:"));
                let mut region = self.cfg["translation"]["azure_region"].as_str().unwrap_or("").to_string();
                egui::ComboBox::from_id_salt("settings_azure_region")
                    .selected_text(display_label(&region))
                    .width(240.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut region, String::new(), t("Global (no region)"));
                        for &(code, label) in REGIONS {
                            ui.selectable_value(&mut region, code.to_string(), format!("{label} ({code})"));
                        }
                    });
                self.cfg["translation"]["azure_region"] = Value::String(normalize_region(&region));
            });
            if !self.azure_test_msg.is_empty() {
                ui.add(egui::Label::new(&self.azure_test_msg).wrap());
            }
            ui.label(
                egui::RichText::new(t("Free key: Azure portal → create a Translator resource, pricing tier F0 → Keys and Endpoint."))
                    .small()
                    .weak(),
            );
            if ui.link(t("How to get a free Azure key (2,000,000 characters every month), step by step")).clicked() {
                let reg = self.cfg["translation"]["azure_region"].as_str().unwrap_or("").to_string();
                self.guide.open_for("azure", &reg);
            }
        });

        ui.add_space(6.0);
        // DeepL credentials
        ui.group(|ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.strong("DeepL");
                if best_translator(&self.cfg) == "deepl" {
                    ui.label(
                        egui::RichText::new(format!(
                            "— {}",
                            t("recommended for Korean: the most accurate in our tests, but its free characters run out (not monthly)")
                        ))
                        .small()
                        .weak(),
                    );
                }
            });
            ui.horizontal(|ui| {
                ui.label(t("API key:"));
                let mut dkey = self.cfg["translation"]["deepl_api_key"].as_str().unwrap_or("").to_string();
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut dkey)
                        .password(!self.show_deepl_key)
                        .desired_width(240.0),
                );
                if resp.changed() {
                    self.cfg["translation"]["deepl_api_key"] = Value::String(dkey);
                }
                ui.checkbox(&mut self.show_deepl_key, t("show"));
                if ui.add_enabled(!self.deepl_testing, egui::Button::new(t("Test"))).clicked() {
                    self.spawn_key_test("deepl");
                }
            });
            if !self.deepl_test_msg.is_empty() {
                ui.add(egui::Label::new(&self.deepl_test_msg).wrap());
            }
            ui.label(
                egui::RichText::new(t("Free key: deepl.com/pro-api → Developer plan (free). Free keys end in :fx."))
                    .small()
                    .weak(),
            );
            if ui.link(t("How to get a free DeepL key (1,000,000 characters once), step by step")).clicked() {
                self.guide.open_for("deepl", "");
            }
        });

        ui.add_space(6.0);
        // Google Cloud Translate credentials (explicitly requested in prompt)
        ui.group(|ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.strong("Google Cloud Translate");
                if best_translator(&self.cfg) == "google" {
                    ui.label(
                        egui::RichText::new(format!(
                            "— {}",
                            t("recommended: the most accurate translator in our tests")
                        ))
                        .small()
                        .weak(),
                    );
                }
            });
            ui.horizontal(|ui| {
                ui.label(t("API key:"));
                let mut gkey = self.cfg["translation"]["google_api_key"].as_str().unwrap_or("").to_string();
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut gkey)
                        .password(!self.show_google_key)
                        .desired_width(240.0),
                );
                if resp.changed() {
                    self.cfg["translation"]["google_api_key"] = Value::String(gkey);
                }
                ui.checkbox(&mut self.show_google_key, t("show"));
                if ui.add_enabled(!self.google_testing, egui::Button::new(t("Test"))).clicked() {
                    self.spawn_key_test("google");
                }
            });
            if !self.google_test_msg.is_empty() {
                ui.add(egui::Label::new(&self.google_test_msg).wrap());
            }
            ui.label(
                egui::RichText::new(t("Free tier: 500,000 characters every month (billing account required; charges apply above 500,000)."))
                    .small()
                    .weak(),
            );
            if ui.link(t("How to get a free Google Cloud Translate key (500,000 characters every month), step by step")).clicked() {
                self.guide.open_for("google", "");
            }
        });

        ui.add_space(6.0);
        // AI model with the user's own key, from a vendor they pick (up to three, each its own line in the list)
        ui.group(|ui| {
            ui.set_min_width(ui.available_width());
            ui.strong(t("AI model (your own key)"));
            ui.label(
                egui::RichText::new(t("Off unless you tick it in the list above. Each chat message is sent to the company you pick, under that company's terms: read them. The sender's name is not sent, but a name typed in a message is. Some cheap plans keep or train on what you send."))
                    .small()
                    .weak(),
            );
            for slot in 0..self.ai_lines {
                if slot > 0 {
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.strong(t_fmt("AI model {n} (your own key)", &[("n", &(slot + 1).to_string())]));
                        if slot + 1 == self.ai_lines && ui.small_button(t("Remove")).clicked() {
                            let name = ld_translate::ai::SLOTS[slot];
                            let p = ld_translate::ai::slot_prefix(name);
                            if let Some(tr) = self.cfg["translation"].as_object_mut() {
                                for k in ["vendor", "api_key", "model", "base_url"] {
                                    tr.remove(&format!("{p}{k}"));
                                }
                            }
                            if let Some(list) = self.cfg["translation"]["backend"].as_array_mut() {
                                list.retain(|v| v.as_str() != Some(name));
                            }
                            self.ai_test_msg[slot].clear();
                            self.ai_lines -= 1;
                        }
                    });
                    if slot >= self.ai_lines {
                        break;
                    }
                }
                self.ai_slot_ui(ui, slot);
            }
            if self.ai_lines < ld_translate::ai::SLOTS.len() {
                ui.add_space(2.0);
                if ui.button(t("+ Add another AI service")).clicked() {
                    self.ai_lines += 1;
                }
                ui.label(
                    egui::RichText::new(t("For when the first one fails or runs out, such as a free plan's daily limit. Tick it in the list above."))
                        .small()
                        .weak(),
                );
            }
            ui.add_space(2.0);
            let mut lex = self.cfg["translation"]["ai_lexicon"].as_bool().unwrap_or(AI_LEXICON_DEFAULT);
            if ui.checkbox(&mut lex, t("Fix game words with the app's dictionary before sending")).changed() {
                self.cfg["translation"]["ai_lexicon"] = Value::Bool(lex);
            }
            ui.label(
                egui::RichText::new(t("Better with slang and screen-reading mistakes, but slower than the services above: about a second per line with small models, more with large ones. When it fails or gives an answer that isn't a translation, the next service in the list takes over. The company bills your account."))
                    .small()
                    .weak(),
            );
        });

        ui.add_space(6.0);
        // Offline packs section
        ui.group(|ui| {
            ui.set_min_width(ui.available_width());
            // folded away: with free online services it is rarely needed (open while a download runs)
            let header = egui::CollapsingHeader::new(egui::RichText::new(t("Offline translator")).strong())
                .default_open(false)
                .open(if self.offline_busy { Some(true) } else { None });
            header.show(ui, |ui| {
            ui.label(egui::RichText::new(t("Only needed to translate without internet; free online services translate better.")).small().weak());
            if !offline::libraries_ok() {
                ui.label(egui::RichText::new(t("Not available in this version.")).weak());
            } else {
                let installed = offline::installed_packs();
                ui.label(t_fmt("Installed packs: {n}", &[("n", &installed.len().to_string())]));
                ui.label(egui::RichText::new(t("The all-language model translates any chat language straight into the language chosen above. Packs for single languages are a little better for some. Tick what you want, then press Apply.")).small().weak());

                let m2m_installed = installed.contains(offline::M2M);
                let mut m2m_label = format!("{} ({} MB)", t("All languages, direct (M2M-100)"), offline::M2M_MB);
                if m2m_installed {
                    m2m_label.push_str(&format!(" — {}", t("installed")));
                }
                ui.add_enabled_ui(!self.offline_busy, |ui| {
                    let m2m_checked = self.offline_checks.entry(offline::M2M.to_string()).or_insert(false);
                    ui.checkbox(m2m_checked, m2m_label);
                });
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(t("recommended: covers Korean and every language without its own pack"))
                            .small()
                            .weak(),
                    )
                    .wrap(),
                );

                // direct translators, one language pair each (Opus-MT): used first for their pair
                ui.add_space(4.0);
                ui.label(t("Single-language packs (used first for their language):"));
                ui.add_enabled_ui(!self.offline_busy, |ui| {
                    egui::Grid::new("opus_packs").num_columns(2).show(ui, |ui| {
                        for (i, o) in offline::OPUS.iter().enumerate() {
                            let mut label = format!(
                                "{} ({} MB)",
                                t_fmt("{from} → English", &[("from", &t(lang_name(o.from)))]),
                                o.mb
                            );
                            if installed.contains(o.id) {
                                label.push_str(&format!(" — {}", t("installed")));
                            }
                            let checked = self.offline_checks.entry(o.id.to_string()).or_insert(false);
                            ui.checkbox(checked, label);
                            if i % 2 == 1 {
                                ui.end_row();
                            }
                        }
                    });
                });

                let mut to_dl: Vec<String> = Vec::new();
                let mut to_rm: Vec<String> = Vec::new();
                for pid in std::iter::once(offline::M2M).chain(offline::OPUS.iter().map(|o| o.id)) {
                    let want = self.offline_checks.get(pid).copied().unwrap_or(false);
                    let have = installed.contains(pid);
                    if want && !have {
                        to_dl.push(pid.to_string());
                    } else if !want && have && offline::is_ours(pid) {
                        to_rm.push(pid.to_string());
                    }
                }
                let dl_mb: u32 = to_dl.iter().map(|p| offline::size_mb(p)).sum();

                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let has_changes = !to_dl.is_empty() || !to_rm.is_empty();
                    if ui
                        .add_enabled(!self.offline_busy && has_changes, egui::Button::new(t("Apply…")))
                        .clicked()
                    {
                        if to_dl.is_empty() {
                            self.spawn_offline_apply(to_dl.clone(), to_rm.clone());
                        } else {
                            self.offline_pending_dl = to_dl.clone();
                            self.offline_pending_rm = to_rm.clone();
                            self.offline_pending_mb = dl_mb;
                            self.offline_confirm = true;
                        }
                    }
                    if dl_mb > 0 {
                        ui.label(
                            egui::RichText::new(t_fmt("{mb} MB to download", &[("mb", &dl_mb.to_string())]))
                                .small()
                                .weak(),
                        );
                    }
                    if !to_rm.is_empty() {
                        ui.label(
                            egui::RichText::new(t_fmt("{n} to remove", &[("n", &to_rm.len().to_string())]))
                                .small()
                                .weak(),
                        );
                    }
                });

                if self.offline_busy {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::ProgressBar::new(self.offline_progress)
                                .desired_width(240.0)
                                .show_percentage(),
                        );
                        if ui.button(t("Cancel")).clicked() {
                            self.offline_cancel.store(true, Ordering::Relaxed);
                        }
                    });
                }
                if !self.offline_status.is_empty() {
                    ui.label(egui::RichText::new(&self.offline_status).small());
                }
            }
            });
        });

        ui.add_space(6.0);
        // Extras
        ui.group(|ui| {
            ui.set_min_width(ui.available_width());
            ui.strong(t("Extras"));
            bool_checkbox(ui, &mut self.cfg["translation"]["show_original"], t("Show the original message under each translation"));
            bool_checkbox(ui, &mut self.cfg["translation"]["lobby_chat"], t("Translate the client's chat too (champ select, party and post-game lobby)"));
            bool_checkbox(ui, &mut self.cfg["translation"]["tone_badges"], t("Show a badge for what each message is for: Shotcall, Question or Flame"));
            bool_checkbox(ui, &mut self.cfg["translation"]["tilt_radar"], t("Mark players whose messages keep getting angrier as Tilted"));
            bool_checkbox(ui, &mut self.cfg["translation"]["phrase_recap"], t("After each game, show the words and phrases to learn from its chat"));
            self.draw_summary_option(ui);
        });
    }

    fn draw_overlay_tab(&mut self, ui: &mut egui::Ui) {
        ui.heading(t("Overlay"));
        ui.add_space(6.0);

        let mut auto_pos = self.cfg["overlay"]["auto_position"].as_bool().unwrap_or(true);
        let mut auto_side = self.cfg["overlay"]["auto_side"]
            .as_str()
            .unwrap_or("above")
            .to_string();
        let mut mode = if !auto_pos {
            "manual"
        } else if auto_side == "below" {
            "below"
        } else {
            "above"
        };
        ui.horizontal(|ui| {
            ui.label(t("Overlay position:"));
            ui.radio_value(&mut mode, "above", t("Above the game's chat box (automatic)"));
            ui.radio_value(&mut mode, "below", t("Under the game's chat box (automatic)"));
            ui.radio_value(&mut mode, "manual", t("Where I drag it"));
        });
        match mode {
            "manual" => auto_pos = false,
            "below" => {
                auto_pos = true;
                auto_side = "below".to_string();
            }
            _ => {
                auto_pos = true;
                auto_side = "above".to_string();
            }
        }
        self.cfg["overlay"]["auto_position"] = Value::Bool(auto_pos);
        self.cfg["overlay"]["auto_side"] = Value::String(auto_side);

        ui.add_space(6.0);
        egui::Grid::new("overlay_grid").num_columns(2).show(ui, |ui| {
            ui.label(t("Text size:"));
            let mut fs = self.cfg["overlay"]["font_size"].as_i64().unwrap_or(13).clamp(8, 28) as i32;
            ui.add(egui::Slider::new(&mut fs, 8..=28).suffix(" px"));
            self.cfg["overlay"]["font_size"] = json!(fs);
            ui.end_row();

            ui.label(t("Messages shown:"));
            let mut ml = self.cfg["overlay"]["max_lines"].as_i64().unwrap_or(8).clamp(1, 20) as i32;
            ui.add(egui::Slider::new(&mut ml, 1..=20).suffix(format!(" {}", t("lines"))));
            self.cfg["overlay"]["max_lines"] = json!(ml);
            ui.end_row();

            ui.label(t("Width:"));
            let mut w = self.cfg["overlay"]["width"].as_i64().unwrap_or(520).clamp(240, 1000) as i32;
            ui.add(egui::Slider::new(&mut w, 240..=1000).suffix(" px"));
            self.cfg["overlay"]["width"] = json!(w);
            ui.end_row();

            ui.label(t("Background darkness:"));
            let mut op = (self.cfg["overlay"]["opacity"].as_f64().unwrap_or(0.45) * 100.0).round() as i32;
            ui.add(egui::Slider::new(&mut op, 5..=95).suffix("%"));
            self.cfg["overlay"]["opacity"] = json!((op as f64) / 100.0);
            ui.end_row();

            ui.label(t("Messages disappear after:"));
            let mut ls = self.cfg["overlay"]["line_seconds"].as_i64().unwrap_or(25).clamp(0, 120) as i32;
            ui.horizontal(|ui| {
                ui.add(egui::Slider::new(&mut ls, 0..=120).suffix(" s"));
                if ls == 0 {
                    ui.label(egui::RichText::new(t("never (newer messages push old ones out)")).small().weak());
                }
            });
            self.cfg["overlay"]["line_seconds"] = json!(ls);
            ui.end_row();
        });

        ui.add_space(6.0);
        bool_checkbox(ui, &mut self.cfg["overlay"]["only_in_game"], t("Only show the overlay while a game is open"));
        bool_checkbox(ui, &mut self.cfg["overlay"]["clear_after_game"], t("Clear all messages when the game ends"));
        bool_checkbox(ui, &mut self.cfg["overlay"]["hide_from_capture"], t("Hide the overlay from screenshots and recordings"));

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let mv_lbl = if self.move_mode_active {
                t("Moving: drag the overlay, then press the move hotkey (or this button) again to lock it.")
            } else {
                t("Move the overlay…")
            };
            if ui.button(mv_lbl).clicked() {
                let _ = self.action_tx.send(UiAction::ToggleMoveMode);
            }
            if ui.button(t("Mark the chat box by hand…")).clicked() {
                let _ = self.action_tx.send(UiAction::MarkChat);
            }
            if ui.button(t("Find the chat box again")).clicked() {
                let _ = self.action_tx.send(UiAction::Recalibrate);
            }
        });
    }

    fn draw_timers_tab(&mut self, ui: &mut egui::Ui) {
        ui.heading(t("Timers"));
        ui.add_space(4.0);
        bool_checkbox(ui, &mut self.cfg["timers"]["enabled"], t("Show enemy cooldown timers"));
        ui.label(
            egui::RichText::new(t("When a teammate pings an enemy summoner spell or ultimate (\"Ahri used Flash\"), the time it is up again appears in the game time. Uses base cooldowns (no ability haste). Works in every game client language."))
                .small()
                .weak(),
        );
        ui.add_space(6.0);
        bool_checkbox(ui, &mut self.cfg["timers"]["under_clock"], t("Show timers in their own box under the game clock"));
        ui.label(
            egui::RichText::new(t("The clock is found once per game (from screen pixels, at any resolution). Turn this off to show the timers above the chat instead."))
                .small()
                .weak(),
        );
        ui.add_space(6.0);
        bool_checkbox(ui, &mut self.cfg["timers"]["scoreboard_levels"], t("Read enemy levels from the Tab scoreboard (for ultimate cooldowns)"));
        ui.label(
            egui::RichText::new(t("While you hold Tab, the app reads the enemies' levels so ultimate timers use the right rank. Only the middle of the game window is read."))
                .small()
                .weak(),
        );

        ui.add_space(10.0);
        ui.group(|ui| {
            ui.set_min_width(ui.available_width());
            ui.strong(t("Tracked spells"));
            let current_val = self.cfg["timers"]["spells"].clone();
            // "Custom list" stays picked while its spells happen to match a preset (it is remembered for this window)
            let custom_id = egui::Id::new("timers_spells_custom");
            let picked_custom = ui.data(|d| d.get_temp::<bool>(custom_id)).unwrap_or(false);
            let names: Vec<&str> = current_val.as_array().map(|a| a.iter().filter_map(|v| v.as_str()).collect()).unwrap_or_default();
            let mut mode = match &current_val {
                Value::String(s) if s == "all" => "all",
                Value::Array(_) if picked_custom => "custom",
                Value::Array(_) if names == ["Flash", "R"] => "flash_r",
                Value::Array(_) if names == ["Flash"] => "flash_only",
                Value::Array(_) => "custom",
                _ => "all",
            };
            ui.horizontal(|ui| {
                ui.radio_value(&mut mode, "all", t("All summoner spells and ultimates"));
                ui.radio_value(&mut mode, "flash_r", t("Flash and ultimates only"));
                ui.radio_value(&mut mode, "flash_only", t("Flash only"));
                ui.radio_value(&mut mode, "custom", t("Custom list"));
            });
            ui.data_mut(|d| d.insert_temp(custom_id, mode == "custom"));
            match mode {
                "all" => self.cfg["timers"]["spells"] = Value::String("all".to_string()),
                "flash_r" => {
                    self.cfg["timers"]["spells"] = json!(["Flash", "R"]);
                }
                "flash_only" => {
                    self.cfg["timers"]["spells"] = json!(["Flash"]);
                }
                _ => {
                    let mut list: Vec<String> = self.cfg["timers"]["spells"]
                        .as_array()
                        .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())
                        .unwrap_or_else(|| vec!["Flash".into(), "R".into()]);
                    let candidates = ["Flash", "Teleport", "Ignite", "Exhaust", "Heal", "Barrier", "Ghost", "Cleanse", "Smite", "R"];
                    ui.horizontal_wrapped(|ui| {
                        for sp in candidates {
                            let mut has = list.iter().any(|x| x == sp);
                            if ui.checkbox(&mut has, sp).changed() {
                                if has && !list.iter().any(|x| x == sp) {
                                    list.push(sp.to_string());
                                } else if !has {
                                    list.retain(|x| x != sp);
                                }
                            }
                        }
                    });
                    self.cfg["timers"]["spells"] = Value::Array(list.into_iter().map(Value::String).collect());
                }
            }
        });

        ui.add_space(8.0);
        ui.group(|ui| {
            ui.set_min_width(ui.available_width());
            ui.strong(t("Cooldown overrides (seconds)"));
            let mut ov_map: Map<String, Value> = self.cfg["timers"]["overrides"]
                .as_object()
                .cloned()
                .unwrap_or_default();
            let mut to_remove = None;
            let keys: Vec<String> = ov_map.keys().cloned().collect();
            for k in keys {
                let mut val = ov_map[&k].as_f64().unwrap_or(300.0);
                ui.horizontal(|ui| {
                    ui.label(&k);
                    if ui.add(egui::DragValue::new(&mut val).range(1.0..=1000.0).suffix(" s")).changed() {
                        ov_map.insert(k.clone(), json!(val));
                    }
                    if ui.small_button("×").clicked() {
                        to_remove = Some(k.clone());
                    }
                });
            }
            if let Some(k) = to_remove {
                ov_map.remove(&k);
            }
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.new_ov_key).hint_text(t("Spell (e.g. Flash or Ahri R)")).desired_width(180.0));
                ui.add(egui::TextEdit::singleline(&mut self.new_ov_secs).desired_width(70.0));
                if ui.button(t("Add override")).clicked() {
                    let k = self.new_ov_key.trim().to_string();
                    if let Ok(s) = self.new_ov_secs.trim().parse::<f64>() {
                        if !k.is_empty() && s > 0.0 {
                            ov_map.insert(k, json!(s));
                            self.new_ov_key.clear();
                        }
                    }
                }
            });
            self.cfg["timers"]["overrides"] = Value::Object(ov_map);
        });
    }

    fn draw_hotkeys_tab(&mut self, ui: &mut egui::Ui) {
        ui.heading(t("Hotkeys"));
        ui.add_space(4.0);
        ui.label(egui::RichText::new(t("Click a box and press the new key combination. Use Ctrl/Alt/Shift plus a key that League doesn't use.")).small().weak());
        ui_rich_html(ui, &t("<b>Hotkeys don't work while League is the active window</b>: the game keeps the keyboard to itself. Alt+Tab out of the game first (or use the tray icon)."));
        ui.add_space(8.0);

        // Capture key event if listening
        if let Some(ref action_key) = self.listening_hotkey.clone() {
            if let Some(combo) = capture_key_combo(ui.ctx()) {
                if combo == "__CANCEL__" {
                    self.listening_hotkey = None;
                } else {
                    self.cfg["hotkeys"][action_key] = Value::String(combo);
                    self.listening_hotkey = None;
                    self.hotkey_error = self.validate_hotkeys().unwrap_or_default();
                }
            }
        }

        let rows = [
            ("toggle_overlay", t("Show / hide the overlay")),
            ("pause", t("Pause / resume reading chat")),
            ("move_mode", t("Move the overlay (press again to lock)")),
            ("recalibrate", t("Mark the chat box by hand")),
            ("quit", t("Quit the app")),
        ];

        egui::Grid::new("hotkeys_grid").num_columns(3).show(ui, |ui| {
            for (k, label) in rows {
                ui.label(label);
                let val = self.cfg["hotkeys"][k].as_str().unwrap_or("").to_string();
                let is_listening = self.listening_hotkey.as_deref() == Some(k);
                let btn_text = if is_listening {
                    t("Press keys… (Esc = cancel)")
                } else if val.is_empty() {
                    t("(none)")
                } else {
                    val.clone()
                };
                if ui.add_sized([180.0, 24.0], egui::Button::new(btn_text)).clicked() {
                    self.listening_hotkey = Some(k.to_string());
                }
                if ui.small_button(t("Clear")).clicked() {
                    self.cfg["hotkeys"][k] = Value::String(String::new());
                    if is_listening {
                        self.listening_hotkey = None;
                    }
                    self.hotkey_error = self.validate_hotkeys().unwrap_or_default();
                }
                ui.end_row();
            }
        });

        if !self.hotkey_error.is_empty() {
            ui.add_space(6.0);
            ui.colored_label(egui::Color32::from_rgb(220, 90, 90), &self.hotkey_error);
        }
    }

    fn draw_performance_tab(&mut self, ui: &mut egui::Ui) {
        ui.heading(t("Performance"));
        ui.add_space(6.0);
        ui.label(
            egui::RichText::new(t("The app runs at low priority on at most 4 CPU cores so the game always comes first. Lower these only if you notice slowdowns."))
                .small()
                .weak(),
        );
        ui.add_space(8.0);

        egui::Grid::new("perf_grid").num_columns(2).show(ui, |ui| {
            ui.label(t("Chat checks:"));
            let mut fps_choice = match self.cfg["capture"]["fps"].as_f64() {
                None => "auto",
                Some(v) if (v - 0.5).abs() < 0.1 => "0.5",
                Some(v) if (v - 1.0).abs() < 0.1 => "1",
                Some(_) => "2",
            };
            let auto_lbl = t("Automatic (as often as this PC reads quickly: 2 per second down to 1 every 2 seconds)");
            let fps_lbl = match fps_choice {
                "auto" => auto_lbl.clone(),
                "0.5" => t("1 every 2 seconds (lightest)"),
                "1" => t("1 per second (lighter)"),
                _ => t("2 per second (faster to show messages)"),
            };
            egui::ComboBox::from_id_salt("fps_combo")
                .selected_text(fps_lbl)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut fps_choice, "auto", auto_lbl);
                    ui.selectable_value(&mut fps_choice, "2", t("2 per second (faster to show messages)"));
                    ui.selectable_value(&mut fps_choice, "1", t("1 per second (lighter)"));
                    ui.selectable_value(&mut fps_choice, "0.5", t("1 every 2 seconds (lightest)"));
                });
            self.cfg["capture"]["fps"] = match fps_choice {
                "auto" => json!("auto"),
                "0.5" => json!(0.5),
                "1" => json!(1),
                _ => json!(2),
            };
            ui.end_row();

            ui.label(t("Reading uses:"));
            ui.vertical(|ui| {
                let mut auto = !self.cfg["capture"]["ocr_threads"].is_u64();
                ui.checkbox(
                    &mut auto,
                    t_fmt("Automatic: {n} on this PC (1 on PCs with 4 or fewer cores, otherwise 2)", &[(
                        "n",
                        &ld_vision::ocr::auto_threads().to_string(),
                    )]),
                );
                let mut threads = ld_vision::ocr::configured_threads(self.cfg["capture"]["ocr_threads"].as_u64()) as i32;
                ui.add_enabled(!auto, egui::Slider::new(&mut threads, 1..=8).suffix(format!(" {}", t("threads"))));
                self.cfg["capture"]["ocr_threads"] = if auto { json!("auto") } else { json!(threads) };
            });
            ui.end_row();

            ui.label(t("Look for a moved chat box:"));
            ui.vertical(|ui| {
                let mut secs = self.cfg["capture"]["chat_search_secs"].as_u64().unwrap_or(45);
                let lbl = |s: u64| match s {
                    90 => t("After 90 seconds of quiet chat (lighter)"),
                    180 => t("After 3 minutes of quiet chat (lightest)"),
                    _ => t("After 45 seconds of quiet chat"),
                };
                egui::ComboBox::from_id_salt("chat_search_combo").selected_text(lbl(secs)).show_ui(ui, |ui| {
                    for s in [45, 90, 180] {
                        ui.selectable_value(&mut secs, s, lbl(s));
                    }
                });
                self.cfg["capture"]["chat_search_secs"] = json!(secs);
                ui.label(
                    egui::RichText::new(t(
                        "On slower computers, searching less often saves work. If you move the chat box during a game, it is found again a little later.",
                    ))
                    .weak()
                    .small(),
                );
            });
            ui.end_row();

            ui.label(t("Capture monitor:"));
            let mut mon = self.cfg["capture"]["monitor"].as_u64().unwrap_or(1) as usize;
            let mon_desc = self
                .monitors
                .get(mon.saturating_sub(1))
                .map(|m| format!("{} ({}x{})", t_fmt("Monitor {n}", &[("n", &mon.to_string())]), m.width, m.height))
                .unwrap_or_else(|| t_fmt("Monitor {n}", &[("n", &mon.to_string())]));
            egui::ComboBox::from_id_salt("monitor_combo")
                .selected_text(mon_desc)
                .show_ui(ui, |ui| {
                    for idx in 1..=self.monitors.len().max(1) {
                        let lbl = self
                            .monitors
                            .get(idx - 1)
                            .map(|m| format!("{} ({}x{})", t_fmt("Monitor {n}", &[("n", &idx.to_string())]), m.width, m.height))
                            .unwrap_or_else(|| t_fmt("Monitor {n}", &[("n", &idx.to_string())]));
                        ui.selectable_value(&mut mon, idx, lbl);
                    }
                });
            self.cfg["capture"]["monitor"] = json!(mon);
            ui.end_row();
        });

        ui.add_space(6.0);
        bool_checkbox(ui, &mut self.cfg["debug_log"], t("Write debug log file (debug.log)"));
        bool_checkbox(ui, &mut self.cfg["chat_pictures"], t("Save chat pictures for bug reports"));
        ui.label(
            egui::RichText::new(t("Keeps pictures of the chat box and of this app's overlay (the last 40 of each, a few MB), so a bug report shows what was on screen next to what the app read and showed. They stay on this PC unless you send a report."))
                .small()
                .weak(),
        );
    }

    /// After each game, a short summary of its chat by one of the AI services (the player picks which).
    fn draw_summary_option(&mut self, ui: &mut egui::Ui) {
        bool_checkbox(ui, &mut self.cfg["translation"]["chat_summary"], t("After each game, summarize its chat with an AI service"));
        if !self.cfg["translation"]["chat_summary"].as_bool().unwrap_or(false) {
            return;
        }
        let ready: Vec<(&str, String)> = ld_translate::ai::SLOTS
            .iter()
            .filter_map(|s| ai_chosen(&self.cfg, s).map(|what| (*s, what)))
            .collect();
        ui.indent("chat_summary_ai", |ui| {
            if ready.is_empty() {
                ui.label(egui::RichText::new(t("Set up an AI model in Translation services first: the summary uses it.")).small().weak());
                return;
            }
            let chosen = self.cfg["translation"]["summary_ai"].as_str().unwrap_or("").to_string();
            // a choice that is no longer set up falls back to the first one that is (as the engine does)
            let shown = ready.iter().find(|(s, _)| *s == chosen).unwrap_or(&ready[0]);
            ui.horizontal(|ui| {
                ui.label(t("Summary written by:"));
                egui::ComboBox::from_id_salt("summary_ai_pick").selected_text(shown.1.clone()).show_ui(ui, |ui| {
                    for (slot, what) in &ready {
                        if ui.selectable_label(*slot == shown.0, what).clicked() {
                            self.cfg["translation"]["summary_ai"] = Value::String(slot.to_string());
                        }
                    }
                });
            });
            ui.label(egui::RichText::new(t("The game's chat, with each player's name and champion, is sent to this service once, when the game ends. It counts toward that service's usage.")).small().weak());
        });
    }

    fn draw_recap_tab(&mut self, ui: &mut egui::Ui) {
        ui.heading(t("Recap"));
        ui.add_space(6.0);
        bool_checkbox(ui, &mut self.cfg["translation"]["phrase_recap"], t("After each game, show the words and phrases to learn from its chat"));
        self.draw_summary_option(ui);
        if ui.button(t("Last game's phrases")).clicked() {
            let _ = self.action_tx.send(UiAction::OpenRecap);
        }

        ui.add_space(10.0);
        ui.group(|ui| {
            ui.set_min_width(ui.available_width());
            ui.strong(t("Words and phrases you know"));
            ui.label(egui::RichText::new(t("They don't come up in recaps. Pick one and press \"Show it again\" to learn it again.")).small().weak());
            ui.add_space(6.0);
            if self.known_cache.is_empty() {
                ui.label(egui::RichText::new("—").weak());
            } else {
                let mut unmark = None;
                egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                    for (k, term) in &self.known_cache {
                        ui.horizontal(|ui| {
                            ui.label(term);
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.small_button(t("Show it again")).clicked() {
                                    unmark = Some(k.clone());
                                }
                            });
                        });
                    }
                });
                if let Some(k) = unmark {
                    self.book.set_known(&k, false);
                    self.refresh_known();
                }
            }
        });

        ui.add_space(10.0);
        ui.group(|ui| {
            ui.set_min_width(ui.available_width());
            let ignored = self.book.ignored_langs();
            ui.horizontal_wrapped(|ui| {
                ui.strong(t("Don't include a language:"));
                egui::ComboBox::from_id_salt("settings_recap_exclude_lang")
                    .selected_text(t("Choose a language…"))
                    .show_ui(ui, |ui| {
                        for (code, name) in recap_lang_options() {
                            if ignored.iter().any(|x| x == code) {
                                continue;
                            }
                            if ui.selectable_label(false, t(name)).clicked() {
                                self.book.set_lang_ignored(code, true);
                            }
                        }
                    });
                for code in &ignored {
                    if ui
                        .small_button(format!("{} ×", recap_lang_label(code)))
                        .clicked()
                    {
                        self.book.set_lang_ignored(code, false);
                    }
                }
            });
        });
    }
}

impl eframe::App for SettingsApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !self.fonts_installed {
            install_fonts(ctx);
            self.fonts_installed = true;
        }
        self.autosave(ctx);

        if let Some(mut tick) = self.on_tick.take() {
            tick(ctx, self);
            self.on_tick = Some(tick);
        }

        crate::winpos::track("settings", ctx);
        self.drain_key_tests();
        self.drain_offline();
        ctx.request_repaint_after(std::time::Duration::from_millis(200));

        // Handle close confirmation if dirty
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close_now {
            if self.is_dirty() {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.confirm_quit = true;
            } else {
                let _ = self.action_tx.send(UiAction::Quit);
            }
        }

        self.draw_sub_viewports(ctx);

        // Minimized: the loop above still feeds the overlay, but there is nothing to lay out or draw here
        if ctx.input(|i| i.viewport().minimized.unwrap_or(false)) {
            return;
        }

        if self.offline_confirm {
            egui::Window::new(t("Download offline language packs?"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.set_max_width(420.0);
                    ui.label(t_fmt(
                        "This downloads about {mb} MB of free translation models (Helsinki-NLP's Opus-MT and Meta's M2M-100, from huggingface.co) and keeps them in your user folder.\n\nThey only help when the online services are down or out of characters, and translate worse than they do. The app keeps working while they download.\n\nDownload now?",
                        &[("mb", &self.offline_pending_mb.to_string())],
                    ));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button(t("Apply…")).clicked() {
                            self.offline_confirm = false;
                            let dl = std::mem::take(&mut self.offline_pending_dl);
                            let rm = std::mem::take(&mut self.offline_pending_rm);
                            self.spawn_offline_apply(dl, rm);
                        }
                        if ui.button(t("Cancel")).clicked() {
                            self.offline_confirm = false;
                        }
                    });
                });
        }

        if self.confirm_quit {
            egui::Window::new(t("Quit"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label(t("Save your changes before quitting?"));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button(t("Save")).clicked() && self.save_config() {
                            self.confirm_quit = false;
                            self.allow_close_now = true;
                            let _ = self.action_tx.send(UiAction::Quit);
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        if ui.button(t("Quit")).clicked() {
                            self.confirm_quit = false;
                            self.allow_close_now = true;
                            let _ = self.action_tx.send(UiAction::Quit);
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        if ui.button(t("Cancel")).clicked() {
                            self.confirm_quit = false;
                        }
                    });
                });
        }

        egui::TopBottomPanel::bottom("settings_footer").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(t("Minimise this window while you play. Closing it quits the app and removes the overlay. The tray icon (bottom right) brings it back."))
                        .small()
                        .weak(),
                );
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.button(t("Report a problem…")).clicked() {
                    self.report.open_fresh();
                }
                ui.label(egui::RichText::new(t_fmt("Status: {s}", &[("s", &self.status_text)])).small().weak());

                if let Some(until) = self.saved_flash_until {
                    if Instant::now() < until {
                        ui.colored_label(egui::Color32::from_rgb(80, 200, 120), t("Saved ✔"));
                    } else {
                        self.saved_flash_until = None;
                    }
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(t("Quit (closes the overlay)")).clicked() {
                        if self.is_dirty() {
                            self.confirm_quit = true;
                        } else {
                            self.allow_close_now = true;
                            let _ = self.action_tx.send(UiAction::Quit);
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    }
                });
            });
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new(t_fmt("Current version: {version}", &[("version", ld_core::version::VERSION)]))
                            .small()
                            .weak(),
                    );
                });
            });
            ui.add_space(4.0);
        });

        egui::TopBottomPanel::top("settings_tabs").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                let tabs = [
                    (SettingsTab::Languages, t("Languages")),
                    (SettingsTab::Translation, t("Translation")),
                    (SettingsTab::Overlay, t("Overlay")),
                    (SettingsTab::Timers, t("Timers")),
                    (SettingsTab::Hotkeys, t("Hotkeys")),
                    (SettingsTab::Performance, t("Performance")),
                    (SettingsTab::Recap, t("Recap")),
                ];
                for (tab, label) in tabs {
                    ui.selectable_value(&mut self.tab, tab, label);
                }
            });
            ui.add_space(2.0);
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            if !self.cfg["app"]["setup_done"].as_bool().unwrap_or(false) {
                ui.group(|ui| {
                    ui.set_min_width(ui.available_width());
                    let welcome = t_fmt(
                        "<b>Welcome!</b> This app reads League of Legends chat from your screen, translates it, and shows enemy cooldown timers from pings. It only looks at screen pixels: nothing touches the game. Run League in <b>windowed</b> or <b>borderless</b> mode (not full screen). Turning on <b>chat timestamps</b> (in game: {path}) helps the app find the chat, but is not required.<br><br>Pick your language and add a free translation key. Changes save by themselves. You can come back here from the tray icon at any time.",
                        &[("path", "Esc -> Interface -> Chat -> Show Timestamps")],
                    );
                    ui_rich_html(ui, &welcome);
                });
                ui.add_space(6.0);
            }

            egui::ScrollArea::vertical().show(ui, |ui| match self.tab {
                SettingsTab::Languages => self.draw_languages_tab(ui),
                SettingsTab::Translation => self.draw_translation_tab(ui),
                SettingsTab::Overlay => self.draw_overlay_tab(ui),
                SettingsTab::Timers => self.draw_timers_tab(ui),
                SettingsTab::Hotkeys => self.draw_hotkeys_tab(ui),
                SettingsTab::Performance => self.draw_performance_tab(ui),
                SettingsTab::Recap => self.draw_recap_tab(ui),
            });
        });

        let _ = MASTERED;
    }
}

fn bool_checkbox(ui: &mut egui::Ui, slot: &mut Value, label: String) {
    let mut b = slot.as_bool().unwrap_or(false);
    if ui.checkbox(&mut b, label).changed() {
        *slot = Value::Bool(b);
    }
}

fn ui_rich_html(ui: &mut egui::Ui, text: &str) {
    for para in text.split("<br><br>") {
        let mut job = egui::text::LayoutJob::default();
        let mut rest = para;
        let fmt_norm = egui::TextFormat::default();
        let mut fmt_bold = egui::TextFormat::default();
        fmt_bold.font_id = egui::FontId::proportional(13.5);
        // Stronger bright foreground for bold segments
        fmt_bold.color = ui.visuals().strong_text_color();

        while let Some(start) = rest.find("<b>") {
            let (before, after_open) = rest.split_at(start);
            if !before.is_empty() {
                job.append(&before.replace("<br>", "\n"), 0.0, fmt_norm.clone());
            }
            let after_tag = &after_open[3..];
            if let Some(end) = after_tag.find("</b>") {
                let (bold_txt, tail) = after_tag.split_at(end);
                job.append(&bold_txt.replace("<br>", "\n"), 0.0, fmt_bold.clone());
                rest = &tail[4..];
            } else {
                rest = after_tag;
                break;
            }
        }
        if !rest.is_empty() {
            job.append(&rest.replace("<br>", "\n"), 0.0, fmt_norm);
        }
        ui.label(job);
    }
}

fn capture_key_combo(ctx: &egui::Context) -> Option<String> {
    ctx.input(|i| {
        if i.key_pressed(egui::Key::Escape) {
            return Some("__CANCEL__".to_string());
        }
        for ev in &i.events {
            if let egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } = ev
            {
                let mut parts: Vec<&str> = Vec::new();
                if modifiers.ctrl {
                    parts.push("ctrl");
                }
                if modifiers.alt {
                    parts.push("alt");
                }
                if modifiers.shift {
                    parts.push("shift");
                }
                if modifiers.command && !modifiers.ctrl {
                    parts.push("win");
                }
                let kname = egui_key_name(*key)?;
                parts.push(kname);
                return Some(parts.join("+"));
            }
        }
        None
    })
}

fn egui_key_name(key: egui::Key) -> Option<&'static str> {
    use egui::Key::*;
    Some(match key {
        A => "a", B => "b", C => "c", D => "d", E => "e", F => "f", G => "g",
        H => "h", I => "i", J => "j", K => "k", L => "l", M => "m", N => "n",
        O => "o", P => "p", Q => "q", R => "r", S => "s", T => "t", U => "u",
        V => "v", W => "w", X => "x", Y => "y", Z => "z",
        Num0 => "0", Num1 => "1", Num2 => "2", Num3 => "3", Num4 => "4",
        Num5 => "5", Num6 => "6", Num7 => "7", Num8 => "8", Num9 => "9",
        F1 => "f1", F2 => "f2", F3 => "f3", F4 => "f4", F5 => "f5", F6 => "f6",
        F7 => "f7", F8 => "f8", F9 => "f9", F10 => "f10", F11 => "f11", F12 => "f12",
        Space => "space", Enter => "enter", Tab => "tab", Backspace => "backspace",
        Delete => "delete", Insert => "insert", Home => "home", End => "end",
        PageUp => "pageup", PageDown => "pagedown",
        ArrowUp => "up", ArrowDown => "down", ArrowLeft => "left", ArrowRight => "right",
        Minus => "-", Plus => "=", Backtick => "`",
        _ => return None,
    })
}

/// The English name of a language code, the key of its translation in the app texts.
fn lang_name(code: &str) -> &'static str {
    match code {
        "es" => "Spanish",
        "pt" => "Portuguese",
        "fr" => "French",
        "de" => "German",
        "it" => "Italian",
        "pl" => "Polish",
        "tr" => "Turkish",
        "ru" => "Russian",
        "vi" => "Vietnamese",
        "ja" => "Japanese",
        "zh" => "Chinese",
        "ko" => "Korean",
        _ => "English",
    }
}

/// "ai" -> 0, "ai2" -> 1, "ai3" -> 2
fn ai_slot_index(svc: &str) -> Option<usize> {
    ld_translate::ai::SLOTS.iter().position(|s| *s == svc)
}

/// whether an AI model gets the line after the app's game dictionary, until the user chooses
const AI_LEXICON_DEFAULT: bool = false;

/// "Groq · openai/gpt-oss-120b" for an AI line with a key, None while it is not set up.
fn ai_chosen(cfg: &serde_json::Value, slot: &str) -> Option<String> {
    let p = ld_translate::ai::slot_prefix(slot);
    let tr = &cfg["translation"];
    if tr[format!("{p}api_key")].as_str().unwrap_or("").trim().is_empty() {
        return None;
    }
    let id = tr[format!("{p}vendor")].as_str().unwrap_or("");
    let v = ld_translate::ai::vendor(id);
    let model = tr[format!("{p}model")].as_str().map(str::trim).filter(|m| !m.is_empty()).unwrap_or(v.3);
    Some(if model.is_empty() { v.1.to_string() } else { format!("{} · {model}", v.1) })
}

/// The translator that scored best in tests on real League chat for the chosen target language (two AI judges,
/// 2026-12): DeepL into Korean, Google for the rest (into English it had the fewest wrong meanings).
fn best_translator(cfg: &serde_json::Value) -> String {
    let target = cfg["languages"]["target"].as_str().unwrap_or("en");
    if target == "ko" { "deepl" } else { "google" }.to_string()
}

fn best_tip(best: &str) -> String {
    if best == "deepl" {
        t("Tip: DeepL was the most accurate translator into Korean in tests on real League chat. Its free plan gives 1,000,000 characters once, not every month, so keep Google after it.")
    } else {
        t("Tip: Google Cloud Translate was the most accurate translator in tests on real League chat.")
    }
}

/// The recommended translator is ticked and comes before the other translators (AI lines before it are fine).
fn best_before_others(cfg: &serde_json::Value) -> bool {
    let best = best_translator(cfg);
    let order: Vec<&str> = cfg["translation"]["backend"]
        .as_array()
        .map(|a| a.iter().filter_map(|v| v.as_str()).collect())
        .unwrap_or_default();
    let Some(b) = order.iter().position(|s| *s == best) else {
        return false;
    };
    order.iter().take(b).all(|s| !matches!(*s, "azure" | "deepl" | "google"))
}

