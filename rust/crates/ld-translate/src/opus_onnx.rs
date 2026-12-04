//! Direct offline translators: Helsinki-NLP Opus-MT (MarianMT) models exported to ONNX (Xenova's quantized
//! exports), one language pair each ("es" -> "en"). They take the place of the Python app's Argos packs, which
//! need CTranslate2. Same encoder/decoder layout as M2M-100 (see `m2m_onnx`), but:
//! - the tokenizer is SentencePiece Unigram (best split by score), not BPE;
//! - there are no language tokens: the input ends with `</s>` and decoding starts from `<pad>`.
use ndarray::{Array2, ArrayD};
use ort::session::Session;
use ort::value::TensorRef;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use unicode_normalization::UnicodeNormalization;

pub const FILES: [&str; 3] = ["tokenizer.json", "encoder_model_quantized.onnx", "decoder_model_quantized.onnx"];

pub struct UnigramTokenizer {
    pieces: HashMap<String, (i64, f64)>,
    id_to_piece: Vec<String>,
    max_len: usize,
    unk_id: i64,
    unk_score: f64,
    eos_id: i64,
    pad_id: i64,
}

impl UnigramTokenizer {
    pub fn from_json_str(raw: &str) -> Result<Self, String> {
        let v: Value = serde_json::from_str(raw).map_err(|e| format!("parse tokenizer.json: {e}"))?;
        if v.pointer("/model/type").and_then(|t| t.as_str()) != Some("Unigram") {
            return Err("tokenizer.json is not a Unigram model".into());
        }
        let vocab = v.pointer("/model/vocab").and_then(|x| x.as_array()).ok_or("tokenizer.json missing vocab")?;
        let mut pieces = HashMap::with_capacity(vocab.len());
        let mut id_to_piece = Vec::with_capacity(vocab.len());
        let (mut max_len, mut min_score) = (1usize, 0f64);
        for (i, item) in vocab.iter().enumerate() {
            let piece = item.get(0).and_then(|p| p.as_str()).unwrap_or("").to_string();
            let score = item.get(1).and_then(|s| s.as_f64()).unwrap_or(0.0);
            max_len = max_len.max(piece.chars().count());
            min_score = min_score.min(score);
            pieces.insert(piece.clone(), (i as i64, score));
            id_to_piece.push(piece);
        }
        let mut special = HashMap::new();
        if let Some(arr) = v.get("added_tokens").and_then(|x| x.as_array()) {
            for t in arr {
                if let (Some(c), Some(id)) = (t.get("content").and_then(|c| c.as_str()), t.get("id").and_then(|i| i.as_i64())) {
                    special.insert(c.to_string(), id);
                    if id as usize >= id_to_piece.len() {
                        id_to_piece.resize(id as usize + 1, String::new());
                    }
                    id_to_piece[id as usize] = c.to_string();
                }
            }
        }
        let unk_id = v.pointer("/model/unk_id").and_then(|u| u.as_i64()).or(special.get("<unk>").copied()).unwrap_or(1);
        Ok(Self {
            pieces,
            id_to_piece,
            max_len: max_len.min(32),
            unk_id,
            unk_score: min_score - 10.0,
            eos_id: special.get("</s>").copied().unwrap_or(0),
            pad_id: special.get("<pad>").copied().ok_or("tokenizer.json has no <pad>")?,
        })
    }

    /// The best-scoring split of one "▁word" into pieces (Viterbi); a character no piece covers is `<unk>`.
    fn split(&self, word: &str) -> Vec<i64> {
        let chars: Vec<char> = word.chars().collect();
        let n = chars.len();
        let mut best: Vec<(f64, usize, i64)> = vec![(f64::NEG_INFINITY, 0, 0); n + 1];
        best[0].0 = 0.0;
        for end in 1..=n {
            for start in end.saturating_sub(self.max_len)..end {
                if best[start].0 == f64::NEG_INFINITY {
                    continue;
                }
                let piece: String = chars[start..end].iter().collect();
                let cand = match self.pieces.get(&piece) {
                    Some(&(id, score)) => Some((best[start].0 + score, id)),
                    None if end - start == 1 => Some((best[start].0 + self.unk_score, self.unk_id)),
                    None => None,
                };
                if let Some((score, id)) = cand {
                    if score > best[end].0 {
                        best[end] = (score, start, id);
                    }
                }
            }
        }
        let mut ids = Vec::new();
        let mut at = n;
        while at > 0 {
            let (_, start, id) = best[at];
            ids.push(id);
            at = start;
        }
        ids.reverse();
        ids
    }

