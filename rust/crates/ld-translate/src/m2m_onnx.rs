use ndarray::{Array2, ArrayD};
use ort::session::builder::GraphOptimizationLevel;
use ort::session::Session;
use ort::value::TensorRef;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use unicode_normalization::UnicodeNormalization;

pub struct M2mTokenizer {
    vocab: HashMap<String, i64>,
    id_to_token: Vec<String>,
    merges: HashMap<(String, String), usize>,
    added_tokens: HashMap<String, i64>,
    added_ids: HashSet<i64>,
    pad_id: i64,
    eos_id: i64,
    unk_id: i64,
}

impl M2mTokenizer {
    pub fn from_file(path: &Path) -> Result<Self, String> {
        let raw = std::fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
        Self::from_json_str(&raw)
    }

    pub fn from_json_str(raw: &str) -> Result<Self, String> {
        let v: Value = serde_json::from_str(raw).map_err(|e| format!("parse tokenizer.json: {e}"))?;

        let vocab_obj = v
            .pointer("/model/vocab")
            .and_then(|x| x.as_object())
            .ok_or("tokenizer.json missing model.vocab")?;

        let mut max_id = 0usize;
        let mut vocab = HashMap::with_capacity(vocab_obj.len());
        for (tok, idv) in vocab_obj {
            if let Some(id) = idv.as_i64() {
                if id >= 0 {
                    max_id = max_id.max(id as usize);
                    vocab.insert(tok.clone(), id);
                }
            }
        }

        let mut added_tokens = HashMap::new();
        let mut added_ids = HashSet::new();
        if let Some(arr) = v.get("added_tokens").and_then(|x| x.as_array()) {
            for item in arr {
                if let (Some(content), Some(id)) = (
                    item.get("content").and_then(|s| s.as_str()),
                    item.get("id").and_then(|i| i.as_i64()),
                ) {
                    if id >= 0 {
                        max_id = max_id.max(id as usize);
                        added_tokens.insert(content.to_string(), id);
                        added_ids.insert(id);
                    }
                }
            }
        }

        let mut id_to_token = vec![String::new(); max_id + 1];
        for (tok, &id) in &vocab {
            if (id as usize) < id_to_token.len() {
                id_to_token[id as usize] = tok.clone();
            }
        }
        for (tok, &id) in &added_tokens {
            if (id as usize) < id_to_token.len() && id_to_token[id as usize].is_empty() {
                id_to_token[id as usize] = tok.clone();
            }
        }

        let mut merges = HashMap::new();
        if let Some(arr) = v.pointer("/model/merges").and_then(|x| x.as_array()) {
            for (rank, entry) in arr.iter().enumerate() {
                if let Some(s) = entry.as_str() {
                    if let Some((a, b)) = s.split_once(' ') {
                        merges.insert((a.to_string(), b.to_string()), rank);
                    }
                } else if let Some(pair) = entry.as_array() {
                    if pair.len() == 2 {
                        if let (Some(a), Some(b)) = (pair[0].as_str(), pair[1].as_str()) {
                            merges.insert((a.to_string(), b.to_string()), rank);
                        }
                    }
                }
            }
        }

        let pad_id = vocab
            .get("<pad>")
            .or_else(|| added_tokens.get("<pad>"))
            .copied()
            .unwrap_or(1);
        let eos_id = vocab
            .get("</s>")
            .or_else(|| added_tokens.get("</s>"))
            .copied()
            .unwrap_or(2);
        let unk_id = vocab
            .get("<unk>")
            .or_else(|| added_tokens.get("<unk>"))
            .copied()
            .unwrap_or(3);

        Ok(Self {
            vocab,
            id_to_token,
            merges,
            added_tokens,
            added_ids,
            pad_id,
            eos_id,
            unk_id,
        })
    }

    pub fn lang_token_id(&self, code: &str) -> Result<i64, String> {
        let tag = format!("__{code}__");
        self.added_tokens
            .get(&tag)
            .or_else(|| self.vocab.get(&tag))
            .copied()
            .ok_or_else(|| format!("unsupported M2M-100 language tag: {tag}"))
    }

