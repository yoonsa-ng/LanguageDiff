use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use ld_core::langdetect::base;
use ld_core::paths::offline_dir;

pub const ARGOS_URL: &str = "https://argos-net.com/v1/";
pub const M2M: &str = "m2m100";
pub const M2M_DIRNAME: &str = "m2m100_418M_onnx";
pub const M2M_MB: u32 = 606;
pub const M2M_URL: &str = "https://huggingface.co/Xenova/m2m100_418M/resolve/9c374f0b7aca709787cea97b047bfbbd1559d177/";

pub struct M2mFileSpec {
    pub remote: &'static str,
    pub name: &'static str,
    pub bytes: u64,
    pub sha256: &'static str,
}

pub const M2M_FILES: &[M2mFileSpec] = &[
    M2mFileSpec {
        remote: "tokenizer.json",
        name: "tokenizer.json",
        bytes: 7988527,
        sha256: "03d9e111731c2d71f39a2c2a88499743e4c251385d07f0384b4349a23ba54363",
    },
    M2mFileSpec {
        remote: "onnx/encoder_model_quantized.onnx",
        name: "encoder_model_quantized.onnx",
        bytes: 287856370,
        sha256: "13a94e354a9140764eb81102d77d3ec6952d796e6f113c651eeb3c3443da0386",
    },
    M2mFileSpec {
        remote: "onnx/decoder_model_quantized.onnx",
        name: "decoder_model_quantized.onnx",
        bytes: 339181945,
        sha256: "6015e31c8976659aedb06058c4dadf0f400d087a3f9830f838e68f220d79bcb6",
    },
];

pub const M2M_LANGS: &[&str] = &[
    "en", "es", "pt", "fr", "de", "it", "pl", "tr", "ru", "uk", "vi", "ko", "ja", "zh", "nl", "ro", "cs", "hu", "el", "th", "id", "sv",
];

pub const PREFER_M2M: &[&str] = &["ru", "ja"];

pub struct PackSpec {
    pub id: &'static str,
    pub from: &'static str,
    pub to: &'static str,
    pub ver: &'static str,
    pub mb: u32,
}

pub const PACKS: &[PackSpec] = &[
    PackSpec { id: "es_en", from: "es", to: "en", ver: "1_9", mb: 271 },
    PackSpec { id: "pt_en", from: "pt", to: "en", ver: "1_9", mb: 66 },
    PackSpec { id: "fr_en", from: "fr", to: "en", ver: "1_9", mb: 63 },
    PackSpec { id: "de_en", from: "de", to: "en", ver: "1_3", mb: 143 },
    PackSpec { id: "it_en", from: "it", to: "en", ver: "1_0", mb: 83 },
    PackSpec { id: "pl_en", from: "pl", to: "en", ver: "1_9", mb: 68 },
    PackSpec { id: "tr_en", from: "tr", to: "en", ver: "1_5", mb: 114 },
    PackSpec { id: "ru_en", from: "ru", to: "en", ver: "1_9", mb: 149 },
    PackSpec { id: "vi_en", from: "vi", to: "en", ver: "1_9", mb: 62 },
    PackSpec { id: "ja_en", from: "ja", to: "en", ver: "1_1", mb: 111 },
    PackSpec { id: "zh_en", from: "zh", to: "en", ver: "1_9", mb: 71 },
    PackSpec { id: "pt_es", from: "pt", to: "es", ver: "1_0", mb: 64 },
    PackSpec { id: "es_pt", from: "es", to: "pt", ver: "1_0", mb: 64 },
    PackSpec { id: "en_es", from: "en", to: "es", ver: "1_0", mb: 83 },
    PackSpec { id: "en_pb", from: "en", to: "pb", ver: "1_9", mb: 63 },
    PackSpec { id: "en_fr", from: "en", to: "fr", ver: "1_9", mb: 62 },
    PackSpec { id: "en_de", from: "en", to: "de", ver: "1_3", mb: 143 },
    PackSpec { id: "en_it", from: "en", to: "it", ver: "1_0", mb: 83 },
    PackSpec { id: "en_pl", from: "en", to: "pl", ver: "1_9", mb: 64 },
    PackSpec { id: "en_tr", from: "en", to: "tr", ver: "1_5", mb: 114 },
    PackSpec { id: "en_ru", from: "en", to: "ru", ver: "1_9", mb: 186 },
    PackSpec { id: "en_vi", from: "en", to: "vi", ver: "1_9", mb: 64 },
    PackSpec { id: "en_ja", from: "en", to: "ja", ver: "1_1", mb: 114 },
    PackSpec { id: "en_zh", from: "en", to: "zh", ver: "1_9", mb: 67 },
    PackSpec { id: "en_zt", from: "en", to: "zt", ver: "1_9", mb: 67 },
];

