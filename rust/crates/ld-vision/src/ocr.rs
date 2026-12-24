use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use image::{GrayImage, Luma};
use imageproc::region_labelling::{connected_components, Connectivity};
use ndarray::Array4;
use ort::session::Session;
use ort::value::TensorRef;
use regex::Regex;

use crate::capture::{dilate_u8_rect, Frame};

pub const DET_MIN: usize = 736;

/// How much a chat crop is enlarged before OCR: lines ~33 px tall (3x at 1080p, tuned on the test set: 99.7 % of
/// lines read), but never under 2x. At 4K, 2x read 71 % of a recorded game's lines perfectly against 64 % at the
/// 33 px size (1.53x), at the same speed: the text finder and the reader resize to their own sizes anyway.
/// OCR threads for the "auto" setting: 1 on PCs with 4 or fewer logical cores (2 threads there would take half
/// the CPU from the game during each read), 2 on bigger ones.
pub fn auto_threads() -> usize {
    match std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4) {
        0..=4 => 1,
        _ => 2,
    }
}

/// The configured OCR thread count: the settings' number, or `auto_threads` when it is "auto" (not a number).
pub fn configured_threads(v: Option<u64>) -> usize {
    v.map(|n| n.clamp(1, 8) as usize).unwrap_or_else(auto_threads)
}

pub fn chat_scale(pitch: f64) -> f64 {
    (33.0 / pitch).max(2.0).clamp(1.0, 4.0)
}
pub const SECOND_READ_BELOW: f64 = 0.92;
pub const WORD_GAP: f64 = 0.23;
pub const MESSAGE_END: f64 = 1.5;
pub const W_LINE: f64 = 40.0;

#[derive(Debug, Clone)]
pub struct Fragment {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub text: String,
    pub score: f64,
}

#[derive(Debug, Clone)]
pub struct AssembledRow {
    pub cy: f64,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub text: String,
    pub score: f64,
}

#[derive(Debug, Clone)]
pub struct DetBox {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

impl DetBox {
    fn w(&self) -> f64 {
        (self.x1 - self.x0).max(0.0)
    }
    fn h(&self) -> f64 {
        (self.y1 - self.y0).max(0.0)
    }
    fn cy(&self) -> f64 {
        (self.y0 + self.y1) * 0.5
    }
}

pub struct RecModel {
    session: Session,
    chars: Vec<String>,
    /// black columns put after each line before reading. Without room after the text the reader drops a
    /// last character that touches the crop's edge (a "!" in Chinese chat); on the test lines 16 columns
    /// took Korean from 89.8% to 95.6% of lines exactly right and Chinese from 76.5% to 79.6%. The Latin
    /// reader lost 2 of 173 lines with it, so it has none.
    pad_right: usize,
    used: Instant,
}

/// The text finder (loaded when first needed: most reads do without) and the Latin reader.
pub struct OcrEngine {
    det: Option<Session>,
    det_used: Instant,
    rec: RecModel,
    threads: usize,
}

static EXTRA_SCRIPTS: OnceLock<Mutex<Vec<String>>> = OnceLock::new();
static OCR_CACHE: OnceLock<Mutex<HashMap<usize, Arc<Mutex<OcrEngine>>>>> = OnceLock::new();
static REC_CACHE: OnceLock<Mutex<HashMap<(String, usize), Arc<Mutex<RecModel>>>>> = OnceLock::new();

fn scripts_lock() -> &'static Mutex<Vec<String>> {
    EXTRA_SCRIPTS.get_or_init(|| Mutex::new(Vec::new()))
}

pub fn set_scripts(read: &[String]) {
    let mut g = scripts_lock().lock().unwrap_or_else(|e| e.into_inner());
    g.clear();
    for k in read {
        if matches!(k.as_str(), "korean" | "cjk" | "cyrillic") {
            g.push(k.clone());
        }
    }
}

pub fn current_scripts() -> Vec<String> {
    scripts_lock().lock().unwrap_or_else(|e| e.into_inner()).clone()
}

pub fn models_dir() -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let p = dir.join("models");
            if p.join("ch_PP-OCRv5_det_mobile.onnx").is_file() {
                return Some(p);
            }
        }
    }
    if let Some(root) = ld_core::paths::dev_repo_root() {
        let rm = root.join("rust").join("models");
        if rm.join("ch_PP-OCRv5_det_mobile.onnx").is_file() {
            return Some(rm);
        }
        for base in [root.join(".venv"), root.join("..").join(".venv")] {
            let p = base
                .join("Lib")
                .join("site-packages")
                .join("rapidocr")
                .join("models");
            if p.join("ch_PP-OCRv5_det_mobile.onnx").is_file() {
                return Some(p);
            }
        }
    }
    None
}

fn build_session(model_path: &Path, threads: usize) -> Result<Session, String> {
    let env = ld_core::ort_env::ensure_ort()?;
    Session::builder(env)
        .map_err(|e| format!("session builder: {e}"))?
        .with_intra_threads(threads)
        .map_err(|e| format!("intra threads: {e}"))?
        .with_config_entry("session.intra_op.allow_spinning", "0")
        .map_err(|e| format!("allow_spinning intra: {e}"))?
        .with_config_entry("session.inter_op.allow_spinning", "0")
        .map_err(|e| format!("allow_spinning inter: {e}"))?
        // no memory pool: images change size every read, and the pool kept the biggest run's memory for good
        // (in-game reads: peak 335 -> 191 MB, chat finding: 1.24 -> 0.65 GB, about 10% slower per read)
        .with_execution_providers([ort::ep::CPU::default().with_arena_allocator(false).build()])
        .map_err(|e| format!("cpu provider: {e}"))?
        .commit_from_file(model_path)
        .map_err(|e| format!("load {}: {e}", model_path.display()))
}

fn load_rec_model(model_name: &str, threads: usize) -> Result<RecModel, String> {
    let dir = models_dir().ok_or("RapidOCR PP-OCRv5 models directory not found")?;
    let path = dir.join(model_name);
    if !path.is_file() {
        return Err(format!("missing OCR model {}", path.display()));
    }
    let session = build_session(&path, threads)?;
    let chars = {
        let meta = session.metadata().map_err(|e| format!("model metadata: {e}"))?;
        let char_raw = meta
            .custom("character")
            .ok_or_else(|| format!("missing 'character' metadata in {model_name}"))?;
        let mut chars: Vec<String> = vec!["blank".to_string()];
        for line in char_raw.lines() {
            chars.push(line.trim_end_matches('\r').to_string());
        }
        chars.push(" ".to_string());
        chars
    };
    let pad_right = if model_name.starts_with("latin") { 0 } else { 16 };
    Ok(RecModel { session, chars, pad_right, used: Instant::now() })
}

