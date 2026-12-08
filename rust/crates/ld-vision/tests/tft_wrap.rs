//! Opt-in: reads a picture of TFT's chat box and prints the lines, to see how wrapped lines are joined.
//! LD_TEST_IMAGE=<png> cargo test --release -p ld-vision --test tft_wrap -- --ignored --nocapture
use ld_vision::capture::Frame;
use ld_vision::detect::detect_chat;
use ld_vision::pipeline::read_crop_rows;

#[test]
#[ignore]
fn tft_wrapped_line() {
    let path = std::env::var("LD_TEST_IMAGE").expect("LD_TEST_IMAGE");
    let rgb = image::open(&path).unwrap().to_rgb8();
    let frame = Frame::from_rgb_image(&rgb);
    // the chat area in the picture: LD_REGION="x,top,bottom,pitch" (else found by the app's own search)
    let env = |s: &str| s.split(',').map(|v| v.trim().parse::<f64>().unwrap()).collect::<Vec<_>>();
    let region = match std::env::var("LD_REGION") {
        Ok(r) => {
            let v = env(&r);
            ld_vision::detect::ChatRegion {
                x: v[0] as i32,
                top: v[1] as i32,
                bottom: v[2] as i32,
                pitch: v[3],
                width: frame.width as i32 - v[0] as i32,
                guessed: false,
                no_stamps: false,
            }
        }
        Err(_) => detect_chat(&frame, None, Some(2), None, None, false).expect("no chat found"),
    };
    ld_vision::detect::set_tft(std::env::var("LD_TFT").is_ok());
    println!("region {region:?}");
    let (x, y, w, h) = region.rect(12);
    let crop = frame.crop(x, y, w, h);
    let scale = ld_vision::ocr::chat_scale(region.pitch);
    for l in read_crop_rows(&crop, &region, x as i32, y as i32, scale, Some(2), None) {
        println!("{:?} | {}", l.info.cls_str(), l.text);
    }
}