/// Direct offline translators (Opus-MT on ONNX Runtime, `opus_onnx`): one language pair each, smaller and
/// usually better than M2M-100 for that pair. Pinned to a Hugging Face revision; (bytes, SHA-256) per file.
pub struct OpusSpec {
    pub id: &'static str,
    pub from: &'static str,
    pub to: &'static str,
    pub repo: &'static str,
    pub rev: &'static str,
    pub mb: u32,
    pub tokenizer: (u64, &'static str),
    pub encoder: (u64, &'static str),
    pub decoder: (u64, &'static str),
}

pub const OPUS: &[OpusSpec] = &[
    OpusSpec { id: "opus_es_en", from: "es", to: "en", repo: "Xenova/opus-mt-es-en", rev: "eadfd7c658a9d8929ac3b8e996b68a68e2c7d480", mb: 119,
        tokenizer: (6262682, "285eb29e7155ee48851a77960797813f86a125f70d2c1a124f613f1fbd2b19c3"),
        encoder: (52899742, "c01e70f8455efc350831aa2af7ed187b16829241f0018ba07d1ba643a391bc18"),
        decoder: (59842102, "d518f1f0041b2831f0aeb5a087cf899742cd9d4b574f6b98ad9f816b8c06925b") },
    OpusSpec { id: "opus_pt_en", from: "pt", to: "en", repo: "Xenova/opus-mt-ROMANCE-en", rev: "f60feaabe8bb435a5871e7702b25f53a01e770f8", mb: 119,
        tokenizer: (6120151, "34979cc78f4dfa92f7b39ad8f0d4068dc7d1be61940f09db5ac77818e013bd99"),
        encoder: (52899741, "13750ba31ee80c88f6bbb28aa03320674c50394efb95f791d5c4f5c8894232bf"),
        decoder: (59842101, "955cc7be5a942ddef39e9721b7abd888837f41ba65983a86eb428b1bbf23e05c") },
    OpusSpec { id: "opus_fr_en", from: "fr", to: "en", repo: "Xenova/opus-mt-fr-en", rev: "6b166a182780e118c997879d0ad5be4b53671644", mb: 113,
        tokenizer: (5637839, "8391785c1a2139e7af4678571ccd8dc654ecbb72e4be186940f65d7c604f0246"),
        encoder: (50090398, "e727cb26ac6bf816394c49671af69c9ae5798868fed1e40849872415dffc1772"),
        decoder: (57010810, "8c5a0c5d113a1c4c5ae46e014aacf770f3bff2109fe8b74ead6aae5c5f408ffc") },
    OpusSpec { id: "opus_de_en", from: "de", to: "en", repo: "Xenova/opus-mt-de-en", rev: "399dfd68706739fffd503f876093e455ae268a06", mb: 111,
        tokenizer: (5498450, "8e0fcf45621ea87fa680c7f9969c37a7f819c1f4c7658a2e6e0879b866a14b17"),
        encoder: (49366942, "4cedda8f8c89b72a42b3c6cd1e7a27f2de24457093e3bf80cb3e46829641fcd8"),
        decoder: (56281702, "e44c1c4b50e8f51e49d4d5e54a9af1550dc74763d4023644a38af62611e6efc9") },
    OpusSpec { id: "opus_it_en", from: "it", to: "en", repo: "Xenova/opus-mt-it-en", rev: "fd0b89b9c052adc1f2f64152f555aa17353728be", mb: 136,
        tokenizer: (7942314, "c19e1dac8287ec5c5d47a0d81be5e0fd11755666b996c764ef4d13bb8117e3a2"),
        encoder: (60773278, "a025d2d85c90da23880116b67175e43e71921d8d2bf446b9f1eacdc86015aa4c"),
        decoder: (67777150, "203bac7b98e438e65e1ddfcbec254ffb6811e6a8f4f71e93517ca9550323bf6e") },
    OpusSpec { id: "opus_pl_en", from: "pl", to: "en", repo: "Xenova/opus-mt-pl-en", rev: "aeaf0e003b045248c28a559a5ce6027b54ebdaba", mb: 117,
        tokenizer: (6118576, "788e7e69a1dcb862ced197e440581bfcb672b37173dd0c5ff55649c7c8394f74"),
        encoder: (52095390, "2416eb3c6db52a2d116539bf673b596e6a3d1453153b17778e85c9f55249c832"),
        decoder: (59031466, "a459f0f27fcb96752c6b2c7cc14e576fe2049247c5dc310283fb783cce6908ca") },
    OpusSpec { id: "opus_tr_en", from: "tr", to: "en", repo: "Xenova/opus-mt-tr-en", rev: "78247f41f354af036d24e6f0f8a3d02c6806f96e", mb: 116,
        tokenizer: (6123578, "1aef432629956f2df4e06b2c7e703daaddcaf0c23ab45c7bfd5d253be954f32f"),
        encoder: (51562398, "b9b73903b99de7303f3c465b335a9cb695ba6c9c93ef527064f5fe2cf7a3235f"),
        decoder: (58494310, "70a8a968a4fe8cbf75733fb287957e53c204f17513ff7445e5a68e66874f1ec4") },
    OpusSpec { id: "opus_ru_en", from: "ru", to: "en", repo: "Xenova/opus-mt-ru-en", rev: "afe8c6c738ec81b6d033fd8f44f9678a639a7c67", mb: 117,
        tokenizer: (7205388, "981cd3d9fef6bb4dda8082afda716b65deb6717cb3ef35ac0b57002c09dec2bb"),
        encoder: (51628446, "c10df0466540534bb70c4402d539c349b8bfa9968184cad89f51408cf13e7eb7"),
        decoder: (58560874, "d880abf58612013815554ef55c98d0f28b68190b2cb6f65c39d6e834f51dda8c") },
    OpusSpec { id: "opus_vi_en", from: "vi", to: "en", repo: "Xenova/opus-mt-vi-en", rev: "541dfd72ec07e8f1563795e0224408ad8d729e80", mb: 106,
        tokenizer: (5169708, "c41cc5afd26c053770b60e1031577bb7a8e2f3c2eeacde2a34f5c15abfd4eafd"),
        encoder: (47133597, "fa7bd78e8bed6bdc03728f62f1592c4bb52d9e12795496604c1e990e102abdb2"),
        decoder: (54030909, "7ba31d206ad237dbd35dbf46b9fe4d0368c082fd9e2d0e9603bd709facf4119d") },
    OpusSpec { id: "opus_ja_en", from: "ja", to: "en", repo: "Xenova/opus-mt-ja-en", rev: "1a906cfaaf7c8f4193f67f5885c082aa6dbd9d16", mb: 114,
        tokenizer: (5991485, "770ff2855437cf44f1f110550c5a9dca773253a167aeac36076b2073d259aa3b"),
        encoder: (50705822, "345262b16bcdda1468b0f3380c112b7ce79f731176b4b1d21f6edd5b2ae0d25c"),
        decoder: (57631042, "ec639efdbb8dd9a5c458ab3aeeaee34402b21200eb9c24a95a32a16f0bb22d66") },
    OpusSpec { id: "opus_zh_en", from: "zh", to: "en", repo: "Xenova/opus-mt-zh-en", rev: "39d480d52a9ea3065a1f117adfe4dbc55de10e6f", mb: 119,
        tokenizer: (6381339, "b306d0301cf280bfd647d7067b5ade2a97b987e6d678df110703c002433643ff"),
        encoder: (52899742, "84d5e171b626bc8b6b220d022ac58696e9528c25deeacca62b5cbf4364547a99"),
        decoder: (59842102, "debcc3054b9ff9aaed972bd6e251a459abe1e2f1402da1efa63163dc2f46ef73") },
    OpusSpec { id: "opus_ko_en", from: "ko", to: "en", repo: "Xenova/opus-mt-ko-en", rev: "d9fa1ac6008242100fecb4fff9b0a5917a1be81f", mb: 119,
        tokenizer: (6487044, "147a41edd62b08c79be8cfe6d3102ad19d8a964ac061b4bd6840ac45d0112011"),
        encoder: (52899741, "210e1d2cb5b457cdeeffe288099cc9d1df9f13c35dc3d39fde4ba252af877380"),
        decoder: (59842101, "0c961ea33a62ea84e73c9ec94c0737e65d06b5f73a7d0398b018fbbb7262d929") },
];

pub fn opus(pid: &str) -> Option<&'static OpusSpec> {
    OPUS.iter().find(|o| o.id == pid)
}

/// The direct translator for this pair, if there is one ("pt" -> "en" is the Romance-languages model).
pub fn opus_pair(src: &str, target: &str) -> Option<&'static OpusSpec> {
    let (s, t) = (base(src), base(target));
    OPUS.iter().find(|o| o.from == s && o.to == t)
}

fn opus_files(o: &OpusSpec) -> [(&'static str, &'static str, u64, &'static str); 3] {
    [
        ("tokenizer.json", crate::opus_onnx::FILES[0], o.tokenizer.0, o.tokenizer.1),
        ("onnx/encoder_model_quantized.onnx", crate::opus_onnx::FILES[1], o.encoder.0, o.encoder.1),
        ("onnx/decoder_model_quantized.onnx", crate::opus_onnx::FILES[2], o.decoder.0, o.decoder.1),
    ]
}

pub fn pack_target(target: &str) -> String {
    match target {
        "pt" => "pb".to_string(),
        "zh-Hans" => "zh".to_string(),
        "zh-Hant" => "zt".to_string(),
        _ => base(target),
    }
}

pub fn direct_pack(src: &str, target: &str) -> Option<&'static str> {
    let s = base(src);
    let t1 = pack_target(target);
    let t2 = base(target);
    for to in [t1.as_str(), t2.as_str()] {
        let pid = format!("{s}_{to}");
        if let Some(p) = PACKS.iter().find(|p| p.id == pid) {
            return Some(p.id);
        }
    }
    None
}

pub fn packs_into(target: &str) -> Vec<&'static str> {
    PACKS
        .iter()
        .filter(|p| direct_pack(p.from, target) == Some(p.id))
        .map(|p| p.id)
        .collect()
}

