use eframe::egui::{self, ColorImage, FontData, FontDefinitions, FontFamily, TextureHandle, TextureOptions};
use std::path::Path;

pub fn install_fonts(ctx: &egui::Context) {
    let mut defs = FontDefinitions::default();
    let mut added: Vec<String> = Vec::new();

    let pretendard = ld_core::app_data_dir().join("fonts").join("Pretendard-Regular.otf");
    if let Ok(bytes) = std::fs::read(&pretendard) {
        let name = "pretendard".to_string();
        defs.font_data.insert(name.clone(), FontData::from_owned(bytes));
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
        let p = win_fonts.join(file);
        if let Ok(bytes) = std::fs::read(&p) {
            defs.font_data.insert(id.to_string(), FontData::from_owned(bytes));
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
    let icon_path = ld_core::app_data_dir().join("icon.png");
    let img = image::open(icon_path).ok()?.to_rgba8();
    Some(egui::IconData {
        width: img.width(),
        height: img.height(),
        rgba: img.into_raw(),
    })
}
