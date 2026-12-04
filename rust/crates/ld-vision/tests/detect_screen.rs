//! Opt-in: runs chat detection on a raw BGR screen dump (7680x2160) with a given game window.
//! LD_SCREEN=<file.bgr> LD_GAME=x,y,w,h cargo test --release -p ld-vision --test detect_screen -- --ignored --nocapture
use ld_vision::capture::Frame;
use ld_vision::detect::{detect_chat, game_search_box};

#[test]
#[ignore]
fn detect_on_screen_dump() {
    let path = std::env::var("LD_SCREEN").expect("LD_SCREEN");
    let g: Vec<i32> = std::env::var("LD_GAME").expect("LD_GAME").split(',').map(|v| v.trim().parse().unwrap()).collect();
    let bgr = std::fs::read(path).unwrap();
    let screen = Frame { width: 7680, height: 2160, bgr };
    let gr = (g[0], g[1], g[2], g[3]);
    let (bx, by, bw, bh) = game_search_box(gr);
    let mut full = Frame::zeros(7680, 2160);
    full.blit_at(bx as usize, by as usize, &screen.crop(bx as usize, by as usize, bw as usize, bh as usize));
    println!("search box {:?}", (bx, by, bw, bh));
    println!("{:?}", detect_chat(&full, None, None, None, Some(gr), true));
}