    fn bpe(&self, word: &str) -> Vec<String> {
        let mut syms: Vec<String> = word.chars().map(|c| c.to_string()).collect();
        if syms.len() <= 1 {
            return syms;
        }
        loop {
            let mut best: Option<(usize, usize)> = None; // (rank, index)
            for i in 0..syms.len() - 1 {
                if let Some(&rank) = self.merges.get(&(syms[i].clone(), syms[i + 1].clone())) {
                    if best.map(|(br, _)| rank < br).unwrap_or(true) {
                        best = Some((rank, i));
                    }
                }
            }
            let Some((_, idx)) = best else {
                break;
            };
            let merged = format!("{}{}", syms[idx], syms[idx + 1]);
            syms.splice(idx..=idx + 1, std::iter::once(merged));
            if syms.len() <= 1 {
                break;
            }
        }
        syms
    }

    pub fn encode(&self, text: &str, src_code: &str) -> Result<Vec<i64>, String> {
        let lang_id = self.lang_token_id(src_code)?;
        let normalized: String = text.nfkc().collect();
        let mut ids = vec![lang_id];
        for word in normalized.split_whitespace() {
            if word.is_empty() {
                continue;
            }
            let token_word = format!("\u{2581}{word}");
            for piece in self.bpe(&token_word) {
                let id = self.vocab.get(&piece).copied().unwrap_or(self.unk_id);
                ids.push(id);
            }
        }
        ids.push(self.eos_id);
        Ok(ids)
    }

    pub fn decode(&self, ids: &[i64]) -> String {
        let mut out = String::new();
        for &id in ids {
            if id <= 3 || id == self.pad_id || id == self.eos_id || self.added_ids.contains(&id) {
                continue;
            }
            if let Some(tok) = self.id_to_token.get(id as usize) {
                if tok.starts_with("__") && tok.ends_with("__") {
                    continue;
                }
                out.push_str(tok);
            }
        }
        out.replace('\u{2581}', " ").trim().to_string()
    }
}

struct M2mEngine {
    dir: PathBuf,
    tokenizer: M2mTokenizer,
    encoder: Session,
    decoder: Session,
    enc_ids_name: String,
    enc_mask_name: Option<String>,
    dec_ids_name: String,
    dec_hidden_name: String,
    dec_mask_name: Option<String>,
}

static ENGINE: OnceLock<Mutex<Option<M2mEngine>>> = OnceLock::new();

fn engine_lock() -> &'static Mutex<Option<M2mEngine>> {
    ENGINE.get_or_init(|| Mutex::new(None))
}

pub fn clear_cache() {
    if let Ok(mut g) = engine_lock().lock() {
        *g = None;
    }
}

pub(crate) fn build_session(model_path: &Path) -> Result<Session, String> {
    let env = ld_core::ort_env::ensure_ort()?;
    Session::builder(env)
        .map_err(|e| format!("m2m session builder: {e}"))?
        .with_optimization_level(GraphOptimizationLevel::Level3)
        .map_err(|e| format!("m2m opt level: {e}"))?
        .with_intra_threads(2)
        .map_err(|e| format!("m2m intra threads: {e}"))?
        .with_inter_threads(1)
        .map_err(|e| format!("m2m inter threads: {e}"))?
        .with_config_entry("session.intra_op.allow_spinning", "0")
        .map_err(|e| format!("m2m allow_spinning intra: {e}"))?
        .with_config_entry("session.inter_op.allow_spinning", "0")
        .map_err(|e| format!("m2m allow_spinning inter: {e}"))?
        .commit_from_file(model_path)
        .map_err(|e| format!("load {}: {e}", model_path.display()))
}

