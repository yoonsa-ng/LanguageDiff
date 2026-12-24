//! The settings window and the ones it opens (recap, report, key guide), drawn by `raster`. Nothing runs between
//! two events: a frame is made when the player does something, when the app has news, or when egui asks for one.
use egui::{ImmediateViewport, ViewportBuilder, ViewportCommand, ViewportEvent, ViewportId, ViewportInfo};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{Window, WindowId};

use crate::raster::{Area, Canvas, Textures};

/// Frames follow each other no faster than this (while something moves).
const FRAME: Duration = Duration::from_millis(16);
/// Widest picture of letters egui may make (it takes this width from the start).
const LETTERS_SIDE: usize = 2048;

struct Pane {
    window: Window,
    state: egui_winit::State,
    info: ViewportInfo,
    builder: ViewportBuilder,
    canvas: Canvas,
    shown: bool,
}

impl Pane {
    fn new(ctx: &egui::Context, el: &ActiveEventLoop, id: ViewportId, builder: ViewportBuilder) -> Result<Self, String> {
        // hidden until its first picture is there; no files are dropped on it
        let b = builder.clone().with_visible(false).with_drag_and_drop(false);
        let window = egui_winit::create_window(ctx, el, &b).map_err(|e| format!("window: {e}"))?;
        let scale = window.scale_factor() as f32;
        let state = egui_winit::State::new(ctx.clone(), id, el, Some(scale), el.system_theme(), Some(LETTERS_SIDE));
        let mut info = ViewportInfo::default();
        egui_winit::update_viewport_info(&mut info, ctx, &window, true);
        Ok(Self { window, state, info, builder, canvas: Canvas::default(), shown: false })
    }

    fn minimized(&self) -> bool {
        self.window.is_minimized().unwrap_or(false)
    }

    /// Shows what a frame gave.
    fn paint(&mut self, ctx: &egui::Context, out: egui::FullOutput, textures: &RefCell<Textures>) {
        let anew = textures.borrow_mut().set(&out.textures_delta.set);
        self.state.handle_platform_output(&self.window, out.platform_output);
        if self.minimized() {
            self.canvas.clear();
        } else {
            let size = self.window.inner_size();
            let size = (size.width as usize, size.height as usize);
            if let Some(a) = self.canvas.draw(ctx, size, out.pixels_per_point, out.shapes, &textures.borrow(), anew) {
                self.show(a);
            }
        }
        textures.borrow_mut().free(&out.textures_delta);
        if !self.shown {
            self.shown = true;
            self.window.set_visible(true);
        }
    }

    /// Puts a part of the picture on the screen.
    fn show(&self, a: Area) {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::Graphics::Gdi::{
            GetDC, ReleaseDC, SetDIBitsToDevice, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
        };
        let Ok(RawWindowHandle::Win32(h)) = self.window.window_handle().map(|h| h.as_raw()) else { return };
        let (w, rows) = (self.canvas.w, (a.y1 - a.y0) as usize);
        let from = a.y0 as usize * w;
        let Some(px) = self.canvas.px.get(from..from + rows * w) else { return };
        let bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(rows as i32), // the first row is the top one
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: `px` holds the `rows` rows of `w` pixels the header describes
        unsafe {
            let hwnd = HWND(h.hwnd.get() as *mut _);
            let dc = GetDC(hwnd);
            SetDIBitsToDevice(
                dc,
                a.x0,
                a.y0,
                (a.x1 - a.x0) as u32,
                rows as u32,
                a.x0,
                0,
                0,
                rows as u32,
                px.as_ptr() as *const _,
                &bi,
                DIB_RGB_COLORS,
            );
            ReleaseDC(hwnd, dc);
        }
    }

    fn show_all(&self) {
        let (x1, y1) = (self.canvas.w as i32, self.canvas.h as i32);
        if x1 > 0 && y1 > 0 {
            self.show(Area { x0: 0, y0: 0, x1, y1 });
        }
    }
}

/// The windows the settings window opened. egui draws them from inside its own frame, so they are shared with it.
#[derive(Default)]
struct Others {
    panes: RefCell<HashMap<ViewportId, Pane>>,
    /// asked for in this frame, made after it
    wanted: RefCell<Vec<(ViewportId, ViewportBuilder)>>,
    textures: RefCell<Textures>,
}

impl Others {
    fn infos(&self, root: ViewportInfo) -> egui::ViewportIdMap<ViewportInfo> {
        let mut m: egui::ViewportIdMap<ViewportInfo> = self.panes.borrow().iter().map(|(id, p)| (*id, p.info.clone())).collect();
        m.insert(ViewportId::ROOT, root);
        m
    }

    fn draw(&self, ctx: &egui::Context, vp: ImmediateViewport<'_>, start: Instant) {
        let ImmediateViewport { ids, builder, mut viewport_ui_cb } = vp;
        let root = ctx.input(|i| i.raw.viewports.get(&ViewportId::ROOT).cloned()).unwrap_or_default();
        let input = {
            let mut panes = self.panes.borrow_mut();
            panes.get_mut(&ids.this).map(|p| {
                let (cmds, _) = p.builder.patch(builder.clone());
                egui_winit::process_viewport_commands(ctx, &mut p.info, cmds, &p.window, &mut Default::default());
                egui_winit::update_viewport_info(&mut p.info, ctx, &p.window, false);
                p.state.take_egui_input(&p.window)
            })
        };
        let known = input.is_some();
        let mut input = input.unwrap_or_else(|| egui::RawInput { viewport_id: ids.this, ..Default::default() });
        input.viewports = self.infos(root);
        input.viewports.entry(ids.this).or_default();
        input.time = Some(start.elapsed().as_secs_f64());
        let out = ctx.run(input, |ctx| viewport_ui_cb(ctx));
        if !known {
            // its window is made after this frame; the next one draws into it
            self.textures.borrow_mut().set(&out.textures_delta.set);
            self.wanted.borrow_mut().push((ids.this, builder));
            return;
        }
        if let Some(p) = self.panes.borrow_mut().get_mut(&ids.this) {
            p.info.events.clear();
            p.paint(ctx, out, &self.textures);
        }
    }
}

