use std::io::Read;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use windows::Win32::Foundation::{BOOL, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, EnumDisplayMonitors,
    GetDC, GetDIBits, GetMonitorInfoW, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS, HDC, HMONITOR, MONITORINFO, SRCCOPY,
};

#[derive(Debug, Clone)]
pub struct Frame {
    pub width: usize,
    pub height: usize,
    pub bgr: Vec<u8>,
}

impl Frame {
    pub fn zeros(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            bgr: vec![0u8; width * height * 3],
        }
    }

    pub fn is_empty(&self) -> bool {
        self.width == 0 || self.height == 0 || self.bgr.is_empty()
    }

    pub fn crop(&self, x: usize, y: usize, w: usize, h: usize) -> Self {
        let x0 = x.min(self.width);
        let y0 = y.min(self.height);
        let cw = w.min(self.width.saturating_sub(x0));
        let ch = h.min(self.height.saturating_sub(y0));
        if cw == 0 || ch == 0 {
            return Self::zeros(0, 0);
        }
        let mut out = vec![0u8; cw * ch * 3];
        let src_stride = self.width * 3;
        let dst_stride = cw * 3;
        for row in 0..ch {
            let s_off = (y0 + row) * src_stride + x0 * 3;
            let d_off = row * dst_stride;
            out[d_off..d_off + dst_stride].copy_from_slice(&self.bgr[s_off..s_off + dst_stride]);
        }
        Self {
            width: cw,
            height: ch,
            bgr: out,
        }
    }

    pub fn blit_at(&mut self, dst_x: usize, dst_y: usize, src: &Frame) {
        let cw = src.width.min(self.width.saturating_sub(dst_x));
        let ch = src.height.min(self.height.saturating_sub(dst_y));
        let src_stride = src.width * 3;
        let dst_stride = self.width * 3;
        for row in 0..ch {
            let s_off = row * src_stride;
            let d_off = (dst_y + row) * dst_stride + dst_x * 3;
            self.bgr[d_off..d_off + cw * 3].copy_from_slice(&src.bgr[s_off..s_off + cw * 3]);
        }
    }

    pub fn resize(&self, new_w: usize, new_h: usize, cubic: bool) -> Self {
        if new_w == self.width && new_h == self.height {
            return self.clone();
        }
        if self.is_empty() || new_w == 0 || new_h == 0 {
            return Self::zeros(new_w, new_h);
        }
        if !cubic && new_w <= self.width && new_h <= self.height {
            return self.resize_area(new_w, new_h);
        }
        if cubic {
            self.resize_bicubic(new_w, new_h)
        } else {
            self.resize_bilinear(new_w, new_h)
        }
    }

    pub fn resize_bilinear(&self, new_w: usize, new_h: usize) -> Self {
        if self.is_empty() || new_w == 0 || new_h == 0 {
            return Self::zeros(new_w, new_h);
        }
        let mut out = vec![0u8; new_w * new_h * 3];
        let sx = self.width as f32 / new_w as f32;
        let sy = self.height as f32 / new_h as f32;
        // the source columns and weights are the same on every row: work them out once
        let cols: Vec<(usize, usize, f32)> = (0..new_w)
            .map(|dx| {
                let fx = ((dx as f32 + 0.5) * sx - 0.5).clamp(0.0, (self.width - 1) as f32);
                let x0 = fx as usize;
                (x0 * 3, (x0 + 1).min(self.width - 1) * 3, fx - x0 as f32)
            })
            .collect();
        let stride = self.width * 3;
        for (dy, dst) in out.chunks_exact_mut(new_w * 3).enumerate() {
            let fy = ((dy as f32 + 0.5) * sy - 0.5).clamp(0.0, (self.height - 1) as f32);
            let y0 = fy as usize;
            let wy = fy - y0 as f32;
            let r0 = &self.bgr[y0 * stride..(y0 + 1) * stride];
            let y1 = (y0 + 1).min(self.height - 1);
            let r1 = &self.bgr[y1 * stride..(y1 + 1) * stride];
            for (px, &(a, b, wx)) in dst.chunks_exact_mut(3).zip(&cols) {
                for c in 0..3 {
                    let v0 = r0[a + c] as f32 + (r0[b + c] as f32 - r0[a + c] as f32) * wx;
                    let v1 = r1[a + c] as f32 + (r1[b + c] as f32 - r1[a + c] as f32) * wx;
                    // values stay within 0..=255, so +0.5 and truncating rounds them
                    px[c] = (v0 + (v1 - v0) * wy + 0.5) as u8;
                }
            }
        }
        Self {
            width: new_w,
            height: new_h,
            bgr: out,
        }
    }

    pub fn resize_bicubic(&self, new_w: usize, new_h: usize) -> Self {
        self.resize_bicubic_rows(new_w, new_h, |_| true)
    }

    /// `resize_bicubic` with only the rows `wanted` says worked out; the others stay black.
    pub fn resize_bicubic_rows(&self, new_w: usize, new_h: usize, wanted: impl Fn(usize) -> bool) -> Self {
        if self.is_empty() || new_w == 0 || new_h == 0 {
            return Self::zeros(new_w, new_h);
        }
        // Catmull-Rom cubic interpolation matching OpenCV INTER_CUBIC (a = -0.75)
        #[inline]
        fn weight(x: f32) -> f32 {
            let a = -0.75_f32;
            let ax = x.abs();
            if ax <= 1.0 {
                ((a + 2.0) * ax - (a + 3.0)) * ax * ax + 1.0
            } else if ax < 2.0 {
                ((a * ax - 5.0 * a) * ax + 8.0 * a) * ax - 4.0 * a
            } else {
                0.0
            }
        }

        let mut out = vec![0u8; new_w * new_h * 3];
        let sx = self.width as f32 / new_w as f32;
        let sy = self.height as f32 / new_h as f32;
        let w_max = (self.width - 1) as isize;
        let h_max = (self.height - 1) as isize;
        // the 4 source columns (as byte offsets) and weights of each output column, the same on every row
        let cols: Vec<([usize; 4], [f32; 4])> = (0..new_w)
            .map(|dx| {
                let fx = (dx as f32 + 0.5) * sx - 0.5;
                let ix = fx.floor() as isize;
                let xs = [ix - 1, ix, ix + 1, ix + 2].map(|x| x.clamp(0, w_max) as usize * 3);
                let wx = [ix - 1, ix, ix + 1, ix + 2].map(|x| weight(fx - x as f32));
                (xs, wx)
            })
            .collect();

        for dy in (0..new_h).filter(|&dy| wanted(dy)) {
            let fy = (dy as f32 + 0.5) * sy - 0.5;
            let iy = fy.floor() as isize;
            let wy = [
                weight(fy - (iy - 1) as f32),
                weight(fy - iy as f32),
                weight(fy - (iy + 1) as f32),
                weight(fy - (iy + 2) as f32),
            ];
            let ys = [
                (iy - 1).clamp(0, h_max) as usize,
                iy.clamp(0, h_max) as usize,
                (iy + 1).clamp(0, h_max) as usize,
                (iy + 2).clamp(0, h_max) as usize,
            ];
            let rows = ys.map(|y| &self.bgr[y * self.width * 3..(y + 1) * self.width * 3]);
            let dst = &mut out[dy * new_w * 3..(dy + 1) * new_w * 3];
            for (px, (xs, wx)) in dst.chunks_exact_mut(3).zip(&cols) {
                let mut acc = [0.0_f32; 3];
                for ky in 0..4 {
                    let row = rows[ky];
                    let w_y = wy[ky];
                    for kx in 0..4 {
                        let w = w_y * wx[kx];
                        let idx = xs[kx];
                        acc[0] += row[idx] as f32 * w;
                        acc[1] += row[idx + 1] as f32 * w;
                        acc[2] += row[idx + 2] as f32 * w;
                    }
                }
                // clamp first (cubic overshoots), then +0.5 and truncate rounds
                px[0] = (acc[0].clamp(0.0, 255.0) + 0.5) as u8;
                px[1] = (acc[1].clamp(0.0, 255.0) + 0.5) as u8;
                px[2] = (acc[2].clamp(0.0, 255.0) + 0.5) as u8;
            }
        }
        Self {
            width: new_w,
            height: new_h,
            bgr: out,
        }
    }

    pub fn resize_area(&self, new_w: usize, new_h: usize) -> Self {
        if self.is_empty() || new_w == 0 || new_h == 0 {
            return Self::zeros(new_w, new_h);
        }
        let mut out = vec![0u8; new_w * new_h * 3];
        let sx = self.width as f32 / new_w as f32;
        let sy = self.height as f32 / new_h as f32;
        for dy in 0..new_h {
            let y0f = dy as f32 * sy;
            let y1f = ((dy + 1) as f32 * sy).min(self.height as f32);
            let y0 = y0f.floor() as usize;
            let y1 = y1f.ceil() as usize;
            for dx in 0..new_w {
                let x0f = dx as f32 * sx;
                let x1f = ((dx + 1) as f32 * sx).min(self.width as f32);
                let x0 = x0f.floor() as usize;
                let x1 = x1f.ceil() as usize;
                let mut acc = [0.0_f32; 3];
                let mut w_sum = 0.0_f32;
                for yy in y0..y1 {
                    let wy = (y1f.min((yy + 1) as f32) - y0f.max(yy as f32)).max(0.0);
                    for xx in x0..x1 {
                        let wx = (x1f.min((xx + 1) as f32) - x0f.max(xx as f32)).max(0.0);
                        let w = wx * wy;
                        let idx = (yy * self.width + xx) * 3;
                        acc[0] += self.bgr[idx] as f32 * w;
                        acc[1] += self.bgr[idx + 1] as f32 * w;
                        acc[2] += self.bgr[idx + 2] as f32 * w;
                        w_sum += w;
                    }
                }
                let d_off = (dy * new_w + dx) * 3;
                let inv = if w_sum > 0.0 { 1.0 / w_sum } else { 0.0 };
                out[d_off] = (acc[0] * inv).round().clamp(0.0, 255.0) as u8;
                out[d_off + 1] = (acc[1] * inv).round().clamp(0.0, 255.0) as u8;
                out[d_off + 2] = (acc[2] * inv).round().clamp(0.0, 255.0) as u8;
            }
        }
        Self {
            width: new_w,
            height: new_h,
            bgr: out,
        }
    }

    pub fn from_rgb_image(rgb: &image::RgbImage) -> Self {
        let w = rgb.width() as usize;
        let h = rgb.height() as usize;
        let raw = rgb.as_raw();
        let mut bgr = vec![0u8; w * h * 3];
        for i in 0..w * h {
            bgr[i * 3] = raw[i * 3 + 2];
            bgr[i * 3 + 1] = raw[i * 3 + 1];
            bgr[i * 3 + 2] = raw[i * 3];
        }
        Self {
            width: w,
            height: h,
            bgr,
        }
    }

    /// OpenCV-compatible HSV per pixel: H in 0..=179, S in 0..=255, V in 0..=255.
    pub fn to_hsv(&self) -> Vec<u8> {
        let mut out = vec![0u8; self.width * self.height * 3];
        for i in 0..self.width * self.height {
            let b = self.bgr[i * 3] as f32;
            let g = self.bgr[i * 3 + 1] as f32;
            let r = self.bgr[i * 3 + 2] as f32;
            let max = r.max(g).max(b);
            let min = r.min(g).min(b);
            let diff = max - min;
            let v = max.round() as u8;
            let s = if max > 0.0 {
                ((diff / max) * 255.0).round() as u8
            } else {
                0
            };
            let h = if diff == 0.0 {
                0.0
            } else if max == r {
                60.0 * (g - b) / diff
            } else if max == g {
                120.0 + 60.0 * (b - r) / diff
            } else {
                240.0 + 60.0 * (r - g) / diff
            };
            let h_deg = if h < 0.0 { h + 360.0 } else { h };
            out[i * 3] = (h_deg / 2.0).round().clamp(0.0, 179.0) as u8;
            out[i * 3 + 1] = s;
            out[i * 3 + 2] = v;
        }
        out
    }

    pub fn to_gray(&self) -> Vec<u8> {
        let mut out = vec![0u8; self.width * self.height];
        for i in 0..self.width * self.height {
            let b = self.bgr[i * 3] as f32;
            let g = self.bgr[i * 3 + 1] as f32;
            let r = self.bgr[i * 3 + 2] as f32;
            out[i] = (0.114 * b + 0.587 * g + 0.299 * r).round().clamp(0.0, 255.0) as u8;
        }
        out
    }
}