    pub fn encode(&self, text: &str) -> Vec<i64> {
        let normalized: String = text.nfkc().collect();
        let mut ids = Vec::new();
        for word in normalized.split_whitespace() {
            ids.extend(self.split(&format!("\u{2581}{word}")));
        }
        ids.push(self.eos_id);
        ids
    }

    pub fn decode(&self, ids: &[i64]) -> String {
        let mut out = String::new();
        for &id in ids {
            if id == self.eos_id || id == self.pad_id || id == self.unk_id {
                continue;
            }
            if let Some(p) = self.id_to_piece.get(id as usize) {
                out.push_str(p);
            }
        }
        out.replace('\u{2581}', " ").trim().to_string()
    }
}

struct OpusEngine {
    tokenizer: UnigramTokenizer,
    encoder: Session,
    decoder: Session,
}

fn input_name(s: &Session, want: &str) -> Option<String> {
    s.inputs().iter().map(|i| i.name().to_string()).find(|n| n.contains(want))
}

impl OpusEngine {
    fn load(dir: &Path) -> Result<Self, String> {
        let raw = std::fs::read_to_string(dir.join(FILES[0])).map_err(|e| format!("read tokenizer: {e}"))?;
        Ok(Self {
            tokenizer: UnigramTokenizer::from_json_str(&raw)?,
            encoder: crate::m2m_onnx::build_session(&dir.join(FILES[1]))?,
            decoder: crate::m2m_onnx::build_session(&dir.join(FILES[2]))?,
        })
    }

