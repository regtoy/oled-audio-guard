use std::mem::{size_of, zeroed};
use std::ptr::null_mut;
use std::time::Instant;
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject,
    SetStretchBltMode, StretchBlt, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, COLORONCOLOR,
    DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ, SRCCOPY,
};

use crate::display::Bounds;

pub const GRID_W: usize = 64;
pub const GRID_H: usize = 36;
pub const GRID_LEN: usize = GRID_W * GRID_H;

/// Zero-allocation RAII GDI DIBSection motion detector.
/// Allocates ONE single 64x36 32bpp DIB once for the entire process lifetime -> 0 bytes/hr memory leak.
pub struct MotionDetector {
    mem_dc: HDC,
    bitmap: HBITMAP,
    old_obj: HGDIOBJ,
    bits_ptr: *const u8,
    prev_luma: [u8; GRID_LEN],
    has_prev: bool,
    consecutive_motion: u32,
    pub last_motion_pct: f64,
    pub last_sample_ms: u64,
}

// Safety: MotionDetector is owned exclusively by the monitor worker thread.
unsafe impl Send for MotionDetector {}

impl MotionDetector {
    pub fn new() -> Option<Self> {
        unsafe {
            let screen_dc = GetDC(null_mut());
            if screen_dc.is_null() {
                return None;
            }
            let mem_dc = CreateCompatibleDC(screen_dc);
            if mem_dc.is_null() {
                ReleaseDC(null_mut(), screen_dc);
                return None;
            }

            let mut bmi: BITMAPINFO = zeroed();
            bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = GRID_W as i32;
            bmi.bmiHeader.biHeight = -(GRID_H as i32); // top-down DIB
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB;

            let mut bits: *mut std::ffi::c_void = null_mut();
            let bitmap = CreateDIBSection(
                mem_dc,
                &bmi,
                DIB_RGB_COLORS,
                &mut bits,
                null_mut(),
                0,
            );
            ReleaseDC(null_mut(), screen_dc);

            if bitmap.is_null() || bits.is_null() {
                DeleteDC(mem_dc);
                return None;
            }

            let old_obj = SelectObject(mem_dc, bitmap as HGDIOBJ);
            SetStretchBltMode(mem_dc, COLORONCOLOR as i32);

            Some(Self {
                mem_dc,
                bitmap,
                old_obj,
                bits_ptr: bits as *const u8,
                prev_luma: [0u8; GRID_LEN],
                has_prev: false,
                consecutive_motion: 0,
                last_motion_pct: 0.0,
                last_sample_ms: 0,
            })
        }
    }

    pub fn reset(&mut self) {
        self.has_prev = false;
        self.consecutive_motion = 0;
        self.last_motion_pct = 0.0;
    }

    /// Samples target display excluding the bottom 4% taskbar strip (works for 1080p/1440p/4K/portrait).
    pub fn sample_and_detect(&mut self, target_bounds: Bounds, os_display_required: bool) -> bool {
        let t0 = Instant::now();
        let taskbar_strip = (target_bounds.h / 25).clamp(36, 96);
        let src_h = (target_bounds.h - taskbar_strip).max(100);

        unsafe {
            let screen_dc = GetDC(null_mut());
            if screen_dc.is_null() {
                return false;
            }
            let ok = StretchBlt(
                self.mem_dc,
                0,
                0,
                GRID_W as i32,
                GRID_H as i32,
                screen_dc,
                target_bounds.x,
                target_bounds.y,
                target_bounds.w,
                src_h,
                SRCCOPY,
            );
            ReleaseDC(null_mut(), screen_dc);
            if ok == 0 {
                return false;
            }
        }

        let mut curr = [0u8; GRID_LEN];
        let raw = unsafe { std::slice::from_raw_parts(self.bits_ptr, GRID_LEN * 4) };
        for i in 0..GRID_LEN {
            let o = i * 4;
            let b = raw[o] as u32;
            let g = raw[o + 1] as u32;
            let r = raw[o + 2] as u32;
            curr[i] = ((r * 30 + g * 59 + b * 11) / 100) as u8;
        }

        self.last_sample_ms = t0.elapsed().as_millis() as u64;

        if !self.has_prev {
            self.prev_luma = curr;
            self.has_prev = true;
            self.last_motion_pct = 0.0;
            return false;
        }

        let pct = compute_change_pct(&self.prev_luma, &curr, 7);
        self.prev_luma = curr;
        self.last_motion_pct = pct;

        evaluate_motion_decision(pct, os_display_required, &mut self.consecutive_motion)
    }
}

impl Drop for MotionDetector {
    fn drop(&mut self) {
        unsafe {
            if !self.mem_dc.is_null() {
                if !self.old_obj.is_null() {
                    SelectObject(self.mem_dc, self.old_obj);
                }
                if !self.bitmap.is_null() {
                    DeleteObject(self.bitmap as HGDIOBJ);
                }
                DeleteDC(self.mem_dc);
            }
        }
    }
}

pub fn compute_change_pct(prev: &[u8], curr: &[u8], threshold: u8) -> f64 {
    let mut changed = 0usize;
    for (&a, &b) in prev.iter().zip(curr.iter()) {
        if a.abs_diff(b) >= threshold {
            changed += 1;
        }
    }
    (changed as f64 * 100.0) / (prev.len().max(1) as f64)
}

pub fn evaluate_motion_decision(
    pct: f64,
    os_display_required: bool,
    consecutive: &mut u32,
) -> bool {
    if os_display_required && pct >= 0.20 {
        *consecutive = consecutive.saturating_add(1);
        return true;
    }
    if pct >= 2.5 {
        *consecutive = consecutive.saturating_add(1);
        return true;
    }
    if pct >= 0.8 {
        *consecutive = consecutive.saturating_add(1);
        return *consecutive >= 2;
    }
    *consecutive = 0;
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_motion_decision() {
        let mut c = 0;
        assert!(!evaluate_motion_decision(0.0, false, &mut c));
        assert!(!evaluate_motion_decision(1.0, false, &mut c)); // 1st mild tick ignored (toast guard)
        assert!(evaluate_motion_decision(1.0, false, &mut c)); // 2nd sustained tick = active video
        c = 0;
        assert!(evaluate_motion_decision(0.25, true, &mut c)); // OS WakeLock + subtle dark movie scene
        assert!(!evaluate_motion_decision(0.0, true, &mut c)); // OS WakeLock on OTHER screen, G8 static!
    }
}
