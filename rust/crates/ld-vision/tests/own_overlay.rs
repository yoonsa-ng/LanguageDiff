//! The app's own overlay is left out of a screen grab: only the pixels it draws, so chat under its clear parts
//! stays readable (2026-12-18: with "hide from screen capture" off, its translations were read as chat).
use ld_vision::capture::{blank_painted, Frame};

#[test]
fn only_the_overlays_drawn_pixels_are_blanked() {
    // a 6x4 grab at screen (100, 50), all white
    let mut f = Frame { width: 6, height: 4, bgr: vec![255; 6 * 4 * 3] };
    // a 4x3 overlay at screen (103, 49): it reaches past the grab's right and top edges and draws its left column
    // and one more pixel
    let mut painted = vec![false; 4 * 3];
    for y in 0..3 {
        painted[y * 4] = true;
    }
    painted[2 * 4 + 1] = true;
    blank_painted(&mut f, 100, 50, 103, 49, 4, 3, &painted);
    let black = |x: usize, y: usize| f.bgr[(y * 6 + x) * 3..(y * 6 + x) * 3 + 3] == [0, 0, 0];
    // the overlay's rows 1 and 2 are the grab's rows 0 and 1, its column 0 the grab's column 3
    assert!(black(3, 0) && black(3, 1) && black(4, 1));
    let blacked = (0..4).flat_map(|y| (0..6).map(move |x| (x, y))).filter(|&(x, y)| black(x, y)).count();
    assert_eq!(blacked, 3, "nothing the overlay leaves clear is blanked");
}

#[test]
fn an_overlay_off_the_grab_changes_nothing() {
    let mut f = Frame { width: 4, height: 4, bgr: vec![200; 4 * 4 * 3] };
    blank_painted(&mut f, 0, 0, 500, 500, 2, 2, &[true; 4]);
    assert!(f.bgr.iter().all(|&v| v == 200));
}
