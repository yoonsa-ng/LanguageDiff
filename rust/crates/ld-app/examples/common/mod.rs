use ld_core::classify::Roster;
use ld_vision::capture::Frame;
use ld_vision::detect::ChatRegion;
use ld_vision::pipeline::{read_crop, read_crop_rows, PipelineLine};
use ld_vision::reader::{is_real, mask_diff_pct, row_profile_shifted, text_mask_for};
use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

pub fn cpu_ms() -> f64 {
    let (mut a, mut b, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
    unsafe {
        let _ = GetProcessTimes(GetCurrentProcess(), &mut a, &mut b, &mut k, &mut u);
    }
    let t = |f: FILETIME| ((f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64) as f64 / 10_000.0;
    t(k) + t(u)
}

pub fn env(k: &str, d: &str) -> String {
    std::env::var(k).unwrap_or_else(|_| d.to_string())
}

impl Default for Old {
    fn default() -> Self {
        Self { prev: None, last_full: 0.0, last_change: f64::NEG_INFINITY }
    }
}

/// The read step of 0.5.1.
#[allow(dead_code)]
pub struct Old {
    prev: Option<(Vec<u8>, usize, usize)>,
    last_full: f64,
    last_change: f64,
}

impl Old {
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn tick(&mut self, now: f64, full: &Frame, reg: &ChatRegion, rx: i32, ry: i32, pending: bool, th: Option<usize>, roster: &mut Roster) -> Option<Vec<PipelineLine>> {
        let mask = text_mask_for(full);
        let same = |p: &&(Vec<u8>, usize, usize)| p.1 == full.width && p.2 == full.height;
        let changed = self.prev.as_ref().filter(same).map(|p| mask_diff_pct(&p.0, &mask)).unwrap_or(100.0);
        let do_full = reg.guessed || now - self.last_full >= 12.0 || pending;
        if changed >= 0.08 {
            self.last_change = now;
        }
        if !(changed >= 0.08 || do_full || now - self.last_change < 8.0) {
            return None;
        }
        let shifted = self.prev.as_ref().filter(same).and_then(|p| row_profile_shifted(&p.0, &mask, full.width, full.height, reg.pitch));
        let scale = ld_vision::ocr::chat_scale(reg.pitch);
        let lines = if !do_full && shifted.unwrap_or(0) == 0 && full.height > (6.0 * reg.pitch * 1.5) as usize {
            let bot_h = (7.5 * reg.pitch).round() as usize;
            let y = full.height.saturating_sub(bot_h);
            let bot = full.crop(0, y, full.width, bot_h);
            let det_min = ((bot_h as f64) * scale * (1.0_f64).max(ld_vision::ocr::DET_MIN as f64 / (full.height.max(1) as f64 * scale))).round() as usize;
            let got = read_crop_rows(&bot, reg, rx, ry + y as i32, scale, th, Some(roster));
            if got.iter().any(|l| is_real(l, reg.no_stamps)) { got } else { read_crop(&bot, reg, rx, ry + y as i32, scale, "raw", th, Some(roster), Some(det_min)) }
        } else {
            self.last_full = now;
            let got = read_crop_rows(full, reg, rx, ry, scale, th, Some(roster));
            if got.iter().any(|l| is_real(l, reg.no_stamps)) { got } else { read_crop(full, reg, rx, ry, scale, "raw", th, Some(roster), None) }
        };
        self.prev = Some((mask, full.width, full.height));
        Some(lines)
    }
}