pub struct UiWindow {
    pub ctx: egui::Context,
    root: Pane,
    others: Rc<Others>,
    start: Instant,
    last_frame: Option<Instant>,
    /// when the next frame is due (None: when something happens)
    next: Option<Instant>,
    /// the window was closed (and the app did not object)
    pub closed: bool,
    /// the app objected to the window being closed
    pub kept_open: bool,
}

impl UiWindow {
    pub fn new(el: &ActiveEventLoop, builder: ViewportBuilder) -> Result<Self, String> {
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        let root = Pane::new(&ctx, el, ViewportId::ROOT, builder)?;
        let others = Rc::new(Others::default());
        let start = Instant::now();
        let o = others.clone();
        egui::Context::set_immediate_viewport_renderer(move |ctx, vp| o.draw(ctx, vp, start));
        Ok(Self { ctx, root, others, start, last_frame: None, next: Some(start), closed: false, kept_open: false })
    }

    pub fn minimized(&self) -> bool {
        self.root.minimized()
    }

    /// Saves the window's picture (for tests and the README).
    pub fn save_picture(&self, to: &std::path::Path) {
        let c = &self.root.canvas;
        let rgb: Vec<u8> = c.px.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]).collect();
        let _ = image::save_buffer(to, &rgb, c.w as u32, c.h as u32, image::ColorType::Rgb8);
    }

    /// Something changed: make a frame soon.
    pub fn refresh(&mut self) {
        self.next = Some(Instant::now());
    }

    /// When the next frame should be made.
    pub fn due(&self) -> Option<Instant> {
        let soonest = self.last_frame.map_or(self.start, |t| t + FRAME);
        self.next.map(|t| t.max(soonest))
    }

    /// A window event; false when it is for none of these windows.
    pub fn event(&mut self, id: WindowId, ev: &WindowEvent) -> bool {
        let mut panes = self.others.panes.borrow_mut();
        let pane = if self.root.window.id() == id { Some(&mut self.root) } else { panes.values_mut().find(|p| p.window.id() == id) };
        let Some(p) = pane else { return false };
        match ev {
            WindowEvent::RedrawRequested => {
                let size = p.window.inner_size();
                if (p.canvas.w, p.canvas.h) == (size.width as usize, size.height as usize) {
                    p.show_all();
                } else if !p.minimized() {
                    self.next = Some(Instant::now());
                }
                return true;
            }
            WindowEvent::CloseRequested => p.info.events.push(ViewportEvent::Close),
            _ => {}
        }
        if p.state.on_window_event(&p.window, ev).repaint {
            self.next = Some(Instant::now());
        }
        true
    }

    /// Makes a frame: `ui` lays the window out.
    pub fn frame(&mut self, el: &ActiveEventLoop, mut ui: impl FnMut(&egui::Context)) {
        let now = Instant::now();
        self.last_frame = Some(now);
        let r = &mut self.root;
        egui_winit::update_viewport_info(&mut r.info, &self.ctx, &r.window, false);
        let mut input = r.state.take_egui_input(&r.window);
        input.time = Some(self.start.elapsed().as_secs_f64());
        input.viewports = self.others.infos(r.info.clone());
        let closing = r.info.close_requested();
        // (one of the other windows closes when a frame no longer has it: the one after this)
        let other_closing = self.others.panes.borrow().values().any(|p| p.info.close_requested());
        let mut out = self.ctx.run(input, &mut ui);
        r.info.events.clear();

        let views = std::mem::take(&mut out.viewport_output);
        self.others.panes.borrow_mut().retain(|id, _| views.contains_key(id));
        let mut wait = Duration::MAX;
        self.kept_open = false;
        for (id, v) in views {
            wait = wait.min(v.repaint_delay);
            let none = &mut Default::default();
            if id == ViewportId::ROOT {
                self.kept_open = v.commands.iter().any(|c| matches!(c, ViewportCommand::CancelClose));
                egui_winit::process_viewport_commands(&self.ctx, &mut r.info, v.commands, &r.window, none);
            } else if let Some(p) = self.others.panes.borrow_mut().get_mut(&id) {
                egui_winit::process_viewport_commands(&self.ctx, &mut p.info, v.commands, &p.window, none);
            }
        }
        self.closed |= closing && !self.kept_open;
        r.paint(&self.ctx, out, &self.others.textures);

        for (id, builder) in self.others.wanted.take() {
            if let Ok(p) = Pane::new(&self.ctx, el, id, builder) {
                self.others.panes.borrow_mut().insert(id, p);
            }
            wait = Duration::ZERO;
        }
        if other_closing || !r.info.events.is_empty() {
            wait = Duration::ZERO; // asked to close: the next frame does
        }
        self.next = now.checked_add(wait);
    }
}

impl Drop for UiWindow {
    fn drop(&mut self) {
        // the renderer above holds the other windows
        egui::Context::set_immediate_viewport_renderer(|_, _| {});
    }
}
