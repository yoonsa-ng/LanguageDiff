use ld_core::classify::{canon, classify_with, split_ts, LineInfo, Roster};

use crate::capture::Frame;
use crate::detect::ChatRegion;
use crate::ocr::{assemble_lines, ocr_fragments, preprocess, AssembledRow};

#[derive(Debug, Clone)]
pub struct PipelineLine {
    pub raw: String,
    pub text: String,
    pub score: f64,
    pub y: i32,
    pub ts: Option<String>,
    pub info: LineInfo,
}

fn median_f64(mut vals: Vec<f64>) -> f64 {
    vals.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    vals[vals.len() / 2]
}

pub fn text_color(img: &Frame, box_rect: (f64, f64, f64, f64)) -> Option<(bool, f64)> {
    let x0 = (box_rect.0.max(0.0) as usize).min(img.width);
    let y0 = (box_rect.1.max(0.0) as usize).min(img.height);
    let x1 = (box_rect.2.max(0.0) as usize).min(img.width);
    let y1 = (box_rect.3.max(0.0) as usize).min(img.height);
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let patch = img.crop(x0, y0, x1 - x0, y1 - y0);
    let hsv = patch.to_hsv();
    let mut sats = Vec::new();
    let mut hues = Vec::new();
    for i in 0..patch.width * patch.height {
        let v = hsv[i * 3 + 2];
        if v > 150 {
            hues.push(hsv[i * 3] as f64);
            sats.push(hsv[i * 3 + 1] as f64);
        }
    }
    if sats.len() < 5 {
        return None;
    }
    // white text: a good share of the bright pixels are white, even when a bright, coloured game scene behind
    // the text (TFT shows its chat over the board, no dark box) adds coloured ones
    let white = sats.iter().filter(|&&s| s < 70.0).count() as f64 / sats.len() as f64;
    if white >= 0.35 {
        return Some((true, 0.0));
    }
    let coloured: Vec<f64> = hues.iter().zip(&sats).filter(|(_, &s)| s >= 70.0).map(|(&h, _)| h).collect();
    Some((false, median_f64(if coloured.is_empty() { hues } else { coloured })))
}

pub fn same_color(img: &Frame, box_a: (f64, f64, f64, f64), box_b: (f64, f64, f64, f64)) -> bool {
    let (Some(a), Some(b)) = (text_color(img, box_a), text_color(img, box_b)) else {
        return true;
    };
    if a.0 || b.0 {
        a.0 == b.0
    } else {
        (a.1 - b.1).abs() < 15.0
    }
}

pub fn read_chat(
    frame: &Frame,
    region: &ChatRegion,
    scale: f64,
    mode: &str,
    max_lines: usize,
    threads: Option<usize>,
    roster: Option<&mut Roster>,
) -> Vec<PipelineLine> {
    let (x, y, w, h) = region.rect(max_lines);
    let crop = frame.crop(x, y, w, h);
    read_crop(&crop, region, x as i32, y as i32, scale, mode, threads, roster, None)
}

#[allow(clippy::too_many_arguments)]
pub fn read_crop(
    crop: &Frame,
    region: &ChatRegion,
    x: i32,
    y: i32,
    scale: f64,
    mode: &str,
    threads: Option<usize>,
    roster: Option<&mut Roster>,
    det_min: Option<usize>,
) -> Vec<PipelineLine> {
    if crop.is_empty() {
        return Vec::new();
    }
    let img = preprocess(crop, scale, mode);
    let Ok(frags) = ocr_fragments(&img, scale, threads, det_min, Some(region.pitch)) else {
        return Vec::new();
    };
    let rows = assemble_lines(frags, (4.0 * region.pitch).max(25.0));
    assemble_chat_lines(rows, crop, region, x, y, roster)
}

/// `read_crop` without the text-finder model: the lines are cut on the chat's line grid (see `row_boxes`).
pub fn read_crop_rows(
    crop: &Frame,
    region: &ChatRegion,
    x: i32,
    y: i32,
    scale: f64,
    threads: Option<usize>,
    roster: Option<&mut Roster>,
) -> Vec<PipelineLine> {
    if crop.is_empty() {
        return Vec::new();
    }
    let img = preprocess(crop, scale, "raw");
    let Ok(frags) = crate::ocr::ocr_fragments_rows(&img, scale, threads, region.pitch) else {
        return Vec::new();
    };
    let rows = assemble_lines(frags, (4.0 * region.pitch).max(25.0));
    assemble_chat_lines(rows, crop, region, x, y, roster)
}

