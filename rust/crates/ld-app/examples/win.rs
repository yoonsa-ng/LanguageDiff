//! Opt-in: the settings window alone: what it takes in memory and time, and its picture (LD_PNG=<file>).
//! LD_SETTINGS_TAB opens a tab; LD_SECS says how long it stays.
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX};
use windows::Win32::System::Threading::GetCurrentProcess;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};

#[path = "common/mod.rs"]
mod common;

fn show(n: &str) {
    unsafe {
        let mut c = PROCESS_MEMORY_COUNTERS_EX::default();
        let s = std::mem::size_of_val(&c) as u32;
        let _ = GetProcessMemoryInfo(GetCurrentProcess(), &mut c as *mut _ as *mut PROCESS_MEMORY_COUNTERS, s);
        let mb = |b: usize| b as f64 / 1048576.0;
        println!("{n:<10} private {:.1} MB, working set {:.1} MB, cpu {:.0} ms", mb(c.PrivateUsage), mb(c.WorkingSetSize), common::cpu_ms());
    }
}

struct A {
    ui: Option<(ld_ui::UiWindow, ld_ui::SettingsApp)>,
    t0: Instant,
    frames: usize,
    rounds: usize,
    end: Instant,
}

impl winit::application::ApplicationHandler for A {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        let cfg = ld_core::config::load();
        ld_core::i18n::set_language(cfg["app"]["ui_language"].as_str().unwrap_or("auto"));
        let mut vb = egui::ViewportBuilder::default().with_title("LanguageDiff window test").with_inner_size([740.0, 660.0]);
        if let Some(i) = ld_ui::load_app_icon_rgba() {
            vb = vb.with_icon(Arc::new(i));
        }
        let win = ld_ui::UiWindow::new(el, vb).unwrap();
        ld_ui::install_fonts(&win.ctx);
        let book = Arc::new(ld_core::phrases::PhraseBook::open(std::env::temp_dir().join("ld_win_test.json")));
        let (tx, _rx) = mpsc::channel();
        self.ui = Some((win, ld_ui::SettingsApp::new(cfg, book, String::new(), tx)));
        self.end = Instant::now() + Duration::from_secs_f64(common::env("LD_SECS", "4").parse().unwrap());
    }
    fn window_event(&mut self, _: &ActiveEventLoop, id: winit::window::WindowId, ev: winit::event::WindowEvent) {
        if let Some((w, _)) = &mut self.ui {
            w.event(id, &ev);
        }
    }
    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        self.rounds += 1;
        let Some((w, app)) = &mut self.ui else { return };
        if w.due().is_some_and(|t| t <= Instant::now()) {
            let t = Instant::now();
            w.frame(el, |ctx| app.frame(ctx));
            self.frames += 1;
            if self.frames <= 6 {
                println!("frame {} at {:.0} ms took {:.1} ms", self.frames, self.t0.elapsed().as_secs_f64() * 1e3, t.elapsed().as_secs_f64() * 1e3);
            }
        }
        if Instant::now() >= self.end || w.closed {
            show("open");
            println!("frames {} loop rounds {}", self.frames, self.rounds);
            if let Ok(p) = std::env::var("LD_PNG") {
                w.save_picture(std::path::Path::new(&p));
            }
            self.ui = None;
            show("closed");
            el.exit();
            return;
        }
        el.set_control_flow(ControlFlow::WaitUntil(w.due().map_or(self.end, |t| t.min(self.end))));
    }
}

fn main() {
    show("start");
    let el = EventLoop::new().unwrap();
    let now = Instant::now();
    el.run_app(&mut A { ui: None, t0: now, frames: 0, rounds: 0, end: now }).unwrap();
}
