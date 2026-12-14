#![cfg(windows)]

use std::mem::size_of;

use tomato_radar_lib::window_shape::apply_metro_corners;
use windows::core::w;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
    DWM_WINDOW_CORNER_PREFERENCE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WS_OVERLAPPEDWINDOW,
};

struct TestWindow(HWND);

impl Drop for TestWindow {
    fn drop(&mut self) {
        // SAFETY: this guard owns the only test window created by this test.
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

fn read_corner(hwnd: HWND) -> Option<DWM_WINDOW_CORNER_PREFERENCE> {
    let mut preference = DWM_WINDOW_CORNER_PREFERENCE::default();
    // SAFETY: both pointers belong to local variables of the attribute's
    // documented `DWM_WINDOW_CORNER_PREFERENCE` size.
    let result = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&mut preference as *mut DWM_WINDOW_CORNER_PREFERENCE).cast(),
            size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
        )
    };
    result.is_ok().then_some(preference)
}

#[test]
fn main_window_corners_are_square_on_supported_windows() {
    // A hidden top-level STATIC window belongs only to this test, so no
    // application window becomes visible and only this handle is destroyed.
    // SAFETY: the arguments are static string literals and no parent window is
    // supplied, so Windows creates a hidden top-level window for this test.
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("STATIC"),
            w!("TomatoRadar corner test"),
            WS_OVERLAPPEDWINDOW,
            0,
            0,
            200,
            120,
            None,
            None,
            None,
            None,
        )
    }
    .expect("hidden test window could not be created");
    assert!(!hwnd.0.is_null(), "hidden test window handle is null");
    let window = TestWindow(hwnd);

    let before = read_corner(window.0);
    let applied = apply_metro_corners(window.0);
    let after = read_corner(window.0);
    println!(
        "window_shape readback: supported={} applied={} before={before:?} after={after:?}",
        before.is_some(),
        applied
    );

    if before.is_none() {
        // Windows 10 does not implement DWMWA_WINDOW_CORNER_PREFERENCE. The
        // helper is required to keep startup working there as well.
        return;
    }
    assert!(
        applied,
        "DwmSetWindowAttribute rejected the corner preference"
    );
    assert_eq!(after, Some(DWMWCP_DONOTROUND));
}
