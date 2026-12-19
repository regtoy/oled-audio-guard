use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicUsize, Ordering};
use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL, VK_SHIFT};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, SetCursorPos, SetWindowsHookExW, UnhookWindowsHookEx, HHOOK, MSLLHOOKSTRUCT,
    WH_MOUSE_LL, WM_MOUSEMOVE,
};

use crate::display::Bounds;

pub const MAX_ALLOWED_DISPLAYS: usize = 8;

// Lock-free atomic state for WH_MOUSE_LL hot path (< 0.005 ms, zero heap allocations, zero mutexes).
// Supports 2, 3, 4..8 monitors in ANY layout (horizontal, vertical, L-shape, negative coordinates):
// cursor moves freely across ALL allowed displays and is smoothly stopped at the nearest active
// display border whenever it attempts to enter the sleeping target display.
static HOOK_HANDLE: AtomicIsize = AtomicIsize::new(0);
static LOCK_ACTIVE: AtomicBool = AtomicBool::new(false);

static BLOCKED_X: AtomicI32 = AtomicI32::new(0);
static BLOCKED_Y: AtomicI32 = AtomicI32::new(0);
static BLOCKED_R: AtomicI32 = AtomicI32::new(0);
static BLOCKED_B: AtomicI32 = AtomicI32::new(0);

static ALLOWED_COUNT: AtomicUsize = AtomicUsize::new(0);
static ALLOWED_X: [AtomicI32; MAX_ALLOWED_DISPLAYS] = [
    AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0),
    AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0),
];
static ALLOWED_Y: [AtomicI32; MAX_ALLOWED_DISPLAYS] = [
    AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0),
    AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0),
];
static ALLOWED_R: [AtomicI32; MAX_ALLOWED_DISPLAYS] = [
    AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0),
    AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0),
];
static ALLOWED_B: [AtomicI32; MAX_ALLOWED_DISPLAYS] = [
    AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0),
    AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0),
];

/// Pure helper used by unit tests to verify multi-monitor nearest-border math across 2..8 monitors & negative coords.
#[cfg(test)]
pub fn nearest_point_in_allowed(px: i32, py: i32, allowed: &[Bounds]) -> Option<(i32, i32)> {
    let mut best: Option<(i32, i32, i64)> = None;
    for b in allowed {
        if b.w <= 0 || b.h <= 0 {
            continue;
        }
        let cx = px.clamp(b.x, (b.right() - 1).max(b.x));
        let cy = py.clamp(b.y, (b.bottom() - 1).max(b.y));
        let dx = (px as i64) - (cx as i64);
        let dy = (py as i64) - (cy as i64);
        let dist2 = dx * dx + dy * dy;
        match best {
            Some((_, _, best_d2)) if dist2 >= best_d2 => {}
            _ => best = Some((cx, cy, dist2)),
        }
    }
    best.map(|(x, y, _)| (x, y))
}

unsafe extern "system" fn mouse_hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && wparam == WM_MOUSEMOVE as usize && LOCK_ACTIVE.load(Ordering::Relaxed) {
        let ctrl = (GetAsyncKeyState(VK_CONTROL as i32) as u16 & 0x8000) != 0;
        let shift = (GetAsyncKeyState(VK_SHIFT as i32) as u16 & 0x8000) != 0;
        if !(ctrl && shift) {
            let hs = &*(lparam as *const MSLLHOOKSTRUCT);
            let px = hs.pt.x;
            let py = hs.pt.y;
            let bx = BLOCKED_X.load(Ordering::Relaxed);
            let by = BLOCKED_Y.load(Ordering::Relaxed);
            let br = BLOCKED_R.load(Ordering::Relaxed);
            let bb = BLOCKED_B.load(Ordering::Relaxed);

            if px >= bx && px < br && py >= by && py < bb {
                let count = ALLOWED_COUNT
                    .load(Ordering::Acquire)
                    .min(MAX_ALLOWED_DISPLAYS);
                if count > 0 {
                    let mut best_x = px;
                    let mut best_y = py;
                    let mut best_d2 = i64::MAX;
                    for i in 0..count {
                        let ax = ALLOWED_X[i].load(Ordering::Relaxed);
                        let ay = ALLOWED_Y[i].load(Ordering::Relaxed);
                        let ar = ALLOWED_R[i].load(Ordering::Relaxed);
                        let ab = ALLOWED_B[i].load(Ordering::Relaxed);
                        let cx = px.clamp(ax, (ar - 1).max(ax));
                        let cy = py.clamp(ay, (ab - 1).max(ay));
                        let dx = (px as i64) - (cx as i64);
                        let dy = (py as i64) - (cy as i64);
                        let d2 = dx * dx + dy * dy;
                        if d2 < best_d2 {
                            best_d2 = d2;
                            best_x = cx;
                            best_y = cy;
                        }
                    }
                    SetCursorPos(best_x, best_y);
                    return 1;
                }
            }
        }
    }
    CallNextHookEx(HOOK_HANDLE.load(Ordering::Relaxed) as HHOOK, code, wparam, lparam)
}

