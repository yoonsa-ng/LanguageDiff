//! Pictures of the chat box for bug reports ("Save chat pictures for bug reports" in the settings).
//! Only the chat box the app reads, never the rest of the screen. The newest KEEP are kept in
//! logs/chat_pics; each is noted in the log ("PIC <file>") just before the lines read from it, so a
//! report shows what was on screen next to what the app read.

use crate::logger;
use ld_vision::capture::Frame;
use std::path::PathBuf;

pub const KEEP: usize = 40;
const MAX_WIDTH: usize = 1000;

pub fn dir() -> PathBuf {
    ld_core::paths::logs_dir().join("chat_pics")
}

pub fn save(frame: &Frame) -> Option<String> {
    if frame.width == 0 || frame.height == 0 {
        return None;
    }
    let d = dir();
    if std::fs::create_dir_all(&d).is_err() {
        return None;
    }
    let mut rgb = vec![0u8; frame.width * frame.height * 3];
    for (dst, src) in rgb.chunks_exact_mut(3).zip(frame.bgr.chunks_exact(3)) {
        dst[0] = src[2];
        dst[1] = src[1];
        dst[2] = src[0];
    }
    let Some(mut img) = image::RgbImage::from_raw(frame.width as u32, frame.height as u32, rgb) else {
        return None;
    };
    if frame.width > MAX_WIDTH {
        let h = (frame.height * MAX_WIDTH / frame.width).max(1) as u32;
        img = image::imageops::resize(&img, MAX_WIDTH as u32, h, image::imageops::FilterType::Triangle);
    }
    let name = format!("{}.jpg", chrono::Local::now().format("%Y%m%d-%H%M%S-%3f"));
    let Ok(file) = std::fs::File::create(d.join(&name)) else { return None };
    let mut w = std::io::BufWriter::new(file);
    if image::codecs::jpeg::JpegEncoder::new_with_quality(&mut w, 80).encode_image(&img).is_err() {
        return None;
    }
    logger::info(&format!("PIC {name}"));
    prune(&d);
    Some(name)
}

/// The overlay picture saved next to chat picture `chat_name` ("…-123.jpg" -> "…-123 overlay.png").
pub fn overlay_path(chat_name: &str) -> PathBuf {
    dir().join(format!("{} overlay.png", chat_name.trim_end_matches(".jpg")))
}

fn prune(d: &PathBuf) {
    let Ok(rd) = std::fs::read_dir(d) else { return };
    let mut files: Vec<PathBuf> = rd
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().map(|x| x == "jpg").unwrap_or(false))
        .collect();
    if files.len() <= KEEP {
        return;
    }
    files.sort();
    for p in &files[..files.len() - KEEP] {
        let _ = std::fs::remove_file(p);
        if let Some(n) = p.file_name().and_then(|n| n.to_str()) {
            let _ = std::fs::remove_file(overlay_path(n));
        }
    }
}
