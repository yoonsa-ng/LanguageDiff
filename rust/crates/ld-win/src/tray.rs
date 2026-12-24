use crossbeam_channel::Sender;
use image::ImageReader;
use muda::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use std::collections::HashMap;
use std::sync::Arc;
use tray_icon::{Icon, TrayIcon, TrayIconBuilder, TrayIconEvent};

use ld_core::i18n::t;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayAction {
    Settings,
    Recap,
    ToggleOverlay,
    Pause,
    Move,
    Redetect,
    MarkChat,
    Report,
    Quit,
}

pub fn make_icon(paused: bool) -> Result<Icon, String> {
    let path = ld_core::app_data_dir().join("logo_ui.png");
    let img = ImageReader::open(&path)
        .map_err(|e| format!("open logo_ui.png: {e}"))?
        .decode()
        .map_err(|e| format!("decode logo_ui.png: {e}"))?
        .to_rgba8();
    let (w, h) = img.dimensions();
    let mut raw = img.into_raw();
    if paused {
        for px in raw.chunks_exact_mut(4) {
            let lum = (0.299 * px[0] as f32 + 0.587 * px[1] as f32 + 0.114 * px[2] as f32)
                .round()
                .clamp(0.0, 255.0) as u8;
            px[0] = lum;
            px[1] = lum;
            px[2] = lum;
        }
    }
    Icon::from_rgba(raw, w, h).map_err(|e| format!("tray icon: {e}"))
}

pub struct Tray {
    tray: TrayIcon,
    status_item: MenuItem,
    show_item: CheckMenuItem,
    pause_item: CheckMenuItem,
    id_map: Arc<std::sync::Mutex<HashMap<String, TrayAction>>>,
    status_key: String,
    shown_checked: bool,
    paused_checked: bool,
}

impl Tray {
    pub fn new(hotkeys: &HashMap<String, String>, tx: Sender<TrayAction>) -> Result<Self, String> {
        let id_map = Arc::new(std::sync::Mutex::new(HashMap::new()));
        let (menu, status_item, show_item, pause_item, map) =
            Self::build_menu(hotkeys, "starting", true, false);
        *id_map.lock().unwrap() = map;

        let icon = make_icon(false)?;
        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("LanguageDiff")
            .with_icon(icon)
            .build()
            .map_err(|e| format!("build tray: {e}"))?;

        let map_c = id_map.clone();
        let tx_m = tx.clone();
        MenuEvent::set_event_handler(Some(move |ev: MenuEvent| {
            let id = ev.id.0.clone();
            if let Some(act) = map_c.lock().unwrap().get(&id).cloned() {
                let _ = tx_m.send(act);
                ld_core::wake::wake();
            }
        }));

        let tx_t = tx;
        TrayIconEvent::set_event_handler(Some(move |ev: TrayIconEvent| {
            if let TrayIconEvent::Click { button: tray_icon::MouseButton::Left, .. }
            | TrayIconEvent::DoubleClick { button: tray_icon::MouseButton::Left, .. } = ev
            {
                let _ = tx_t.send(TrayAction::Settings);
                ld_core::wake::wake();
            }
        }));

        Ok(Self {
            tray,
            status_item,
            show_item,
            pause_item,
            id_map,
            status_key: "starting".to_string(),
            shown_checked: true,
            paused_checked: false,
        })
    }

    fn label(text: &str, hk: Option<&String>) -> String {
        match hk {
            Some(k) if !k.is_empty() => format!("{text}\t{}", titlecase_hk(k)),
            _ => text.to_string(),
        }
    }

    fn build_menu(
        hotkeys: &HashMap<String, String>,
        status_key: &str,
        shown_checked: bool,
        paused_checked: bool,
    ) -> (Menu, MenuItem, CheckMenuItem, CheckMenuItem, HashMap<String, TrayAction>) {
        let menu = Menu::new();
        let mut map = HashMap::new();

        let s_tr = t(status_key);
        let cap = cap_first(&s_tr);
        let status_item = MenuItem::new(cap, false, None);
        let _ = menu.append(&status_item);
        let _ = menu.append(&PredefinedMenuItem::separator());

        let add = |menu: &Menu, map: &mut HashMap<String, TrayAction>, text: String, act: TrayAction| {
            let it = MenuItem::new(text, true, None);
            map.insert(it.id().0.clone(), act);
            let _ = menu.append(&it);
        };

        add(&menu, &mut map, t("Open LanguageDiff"), TrayAction::Settings);
        add(&menu, &mut map, t("Last game's phrases"), TrayAction::Recap);
        let _ = menu.append(&PredefinedMenuItem::separator());

        let show_item = CheckMenuItem::new(
            Self::label(&t("Show overlay"), hotkeys.get("toggle_overlay")),
            true,
            shown_checked,
            None,
        );
        map.insert(show_item.id().0.clone(), TrayAction::ToggleOverlay);
        let _ = menu.append(&show_item);

        let pause_item = CheckMenuItem::new(
            Self::label(&t("Pause reading"), hotkeys.get("pause")),
            true,
            paused_checked,
            None,
        );
        map.insert(pause_item.id().0.clone(), TrayAction::Pause);
        let _ = menu.append(&pause_item);

        add(&menu, &mut map, Self::label(&t("Move overlay"), hotkeys.get("move_mode")), TrayAction::Move);
        add(&menu, &mut map, t("Find the chat box again"), TrayAction::Redetect);
        add(
            &menu,
            &mut map,
            Self::label(&t("Mark the chat box by hand…"), hotkeys.get("recalibrate")),
            TrayAction::MarkChat,
        );
        let _ = menu.append(&PredefinedMenuItem::separator());
        add(&menu, &mut map, t("Report a problem…"), TrayAction::Report);
        add(
            &menu,
            &mut map,
            Self::label(&t("Quit (closes the overlay)"), hotkeys.get("quit")),
            TrayAction::Quit,
        );

        (menu, status_item, show_item, pause_item, map)
    }

    pub fn rebuild(&mut self, hotkeys: &HashMap<String, String>) {
        let (menu, status_item, show_item, pause_item, map) = Self::build_menu(
            hotkeys,
            &self.status_key,
            self.shown_checked,
            self.paused_checked,
        );
        *self.id_map.lock().unwrap() = map;
        self.status_item = status_item;
        self.show_item = show_item;
        self.pause_item = pause_item;
        self.tray.set_menu(Some(Box::new(menu)));
        let st = self.status_key.clone();
        self.set_status(&st);
    }

    pub fn set_status(&mut self, text: &str) {
        self.status_key = text.to_string();
        let s = t(text);
        self.status_item.set_text(cap_first(&s));
        let _ = self.tray.set_tooltip(Some(format!("LanguageDiff — {s}")));
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.paused_checked = paused;
        self.pause_item.set_checked(paused);
        if let Ok(ic) = make_icon(paused) {
            let _ = self.tray.set_icon(Some(ic));
        }
    }

    pub fn set_overlay_shown(&mut self, shown: bool) {
        self.shown_checked = shown;
        self.show_item.set_checked(shown);
    }
}

fn cap_first(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

fn titlecase_hk(s: &str) -> String {
    s.split('+')
        .map(cap_first)
        .collect::<Vec<_>>()
        .join("+")
}
