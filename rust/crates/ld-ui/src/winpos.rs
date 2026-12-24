//! Remembers where the user left the app's windows (settings, recap), in windows.json next to the config, so
//! they open there again, also after an update (the user folder is kept). Not a setting: just the last place.
use ld_core::paths::home_dir;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// name -> (x, y) in screen pixels, and the display scale when it was saved
type Places = HashMap<String, (f32, f32, f32)>;

struct State {
    saved: Places,
    /// last place seen per window and when it last changed: written once it has been still for a moment
    moving: HashMap<String, ((f32, f32, f32), Instant)>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn path() -> PathBuf {
    home_dir().join("windows.json")
}

fn with_state<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let st = g.get_or_insert_with(|| {
        let mut saved = Places::new();
        if let Ok(raw) = std::fs::read_to_string(path()) {
            if let Ok(Value::Object(m)) = serde_json::from_str::<Value>(&raw) {
                for (k, v) in m {
                    if let (Some(x), Some(y), Some(s)) = (v["x"].as_f64(), v["y"].as_f64(), v["ppp"].as_f64()) {
                        saved.insert(k, (x as f32, y as f32, s as f32));
                    }
                }
            }
        }
        State { saved, moving: HashMap::new() }
    });
    f(st)
}

/// Whether a window placed here still shows on some monitor (a monitor may have been unplugged).
fn on_screen(x: f32, y: f32, ppp: f32) -> bool {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTONULL};
    // egui-winit reports and takes window positions in screen pixels here (checked: a window moved to 3000,400
    // is saved and reopened at 3000,400 at 150%); a spot on the title bar, a little in from the left edge
    let px = (x + 60.0 * ppp) as i32;
    let py = (y + 12.0 * ppp) as i32;
    unsafe { !MonitorFromPoint(POINT { x: px, y: py }, MONITOR_DEFAULTTONULL).is_invalid() }
}

/// Where the window called `name` was last left, if that is still on a screen.
pub fn get(name: &str) -> Option<egui::Pos2> {
    let (x, y, ppp) = with_state(|s| s.saved.get(name).copied())?;
    on_screen(x, y, ppp).then(|| egui::pos2(x, y))
}

/// Call every frame from inside the window's viewport: notes where it is and saves it once it stops moving (it asks
/// for one more frame to see that).
pub fn track(name: &str, ctx: &egui::Context) {
    let Some(rect) = ctx.input(|i| i.viewport().outer_rect) else { return };
    let now = (rect.min.x.round(), rect.min.y.round(), ctx.pixels_per_point());
    const STILL: Duration = Duration::from_millis(600);
    let write = with_state(|s| {
        if s.saved.get(name) == Some(&now) {
            s.moving.remove(name);
            return false;
        }
        match s.moving.get(name) {
            Some((p, since)) if *p == now => {
                if since.elapsed() >= STILL {
                    s.saved.insert(name.to_string(), now);
                    s.moving.remove(name);
                    return true;
                }
            }
            _ => {
                s.moving.insert(name.to_string(), (now, Instant::now()));
            }
        }
        ctx.request_repaint_after(STILL + Duration::from_millis(20));
        false
    });
    if write {
        let body = with_state(|s| {
            let mut m = serde_json::Map::new();
            for (k, (x, y, p)) in &s.saved {
                m.insert(k.clone(), json!({"x": x, "y": y, "ppp": p}));
            }
            Value::Object(m)
        });
        let p = path();
        let tmp = p.with_extension("tmp");
        if std::fs::write(&tmp, serde_json::to_string_pretty(&body).unwrap_or_default()).is_ok() {
            // a freshly written file can be held for a moment (virus scan): copy over it instead
            if std::fs::rename(&tmp, &p).is_err() && std::fs::copy(&tmp, &p).is_ok() {
                let _ = std::fs::remove_file(&tmp);
            }
        }
    }
}
