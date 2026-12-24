use cosmic_text::{Attrs, Buffer, Family, FontSystem, Metrics, Shaping, SwashCache, Weight};
use ld_core::i18n::{t, t_fmt};
use ld_core::timers::{fmt as fmt_timer, TimerView};
use ld_vision::capture::Frame;
use serde_json::Value;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Rect, Stroke, StrokeDash, Transform};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetMonitorInfoW, InvalidateRect,
    MonitorFromPoint, SelectObject, StretchDIBits, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HDC, MONITORINFO,
    MONITOR_DEFAULTTOPRIMARY, SRCCOPY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowLongW, LoadCursorW, RegisterClassW,
    SetCursor, SetWindowDisplayAffinity, SetWindowLongW, SetWindowPos, ShowWindow,
    UpdateLayeredWindow, CS_HREDRAW, CS_VREDRAW, GWL_EXSTYLE, GWL_USERDATA, HWND_TOPMOST,
    IDC_ARROW, IDC_CROSS, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_HIDE,
    SW_SHOWNOACTIVATE, ULW_ALPHA, WINDOW_DISPLAY_AFFINITY, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_SETCURSOR, WNDCLASSW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

#[derive(Debug, Clone)]
pub struct OverlayLine {
    pub ts: Option<String>,
    pub name: String,
    pub champ: Option<String>,
    pub scope: Option<String>,
    pub original: String,
    pub text: String,
    pub translated: bool,
    pub backend: Option<String>,
    pub uid: Option<u64>,
    pub replaces: Option<u64>,
    pub tone: Option<String>,
    pub tilted: bool,
    pub t_arrived: f64,
}

impl OverlayLine {
    fn badges(&self) -> Vec<&str> {
        let mut out = Vec::new();
        if self.tilted {
            out.push("Tilted");
        }
        if let Some(ref tone) = self.tone {
            out.push(tone.as_str());
        }
        out
    }
}

fn scope_color(scope: Option<&str>) -> [u8; 4] {
    match scope {
        Some("All") => [255, 140, 90, 255],
        Some("Team") => [110, 180, 255, 255],
        Some("Party") => [170, 140, 255, 255],
        Some("Lobby") => [200, 170, 100, 255],
        _ => [200, 200, 210, 255],
    }
}

fn badge_color(badge: &str) -> [u8; 4] {
    match badge {
        "Shotcall" => [70, 190, 230, 255],
        "Question" => [230, 190, 60, 255],
        "Flame" => [230, 80, 60, 255],
        "Tilted" => [190, 70, 220, 255],
        _ => [120, 120, 130, 255],
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn ts_secs(ts: &str) -> i32 {
    let Some((m, s)) = ts.split_once(':') else {
        return 0;
    };
    m.parse::<i32>().unwrap_or(0) * 60 + s.parse::<i32>().unwrap_or(0)
}

fn work_area_at(x: i32, y: i32) -> RECT {
    unsafe {
        let hmon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTOPRIMARY);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hmon, &mut mi).as_bool() {
            return mi.rcWork;
        }
        RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        }
    }
}

/// Windows display scale (1.0 at 100%, 1.5 at 150%) of the monitor holding this point. The app is
/// per-monitor DPI aware, so window sizes are physical pixels: the overlay's width and font size in the
/// config are at 100% and get multiplied by this, as Qt did for the Python app.
fn dpi_scale_at(x: i32, y: i32) -> f32 {
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    unsafe {
        let hmon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTOPRIMARY);
        let (mut dx, mut dy) = (96u32, 96u32);
        if GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_ok() && dx > 0 {
            (dx as f32 / 96.0).clamp(1.0, 4.0)
        } else {
            1.0
        }
    }
}

thread_local! {
    /// The scale `render_and_upload` draws at: layout is in 100% units, the drawing helpers multiply.
    static DRAW_SCALE: std::cell::Cell<f32> = const { std::cell::Cell::new(1.0) };
}

fn draw_scale() -> f32 {
    DRAW_SCALE.with(|c| c.get())
}

struct OverlayInner {
    hwnd: HWND,
    /// Display scale of the overlay's monitor (see `dpi_scale_at`).
    scale: f32,
    /// Width at 100% from the config; `width` is that times `scale`, in physical pixels.
    base_width: i32,
    width: i32,
    height: i32,
    x: i32,
    y: i32,
    anchor: String,
    anchor_off: i32,
    auto_position: bool,
    opacity: f64,
    font_size: f32,
    max_lines: usize,
    line_seconds: f64,
    hide_from_capture: bool,
    only_in_game: bool,
    clear_after_game: bool,
    show_original: bool,
    move_mode: bool,
    hidden_by_user: bool,
    in_game: Option<bool>,
    status: String,
    lines: Vec<OverlayLine>,
    timers: Vec<TimerView>,
    drag_offset: Option<(i32, i32)>,
    last_sig: String,
    last_pixmap: Option<Pixmap>,
    font_sys: FontSystem,
    swash: SwashCache,
    t0: Instant,
    on_moved: Option<Box<dyn Fn(i32, i32) + Send + Sync>>,
    /// this window is the timer box under the game clock: timers only, right-aligned, placed by the engine
    timer_box: bool,
    /// the timer box is on: the chat overlay leaves the timers to it (and the box shows only when on)
    box_on: bool,
}

pub struct Overlay {
    inner: Arc<Mutex<OverlayInner>>,
}

impl Overlay {
    pub fn new(
        cfg: &Value,
        screen_geom: (i32, i32, i32, i32),
        on_moved: impl Fn(i32, i32) + Send + Sync + 'static,
    ) -> Result<Self, String> {
        Self::build(cfg, screen_geom, Some(Box::new(on_moved)), false)
    }

    /// The small window that shows the timers under the game clock. It starts at the top-right of the screen
    /// until the engine finds the clock; `place_under_clock` moves it.
    pub fn new_timer_box(cfg: &Value, screen_geom: (i32, i32, i32, i32)) -> Result<Self, String> {
        Self::build(cfg, screen_geom, None, true)
    }

