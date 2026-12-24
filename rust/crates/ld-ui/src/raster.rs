//! Draws the settings windows into plain memory, without the graphics driver (which alone keeps some 350 MB for a
//! window with a few buttons). Same picture as egui's own OpenGL painter: premultiplied colours, blended in gamma
//! space. Only what changed since the last picture is drawn again.
use egui::epaint::{ClippedShape, ImageData, ImageDelta, Mesh, Primitive, Vertex, WHITE_UV};
use egui::{ClippedPrimitive, Color32, Rect, Shape, TextureId, TexturesDelta};
use std::collections::HashMap;

/// behind everything (eframe's default, seen only where no panel is)
const CLEAR: u32 = 0x000c0c0c;

enum Pixels {
    /// how much of each pixel a letter covers
    Letters(Vec<u8>),
    Colour(Vec<Color32>),
}

struct Texture {
    w: usize,
    h: usize,
    px: Pixels,
}

impl Texture {
    fn new(image: &ImageData) -> Self {
        let [w, h] = image.size();
        let px = match image {
            ImageData::Font(f) => Pixels::Letters(f.srgba_pixels(None).map(|c| c.a()).collect()),
            ImageData::Color(c) => Pixels::Colour(c.pixels.clone()),
        };
        Self { w, h, px }
    }

    fn update(&mut self, [x0, y0]: [usize; 2], image: &ImageData) {
        let [w, h] = image.size();
        if x0 + w > self.w || y0 + h > self.h {
            return;
        }
        let new = Self::new(image);
        for y in 0..h {
            let (to, from) = ((y0 + y) * self.w + x0, y * w);
            match (&mut self.px, &new.px) {
                (Pixels::Letters(a), Pixels::Letters(b)) => a[to..to + w].copy_from_slice(&b[from..from + w]),
                (Pixels::Colour(a), Pixels::Colour(b)) => a[to..to + w].copy_from_slice(&b[from..from + w]),
                _ => return,
            }
        }
    }

    #[inline]
    fn at(&self, x: usize, y: usize) -> [f32; 4] {
        let i = y * self.w + x;
        match &self.px {
            Pixels::Letters(p) => [p[i] as f32; 4],
            Pixels::Colour(p) => p[i].to_array().map(|v| v as f32),
        }
    }

    /// The colour at (u, v), 0..1, between the four pixels around it. Values 0..255.
    fn sample(&self, u: f32, v: f32) -> [f32; 4] {
        let x = (u * self.w as f32 - 0.5).clamp(0.0, (self.w - 1) as f32);
        let y = (v * self.h as f32 - 0.5).clamp(0.0, (self.h - 1) as f32);
        let (x0, y0) = (x as usize, y as usize);
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let (a, b, c, d) = (self.at(x0, y0), self.at(x1, y0), self.at(x0, y1), self.at(x1, y1));
        std::array::from_fn(|i| {
            let top = a[i] + (b[i] - a[i]) * fx;
            let low = c[i] + (d[i] - c[i]) * fx;
            top + (low - top) * fy
        })
    }
}

/// The pictures the windows draw with (the letters, the key guide's icons), shared by all of them.
#[derive(Default)]
pub struct Textures(HashMap<TextureId, Texture>);

impl Textures {
    /// Takes over new pictures; true when the letters were laid out anew (everything has to be drawn again then).
    pub fn set(&mut self, new: &[(TextureId, ImageDelta)]) -> bool {
        let mut anew = false;
        for (id, d) in new {
            match d.pos {
                Some(pos) => {
                    if let Some(t) = self.0.get_mut(id) {
                        t.update(pos, &d.image);
                    }
                }
                None => {
                    self.0.insert(*id, Texture::new(&d.image));
                    anew = true;
                }
            }
        }
        anew
    }

    pub fn free(&mut self, d: &TexturesDelta) {
        for id in &d.free {
            self.0.remove(id);
        }
    }
}

/// Pixels from x0, y0 up to (not with) x1, y1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
}

impl Area {
    fn and(self, o: Self) -> Self {
        Self { x0: self.x0.max(o.x0), y0: self.y0.max(o.y0), x1: self.x1.min(o.x1), y1: self.y1.min(o.y1) }
    }

    pub fn is_empty(self) -> bool {
        self.x1 <= self.x0 || self.y1 <= self.y0
    }
}

