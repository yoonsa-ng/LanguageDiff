use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::sync::OnceLock;
use zip::ZipArchive;

use ld_core::timers::level_at;

use crate::capture::Frame;
use crate::ocr::{get_ocr, get_rec, models_dir};

pub const MIN_SCORE: f64 = 0.85;
pub const MIN_MARGIN: f64 = 0.1;
pub const HIST_W: f64 = 0.5;
pub const AREA: (f64, f64, f64, f64) = (0.18, 0.22, 0.66, 0.70);

struct IconsDb {
    s: usize,
    mask: Vec<bool>,
    names: Vec<String>,
    templates: HashMap<String, (Vec<Vec<f32>>, Vec<Vec<f32>>, Vec<Vec<f32>>)>,
}

#[derive(Debug)]
struct NpyData {
    descr: String,
    shape: Vec<usize>,
    payload: Vec<u8>,
}

fn parse_npy(bytes: &[u8]) -> Result<NpyData, String> {
    if bytes.len() < 10 || &bytes[..6] != b"\x93NUMPY" {
        return Err("invalid npy magic".to_string());
    }
    let major = bytes[6];
    let (hdr_len, off) = if major == 1 {
        (u16::from_le_bytes([bytes[8], bytes[9]]) as usize, 10)
    } else {
        (u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize, 12)
    };
    let hdr = std::str::from_utf8(&bytes[off..off + hdr_len]).map_err(|e| format!("npy hdr: {e}"))?;
    let descr = extract_quoted(hdr, "descr").ok_or("missing descr")?;
    let shape_str = extract_parens(hdr, "shape").ok_or("missing shape")?;
    let shape: Vec<usize> = shape_str
        .split(',')
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| s.parse::<usize>().map_err(|e| e.to_string()))
        .collect::<Result<_, _>>()?;
    Ok(NpyData {
        descr,
        shape,
        payload: bytes[off + hdr_len..].to_vec(),
    })
}

fn extract_quoted(hdr: &str, key: &str) -> Option<String> {
    let needle = format!("'{key}':");
    let idx = hdr.find(&needle)?;
    let rest = &hdr[idx + needle.len()..];
    let q = rest.find('\'')?;
    let r2 = &rest[q + 1..];
    let q2 = r2.find('\'')?;
    Some(r2[..q2].to_string())
}

fn extract_parens(hdr: &str, key: &str) -> Option<String> {
    let needle = format!("'{key}':");
    let idx = hdr.find(&needle)?;
    let rest = &hdr[idx + needle.len()..];
    let p1 = rest.find('(')?;
    let r2 = &rest[p1 + 1..];
    let p2 = r2.find(')')?;
    Some(r2[..p2].to_string())
}

fn build_mask(s: usize) -> Vec<bool> {
    let mut mask = vec![false; s * s];
    let half = s as f64 * 0.5 - 0.5;
    let r2 = (s as f64 * 0.45).powi(2);
    let cut = s as f64 * 0.62;
    for y in 0..s {
        for x in 0..s {
            let dx = x as f64 - half;
            let dy = y as f64 - half;
            let in_circle = dx * dx + dy * dy <= r2;
            let in_badge = (x as f64) > cut && (y as f64) > cut;
            mask[y * s + x] = in_circle && !in_badge;
        }
    }
    mask
}

fn portrait_vec(rgb: &[u8], mask: &[bool]) -> Vec<f32> {
    let mut vals: Vec<[f32; 3]> = Vec::new();
    let mut mean = [0.0_f32; 3];
    for (i, &m) in mask.iter().enumerate() {
        if m {
            let px = [
                rgb[i * 3] as f32,
                rgb[i * 3 + 1] as f32,
                rgb[i * 3 + 2] as f32,
            ];
            mean[0] += px[0];
            mean[1] += px[1];
            mean[2] += px[2];
            vals.push(px);
        }
    }
    let cnt = vals.len().max(1) as f32;
    mean[0] /= cnt;
    mean[1] /= cnt;
    mean[2] /= cnt;
    let mut flat = Vec::with_capacity(vals.len() * 3);
    let mut norm2 = 0.0_f32;
    for px in vals {
        for c in 0..3 {
            let v = px[c] - mean[c];
            norm2 += v * v;
            flat.push(v);
        }
    }
    let denom = norm2.sqrt() + 1e-6;
    for v in &mut flat {
        *v /= denom;
    }
    flat
}