    fn build(
        cfg: &Value,
        screen_geom: (i32, i32, i32, i32),
        on_moved: Option<Box<dyn Fn(i32, i32) + Send + Sync>>,
        timer_box: bool,
    ) -> Result<Self, String> {
        let o = &cfg["overlay"];
        let font_size = o["font_size"].as_f64().unwrap_or(13.0) as f32;
        let max_lines = o["max_lines"].as_u64().unwrap_or(8) as usize;
        let show_original = cfg["translation"]["show_original"].as_bool().unwrap_or(true);
        let width = if timer_box { TIMER_BOX_W } else { o["width"].as_i64().unwrap_or(520) as i32 };
        let default_x = screen_geom.0 + (screen_geom.2 as f64 * 0.015) as i32;
        let default_y = screen_geom.1 + (screen_geom.3 as f64 * 0.55) as i32;
        let x = o["x"].as_i64().map(|v| v as i32).unwrap_or(default_x);
        let y = o["y"].as_i64().map(|v| v as i32).unwrap_or(default_y);
        let anchor = o["anchor"].as_str().unwrap_or("bottom").to_string();
        let (x, y, anchor) = if timer_box {
            (screen_geom.0 + screen_geom.2 - width - 20, screen_geom.1 + (screen_geom.3 as f64 * 0.055) as i32, "top".to_string())
        } else {
            (x, y, anchor)
        };
        let box_on = timer_box_on(cfg);

        let font_sys = crate::fonts::make_font_system();
        let scale = dpi_scale_at(x + 5, y - 5);
        let fixed_h = if timer_box {
            timer_box_h(font_size, scale)
        } else {
            compute_fixed_h(font_size, max_lines, show_original, x, y, scale)
        };

        let inner = Arc::new(Mutex::new(OverlayInner {
            hwnd: HWND::default(),
            scale,
            base_width: width,
            width: (width as f32 * scale).round() as i32,
            height: fixed_h,
            x,
            y,
            anchor,
            anchor_off: 0,
            auto_position: o["auto_position"].as_bool().unwrap_or(true),
            opacity: o["opacity"].as_f64().unwrap_or(0.45),
            font_size,
            max_lines,
            line_seconds: o["line_seconds"].as_f64().unwrap_or(25.0),
            hide_from_capture: o["hide_from_capture"].as_bool().unwrap_or(true),
            only_in_game: o["only_in_game"].as_bool().unwrap_or(true),
            clear_after_game: o["clear_after_game"].as_bool().unwrap_or(true),
            show_original,
            move_mode: false,
            hidden_by_user: false,
            in_game: Some(false),
            status: "starting".to_string(),
            lines: Vec::new(),
            timers: Vec::new(),
            drag_offset: None,
            last_sig: String::new(),
            last_pixmap: None,
            font_sys,
            swash: SwashCache::new(),
            t0: Instant::now(),
            on_moved,
            timer_box,
            box_on,
        }));

        let hwnd = create_overlay_window(&inner)?;
        {
            let mut g = inner.lock().unwrap();
            g.hwnd = hwnd;
            apply_affinity(hwnd, g.hide_from_capture);
            set_geom(&mut g);
            update_visible(&g);
        }

        let ov = Self { inner };
        ov.refresh(Vec::new());
        Ok(ov)
    }

    pub fn hwnd(&self) -> HWND {
        self.inner.lock().unwrap().hwnd
    }

    pub fn apply_settings(&self, cfg: &Value) {
        let mut g = self.inner.lock().unwrap();
        let o = &cfg["overlay"];
        g.box_on = timer_box_on(cfg);
        if !g.timer_box {
            g.base_width = o["width"].as_i64().unwrap_or(520) as i32;
        }
        g.font_size = o["font_size"].as_f64().unwrap_or(13.0) as f32;
        g.max_lines = o["max_lines"].as_u64().unwrap_or(8) as usize;
        g.opacity = o["opacity"].as_f64().unwrap_or(0.45);
        g.line_seconds = o["line_seconds"].as_f64().unwrap_or(25.0);
        g.hide_from_capture = o["hide_from_capture"].as_bool().unwrap_or(true);
        g.only_in_game = o["only_in_game"].as_bool().unwrap_or(true);
        g.clear_after_game = o["clear_after_game"].as_bool().unwrap_or(true);
        g.auto_position = o["auto_position"].as_bool().unwrap_or(true);
        g.show_original = cfg["translation"]["show_original"].as_bool().unwrap_or(true);
        // the timer box is placed by the engine (under the game clock), not by the chat overlay's settings
        if !g.timer_box {
            if let Some(vx) = o["x"].as_i64() {
                g.x = vx as i32;
            }
            if let Some(vy) = o["y"].as_i64() {
                g.y = vy as i32;
            }
            if let Some(anc) = o["anchor"].as_str() {
                g.anchor = anc.to_string();
            }
        }
        rescale(&mut g);
        if g.lines.len() > g.max_lines {
            let drop_n = g.lines.len() - g.max_lines;
            g.lines.drain(..drop_n);
        }
        apply_affinity(g.hwnd, g.hide_from_capture);
        set_geom(&mut g);
        g.last_sig.clear();
        update_visible(&g);
        let timers = g.timers.clone();
        drop(g);
        self.refresh(timers);
    }

    pub fn place(&self, x: i32, y: i32, anchor: &str) -> (i32, i32, String) {
        let mut g = self.inner.lock().unwrap();
        g.x = x;
        g.y = y;
        g.anchor = anchor.to_string();
        let old = (g.width, g.height);
        rescale(&mut g);
        set_geom(&mut g);
        if (g.width, g.height) != old {
            g.last_sig.clear();                     // moved to a monitor with another scale: redraw
            let timers = g.timers.clone();
            drop(g);
            self.refresh(timers);
            g = self.inner.lock().unwrap();
        }
        (g.x, g.y, g.anchor.clone())
    }

    /// Timer box: line its right side up with `right` and its top with `top` (screen pixels).
    pub fn place_under_clock(&self, right: i32, top: i32) {
        let w = {
            let mut g = self.inner.lock().unwrap();
            g.x = right - g.width;
            g.y = top;
            rescale(&mut g);
            g.width
        };
        self.place(right - w, top, "top");
    }

    pub fn width(&self) -> i32 {
        self.inner.lock().unwrap().width
    }

    pub fn pos(&self) -> (i32, i32) {
        let g = self.inner.lock().unwrap();
        (g.x, g.y)
    }

    pub fn toggle_move_mode(&self) -> (bool, Option<(i32, i32)>) {
        let mut g = self.inner.lock().unwrap();
        g.move_mode = !g.move_mode;
        set_clickthrough(g.hwnd, !g.move_mode);
        let moved = if !g.move_mode {
            remember_dragged(&mut g);
            Some((g.x, g.y))
        } else {
            None
        };
        update_visible(&g);
        g.last_sig.clear();
        let timers = g.timers.clone();
        drop(g);
        self.refresh(timers);
        (self.inner.lock().unwrap().move_mode, moved)
    }

    pub fn toggle_visible(&self) -> bool {
        let mut g = self.inner.lock().unwrap();
        g.hidden_by_user = !g.hidden_by_user;
        update_visible(&g);
        !g.hidden_by_user
    }

    pub fn set_in_game(&self, state: Option<bool>, lobby_over: bool) {
        let mut g = self.inner.lock().unwrap();
        let before = (g.in_game, g.lines.len());
        if lobby_over {
            g.lines.retain(|l| l.scope.as_deref() != Some("Lobby"));
            g.in_game = Some(false);
        } else {
            if state == Some(true) && g.in_game != Some(true) {
                g.lines.retain(|l| l.scope.as_deref() != Some("Lobby"));
            }
            g.in_game = state;
        }
        // the engine says this on every read, about twice a second: draw again only when it changed something
        update_visible(&g);
        if (g.in_game, g.lines.len()) == before {
            return;
        }
        g.last_sig.clear();
        let timers = g.timers.clone();
        drop(g);
        self.refresh(timers);
    }