/// One window's picture.
#[derive(Default)]
pub struct Canvas {
    pub w: usize,
    pub h: usize,
    /// 0x00RRGGBB, row by row from the top
    pub px: Vec<u32>,
    shapes: Vec<ClippedShape>,
    ppp: f32,
}

impl Canvas {
    /// Gives the memory back (the window is minimized): the next picture is drawn whole.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Draws the shapes; returns what changed, None when nothing did.
    pub fn draw(
        &mut self,
        ctx: &egui::Context,
        size: (usize, usize),
        ppp: f32,
        shapes: Vec<ClippedShape>,
        textures: &Textures,
        all: bool,
    ) -> Option<Area> {
        let whole = Area { x0: 0, y0: 0, x1: size.0 as i32, y1: size.1 as i32 };
        if whole.is_empty() {
            return None;
        }
        let area = if all || (self.w, self.h) != size || self.ppp != ppp {
            (self.w, self.h, self.ppp) = (size.0, size.1, ppp);
            self.px.clear();
            self.px.shrink_to(size.0 * size.1);
            self.px.resize(size.0 * size.1, CLEAR);
            whole
        } else {
            let r = changed(&self.shapes, &shapes)?;
            let a = Area {
                x0: (r.min.x * ppp).floor() as i32 - 2,
                y0: (r.min.y * ppp).floor() as i32 - 2,
                x1: (r.max.x * ppp).ceil() as i32 + 2,
                y1: (r.max.y * ppp).ceil() as i32 + 2,
            }
            .and(whole);
            if a.is_empty() {
                self.shapes = shapes;
                return None;
            }
            for y in a.y0..a.y1 {
                let row = y as usize * self.w;
                self.px[row + a.x0 as usize..row + a.x1 as usize].fill(CLEAR);
            }
            a
        };
        let part = Rect::from_min_max(
            egui::pos2(area.x0 as f32 / ppp, area.y0 as f32 / ppp),
            egui::pos2(area.x1 as f32 / ppp, area.y1 as f32 / ppp),
        );
        let seen: Vec<ClippedShape> =
            shapes.iter().filter(|s| part.intersects(bounds(&s.shape).intersect(s.clip_rect).expand(2.0))).cloned().collect();
        self.shapes = shapes;
        for ClippedPrimitive { clip_rect, primitive } in ctx.tessellate(seen, ppp) {
            let Primitive::Mesh(mesh) = primitive else { continue };
            let Some(tex) = textures.0.get(&mesh.texture_id) else { continue };
            let clip = Area {
                x0: (clip_rect.min.x * ppp).round() as i32,
                y0: (clip_rect.min.y * ppp).round() as i32,
                x1: (clip_rect.max.x * ppp).round() as i32,
                y1: (clip_rect.max.y * ppp).round() as i32,
            }
            .and(area);
            if !clip.is_empty() {
                self.mesh(&mesh, tex, ppp, clip);
            }
        }
        Some(area)
    }

    fn mesh(&mut self, mesh: &Mesh, tex: &Texture, ppp: f32, clip: Area) {
        let v = &mesh.vertices;
        let idx = &mesh.indices;
        let mut i = 0;
        while i + 2 < idx.len() {
            // a letter: two triangles, one pixel of its picture on one of the screen
            if i + 5 < idx.len() && idx[i + 3] == idx[i + 2] && idx[i + 4] == idx[i + 1] {
                let q = [idx[i], idx[i + 1], idx[i + 2], idx[i + 5]].map(|k| &v[k as usize]);
                if self.letter(q, tex, ppp, clip) {
                    i += 6;
                    continue;
                }
            }
            self.triangle([idx[i], idx[i + 1], idx[i + 2]].map(|k| &v[k as usize]), tex, ppp, clip);
            i += 3;
        }
    }