fn portrait_grey_rgb(rgb: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; rgb.len()];
    for i in 0..rgb.len() / 3 {
        let m = ((rgb[i * 3] as f32 + rgb[i * 3 + 1] as f32 + rgb[i * 3 + 2] as f32) / 3.0)
            .round()
            .clamp(0.0, 255.0) as u8;
        out[i * 3] = m;
        out[i * 3 + 1] = m;
        out[i * 3 + 2] = m;
    }
    out
}

fn portrait_hist(rgb: &[u8], s: usize, mask: &[bool]) -> Vec<f32> {
    // Convert RGB to Frame BGR to reuse exact HSV conversion
    let mut bgr = vec![0u8; rgb.len()];
    for i in 0..rgb.len() / 3 {
        bgr[i * 3] = rgb[i * 3 + 2];
        bgr[i * 3 + 1] = rgb[i * 3 + 1];
        bgr[i * 3 + 2] = rgb[i * 3];
    }
    let f = Frame {
        width: s,
        height: s,
        bgr,
    };
    let hsv = f.to_hsv();
    let mut hist = vec![0.0_f32; 12 * 4];
    for (i, &m) in mask.iter().enumerate() {
        if m {
            let h = hsv[i * 3] as usize;
            let sat = hsv[i * 3 + 1] as usize;
            let hb = (h * 12 / 180).min(11);
            let sb = (sat * 4 / 256).min(3);
            hist[hb * 4 + sb] += 1.0;
        }
    }
    let norm = hist.iter().map(|x| x * x).sum::<f32>().sqrt() + 1e-6;
    for v in &mut hist {
        *v /= norm;
    }
    hist
}

fn is_grey_portrait(rgb: &[u8], s: usize, mask: &[bool]) -> bool {
    let mut bgr = vec![0u8; rgb.len()];
    for i in 0..rgb.len() / 3 {
        bgr[i * 3] = rgb[i * 3 + 2];
        bgr[i * 3 + 1] = rgb[i * 3 + 1];
        bgr[i * 3 + 2] = rgb[i * 3];
    }
    let f = Frame {
        width: s,
        height: s,
        bgr,
    };
    let hsv = f.to_hsv();
    let mut sats: Vec<u8> = mask
        .iter()
        .enumerate()
        .filter_map(|(i, &m)| if m { Some(hsv[i * 3 + 1]) } else { None })
        .collect();
    if sats.is_empty() {
        return false;
    }
    sats.sort();
    (sats[sats.len() / 2] as f64) < 25.0
}

fn icons_db() -> &'static IconsDb {
    static DB: OnceLock<IconsDb> = OnceLock::new();
    DB.get_or_init(|| {
        let p = ld_core::app_data_dir().join("champ_icons.npz");
        let file = std::fs::File::open(&p).unwrap_or_else(|e| panic!("open {}: {e}", p.display()));
        let mut zw = ZipArchive::new(file).expect("npz zip");

        let mut names_bytes = Vec::new();
        zw.by_name("names.npy")
            .expect("names.npy")
            .read_to_end(&mut names_bytes)
            .unwrap();
        let names_npy = parse_npy(&names_bytes).expect("parse names.npy");

        let mut icons_bytes = Vec::new();
        zw.by_name("icons.npy")
            .expect("icons.npy")
            .read_to_end(&mut icons_bytes)
            .unwrap();
        let icons_npy = parse_npy(&icons_bytes).expect("parse icons.npy");

        let n_items = names_npy.shape[0];
        let mut owners = Vec::with_capacity(n_items);
        if names_npy.descr.contains('U') {
            let chars_per: usize = names_npy
                .descr
                .trim_start_matches('<')
                .trim_start_matches('|')
                .trim_start_matches('U')
                .parse()
                .unwrap();
            let stride = chars_per * 4;
            for i in 0..n_items {
                let chunk = &names_npy.payload[i * stride..(i + 1) * stride];
                let mut s = String::new();
                for c_bytes in chunk.chunks_exact(4) {
                    let code = u32::from_le_bytes(c_bytes.try_into().unwrap());
                    if code == 0 {
                        break;
                    }
                    if let Some(ch) = char::from_u32(code) {
                        s.push(ch);
                    }
                }
                owners.push(s);
            }
        } else {
            let bytes_per: usize = names_npy
                .descr
                .trim_start_matches('|')
                .trim_start_matches('S')
                .parse()
                .unwrap();
            for i in 0..n_items {
                let chunk = &names_npy.payload[i * bytes_per..(i + 1) * bytes_per];
                let end = chunk.iter().position(|&b| b == 0).unwrap_or(chunk.len());
                owners.push(String::from_utf8_lossy(&chunk[..end]).to_string());
            }
        }

        let s = icons_npy.shape[1];
        let mask = build_mask(s);
        let icon_stride = s * s * 3;
        let mut grouped: HashMap<String, Vec<usize>> = HashMap::new();
        for (i, owner) in owners.iter().enumerate() {
            grouped.entry(owner.clone()).or_default().push(i);
        }
        let mut names: Vec<String> = grouped.keys().cloned().collect();
        names.sort();

        let mut templates = HashMap::new();
        for (champ, idxs) in grouped {
            let mut vecs = Vec::with_capacity(idxs.len());
            let mut gvecs = Vec::with_capacity(idxs.len());
            let mut hists = Vec::with_capacity(idxs.len());
            for i in idxs {
                let rgb = &icons_npy.payload[i * icon_stride..(i + 1) * icon_stride];
                vecs.push(portrait_vec(rgb, &mask));
                let g = portrait_grey_rgb(rgb);
                gvecs.push(portrait_vec(&g, &mask));
                hists.push(portrait_hist(rgb, s, &mask));
            }
            templates.insert(champ, (vecs, gvecs, hists));
        }

        IconsDb {
            s,
            mask,
            names,
            templates,
        }
    })
}

