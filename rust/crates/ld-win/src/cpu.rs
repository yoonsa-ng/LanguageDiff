use std::time::Duration;
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetProcessAffinityMask, SetPriorityClass, SetProcessAffinityMask,
    BELOW_NORMAL_PRIORITY_CLASS,
};

pub const N_CPUS: usize = 4;

fn mask() -> usize {
    let n = std::thread::available_parallelism()
        .map(|v| v.get())
        .unwrap_or(4);
    // the last cores of the first 64 (an affinity mask covers 64 at most)
    let n = n.min(usize::BITS as usize);
    if n >= 8 {
        ((1usize << N_CPUS) - 1) << (n - N_CPUS)
    } else {
        0
    }
}

pub fn set_below_normal() -> bool {
    unsafe { SetPriorityClass(GetCurrentProcess(), BELOW_NORMAL_PRIORITY_CLASS).is_ok() }
}

pub fn limit() -> bool {
    let want = mask();
    if want == 0 {
        return true;
    }
    unsafe {
        let h = GetCurrentProcess();
        let mut cur: usize = 0;
        let mut sysm: usize = 0;
        if GetProcessAffinityMask(h, &mut cur, &mut sysm).is_ok() && cur == want {
            return true;
        }
        let effective = if sysm != 0 { want & sysm } else { want };
        SetProcessAffinityMask(h, effective).is_ok()
    }
}

pub fn keep_limited(every_secs: f64) {
    let dur = Duration::from_secs_f64(every_secs.max(0.5));
    std::thread::Builder::new()
        .name("lolchat-cpu".to_string())
        .spawn(move || loop {
            std::thread::sleep(dur);
            let _ = limit();
        })
        .ok();
}
