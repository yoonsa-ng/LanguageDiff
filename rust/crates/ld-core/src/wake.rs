//! Lets any thread wake the app's main loop: it sleeps until something happens, instead of looking all the time.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

static WAKER: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
static ASKED: AtomicBool = AtomicBool::new(false);

/// How to wake the main loop (set once, when it starts).
pub fn set_waker(f: impl Fn() + Send + Sync + 'static) {
    let _ = WAKER.set(Box::new(f));
}

/// Something is waiting for the main loop. Call it after putting it there.
pub fn wake() {
    if let Some(f) = WAKER.get() {
        if !ASKED.swap(true, Ordering::SeqCst) {
            f();
        }
    }
}

/// The main loop is about to look at everything that waits for it.
pub fn looking() {
    ASKED.store(false, Ordering::SeqCst);
}