pub fn dilate_u8_rect(src: &[u8], w: usize, h: usize, kw: usize, kh: usize) -> Vec<u8> {
    if w == 0 || h == 0 {
        return Vec::new();
    }
    let rx = (kw / 2) as isize;
    let ry = (kh / 2) as isize;
    let rx_hi = (kw as isize) - 1 - rx;
    let ry_hi = (kh as isize) - 1 - ry;
    // Separable horizontal then vertical max
    let mut horiz = vec![0u8; w * h];
    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            let x0 = (x as isize - rx).max(0) as usize;
            let x1 = (x as isize + rx_hi).min((w - 1) as isize) as usize;
            let mut m = 0u8;
            for xx in x0..=x1 {
                m = m.max(src[row + xx]);
            }
            horiz[row + x] = m;
        }
    }
    let mut out = vec![0u8; w * h];
    for y in 0..h {
        let y0 = (y as isize - ry).max(0) as usize;
        let y1 = (y as isize + ry_hi).min((h - 1) as isize) as usize;
        for x in 0..w {
            let mut m = 0u8;
            for yy in y0..=y1 {
                m = m.max(horiz[yy * w + x]);
            }
            out[y * w + x] = m;
        }
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonitorRect {
    pub left: i32,
    pub top: i32,
    pub width: usize,
    pub height: usize,
}

unsafe extern "system" fn enum_mon_cb(
    hmon: HMONITOR,
    _hdc: HDC,
    _lprect: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    let list = &mut *(lparam.0 as *mut Vec<MonitorRect>);
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if GetMonitorInfoW(hmon, &mut mi).as_bool() {
        let r = mi.rcMonitor;
        list.push(MonitorRect {
            left: r.left,
            top: r.top,
            width: (r.right - r.left).max(1) as usize,
            height: (r.bottom - r.top).max(1) as usize,
        });
    }
    BOOL(1)
}

pub fn list_monitors() -> Vec<MonitorRect> {
    let mut list = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(enum_mon_cb), LPARAM(&mut list as *mut _ as isize));
    }
    if list.is_empty() {
        list.push(MonitorRect {
            left: 0,
            top: 0,
            width: 1920,
            height: 1080,
        });
    }
    list
}