pub fn m2m_code(code: &str) -> Option<&'static str> {
    let b = base(code);
    M2M_LANGS.iter().copied().find(|&c| c == b)
}

pub fn size_mb(pid: &str) -> u32 {
    if pid == M2M {
        M2M_MB
    } else if let Some(o) = opus(pid) {
        o.mb
    } else {
        PACKS.iter().find(|p| p.id == pid).map(|p| p.mb).unwrap_or(0)
    }
}

pub fn folder_name(pid: &str) -> String {
    if pid == M2M {
        return M2M_DIRNAME.to_string();
    }
    if let Some(o) = opus(pid) {
        return format!("opus-mt-{}-{}", o.from, o.to);
    }
    let p = PACKS.iter().find(|p| p.id == pid).expect("unknown pack id");
    format!("translate-{}_{}-{}", p.from, p.to, p.ver)
}

fn candidates(base_dir: &Path, pid: &str) -> Vec<PathBuf> {
    let name = folder_name(pid);
    let mut out = vec![base_dir.join(&name)];
    if pid != M2M && opus(pid).is_none() {
        if let Some(home) = dirs::home_dir() {
            out.push(
                home.join(".local")
                    .join("share")
                    .join("argos-translate")
                    .join("packages")
                    .join(name),
            );
        }
    }
    out
}

