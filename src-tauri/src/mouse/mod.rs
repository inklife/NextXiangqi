pub mod types;

pub use types::*;

#[cfg(target_os = "windows")]
mod windows_impl;

#[cfg(target_os = "windows")]
pub use windows_impl::*;

/// Stub click for non-Windows platforms.
#[cfg(not(target_os = "windows"))]
pub async fn click(_hwnd: u64, _x: i32, _y: i32, _mode: MouseMode) -> anyhow::Result<()> {
    Err(anyhow::anyhow!("鼠标控制仅在 Windows 上可用"))
}
