use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetForegroundWindow, GetWindowRect, IsIconic, IsWindowVisible,
};

use ld_core::lobby::{read_lines_from_fragments, OcrFragment};

use crate::capture::Frame;
use crate::ocr::ocr_fragments;

pub const CLIENT_CLASS: &str = "RCLIENT";
pub const CLIENT_TITLE: &str = "League of Legends";
pub const CHAT: (f64, f64, f64, f64) = (0.012, 0.675, 0.27, 0.925);

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn client_rect(
    mon_left: i32,
    mon_top: i32,
    mon_size: Option<(usize, usize)>,
) -> Option<(i32, i32, i32, i32)> {
    unsafe {
        let cls = wide(CLIENT_CLASS);
        let title = wide(CLIENT_TITLE);
        let hwnd: HWND = FindWindowW(PCWSTR(cls.as_ptr()), PCWSTR::null())
            .ok()
            .filter(|h| !h.is_invalid() && h.0 != std::ptr::null_mut())
            .or_else(|| {
                FindWindowW(PCWSTR::null(), PCWSTR(title.as_ptr()))
                    .ok()
                    .filter(|h| !h.is_invalid() && h.0 != std::ptr::null_mut())
            })?;
        if IsIconic(hwnd).as_bool()
            || !IsWindowVisible(hwnd).as_bool()
            || GetForegroundWindow() != hwnd
        {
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
        if x1 - x0 < 400 || y1 - y0 < 300 {
            return None;
        }
        Some((x0, y0, x1 - x0, y1 - y0))
    }
}

pub fn chat_rect(client: (i32, i32, i32, i32)) -> (i32, i32, i32, i32) {
    let (x, y, w, h) = client;
    (
        x + (w as f64 * CHAT.0) as i32,
        y + (h as f64 * CHAT.1) as i32,
        (w as f64 * (CHAT.2 - CHAT.0)) as i32,
        (h as f64 * (CHAT.3 - CHAT.1)) as i32,
    )
}

pub fn read_lines(crop: &Frame, client_h: i32, threads: Option<usize>) -> Vec<(String, String, f64)> {
    let s = (1.5 * 1080.0 / client_h.max(1) as f64).max(1.0).min(2.5);
    let img = if (s - 1.0).abs() > 1e-6 {
        crop.resize(
            (crop.width as f64 * s).round() as usize,
            (crop.height as f64 * s).round() as usize,
            true,
        )
    } else {
        crop.clone()
    };
    let Ok(frags) = ocr_fragments(&img, s, threads, None, None) else {
        return Vec::new();
    };
    let core_frags: Vec<OcrFragment> = frags
        .into_iter()
        .map(|f| OcrFragment {
            text: f.text,
            x: f.x,
            y: f.y,
            w: f.w,
            h: f.h,
            score: f.score,
        })
        .collect();
    read_lines_from_fragments(&core_frags, crop.width as f64)
}
