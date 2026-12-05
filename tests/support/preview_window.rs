// A visible, topmost verification window with its own pump. Sampling the desktop
// also catches a compositor that accepted placement but drew the wrong texture.
use super::wait;
use std::{ptr::null_mut, sync::mpsc, thread};
use windows_sys::Win32::{
    Graphics::Gdi::{GetDC, GetPixel, ReleaseDC},
    UI::{
        HiDpi::{SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2},
        WindowsAndMessaging::*,
    },
};

pub struct Window {
    pub hwnd: isize,
    owner: Option<thread::JoinHandle<()>>,
}
impl Window {
    pub fn open() -> Result<Self, String> {
        let (tx, rx) = mpsc::channel();
        let owner = thread::spawn(move || unsafe {
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                windows_sys::w!("STATIC"),
                windows_sys::w!("url2spout preview verification"),
                WS_POPUP | WS_VISIBLE,
                32,
                32,
                180,
                180,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
            );
            tx.send(hwnd as isize).unwrap();
            if hwnd.is_null() {
                return;
            }
            let mut msg = std::mem::zeroed();
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                if msg.message == WM_CLOSE && msg.hwnd == hwnd {
                    break;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            DestroyWindow(hwnd);
        });
        let hwnd = rx.recv().map_err(|e| e.to_string())?;
        if hwnd == 0 {
            return Err("Could not create verification window".into());
        }
        Ok(Self {
            hwnd,
            owner: Some(owner),
        })
    }
    pub fn expect(&self, rgba: [u8; 4]) -> Result<(), String> {
        let expected = u32::from_le_bytes([rgba[0], rgba[1], rgba[2], 0]);
        let mut actual = 0;
        wait("direct display pixel", || unsafe {
            let old = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let dc = GetDC(null_mut());
            actual = GetPixel(dc, 50, 50);
            ReleaseDC(null_mut(), dc);
            SetThreadDpiAwarenessContext(old);
            actual == expected
        })
        .map_err(|e| format!("{e}: wanted {expected:06x}, observed {actual:06x}"))
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            PostMessageW(self.hwnd as _, WM_CLOSE, 0, 0);
        }
        if let Some(owner) = self.owner.take() {
            let _ = owner.join();
        }
    }
}
