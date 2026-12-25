//! Draws the key guides to pictures, without a window: every service in every language of the settings window.
//! cargo run --release -p ld-ui --example guide -- <folder>
use ld_ui::key_guide::KeyGuideState;
use ld_ui::raster::{Canvas, Textures};

fn main() {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).expect("the folder for the pictures"));
    std::fs::create_dir_all(&dir).expect("the folder can be made");
    std::thread::scope(|s| {
        // the language is one for the whole program: the services are drawn at the same time, the languages in turn
        for (lang, _) in ld_core::i18n::UI_LANGUAGES {
            ld_core::i18n::set_language(lang);
            let jobs: Vec<_> = ["azure", "google", "deepl"]
                .map(|service| {
                    let to = dir.join(format!("{service}_{lang}.png"));
                    s.spawn(move || picture(service, &to))
                })
                .into();
            jobs.into_iter().for_each(|j| j.join().expect("drawn"));
        }
    });
}

fn picture(service: &str, to: &std::path::Path) {
    let (w, h) = (640usize, 2300usize);
    let ctx = egui::Context::default();
    ctx.set_theme(egui::Theme::Dark);
    ld_ui::install_fonts(&ctx);
    let mut guide = KeyGuideState::default();
    guide.open_for(service, "");
    let (mut textures, mut canvas) = (Textures::default(), Canvas::default());
    for n in 0..5 {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w as f32, h as f32))),
            time: Some(n as f64),
            ..Default::default()
        };
        let out = ctx.run(input, |c| {
            guide.draw(c);
        });
        textures.set(&out.textures_delta.set);
        canvas.draw(&ctx, (w, h), 1.0, out.shapes, &textures, true);
        textures.free(&out.textures_delta);
    }
    let rgb: Vec<u8> = canvas.px.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]).collect();
    image::save_buffer(to, &rgb, w as u32, h as u32, image::ColorType::Rgb8).expect("saved");
}