impl M2mEngine {
    fn load(dir: &Path) -> Result<Self, String> {
        let tokenizer = M2mTokenizer::from_file(&dir.join("tokenizer.json"))?;
        let encoder = build_session(&dir.join("encoder_model_quantized.onnx"))?;
        let decoder = build_session(&dir.join("decoder_model_quantized.onnx"))?;

        let enc_names: Vec<String> = encoder.inputs().iter().map(|i| i.name().to_string()).collect();
        let enc_ids_name = enc_names
            .iter()
            .find(|n| n.contains("input"))
            .or_else(|| enc_names.first())
            .cloned()
            .ok_or("encoder has no input_ids")?;
        let enc_mask_name = enc_names
            .iter()
            .find(|n| n.contains("mask"))
            .cloned();

        let dec_names: Vec<String> = decoder.inputs().iter().map(|i| i.name().to_string()).collect();
        let dec_ids_name = dec_names
            .iter()
            .find(|n| n.contains("input_ids"))
            .or_else(|| dec_names.first())
            .cloned()
            .ok_or("decoder has no input_ids")?;
        let dec_hidden_name = dec_names
            .iter()
            .find(|n| n.contains("hidden"))
            .cloned()
            .ok_or_else(|| format!("decoder inputs unexpected: {dec_names:?}"))?;
        let dec_mask_name = dec_names
            .iter()
            .find(|n| n.contains("mask"))
            .cloned();

        Ok(Self {
            dir: dir.to_path_buf(),
            tokenizer,
            encoder,
            decoder,
            enc_ids_name,
            enc_mask_name,
            dec_ids_name,
            dec_hidden_name,
            dec_mask_name,
        })
    }

    fn run_translate(&mut self, text: &str, src_code: &str, tgt_code: &str) -> Result<String, String> {
        let enc_ids = self.tokenizer.encode(text, src_code)?;
        let enc_len = enc_ids.len();
        if enc_len <= 2 {
            return Ok(text.to_string());
        }
        let tgt_lang_id = self.tokenizer.lang_token_id(tgt_code)?;
        let eos_id = self.tokenizer.eos_id;

        let enc_ids_arr = Array2::from_shape_vec((1, enc_len), enc_ids)
            .map_err(|e| format!("enc_ids shape: {e}"))?;
        let enc_mask_arr = Array2::<i64>::ones((1, enc_len));

        let enc_hidden: ArrayD<f32> = {
            let ids_ref = TensorRef::from_array_view(enc_ids_arr.view())
                .map_err(|e| format!("enc ids tensor: {e}"))?;
            let mask_ref = TensorRef::from_array_view(enc_mask_arr.view())
                .map_err(|e| format!("enc mask tensor: {e}"))?;
            let outputs = if let Some(ref mname) = self.enc_mask_name {
                self.encoder.run(ort::inputs![
                    self.enc_ids_name.as_str() => ids_ref,
                    mname.as_str() => mask_ref,
                ])
            } else {
                self.encoder.run(ort::inputs![
                    self.enc_ids_name.as_str() => ids_ref,
                ])
            }
            .map_err(|e| format!("m2m encoder run: {e}"))?;
            outputs[0]
                .try_extract_array::<f32>()
                .map_err(|e| format!("m2m encoder extract: {e}"))?
                .to_owned()
        };

        let max_new = (enc_len * 2 + 16).clamp(24, 96);
        let mut cur_ids: Vec<i64> = vec![eos_id, tgt_lang_id];

        for _ in 0..max_new {
            let cur_len = cur_ids.len();
            let dec_arr = Array2::from_shape_vec((1, cur_len), cur_ids.clone())
                .map_err(|e| format!("dec ids shape: {e}"))?;
            let next_id = {
                let dec_ref = TensorRef::from_array_view(dec_arr.view())
                    .map_err(|e| format!("dec ids tensor: {e}"))?;
                let hid_ref = TensorRef::from_array_view(enc_hidden.view())
                    .map_err(|e| format!("dec hidden tensor: {e}"))?;
                let outputs = if let Some(ref mname) = self.dec_mask_name {
                    let mask_ref = TensorRef::from_array_view(enc_mask_arr.view())
                        .map_err(|e| format!("dec mask tensor: {e}"))?;
                    self.decoder.run(ort::inputs![
                        self.dec_ids_name.as_str() => dec_ref,
                        self.dec_hidden_name.as_str() => hid_ref,
                        mname.as_str() => mask_ref,
                    ])
                } else {
                    self.decoder.run(ort::inputs![
                        self.dec_ids_name.as_str() => dec_ref,
                        self.dec_hidden_name.as_str() => hid_ref,
                    ])
                }
                .map_err(|e| format!("m2m decoder run: {e}"))?;

                let logits = outputs[0]
                    .try_extract_array::<f32>()
                    .map_err(|e| format!("m2m decoder logits: {e}"))?;
                let shape = logits.shape();
                if shape.len() != 3 || shape[1] == 0 || shape[2] == 0 {
                    return Err(format!("unexpected decoder logits shape: {shape:?}"));
                }
                let vocab = shape[2];
                let step = shape[1] - 1;
                let slice = logits.as_slice().ok_or("decoder logits non-contiguous")?;
                let row = &slice[step * vocab..(step + 1) * vocab];

                let mut best_id = 0usize;
                let mut best_val = f32::NEG_INFINITY;
                for (i, &val) in row.iter().enumerate() {
                    if val > best_val {
                        best_val = val;
                        best_id = i;
                    }
                }
                best_id as i64
            };

            if next_id == eos_id {
                break;
            }
            cur_ids.push(next_id);

            // Simple 3-gram repetition guard to stop greedy loops early.
            let gen = &cur_ids[2..];
            if gen.len() >= 9 {
                let tail = &gen[gen.len() - 3..];
                let repeats = gen[..gen.len() - 3]
                    .windows(3)
                    .filter(|w| *w == tail)
                    .count();
                if repeats >= 2 {
                    break;
                }
            }
        }

        Ok(self.tokenizer.decode(&cur_ids[2..]))
    }
}

