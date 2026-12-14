//! Flat corners for the main window on Windows 11.

use tauri::WebviewWindow;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
    DWM_WINDOW_CORNER_PREFERENCE,
};

const CORNER_BYTES: u32 = std::mem::size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32;

/// Applies the Metro 8 no-round preference to one top-level window.
///
/// Only this window's DWM attribute changes. Windows 10 and systems that
/// reject the attribute return `false` and keep their default shape, so the
/// caller can continue startup without touching any global DWM state.
pub fn apply_metro_corners(hwnd: HWND) -> bool {
    let preference = DWMWCP_DONOTROUND;
    // SAFETY: the handle comes from the live Tauri window, and the preference
    // pointer stays valid for exactly `CORNER_BYTES` during the DWM call.
    let result = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&preference as *const DWM_WINDOW_CORNER_PREFERENCE).cast(),
            CORNER_BYTES,
        )
    };
    result.is_ok()
}

/// Applies the flat corner preference to the main application window.
///
/// A missing window or an unsupported attribute never prevents startup.
pub fn apply_metro_corners_to_main(window: &WebviewWindow) -> bool {
    match window.hwnd() {
        Ok(hwnd) => apply_metro_corners(hwnd),
        Err(_) => false,
    }
}