pub fn loaded_champ_names() -> &'static [String] {
    &icons_db().names
}

pub fn area_rect(game: (i32, i32, i32, i32)) -> (i32, i32, i32, i32) {
    let (x, y, w, h) = game;
    (
        x + (w as f64 * AREA.0) as i32,
        y + (h as f64 * AREA.1) as i32,
        (w as f64 * (AREA.2 - AREA.0)) as i32,
        (h as f64 * (AREA.3 - AREA.1)) as i32,
    )
}

/// Gradient Hough circle finder matching OpenCV HOUGH_GRADIENT thresholds for scoreboard portraits.
pub fn find_portraits(img: &Frame, ref_h: Option<usize>) -> Vec<(i32, i32, i32)> {
    let h_ref = ref_h.unwrap_or(img.height);
    let s = 0.5_f64;
    let sw = ((img.width as f64 * s) as usize).max(1);
    let sh = ((img.height as f64 * s) as usize).max(1);
    let small = img.resize_area(sw, sh);
    let gray = small.to_gray();
    // 3x3 median blur
    let mut blurred = vec![0u8; sw * sh];
    for y in 0..sh {
        for x in 0..sw {
            let mut nb = [0u8; 9];
            let mut idx = 0;
            for dy in -1isize..=1 {
                let yy = (y as isize + dy).clamp(0, sh as isize - 1) as usize;
                for dx in -1isize..=1 {
                    let xx = (x as isize + dx).clamp(0, sw as isize - 1) as usize;
                    nb[idx] = gray[yy * sw + xx];
                    idx += 1;
                }
            }
            nb.sort();
            blurred[y * sw + x] = nb[4];
        }
    }

    let min_dist = ((h_ref as f64 * 0.025 * s) as usize).max(8) as f64;
    let min_r = ((h_ref as f64 * 0.012 * s) as usize).max(6);
    let max_r = ((h_ref as f64 * 0.045 * s) as usize).max(min_r + 1);

    // Sobel gradients + Canny-like strong edge vote for centers
    let mut gx = vec![0.0_f32; sw * sh];
    let mut gy = vec![0.0_f32; sw * sh];
    let mut edges: Vec<(usize, usize)> = Vec::new();
    for y in 1..sh.saturating_sub(1) {
        for x in 1..sw.saturating_sub(1) {
            let p = |yy: usize, xx: usize| blurred[yy * sw + xx] as f32;
            let dx = -p(y - 1, x - 1) + p(y - 1, x + 1)
                - 2.0 * p(y, x - 1) + 2.0 * p(y, x + 1)
                - p(y + 1, x - 1) + p(y + 1, x + 1);
            let dy = -p(y - 1, x - 1) - 2.0 * p(y - 1, x) - p(y - 1, x + 1)
                + p(y + 1, x - 1) + 2.0 * p(y + 1, x) + p(y + 1, x + 1);
            let mag = (dx * dx + dy * dy).sqrt();
            if mag > 120.0 {
                gx[y * sw + x] = dx / mag;
                gy[y * sw + x] = dy / mag;
                edges.push((x, y));
            }
        }
    }
    if edges.is_empty() {
        return Vec::new();
    }

    let mut accum = vec![0u32; sw * sh];
    for &(ex, ey) in &edges {
        let ux = gx[ey * sw + ex];
        let uy = gy[ey * sw + ex];
        for r in min_r..=max_r {
            for sign in [-1.0_f32, 1.0_f32] {
                let cx = (ex as f32 + sign * r as f32 * ux).round() as isize;
                let cy = (ey as f32 + sign * r as f32 * uy).round() as isize;
                if cx >= 0 && cx < sw as isize && cy >= 0 && cy < sh as isize {
                    accum[cy as usize * sw + cx as usize] += 1;
                }
            }
        }
    }

    let mut center_cands: Vec<(usize, usize, u32)> = Vec::new();
    for y in 1..sh.saturating_sub(1) {
        for x in 1..sw.saturating_sub(1) {
            let v = accum[y * sw + x];
            if v >= 12 {
                center_cands.push((x, y, v));
            }
        }
    }
    center_cands.sort_by(|a, b| b.2.cmp(&a.2));

    let mut circles: Vec<(f64, f64, f64)> = Vec::new();
    for (cx, cy, _) in center_cands {
        if circles
            .iter()
            .any(|&(ox, oy, _)| ((ox * s - cx as f64).hypot(oy * s - cy as f64)) < min_dist)
        {
            continue;
        }
        // Radius histogram
        let mut r_hist = vec![0u32; max_r + 1];
        for &(ex, ey) in &edges {
            let d = (ex as f64 - cx as f64).hypot(ey as f64 - cy as f64).round() as usize;
            if (min_r..=max_r).contains(&d) {
                r_hist[d] += 1;
            }
        }
        let Some((best_r, &votes)) = r_hist.iter().enumerate().max_by_key(|x| x.1) else {
            continue;
        };
        if votes >= 20 {
            circles.push((cx as f64 / s, cy as f64 / s, best_r as f64 / s));
        }
    }

    let mut best: Vec<(f64, f64, f64)> = Vec::new();
    for &(x0, _y0, r0) in &circles {
        let mut col: Vec<(f64, f64, f64)> = circles
            .iter()
            .copied()
            .filter(|&(x, _, r)| (x - x0).abs() < 0.35 * r0 && (r - r0).abs() < 0.25 * r0)
            .collect();
        if col.len() < 3 {
            continue;
        }
        col.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
        let gaps: Vec<f64> = col.windows(2).map(|w| w[1].1 - w[0].1).collect();
        let pitch = gaps.iter().copied().fold(f64::INFINITY, f64::min);
        if !(2.4 * r0 < pitch && pitch < 4.0 * r0) {
            continue;
        }
        let steps_sum: f64 = gaps.iter().map(|g| (g / pitch).round()).sum();
        if gaps.iter().any(|g| (g / pitch - (g / pitch).round()).abs() > 0.12) || steps_sum > 4.0 {
            continue;
        }
        for &(x1, _y1, r1) in &circles {
            if (x1 - x0).abs() < 6.0 * r0 || (r1 - r0).abs() > 0.25 * r0 {
                continue;
            }
            let col2: Vec<(f64, f64, f64)> = circles
                .iter()
                .copied()
                .filter(|&(x, _, r)| (x - x1).abs() < 0.35 * r0 && (r - r0).abs() < 0.25 * r0)
                .collect();
            if col2.len() < 3 {
                continue;
            }
            let ok2 = col2.iter().all(|&(_, y, _)| {
                (-4..=4)
                    .map(|k| ((y - col[0].1) / pitch - k as f64).abs())
                    .fold(f64::INFINITY, f64::min)
                    < 0.15
            });
            if !ok2 {
                continue;
            }
            let mut ys: Vec<i32> = col
                .iter()
                .chain(col2.iter())
                .map(|&(_, y, _)| ((y - col[0].1) / pitch).round() as i32)
                .collect();
            ys.sort();
            ys.dedup();
            if ys.last().unwrap() - ys[0] > 4 {
                continue;
            }
            let top = col[0].1 + ys[0] as f64 * pitch;
            let rows: Vec<f64> = (0..5)
                .map(|k| top + k as f64 * pitch)
                .filter(|&y| y + r0 < img.height as f64)
                .collect();
            let median = |mut v: Vec<f64>| {
                v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                v[v.len() / 2]
            };
            let xa = median(col.iter().map(|c| c.0).collect());
            let xb = median(col2.iter().map(|c| c.0).collect());
            let mut cand = Vec::new();
            for x in [xa, xb] {
                for &y in &rows {
                    cand.push((x, y, r0));
                }
            }
            if cand.len() > best.len() {
                best = cand;
            }
        }
        if !best.is_empty() {
            break;
        }
    }

    best.into_iter()
        .map(|(x, y, r)| (x.round() as i32, y.round() as i32, r.round() as i32))
        .collect()
}

