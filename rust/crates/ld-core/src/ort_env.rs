use std::path::PathBuf;

pub fn find_ort_dll() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("ORT_DYLIB_PATH") {
        let pb = PathBuf::from(p);
        if pb.is_file() {
            return Some(pb);
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let p = dir.join("onnxruntime.dll");
            if p.is_file() {
                return Some(p);
            }
        }
    }
    if let Some(root) = crate::paths::dev_repo_root() {
        for base in [root.join(".venv"), root.join("..").join(".venv")] {
            let p = base
                .join("Lib")
                .join("site-packages")
                .join("onnxruntime")
                .join("capi")
                .join("onnxruntime.dll");
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

#[cfg(feature = "ort")]
mod imp {
    use ort::environment::Environment;
    use std::sync::OnceLock;

    static ORT_ENV: OnceLock<Result<Environment, String>> = OnceLock::new();

    pub fn ensure_ort() -> Result<&'static Environment, String> {
        let res = ORT_ENV.get_or_init(|| {
            let dll = super::find_ort_dll()
                .ok_or_else(|| "onnxruntime.dll not found (check exe dir or ../.venv)".to_string())?;
            let env = ort::init_from(dll.to_string_lossy().as_ref())
                .map_err(|e| format!("ort init_from failed: {e}"))?
                .with_name("LanguageDiff")
                .build()
                .map_err(|e| format!("ort env build failed: {e}"))?;
            Ok(env)
        });
        res.as_ref().map_err(|e| e.clone())
    }
}

#[cfg(feature = "ort")]
pub use imp::ensure_ort;