/// A game message without a timestamp ("Perro Solar 님에 대한 신고가 접수되었습니다.", "One on 00 님이 미안하다고
/// 합니다. [[i]] 키를 눌러…"): its own line, never the wrapped end of the chat line above it.
pub fn looks_system(text: &str) -> bool {
    static RX: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    RX.get_or_init(|| regex::Regex::new(r"\S\s+님(?:이|에|의|을|께)\s|\[\[|키를\s*눌러").unwrap())
        .is_match(text)
}

pub(crate) fn assemble_chat_lines(
    rows: Vec<AssembledRow>,
    crop: &Frame,
    region: &ChatRegion,
    x: i32,
    y: i32,
    mut roster: Option<&mut Roster>,
) -> Vec<PipelineLine> {
    let col = (region.x - x) as f64;
    let rows: Vec<AssembledRow> = rows
        .into_iter()
        .filter(|r| col - 2.0 * region.pitch <= r.x && r.x <= col + 2.5 * region.pitch)
        .collect();
    let ts_rows: Vec<&AssembledRow> = rows
        .iter()
        .filter(|r| split_ts(&r.text).0.is_some())
        .collect();
    let wrap_w = if ts_rows.is_empty() {
        rows.iter().map(|r| r.x + r.w).fold(0.0_f64, f64::max)
    } else {
        ts_rows.iter().map(|r| r.x + r.w).fold(0.0_f64, f64::max)
    };

    // where timestamped lines start: a wrapped row starts there too (TFT's typing box and trait list do not)
    let ts_x = {
        let xs: Vec<f64> = ts_rows.iter().map(|r| r.x).collect();
        if xs.is_empty() { None } else { Some(median_f64(xs)) }
    };

    struct Draft {
        raw: String,
        score: f64,
        y: i32,
        cy: f64,
        // top of the draft's last row: a row cut by the bottom of the area keeps its top, not its middle
        last_top: f64,
        right: f64,
    }
    let mut drafts: Vec<Draft> = Vec::new();
    for r in rows {
        let (ts, _) = split_ts(&r.text);
        // without timestamps, a row that starts like a chat line ("Name (Champion) ...") is a new line
        let new_line = ts.is_some()
            || (region.no_stamps && crate::detect::starts_chat_line(&r.text))
            || looks_system(&r.text);
        if !new_line {
            if let Some(prev) = drafts.last_mut() {
                // TFT: a wrapped row sits about one line down; its typing box sits about 1.4 lines down (measured
                // top to top, as the typing box may be cut off at the bottom of the area)
                let near = if crate::detect::is_tft() {
                    r.y - prev.last_top < 1.25 * region.pitch
                } else {
                    r.cy - prev.cy < 1.6 * region.pitch
                };
                if near
                    && prev.right >= wrap_w - 4.0 * region.pitch
                    && !(crate::detect::is_tft() && ts_x.is_some_and(|tx| (r.x - tx).abs() > 0.5 * region.pitch))
                    // TFT chat text is always white over a busy board, so the colour test only misleads there
                    && (crate::detect::is_tft() || same_color(
                        crop,
                        (
                            prev.right - 4.0 * region.pitch,
                            (prev.y - y) as f64,
                            prev.right,
                            (prev.y - y) as f64 + region.pitch,
                        ),
                        (r.x, r.y, r.x + r.w, r.y + r.h),
                    ))
                {
                    prev.raw.push(' ');
                    prev.raw.push_str(&r.text);
                    prev.cy = r.cy;
                    prev.last_top = r.y;
                    prev.right = r.x + r.w;
                    continue;
                }
            }
        }
        drafts.push(Draft {
            raw: r.text,
            score: r.score,
            y: r.y as i32 + y,
            cy: r.cy,
            last_top: r.y,
            right: r.x + r.w,
        });
    }

    let mut texts = Vec::with_capacity(drafts.len());
    for d in &drafts {
        let c = canon(&d.raw);
        if let Some(ref mut rst) = roster {
            rst.observe(&c);
        }
        texts.push(c);
    }

    let roster_ref = roster.as_deref();
    drafts
        .into_iter()
        .zip(texts)
        .map(|(d, text)| {
            let (ts, _) = split_ts(&text);
            let info = classify_with(&text, roster_ref, !region.no_stamps);
            PipelineLine {
                raw: d.raw,
                text,
                score: d.score,
                y: d.y,
                ts,
                info,
            }
        })
        .collect()
}

#[cfg(test)]
mod system_line_tests {
    use super::looks_system;

    #[test]
    fn korean_system_lines_are_their_own_lines() {
        assert!(looks_system("Perro Solar 님에 대한 신고가 접수되었습니다."));
        assert!(looks_system("One on 00 님이 미안하다고 합니다. [[i]] 키를 눌러 괜찮다고 할 수 있습니다."));
        assert!(!looks_system("hablas mucho"));
        assert!(!looks_system("미드님이 왜 저래"));
    }
}
