use cosmic_text::{fontdb, FontSystem};

pub fn make_font_system() -> FontSystem {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();

    let fonts_dir = ld_core::app_data_dir().join("fonts");
    for file in [
        "Pretendard-Regular.otf",
        "Pretendard-SemiBold.otf",
        "Pretendard-Bold.otf",
    ] {
        let p = fonts_dir.join(file);
        if p.is_file() {
            let _ = db.load_font_file(&p);
        }
    }
    db.set_sans_serif_family("Segoe UI");
    FontSystem::new_with_locale_and_db("en-US".to_string(), db)
}
