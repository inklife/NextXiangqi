/// Windows-specific screenshot and window enumeration implementation.
///
/// Background screenshot uses `PrintWindow` which works even when the window
/// is occluded or minimized. Foreground screenshot uses `BitBlt` to copy
/// directly from the screen DC.

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;

use anyhow::{bail, Context};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits,
    GetDC, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    SRCCOPY,
};
use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetWindowRect, GetWindowTextLengthW, GetWindowTextW,
    IsIconic, IsWindowVisible,
};

use super::types::{CaptureMode, CapturedImage, WindowInfo, WindowRect};

// ─── Window Enumeration ───────────────────────────────────────────────────────

/// Enumerate all visible top-level windows that have a non-empty title.
pub fn enumerate_windows() -> Vec<WindowInfo> {
    let mut windows: Vec<WindowInfo> = Vec::new();
    let ptr = &mut windows as *mut Vec<WindowInfo> as usize as isize;

    unsafe {
        let _ = EnumWindows(Some(enum_windows_callback), LPARAM(ptr));
    }

    windows
}

unsafe extern "system" fn enum_windows_callback(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // Skip invisible or iconic (minimized) windows
    if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
        return BOOL(1); // continue
    }

    // Get title
    let title_len = GetWindowTextLengthW(hwnd);
    if title_len == 0 {
        return BOOL(1);
    }
    let mut title_buf: Vec<u16> = vec![0u16; (title_len + 1) as usize];
    GetWindowTextW(hwnd, &mut title_buf);
    let title = OsString::from_wide(&title_buf[..title_len as usize])
        .to_string_lossy()
        .into_owned();

    // Get class name
    let mut class_buf: Vec<u16> = vec![0u16; 256];
    let class_len = GetClassNameW(hwnd, &mut class_buf) as usize;
    let class_name = OsString::from_wide(&class_buf[..class_len])
        .to_string_lossy()
        .into_owned();

    // Get window rect
    let mut rect = RECT::default();
    let _ = GetWindowRect(hwnd, &mut rect);

    let info = WindowInfo {
        hwnd: hwnd.0 as u64,
        title,
        class_name,
        rect: WindowRect {
            x: rect.left,
            y: rect.top,
            width: (rect.right - rect.left).max(0) as u32,
            height: (rect.bottom - rect.top).max(0) as u32,
        },
    };

    let windows = &mut *(lparam.0 as usize as *mut Vec<WindowInfo>);
    windows.push(info);

    BOOL(1) // continue enumeration
}

// ─── Screenshot ───────────────────────────────────────────────────────────────

/// Capture a window by its HWND handle.
///
/// - `Background` mode uses `PrintWindow` — works when the window is partially
///   occluded or behind other windows. May fail for hardware-accelerated
///   (WebGL/WebGPU) content; in that case fall back to `Foreground`.
/// - `Foreground` mode uses `BitBlt` to copy directly from the screen DC.
pub fn capture_window(hwnd: u64, mode: CaptureMode) -> anyhow::Result<CapturedImage> {
    let hwnd = HWND(hwnd as *mut core::ffi::c_void);

    // Determine client-area dimensions using DWM extended frame bounds for
    // accuracy, falling back to GetWindowRect.
    let (x, y, width, height) = get_window_bounds(hwnd)?;
    if width == 0 || height == 0 {
        bail!("窗口尺寸为零，无法截图");
    }

    unsafe {
        match mode {
            CaptureMode::Background => capture_background(hwnd, x, y, width, height),
            CaptureMode::Foreground => capture_foreground(hwnd, x, y, width, height),
        }
    }
}

/// Returns (x, y, width, height) for the window.
fn get_window_bounds(hwnd: HWND) -> anyhow::Result<(i32, i32, u32, u32)> {
    // Try DWM extended frame bounds first (excludes drop shadows)
    let mut rect = RECT::default();
    let hr = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut rect as *mut _ as *mut _,
            std::mem::size_of::<RECT>() as u32,
        )
    };
    if hr.is_err() {
        // Fallback to GetWindowRect
        unsafe { GetWindowRect(hwnd, &mut rect).context("GetWindowRect 失败")? };
    }
    let w = (rect.right - rect.left).max(0) as u32;
    let h = (rect.bottom - rect.top).max(0) as u32;
    Ok((rect.left, rect.top, w, h))
}