    /// Copies a letter's pixels when its quad lies on whole pixels at its own size; false when it does not.
    fn letter(&mut self, [a, b, c, d]: [&Vertex; 4], tex: &Texture, ppp: f32, clip: Area) -> bool {
        let Pixels::Letters(cover) = &tex.px else { return false };
        let upright = a.pos.y == b.pos.y && c.pos.y == d.pos.y && a.pos.x == c.pos.x && b.pos.x == d.pos.x;
        let one_colour = a.color == b.color && a.color == c.color && a.color == d.color;
        if !upright || !one_colour || a.uv.y != b.uv.y || a.uv.x != c.uv.x || d.uv.x != b.uv.x || d.uv.y != c.uv.y {
            return false;
        }
        let (tw, th) = (tex.w as f32, tex.h as f32);
        let at = [a.pos.x * ppp, a.pos.y * ppp, d.pos.x * ppp, d.pos.y * ppp];
        let from = [a.uv.x * tw, a.uv.y * th, d.uv.x * tw, d.uv.y * th];
        let whole = |f: f32| (f - f.round()).abs() < 0.02;
        if !at.iter().chain(&from).all(|f| whole(*f)) {
            return false;
        }
        let [x0, y0, x1, y1] = at.map(|f| f.round() as i32);
        let [u0, v0, u1, v1] = from.map(|f| f.round() as i32);
        if x1 - x0 != u1 - u0 || y1 - y0 != v1 - v0 || x1 <= x0 || y1 <= y0 || u0 < 0 || v0 < 0 || u1 > tex.w as i32 || v1 > tex.h as i32 {
            return false;
        }
        let r = Area { x0, y0, x1, y1 }.and(clip);
        if r.is_empty() {
            return true;
        }
        let col = a.color.to_array().map(|c| c as u32);
        for y in r.y0..r.y1 {
            let to = y as usize * self.w;
            let src = (v0 + y - y0) as usize * tex.w + (u0 + r.x0 - x0) as usize;
            let row = &mut self.px[to + r.x0 as usize..to + r.x1 as usize];
            for (p, &t) in row.iter_mut().zip(&cover[src..]) {
                if t != 0 {
                    *p = over(*p, col.map(|c| div255(c * t as u32)));
                }
            }
        }
        true
    }

    fn triangle(&mut self, tri: [&Vertex; 3], tex: &Texture, ppp: f32, clip: Area) {
        // corners in 1/256 pixels, so triangles that share an edge never draw a pixel twice or leave one out
        let fix = |f: f32| (f * ppp * 256.0).round() as i64;
        let mut p = tri.map(|v| (fix(v.pos.x), fix(v.pos.y)));
        let mut v = tri;
        let mut size = (p[1].0 - p[0].0) * (p[2].1 - p[0].1) - (p[2].0 - p[0].0) * (p[1].1 - p[0].1);
        if size == 0 {
            return;
        }
        if size < 0 {
            p.swap(1, 2);
            v.swap(1, 2);
            size = -size;
        }
        let ys = [p[0].1, p[1].1, p[2].1];
        let y0 = (((ys.iter().min().unwrap() - 128) >> 8) as i32).max(clip.y0);
        let y1 = (((ys.iter().max().unwrap() + 128) >> 8) as i32 + 1).min(clip.y1);
        if y0 >= y1 {
            return;
        }
        // edge i is across from corner i: e = a*x + b*y + c, 0 or more inside; pixels right on an edge belong to the
        // triangle left of / above it only
        let edge = |s: (i64, i64), t: (i64, i64)| {
            let (dx, dy) = (t.0 - s.0, t.1 - s.1);
            let keep = dy < 0 || (dy == 0 && dx > 0);
            (-dy, dx, dy * s.0 - dx * s.1, if keep { 0 } else { 1 })
        };
        let e = [edge(p[1], p[2]), edge(p[2], p[0]), edge(p[0], p[1])];
        let flat = v[0].color == v[1].color && v[0].color == v[2].color;
        let plain = matches!(tex.px, Pixels::Letters(_)) && v.iter().all(|v| v.uv == WHITE_UV);
        let cols = v.map(|v| v.color.to_array().map(|c| c as f32));
        let inv = 1.0 / size as f32;
        for y in y0..y1 {
            let cy = y as i64 * 256 + 128;
            let (mut x0, mut x1) = (clip.x0 as i64, clip.x1 as i64);
            for (a, b, c, least) in e {
                // a * (256 x + 128) + rest >= least
                let rest = b * cy + c + a * 128 - least;
                let step = a * 256;
                match step.signum() {
                    1 => x0 = x0.max((-rest).div_euclid(step) + ((-rest).rem_euclid(step) != 0) as i64),
                    -1 => x1 = x1.min(rest.div_euclid(-step) + 1),
                    _ if rest < 0 => x1 = x0,
                    _ => {}
                }
            }
            if x0 >= x1 {
                continue;
            }
            let at = y as usize * self.w;
            let row = &mut self.px[at + x0 as usize..at + x1 as usize];
            if flat && plain {
                let c = v[0].color.to_array().map(|c| c as u32);
                if c[3] == 255 {
                    row.fill(c[0] << 16 | c[1] << 8 | c[2]);
                } else if c != [0; 4] {
                    row.iter_mut().for_each(|p| *p = over(*p, c));
                }
                continue;
            }
            // how near each corner is, at the first pixel and from one pixel to the next
            let cx = x0 * 256 + 128;
            let mut w = e.map(|(a, b, c, _)| (a * cx + b * cy + c) as f32 * inv);
            let dw = e.map(|(a, ..)| (a * 256) as f32 * inv);
            for p in row {
                let mix = |f: [f32; 3]| f[0] * w[0] + f[1] * w[1] + f[2] * w[2];
                let mut c: [f32; 4] = std::array::from_fn(|i| mix([cols[0][i], cols[1][i], cols[2][i]]));
                if !plain {
                    let t = tex.sample(mix(v.map(|v| v.uv.x)), mix(v.map(|v| v.uv.y)));
                    c = std::array::from_fn(|i| c[i] * t[i] / 255.0);
                }
                *p = over(*p, c.map(|c| (c + 0.5).clamp(0.0, 255.0) as u32));
                w = std::array::from_fn(|i| w[i] + dw[i]);
            }
        }
    }
}

