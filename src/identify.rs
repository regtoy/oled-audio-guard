use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreateSolidBrush, DeleteObject, EndPaint, FillRect, SelectObject,
    SetBkMode, SetTextColor, TextOutW, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET,
    DEFAULT_PITCH, FW_BOLD, FW_NORMAL, FW_SEMIBOLD, HBRUSH, HDC, HFONT, HGDIOBJ,
    OUT_DEFAULT_PRECIS, PAINTSTRUCT, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowLongPtrW, KillTimer, RegisterClassW,
    SetTimer, SetWindowLongPtrW, ShowWindow, GWLP_USERDATA, SW_SHOWNOACTIVATE, WM_DESTROY,
    WM_PAINT, WM_TIMER, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::config::to_wide;
use crate::display::DisplayInfo;

const TIMER_DISMISS_ID: usize = 77;

#[inline]
fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

struct BadgeState {
    num_text: String,
    name_text: String,
    meta_text: String,
    dpi: i32,
    w: i32,
    h: i32,
    brush_bg: HBRUSH,
    brush_accent: HBRUSH,
    font_num: HFONT,
    font_name: HFONT,
    font_meta: HFONT,
}

unsafe fn make_font(dpi: i32, pt: i32, weight: i32) -> HFONT {
    CreateFontW(
        -((pt * dpi) / 72),
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        DEFAULT_CHARSET as u32,
        OUT_DEFAULT_PRECIS as u32,
        CLIP_DEFAULT_PRECIS as u32,
        CLEARTYPE_QUALITY as u32,
        DEFAULT_PITCH as u32,
        to_wide("Segoe UI").as_ptr(),
    )
}

unsafe extern "system" fn badge_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut BadgeState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let st = &*ptr;

    match msg {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let hdc: HDC = BeginPaint(hwnd, &mut ps);
            let sc = |v: i32| (v * st.dpi + 48) / 96;

            FillRect(hdc, &RECT { left: 0, top: 0, right: st.w, bottom: st.h }, st.brush_bg);
            // Left Cobalt accent stripe
            FillRect(
                hdc,
                &RECT { left: 0, top: 0, right: sc(6), bottom: st.h },
                st.brush_accent,
            );

            SetBkMode(hdc, TRANSPARENT as i32);
            let old = SelectObject(hdc, st.font_num as HGDIOBJ);
            SetTextColor(hdc, rgb(90, 248, 198));
            let nw = to_wide(&st.num_text);
            TextOutW(hdc, sc(22), sc(14), nw.as_ptr(), (nw.len() - 1) as i32);

            SelectObject(hdc, st.font_name as HGDIOBJ);
            SetTextColor(hdc, rgb(255, 255, 255));
            let mw = to_wide(&st.name_text);
            TextOutW(hdc, sc(78), sc(22), mw.as_ptr(), (mw.len() - 1) as i32);

            SelectObject(hdc, st.font_meta as HGDIOBJ);
            SetTextColor(hdc, rgb(148, 163, 184));
            let sw = to_wide(&st.meta_text);
            TextOutW(hdc, sc(78), sc(50), sw.as_ptr(), (sw.len() - 1) as i32);

            SelectObject(hdc, old);
            EndPaint(hwnd, &ps);
            0
        }
        WM_TIMER if wparam == TIMER_DISMISS_ID => {
            KillTimer(hwnd, TIMER_DISMISS_ID);
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            let boxed = Box::from_raw(ptr);
            DeleteObject(boxed.brush_bg as HGDIOBJ);
            DeleteObject(boxed.brush_accent as HGDIOBJ);
            DeleteObject(boxed.font_num as HGDIOBJ);
            DeleteObject(boxed.font_name as HGDIOBJ);
            DeleteObject(boxed.font_meta as HGDIOBJ);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Briefly flashes a clean, non-activating Windows 11 identification badge (`1`, `2`, `3`...)
/// on every connected monitor for `duration_ms` (zero focus steal, zero GDI leaks).
pub fn show_display_badges(displays: &[DisplayInfo], duration_ms: u32) {
    unsafe {
        let hinst = GetModuleHandleW(null());
        let cls_w = to_wide("OLEDAudioGuard_Identify_v5");
        let mut wc: WNDCLASSW = zeroed();
        wc.lpfnWndProc = Some(badge_wnd_proc);
        wc.hInstance = hinst;
        wc.lpszClassName = cls_w.as_ptr();
        RegisterClassW(&wc);

        for d in displays {
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                cls_w.as_ptr(),
                null(),
                WS_POPUP,
                d.bounds.x + 36,
                d.bounds.y + d.bounds.h - 180,
                320,
                92,
                null_mut(),
                null_mut(),
                hinst,
                null(),
            );
            if hwnd.is_null() {
                continue;
            }
            let dpi = (GetDpiForWindow(hwnd) as i32).max(96);
            let sc = |v: i32| (v * dpi + 48) / 96;
            let w = sc(310);
            let h = sc(88);
            let margin_x = sc(32);
            let margin_y = sc(76);
            windows_sys::Win32::UI::WindowsAndMessaging::MoveWindow(
                hwnd,
                d.bounds.x + margin_x,
                (d.bounds.bottom() - h - margin_y).max(d.bounds.y + sc(24)),
                w,
                h,
                0,
            );

            let corner = DWMWCP_ROUND;
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                &corner as *const i32 as *const _,
                size_of::<i32>() as u32,
            );

            let st = Box::new(BadgeState {
                num_text: d.index.to_string(),
                name_text: d.display_name().to_string(),
                meta_text: format!("{}×{} @ {} Hz", d.bounds.w, d.bounds.h, d.refresh_rate),
                dpi,
                w,
                h,
                brush_bg: CreateSolidBrush(rgb(18, 25, 38)),
                brush_accent: CreateSolidBrush(rgb(14, 114, 237)),
                font_num: make_font(dpi, 32, FW_BOLD as i32),
                font_name: make_font(dpi, 11, FW_SEMIBOLD as i32),
                font_meta: make_font(dpi, 9, FW_NORMAL as i32),
            });
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(st) as isize);
            SetTimer(hwnd, TIMER_DISMISS_ID, duration_ms.clamp(800, 6000), None);
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
    }
}
