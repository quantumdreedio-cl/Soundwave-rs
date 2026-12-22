//! Win32 window styles for the overlay window.
//!
//! The window is click-through, never takes focus and has no taskbar button.
//! This is the only module with `unsafe` code.

use anyhow::{Context, Result, bail};
use windows::Win32::Foundation::{COLORREF, HWND};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetWindowLongPtrW, LWA_ALPHA, SetLayeredWindowAttributes, SetWindowLongPtrW,
    WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

/// Extended styles of the overlay: layered and mouse-transparent, so that
/// clicks pass to the window below (`WS_EX_TRANSPARENT` needs `WS_EX_LAYERED`
/// for hit testing on a top-level window), a tool window, so that Windows
/// keeps it out of the taskbar and Alt+Tab, and non-activating.
const OVERLAY_STYLES: isize =
    (WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0 | WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) as isize;

/// Make `window` a click-through overlay.
///
/// Call this once, right after the window is created and before the wgpu
/// surface is configured. Changing the extended styles later can make a
/// DirectComposition window opaque.
pub fn make_click_through(window: &Window) -> Result<()> {
    let handle = window.window_handle().context("no window handle")?;
    let RawWindowHandle::Win32(win32) = handle.as_raw() else {
        bail!("the window is not a Win32 window");
    };
    let hwnd = HWND(win32.hwnd.get() as *mut core::ffi::c_void);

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