/// What one of the app's own windows last drew: which pixels it paints (alpha above 0), row by row.
struct OwnPaint {
    hwnd: isize,
    width: usize,
    height: usize,
    painted: Vec<bool>,
}

fn own_paints() -> &'static Mutex<Vec<OwnPaint>> {
    static PAINTS: std::sync::OnceLock<Mutex<Vec<OwnPaint>>> = std::sync::OnceLock::new();
    PAINTS.get_or_init(Default::default)
}

/// The overlay tells the screen reader what it just drew (its alpha, `width` x `height`), so a screen grab can
/// leave it out: with "hide from screen capture" off, the app would otherwise read its own translations as chat
/// (2026-12-18: "chat moved" onto the overlay for two minutes).
pub fn note_own_paint(hwnd: isize, width: usize, height: usize, alpha: impl Iterator<Item = u8>) {
    let painted: Vec<bool> = alpha.map(|a| a > 0).collect();
    if painted.len() != width * height {
        return;
    }
    let mut all = own_paints().lock().unwrap();
    all.retain(|p| p.hwnd != hwnd);
    all.push(OwnPaint { hwnd, width, height, painted });
}

/// Black out, in `frame` (grabbed with its top left at screen `fx`, `fy`), the pixels a window at screen `wx`, `wy`
/// paints. Only what it draws: chat seen through its clear parts stays readable.
pub fn blank_painted(frame: &mut Frame, fx: i32, fy: i32, wx: i32, wy: i32, width: usize, height: usize, painted: &[bool]) {
    let x0 = wx.max(fx);
    let y0 = wy.max(fy);
    let x1 = (wx + width as i32).min(fx + frame.width as i32);
    let y1 = (wy + height as i32).min(fy + frame.height as i32);
    for y in y0..y1 {
        for x in x0..x1 {
            if painted[(y - wy) as usize * width + (x - wx) as usize] {
                let i = ((y - fy) as usize * frame.width + (x - fx) as usize) * 3;
                frame.bgr[i..i + 3].fill(0);
            }
        }
    }
}