fn has_tokenizer(d: &Path) -> bool {
    d.join("bpe.model").is_file() || d.join("sentencepiece.model").is_file()
}

pub fn pack_dir_in(base_dir: &Path, pid: &str) -> Option<PathBuf> {
    for d in candidates(base_dir, pid) {
        if pid == M2M {
            if M2M_FILES.iter().all(|f| d.join(f.name).is_file()) {
                return Some(d);
            }
        } else if opus(pid).is_some() {
            if crate::opus_onnx::FILES.iter().all(|f| d.join(f).is_file()) {
                return Some(d);
            }
        } else if d.join("model").join("model.bin").is_file() && has_tokenizer(&d) {
            return Some(d);
        }
    }
    None
}

pub fn pack_dir(pid: &str) -> Option<PathBuf> {
    pack_dir_in(&offline_dir(), pid)
}

pub fn is_ours(pid: &str) -> bool {
    pack_dir(pid) == Some(offline_dir().join(folder_name(pid)))
}

pub fn libraries_ok() -> bool {
    ld_core::ort_env::find_ort_dll().is_some()
}

pub fn installed_packs_in(base_dir: &Path) -> HashSet<String> {
    if !libraries_ok() {
        return HashSet::new();
    }
    // M2M-100 and the direct Opus-MT models run here (ONNX Runtime). Argos packs left on disk by the Python app
    // cannot be used: counting them would make route() pick one ("pt_en") and the message come back untranslated.
    std::iter::once(M2M)
        .chain(OPUS.iter().map(|o| o.id))
        .filter(|pid| pack_dir_in(base_dir, pid).is_some())
        .map(|s| s.to_string())
        .collect()
}

