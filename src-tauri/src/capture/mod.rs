pub mod types;

pub use types::*;

#[cfg(target_os = "windows")]
mod windows_impl;

#[cfg(target_os = "windows")]
pub use windows_impl::*;

/// Enumerate all visible, non-minimized windows.
/// On non-Windows platforms this returns an empty list.
#[cfg(not(target_os = "windows"))]
pub fn enumerate_windows() -> Vec<WindowInfo> {
    vec![]
}

/// Capture a window screenshot.
/// On non-Windows platforms this always returns an error.
#[cfg(not(target_os = "windows"))]
pub fn capture_window(_hwnd: u64, _mode: CaptureMode) -> anyhow::Result<CapturedImage> {
    Err(anyhow::anyhow!("截图功能仅在 Windows 上可用"))
}
