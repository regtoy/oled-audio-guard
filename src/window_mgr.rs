use std::collections::HashMap;
use std::mem::{size_of, zeroed};
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, POINT, RECT};
use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetWindowLongW, GetWindowPlacement, GetWindowRect,
    GetWindowTextLengthW, IsIconic, IsWindow, IsWindowVisible, SetWindowPlacement, SetWindowPos,
    GWL_EXSTYLE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOZORDER, SW_SHOWMAXIMIZED, SW_SHOWNORMAL,
    WINDOWPLACEMENT, WS_EX_TOOLWINDOW,
};

use crate::display::Bounds;

#[derive(Clone, Copy)]
pub struct SavedWindowState {
    pub original_placement: WINDOWPLACEMENT,
    pub original_rect: RECT,
    pub was_maximized: bool,
}

pub struct WindowRescuer {
    saved: HashMap<isize, SavedWindowState>,
}

fn monitor_work_area(b: Bounds) -> Bounds {
    unsafe {
        let pt = POINT {
            x: b.x + b.w / 2,
            y: b.y + b.h / 2,
        };
        let hmon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        if !hmon.is_null() {
            let mut mi: MONITORINFO = zeroed();
            mi.cbSize = size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(hmon, &mut mi) != 0 {
                let w = mi.rcWork.right - mi.rcWork.left;
                let h = mi.rcWork.bottom - mi.rcWork.top;
                if w > 100 && h > 100 {
                    return Bounds {
                        x: mi.rcWork.left,
                        y: mi.rcWork.top,
                        w,
                        h,
                    };
                }
            }
        }
    }
    b
}

impl WindowRescuer {
    pub fn new() -> Self {
        Self {
            saved: HashMap::new(),
        }
    }

    pub fn count(&self) -> usize {
        self.saved.len()
    }

    /// Rescues visible windows from any target display onto the destination display's true WorkArea.
    /// Safely handles mixed resolutions (4K -> 1080p/portrait), negative coordinates, and maximized windows.
    pub fn rescue_from_display(
        &mut self,
        target: Bounds,
        safe: Bounds,
        ignore_a: HWND,
        ignore_b: HWND,
        clear_existing: bool,
    ) {
        if clear_existing {
            self.saved.clear();
        }
        let safe_work = monitor_work_area(safe);

        struct Ctx<'a> {
            target: Bounds,
            safe_work: Bounds,
            ignore_a: HWND,
            ignore_b: HWND,
            saved: &'a mut HashMap<isize, SavedWindowState>,
        }

        unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
            let ctx = &mut *(lparam as *mut Ctx);
            if hwnd == ctx.ignore_a || hwnd == ctx.ignore_b {
                return 1;
            }
            if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
                return 1;
            }
            let mut cloaked = 0i32;
            if DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED as u32,
                &mut cloaked as *mut i32 as *mut _,
                size_of::<i32>() as u32,
            ) == 0
                && cloaked != 0
            {
                return 1;
            }
            let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            if (ex & WS_EX_TOOLWINDOW) != 0 {
                return 1;
            }
            let mut cls = [0u16; 96];
            let cn = GetClassNameW(hwnd, cls.as_mut_ptr(), cls.len() as i32);
            if cn > 0 {
                let cname = String::from_utf16_lossy(&cls[..cn as usize]);
                if matches!(
                    cname.as_str(),
                    "Progman"
                        | "WorkerW"
                        | "Shell_TrayWnd"
                        | "Shell_SecondaryTrayWnd"
                        | "Windows.UI.Core.CoreWindow"
                        | "OLEDAudioGuard_Identify_v5"
                ) {
                    return 1;
                }
            }
            if GetWindowTextLengthW(hwnd) == 0 {
                return 1;
            }
            let mut r: RECT = zeroed();
            if GetWindowRect(hwnd, &mut r) == 0 {
                return 1;
            }
            let w = r.right - r.left;
            let h = r.bottom - r.top;
            if w < 40 || h < 40 || !ctx.target.contains(r.left + w / 2, r.top + h / 2) {
                return 1;
            }

            let mut wp: WINDOWPLACEMENT = zeroed();
            wp.length = size_of::<WINDOWPLACEMENT>() as u32;
            if GetWindowPlacement(hwnd, &mut wp) == 0 {
                return 1;
            }
            let was_max = wp.showCmd == SW_SHOWMAXIMIZED as u32;

            let orig_norm_w = (wp.rcNormalPosition.right - wp.rcNormalPosition.left).max(320);
            let orig_norm_h = (wp.rcNormalPosition.bottom - wp.rcNormalPosition.top).max(240);
            let max_w = (ctx.safe_work.w - 32).max(240);
            let max_h = (ctx.safe_work.h - 32).max(180);
            let safe_w = (if was_max { orig_norm_w } else { w }).min(max_w).max(200);
            let safe_h = (if was_max { orig_norm_h } else { h }).min(max_h).max(160);

            // Proportional relative offset preserves layout across mixed resolutions (e.g. 4K -> 1080p)
            let src_x = if was_max { wp.rcNormalPosition.left } else { r.left };
            let src_y = if was_max { wp.rcNormalPosition.top } else { r.top };
            let rel_x = ((src_x - ctx.target.x).max(0) as i64 * ctx.safe_work.w as i64
                / ctx.target.w.max(1) as i64) as i32;
            let rel_y = ((src_y - ctx.target.y).max(0) as i64 * ctx.safe_work.h as i64
                / ctx.target.h.max(1) as i64) as i32;

            let max_off_x = (ctx.safe_work.w - safe_w - 16).max(16);
            let max_off_y = (ctx.safe_work.h - safe_h - 16).max(16);
            let dst_x = ctx.safe_work.x + rel_x.clamp(16, max_off_x);
            let dst_y = ctx.safe_work.y + rel_y.clamp(16, max_off_y);

            let orig_copy = wp;
            let mut new_wp = wp;
            new_wp.rcNormalPosition = RECT {
                left: dst_x,
                top: dst_y,
                right: dst_x + safe_w,
                bottom: dst_y + safe_h,
            };
            new_wp.showCmd = SW_SHOWNORMAL as u32;
            if SetWindowPlacement(hwnd, &new_wp) == 0 {
                return 1; // UIPI / elevated window cannot be moved
            }
            SetWindowPos(
                hwnd,
                null_mut(),
                dst_x,
                dst_y,
                safe_w,
                safe_h,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
            if was_max {
                new_wp.showCmd = SW_SHOWMAXIMIZED as u32;
                SetWindowPlacement(hwnd, &new_wp);
            }

            ctx.saved.entry(hwnd as isize).or_insert(SavedWindowState {
                original_placement: orig_copy,
                original_rect: r,
                was_maximized: was_max,
            });
            1
        }

        let mut ctx = Ctx {
            target,
            safe_work,
            ignore_a,
            ignore_b,
            saved: &mut self.saved,
        };
        unsafe {
            EnumWindows(Some(enum_proc), &mut ctx as *mut Ctx as LPARAM);
        }
    }

    pub fn restore_all(&mut self) {
        unsafe {
            for (&hwnd_key, st) in &self.saved {
                let hwnd = hwnd_key as HWND;
                if IsWindow(hwnd) == 0 {
                    continue;
                }
                let mut wp_norm = st.original_placement;
                wp_norm.showCmd = SW_SHOWNORMAL as u32;
                SetWindowPlacement(hwnd, &wp_norm);
                if !st.was_maximized {
                    SetWindowPos(
                        hwnd,
                        null_mut(),
                        st.original_rect.left,
                        st.original_rect.top,
                        st.original_rect.right - st.original_rect.left,
                        st.original_rect.bottom - st.original_rect.top,
                        SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                    );
                } else {
                    let mut wp_max = st.original_placement;
                    wp_max.showCmd = SW_SHOWMAXIMIZED as u32;
                    SetWindowPlacement(hwnd, &wp_max);
                }
            }
        }
        self.saved.clear();
    }
}