/// Packs present on disk regardless of whether native CTranslate2 runtime is compiled in.
pub fn downloaded_packs_in(base_dir: &Path) -> HashSet<String> {
    PACKS
        .iter()
        .map(|p| p.id)
        .chain(std::iter::once(M2M))
        .filter(|pid| pack_dir_in(base_dir, pid).is_some())
        .map(|s| s.to_string())
        .collect()
}

pub fn installed_packs() -> HashSet<String> {
    installed_packs_in(&offline_dir())
}

pub fn installed() -> bool {
    !installed_packs().is_empty()
}

pub fn route(src: &str, target: &str, have: Option<&HashSet<String>>) -> Option<String> {
    let owned;
    let have_set = match have {
        Some(h) => h,
        None => {
            owned = installed_packs();
            &owned
        }
    };
    if src.is_empty() || base(src) == base(target) {
        return None;
    }
    if let Some(o) = opus_pair(src, target) {
        if have_set.contains(o.id) {
            return Some(o.id.to_string());                   // a direct translator for this pair comes first
        }
    }
    let m2m_ok = have_set.contains(M2M) && m2m_code(src).is_some() && m2m_code(target).is_some();
    if m2m_ok && PREFER_M2M.contains(&base(src).as_str()) {
        return Some(M2M.to_string());
    }
    if let Some(pid) = direct_pack(src, target) {
        if have_set.contains(pid) {
            return Some(pid.to_string());
        }
    }
    if m2m_ok {
        Some(M2M.to_string())
    } else {
        None
    }
}

