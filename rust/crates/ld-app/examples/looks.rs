//! Opt-in: what one look for the game's and the client's window costs.
use std::time::Instant;
fn t(n: &str, mut f: impl FnMut()) {
    let t0 = Instant::now();
    (0..200).for_each(|_| f());
    println!("{n:<20} {:.3} ms", t0.elapsed().as_secs_f64() * 5.0);
}
fn main() {
    use ld_win::gamewin::*;
    t("game_open", || { let _ = game_open(); });
    t("is_tft", || { let _ = is_tft(); });
    t("game_foreground", || { let _ = game_foreground(); });
    t("client_rect", || { let _ = ld_vision::lobby_win::client_rect(0, 0, None); });
    t("list_monitors", || { let _ = ld_vision::capture::list_monitors(); });
    use windows::core::w;
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetForegroundWindow};
    t("find by class", || unsafe { let _ = FindWindowW(w!("RiotWindowClass"), None); });
    t("find by title", || unsafe { let _ = FindWindowW(None, w!("League of Legends (TM) Client")); });
    t("foreground", || unsafe { let _ = GetForegroundWindow(); });
}