/// Leave the app's own windows out of a screen grab, where Windows does not already (hidden from capture).
fn blank_own_windows(frame: &mut Frame, fx: i32, fy: i32) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowDisplayAffinity, GetWindowRect, IsWindowVisible};
    let all = own_paints().lock().unwrap();
    for p in all.iter() {
        let hwnd = HWND(p.hwnd as *mut _);
        unsafe {
            if !IsWindowVisible(hwnd).as_bool() {
                continue;
            }
            let mut aff = 0u32;
            if GetWindowDisplayAffinity(hwnd, &mut aff).is_ok() && aff != 0 {
                continue;
            }
            let mut r = RECT::default();
            if GetWindowRect(hwnd, &mut r).is_err()
                || (r.right - r.left) as usize != p.width
                || (r.bottom - r.top) as usize != p.height
            {
                continue;
            }
            blank_painted(frame, fx, fy, r.left, r.top, p.width, p.height, &p.painted);
        }
    }
}

pub trait FrameSource: Send + Sync {
    fn size(&self) -> (usize, usize);
    fn left_top(&self) -> (i32, i32) {
        (0, 0)
    }
    fn grab(&self, rect: Option<(usize, usize, usize, usize)>) -> Frame;
    fn is_ended(&self) -> bool {
        false
    }
    fn video_time(&self) -> Option<f64> {
        None
    }
    /// Looks at the screen's size and place again; true when they changed (a new resolution, a moved screen).
    fn refresh(&self) -> bool {
        false
    }
}