pub fn translate_offline(text: &str, src: &str, to: &str) -> Result<Option<String>, String> {
    if !libraries_ok() {
        return Ok(None);
    }
    let Some(pid) = route(src, to, None) else {
        return Ok(None);
    };
    if let Some(o) = opus(&pid) {
        let Some(dir) = pack_dir(o.id) else {
            return Ok(None);
        };
        let out = crate::opus_onnx::translate(&dir, text)?;
        return Ok(if out.is_empty() { None } else { Some(out) });
    }
    if pid != M2M {
        return Ok(None);
    }
    let Some(dir) = pack_dir(M2M) else {
        return Ok(None);
    };
    let (Some(src_c), Some(tgt_c)) = (m2m_code(src), m2m_code(to)) else {
        return Ok(None);
    };
    let out = crate::m2m_onnx::translate(&dir, text, src_c, tgt_c)?;
    if out.is_empty() {
        Ok(None)
    } else {
        Ok(Some(out))
    }
}

fn sha256_file(path: &Path) -> std::io::Result<String> {
    let mut f = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn fetch_url(
    url: &str,
    dest: &Path,
    done_before: u64,
    total_all: u64,
    progress: &mut dyn FnMut(u64, u64),
    cancelled: &AtomicBool,
) -> Result<u64, String> {
    let agent = crate::http_agent(std::time::Duration::from_secs(30), "LanguageDiff");
    let resp = agent.get(url).call().map_err(|e| e.to_string())?;
    let total = resp
        .header("Content-Length")
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    let mut reader = resp.into_reader();
    let mut file = std::fs::File::create(dest).map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; 64 * 1024];
    let mut done: u64 = 0;
    loop {
        if cancelled.load(Ordering::Relaxed) {
            return Err("cancelled".to_string());
        }
        let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        done += n as u64;
        progress(done_before + done, if total_all > 0 { total_all } else { total });
    }
    if total > 0 && done != total {
        return Err("download incomplete".to_string());
    }
    Ok(done)
}

fn move_dir(src: &Path, dst: &Path) -> std::io::Result<()> {
    let _ = std::fs::remove_dir_all(dst);
    if std::fs::rename(src, dst).is_ok() {
        return Ok(());
    }
    copy_dir_recursive(src, dst)?;
    let _ = std::fs::remove_dir_all(src);
    Ok(())
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let p = entry.path();
        let target = dst.join(entry.file_name());
        if p.is_dir() {
            copy_dir_recursive(&p, &target)?;
        } else {
            std::fs::copy(&p, &target)?;
        }
    }
    Ok(())
}