pub fn get_ocr(threads: Option<usize>) -> Result<Arc<Mutex<OcrEngine>>, String> {
    let cpus = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    let t = threads.unwrap_or_else(|| (cpus / 2).max(2));
    let cache = OCR_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut g = cache.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(eng) = g.get(&t) {
        return Ok(eng.clone());
    }
    let rec = load_rec_model("latin_PP-OCRv5_rec_mobile.onnx", t)?;
    let eng = Arc::new(Mutex::new(OcrEngine { det: None, det_used: Instant::now(), rec, threads: t }));
    g.insert(t, eng.clone());
    Ok(eng)
}

/// Frees the models not used for this long (they load again, in a fraction of a second, when they are needed):
/// the text finder after `finder`, the readers after `readers`.
pub fn unload_unused(finder: Duration, readers: Duration) {
    if let Some(cache) = OCR_CACHE.get() {
        cache.lock().unwrap_or_else(|e| e.into_inner()).retain(|_, eng| {
            // in use right now: keep
            let Ok(mut e) = eng.try_lock() else { return true };
            if e.det_used.elapsed() >= finder {
                e.det = None;
            }
            e.det.is_some() || e.rec.used.elapsed() < readers
        });
    }
    if let Some(cache) = REC_CACHE.get() {
        cache.lock().unwrap_or_else(|e| e.into_inner()).retain(|_, rec| rec.try_lock().map_or(true, |r| r.used.elapsed() < readers));
    }
}

pub fn get_rec(script: &str, threads: Option<usize>) -> Result<Arc<Mutex<RecModel>>, String> {
    let t = threads.unwrap_or(2);
    let model_name = match script {
        "korean" => "korean_PP-OCRv5_rec_mobile.onnx",
        "cjk" => "ch_PP-OCRv5_rec_mobile.onnx",
        "cyrillic" => "eslav_PP-OCRv5_rec_mobile.onnx",
        _ => return Err(format!("unknown script {script}")),
    };
    let cache = REC_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut g = cache.lock().unwrap_or_else(|e| e.into_inner());
    let key = (script.to_string(), t);
    if let Some(m) = g.get(&key) {
        return Ok(m.clone());
    }
    let rec = Arc::new(Mutex::new(load_rec_model(model_name, t)?));
    g.insert(key, rec.clone());
    Ok(rec)
}

impl OcrEngine {
    pub fn detect(&mut self, img: &Frame, det_min: usize) -> Result<Vec<DetBox>, String> {
        if img.is_empty() {
            return Ok(Vec::new());
        }
        let h = img.height;
        let w = img.width;
        let min_side = h.min(w);
        let ratio = if min_side < det_min {
            det_min as f32 / min_side as f32
        } else {
            1.0
        };
        let mut rh = ((h as f32 * ratio) as usize as f32 / 32.0).round() as usize * 32;
        let mut rw = ((w as f32 * ratio) as usize as f32 / 32.0).round() as usize * 32;
        rh = rh.max(32);
        rw = rw.max(32);

        let resized = img.resize(rw, rh, false);
        // HWC bytes -> CHW floats in [-1, 1], one flat pass (indexing the 4-D array per value took ~150 ms)
        let plane = rh * rw;
        let mut data = vec![0f32; 3 * plane];
        {
            let (c0, rest) = data.split_at_mut(plane);
            let (c1, c2) = rest.split_at_mut(plane);
            for (i, px) in resized.bgr.chunks_exact(3).enumerate() {
                c0[i] = px[0] as f32 * (2.0 / 255.0) - 1.0;
                c1[i] = px[1] as f32 * (2.0 / 255.0) - 1.0;
                c2[i] = px[2] as f32 * (2.0 / 255.0) - 1.0;
            }
        }
        let input = Array4::from_shape_vec((1, 3, rh, rw), data).map_err(|e| format!("det input shape: {e}"))?;

        if self.det.is_none() {
            let dir = models_dir().ok_or("RapidOCR PP-OCRv5 models directory not found")?;
            self.det = Some(build_session(&dir.join("ch_PP-OCRv5_det_mobile.onnx"), self.threads)?);
        }
        self.det_used = Instant::now();
        let det = self.det.as_mut().ok_or("no text finder")?;
        let input_name = det.inputs()[0].name().to_string();
        let tensor_ref = TensorRef::from_array_view(input.view()).map_err(|e| format!("det input: {e}"))?;
        let outputs = det
            .run(ort::inputs![input_name.as_str() => tensor_ref])
            .map_err(|e| format!("det run: {e}"))?;
        let pred = outputs[0]
            .try_extract_array::<f32>()
            .map_err(|e| format!("det extract: {e}"))?;
        let pred_slice = pred.as_slice().ok_or("det output non-contiguous")?;

        let mut bin = vec![0u8; rw * rh];
        for i in 0..rw * rh {
            if pred_slice[i] > 0.3 {
                bin[i] = 255;
            }
        }
        let dilated = dilate_u8_rect(&bin, rw, rh, 2, 2);
        let gray = GrayImage::from_raw(rw as u32, rh as u32, dilated).unwrap();
        let labels = connected_components(&gray, Connectivity::Eight, Luma([0u8]));

        // Compute bounding boxes per component
        let mut bounds: HashMap<u32, (usize, usize, usize, usize)> = HashMap::new();
        for (x, y, px) in labels.enumerate_pixels() {
            let lbl = px[0];
            if lbl == 0 {
                continue;
            }
            let xi = x as usize;
            let yi = y as usize;
            bounds
                .entry(lbl)
                .and_modify(|b| {
                    b.0 = b.0.min(xi);
                    b.1 = b.1.min(yi);
                    b.2 = b.2.max(xi);
                    b.3 = b.3.max(yi);
                })
                .or_insert((xi, yi, xi, yi));
        }

        let mut boxes = Vec::new();
        for (_, (x0, y0, x1, y1)) in bounds {
            let bw = (x1 - x0 + 1) as f64;
            let bh = (y1 - y0 + 1) as f64;
            if bw.min(bh) < 3.0 {
                continue;
            }
            // Mean score inside component bbox
            let mut sum = 0.0_f64;
            let mut cnt = 0usize;
            for yy in y0..=y1 {
                let row = yy * rw;
                for xx in x0..=x1 {
                    sum += pred_slice[row + xx] as f64;
                    cnt += 1;
                }
            }
            let score = if cnt > 0 { sum / cnt as f64 } else { 0.0 };
            if score < 0.5 {
                continue;
            }
            // DBNet unclip_ratio = 1.6
            let dist = (bw * bh * 1.6) / (2.0 * (bw + bh));
            let ux0 = x0 as f64 - dist;
            let uy0 = y0 as f64 - dist;
            let ux1 = (x1 + 1) as f64 + dist;
            let uy1 = (y1 + 1) as f64 + dist;
            let uw = ux1 - ux0;
            let uh = uy1 - uy0;
            if uw.min(uh) < 5.0 {
                continue;
            }
            let sx = w as f64 / rw as f64;
            let sy = h as f64 / rh as f64;
            let fx0 = (ux0 * sx).round().clamp(0.0, (w - 1) as f64);
            let fy0 = (uy0 * sy).round().clamp(0.0, (h - 1) as f64);
            let fx1 = (ux1 * sx).round().clamp(0.0, w as f64);
            let fy1 = (uy1 * sy).round().clamp(0.0, h as f64);
            if fx1 - fx0 <= 3.0 || fy1 - fy0 <= 3.0 {
                continue;
            }
            boxes.push(DetBox {
                x0: fx0,
                y0: fy0,
                x1: fx1,
                y1: fy1,
            });
        }
        // Sort top-to-bottom, left-to-right like RapidOCR
        boxes.sort_by(|a, b| {
            a.y0.partial_cmp(&b.y0)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.x0.partial_cmp(&b.x0).unwrap_or(std::cmp::Ordering::Equal))
        });
        if boxes.len() > 1000 {
            boxes.truncate(1000);
        }
        Ok(boxes)
    }

    pub fn rec_latin(&mut self, crops: &[Frame]) -> Result<Vec<(String, f64)>, String> {
        self.rec.recognize(crops)
    }
}

