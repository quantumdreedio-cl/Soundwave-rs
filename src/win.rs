//! Win32 helpers for the overlay window: styles, show and hide, DWM polish
//! and the mouse state used for dragging.
//!
//! This is the only module with `unsafe` code.

use anyhow::{Context, Result, bail};
use windows::Win32::Foundation::{COLORREF, HWND, POINT};
use windows::Win32::Graphics::Dwm::{
    DWM_WINDOW_CORNER_PREFERENCE, DWMNCRENDERINGPOLICY, DWMNCRP_ENABLED, DWMWA_NCRENDERING_POLICY,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VIRTUAL_KEY, VK_CONTROL, VK_LBUTTON,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetCursorPos, GetWindowLongPtrW, LWA_ALPHA, SW_HIDE, SW_SHOWNOACTIVATE,
    SetLayeredWindowAttributes, SetWindowLongPtrW, ShowWindow, WS_EX_APPWINDOW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

/// Extended styles of the overlay: layered and mouse-transparent, so that
/// clicks pass to the window below (`WS_EX_TRANSPARENT` needs `WS_EX_LAYERED`
/// for hit testing on a top-level window), a tool window, so that Windows
/// keeps it out of the taskbar and Alt+Tab, and non-activating.
const OVERLAY_STYLES: isize =
    (WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0 | WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) as isize;

/// The Win32 window of a winit window.
fn hwnd(window: &Window) -> Result<HWND> {
    let handle = window.window_handle().context("no window handle")?;
    let RawWindowHandle::Win32(win32) = handle.as_raw() else {
        bail!("the window is not a Win32 window");
    };
    Ok(HWND(win32.hwnd.get() as *mut core::ffi::c_void))
}

/// Make `window` a click-through overlay.
///
/// Call this once, right after the window is created and before the wgpu
/// surface is configured. Changing the extended styles later can make a
/// DirectComposition window opaque.
pub fn make_click_through(window: &Window) -> Result<()> {
    let hwnd = hwnd(window)?;
    // SAFETY: `hwnd` is the live top-level window of this process on this
    // thread, and the style calls only read or write its extended style bits.
    // `SetLayeredWindowAttributes` is required before a layered window shows
    // anything. Full alpha keeps the per-pixel alpha that the DirectComposition
    // swap chain writes.
    unsafe {
        let current = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let wanted = (current & !(WS_EX_APPWINDOW.0 as isize)) | OVERLAY_STYLES;
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, wanted);
        SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA)
            .context("failed to set the layered window attributes")?;
    }
    Ok(())
}

/// Turn clicks through on (locked) or off (unlocked, so the ring can be dragged).
pub fn set_click_through(window: &Window, locked: bool) -> Result<()> {
    let hwnd = hwnd(window)?;
    // SAFETY: `hwnd` is the live window of this process; the call only reads
    // and writes its extended style bits. `WS_EX_LAYERED` stays set.
    unsafe {
        let current = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let bit = WS_EX_TRANSPARENT.0 as isize;
        let wanted = if locked {
            current | bit
        } else {
            current & !bit
        };
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, wanted);
    }
    Ok(())
}

/// Show or hide the window without activation.
///
/// This calls `ShowWindow` directly and keeps the overlay styles, which a
/// winit visibility change would reset.
pub fn show_window(window: &Window, visible: bool) -> Result<()> {
    let hwnd = hwnd(window)?;
    // SAFETY: `hwnd` is the live window of this process, and the command comes
    // from a tray action on this thread.
    unsafe {
        let _ = ShowWindow(hwnd, if visible { SW_SHOWNOACTIVATE } else { SW_HIDE });
    }
    Ok(())
}

/// Ask DWM for rounded corners (Windows 11) and a soft shadow.
///
/// Windows 10 does not know the corner attribute. The call fails there and is
/// ignored, so the window stays square.
pub fn polish_window(window: &Window) {
    let Ok(hwnd) = hwnd(window) else { return };
    let corners = DWMWCP_ROUND;
    let policy = DWMNCRP_ENABLED;
    // SAFETY: `hwnd` is a live window of this process, and both pointers point
    // to local values of exactly the size given.
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&corners as *const DWM_WINDOW_CORNER_PREFERENCE).cast(),
            size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_NCRENDERING_POLICY,
            (&policy as *const DWMNCRENDERINGPOLICY).cast(),
            size_of::<DWMNCRENDERINGPOLICY>() as u32,
        );
    }
}

/// Screen cursor position in physical pixels, and whether the left mouse
/// button and Ctrl are held down.
pub fn pointer() -> Option<(i32, i32, bool, bool)> {
    let mut point = POINT::default();
    // SAFETY: `point` is a valid, writable stack `POINT` for the call.
    if unsafe { GetCursorPos(&mut point) }.is_err() {
        return None;
    }
    Some((point.x, point.y, down(VK_LBUTTON), down(VK_CONTROL)))
}

/// Is the key held down now?
fn down(key: VIRTUAL_KEY) -> bool {
    // SAFETY: reading a key state has no preconditions.
    let state = unsafe { GetAsyncKeyState(key.0 as i32) };
    (state as u16) & 0x8000 != 0
}