fn team_at(img: &Frame, x: i32, y: i32, r: i32) -> Option<&'static str> {
    let x0 = ((x as f64 - 0.85 * r as f64) as isize).max(0) as usize;
    let y0 = ((y as f64 + 0.55 * r as f64) as isize).max(0) as usize;
    let x1 = ((x as f64 - 0.55 * r as f64) as isize).max(0) as usize;
    let y1 = ((y as f64 + 0.85 * r as f64) as isize).max(0) as usize;
    let d = img.crop(x0, y0, x1.saturating_sub(x0), y1.saturating_sub(y0));
    if d.is_empty() {
        return None;
    }
    let n = (d.width * d.height) as f64;
    let (mut sb, mut sg, mut sr) = (0.0, 0.0, 0.0);
    for i in 0..d.width * d.height {
        sb += d.bgr[i * 3] as f64;
        sg += d.bgr[i * 3 + 1] as f64;
        sr += d.bgr[i * 3 + 2] as f64;
    }
    let (b, g, rr) = (sb / n, sg / n, sr / n);
    if rr > 35.0 && rr > 2.0 * b.max(g) + 10.0 {
        Some("enemy")
    } else if b.max(g) > rr + 30.0 {
        Some("ally")
    } else {
        None
    }
}

fn badge_crop(img: &Frame, x: i32, y: i32, r: i32) -> Option<Frame> {
    let x0 = ((x as f64 + 0.45 * r as f64) as isize).max(0) as usize;
    let y0 = ((y as f64 + 0.45 * r as f64) as isize).max(0) as usize;
    let x1 = ((x as f64 + 1.25 * r as f64) as isize).max(0) as usize;
    let y1 = ((y as f64 + 1.15 * r as f64) as isize).max(0) as usize;
    let b = img.crop(x0, y0, x1.saturating_sub(x0), y1.saturating_sub(y0));
    if b.is_empty() {
        return None;
    }
    let f = (40.0 / b.height as f64).max(1.0);
    let up = b.resize((b.width as f64 * f).round() as usize, (b.height as f64 * f).round() as usize, true);
    // 8px replicate border
    let pw = up.width + 16;
    let ph = up.height + 16;
    let mut out = Frame::zeros(pw, ph);
    for yy in 0..ph {
        let sy = (yy as isize - 8).clamp(0, up.height as isize - 1) as usize;
        for xx in 0..pw {
            let sx = (xx as isize - 8).clamp(0, up.width as isize - 1) as usize;
            let s_idx = (sy * up.width + sx) * 3;
            let d_idx = (yy * pw + xx) * 3;
            out.bgr[d_idx..d_idx + 3].copy_from_slice(&up.bgr[s_idx..s_idx + 3]);
        }
    }
    Some(out)
}