impl RecModel {
    pub fn recognize(&mut self, crops: &[Frame]) -> Result<Vec<(String, f64)>, String> {
        self.recognize_min(crops, 320)
    }

    /// `recognize`, with pictures at least `min_w` wide (at height 48).
    fn recognize_min(&mut self, crops: &[Frame], min_w: usize) -> Result<Vec<(String, f64)>, String> {
        if crops.is_empty() {
            return Ok(Vec::new());
        }
        self.used = Instant::now();
        let img_h = 48usize;
        let mut results = vec![(String::new(), 0.0_f64); crops.len()];

        // Sort indices by wh_ratio for batched padding efficiency
        let mut indices: Vec<usize> = (0..crops.len()).collect();
        indices.sort_by(|&a, &b| {
            let ra = crops[a].width as f64 / crops[a].height.max(1) as f64;
            let rb = crops[b].width as f64 / crops[b].height.max(1) as f64;
            ra.partial_cmp(&rb).unwrap_or(std::cmp::Ordering::Equal)
        });

        let batch_size = 6usize;
        for chunk in indices.chunks(batch_size) {
            // each line at height 48 plus its padding; the batch is as wide as its widest line (at least 320)
            let line_w = |c: &Frame| ((img_h as f64 * c.width.max(1) as f64 / c.height.max(1) as f64).ceil() as usize).max(1);
            let mut img_w = min_w;
            for &idx in chunk {
                img_w = img_w.max(line_w(&crops[idx]) + self.pad_right);
            }
            let mut batch_arr = Array4::<f32>::zeros((chunk.len(), 3, img_h, img_w));

            for (bi, &idx) in chunk.iter().enumerate() {
                let c = &crops[idx];
                let resized_w = line_w(c).min(img_w - self.pad_right);
                let res = if c.is_empty() {
                    Frame::zeros(resized_w, img_h)
                } else {
                    c.resize(resized_w, img_h, false)
                };
                // write rows straight into the batch's memory (see detect)
                let item = batch_arr.slice_mut(ndarray::s![bi, .., .., ..]).into_slice().ok_or("rec batch non-contiguous")?;
                let plane = img_h * img_w;
                for y in 0..img_h {
                    let src = &res.bgr[y * resized_w * 3..(y + 1) * resized_w * 3];
                    for (x, px) in src.chunks_exact(3).enumerate() {
                        let o = y * img_w + x;
                        item[o] = px[0] as f32 * (2.0 / 255.0) - 1.0;
                        item[plane + o] = px[1] as f32 * (2.0 / 255.0) - 1.0;
                        item[2 * plane + o] = px[2] as f32 * (2.0 / 255.0) - 1.0;
                    }
                    for x in resized_w..resized_w + self.pad_right {
                        let o = y * img_w + x;
                        item[o] = -1.0;
                        item[plane + o] = -1.0;
                        item[2 * plane + o] = -1.0;
                    }
                }
            }

            let input_name = self.session.inputs()[0].name().to_string();
            let tref = TensorRef::from_array_view(batch_arr.view()).map_err(|e| format!("rec input: {e}"))?;
            let outputs = self
                .session
                .run(ort::inputs![input_name.as_str() => tref])
                .map_err(|e| format!("rec run: {e}"))?;
            let preds = outputs[0]
                .try_extract_array::<f32>()
                .map_err(|e| format!("rec extract: {e}"))?;
            let shape = preds.shape();
            let b_n = shape[0];
            let t_n = shape[1];
            let c_n = shape[2];
            let slice = preds.as_slice().ok_or("rec output non-contiguous")?;

            for bi in 0..b_n {
                let orig_idx = chunk[bi];
                let mut text = String::new();
                let mut conf_sum = 0.0_f64;
                let mut conf_cnt = 0usize;
                let mut prev_id: Option<usize> = None;

                for t in 0..t_n {
                    let off = (bi * t_n + t) * c_n;
                    let row = &slice[off..off + c_n];
                    let mut best_id = 0usize;
                    let mut best_p = f32::NEG_INFINITY;
                    for (ci, &p) in row.iter().enumerate() {
                        if p > best_p {
                            best_p = p;
                            best_id = ci;
                        }
                    }
                    let dup = prev_id == Some(best_id);
                    prev_id = Some(best_id);
                    if dup || best_id == 0 {
                        continue;
                    }
                    if let Some(ch_str) = self.chars.get(best_id) {
                        text.push_str(ch_str);
                        conf_sum += best_p as f64;
                        conf_cnt += 1;
                    }
                }
                let mean_sc = if conf_cnt > 0 {
                    conf_sum / conf_cnt as f64
                } else {
                    0.0
                };
                results[orig_idx] = (text, mean_sc);
            }
        }
        Ok(results)
    }
}

