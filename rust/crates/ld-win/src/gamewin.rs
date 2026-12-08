use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetClientRect, GetForegroundWindow, GetWindowRect, IsIconic, IsWindowVisible,
};

pub const GAME_CLASS: &str = "RiotWindowClass";
pub const GAME_TITLE: &str = "League of Legends (TM) Client";

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Teamfight Tactics' own game (TFTClient-Win64-Shipping.exe): an Unreal Engine window titled "TFT".
pub const TFT_CLASS: &str = "UnrealWindow";
pub const TFT_TITLE: &str = "TFT";

fn find_window(class: Option<&str>, title: Option<&str>) -> Option<HWND> {
    let cls = class.map(wide);
    let ttl = title.map(wide);
    unsafe {
        FindWindowW(
            cls.as_ref().map(|c| PCWSTR(c.as_ptr())).unwrap_or(PCWSTR::null()),
            ttl.as_ref().map(|t| PCWSTR(t.as_ptr())).unwrap_or(PCWSTR::null()),
        )
        .ok()
        .filter(|h| !h.is_invalid() && h.0 != std::ptr::null_mut())
    }
}

/// The TFT window, found by going through the open windows: its title has spaces after "TFT", and FindWindow
/// does not find it.
fn find_tft_hwnd() -> Option<HWND> {
    use windows::Win32::Foundation::{BOOL, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetClassNameW, GetWindowTextW};
    unsafe extern "system" fn each(h: HWND, found: LPARAM) -> BOOL {
        let mut cls = [0u16; 64];
        let n = GetClassNameW(h, &mut cls) as usize;
        // a hidden one (left behind, or not shown yet) is not the game
        if String::from_utf16_lossy(&cls[..n]) == TFT_CLASS && IsWindowVisible(h).as_bool() {
            let mut title = [0u16; 64];
            let m = GetWindowTextW(h, &mut title) as usize;
            if String::from_utf16_lossy(&title[..m]).trim() == TFT_TITLE {
                *(found.0 as *mut isize) = h.0 as isize;
                return BOOL(0); // found: stop
            }
        }
        BOOL(1)
    }
    let mut found: isize = 0;
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut found as *mut isize as isize));
    }
    (found != 0).then(|| HWND(found as *mut _))
}

fn find_game_hwnd() -> Option<HWND> {
    find_window(Some(GAME_CLASS), None)
        .or_else(|| find_window(None, Some(GAME_TITLE)))
        .or_else(find_tft_hwnd)
}

/// The open game is Teamfight Tactics' own one (not League's).
pub fn is_tft() -> bool {
    find_window(Some(GAME_CLASS), None).is_none()
        && find_window(None, Some(GAME_TITLE)).is_none()
        && find_tft_hwnd().is_some()
}

pub fn game_open() -> bool {
    find_game_hwnd().is_some()
}

/// The game's window is the one in front (what the screen shows of it is the game, not something over it).
pub fn game_foreground() -> bool {
    find_game_hwnd().map(|h| unsafe { GetForegroundWindow() } == h).unwrap_or(false)
}

/// The game's picture alone, without a window frame or title bar (x, y, w, h on the monitor at
/// `mon_left`,`mon_top`): a frame's straight edges look like the game's own.
pub fn game_client_rect(mon_left: i32, mon_top: i32) -> Option<(i32, i32, i32, i32)> {
    unsafe {
        let hwnd = find_game_hwnd()?;
        if IsIconic(hwnd).as_bool() || !IsWindowVisible(hwnd).as_bool() {
            return None;
        }
        let mut r = RECT::default();
        GetClientRect(hwnd, &mut r).ok()?;
        let mut p = POINT { x: 0, y: 0 };
        if !ClientToScreen(hwnd, &mut p).as_bool() {
            return None;
        }
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        (w >= 200 && h >= 200).then_some((p.x - mon_left, p.y - mon_top, w, h))
    }
}

/// The game is open but minimized (or hidden).
pub fn game_minimized() -> bool {
    find_game_hwnd().map(|h| unsafe { IsIconic(h).as_bool() || !IsWindowVisible(h).as_bool() }).unwrap_or(false)
}

pub fn game_rect(
    mon_left: i32,
    mon_top: i32,
    mon_size: Option<(usize, usize)>,
) -> Option<(i32, i32, i32, i32)> {
    unsafe {
        let hwnd = find_game_hwnd()?;
        if IsIconic(hwnd).as_bool() || !IsWindowVisible(hwnd).as_bool() {
            return None;
        }
        let mut r = RECT::default();
        if DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut r as *mut _ as *mut _,
            std::mem::size_of::<RECT>() as u32,
        )
        .is_err()
        {
            GetWindowRect(hwnd, &mut r).ok()?;
        }
        let mut x0 = r.left - mon_left;
        let mut y0 = r.top - mon_top;
        let mut x1 = r.right - mon_left;
        let mut y1 = r.bottom - mon_top;
        if let Some((mw, mh)) = mon_size {
            x0 = x0.max(0);
            y0 = y0.max(0);
            x1 = x1.min(mw as i32);
            y1 = y1.min(mh as i32);
        }
        if x1 - x0 < 200 || y1 - y0 < 200 {
            return None;
        }
        Some((x0, y0, x1 - x0, y1 - y0))
    }
}