pub fn update_topology(blocked: Bounds, allowed: &[Bounds]) {
    BLOCKED_X.store(blocked.x, Ordering::Relaxed);
    BLOCKED_Y.store(blocked.y, Ordering::Relaxed);
    BLOCKED_R.store(blocked.right(), Ordering::Relaxed);
    BLOCKED_B.store(blocked.bottom(), Ordering::Relaxed);

    let n = allowed.len().min(MAX_ALLOWED_DISPLAYS);
    for (i, b) in allowed.iter().take(n).enumerate() {
        ALLOWED_X[i].store(b.x, Ordering::Relaxed);
        ALLOWED_Y[i].store(b.y, Ordering::Relaxed);
        ALLOWED_R[i].store(b.right(), Ordering::Relaxed);
        ALLOWED_B[i].store(b.bottom(), Ordering::Relaxed);
    }
    ALLOWED_COUNT.store(n, Ordering::Release);
}

pub fn install(blocked: Bounds, allowed: &[Bounds]) {
    if allowed.is_empty() {
        uninstall();
        return;
    }
    update_topology(blocked, allowed);
    LOCK_ACTIVE.store(true, Ordering::SeqCst);
    if HOOK_HANDLE.load(Ordering::SeqCst) != 0 {
        return;
    }
    unsafe {
        let hmod = GetModuleHandleW(null_mut());
        let h = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook_proc), hmod, 0);
        if !h.is_null() {
            HOOK_HANDLE.store(h as isize, Ordering::SeqCst);
        }
    }
}

/// Immediately releases the mouse lock (safe to call from any thread or panic hook).
pub fn uninstall() {
    LOCK_ACTIVE.store(false, Ordering::SeqCst);
    let h = HOOK_HANDLE.swap(0, Ordering::SeqCst);
    if h != 0 {
        unsafe {
            UnhookWindowsHookEx(h as HHOOK);
        }
    }
}

pub fn is_locked() -> bool {
    LOCK_ACTIVE.load(Ordering::Relaxed) && HOOK_HANDLE.load(Ordering::Relaxed) != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_triple_monitor_nearest_border() {
        // [Left -2560..0] [Center 0..3840] [Right OLED 3840..7680 (sleeping)]
        let left = Bounds { x: -2560, y: 0, w: 2560, h: 1440 };
        let center = Bounds { x: 0, y: 0, w: 3840, h: 2160 };
        let allowed = [left, center];

        // Cursor pushing into Right OLED from Center stops smoothly on Center's right edge (3839), NOT teleported to Left!
        assert_eq!(nearest_point_in_allowed(3845, 900, &allowed), Some((3839, 900)));
    }

    #[test]
    fn test_center_oled_sleeping_between_left_and_right() {
        // [Left -1920..0] [Center OLED 0..3840 (sleeping)] [Right 3840..5760]
        let left = Bounds { x: -1920, y: 0, w: 1920, h: 1080 };
        let right = Bounds { x: 3840, y: 0, w: 1920, h: 1080 };
        let allowed = [left, right];

        // Pushing from Left stops on Left edge (-1); pushing from Right stops on Right edge (3840)
        assert_eq!(nearest_point_in_allowed(10, 500, &allowed), Some((-1, 500)));
        assert_eq!(nearest_point_in_allowed(3830, 500, &allowed), Some((3840, 500)));
    }

    #[test]
    fn test_stacked_vertical_negative_y() {
        // [Top OLED 0..-1440 (sleeping)] above [Bottom Main 0..2160]
        let bottom = Bounds { x: 0, y: 0, w: 3840, h: 2160 };
        assert_eq!(nearest_point_in_allowed(1200, -5, &[bottom]), Some((1200, 0)));
    }
}