fn read_levels(badges: &[Frame], threads: Option<usize>) -> Vec<Option<u32>> {
    static NUM_RX: OnceLock<Regex> = OnceLock::new();
    let rx = NUM_RX.get_or_init(|| Regex::new(r"^\s*(\d{1,2})\s*$").unwrap());
    let res = if let Ok(eng) = get_ocr(threads) {
        eng.lock().unwrap().rec_latin(badges).unwrap_or_default()
    } else if models_dir().is_some() {
        get_rec("latin", threads)
            .ok()
            .and_then(|r| r.lock().unwrap().recognize(badges).ok())
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    res.into_iter()
        .map(|(t, sc)| {
            let fixed: String = t
                .chars()
                .map(|c| match c {
                    'O' | 'o' => '0',
                    'I' | 'l' => '1',
                    'S' => '5',
                    'B' => '8',
                    _ => c,
                })
                .collect();
            if let Some(caps) = rx.captures(&fixed) {
                if let Ok(lv) = caps.get(1).unwrap().as_str().parse::<u32>() {
                    if (1..=18).contains(&lv) && sc >= 0.6 {
                        return Some(lv);
                    }
                }
            }
            None
        })
        .collect()
}

#[derive(Debug, Clone)]
pub struct PortraitEntry {
    pub team: String,
    pub level: u32,
    pub vec: Vec<f32>,
    pub vec_grey: Vec<f32>,
    pub hist: Vec<f32>,
    pub grey: bool,
}

pub fn read_scoreboard(img: &Frame, ref_h: Option<usize>, threads: Option<usize>) -> Vec<PortraitEntry> {
    let db = icons_db();
    let pts: Vec<(i32, i32, i32)> = find_portraits(img, ref_h)
        .into_iter()
        .filter(|&(x, y, r)| badge_crop(img, x, y, r).is_some())
        .collect();
    if pts.len() < 6 {
        return Vec::new();
    }
    let badges: Vec<Frame> = pts
        .iter()
        .filter_map(|&(x, y, r)| badge_crop(img, x, y, r))
        .collect();
    let levels = read_levels(&badges, threads);
    if levels.len() != pts.len() {
        return Vec::new();
    }
    let mut teams: Vec<Option<&'static str>> = pts.iter().map(|&(x, y, r)| team_at(img, x, y, r)).collect();
    for i in 0..pts.len() {
        if teams[i].is_none() {
            let (x, _, r) = pts[i];
            let col: Vec<&'static str> = pts
                .iter()
                .zip(&teams)
                .filter_map(|(&(x2, _, _), &t)| if (x2 - x).abs() < r { t } else { None })
                .collect();
            if col.len() >= 2 && col.iter().all(|&t| t == col[0]) {
                teams[i] = Some(col[0]);
            }
        }
    }

    let mut out = Vec::new();
    for ((&(x, y, r), lv_opt), team_opt) in pts.iter().zip(&levels).zip(&teams) {
        let (Some(lv), Some(team)) = (*lv_opt, *team_opt) else {
            continue;
        };
        let k = (r as f64 * 0.85) as i32;
        if k <= 0 {
            continue;
        }
        let x0 = (x - k).max(0) as usize;
        let y0 = (y - k).max(0) as usize;
        let x1 = ((x + k) as usize).min(img.width);
        let y1 = ((y + k) as usize).min(img.height);
        let crop = img.crop(x0, y0, x1.saturating_sub(x0), y1.saturating_sub(y0));
        if crop.width < (2 * k) as usize || crop.height < (2 * k) as usize {
            continue;
        }
        let resized = crop.resize_area(db.s, db.s);
        let mut rgb = vec![0u8; db.s * db.s * 3];
        for i in 0..db.s * db.s {
            rgb[i * 3] = resized.bgr[i * 3 + 2];
            rgb[i * 3 + 1] = resized.bgr[i * 3 + 1];
            rgb[i * 3 + 2] = resized.bgr[i * 3];
        }
        let g_rgb = portrait_grey_rgb(&rgb);
        out.push(PortraitEntry {
            team: team.to_string(),
            level: lv,
            vec: portrait_vec(&rgb, &db.mask),
            vec_grey: portrait_vec(&g_rgb, &db.mask),
            hist: portrait_hist(&rgb, db.s, &db.mask),
            grey: is_grey_portrait(&rgb, db.s, &db.mask),
        });
    }
    let has_enemy = out.iter().any(|o| o.team == "enemy");
    let has_ally = out.iter().any(|o| o.team == "ally");
    if out.len() < 6 || !has_enemy || !has_ally {
        return Vec::new();
    }
    out
}

fn assign(score: &[Vec<f64>]) -> (f64, Vec<Option<usize>>) {
    let n = score.len();
    let m = score.first().map(|r| r.len()).unwrap_or(0);
    let mut memo: HashMap<(usize, u32), (f64, Vec<Option<usize>>)> = HashMap::new();

    fn go(
        i: usize,
        used: u32,
        n: usize,
        m: usize,
        score: &[Vec<f64>],
        memo: &mut HashMap<(usize, u32), (f64, Vec<Option<usize>>)>,
    ) -> (f64, Vec<Option<usize>>) {
        if i == n {
            return (0.0, Vec::new());
        }
        if let Some(v) = memo.get(&(i, used)) {
            return v.clone();
        }
        let tail_none = go(i + 1, used, n, m, score, memo);
        let mut best_tot = tail_none.0 + MIN_SCORE;
        let mut best_pick = Vec::with_capacity(n - i);
        best_pick.push(None);
        best_pick.extend(tail_none.1);

        for j in 0..m {
            if (used >> j) & 1 == 0 && score[i][j] > MIN_SCORE {
                let t = go(i + 1, used | (1 << j), n, m, score, memo);
                if t.0 + score[i][j] > best_tot {
                    best_tot = t.0 + score[i][j];
                    best_pick.clear();
                    best_pick.push(Some(j));
                    best_pick.extend(t.1);
                }
            }
        }
        memo.insert((i, used), (best_tot, best_pick.clone()));
        (best_tot, best_pick)
    }

    go(0, 0, n, m, score, &mut memo)
}

fn dot(a: &[f32], b: &[f32]) -> f64 {
    a.iter().zip(b).map(|(&x, &y)| (x * y) as f64).sum()
}

pub struct Scoreboard {
    pub seen: Vec<PortraitEntry>,
    pub at: Option<f64>,
}

impl Default for Scoreboard {
    fn default() -> Self {
        Self::new()
    }
}

impl Scoreboard {
    pub fn new() -> Self {
        Self {
            seen: Vec::new(),
            at: None,
        }
    }

    pub fn update(&mut self, entries: Vec<PortraitEntry>, game_secs: Option<f64>) {
        let Some(gs) = game_secs else { return };
        let enemies = entries.iter().filter(|e| e.team == "enemy").count();
        if enemies == 0 {
            return;
        }
        let prev_enemies = self.seen.iter().filter(|e| e.team == "enemy").count();
        if !self.seen.is_empty() && enemies < prev_enemies && gs - self.at.unwrap_or(0.0) < 60.0 {
            return;
        }
        self.seen = entries;
        self.at = Some(gs);
    }

    fn score_entry(&self, e: &PortraitEntry, champ: &str) -> f64 {
        let db = icons_db();
        let Some((vecs, gvecs, hists)) = db.templates.get(champ) else {
            return -1.0;
        };
        if e.grey {
            let best = gvecs
                .iter()
                .map(|tg| dot(tg, &e.vec_grey))
                .fold(f64::NEG_INFINITY, f64::max);
            (1.0 + HIST_W) * best
        } else {
            vecs.iter()
                .zip(hists)
                .map(|(t, th)| dot(t, &e.vec) + HIST_W * dot(th, &e.hist))
                .fold(f64::NEG_INFINITY, f64::max)
        }
    }

    pub fn level_of(&self, champ: &str, game_secs: Option<f64>, others: &[String]) -> (Option<u32>, String) {
        let db = icons_db();
        let Some(gs) = game_secs else {
            return (None, "no scoreboard seen".to_string());
        };
        if self.seen.is_empty() || !db.templates.contains_key(champ) {
            return (None, "no scoreboard seen".to_string());
        }
        let mut champs = vec![champ.to_string()];
        let mut seen_set: HashSet<String> = [champ.to_string()].into_iter().collect();
        for o in others {
            if seen_set.insert(o.clone()) && db.templates.contains_key(o) {
                champs.push(o.clone());
                if champs.len() >= 10 {
                    break;
                }
            }
        }
        let mut score: Vec<Vec<f64>> = champs
            .iter()
            .map(|c| self.seen.iter().map(|e| self.score_entry(e, c)).collect())
            .collect();
        let (total, pick) = assign(&score);
        let Some(j) = pick[0] else {
            let best = score[0].iter().copied().fold(f64::NEG_INFINITY, f64::max);
            return (None, format!("no portrait matches (best {best:.2})"));
        };
        if self.seen[j].team != "enemy" {
            return (None, "portrait is on the allied side".to_string());
        }
        score[0][j] = -1.0;
        let margin = total - assign(&score).0;
        if margin < MIN_MARGIN {
            return (None, format!("portrait unclear (margin {margin:.2})"));
        }
        let lv = self.seen[j].level;
        let at = self.at.unwrap_or(gs);
        let grown = level_at(gs).saturating_sub(level_at(at));
        (
            Some((lv + grown).min(18)),
            format!("scoreboard at {}:{:02} level {lv}", (at as i32) / 60, (at as i32) % 60),
        )
    }
}
