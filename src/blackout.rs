use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMNCRP_DISABLED, DWMWA_NCRENDERING_POLICY,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
};
use windows_sys::Win32::Graphics::Gdi::{GetStockObject, BLACK_BRUSH};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, SetCursor, SetWindowPos,
    ShowWindow, HWND_TOPMOST, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, WM_SETCURSOR, WNDCLASSW,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::config::to_wide;
use crate::display::Bounds;

/// Pure-black zero-VRAM Win32 OLED blackout window (`BLACK_BRUSH`, square corners, hidden cursor).
pub struct BlackoutWindow {
    hwnd: HWND,
    visible: bool,
}

unsafe extern "system" fn blackout_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_SETCURSOR {
        SetCursor(null_mut()); // Hide cursor completely over OLED black curtain
        return 1;
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

impl BlackoutWindow {
    pub fn new() -> Option<Self> {
        unsafe {
            let hinst = GetModuleHandleW(null());
            let cls_w = to_wide("OLEDAudioGuard_Blackout_Class");
            let mut wc: WNDCLASSW = zeroed();
            wc.lpfnWndProc = Some(blackout_wnd_proc);
            wc.hInstance = hinst;
            wc.hbrBackground = GetStockObject(BLACK_BRUSH);
            wc.lpszClassName = cls_w.as_ptr();
            RegisterClassW(&wc);

            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                cls_w.as_ptr(),
                null(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                hinst,
                null(),
            );
            if hwnd.is_null() {
                return None;
            }
            let ncrp = DWMNCRP_DISABLED;
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_NCRENDERING_POLICY as u32,
                &ncrp as *const i32 as *const _,
                size_of::<i32>() as u32,
            );
            let corner = DWMWCP_DONOTROUND;
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                &corner as *const i32 as *const _,
                size_of::<i32>() as u32,
            );
            Some(Self {
                hwnd,
                visible: false,
            })
        }
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn show_cover(&mut self, b: Bounds) {
        unsafe {
            SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                b.x,
                b.y,
                b.w,
                b.h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            self.visible = true;
        }
    }

    pub fn keep_on_top(&self, b: Bounds) {
        if self.visible {
            unsafe {
                SetWindowPos(
                    self.hwnd,
                    HWND_TOPMOST,
                    b.x,
                    b.y,
                    b.w,
                    b.h,
                    SWP_NOACTIVATE,
                );
            }
        }
    }

    pub fn hide(&mut self) {
        if self.visible {
            unsafe {
                ShowWindow(self.hwnd, SW_HIDE);
            }
            self.visible = false;
        }
    }
}

impl Drop for BlackoutWindow {
    fn drop(&mut self) {
        if !self.hwnd.is_null() {
            unsafe {
                DestroyWindow(self.hwnd);
            }
            self.hwnd = null_mut();
        }
    }
}
