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
    } else {
        PACKS.iter().find(|p| p.id == pid).map(|p| p.mb).unwrap_or(0)
    }
}

pub fn folder_name(pid: &str) -> String {
    if pid == M2M {
        return M2M_DIRNAME.to_string();
    }
    let p = PACKS.iter().find(|p| p.id == pid).expect("unknown pack id");
    format!("translate-{}_{}-{}", p.from, p.to, p.ver)
}

fn candidates(base_dir: &Path, pid: &str) -> Vec<PathBuf> {
    let name = folder_name(pid);
    let mut out = vec![base_dir.join(&name)];
    if pid != M2M {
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
    // Only M2M-100 runs here (ONNX Runtime). Argos packs left on disk by the Python app cannot be used: counting
    // them would make route() pick one ("pt_en") and the message would come back untranslated.
    std::iter::once(M2M)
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
                let raw_name = entry.name().to_string();
                let rel = Path::new(&raw_name);
                if raw_name.starts_with('/')
                    || raw_name.starts_with('\\')
                    || rel.components().any(|c| matches!(c, Component::ParentDir))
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
    if is_ours(pid) {
        let _ = std::fs::remove_dir_all(offline_dir().join(folder_name(pid)));
    }
}
