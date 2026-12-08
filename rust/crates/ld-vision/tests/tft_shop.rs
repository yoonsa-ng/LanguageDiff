//! Opt-in: prints the shop-bar score of each picture in LD_SHOP_DIR (whole game window pictures).
//! LD_SHOP_DIR=<dir> cargo test --release -p ld-vision --test tft_shop -- --ignored --nocapture
use ld_vision::capture::Frame;

#[test]
#[ignore]
fn shop_scores() {
    let dir = std::env::var("LD_SHOP_DIR").expect("LD_SHOP_DIR");
    let mut paths: Vec<_> = std::fs::read_dir(&dir).unwrap().filter_map(|e| e.ok().map(|e| e.path())).collect();
    paths.sort();
    for p in paths {
        let Ok(img) = image::open(&p) else { continue };
        let f = Frame::from_rgb_image(&img.to_rgb8());
        let top = f.height * 78 / 100;
        let shop = ld_vision::detect::straight_edge_score(&f.crop(0, top, f.width, f.height - top), 0.20, 0.78);
        let tracker = ld_vision::detect::straight_edge_score(&f.crop(0, 0, f.width, f.height * 6 / 100), 0.40, 0.60);
        println!(
            "shop {shop:.2} tracker {tracker:.2} game {} {}",
            ld_vision::detect::tft_in_game_view(&f),
            p.file_name().unwrap().to_string_lossy()
        );
    }
}