    pub fn add_line(&self, mut d: OverlayLine) {
        let mut g = self.inner.lock().unwrap();
        if let Some(rep) = d.replaces {
            if let Some(slot) = g.lines.iter_mut().find(|l| l.uid == Some(rep)) {
                d.t_arrived = slot.t_arrived;
                *slot = d;
                return;
            }
        }
        d.t_arrived = g.t0.elapsed().as_secs_f64();
        if d.replaces.is_some() {
            if let Some(ref ts) = d.ts {
                let sec = ts_secs(ts);
                let pos = g
                    .lines
                    .iter()
                    .position(|l| l.ts.as_deref().map(ts_secs).unwrap_or(i32::MAX) > sec)
                    .unwrap_or(g.lines.len());
                g.lines.insert(pos, d);
            } else {
                g.lines.push(d);
            }
        } else {
            g.lines.push(d);
        }
        if g.lines.len() > g.max_lines {
            let drop_n = g.lines.len() - g.max_lines;
            g.lines.drain(..drop_n);
        }
    }

    pub fn game_over(&self) {
        let mut g = self.inner.lock().unwrap();
        if g.clear_after_game {
            g.lines.clear();
        }
        g.timers.clear();
        g.last_sig.clear();
        drop(g);
        self.refresh(Vec::new());
    }

    pub fn set_status(&self, s: &str) {
        let mut g = self.inner.lock().unwrap();
        g.status = s.to_string();
        g.last_sig.clear();
        let timers = g.timers.clone();
        drop(g);
        self.refresh(timers);
    }

    pub fn refresh(&self, timers: Vec<TimerView>) {
        let mut g = self.inner.lock().unwrap();
        let now = g.t0.elapsed().as_secs_f64();
        let keep = g.line_seconds;
        if keep > 0.0 {
            g.lines
                .retain(|l| now - l.t_arrived < keep || l.scope.as_deref() == Some("Lobby"));
        }
        g.timers = timers;

        let mut sig = format!("{}|{}|", g.move_mode, g.status);
        let timers_here = g.timer_box || !g.box_on;
        if timers_here {
            sig.push_str(&ld_core::timers::shown_key(&g.timers));
        }
        sig.push('|');
        for l in &g.lines {
            sig.push_str(&format!("{}:{:?}:{};", l.text, l.uid, l.tilted));
        }
        if sig == g.last_sig {
            return;
        }
        g.last_sig = sig;
        render_and_upload(&mut g);
    }

    /// When the oldest line's time is up (`refresh` takes it away then).
    pub fn next_line_end(&self) -> Option<Instant> {
        let g = self.inner.lock().unwrap();
        if g.line_seconds <= 0.0 {
            return None;
        }
        let first = g.lines.iter().filter(|l| l.scope.as_deref() != Some("Lobby")).map(|l| l.t_arrived).reduce(f64::min)?;
        Some(g.t0 + std::time::Duration::from_secs_f64((first + g.line_seconds).max(0.0)))
    }

    pub fn save_snapshot(&self, path: &Path) -> Result<(), String> {
        let g = self.inner.lock().unwrap();
        if let Some(ref pm) = g.last_pixmap {
            pm.save_png(path).map_err(|e| format!("save png: {e}"))?;
        }
        Ok(())
    }
}

/// Recomputes the physical window size from the 100% settings and the scale of the monitor at (x, y).
fn rescale(g: &mut OverlayInner) {
    g.scale = dpi_scale_at(g.x + 5, g.y - 5);
    g.width = (g.base_width as f32 * g.scale).round() as i32;
    g.height = if g.timer_box {
        timer_box_h(g.font_size, g.scale)
    } else {
        compute_fixed_h(g.font_size, g.max_lines, g.show_original, g.x, g.y, g.scale)
    };
}

/// Width of the timer box at 100%; the box drawn inside is only as wide as its longest line.
const TIMER_BOX_W: i32 = 340;
const TIMER_BOX_ROWS: f32 = 10.0;

fn timer_box_h(font_size: f32, scale: f32) -> i32 {
    let lh = (font_size * 1.45).round() + 2.0;
    ((TIMER_BOX_ROWS * lh + 16.0) * scale).round() as i32
}

/// Timers go in their own box under the game clock (on unless turned off in the settings).
pub fn timer_box_on(cfg: &Value) -> bool {
    cfg["timers"]["enabled"].as_bool().unwrap_or(true) && cfg["timers"]["under_clock"].as_bool().unwrap_or(true)
}

/// Window height in physical pixels (the layout below is in 100% units, times `scale`).
fn compute_fixed_h(font_size: f32, max_lines: usize, show_orig: bool, x: i32, y: i32, scale: f32) -> i32 {
    let lh = (font_size * 1.45).round() as i32 + 2;
    let small_sz = (font_size - 3.0).max(8.0);
    let slh = if show_orig {
        (small_sz * 1.45).round() as i32 + 2
    } else {
        0
    };
    let h = (((max_lines as i32) * (lh + slh) + 6 * lh + 22) as f32 * scale).round() as i32;
    let work = work_area_at(x + 5, y - 5);
    let max_h = ((work.bottom - work.top) as f64 * 0.8) as i32;
    h.min(max_h.max((120.0 * scale) as i32))
}

fn set_geom(g: &mut OverlayInner) {
    let mut top = if g.anchor == "top" { g.y } else { g.y - g.height };
    let work = work_area_at(g.x + 5, g.y - 5);
    top = top.max(work.top).min(work.bottom - g.height);
    g.anchor_off = g.y - top;
    unsafe {
        let _ = SetWindowPos(
            g.hwnd,
            HWND_TOPMOST,
            g.x,
            top,
            g.width,
            g.height,
            SWP_NOACTIVATE,
        );
    }
}

fn remember_dragged(g: &mut OverlayInner) {
    unsafe {
        let mut r = RECT::default();
        if windows::Win32::UI::WindowsAndMessaging::GetWindowRect(g.hwnd, &mut r).is_ok() {
            g.x = r.left;
            g.y = r.top + g.height;
            g.anchor = "bottom".to_string();
            g.auto_position = false;
        }
    }
}

fn apply_affinity(hwnd: HWND, hide: bool) {
    unsafe {
        let _ = SetWindowDisplayAffinity(hwnd, WINDOW_DISPLAY_AFFINITY(if hide { 0x11 } else { 0 }));
    }
}

fn set_clickthrough(hwnd: HWND, on: bool) {
    unsafe {
        let cur = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        let base = cur | WS_EX_LAYERED.0 | WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0;
        let next = if on {
            base | WS_EX_TRANSPARENT.0
        } else {
            base & !WS_EX_TRANSPARENT.0
        };
        SetWindowLongW(hwnd, GWL_EXSTYLE, next as i32);
    }
}

