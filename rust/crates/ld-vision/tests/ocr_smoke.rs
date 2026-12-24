use std::time::Instant;

use ld_vision::capture::Frame;
use ld_vision::detect::{detect_chat, ChatRegion};
use ld_vision::ocr::{ocr_fragments, set_scripts};
use ld_vision::pipeline::read_crop;
use ld_vision::scoreboard::loaded_champ_names;

use windows::core::PCWSTR;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject, SelectObject,
    SetBkMode, SetTextColor, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CLEARTYPE_QUALITY,
    DIB_RGB_COLORS, DT_LEFT, DT_SINGLELINE, DrawTextW, TRANSPARENT,
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn render_chat_frame(lines: &[&str], width: usize, height: usize, start_x: i32, start_y: i32, pitch: i32) -> Frame {
    unsafe {
        let hdc = CreateCompatibleDC(None);
        let bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                biHeight: -(height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let hbm = CreateDIBSection(hdc, &bi, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
        let old_bm = SelectObject(hdc, hbm);

        // Dark background (18, 22, 26)
        let slice = std::slice::from_raw_parts_mut(bits as *mut u8, width * height * 4);
        for px in slice.chunks_exact_mut(4) {
            px[0] = 26;
            px[1] = 22;
            px[2] = 18;
            px[3] = 255;
        }

        let face = wide("Segoe UI");
        let hfont = CreateFontW(
            -14,
            0,
            0,
            0,
            600,
            0,
            0,
            0,
            0,
            0,
            0,
            CLEARTYPE_QUALITY.0 as u32,
            0,
            PCWSTR(face.as_ptr()),
        );
        let old_font = SelectObject(hdc, hfont);
        SetBkMode(hdc, TRANSPARENT);
        SetTextColor(hdc, windows::Win32::Foundation::COLORREF(0x00F0F0F0));

        for (i, line) in lines.iter().enumerate() {
            let mut wtxt: Vec<u16> = line.encode_utf16().collect();
            let y = start_y + (i as i32) * pitch;
            let mut r = RECT {
                left: start_x,
                top: y,
                right: width as i32 - 10,
                bottom: y + pitch + 10,
            };
            DrawTextW(hdc, &mut wtxt, &mut r, DT_LEFT | DT_SINGLELINE);
        }

        let mut bgr = vec![0u8; width * height * 3];
        for i in 0..width * height {
            bgr[i * 3] = slice[i * 4];
            bgr[i * 3 + 1] = slice[i * 4 + 1];
            bgr[i * 3 + 2] = slice[i * 4 + 2];
        }

        SelectObject(hdc, old_font);
        let _ = DeleteObject(hfont);
        SelectObject(hdc, old_bm);
        let _ = DeleteObject(hbm);
        let _ = DeleteDC(hdc);

        Frame { width, height, bgr }
    }
}

#[test]
fn scoreboard_icons_load() {
    let names = loaded_champ_names();
    assert!(names.len() > 160, "expected >160 champions in npz, got {}", names.len());
    assert!(names.iter().any(|n| n == "Ahri"));
    assert!(names.iter().any(|n| n == "Lee Sin"));
}

#[test]
fn ocr_detect_and_read_chat() {
    set_scripts(&[]);
    let lines = [
        "00:10 [Team] Player1 (Ahri): hola equipo",
        "00:15 Player2 (Garen): Zed used Flash",
        "00:22 [Team] Player3 (Lux): vamos baron",
        "00:28 [All] Player4 (Yasuo): gg wp",
    ];
    let frame = render_chat_frame(&lines, 1920, 1080, 28, 720, 14);

    let t0 = Instant::now();
    let region: ChatRegion = detect_chat(&frame, Some(1.5), Some(2), None, None, true)
        .expect("should detect timestamp column on synthetic 1080p frame");
    let detect_ms = t0.elapsed().as_millis();
    assert!((region.x - 28).abs() <= 12, "region.x={}", region.x);

    let (rx, ry, rw, rh) = region.rect(10);
    let crop = frame.crop(rx, ry, rw, rh);
    let t1 = Instant::now();
    let read = read_crop(&crop, &region, rx as i32, ry as i32, 3.0, "raw", Some(2), None, None);
    let read_ms = t1.elapsed().as_millis();
    println!("Rust OCR timing: detect={detect_ms}ms read={read_ms}ms lines={}", read.len());
    for l in &read {
        println!("  [{:?}] {}", l.info.cls_str(), l.text);
    }
    assert!(read.len() >= 3, "expected >=3 lines read, got {}", read.len());
    assert!(read.iter().any(|l| l.info.cls_str() == "player" && l.text.contains("hola")));
    assert!(read.iter().any(|l| l.info.cls_str() == "ping_spell"));
}

#[test]
fn ocr_latin_fragment_smoke() {
    set_scripts(&[]);
    let frame = render_chat_frame(&["Hello LanguageDiff 123"], 400, 60, 10, 15, 20);
    let up = frame.resize(1200, 180, true);
    let frags = ocr_fragments(&up, 3.0, Some(2), None, None).expect("ocr_fragments");
    let joined: String = frags.iter().map(|f| f.text.as_str()).collect::<Vec<_>>().join(" ");
    assert!(joined.contains("LanguageDiff") || joined.contains("Hello"), "got: {joined:?}");
}

#[test]
#[ignore]
fn ocr_image_env_smoke() {
    let path = std::env::var("LD_TEST_IMAGE").expect("LD_TEST_IMAGE env var required");
    let rgb = image::open(&path).expect("open LD_TEST_IMAGE").to_rgb8();
    let frame = Frame::from_rgb_image(&rgb);
    let region = ChatRegion {
        x: (frame.width as f64 * 0.05) as i32,
        top: (frame.height as f64 * 0.15) as i32,
        bottom: (frame.height as f64 * 0.85) as i32,
        pitch: 14.0,
        width: frame.width as i32,
        guessed: false,
        no_stamps: false,
        manual: false,
    };
    let read = read_crop(&frame, &region, 0, 0, 2.5, "raw", Some(2), None, None);
    println!("OCR_IMAGE_SMOKE w={} h={} lines={}", frame.width, frame.height, read.len());
    for l in &read {
        println!("  [{}] {}", l.info.cls_str(), l.text);
    }
    assert!(read.iter().any(|l| l.text.contains("testing")), "missing 'testing'");
    assert!(
        read.iter().any(|l| l.text.contains("will you be able to find it")),
        "missing 'will you be able to find it'"
    );
    assert!(
        read.iter().any(|l| l.text.contains("ojala te mueras en la vida real")),
        "missing 'ojala te mueras en la vida real'"
    );
}