pub fn translate(dir: &Path, text: &str, src_code: &str, tgt_code: &str) -> Result<String, String> {
    let mut guard = engine_lock().lock().map_err(|_| "m2m mutex poisoned".to_string())?;
    let reload = guard
        .as_ref()
        .map(|e| e.dir != dir)
        .unwrap_or(true);
    if reload {
        *guard = None;
        *guard = Some(M2mEngine::load(dir)?);
    }
    guard
        .as_mut()
        .expect("engine initialized")
        .run_translate(text, src_code, tgt_code)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn tokenizer_bpe_encode_decode_roundtrip() {
        let tok_json = json!({
            "added_tokens": [
                {"id": 0, "content": "<s>", "special": true},
                {"id": 1, "content": "<pad>", "special": true},
                {"id": 2, "content": "</s>", "special": true},
                {"id": 3, "content": "<unk>", "special": true},
                {"id": 100, "content": "__es__", "special": true},
                {"id": 101, "content": "__en__", "special": true}
            ],
            "model": {
                "type": "BPE",
                "vocab": {
                    "<s>": 0,
                    "<pad>": 1,
                    "</s>": 2,
                    "<unk>": 3,
                    "▁": 4,
                    "h": 5,
                    "o": 6,
                    "l": 7,
                    "a": 8,
                    "m": 9,
                    "u": 10,
                    "n": 11,
                    "d": 12,
                    "▁h": 13,
                    "ho": 14,
                    "la": 15,
                    "▁ho": 16,
                    "▁hola": 17,
                    "▁m": 18,
                    "un": 19,
                    "do": 20,
                    "▁mun": 21,
                    "▁mundo": 22
                },
                "merges": [
                    "▁ h",
                    "▁h o",
                    "l a",
                    "▁ho la",
                    "▁ m",
                    "u n",
                    "d o",
                    "▁m un",
                    "▁mun do"
                ]
            }
        });

        let tok = M2mTokenizer::from_json_str(&tok_json.to_string()).unwrap();
        let ids = tok.encode("hola   mundo", "es").unwrap();
        assert_eq!(ids, vec![100, 17, 22, 2]);
        assert_eq!(tok.decode(&ids), "hola mundo");
    }
}