/// Background capture via PrintWindow.
unsafe fn capture_background(
    hwnd: HWND,
    _x: i32,
    _y: i32,
    width: u32,
    height: u32,
) -> anyhow::Result<CapturedImage> {
    let screen_dc = GetDC(None);
    let mem_dc = CreateCompatibleDC(screen_dc);
    let bitmap = CreateCompatibleBitmap(screen_dc, width as i32, height as i32);

    let old_obj = SelectObject(mem_dc, bitmap);

    // PW_RENDERFULLCONTENT (value 2) captures hardware-rendered content as well
    let ok = PrintWindow(hwnd, mem_dc, PRINT_WINDOW_FLAGS(2));
    if !ok.as_bool() {
        // Clean up before bailing
        SelectObject(mem_dc, old_obj);
        let _ = DeleteObject(bitmap);
        let _ = DeleteDC(mem_dc);
        ReleaseDC(None, screen_dc);
        bail!("PrintWindow 失败 — 请尝试前台截图模式");
    }

    let pixels = read_bitmap_pixels(mem_dc, bitmap, width, height);

    SelectObject(mem_dc, old_obj);
    let _ = DeleteObject(bitmap);
    let _ = DeleteDC(mem_dc);
    ReleaseDC(None, screen_dc);

    let pixels = pixels?;
    Ok(CapturedImage {
        width,
        height,
        data: pixels,
    })
}

/// Foreground capture via BitBlt (copies from screen).
unsafe fn capture_foreground(
    _hwnd: HWND,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
) -> anyhow::Result<CapturedImage> {
    let screen_dc = GetDC(None);
    let mem_dc = CreateCompatibleDC(screen_dc);
    let bitmap = CreateCompatibleBitmap(screen_dc, width as i32, height as i32);

    let old_obj = SelectObject(mem_dc, bitmap);

    BitBlt(mem_dc, 0, 0, width as i32, height as i32, screen_dc, x, y, SRCCOPY)
        .context("BitBlt 失败")?;

    let pixels = read_bitmap_pixels(mem_dc, bitmap, width, height);

    SelectObject(mem_dc, old_obj);
    let _ = DeleteObject(bitmap);
    let _ = DeleteDC(mem_dc);
    ReleaseDC(None, screen_dc);

    let pixels = pixels?;
    Ok(CapturedImage {
        width,
        height,
        data: pixels,
    })
}

/// Read BGRA pixels from a GDI bitmap and return them as RGBA bytes.
unsafe fn read_bitmap_pixels(
    dc: windows::Win32::Graphics::Gdi::HDC,
    bitmap: windows::Win32::Graphics::Gdi::HBITMAP,
    width: u32,
    height: u32,
) -> anyhow::Result<Vec<u8>> {
    let stride = width as usize * 4; // 4 bytes per pixel (BGRA)
    let mut bgra: Vec<u8> = vec![0u8; stride * height as usize];

    let bi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            // Negative height → top-down DIB (row 0 is the top of the image)
            biHeight: -(height as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            biSizeImage: 0,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        },
        bmiColors: [Default::default(); 1],
    };

    let lines = GetDIBits(
        dc,
        bitmap,
        0,
        height,
        Some(bgra.as_mut_ptr() as *mut _),
        &bi as *const _ as *mut _,
        DIB_RGB_COLORS,
    );
    if lines == 0 {
        bail!("GetDIBits 失败");
    }

    // Convert BGRA → RGBA in-place
    for chunk in bgra.chunks_exact_mut(4) {
        chunk.swap(0, 2); // B <-> R
        chunk[3] = 255;   // Force alpha = 255
    }

    Ok(bgra)
}