fn update_visible(g: &OverlayInner) {
    let active = matches!(g.in_game, Some(true));
    let want = if g.timer_box {
        g.box_on && active && !g.hidden_by_user
    } else {
        g.move_mode || (!g.hidden_by_user && (!g.only_in_game || active))
    };
    unsafe {
        let _ = ShowWindow(g.hwnd, if want { SW_SHOWNOACTIVATE } else { SW_HIDE });
    }
}

fn create_overlay_window(inner: &Arc<Mutex<OverlayInner>>) -> Result<HWND, String> {
    unsafe {
        let hinst = GetModuleHandleW(None).map_err(|e| format!("hmodule: {e}"))?;
        let cls_name = wide("LanguageDiffOverlayWnd");
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(overlay_wndproc),
            hInstance: hinst.into(),
            lpszClassName: PCWSTR(cls_name.as_ptr()),
            ..Default::default()
        };
        RegisterClassW(&wc);

        let ptr = Arc::into_raw(inner.clone()) as isize;
        let title = wide("LanguageDiff Overlay");
        let ex = WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT;
        let hwnd = CreateWindowExW(
            ex,
            PCWSTR(cls_name.as_ptr()),
            PCWSTR(title.as_ptr()),
            WS_POPUP,
            0,
            0,
            520,
            300,
            HWND::default(),
            None,
            hinst,
            Some(ptr as *const _),
        )
        .map_err(|e| format!("CreateWindowExW: {e}"))?;
        Ok(hwnd)
    }
}

unsafe extern "system" fn overlay_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // a panic must not unwind into Windows: log it (the panic hook does) and let Windows handle the message
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| overlay_wndproc_inner(hwnd, msg, wparam, lparam)))
        .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

/// The overlay's state for its window procedure, or None while this thread already holds it: Windows sends some
/// messages (the cursor, a move) from inside the window calls the overlay makes while holding it, and waiting for
/// it there would wait forever.
fn try_inner(arc: &Mutex<OverlayInner>) -> Option<std::sync::MutexGuard<'_, OverlayInner>> {
    match arc.try_lock() {
        Ok(g) => Some(g),
        Err(std::sync::TryLockError::Poisoned(e)) => Some(e.into_inner()),
        Err(std::sync::TryLockError::WouldBlock) => None,
    }
}

unsafe fn overlay_wndproc_inner(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowLongPtrW, SetWindowLongPtrW};
    if msg == windows::Win32::UI::WindowsAndMessaging::WM_CREATE {
        let cs = &*(lparam.0 as *const windows::Win32::UI::WindowsAndMessaging::CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWL_USERDATA, cs.lpCreateParams as isize);
    }
    let ptr = GetWindowLongPtrW(hwnd, GWL_USERDATA) as *const Mutex<OverlayInner>;
    if !ptr.is_null() {
        let arc = std::mem::ManuallyDrop::new(Arc::from_raw(ptr));
        match msg {
            WM_LBUTTONDOWN => {
                let Some(mut g) = try_inner(&arc) else { return LRESULT(0) };
                if g.move_mode {
                    let mut pt = POINT::default();
                    let _ = windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pt);
                    let mut r = RECT::default();
                    let _ = windows::Win32::UI::WindowsAndMessaging::GetWindowRect(hwnd, &mut r);
                    g.drag_offset = Some((pt.x - r.left, pt.y - r.top));
                    let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetCapture(hwnd);
                }
                return LRESULT(0);
            }
            WM_MOUSEMOVE => {
                let Some(g) = try_inner(&arc) else { return LRESULT(0) };
                if g.move_mode {
                    if let Some((dx, dy)) = g.drag_offset {
                        let mut pt = POINT::default();
                        let _ = windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pt);
                        let _ = SetWindowPos(
                            hwnd,
                            HWND_TOPMOST,
                            pt.x - dx,
                            pt.y - dy,
                            0,
                            0,
                            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                        );
                    }
                }
                return LRESULT(0);
            }
            WM_LBUTTONUP => {
                let (moved_pos, cb) = {
                    let Some(mut g) = try_inner(&arc) else { return LRESULT(0) };
                    if g.drag_offset.take().is_some() {
                        let _ = windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture();
                        remember_dragged(&mut g);
                        let pos = (g.x, g.y);
                        let has_cb = g.on_moved.is_some();
                        (if has_cb { Some(pos) } else { None }, g.on_moved.take())
                    } else {
                        (None, None)
                    }
                };
                if let (Some((nx, ny)), Some(f)) = (moved_pos, cb) {
                    f(nx, ny);
                    if let Some(mut g) = try_inner(&arc) {
                        g.on_moved = Some(f);
                    }
                }
                return LRESULT(0);
            }
            WM_SETCURSOR => {
                if try_inner(&arc).map(|g| g.move_mode).unwrap_or(false) {
                    if let Ok(cur) = LoadCursorW(None, windows::Win32::UI::WindowsAndMessaging::IDC_SIZEALL) {
                        SetCursor(cur);
                        return LRESULT(1);
                    }
                }
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_DESTROY => {
                let _ = Arc::from_raw(ptr);
                SetWindowLongPtrW(hwnd, GWL_USERDATA, 0);
                return LRESULT(0);
            }
            _ => {}
        }
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

#[derive(Clone)]
enum RowKind {
    Status(String),
    Timer(TimerView),
    Gap,
    Chat {
        line: OverlayLine,
        wrapped: Vec<String>,
        head_w: f32,
    },
    Orig {
        wrapped: Vec<String>,
    },
}

fn measure_width(fs: &mut FontSystem, text: &str, size: f32, bold: bool) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    let mut buf = Buffer::new(fs, Metrics::new(size, size * 1.4));
    buf.set_size(fs, Some(10000.0), Some(size * 2.0));
    let mut attrs = Attrs::new().family(Family::SansSerif);
    if bold {
        attrs = attrs.weight(Weight::BOLD);
    }
    buf.set_text(fs, text, attrs, Shaping::Advanced);
    buf.shape_until_scroll(fs, false);
    buf.layout_runs().map(|r| r.line_w).fold(0.0_f32, f32::max)
}

