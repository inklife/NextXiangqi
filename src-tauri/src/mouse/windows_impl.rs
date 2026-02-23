/// Windows mouse simulation: background (PostMessage) and foreground (SetCursorPos).

use anyhow::Context;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_MOUSE, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_LEFTDOWN,
    MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MOVE, MOUSEINPUT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, PostMessageW, SM_CXSCREEN, SM_CYSCREEN,
    WM_LBUTTONDOWN, WM_LBUTTONUP,
};
use windows::Win32::System::SystemServices::MK_LBUTTON;
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::Graphics::Gdi::ClientToScreen;

use super::types::MouseMode;

/// Click at a client-coordinate position inside `hwnd`.
///
/// For `Background` mode the click is sent via `PostMessage` —
/// the window does **not** need to be focused or visible.
///
/// For `Foreground` mode the system cursor is moved and a real mouse event
/// is synthesised via `SendInput`.
pub async fn click(hwnd: u64, x: i32, y: i32, mode: MouseMode) -> anyhow::Result<()> {
    match mode {
        MouseMode::Background => click_background(hwnd, x, y),
        MouseMode::Foreground => click_foreground(hwnd, x, y),
    }
}

// ─── Background (PostMessage) ─────────────────────────────────────────────────

fn click_background(hwnd: u64, x: i32, y: i32) -> anyhow::Result<()> {
    let hwnd = HWND(hwnd as *mut core::ffi::c_void);
    let lparam = make_lparam(x, y);

    unsafe {
        PostMessageW(hwnd, WM_LBUTTONDOWN, WPARAM(MK_LBUTTON.0 as usize), lparam)
            .context("PostMessage WM_LBUTTONDOWN 失败")?;
        // Brief pause between down and up to mimic human behaviour
        std::thread::sleep(std::time::Duration::from_millis(30));
        PostMessageW(hwnd, WM_LBUTTONUP, WPARAM(0), lparam)
            .context("PostMessage WM_LBUTTONUP 失败")?;
    }
    Ok(())
}

fn make_lparam(x: i32, y: i32) -> LPARAM {
    let coord = ((y as u32) << 16) | (x as u32 & 0xFFFF);
    LPARAM(coord as isize)
}

// ─── Foreground (SendInput) ───────────────────────────────────────────────────

fn click_foreground(hwnd: u64, x: i32, y: i32) -> anyhow::Result<()> {
    use windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow;
    use windows::Win32::Foundation::POINT;

    let hwnd = HWND(hwnd as *mut core::ffi::c_void);

    // Convert client coordinates to screen coordinates
    let mut pt = POINT { x, y };
    unsafe {
        let _ = ClientToScreen(hwnd, &mut pt);
        // Bring window to front
        let _ = SetForegroundWindow(hwnd);
    }

    // Screen dimensions for absolute coordinate normalisation
    let (screen_w, screen_h) = unsafe {
        (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN))
    };
    if screen_w == 0 || screen_h == 0 {
        anyhow::bail!("无法获取屏幕分辨率");
    }

    // Absolute coordinates are in the range [0, 65535]
    let abs_x = (pt.x as i32 * 65535) / screen_w;
    let abs_y = (pt.y as i32 * 65535) / screen_h;

    let move_input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: windows::Win32::UI::Input::KeyboardAndMouse::INPUT_0 {
            mi: MOUSEINPUT {
                dx: abs_x,
                dy: abs_y,
                mouseData: 0,
                dwFlags: MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let down_input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: windows::Win32::UI::Input::KeyboardAndMouse::INPUT_0 {
            mi: MOUSEINPUT {
                dx: abs_x,
                dy: abs_y,
                mouseData: 0,
                dwFlags: MOUSEEVENTF_LEFTDOWN | MOUSEEVENTF_ABSOLUTE,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let up_input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: windows::Win32::UI::Input::KeyboardAndMouse::INPUT_0 {
            mi: MOUSEINPUT {
                dx: abs_x,
                dy: abs_y,
                mouseData: 0,
                dwFlags: MOUSEEVENTF_LEFTUP | MOUSEEVENTF_ABSOLUTE,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };

    unsafe {
        SendInput(&[move_input], std::mem::size_of::<INPUT>() as i32);
        std::thread::sleep(std::time::Duration::from_millis(20));
        SendInput(&[down_input], std::mem::size_of::<INPUT>() as i32);
        std::thread::sleep(std::time::Duration::from_millis(30));
        SendInput(&[up_input], std::mem::size_of::<INPUT>() as i32);
    }
    Ok(())
}

// ─── DPI helpers ──────────────────────────────────────────────────────────────

/// Returns the system DPI scaling factor (1.0 = 100 %, 1.25 = 125 %, etc.).
pub fn system_dpi_scale() -> f32 {
    let dpi = unsafe { GetDpiForSystem() };
    dpi as f32 / 96.0
}