pub struct ScreenSource {
    pub monitor_index: usize,
    rect: Mutex<MonitorRect>,
}

fn monitor_rect(monitor: usize) -> MonitorRect {
    let mons = list_monitors();
    mons[monitor.saturating_sub(1).min(mons.len().saturating_sub(1))]
}

impl ScreenSource {
    pub fn new(monitor: usize) -> Self {
        Self { monitor_index: monitor, rect: Mutex::new(monitor_rect(monitor)) }
    }

    fn rect(&self) -> MonitorRect {
        *self.rect.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl FrameSource for ScreenSource {
    fn size(&self) -> (usize, usize) {
        let m = self.rect();
        (m.width, m.height)
    }

    fn left_top(&self) -> (i32, i32) {
        let m = self.rect();
        (m.left, m.top)
    }

    fn refresh(&self) -> bool {
        let now = monitor_rect(self.monitor_index);
        let mut g = self.rect.lock().unwrap_or_else(|e| e.into_inner());
        let changed = *g != now;
        *g = now;
        changed
    }

    fn grab(&self, rect: Option<(usize, usize, usize, usize)>) -> Frame {
        let m = self.rect();
        let (x, y, w, h) = rect.unwrap_or((0, 0, m.width, m.height));
        if w == 0 || h == 0 {
            return Frame::zeros(0, 0);
        }
        unsafe {
            let hdc_screen = GetDC(None);
            let hdc_mem = CreateCompatibleDC(hdc_screen);
            let hbm = CreateCompatibleBitmap(hdc_screen, w as i32, h as i32);
            let old = SelectObject(hdc_mem, hbm);
            let _ = BitBlt(
                hdc_mem,
                0,
                0,
                w as i32,
                h as i32,
                hdc_screen,
                m.left + x as i32,
                m.top + y as i32,
                SRCCOPY,
            );
            let mut bi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w as i32,
                    biHeight: -(h as i32), // top-down
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bgra = vec![0u8; w * h * 4];
            GetDIBits(
                hdc_mem,
                hbm,
                0,
                h as u32,
                Some(bgra.as_mut_ptr() as *mut _),
                &mut bi,
                DIB_RGB_COLORS,
            );
            SelectObject(hdc_mem, old);
            let _ = DeleteObject(hbm);
            let _ = DeleteDC(hdc_mem);
            ReleaseDC(None, hdc_screen);

            let mut bgr = vec![0u8; w * h * 3];
            for i in 0..w * h {
                bgr[i * 3] = bgra[i * 4];
                bgr[i * 3 + 1] = bgra[i * 4 + 1];
                bgr[i * 3 + 2] = bgra[i * 4 + 2];
            }
            let mut frame = Frame {
                width: w,
                height: h,
                bgr,
            };
            blank_own_windows(&mut frame, m.left + x as i32, m.top + y as i32);
            frame
        }
    }
}

pub struct VideoSource {
    pub size: (usize, usize),
    pub start: f64,
    t0: Instant,
    frame: Arc<Mutex<Option<Frame>>>,
    ended: Arc<std::sync::atomic::AtomicBool>,
    child: Arc<Mutex<Option<Child>>>,
}

fn find_ffmpeg_tool(name: &str) -> PathBuf {
    if let Some(home) = std::env::var_os("USERPROFILE") {
        let p = PathBuf::from(home)
            .join("AppData")
            .join("Local")
            .join("Microsoft")
            .join("WinGet")
            .join("Links")
            .join(name);
        if p.is_file() {
            return p;
        }
    }
    PathBuf::from(name)
}

impl VideoSource {
    pub fn new(path: &str, start: f64, fps: u32) -> Result<Self, String> {
        let ffprobe = find_ffmpeg_tool("ffprobe.exe");
        let probe = Command::new(&ffprobe)
            .args([
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=width,height",
                "-of",
                "csv=p=0",
                path,
            ])
            .output()
            .map_err(|e| format!("ffprobe failed: {e}"))?;
        let out_str = String::from_utf8_lossy(&probe.stdout);
        let parts: Vec<&str> = out_str.trim().split(',').collect();
        if parts.len() < 2 {
            return Err(format!("could not probe video size from {path}"));
        }
        let w: usize = parts[0].trim().parse().map_err(|e| format!("width: {e}"))?;
        let h: usize = parts[1].trim().parse().map_err(|e| format!("height: {e}"))?;

        let ffmpeg = find_ffmpeg_tool("ffmpeg.exe");
        let mut child = Command::new(&ffmpeg)
            .args([
                "-re",
                "-ss",
                &start.to_string(),
                "-i",
                path,
                "-vf",
                &format!("fps={fps}"),
                "-f",
                "rawvideo",
                "-pix_fmt",
                "bgr24",
                "-loglevel",
                "error",
                "-",
            ])
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| format!("ffmpeg failed: {e}"))?;

        let mut stdout = child.stdout.take().ok_or("no ffmpeg stdout")?;
        let frame = Arc::new(Mutex::new(None));
        let ended = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let f_c = frame.clone();
        let e_c = ended.clone();
        std::thread::spawn(move || {
            let n = w * h * 3;
            let mut buf = vec![0u8; n];
            loop {
                let mut read = 0;
                while read < n {
                    match stdout.read(&mut buf[read..]) {
                        Ok(0) | Err(_) => {
                            e_c.store(true, std::sync::atomic::Ordering::Relaxed);
                            return;
                        }
                        Ok(k) => read += k,
                    }
                }
                *f_c.lock().unwrap() = Some(Frame {
                    width: w,
                    height: h,
                    bgr: buf.clone(),
                });
            }
        });

        while frame.lock().unwrap().is_none() && !ended.load(std::sync::atomic::Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        Ok(Self {
            size: (w, h),
            start,
            t0: Instant::now(),
            frame,
            ended,
            child: Arc::new(Mutex::new(Some(child))),
        })
    }
}

impl Drop for VideoSource {
    fn drop(&mut self) {
        if let Some(mut c) = self.child.lock().unwrap().take() {
            let _ = c.kill();
        }
    }
}

impl FrameSource for VideoSource {
    fn size(&self) -> (usize, usize) {
        self.size
    }

    fn grab(&self, rect: Option<(usize, usize, usize, usize)>) -> Frame {
        let guard = self.frame.lock().unwrap();
        let Some(ref f) = *guard else {
            return Frame::zeros(0, 0);
        };
        match rect {
            Some((x, y, w, h)) => f.crop(x, y, w, h),
            None => f.clone(),
        }
    }

    fn is_ended(&self) -> bool {
        self.ended.load(std::sync::atomic::Ordering::Relaxed)
    }

    fn video_time(&self) -> Option<f64> {
        Some(self.start + self.t0.elapsed().as_secs_f64())
    }
}
