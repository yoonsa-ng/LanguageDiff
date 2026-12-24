use egui::{self, ColorImage, FontData, FontDefinitions, FontFamily, TextureHandle, TextureOptions};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// A font file mapped into memory: only the parts that are used are loaded, and Windows can drop them again.
/// (Read into memory instead, each is held twice: 40 MB and more for the Chinese and Korean ones.)
fn font_file(path: &Path) -> Option<FontData> {
    static MAPPED: Mutex<Vec<(PathBuf, &'static [u8])>> = Mutex::new(Vec::new());
    let mut known = MAPPED.lock().unwrap_or_else(|e| e.into_inner());
    let bytes = match known.iter().find(|(p, _)| p == path) {
        Some((_, b)) => *b,
        None => {
            // SAFETY: the app's own fonts are held open against changes while it runs, and Windows keeps its own
            let map = unsafe { memmap2::Mmap::map(&std::fs::File::open(path).ok()?).ok()? };
            let b: &'static [u8] = Box::leak(Box::new(map));
            known.push((path.to_path_buf(), b));
            b
        }
    };
    Some(FontData::from_static(bytes))
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut defs = FontDefinitions::default();
    let mut added: Vec<String> = Vec::new();

    let pretendard = ld_core::app_data_dir().join("fonts").join("Pretendard-Regular.otf");
    if let Some(font) = font_file(&pretendard) {
        let name = "pretendard".to_string();
        defs.font_data.insert(name.clone(), font);
        added.push(name);
    }

    let win_fonts = std::env::var_os("WINDIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Windows"))
        .join("Fonts");

    for (id, file) in [
        ("segoe_ui", "segoeui.ttf"),
        ("malgun", "malgun.ttf"),
        ("msyh", "msyh.ttc"),
        ("meiryo", "meiryo.ttc"),
        ("yugothic", "YuGothR.ttc"),
    ] {
        // Microsoft YaHei already has Chinese and Japanese characters: the Japanese fonts are only a fallback
        // for PCs without it (each is 10-14 MB held in memory for as long as the app runs)
        if matches!(id, "meiryo" | "yugothic") && added.iter().any(|a| a == "msyh") {
            continue;
        }
        let p = win_fonts.join(file);
        if let Some(font) = font_file(&p) {
            defs.font_data.insert(id.to_string(), font);
            added.push(id.to_string());
        }
    }

    if !added.is_empty() {
        if let Some(list) = defs.families.get_mut(&FontFamily::Proportional) {
            for (idx, name) in added.into_iter().enumerate() {
                list.insert(idx.min(list.len()), name);
            }
        }
    }
    ctx.set_fonts(defs);
}

pub fn load_png_texture(ctx: &egui::Context, id: &str, path: &Path) -> Option<TextureHandle> {
    let img = image::open(path).ok()?.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let color = ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    Some(ctx.load_texture(id, color, TextureOptions::LINEAR))
}

pub fn load_app_icon_rgba() -> Option<egui::IconData> {
    let mut candidates = vec![ld_core::app_data_dir().join("logo_small.webp")];
    if let Some(root) = ld_core::paths::dev_repo_root() {
        candidates.push(root.join("assets").join("logo_small.webp"));
    }
    candidates.push(ld_core::app_data_dir().join("logo_ui.png"));
    for icon_path in candidates {
        if let Ok(mut img) = image::open(&icon_path) {
            if img.width() > 128 || img.height() > 128 {
                img = img.resize(128, 128, image::imageops::FilterType::Lanczos3);
            }
            let rgba = img.to_rgba8();
            return Some(egui::IconData {
                width: rgba.width(),
                height: rgba.height(),
                rgba: rgba.into_raw(),
            });
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_icon_loads_from_logo_small() {
        let icon = load_app_icon_rgba().expect("expected logo_small.webp to load");
        assert!(icon.width > 0 && icon.height > 0);
        assert_eq!(icon.rgba.len(), (icon.width * icon.height * 4) as usize);
    }
}