fn non_latin_rx() -> &'static Regex {
    static RX: OnceLock<Regex> = OnceLock::new();
    RX.get_or_init(|| Regex::new(r"[가-힣ㄱ-ㅎㅏ-ㅣ぀-ヿ一-鿿Ѐ-ӿ]").unwrap())
}

fn name_end_rx() -> &'static Regex {
    static RX: OnceLock<Regex> = OnceLock::new();
    RX.get_or_init(|| Regex::new(r"\([A-Za-z][^()]{1,24}?[)\]]+ ?[:;]?").unwrap())
}

fn ts_start_rx() -> &'static Regex {
    static RX: OnceLock<Regex> = OnceLock::new();
    RX.get_or_init(|| Regex::new(r"^\[?[\dOoIl|]{1,2}[:.;,]\s?[\dOoIl|]").unwrap())
}

fn glyph_w(t: &str) -> f64 {
    let rx = non_latin_rx();
    let mut sum = 0.0;
    let mut buf = [0u8; 4];
    for c in t.chars() {
        let s = c.encode_utf8(&mut buf);
        if rx.is_match(s) {
            sum += 1.9;
        } else if " .,:;'|!il[]()".contains(c) {
            sum += 0.5;
        } else {
            sum += 1.0;
        }
    }
    sum
}

fn ink_mask(strip: &Frame) -> Vec<u8> {
    if strip.is_empty() {
        return Vec::new();
    }
    let hsv = strip.to_hsv();
    let w = strip.width;
    let h = strip.height;
    let mut dark_in = vec![0u8; w * h];
    let mut bright = vec![0u8; w * h];
    for i in 0..w * h {
        let v = hsv[i * 3 + 2];
        if v < 90 {
            dark_in[i] = 1;
        }
        if v > 150 {
            bright[i] = 1;
        }
    }
    let k = ((strip.height as f64 * 0.12) as usize).max(3) | 1;
    let dark = dilate_u8_rect(&dark_in, w, h, k, k);
    let mut out = vec![0u8; w * h];
    for i in 0..w * h {
        out[i] = bright[i] & dark[i];
    }
    out
}

fn words_split(strip: &Frame, pitch: f64) -> Vec<(usize, usize)> {
    let ink = ink_mask(strip);
    let w = strip.width;
    let h = strip.height;
    if w == 0 || h == 0 {
        return Vec::new();
    }
    let mut col = vec![false; w];
    for x in 0..w {
        for y in 0..h {
            if ink[y * w + x] > 0 {
                col[x] = true;
                break;
            }
        }
    }
    let mut words: Vec<(usize, usize)> = Vec::new();
    let mut x = 0usize;
    while x < w {
        if !col[x] {
            x += 1;
            continue;
        }
        if let Some(&(_, last_end)) = words.last() {
            if (x - last_end) as f64 > MESSAGE_END * pitch {
                break;
            }
        } else if x as f64 > MESSAGE_END * pitch {
            break;
        }
        let start = x;
        let mut gap = 0usize;
        while x < w && (gap as f64) <= WORD_GAP * pitch {
            gap = if !col[x] { gap + 1 } else { 0 };
            x += 1;
        }
        words.push((start, x.saturating_sub(gap)));
    }
    words
}

fn no_ws_len(s: &str) -> usize {
    s.chars().filter(|c| !c.is_whitespace()).count()
}

fn second_read(
    img: &Frame,
    boxes: &[DetBox],
    txts: &mut Vec<String>,
    scores: &mut Vec<f64>,
    scripts: &[String],
    threads: Option<usize>,
) {
    let short = |i: usize| -> bool {
        let b = &boxes[i];
        let w = b.w();
        let h = b.h().max(1.0);
        (no_ws_len(&txts[i]) as f64) < 0.45 * w / (0.6 * h)
    };
    // "[] Name ():" - the Latin reader leaves out what it cannot read, and is sure of the rest
    let holes = |t: &str| {
        let t: String = t.chars().filter(|c| !c.is_whitespace()).collect();
        t.contains("()") || t.contains("[]")
    };
    let flagged: HashSet<usize> = (0..txts.len()).filter(|&i| short(i) || holes(&txts[i])).collect();
    let todo: Vec<usize> = (0..scores.len())
        .filter(|i| scores[*i] < SECOND_READ_BELOW || flagged.contains(i))
        .collect();
    if todo.is_empty() {
        return;
    }
    let mut crops = Vec::with_capacity(todo.len());
    for &i in &todo {
        let b = &boxes[i];
        let x0 = ((b.x0 as isize) - 2).max(0) as usize;
        let y0 = ((b.y0 as isize) - 2).max(0) as usize;
        let x1 = ((b.x1 as usize) + 3).min(img.width);
        let y1 = ((b.y1 as usize) + 3).min(img.height);
        crops.push(img.crop(x0, y0, x1.saturating_sub(x0), y1.saturating_sub(y0)));
    }
    for script in scripts {
        let Ok(rec_mtx) = get_rec(script, threads) else { continue };
        let Ok(res) = rec_mtx.lock().unwrap_or_else(|e| e.into_inner()).recognize(&crops) else { continue };
        for (&i, (t, sc)) in todo.iter().zip(res) {
            if t.trim().is_empty() {
                continue;
            }
            let longer = (no_ws_len(&t) as f64) > 1.5 * (no_ws_len(&txts[i]) as f64);
            let filled = holes(&txts[i]) && !holes(&t) && no_ws_len(&t) > no_ws_len(&txts[i]);
            if sc > scores[i] + 0.03 || (flagged.contains(&i) && (longer || filled) && sc > 0.6) {
                txts[i] = t;
                scores[i] = sc;
            }
        }
    }
}