    fn run(&mut self, text: &str) -> Result<String, String> {
        let enc_ids = self.tokenizer.encode(text);
        let n = enc_ids.len();
        if n <= 1 {
            return Ok(String::new());
        }
        let ids = Array2::from_shape_vec((1, n), enc_ids).map_err(|e| e.to_string())?;
        let mask = Array2::<i64>::ones((1, n));
        let (e_ids, e_mask) = (input_name(&self.encoder, "input_ids"), input_name(&self.encoder, "attention_mask"));
        let (d_ids, d_hid, d_mask) = (
            input_name(&self.decoder, "input_ids").ok_or("decoder has no input_ids")?,
            input_name(&self.decoder, "hidden").ok_or("decoder has no encoder_hidden_states")?,
            input_name(&self.decoder, "mask"),
        );
        let hidden: ArrayD<f32> = {
            let ids_ref = TensorRef::from_array_view(ids.view()).map_err(|e| e.to_string())?;
            let mask_ref = TensorRef::from_array_view(mask.view()).map_err(|e| e.to_string())?;
            let e_ids = e_ids.ok_or("encoder has no input_ids")?;
            let out = match &e_mask {
                Some(m) => self.encoder.run(ort::inputs![e_ids.as_str() => ids_ref, m.as_str() => mask_ref]),
                None => self.encoder.run(ort::inputs![e_ids.as_str() => ids_ref]),
            }
            .map_err(|e| format!("opus encoder: {e}"))?;
            out[0].try_extract_array::<f32>().map_err(|e| e.to_string())?.to_owned()
        };
        let eos = self.tokenizer.eos_id;
        let mut cur = vec![self.tokenizer.pad_id];              // Marian starts decoding from <pad>
        for _ in 0..(n * 2 + 16).clamp(24, 128) {
            let dec = Array2::from_shape_vec((1, cur.len()), cur.clone()).map_err(|e| e.to_string())?;
            let next = {
                let dec_ref = TensorRef::from_array_view(dec.view()).map_err(|e| e.to_string())?;
                let hid_ref = TensorRef::from_array_view(hidden.view()).map_err(|e| e.to_string())?;
                let out = match &d_mask {
                    Some(m) => {
                        let mask_ref = TensorRef::from_array_view(mask.view()).map_err(|e| e.to_string())?;
                        self.decoder.run(ort::inputs![d_ids.as_str() => dec_ref, d_hid.as_str() => hid_ref, m.as_str() => mask_ref])
                    }
                    None => self.decoder.run(ort::inputs![d_ids.as_str() => dec_ref, d_hid.as_str() => hid_ref]),
                }
                .map_err(|e| format!("opus decoder: {e}"))?;
                let logits = out[0].try_extract_array::<f32>().map_err(|e| e.to_string())?;
                let shape = logits.shape().to_vec();
                if shape.len() != 3 || shape[1] == 0 {
                    return Err(format!("unexpected decoder logits shape: {shape:?}"));
                }
                let vocab = shape[2];
                let slice = logits.as_slice().ok_or("decoder logits non-contiguous")?;
                let row = &slice[(shape[1] - 1) * vocab..shape[1] * vocab];
                let mut best = (0usize, f32::NEG_INFINITY);
                for (i, &v) in row.iter().enumerate() {
                    // never pick <pad>: it is the start token, not a word
                    if v > best.1 && i as i64 != self.tokenizer.pad_id {
                        best = (i, v);
                    }
                }
                best.0 as i64
            };
            if next == eos {
                break;
            }
            cur.push(next);
            let gen = &cur[1..];
            if gen.len() >= 9 {
                let tail = &gen[gen.len() - 3..];
                if gen[..gen.len() - 3].windows(3).filter(|w| *w == tail).count() >= 2 {
                    break;                                       // stuck repeating itself
                }
            }
        }
        Ok(self.tokenizer.decode(&cur[1..]))
    }
}

/// The loaded models, at most 3 (a lobby can mix Spanish and Portuguese chat: no reload for every message).
static ENGINES: OnceLock<Mutex<Vec<(PathBuf, OpusEngine)>>> = OnceLock::new();

fn engines() -> &'static Mutex<Vec<(PathBuf, OpusEngine)>> {
    ENGINES.get_or_init(|| Mutex::new(Vec::new()))
}

pub fn clear_cache() {
    if let Ok(mut g) = engines().lock() {
        g.clear();
    }
}

pub fn translate(dir: &Path, text: &str) -> Result<String, String> {
    let mut g = engines().lock().map_err(|_| "opus mutex poisoned".to_string())?;
    let i = match g.iter().position(|(d, _)| d == dir) {
        Some(i) => i,
        None => {
            if g.len() >= 3 {
                g.remove(0);
            }
            g.push((dir.to_path_buf(), OpusEngine::load(dir)?));
            g.len() - 1
        }
    };
    g[i].1.run(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn unigram_picks_best_split_and_roundtrips() {
        let tok = json!({
            "added_tokens": [{"id": 0, "content": "</s>"}, {"id": 1, "content": "<unk>"}, {"id": 7, "content": "<pad>"}],
            "model": {"type": "Unigram", "unk_id": 1, "vocab": [
                ["</s>", 0.0], ["<unk>", 0.0], ["\u{2581}ho", -2.0], ["la", -2.0], ["\u{2581}hola", -1.0],
                ["\u{2581}", -3.0], ["h", -4.0]
            ]}
        });
        let t = UnigramTokenizer::from_json_str(&tok.to_string()).unwrap();
        assert_eq!(t.encode("hola"), vec![4, 0]);            // one piece beats "▁ho" + "la"
        assert_eq!(t.encode("hx"), vec![5, 6, 1, 0]);       // "x" is not in the vocabulary
        assert_eq!(t.decode(&[4, 0]), "hola");
        assert_eq!(t.pad_id, 7);
    }
}
