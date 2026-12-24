pub mod azure_regions;
pub mod fonts;
pub mod key_guide;
pub mod raster;
pub mod recap;
pub mod report;
pub mod settings;
pub mod window;
pub mod winpos;

pub use fonts::{install_fonts, load_app_icon_rgba};
pub use settings::{SettingsApp, SettingsTab, UiAction};
pub use window::UiWindow;

pub fn open_url(url: &str) {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

        let op: Vec<u16> = "open\0".encode_utf16().collect();
        let target: Vec<u16> = std::ffi::OsStr::new(url)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        unsafe {
            ShellExecuteW(
                None,
                PCWSTR(op.as_ptr()),
                PCWSTR(target.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            );
        }
    }
}