pub fn download_pack_to(
    base_dir: &Path,
    pid: &str,
    argos_base_url: &str,
    m2m_base_url: &str,
    mut progress: impl FnMut(u64, u64),
    cancelled: &AtomicBool,
) -> Result<(), String> {
    std::fs::create_dir_all(base_dir).map_err(|e| e.to_string())?;
    let name = folder_name(pid);
    if pid == M2M {
        let tmp = base_dir.join(format!("{name}.part"));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
        let total: u64 = M2M_FILES.iter().map(|f| f.bytes).sum();
        let mut done: u64 = 0;
        let res = (|| -> Result<(), String> {
            for f in M2M_FILES {
                let url = format!("{m2m_base_url}{}", f.remote);
                let dest = tmp.join(f.name);
                done += fetch_url(&url, &dest, done, total, &mut progress, cancelled)?;
                let meta = std::fs::metadata(&dest).map_err(|e| e.to_string())?;
                if meta.len() != f.bytes || sha256_file(&dest).map_err(|e| e.to_string())? != f.sha256 {
                    return Err(format!("{} is not the expected file", f.name));
                }
            }
            move_dir(&tmp, &base_dir.join(&name)).map_err(|e| e.to_string())?;
            Ok(())
        })();
        let _ = std::fs::remove_dir_all(&tmp);
        res?;
    } else if let Some(o) = opus(pid) {
        let tmp = base_dir.join(format!("{name}.part"));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
        let files = opus_files(o);
        let total: u64 = files.iter().map(|f| f.2).sum();
        let mut done: u64 = 0;
        let res = (|| -> Result<(), String> {
            for (remote, local, bytes, sha) in files {
                let url = format!("https://huggingface.co/{}/resolve/{}/{remote}", o.repo, o.rev);
                let dest = tmp.join(local);
                done += fetch_url(&url, &dest, done, total, &mut progress, cancelled)?;
                let meta = std::fs::metadata(&dest).map_err(|e| e.to_string())?;
                if meta.len() != bytes || sha256_file(&dest).map_err(|e| e.to_string())? != sha {
                    return Err(format!("{local} is not the expected file"));
                }
            }
            move_dir(&tmp, &base_dir.join(&name)).map_err(|e| e.to_string())?;
            Ok(())
        })();
        let _ = std::fs::remove_dir_all(&tmp);
        res?;
    } else {
        let part = base_dir.join(format!("{name}.part"));
        let tmp = base_dir.join(format!("{name}.unpack"));
        let res = (|| -> Result<(), String> {
            let url = format!("{argos_base_url}{name}.argosmodel");
            fetch_url(&url, &part, 0, 0, &mut progress, cancelled)?;
            let _ = std::fs::remove_dir_all(&tmp);
            std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
            let f = std::fs::File::open(&part).map_err(|e| e.to_string())?;
            let mut zw = zip::ZipArchive::new(f).map_err(|e| e.to_string())?;
            for i in 0..zw.len() {
                let mut entry = zw.by_index(i).map_err(|e| e.to_string())?;
                let raw_name = entry.name().map_err(|e| e.to_string())?.to_string();
                let rel = Path::new(&raw_name);
                // only names that stay inside the folder: no .., and no root or drive (C:\) at the start
                if raw_name.starts_with('/')
                    || raw_name.starts_with('\\')
                    || rel.components().any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
                {
                    return Err("unexpected file in the language pack".to_string());
                }
                let out_path = tmp.join(rel);
                if entry.is_dir() {
                    std::fs::create_dir_all(&out_path).map_err(|e| e.to_string())?;
                } else {
                    if let Some(parent) = out_path.parent() {
                        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                    }
                    let mut out_f = std::fs::File::create(&out_path).map_err(|e| e.to_string())?;
                    std::io::copy(&mut entry, &mut out_f).map_err(|e| e.to_string())?;
                }
            }
            let inner = std::fs::read_dir(&tmp)
                .map_err(|e| e.to_string())?
                .filter_map(|e| e.ok().map(|x| x.path()))
                .find(|p| p.is_dir())
                .unwrap_or_else(|| tmp.clone());
            move_dir(&inner, &base_dir.join(&name)).map_err(|e| e.to_string())?;
            let _ = std::fs::remove_dir_all(&tmp);
            let _ = std::fs::remove_dir_all(base_dir.join(&name).join("stanza"));
            Ok(())
        })();
        let _ = std::fs::remove_file(&part);
        let _ = std::fs::remove_dir_all(&tmp);
        res?;
    }
    if pack_dir_in(base_dir, pid).is_none() {
        return Err("the download is incomplete".to_string());
    }
    Ok(())
}

pub fn download_pack(
    pid: &str,
    progress: impl FnMut(u64, u64),
    cancelled: &AtomicBool,
) -> Result<(), String> {
    download_pack_to(&offline_dir(), pid, ARGOS_URL, M2M_URL, progress, cancelled)
}

pub fn remove_pack(pid: &str) {
    if pid == M2M {
        crate::m2m_onnx::clear_cache();
    }
    if opus(pid).is_some() {
        crate::opus_onnx::clear_cache();
    }
    if is_ours(pid) {
        let _ = std::fs::remove_dir_all(offline_dir().join(folder_name(pid)));
    }
}