fn split_wrapped(fs: &mut FontSystem, text: &str, size: f32, first_w: f32, rest_w: f32) -> Vec<String> {
    let mut out = Vec::new();
    let mut w = first_w.max(40.0);
    let mut rem = text.trim().to_string();
    while !rem.is_empty() {
        if measure_width(fs, &rem, size, false) <= w {
            out.push(rem);
            break;
        }
        let chars: Vec<(usize, char)> = rem.char_indices().collect();
        // n: the first character count that no longer fits (binary search: measuring every prefix one by
        // one made long lines slow to draw)
        let (mut lo, mut hi) = (0usize, chars.len().saturating_sub(1));
        while lo < hi {
            let mid = (lo + hi + 1) / 2;
            if measure_width(fs, &rem[..chars[mid].0], size, false) <= w {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        let n = lo + 1;
        let byte_lim = if n < chars.len() { chars[n].0 } else { rem.len() };
        let cut = rem[..byte_lim].rfind(' ').filter(|&c| c > 0).unwrap_or_else(|| {
            if n > 0 && n < chars.len() {
                chars[n.saturating_sub(1).max(1)].0
            } else {
                byte_lim
            }
        });
        out.push(rem[..cut].trim_end().to_string());
        rem = rem[cut..].trim_start().to_string();
        w = rest_w.max(40.0);
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

fn draw_text_cosmic(
    pixmap: &mut Pixmap,
    fs: &mut FontSystem,
    swash: &mut SwashCache,
    text: &str,
    x: f32,
    y: f32,
    size: f32,
    bold: bool,
    rgba: [u8; 4],
    shadow: bool,
) {
    if text.is_empty() {
        return;
    }
    let s = draw_scale();
    let (x, y, size) = (x * s, y * s, size * s);
    let mut buf = Buffer::new(fs, Metrics::new(size, size * 1.4));
    buf.set_size(fs, Some(pixmap.width() as f32), Some(size * 2.0));
    let mut attrs = Attrs::new().family(Family::SansSerif);
    if bold {
        attrs = attrs.weight(Weight::BOLD);
    }
    buf.set_text(fs, text, attrs, Shaping::Advanced);
    buf.shape_until_scroll(fs, false);

    let offsets: &[(f32, f32, [u8; 4])] = if shadow {
        &[
            (1.0, 1.0, [0, 0, 0, 200]),
            (-1.0, 1.0, [0, 0, 0, 200]),
            (1.0, -1.0, [0, 0, 0, 200]),
            (-1.0, -1.0, [0, 0, 0, 200]),
            (0.0, 0.0, rgba),
        ]
    } else {
        &[(0.0, 0.0, rgba)]
    };

    let pw = pixmap.width() as i32;
    let ph = pixmap.height() as i32;
    let data = pixmap.data_mut();

    for &(ox, oy, col) in offsets {
        for run in buf.layout_runs() {
            for glyph in run.glyphs.iter() {
                let physical = glyph.physical((x + ox, y + oy), 1.0);
                swash.with_pixels(fs, physical.cache_key, cosmic_text::Color::rgba(col[0], col[1], col[2], col[3]), |gx, gy, gcol| {
                    let px_x = physical.x + gx;
                    let px_y = physical.y + run.line_y as i32 + gy;
                    if px_x < 0 || px_y < 0 || px_x >= pw || px_y >= ph {
                        return;
                    }
                    let a = gcol.a() as u32;
                    if a == 0 {
                        return;
                    }
                    let idx = ((px_y as usize) * (pw as usize) + (px_x as usize)) * 4;
                    let sa = (a * (col[3] as u32)) / 255;
                    let sr = ((col[0] as u32) * sa) / 255;
                    let sg = ((col[1] as u32) * sa) / 255;
                    let sb = ((col[2] as u32) * sa) / 255;
                    let inv = 255 - sa;
                    data[idx] = (sr + (data[idx] as u32 * inv) / 255).min(255) as u8;
                    data[idx + 1] = (sg + (data[idx + 1] as u32 * inv) / 255).min(255) as u8;
                    data[idx + 2] = (sb + (data[idx + 2] as u32 * inv) / 255).min(255) as u8;
                    data[idx + 3] = (sa + (data[idx + 3] as u32 * inv) / 255).min(255) as u8;
                });
            }
        }
    }
}

fn fill_round_rect(pixmap: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, rgba: [u8; 4]) {
    let s = draw_scale();
    let (x, y, w, h, r) = (x * s, y * s, w * s, h * s, r * s);
    let mut pb = PathBuilder::new();
    let r = r.min(w * 0.5).min(h * 0.5);
    let x1 = x + w;
    let y1 = y + h;
    pb.move_to(x + r, y);
    pb.line_to(x1 - r, y);
    pb.quad_to(x1, y, x1, y + r);
    pb.line_to(x1, y1 - r);
    pb.quad_to(x1, y1, x1 - r, y1);
    pb.line_to(x + r, y1);
    pb.quad_to(x, y1, x, y1 - r);
    pb.line_to(x, y + r);
    pb.quad_to(x, y, x + r, y);
    pb.close();
    if let Some(path) = pb.finish() {
        let mut paint = Paint::default();
        paint.set_color(Color::from_rgba8(rgba[0], rgba[1], rgba[2], rgba[3]));
        paint.anti_alias = true;
        pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }
}

fn render_and_upload(g: &mut OverlayInner) {
    let Some(mut pixmap) = Pixmap::new(g.width.max(64) as u32, g.height.max(64) as u32) else { return };
    // Everything below is laid out at 100%; draw_text_cosmic / fill_round_rect multiply by the scale.
    let scale = g.scale.max(1.0);
    DRAW_SCALE.with(|c| c.set(scale));
    let w = (pixmap.width() as f32 / scale).floor() as u32;
    let h = (pixmap.height() as f32 / scale).floor() as u32;
    let anchor_off = (g.anchor_off as f32 / scale).round() as i32;

    let font_sz = g.font_size;
    let small_sz = (font_sz - 3.0).max(8.0);
    let badge_sz = (font_sz - 4.0).max(7.0);
    let lh = (font_sz * 1.45).round() + 2.0;
    let slh = (small_sz * 1.45).round() + 2.0;
    let badge_h = (badge_sz * 1.35).round();

    if g.timer_box {
        render_timer_box(g, pixmap, w, h, font_sz, lh);
        return;
    }
    let timers_here = !g.box_on;
    let mut rows: Vec<(RowKind, f32)> = Vec::new();
    if !matches!(g.status.as_str(), "running" | "chat found" | "watching chat") {
        rows.push((RowKind::Status(g.status.clone()), slh));
    }
    if timers_here {
        for tv in &g.timers {
            rows.push((RowKind::Timer(tv.clone()), lh));
        }
    }
    if timers_here && !g.timers.is_empty() && !g.lines.is_empty() {
        rows.push((RowKind::Gap, 6.0));
    }
    let wf = w as f32;
    let show_orig = g.show_original;
    let lines_snap = g.lines.clone();
    for line in &lines_snap {
        let tag = line
            .scope
            .as_deref()
            .map(|s| format!("[{s}] "))
            .unwrap_or_default();
        let head = format!("{tag}{}", line.name);
        let mut head_w = 10.0 + measure_width(&mut g.font_sys, &head, font_sz, true);
        for b in line.badges() {
            head_w += 4.0 + measure_width(&mut g.font_sys, &t(b), badge_sz, true) + 8.0;
        }
        head_w += measure_width(&mut g.font_sys, ": ", font_sz, true);

        let wrapped = split_wrapped(
            &mut g.font_sys,
            &line.text,
            font_sz,
            wf - 10.0 - head_w,
            wf - 36.0,
        );
        let chat_h = lh * wrapped.len().max(1) as f32;
        rows.push((
            RowKind::Chat {
                line: line.clone(),
                wrapped,
                head_w,
            },
            chat_h,
        ));
        if show_orig && line.translated {
            let ow = split_wrapped(&mut g.font_sys, &line.original, small_sz, wf - 36.0, wf - 36.0);
            let oh = slh * ow.len().max(1) as f32;
            rows.push((RowKind::Orig { wrapped: ow }, oh));
        }
    }
    if rows.is_empty() {
        rows.push((RowKind::Status("watching chat".to_string()), slh));
    }

    let avail_h = if g.anchor == "top" {
        (h as i32 - anchor_off).max(64) as f32
    } else {
        anchor_off.max(64) as f32
    };
    let room = (avail_h.min(h as f32) - 16.0).max(24.0);
    while rows.iter().map(|(_, rh)| *rh).sum::<f32>() > room {
        let Some(pos) = rows.iter().position(|(k, _)| matches!(k, RowKind::Chat { .. })) else {
            break;
        };
        rows.remove(pos);
        while pos < rows.len() && matches!(rows[pos].0, RowKind::Orig { .. }) {
            rows.remove(pos);
        }
    }
    if matches!(rows.last(), Some((RowKind::Gap, _))) {
        rows.pop();
    }

    let content_h = (rows.iter().map(|(_, rh)| *rh).sum::<f32>() + 16.0).min(h as f32);
    let y0 = if g.anchor == "top" {
        anchor_off as f32
    } else {
        (anchor_off as f32) - content_h
    }
    .max(0.0)
    .min((h as f32) - content_h);

    let bg_alpha = (255.0 * g.opacity).round().clamp(0.0, 255.0) as u8;
    if g.move_mode {
        fill_round_rect(
            &mut pixmap,
            0.0,
            0.0,
            wf,
            h as f32,
            8.0,
            [12, 14, 20, bg_alpha / 2],
        );
    }
    fill_round_rect(&mut pixmap, 0.0, y0, wf, content_h, 8.0, [12, 14, 20, bg_alpha]);

    if g.move_mode {
        if let Some(rect) = Rect::from_xywh(1.0, 1.0, wf - 2.0, (h as f32) - 2.0) {
            let path = PathBuilder::from_rect(rect);
            let mut paint = Paint::default();
            paint.set_color(Color::from_rgba8(255, 200, 60, 255));
            let stroke = Stroke {
                width: 2.0,
                dash: StrokeDash::new(vec![6.0, 4.0], 0.0),
                ..Default::default()
            };
            pixmap.stroke_path(&path, &paint, &stroke, Transform::from_scale(scale, scale), None);
        }
        let hint = t("drag to move · hotkey again to lock");
        let hw = measure_width(&mut g.font_sys, &hint, small_sz, false);
        draw_text_cosmic(
            &mut pixmap,
            &mut g.font_sys,
            &mut g.swash,
            &hint,
            (wf - 8.0 - hw).max(8.0),
            2.0,
            small_sz,
            false,
            [255, 200, 60, 255],
            false,
        );
    }

    let mut y = y0 + 8.0;
    for (kind, rh) in rows {
        match kind {
            RowKind::Status(s) => {
                let txt = format!("LanguageDiff: {}", t(&s));
                draw_text_cosmic(
                    &mut pixmap,
                    &mut g.font_sys,
                    &mut g.swash,
                    &txt,
                    10.0,
                    y,
                    small_sz,
                    false,
                    [180, 180, 190, 255],
                    true,
                );
            }
            RowKind::Timer(tv) => {
                let done = tv.state == "done";
                if done {
                    fill_round_rect(&mut pixmap, 6.0, y, wf - 12.0, rh, 4.0, [60, 200, 90, 110]);
                }
                // the time against the right edge (it stays in view); the champion and spell get the rest
                let (left, right) = timer_parts(&tv);
                let col = if done { [120, 255, 140, 255] } else { [255, 210, 90, 255] };
                let rw = measure_width(&mut g.font_sys, &right, font_sz, true);
                let left = fit_text(&mut g.font_sys, &left, font_sz, (wf - 20.0 - 14.0 - rw).max(0.0));
                draw_text_cosmic(&mut pixmap, &mut g.font_sys, &mut g.swash, &left, 10.0, y, font_sz, true, col, true);
                draw_text_cosmic(&mut pixmap, &mut g.font_sys, &mut g.swash, &right, wf - 10.0 - rw, y, font_sz, true, col, true);
            }
            RowKind::Gap => {}
            RowKind::Chat {
                line,
                wrapped,
                head_w,
            } => {
                let tag = line
                    .scope
                    .as_deref()
                    .map(|s| format!("[{s}] "))
                    .unwrap_or_default();
                let head = format!("{tag}{}", line.name);
                let col = scope_color(line.scope.as_deref());
                draw_text_cosmic(
                    &mut pixmap,
                    &mut g.font_sys,
                    &mut g.swash,
                    &head,
                    10.0,
                    y,
                    font_sz,
                    true,
                    col,
                    true,
                );
                let mut bx = 10.0 + measure_width(&mut g.font_sys, &head, font_sz, true);
                for b in line.badges() {
                    let btxt = t(b);
                    let bw = measure_width(&mut g.font_sys, &btxt, badge_sz, true) + 8.0;
                    let by = y + (lh - badge_h) * 0.5;
                    fill_round_rect(&mut pixmap, bx + 4.0, by, bw, badge_h, 4.0, badge_color(b));
                    draw_text_cosmic(
                        &mut pixmap,
                        &mut g.font_sys,
                        &mut g.swash,
                        &btxt,
                        bx + 8.0,
                        by + 1.0,
                        badge_sz,
                        true,
                        [255, 255, 255, 255],
                        false,
                    );
                    bx += 4.0 + bw;
                }
                draw_text_cosmic(
                    &mut pixmap,
                    &mut g.font_sys,
                    &mut g.swash,
                    ": ",
                    bx,
                    y,
                    font_sz,
                    true,
                    col,
                    true,
                );
                for (n, part) in wrapped.iter().enumerate() {
                    let px = if n == 0 { head_w } else { 26.0 };
                    draw_text_cosmic(
                        &mut pixmap,
                        &mut g.font_sys,
                        &mut g.swash,
                        part,
                        px,
                        y + (n as f32) * lh,
                        font_sz,
                        false,
                        [245, 245, 245, 255],
                        true,
                    );
                }
            }
            RowKind::Orig { wrapped } => {
                for (n, part) in wrapped.iter().enumerate() {
                    draw_text_cosmic(
                        &mut pixmap,
                        &mut g.font_sys,
                        &mut g.swash,
                        part,
                        26.0,
                        y + (n as f32) * slh,
                        small_sz,
                        false,
                        [150, 150, 160, 255],
                        true,
                    );
                }
            }
        }
        y += rh;
    }

    upload_layered(g.hwnd, &pixmap);
    g.last_pixmap = Some(pixmap);
}

/// A timer row in two parts: who and what on the left ("Garen — R2"), the time on the right ("up at 12:34").
fn timer_parts(tv: &TimerView) -> (String, String) {
    let left = format!("{} — {}", tv.champ, tv.label);
    let right = if tv.state == "done" {
        t("READY")
    } else {
        match tv.up_at {
            Some(u) => t_fmt("up at {time}", &[("time", &fmt_timer(u))]),
            None => fmt_timer(tv.rem),
        }
    };
    (left, right)
}

/// The text cut to fit `max_w` pixels, ending in "…" when it was cut.
fn fit_text(font_sys: &mut FontSystem, text: &str, font_sz: f32, max_w: f32) -> String {
    if measure_width(font_sys, text, font_sz, true) <= max_w {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    for n in (0..chars.len()).rev() {
        let cut: String = chars[..n].iter().collect::<String>().trim_end().to_string() + "…";
        if measure_width(font_sys, &cut, font_sz, true) <= max_w {
            return cut;
        }
    }
    String::new()
}

/// The timer box: one line per timer, in a box only as wide as the longest line, lined up on the right with
/// the game clock. Each time sits against the right edge, so the times line up and stay in view: when the box
/// is too narrow, the champion and spell are shortened instead. Nothing is drawn (the window is fully
/// see-through) while no timer runs.
fn render_timer_box(g: &mut OverlayInner, mut pixmap: Pixmap, w: u32, h: u32, font_sz: f32, lh: f32) {
    const PAD: f32 = 10.0;
    const GAP: f32 = 14.0;
    let wf = w as f32;
    let shown: Vec<TimerView> = g.timers.iter().take(TIMER_BOX_ROWS as usize).cloned().collect();
    if !shown.is_empty() {
        let parts: Vec<(String, String)> = shown.iter().map(timer_parts).collect();
        let left_w = parts.iter().map(|(l, _)| measure_width(&mut g.font_sys, l, font_sz, true)).fold(0.0_f32, f32::max);
        let right_ws: Vec<f32> = parts.iter().map(|(_, r)| measure_width(&mut g.font_sys, r, font_sz, true)).collect();
        let right_w = right_ws.iter().copied().fold(0.0_f32, f32::max);
        let box_w = (left_w + GAP + right_w + 2.0 * PAD).min(wf);
        let box_h = (lh * shown.len() as f32 + 16.0).min(h as f32);
        let x0 = wf - box_w;
        let left_room = (box_w - 2.0 * PAD - GAP - right_w).max(0.0);
        let bg_alpha = (255.0 * g.opacity).round().clamp(0.0, 255.0) as u8;
        fill_round_rect(&mut pixmap, x0, 0.0, box_w, box_h, 8.0, [12, 14, 20, bg_alpha]);
        let mut y = 8.0;
        for ((tv, (left, right)), rw) in shown.iter().zip(parts).zip(right_ws) {
            let done = tv.state == "done";
            if done {
                fill_round_rect(&mut pixmap, x0 + 6.0, y, box_w - 12.0, lh, 4.0, [60, 200, 90, 110]);
            }
            let col = if done { [120, 255, 140, 255] } else { [255, 210, 90, 255] };
            let left = fit_text(&mut g.font_sys, &left, font_sz, left_room);
            draw_text_cosmic(&mut pixmap, &mut g.font_sys, &mut g.swash, &left, x0 + PAD, y, font_sz, true, col, true);
            draw_text_cosmic(&mut pixmap, &mut g.font_sys, &mut g.swash, &right, wf - PAD - rw, y, font_sz, true, col, true);
            y += lh;
        }
    }
    upload_layered(g.hwnd, &pixmap);
    g.last_pixmap = Some(pixmap);
}

fn upload_layered(hwnd: HWND, pixmap: &Pixmap) {
    let w = pixmap.width() as i32;
    let h = pixmap.height() as i32;
    unsafe {
        let hdc_screen = windows::Win32::Graphics::Gdi::GetDC(None);
        let hdc_mem = CreateCompatibleDC(hdc_screen);
        let bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let made = CreateDIBSection(hdc_mem, &bi, DIB_RGB_COLORS, &mut bits, None, 0);
        if made.is_ok() && bits.is_null() {
            // Windows made the bitmap but gave no pixels (out of GDI memory): skip this picture
            let _ = DeleteObject(made.as_ref().unwrap().clone());
        }
        if let (Ok(hbm), false) = (made, bits.is_null()) {
            let old = SelectObject(hdc_mem, hbm);
            let dst = std::slice::from_raw_parts_mut(bits as *mut u8, (w as usize) * (h as usize) * 4);
            let src = pixmap.data();
            for (d, s) in dst.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
                // tiny-skia is premultiplied RGBA; Win32 UpdateLayeredWindow expects premultiplied BGRA
                d[0] = s[2];
                d[1] = s[1];
                d[2] = s[0];
                d[3] = s[3];
            }
            // the screen reader leaves out what the app draws itself
            ld_vision::capture::note_own_paint(hwnd.0 as isize, w as usize, h as usize, src.chunks_exact(4).map(|s| s[3]));
            let size = SIZE { cx: w, cy: h };
            let pt_src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let _ = UpdateLayeredWindow(
                hwnd,
                hdc_screen,
                None,
                Some(&size),
                hdc_mem,
                Some(&pt_src),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            SelectObject(hdc_mem, old);
            let _ = DeleteObject(hbm);
        }
        let _ = DeleteDC(hdc_mem);
        windows::Win32::Graphics::Gdi::ReleaseDC(None, hdc_screen);
    }
}

// ---- CalibrationWindow

struct CalibState {
    frame: Frame,
    win_size: (i32, i32),
    a: Option<(i32, i32)>,
    b: Option<(i32, i32)>,
    on_done: Option<Box<dyn FnOnce(Option<(i32, i32, i32, i32)>) + Send>>,
    font_sys: FontSystem,
    swash: SwashCache,
}

pub fn start_calibration(
    frame: Frame,
    mon_rect: (i32, i32, i32, i32),
    on_done: impl FnOnce(Option<(i32, i32, i32, i32)>) + Send + 'static,
) -> Result<(), String> {
    let state = Arc::new(Mutex::new(CalibState {
        frame,
        win_size: (mon_rect.2, mon_rect.3),
        a: None,
        b: None,
        on_done: Some(Box::new(on_done)),
        font_sys: crate::fonts::make_font_system(),
        swash: SwashCache::new(),
    }));
    unsafe {
        let hinst = GetModuleHandleW(None).map_err(|e| format!("hmodule: {e}"))?;
        let cls_name = wide("LanguageDiffCalibrationWnd");
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(calib_wndproc),
            hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_CROSS).unwrap_or_default(),
            lpszClassName: PCWSTR(cls_name.as_ptr()),
            ..Default::default()
        };
        RegisterClassW(&wc);
        let ptr = Arc::into_raw(state) as isize;
        let title = wide("LanguageDiff Calibration");
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            PCWSTR(cls_name.as_ptr()),
            PCWSTR(title.as_ptr()),
            WS_POPUP,
            mon_rect.0,
            mon_rect.1,
            mon_rect.2,
            mon_rect.3,
            HWND::default(),
            None,
            hinst,
            Some(ptr as *const _),
        )
        .map_err(|e| format!("CreateWindowExW calib: {e}"))?;
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            mon_rect.0,
            mon_rect.1,
            mon_rect.2,
            mon_rect.3,
            SWP_SHOWWINDOW,
        );
        let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(hwnd);
    }
    Ok(())
}

unsafe extern "system" fn calib_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // a panic must not unwind into Windows: log it (the panic hook does) and let Windows handle the message
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| calib_wndproc_inner(hwnd, msg, wparam, lparam)))
        .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