#[inline]
fn div255(v: u32) -> u32 {
    (v + 128 + ((v + 128) >> 8)) >> 8
}

/// `c` (r, g, b, a; premultiplied) over a pixel.
#[inline]
fn over(p: u32, c: [u32; 4]) -> u32 {
    let k = 255 - c[3];
    let ch = |s: u32, sh: u32| (s + div255((p >> sh & 255) * k)).min(255) << sh;
    ch(c[0], 16) | ch(c[1], 8) | ch(c[2], 0)
}

/// Everything a shape may paint on, in points.
fn bounds(s: &Shape) -> Rect {
    match s {
        Shape::Vec(v) => v.iter().fold(Rect::NOTHING, |r, s| r.union(bounds(s))),
        Shape::Text(t) if t.angle == 0.0 => {
            t.galley.rect.union(t.galley.mesh_bounds).translate(t.pos.to_vec2()).expand(2.0)
        }
        Shape::Text(_) | Shape::Callback(_) => Rect::EVERYTHING,
        Shape::Rect(r) => r.rect.expand(r.stroke.width + r.blur_width + 1.0),
        s => {
            let r = s.visual_bounding_rect();
            if r.is_negative() { r } else { r.expand(1.0) }
        }
    }
}

/// The part of the window (in points) where two lists of shapes differ, None when they are the same.
fn changed(old: &[ClippedShape], new: &[ClippedShape]) -> Option<Rect> {
    let first = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    if first == old.len() && first == new.len() {
        return None;
    }
    let last = old[first..].iter().rev().zip(new[first..].iter().rev()).take_while(|(a, b)| a == b).count();
    let (a, b) = (&old[first..old.len() - last], &new[first..new.len() - last]);
    let part = |s: &ClippedShape| bounds(&s.shape).intersect(s.clip_rect);
    let mut r = Rect::NOTHING;
    let mut add = |s: &ClippedShape| {
        let p = part(s);
        if p.is_positive() {
            r = r.union(p);
        }
    };
    if a.len() == b.len() {
        a.iter().zip(b).filter(|(a, b)| a != b).for_each(|(a, b)| {
            add(a);
            add(b);
        });
    } else {
        a.iter().chain(b).for_each(add);
    }
    Some(r)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2};

    fn letters(w: usize, h: usize) -> Texture {
        Texture { w, h, px: Pixels::Letters(vec![255; w * h]) }
    }

    fn canvas(w: usize, h: usize) -> Canvas {
        Canvas { w, h, px: vec![0; w * h], ..Default::default() }
    }

    fn vert(x: f32, y: f32, c: Color32) -> Vertex {
        Vertex { pos: pos2(x, y), uv: WHITE_UV, color: c }
    }

    /// Triangles that share corners cover every pixel exactly once: a see-through colour shows no seams.
    #[test]
    fn neighbours_share_no_pixel() {
        let c = Color32::from_rgba_premultiplied(100, 100, 100, 100);
        let whole = Area { x0: 0, y0: 0, x1: 40, y1: 40 };
        for (mx, my) in [(20.0, 20.0), (13.37, 25.5), (0.5, 39.5), (31.2, 7.77)] {
            let mut cv = canvas(40, 40);
            let mid = vert(mx, my, c);
            let k = [vert(0.0, 0.0, c), vert(40.0, 0.0, c), vert(40.0, 40.0, c), vert(0.0, 40.0, c)];
            for i in 0..4 {
                // both ways round
                let t = if i % 2 == 0 { [&k[i], &k[(i + 1) % 4], &mid] } else { [&mid, &k[(i + 1) % 4], &k[i]] };
                cv.triangle(t, &letters(4, 4), 1.0, whole);
            }
            assert!(cv.px.iter().all(|&p| p == 0x646464), "middle {mx},{my}");
        }
    }

    #[test]
    fn colours_run_from_corner_to_corner() {
        let mut cv = canvas(100, 100);
        let (a, b) = (Color32::from_rgb(0, 0, 0), Color32::from_rgb(200, 0, 0));
        let whole = Area { x0: 0, y0: 0, x1: 100, y1: 100 };
        let q = [vert(0.0, 0.0, a), vert(100.0, 0.0, b), vert(0.0, 100.0, a), vert(100.0, 100.0, b)];
        cv.triangle([&q[0], &q[1], &q[2]], &letters(4, 4), 1.0, whole);
        cv.triangle([&q[2], &q[1], &q[3]], &letters(4, 4), 1.0, whole);
        for x in 0..100usize {
            let want = 2.0 * (x as f32 + 0.5);
            for y in [0usize, 50, 99] {
                assert!(((cv.px[y * 100 + x] >> 16) as f32 - want).abs() <= 1.0);
            }
        }
    }

    /// A letter is copied to the pixel, and the slow way gives the same picture.
    #[test]
    fn letters_are_copied() {
        let mut tex = letters(8, 8);
        if let Pixels::Letters(p) = &mut tex.px {
            p.iter_mut().enumerate().for_each(|(i, v)| *v = (i * 4) as u8);
        }
        let c = Color32::from_rgb(255, 200, 100);
        let at = |x: f32, y: f32, u: f32, v: f32| Vertex { pos: pos2(x, y), uv: pos2(u / 8.0, v / 8.0), color: c };
        let q = [at(3.0, 5.0, 2.0, 1.0), at(8.0, 5.0, 7.0, 1.0), at(3.0, 11.0, 2.0, 7.0), at(8.0, 11.0, 7.0, 7.0)];
        let whole = Area { x0: 0, y0: 0, x1: 16, y1: 16 };
        let (mut fast, mut slow) = (canvas(16, 16), canvas(16, 16));
        assert!(fast.letter([&q[0], &q[1], &q[2], &q[3]], &tex, 1.0, whole));
        slow.triangle([&q[0], &q[1], &q[2]], &tex, 1.0, whole);
        slow.triangle([&q[2], &q[1], &q[3]], &tex, 1.0, whole);
        for (a, b) in fast.px.iter().zip(&slow.px) {
            for sh in [0, 8, 16] {
                assert!(((a >> sh & 255) as i32 - (b >> sh & 255) as i32).abs() <= 1, "{a:x} {b:x}");
            }
        }
    }

    /// Drawing only what changed gives the same picture as drawing it all.
    #[test]
    fn part_drawn_is_the_same_as_all() {
        let ctx = egui::Context::default();
        let (mut parts, mut tex) = (Canvas::default(), Textures::default());
        let mut n = 0;
        for step in 0..12 {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(300.0, 200.0))),
                events: vec![egui::Event::PointerMoved(pos2(20.0 + 9.0 * step as f32, 30.0 + 8.0 * step as f32))],
                time: Some(step as f64 * 0.3),
                ..Default::default()
            };
            let out = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.heading("A window");
                    let _ = ui.button("Press this");
                    ui.checkbox(&mut (step % 3 == 0), "or this");
                    ui.add(egui::Slider::new(&mut (step as f32), 0.0..=12.0));
                    if step > 5 {
                        ui.label("one more line");
                    }
                });
            });
            let anew = tex.set(&out.textures_delta.set);
            let ppp = out.pixels_per_point;
            let mut all = Canvas::default();
            all.draw(&ctx, (300, 200), ppp, out.shapes.clone(), &tex, true);
            if let Some(a) = parts.draw(&ctx, (300, 200), ppp, out.shapes, &tex, anew) {
                n += (a.x1 - a.x0 < 300) as i32;
            }
            assert!(all.px == parts.px, "step {step}");
        }
        assert!(n > 3, "drew only a part {n} times");
    }
}