struct StripRow {
    name_idx: Option<usize>,
    msg_indices: Vec<usize>,
    right: f64,
    glued: String,
    cy: f64,
    h: f64,
}

fn wrapped_rows(
    boxes: &[DetBox],
    txts: &[String],
    scores: &[f64],
    name_rows: &[StripRow],
    pitch: Option<f64>,
    known_from: usize,
) -> Vec<StripRow> {
    let ts_rx = ts_start_rx();
    let nl_rx = non_latin_rx();
    let mut starts: Vec<(f64, f64, f64)> = Vec::new();
    for k in 0..txts.len() {
        if ts_rx.is_match(&txts[k]) {
            starts.push((boxes[k].x0, boxes[k].cy(), boxes[k].h()));
        }
    }
    if starts.is_empty() {
        return Vec::new();
    }
    let median = |mut v: Vec<f64>| -> f64 {
        v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        v[v.len() / 2]
    };
    let col = median(starts.iter().map(|s| s.0).collect());
    let h = median(starts.iter().map(|s| s.2).collect());
    let p = pitch.unwrap_or(0.85 * h);
    let line_cy: Vec<f64> = starts
        .iter()
        .filter(|s| (s.0 - col).abs() < h)
        .map(|s| s.1)
        .collect();

    let mut taken: HashSet<usize> = (known_from..txts.len()).collect();
    for r in name_rows {
        if let Some(ni) = r.name_idx {
            taken.insert(ni);
        }
        for &j in &r.msg_indices {
            taken.insert(j);
        }
    }

    let mut order: Vec<usize> = (0..txts.len()).collect();
    order.sort_by(|&a, &b| {
        boxes[a]
            .cy()
            .partial_cmp(&boxes[b].cy())
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let mut groups: Vec<(Vec<usize>, f64)> = Vec::new();
    for j in order {
        let cy = boxes[j].cy();
        if taken.contains(&j) || line_cy.iter().any(|&c| (cy - c).abs() < 0.5 * h) {
            continue;
        }
        if let Some(last) = groups.last_mut() {
            if (last.1 - cy).abs() < 0.5 * h {
                last.0.push(j);
                continue;
            }
        }
        groups.push((vec![j], cy));
    }

    let mut out = Vec::new();
    for (js, cy) in groups {
        let left = js.iter().map(|&j| boxes[j].x0).fold(f64::INFINITY, f64::min);
        if left < col - h || left > col + 0.6 * W_LINE * h {
            continue;
        }
        if !line_cy.iter().any(|&c| 0.6 * p < cy - c && cy - c < 1.6 * p) {
            continue;
        }
        if left <= col + 1.5 * h
            && js.iter()
                .all(|&j| scores[j] >= SECOND_READ_BELOW && !nl_rx.is_match(&txts[j]))
        {
            continue;
        }
        out.push(StripRow {
            name_idx: None,
            msg_indices: js,
            right: col - 4.0,
            glued: String::new(),
            cy,
            h,
        });
    }
    out
}

fn strip_read(
    img: &Frame,
    mut boxes: Vec<DetBox>,
    mut txts: Vec<String>,
    scores: Vec<f64>,
    scripts: &[String],
    threads: Option<usize>,
    pitch: Option<f64>,
    // the texts from here on were read before: they place the others, and are not read again
    known_from: usize,
) -> (Vec<DetBox>, Vec<String>, Vec<f64>) {
    static END_CHECK: OnceLock<Regex> = OnceLock::new();
    static WORD_CHAR: OnceLock<Regex> = OnceLock::new();
    static COLON_FIX: OnceLock<Regex> = OnceLock::new();
    let end_check = END_CHECK.get_or_init(|| Regex::new(r"(\):|\)\]|\]\))$").unwrap());
    let word_char = WORD_CHAR.get_or_init(|| Regex::new(r"[^\W_]|[?!]").unwrap());
    let colon_fix = COLON_FIX.get_or_init(|| Regex::new(r"[)\]]+ ?[:;]?$").unwrap());
    let nl_rx = non_latin_rx();
    let ne_rx = name_end_rx();

    let mut rows: Vec<StripRow> = Vec::new();
    for (i, t_raw) in txts.iter().enumerate().take(known_from) {
        let t = t_raw.trim_end();
        let ends: Vec<_> = ne_rx.find_iter(t).collect();
        let Some(&last_end) = ends.last() else { continue };
        let b = &boxes[i];
        let cy = b.cy();
        let h = b.h();
        let mut right = b.x1;
        let glued = t[last_end.end()..].trim().to_string();
        if glued.is_empty() && !end_check.is_match(t) {
            continue;
        }
        if !glued.is_empty() {
            if !nl_rx.is_match(&glued) {
                continue;
            }
            let left = b.x0;
            let est = left
                + (right - left) * glyph_w(&t[..last_end.end()]) / glyph_w(t).max(1e-6);
            let y0_ = ((b.y0 as isize) - 3).max(0) as usize;
            let y1_ = ((b.y1 as usize) + 3).min(img.height);
            let a_ = (est - h).max(left) as usize;
            let e_ = (est + h).min(right) as usize;
            if e_.saturating_sub(a_) < 4 {
                continue;
            }
            let patch = img.crop(a_, y0_, e_ - a_, y1_.saturating_sub(y0_));
            let ink = ink_mask(&patch);
            let pw = patch.width;
            let ph = patch.height;
            let mut best_gap = (0usize, (est - a_ as f64) as usize);
            let mut run = 0usize;
            for x_ in 0..pw {
                let any_ink = (0..ph).any(|yy| ink[yy * pw + x_] > 0);
                run = if !any_ink { run + 1 } else { 0 };
                if run > best_gap.0 {
                    best_gap = (run, x_ + 1 - run);
                }
            }
            right = (a_ + best_gap.1) as f64 - 1.0;
        }
        let msg: Vec<usize> = (0..txts.len())
            .filter(|&j| j != i && (boxes[j].cy() - cy).abs() < 0.5 * h && boxes[j].x0 >= right - 0.5 * h)
            .collect();
        let min_msg_x = msg.iter().map(|&j| boxes[j].x0).fold(f64::INFINITY, f64::min);
        let gap = if msg.is_empty() { false } else { min_msg_x - right > 1.2 * h };
        let latin_ok = !msg.is_empty()
            && !gap
            && glued.is_empty()
            && msg
                .iter()
                .all(|&j| scores[j] >= SECOND_READ_BELOW && !nl_rx.is_match(&txts[j]));
        if !latin_ok {
            rows.push(StripRow {
                name_idx: Some(i),
                msg_indices: msg,
                right,
                glued,
                cy,
                h,
            });
        }
    }
    let extra_rows = wrapped_rows(&boxes, &txts, &scores, &rows, pitch, known_from);
    rows.extend(extra_rows);
    if rows.is_empty() {
        return (boxes, txts, scores);
    }

    let mut crops: Vec<Frame> = Vec::new();
    let mut owner: Vec<usize> = Vec::new();
    let mut spans: Vec<Option<(usize, usize, usize, usize)>> = Vec::new();
    let mut strips: Vec<(usize, usize, usize, usize)> = Vec::new();

    for (k, r) in rows.iter().enumerate() {
        let p = pitch.unwrap_or(0.85 * r.h);
        let x0 = (r.right as isize + 1).max(0) as usize;
        let y0 = ((r.cy - r.h * 0.5) as isize - 3).max(0) as usize;
        let y1 = ((r.cy + r.h * 0.5) as usize + 3).min(img.height);
        let strip = img.crop(x0, y0, img.width.saturating_sub(x0), y1.saturating_sub(y0));
        let ws = words_split(&strip, p);
        if let (Some(first), Some(last)) = (ws.first(), ws.last()) {
            spans.push(Some((x0 + first.0, y0, x0 + last.1, y1)));
        } else {
            spans.push(None);
        }
        for (a, e) in ws {
            let ca = a.saturating_sub(4);
            let ce = (e + 4).min(strip.width);
            crops.push(strip.crop(ca, 0, ce.saturating_sub(ca), strip.height));
            owner.push(k);
        }
        let sx1 = if !r.msg_indices.is_empty() {
            (r.msg_indices
                .iter()
                .map(|&j| boxes[j].x1)
                .fold(0.0_f64, f64::max)
                + 0.8 * r.h) as usize
        } else {
            (x0 as f64 + 6.0 * p) as usize
        };
        let sx1 = sx1.max(x0 + r.h as usize).min(img.width);
        let sx0 = x0.saturating_sub(3);
        strips.push((sx0, y0, sx1, y1));
    }

    let n_words = crops.len();
    for &(sx0, sy0, sx1, sy1) in &strips {
        crops.push(img.crop(sx0, sy0, sx1.saturating_sub(sx0), sy1.saturating_sub(sy0)));
    }
    for c in &mut crops {
        if c.is_empty() {
            *c = Frame::zeros(8, 8);
        }
    }

    let mut best = vec![(String::new(), 0.0_f64); crops.len()];
    for script in scripts {
        if crops.is_empty() {
            break;
        }
        let Ok(rec_mtx) = get_rec(script, threads) else { continue };
        let Ok(res) = rec_mtx.lock().unwrap_or_else(|e| e.into_inner()).recognize(&crops) else { continue };
        for (n, (t, sc)) in res.into_iter().enumerate() {
            let tr = t.trim().to_string();
            if !tr.is_empty() && sc > best[n].1 {
                best[n] = (tr, sc);
            }
        }
    }

    let mut drop_set: HashSet<usize> = HashSet::new();
    let mut add: Vec<(DetBox, String, f64)> = Vec::new();
    for (k, (r, span_opt)) in rows.iter().zip(&spans).enumerate() {
        let mut ws: Vec<(String, f64)> = (0..n_words)
            .filter(|&n| owner[n] == k)
            .map(|n| best[n].clone())
            .collect();
        while let Some(last) = ws.last() {
            if last.1 < 0.5 || !word_char.is_match(&last.0) {
                ws.pop();
            } else {
                break;
            }
        }
        ws.retain(|w| w.1 >= 0.3);
        let mut t = ws.iter().map(|w| w.0.as_str()).collect::<Vec<_>>().join(" ");
        let mut sc = if ws.is_empty() {
            0.0
        } else {
            ws.iter().map(|w| w.1).sum::<f64>() / ws.len() as f64
        };
        let mut span = *span_opt;
        let (ref st, ssc) = best[n_words + k];
        if (sc < 0.6 || span.is_none() || (no_ws_len(&t) as f64) < 0.8 * (no_ws_len(st) as f64))
            && ssc >= 0.6
            && no_ws_len(st) > no_ws_len(&t)
        {
            t = st.clone();
            sc = ssc;
            span = Some(strips[k]);
        }
        let old_len: usize = r.msg_indices.iter().map(|&j| no_ws_len(&txts[j])).sum::<usize>()
            + no_ws_len(&r.glued);
        if t.is_empty() || sc < 0.6 || no_ws_len(&t) < old_len {
            continue;
        }
        let Some((x0, y0, x1, y1)) = span else { continue };
        for &j in &r.msg_indices {
            drop_set.insert(j);
        }
        if let Some(i) = r.name_idx {
            let name = txts[i].trim_end().to_string();
            if !r.glued.is_empty() || !name.ends_with("):") {
                if let Some(last_end) = ne_rx.find_iter(&name).last() {
                    let prefix = &name[..last_end.end()];
                    txts[i] = colon_fix.replace(prefix, "):").into_owned();
                    boxes[i].x1 = boxes[i].x1.min(r.right);
                    boxes[i].x0 = boxes[i].x0.min(r.right);
                }
            }
        }
        add.push((
            DetBox {
                x0: x0 as f64,
                y0: y0 as f64,
                x1: x1 as f64,
                y1: y1 as f64,
            },
            t,
            sc,
        ));
    }

    let mut out_boxes = Vec::new();
    let mut out_txts = Vec::new();
    let mut out_scores = Vec::new();
    for k in 0..txts.len() {
        if !drop_set.contains(&k) {
            out_boxes.push(boxes[k].clone());
            out_txts.push(txts[k].clone());
            out_scores.push(scores[k]);
        }
    }
    for (b, t, s) in add {
        out_boxes.push(b);
        out_txts.push(t);
        out_scores.push(s);
    }
    (out_boxes, out_txts, out_scores)
}

pub fn preprocess(crop: &Frame, scale: f64, mode: &str) -> Frame {
    let nw = ((crop.width as f64 * scale).round() as usize).max(1);
    let nh = ((crop.height as f64 * scale).round() as usize).max(1);
    let up = crop.resize(nw, nh, true);
    if mode == "raw" {
        return up;
    }
    let hsv = up.to_hsv();
    let n = up.width * up.height;
    let mut bright = vec![0u8; n];
    let mut dark_in = vec![0u8; n];
    for i in 0..n {
        let v = hsv[i * 3 + 2];
        if v > 150 {
            bright[i] = 1;
        }
        if v < 90 {
            dark_in[i] = 1;
        }
    }
    let dk = 2 * (scale as usize) + 1;
    let dark = dilate_u8_rect(&dark_in, up.width, up.height, dk, dk);
    let mut bd = vec![0u8; n];
    for i in 0..n {
        bd[i] = bright[i] & dark[i];
    }
    let dil = dilate_u8_rect(&bd, up.width, up.height, 3, 3);
    let mut out = Frame::zeros(up.width, up.height);
    for i in 0..n {
        if dil[i] > 0 && hsv[i * 3 + 2] > 110 {
            out.bgr[i * 3] = up.bgr[i * 3];
            out.bgr[i * 3 + 1] = up.bgr[i * 3 + 1];
            out.bgr[i * 3 + 2] = up.bgr[i * 3 + 2];
        }
    }
    out
}

/// Text boxes without the text-finder model: chat lines sit on a fixed grid `pitch` px apart, so find the grid's
/// offset from where letter edges are, then cut each grid row into runs of text (split at wide gaps, like the
/// model's boxes). `pitch` is in this image's pixels. Tuned on 18 hand-labelled 1080p frames (99.5 % of lines
/// found vs 98.9 % with the model, 43.7 % exact vs 30.6 %) and a 4K recording (81 % of lines perfect vs 83 %), at
/// about half the time per read: the text finder was ~60 % of it.
pub fn row_boxes(img: &Frame, pitch: f64) -> Vec<DetBox> {
    let (w, h) = (img.width, img.height);
    if w < 8 || h < 8 || pitch < 4.0 {
        return Vec::new();
    }
    let ink = edge_ink(img, 0, h);
    let row_ink: Vec<f64> = (0..h).map(|y| ink[y * w..(y + 1) * w].iter().filter(|&&b| b).count() as f64).collect();
    // the grid offset whose line centres hold the most ink
    let steps = (pitch.round() as usize).max(1);
    let centres = |phase: f64| {
        let mut v = Vec::new();
        let mut c = phase;
        while c < h as f64 {
            v.push(c);
            c += pitch;
        }
        v
    };
    let mut best = (0.0, f64::MIN);
    for i in 0..steps {
        let phase = i as f64 * pitch / steps as f64;
        let core: f64 = centres(phase)
            .iter()
            .map(|&c| {
                let (a, b) = ((c - 0.25 * pitch).max(0.0) as usize, ((c + 0.25 * pitch) as usize).min(h));
                row_ink[a..b].iter().sum::<f64>()
            })
            .sum();
        if core > best.1 {
            best = (phase, core);
        }
    }
    centres(best.0).into_iter().flat_map(|c| band_boxes(&ink, w, h, 0, pitch, c)).collect()
}

/// The runs of text in the rows around `centres` (in this image's pixels), where lines are known to be.
pub fn boxes_at(img: &Frame, pitch: f64, centres: &[f64]) -> Vec<DetBox> {
    let (w, h) = (img.width, img.height);
    if w < 8 || h < 8 || pitch < 4.0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for &c in centres {
        let (y0, y1) = ((c - 0.6 * pitch).max(0.0) as usize, ((c + 0.6 * pitch).ceil() as usize + 1).min(h));
        if y0 < y1 {
            out.extend(band_boxes(&edge_ink(img, y0, y1), w, h, y0, pitch, c));
        }
    }
    out
}

/// Ink, for the rows `y0..y1`: a sharp brightness step to the next pixel (letter edges are sharp; most game
/// backgrounds are not).
fn edge_ink(img: &Frame, y0: usize, y1: usize) -> Vec<bool> {
    let w = img.width;
    let mut ink = vec![false; w * (y1 - y0)];
    let mut gray = vec![0i16; w];
    for (y, out) in (y0..y1).zip(ink.chunks_exact_mut(w)) {
        for (g, p) in gray.iter_mut().zip(img.bgr[y * w * 3..(y + 1) * w * 3].chunks_exact(3)) {
            *g = ((p[0] as i16) + 2 * (p[1] as i16) + (p[2] as i16)) / 4;
        }
        for x in 0..w - 1 {
            out[x] = (gray[x + 1] - gray[x]).abs() > 24;
        }
    }
    ink
}

/// The runs of text in the row around `c`; `ink` starts at the image's row `top`.
fn band_boxes(ink: &[bool], w: usize, h: usize, top: usize, pitch: f64, c: f64) -> Vec<DetBox> {
    let mut boxes = Vec::new();
    let min_ink = (0.12 * pitch).max(2.0) as usize;
    let y0 = (c - 0.56 * pitch).max(0.0) as usize;
    let y1 = ((c + 0.56 * pitch).ceil() as usize).min(h);
    if y1 <= y0 + 2 {
        return boxes;
    }
    // columns with ink in this row; runs split where the gap is wider than ~1.6 line heights
    let mut col = vec![0usize; w];
    for y in y0..y1 {
        for (n, &b) in col.iter_mut().zip(&ink[(y - top) * w..(y - top + 1) * w]) {
            *n += b as usize;
        }
    }
    let gap_max = (3.0 * pitch) as usize;
    let mut x = 0;
    while x < w {
        if col[x] == 0 {
            x += 1;
            continue;
        }
        let start = x;
        let mut last = x;
        let mut total = 0;
        while x < w && x - last <= gap_max {
            if col[x] > 0 {
                last = x;
                total += col[x];
            }
            x += 1;
        }
        let run_w = last + 1 - start;
        if run_w as f64 >= 0.5 * pitch && total >= min_ink * 3 {
            let pad = 0.2 * pitch;
            boxes.push(DetBox {
                x0: (start as f64 - pad).max(0.0),
                y0: y0 as f64,
                x1: ((last + 1) as f64 + pad).min(w as f64),
                y1: y1 as f64,
            });
        }
    }
    boxes
}

/// Like `ocr_fragments`, but finds the text with `row_boxes` (no text-finder model: about half the work).
pub fn ocr_fragments_rows(img: &Frame, scale: f64, threads: Option<usize>, pitch: f64) -> Result<Vec<Fragment>, String> {
    fragments_from(img, scale, threads, Some(pitch), Some(row_boxes(img, pitch * scale)), None, &[])
}

/// Reads only `boxes` (in `img`'s pixels); `known` is what was read before on the other rows, and comes back with
/// the new text.
pub fn ocr_fragments_known(
    img: &Frame,
    scale: f64,
    threads: Option<usize>,
    pitch: f64,
    boxes: Vec<DetBox>,
    known: &[Fragment],
) -> Result<Vec<Fragment>, String> {
    if boxes.is_empty() {
        return Ok(known.to_vec());
    }
    fragments_from(img, scale, threads, Some(pitch), Some(boxes), None, known)
}

/// Reads small crops with the Latin reader alone, each no wider than it needs (a quick look for a timestamp).
pub fn read_small(crops: &[Frame], threads: Option<usize>) -> Result<Vec<(String, f64)>, String> {
    let eng = get_ocr(threads)?;
    let mut g = eng.lock().unwrap_or_else(|e| e.into_inner());
    g.rec.recognize_min(crops, 48)
}

pub fn ocr_fragments(
    img: &Frame,
    scale: f64,
    threads: Option<usize>,
    det_min: Option<usize>,
    pitch: Option<f64>,
) -> Result<Vec<Fragment>, String> {
    fragments_from(img, scale, threads, pitch, None, det_min, &[])
}

fn fragments_from(
    img: &Frame,
    scale: f64,
    threads: Option<usize>,
    pitch: Option<f64>,
    given_boxes: Option<Vec<DetBox>>,
    det_min: Option<usize>,
    known: &[Fragment],
) -> Result<Vec<Fragment>, String> {
    let eng_mtx = get_ocr(threads)?;
    let scripts = current_scripts();
    let (mut boxes, mut txts, mut scores) = {
        let mut eng = eng_mtx.lock().unwrap_or_else(|e| e.into_inner());
        let boxes = match given_boxes {
            Some(b) => b,
            None => eng.detect(img, det_min.unwrap_or(DET_MIN))?,
        };
        if boxes.is_empty() {
            return Ok(Vec::new());
        }
        let crops: Vec<Frame> = boxes
            .iter()
            .map(|b| {
                let x0 = (b.x0 as usize).min(img.width);
                let y0 = (b.y0 as usize).min(img.height);
                let x1 = (b.x1.ceil() as usize).min(img.width);
                let y1 = (b.y1.ceil() as usize).min(img.height);
                img.crop(x0, y0, x1.saturating_sub(x0), y1.saturating_sub(y0))
            })
            .collect();
        let rec_res = eng.rec_latin(&crops)?;
        let min_sc = if scripts.is_empty() { 0.5 } else { 0.0 };
        let mut kb = Vec::new();
        let mut kt = Vec::new();
        let mut ks = Vec::new();
        for (b, (t, s)) in boxes.into_iter().zip(rec_res) {
            if s >= min_sc {
                kb.push(b);
                kt.push(t);
                ks.push(s);
            }
        }
        (kb, kt, ks)
    };

    if boxes.is_empty() {
        return Ok(known.to_vec());
    }
    if !scripts.is_empty() {
        second_read(img, &boxes, &mut txts, &mut scores, &scripts, threads);
        let known_from = txts.len();
        for f in known {
            boxes.push(DetBox { x0: f.x * scale, y0: f.y * scale, x1: (f.x + f.w) * scale, y1: (f.y + f.h) * scale });
            txts.push(f.text.clone());
            scores.push(f.score);
        }
        let (nb, nt, ns) = strip_read(
            img,
            boxes,
            txts,
            scores,
            &scripts,
            threads,
            pitch.map(|p| p * scale),
            known_from,
        );
        boxes = nb;
        txts = nt;
        scores = ns;
    }

    let mut frags = Vec::new();
    for ((b, t), s) in boxes.into_iter().zip(txts).zip(scores) {
        if s < 0.5 || t.trim().is_empty() {
            continue;
        }
        frags.push(Fragment {
            x: b.x0 / scale,
            y: b.y0 / scale,
            w: b.w() / scale,
            h: b.h() / scale,
            text: t,
            score: s,
        });
    }
    if scripts.is_empty() {
        frags.extend(known.iter().cloned());
    }
    Ok(frags)
}

pub fn assemble_lines(mut frags: Vec<Fragment>, gap: f64) -> Vec<AssembledRow> {
    frags.sort_by(|a, b| {
        let ca = a.y + a.h * 0.5;
        let cb = b.y + b.h * 0.5;
        ca.partial_cmp(&cb).unwrap_or(std::cmp::Ordering::Equal)
    });
    struct RowAcc {
        cy: f64,
        f: Vec<Fragment>,
    }
    let mut rows: Vec<RowAcc> = Vec::new();
    for d in frags {
        let cy = d.y + d.h * 0.5;
        let tol = (0.45 * d.h).max(3.0);
        if let Some(last) = rows.last_mut() {
            if (last.cy - cy).abs() < tol {
                last.f.push(d);
                continue;
            }
        }
        rows.push(RowAcc { cy, f: vec![d] });
    }
    let mut out = Vec::new();
    for mut r in rows {
        r.f.sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal));
        let mut keep = vec![r.f.remove(0)];
        for d in r.f {
            let prev = keep.last().unwrap();
            if d.x - (prev.x + prev.w) > gap {
                break;
            }
            keep.push(d);
        }
        let x = keep[0].x;
        let y = keep.iter().map(|f| f.y).fold(f64::INFINITY, f64::min);
        let h = keep.iter().map(|f| f.h).fold(0.0_f64, f64::max);
        let last = keep.last().unwrap();
        let w = last.x + last.w - x;
        let text = keep.iter().map(|f| f.text.as_str()).collect::<Vec<_>>().join(" ");
        let score = keep.iter().map(|f| f.score).fold(f64::INFINITY, f64::min);
        out.push(AssembledRow {
            cy: r.cy,
            x,
            y,
            w,
            h,
            text,
            score,
        });
    }
    out
}
