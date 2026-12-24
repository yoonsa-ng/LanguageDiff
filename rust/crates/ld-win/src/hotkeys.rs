use crossbeam_channel::Sender;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
    MOD_SHIFT, MOD_WIN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetMessageW, PostThreadMessageW, MSG, WM_HOTKEY, WM_QUIT,
};

fn vk_named(part: &str) -> Option<u32> {
    if part.len() == 1 {
        let ch = part.chars().next().unwrap();
        if ch.is_ascii_alphanumeric() {
            return Some(ch.to_ascii_uppercase() as u32);
        }
    }
    if let Some(rest) = part.strip_prefix('f') {
        if let Ok(n) = rest.parse::<u32>() {
            if (1..=24).contains(&n) {
                return Some(0x6F + n);
            }
        }
    }
    match part {
        "space" => Some(0x20),
        "home" => Some(0x24),
        "end" => Some(0x23),
        "insert" => Some(0x2D),
        "delete" => Some(0x2E),
        "pageup" => Some(0x21),
        "pagedown" => Some(0x22),
        "pause" => Some(0x13),
        "scrolllock" => Some(0x91),
        "`" => Some(0xC0),
        "-" => Some(0xBD),
        "=" => Some(0xBB),
        "[" => Some(0xDB),
        "]" => Some(0xDD),
        ";" => Some(0xBA),
        "'" => Some(0xDE),
        "," => Some(0xBC),
        "." => Some(0xBE),
        "/" => Some(0xBF),
        _ => None,
    }
}

pub fn parse(combo: &str) -> Result<(u32, u32), String> {
    let mut mods: u32 = 0;
    let mut key: Option<u32> = None;
    let clean = combo.to_lowercase().replace(' ', "");
    for part in clean.split('+') {
        match part {
            "alt" => mods |= MOD_ALT.0,
            "ctrl" | "control" => mods |= MOD_CONTROL.0,
            "shift" => mods |= MOD_SHIFT.0,
            "win" => mods |= MOD_WIN.0,
            "" => {}
            _ => {
                if let Some(vk) = vk_named(part) {
                    key = Some(vk);
                } else {
                    return Err(format!("unknown key '{part}' in hotkey '{combo}'"));
                }
            }
        }
    }
    let Some(vk) = key else {
        return Err(format!("hotkey '{combo}' has no key"));
    };
    Ok((mods | MOD_NOREPEAT.0, vk))
}

pub struct Hotkeys {
    pub failed: Vec<String>,
    tid: Arc<Mutex<Option<u32>>>,
}

impl Hotkeys {
    pub fn start(hotkeys: HashMap<String, String>, tx: Sender<String>) -> Self {
        let tid = Arc::new(Mutex::new(None));
        let failed = Arc::new(Mutex::new(Vec::new()));
        let tid_c = tid.clone();
        let failed_c = failed.clone();
        let (ready_tx, ready_rx) = crossbeam_channel::bounded::<()>(1);

        std::thread::Builder::new()
            .name("lolchat-hotkeys".to_string())
            .spawn(move || unsafe {
                *tid_c.lock().unwrap() = Some(GetCurrentThreadId());
                let mut ids: HashMap<i32, String> = HashMap::new();
                for (idx, (name, combo)) in hotkeys.into_iter().enumerate() {
                    let id = (idx + 1) as i32;
                    match parse(&combo) {
                        Err(e) => failed_c.lock().unwrap().push(e),
                        Ok((mods, vk)) => {
                            if RegisterHotKey(HWND::default(), id, HOT_KEY_MODIFIERS(mods), vk).is_ok() {
                                ids.insert(id, name);
                            } else {
                                failed_c
                                    .lock()
                                    .unwrap()
                                    .push(format!("{combo} ({name}) is already used by another program"));
                            }
                        }
                    }
                }
                let _ = ready_tx.send(());
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, HWND::default(), 0, 0).0 > 0 {
                    if msg.message == WM_HOTKEY {
                        if let Some(name) = ids.get(&(msg.wParam.0 as i32)) {
                            let _ = tx.send(name.clone());
                            ld_core::wake::wake();
                        }
                    }
                }
                for id in ids.keys() {
                    let _ = UnregisterHotKey(HWND::default(), *id);
                }
            })
            .ok();

        let _ = ready_rx.recv_timeout(std::time::Duration::from_secs(2));
        let f = failed.lock().unwrap().clone();
        Self { failed: f, tid }
    }

    pub fn stop(&self) {
        if let Some(t) = *self.tid.lock().unwrap() {
            unsafe {
                let _ = PostThreadMessageW(t, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
    }
}

impl Drop for Hotkeys {
    fn drop(&mut self) {
        self.stop();
    }
}