unsafe fn calib_wndproc_inner(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, PAINTSTRUCT};
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowLongPtrW, SetWindowLongPtrW};

    if msg == windows::Win32::UI::WindowsAndMessaging::WM_CREATE {
        let cs = &*(lparam.0 as *const windows::Win32::UI::WindowsAndMessaging::CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWL_USERDATA, cs.lpCreateParams as isize);
    }
    let ptr = GetWindowLongPtrW(hwnd, GWL_USERDATA) as *const Mutex<CalibState>;
    if !ptr.is_null() {
        let arc = std::mem::ManuallyDrop::new(Arc::from_raw(ptr));
        match msg {
            WM_KEYDOWN => {
                if wparam.0 == 0x1B {
                    let cb = arc.lock().unwrap().on_done.take();
                    if let Some(f) = cb {
                        f(None);
                    }
                    let _ = DestroyWindow(hwnd);
                    return LRESULT(0);
                }
            }
            WM_LBUTTONDOWN => {
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let mut g = arc.lock().unwrap();
                g.a = Some((x, y));
                g.b = Some((x, y));
                let _ = InvalidateRect(hwnd, None, false);
                return LRESULT(0);
            }
            WM_MOUSEMOVE => {
                let mut g = arc.lock().unwrap();
                if g.a.is_some() {
                    let x = (lparam.0 & 0xFFFF) as i16 as i32;
                    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                    g.b = Some((x, y));
                    let _ = InvalidateRect(hwnd, None, false);
                }
                return LRESULT(0);
            }
            WM_LBUTTONUP => {
                let (rect_opt, cb) = {
                    let mut g = arc.lock().unwrap();
                    let res = if let (Some(a), Some(b)) = (g.a, g.b) {
                        let rx = a.0.min(b.0);
                        let ry = a.1.min(b.1);
                        let rw = (a.0 - b.0).abs();
                        let rh = (a.1 - b.1).abs();
                        if rw > 20 && rh > 20 {
                            let sx = g.frame.width as f64 / g.win_size.0.max(1) as f64;
                            let sy = g.frame.height as f64 / g.win_size.1.max(1) as f64;
                            Some((
                                (rx as f64 * sx) as i32,
                                (ry as f64 * sy) as i32,
                                (rw as f64 * sx) as i32,
                                (rh as f64 * sy) as i32,
                            ))
                        } else {
                            None
                        }
                    } else {
                        None
                    };
                    (res, g.on_done.take())
                };
                if let Some(f) = cb {
                    f(rect_opt);
                }
                let _ = DestroyWindow(hwnd);
                return LRESULT(0);
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                let mut g = arc.lock().unwrap();
                paint_calibration(hdc, &mut g);
                let _ = EndPaint(hwnd, &ps);
                return LRESULT(0);
            }
            WM_SETCURSOR => {
                if let Ok(cur) = LoadCursorW(None, IDC_CROSS) {
                    SetCursor(cur);
                    return LRESULT(1);
                }
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_DESTROY => {
                let _ = Arc::from_raw(ptr);
                SetWindowLongPtrW(hwnd, GWL_USERDATA, 0);
                return LRESULT(0);
            }
            _ => {}
        }
    }
    let _ = IDC_ARROW;
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

unsafe fn paint_calibration(hdc: HDC, g: &mut CalibState) {
    let w = g.win_size.0.max(1) as u32;
    let h = g.win_size.1.max(1) as u32;
    let Some(mut pixmap) = Pixmap::new(w, h) else { return };
    DRAW_SCALE.with(|c| c.set(1.0)); // this screen is laid out in physical pixels
    // Draw dimmed screenshot
    let sx = g.frame.width as f32 / w as f32;
    let sy = g.frame.height as f32 / h as f32;
    let sel = match (g.a, g.b) {
        (Some(a), Some(b)) => Some((a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1))),
        _ => None,
    };
    let data = pixmap.data_mut();
    for py in 0..h as i32 {
        let fy = ((py as f32 * sy) as usize).min(g.frame.height.saturating_sub(1));
        for px in 0..w as i32 {
            let fx = ((px as f32 * sx) as usize).min(g.frame.width.saturating_sub(1));
            let s_idx = (fy * g.frame.width + fx) * 3;
            let inside = sel
                .map(|(x0, y0, x1, y1)| px >= x0 && px <= x1 && py >= y0 && py <= y1)
                .unwrap_or(false);
            let d_idx = ((py as u32 * w + px as u32) * 4) as usize;
            let mut r = g.frame.bgr[s_idx + 2];
            let mut gr = g.frame.bgr[s_idx + 1];
            let mut b = g.frame.bgr[s_idx];
            if !inside {
                r = (r as u16 * 135 / 255) as u8;
                gr = (gr as u16 * 135 / 255) as u8;
                b = (b as u16 * 135 / 255) as u8;
            }
            data[d_idx] = r;
            data[d_idx + 1] = gr;
            data[d_idx + 2] = b;
            data[d_idx + 3] = 255;
        }
    }
    if let Some((x0, y0, x1, y1)) = sel {
        if let Some(rect) = Rect::from_xywh(x0 as f32, y0 as f32, (x1 - x0).max(1) as f32, (y1 - y0).max(1) as f32) {
            let path = PathBuilder::from_rect(rect);
            let mut paint = Paint::default();
            paint.set_color(Color::from_rgba8(255, 200, 60, 255));
            let stroke = Stroke { width: 2.0, ..Default::default() };
            pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
        }
    }
    let prompt = t("Drag a rectangle around the chat box (all chat lines).  Esc = cancel");
    let pw = measure_width(&mut g.font_sys, &prompt, 18.0, true);
    draw_text_cosmic(
        &mut pixmap,
        &mut g.font_sys,
        &mut g.swash,
        &prompt,
        ((w as f32 - pw) * 0.5).max(16.0),
        40.0,
        18.0,
        true,
        [255, 255, 255, 255],
        true,
    );

    // Blit BGRA to HDC
    let mut bgra = vec![0u8; (w * h * 4) as usize];
    for (d, s) in bgra.chunks_exact_mut(4).zip(pixmap.data().chunks_exact(4)) {
        d[0] = s[2];
        d[1] = s[1];
        d[2] = s[0];
        d[3] = 255;
    }
    let bi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w as i32,
            biHeight: -(h as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let _ = StretchDIBits(
        hdc,
        0,
        0,
        w as i32,
        h as i32,
        0,
        0,
        w as i32,
        h as i32,
        Some(bgra.as_ptr() as *const _),
        &bi,
        DIB_RGB_COLORS,
        SRCCOPY,
    );
}
