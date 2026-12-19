use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};

use windows_sys::Win32::Graphics::Gdi::{
    CreateBitmap, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HGDIOBJ,
};
use windows_sys::Win32::UI::HiDpi::GetSystemMetricsForDpi;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, GetSystemMetrics, HICON, ICONINFO, SM_CXSMICON,
};

#[inline]
fn clamp(v: f32, lo: f32, hi: f32) -> f32 {
    if v < lo {
        lo
    } else if v > hi {
        hi
    } else {
        v
    }
}

#[inline]
fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = clamp((x - e0) / (e1 - e0).max(1e-6), 0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn sd_rounded_box(px: f32, py: f32, bx: f32, by: f32, r: f32) -> f32 {
    let qx = px.abs() - bx + r;
    let qy = py.abs() - by + r;
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
}

#[inline]
fn sd_arc(px: f32, py: f32, cx: f32, cy: f32, radius: f32, half_angle: f32, thickness: f32) -> f32 {
    let dx = px - cx;
    let dy = (py - cy).abs();
    let sc_x = half_angle.cos();
    let sc_y = half_angle.sin();
    if dy * sc_x > dx * sc_y {
        (dx - radius * sc_x).hypot(dy - radius * sc_y) - thickness
    } else {
        (dx.hypot(dy) - radius).abs() - thickness
    }
}

fn sd_convex_poly(px: f32, py: f32, verts: &[(f32, f32)]) -> f32 {
    let mut d = 1e9f32;
    let mut s = 1.0f32;
    let n = verts.len();
    for i in 0..n {
        let (x1, y1) = verts[i];
        let (x2, y2) = verts[(i + 1) % n];
        let ex = x2 - x1;
        let ey = y2 - y1;
        let wx = px - x1;
        let wy = py - y1;
        let t = clamp((wx * ex + wy * ey) / (ex * ex + ey * ey).max(1e-9), 0.0, 1.0);
        let bx = wx - ex * t;
        let by = wy - ey * t;
        let dist2 = bx * bx + by * by;
        if dist2 < d {
            d = dist2;
        }
        let c1 = py >= y1;
        let c2 = py < y2;
        let c3 = ex * wy > ey * wx;
        if (c1 && c2 && c3) || (!c1 && !c2 && !c3) {
            s = -s;
        }
    }
    s * d.sqrt()
}

/// Renders razor-sharp 4x4 MSAA SDF Fluent icon into premultiplied-ready BGRA u32 buffer.
pub fn render_bgra_pixels(size: i32, audio_only: bool) -> Vec<u32> {
    let sz = size.max(16) as usize;
    let mut out = vec![0u32; sz * sz];
    let inv_s = 2.0 / sz as f32;
    let aa_w = 1.1 / sz as f32;
    let small_boost = clamp((28.0 - sz as f32) / 14.0, 0.0, 1.0);
    let offsets = [-0.375f32, -0.125, 0.125, 0.375];
    let cone_verts = [(-0.34, -0.17), (-0.34, 0.17), (0.02, 0.42), (0.02, -0.42)];

    for y in 0..sz {
        for x in 0..sz {
            let mut ar = 0.0f32;
            let mut ag = 0.0f32;
            let mut ab = 0.0f32;
            let mut aa = 0.0f32;

            for &oy in &offsets {
                let py = (y as f32 + 0.5 + oy) * inv_s - 1.0;
                for &ox in &offsets {
                    let px = (x as f32 + 0.5 + ox) * inv_s - 1.0;

                    let d_bg = sd_rounded_box(px, py, 0.94, 0.94, 0.40);
                    if d_bg > aa_w * 2.0 {
                        continue;
                    }
                    let bg_a = 1.0 - smoothstep(-aa_w, aa_w, d_bg);
                    if bg_a <= 0.001 {
                        continue;
                    }

                    let grad = clamp((py + 0.94) / 1.88, 0.0, 1.0);
                    let (mut r, mut g, mut b);
                    if !audio_only {
                        r = 28.0 * (1.0 - grad) + 10.0 * grad;
                        g = 142.0 * (1.0 - grad) + 74.0 * grad;
                        b = 250.0 * (1.0 - grad) + 206.0 * grad;

                        let border_w = 0.065 + 0.025 * small_boost;
                        let rim_in = 1.0 - smoothstep(-border_w - aa_w, -border_w + aa_w, d_bg);
                        let top_light = clamp((-py + 0.4) * 0.45, 0.0, 1.0) * (1.0 - rim_in);
                        r = r * (1.0 - top_light * 0.28) + 165.0 * (top_light * 0.28);
                        g = g * (1.0 - top_light * 0.28) + 225.0 * (top_light * 0.28);
                        b = b * (1.0 - top_light * 0.28) + 255.0 * (top_light * 0.28);
                    } else {
                        r = 24.0 * (1.0 - grad) + 12.0 * grad;
                        g = 33.0 * (1.0 - grad) + 18.0 * grad;
                        b = 46.0 * (1.0 - grad) + 26.0 * grad;

                        let ring_w = 0.105 + 0.04 * small_boost;
                        let ring_a = smoothstep(-ring_w - aa_w, -ring_w + aa_w, d_bg);
                        let er = 32.0 * (1.0 - grad) + 16.0 * grad;
                        let eg = 228.0 * (1.0 - grad) + 184.0 * grad;
                        let eb = 158.0 * (1.0 - grad) + 124.0 * grad;
                        r = r * (1.0 - ring_a) + er * ring_a;
                        g = g * (1.0 - ring_a) + eg * ring_a;
                        b = b * (1.0 - ring_a) + eb * ring_a;
                    }

                    let mut fg_a;
                    let (mut fg_r, mut fg_g, mut fg_b) = (255.0f32, 255.0f32, 255.0f32);

                    if !audio_only {
                        let bezel = 0.135 + 0.03 * small_boost;
                        let d_outer = sd_rounded_box(px, py + 0.11, 0.64, 0.43, 0.11);
                        let d_inner =
                            sd_rounded_box(px, py + 0.11, 0.64 - bezel, 0.43 - bezel, 0.04);
                        let d_frame = d_outer.max(-d_inner);
                        let d_neck = sd_rounded_box(px, py - 0.41, 0.095, 0.11, 0.02);
                        let d_base =
                            sd_rounded_box(px, py - 0.56, 0.34, 0.065 + 0.015 * small_boost, 0.04);
                        let d_mon = d_frame.min(d_neck).min(d_base);

                        let scr_a = 1.0 - smoothstep(-aa_w, aa_w, d_inner);
                        if scr_a > 0.0 {
                            r = r * (1.0 - scr_a * 0.72) + 10.0 * (scr_a * 0.72);
                            g = g * (1.0 - scr_a * 0.72) + 48.0 * (scr_a * 0.72);
                            b = b * (1.0 - scr_a * 0.72) + 128.0 * (scr_a * 0.72);
                        }

                        fg_a = 1.0 - smoothstep(-aa_w, aa_w, d_mon);

                        let bw = 0.055 + 0.015 * small_boost;
                        let d_b1 = sd_rounded_box(px + 0.18, py + 0.11, bw, 0.095, bw * 0.7);
                        let d_b2 = sd_rounded_box(px, py + 0.11, bw, 0.165, bw * 0.7);
                        let d_b3 = sd_rounded_box(px - 0.18, py + 0.11, bw, 0.095, bw * 0.7);
                        let eq_a = 1.0 - smoothstep(-aa_w, aa_w, d_b1.min(d_b2).min(d_b3));
                        if eq_a > fg_a {
                            fg_a = eq_a;
                            fg_r = 90.0;
                            fg_g = 248.0;
                            fg_b = 198.0;
                        }
                    } else {
                        fg_r = 58.0;
                        fg_g = 240.0;
                        fg_b = 172.0;
                        let d_box = sd_rounded_box(px + 0.44, py, 0.18, 0.21, 0.06);
                        let d_cone = sd_convex_poly(px, py, &cone_verts) - 0.045;
                        let arc_t = 0.055 + 0.018 * small_boost;
                        let d_arc1 = sd_arc(px, py, 0.05, 0.0, 0.28, 0.74, arc_t);
                        let d_arc2 = sd_arc(px, py, 0.05, 0.0, 0.50, 0.80, arc_t);
                        let d_glyph = d_box.min(d_cone).min(d_arc1).min(d_arc2);
                        fg_a = 1.0 - smoothstep(-aa_w, aa_w, d_glyph);
                    }

                    r = r * (1.0 - fg_a) + fg_r * fg_a;
                    g = g * (1.0 - fg_a) + fg_g * fg_a;
                    b = b * (1.0 - fg_a) + fg_b * fg_a;

                    ar += r * bg_a;
                    ag += g * bg_a;
                    ab += b * bg_a;
                    aa += bg_a;
                }
            }

            let alpha_f = aa / 16.0;
            if alpha_f > 0.001 {
                let a = clamp(alpha_f * 255.0, 0.0, 255.0) as u32;
                let rf = clamp((ar / 16.0) / alpha_f, 0.0, 255.0) as u32;
                let gf = clamp((ag / 16.0) / alpha_f, 0.0, 255.0) as u32;
                let bf = clamp((ab / 16.0) / alpha_f, 0.0, 255.0) as u32;
                out[y * sz + x] = (a << 24) | (rf << 16) | (gf << 8) | bf;
            }
        }
    }
    out
}

/// Returns the exact system tray icon pixel dimension for the current taskbar DPI (e.g. 24px at 150%, 32px at 200%).
pub fn tray_icon_pixel_size(dpi: u32) -> i32 {
    unsafe {
        let sz = if dpi >= 96 {
            GetSystemMetricsForDpi(SM_CXSMICON, dpi)
        } else {
            GetSystemMetrics(SM_CXSMICON)
        };
        sz.clamp(16, 64)
    }
}

/// Creates a crisp High-DPI 32-bit alpha HICON at the specified pixel size. Caller must `DestroyIcon`.
pub fn create_hicon(size: i32, audio_only: bool) -> HICON {
    let sz = size.clamp(16, 256);
    let pixels = render_bgra_pixels(sz, audio_only);
    unsafe {
        let mut bmi: BITMAPINFO = zeroed();
        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = sz;
        bmi.bmiHeader.biHeight = -sz; // top-down
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;

        let mut bits: *mut c_void = null_mut();
        let dc = CreateCompatibleDC(null_mut());
        let color_bmp = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        DeleteDC(dc);
        if color_bmp.is_null() || bits.is_null() {
            return null_mut();
        }

        let dst = std::slice::from_raw_parts_mut(bits as *mut u32, (sz * sz) as usize);
        dst.copy_from_slice(&pixels);

        let mask_bmp = CreateBitmap(sz, sz, 1, 1, null());
        let ii = ICONINFO {
            fIcon: 1,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask_bmp,
            hbmColor: color_bmp,
        };
        let icon = CreateIconIndirect(&ii);
        DeleteObject(color_bmp as HGDIOBJ);
        DeleteObject(mask_bmp as HGDIOBJ);
        icon
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_icon_render_dimensions_and_alpha() {
        let px_on = render_bgra_pixels(24, false);
        assert_eq!(px_on.len(), 24 * 24);
        // Center pixel must be opaque, corner pixel transparent (rounded squircle)
        assert_eq!(px_on[12 * 24 + 12] >> 24, 255);
        assert_eq!(px_on[0] >> 24, 0);

        let px_sleep = render_bgra_pixels(24, true);
        assert_eq!(px_sleep.len(), 24 * 24);
        assert_eq!(px_sleep[12 * 24 + 12] >> 24, 255);
    }
}
