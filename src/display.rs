use std::mem::{size_of, zeroed};
use windows_sys::Win32::Devices::Display::{
    DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, QueryDisplayConfig,
    DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
    DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_SOURCE_DEVICE_NAME,
    DISPLAYCONFIG_TARGET_DEVICE_NAME, QDC_ONLY_ACTIVE_PATHS,
};
use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows_sys::Win32::Graphics::Gdi::{
    ChangeDisplaySettingsExW, EnumDisplaySettingsW, CDS_UPDATEREGISTRY, DEVMODEW,
    DM_DISPLAYFREQUENCY, ENUM_CURRENT_SETTINGS,
};
use windows_sys::Win32::System::Power::{CallNtPowerInformation, SystemExecutionState};
use windows_sys::Win32::System::SystemInformation::GetTickCount;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetWindowRect, GetWindowTextLengthW, IsIconic, IsWindowVisible,
};

use crate::config::to_wide;
use crate::i18n::Lang;

const ES_DISPLAY_REQUIRED: u32 = 0x0000_0002;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Bounds {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Bounds {
    pub fn right(self) -> i32 {
        self.x + self.w
    }
    pub fn bottom(self) -> i32 {
        self.y + self.h
    }
    pub fn contains(self, px: i32, py: i32) -> bool {
        px >= self.x && px < self.right() && py >= self.y && py < self.bottom()
    }
    #[allow(dead_code)]
    pub fn clamp_point(self, px: i32, py: i32) -> (i32, i32) {
        let cx = px.clamp(self.x, (self.right() - 1).max(self.x));
        let cy = py.clamp(self.y, (self.bottom() - 1).max(self.y));
        (cx, cy)
    }
}

#[derive(Debug, Clone)]
pub struct DisplayInfo {
    /// 1-based deterministic spatial order (left-to-right, top-to-bottom) matching Identify badges.
    pub index: usize,
    pub gdi_name: String,
    pub friendly_name: String,
    pub device_path: String,
    pub bounds: Bounds,
    pub refresh_rate: u32,
    pub is_primary: bool,
}

/// Complete resolved multi-monitor topology for 1, 2, 3, or N screens.
#[derive(Debug, Clone)]
pub struct DisplayTopology {
    pub all: Vec<DisplayInfo>,
    pub target: DisplayInfo,
    /// User-chosen (or auto-selected) destination monitor for rescued windows & cursor return.
    pub safe_rescue: Option<DisplayInfo>,
    /// All active displays EXCEPT `target` — cursor is allowed to move freely across all of them!
    pub allowed_others: Vec<DisplayInfo>,
}

impl DisplayInfo {
    /// Stable identifier stored in settings.ini (prefers unique EDID device path so identical models stay distinct).
    pub fn stable_id(&self) -> String {
        if !self.device_path.is_empty() {
            self.device_path.clone()
        } else if !self.friendly_name.is_empty() {
            self.friendly_name.clone()
        } else {
            self.gdi_name.clone()
        }
    }

    pub fn display_name(&self) -> &str {
        if self.friendly_name.is_empty() {
            &self.gdi_name
        } else {
            &self.friendly_name
        }
    }

    pub fn matches_hint(&self, hint: &str) -> bool {
        let h = hint.trim();
        if h.is_empty() {
            return false;
        }
        self.device_path.eq_ignore_ascii_case(h)
            || self.gdi_name.eq_ignore_ascii_case(h)
            || self.friendly_name.eq_ignore_ascii_case(h)
            || (!self.friendly_name.is_empty()
                && self
                    .friendly_name
                    .to_ascii_uppercase()
                    .contains(&h.to_ascii_uppercase()))
    }

    /// Clean, readable multi-monitor label with number badge, resolution, Hz, and Primary tag.
    pub fn formatted_label(&self, lang: Lang) -> String {
        let primary_tag = if self.is_primary {
            match lang {
                Lang::Tr => " — Ana",
                Lang::En => " — Main",
            }
        } else {
            ""
        };
        format!(
            "[{}] {} ({}×{} @ {} Hz){}",
            self.index,
            self.display_name(),
            self.bounds.w,
            self.bounds.h,
            self.refresh_rate,
            primary_tag
        )
    }

    /// Brand-agnostic OLED / secondary display heuristic score for smart initial pre-selection.
    pub fn oled_likelihood_score(&self) -> i32 {
        let fn_up = self.friendly_name.to_ascii_uppercase();
        let dp_up = self.device_path.to_ascii_uppercase();
        let mut score = 0;
        // Common OLED monitor & TV identifiers across Samsung, LG, ASUS, MSI, Dell/Alienware, Gigabyte, Sony, Philips
        for kw in [
            "OLED", "G80SD", "G81SF", "G85SB", "G95SC", "G60SD", "S90", "S95", "LG TV",
            "AW3225", "AW3423", "AW2725", "PG32UCDM", "PG32UCDP", "PG27AQDM", "321URX", "271QRX",
            "FO32U2", "FO27Q3", "C2", "C3", "C4", "G3", "G4",
        ] {
            if fn_up.contains(kw) {
                score += 100;
                break;
            }
        }
        if dp_up.contains("SAM") || fn_up.contains("SAMSUNG") || fn_up.contains("ODYSSEY") {
            score += 25;
        }
        if !self.is_primary {
            score += 20;
        }
        score
    }
}

fn wide_slice_to_string(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

/// Returns all active Windows displays sorted cleanly left-to-right, top-to-bottom with 1-based badges.
pub fn get_active_displays() -> Vec<DisplayInfo> {
    let mut out = Vec::new();
    unsafe {
        let mut path_count = 0u32;
        let mut mode_count = 0u32;
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut path_count, &mut mode_count) != 0
            || path_count == 0
        {
            return out;
        }
        let mut paths = vec![zeroed::<DISPLAYCONFIG_PATH_INFO>(); path_count as usize];
        let mut modes = vec![zeroed::<DISPLAYCONFIG_MODE_INFO>(); mode_count as usize];
        if QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut path_count,
            paths.as_mut_ptr(),
            &mut mode_count,
            modes.as_mut_ptr(),
            std::ptr::null_mut(),
        ) != 0
        {
            return out;
        }

        for p in paths.iter().take(path_count as usize) {
            let mut target: DISPLAYCONFIG_TARGET_DEVICE_NAME = zeroed();
            target.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME;
            target.header.size = size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32;
            target.header.adapterId = p.targetInfo.adapterId;
            target.header.id = p.targetInfo.id;
            DisplayConfigGetDeviceInfo(&mut target.header);

            let mut src: DISPLAYCONFIG_SOURCE_DEVICE_NAME = zeroed();
            src.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
            src.header.size = size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32;
            src.header.adapterId = p.sourceInfo.adapterId;
            src.header.id = p.sourceInfo.id;
            DisplayConfigGetDeviceInfo(&mut src.header);

            let gdi_name = wide_slice_to_string(&src.viewGdiDeviceName);
            let mut dm: DEVMODEW = zeroed();
            dm.dmSize = size_of::<DEVMODEW>() as u16;
            let gdi_w = to_wide(&gdi_name);
            if EnumDisplaySettingsW(gdi_w.as_ptr(), ENUM_CURRENT_SETTINGS, &mut dm) == 0 {
                continue;
            }

            let friendly_name = wide_slice_to_string(&target.monitorFriendlyDeviceName);
            let device_path = wide_slice_to_string(&target.monitorDevicePath);
            let pos = dm.Anonymous1.Anonymous2.dmPosition;
            let is_primary = pos.x == 0 && pos.y == 0;

            // Avoid duplicate GDI names on cloned displays
            if out.iter().any(|d: &DisplayInfo| d.gdi_name == gdi_name) {
                continue;
            }

            out.push(DisplayInfo {
                index: 0,
                gdi_name,
                friendly_name,
                device_path,
                bounds: Bounds {
                    x: pos.x,
                    y: pos.y,
                    w: dm.dmPelsWidth as i32,
                    h: dm.dmPelsHeight as i32,
                },
                refresh_rate: dm.dmDisplayFrequency,
                is_primary,
            });
        }
    }

    // Deterministic spatial order (left -> right, top -> bottom)
    out.sort_by(|a, b| a.bounds.x.cmp(&b.bounds.x).then(a.bounds.y.cmp(&b.bounds.y)));
    for (i, d) in out.iter_mut().enumerate() {
        d.index = i + 1;
    }
    out
}

/// Pure topology resolver supporting 1, 2, 3, or N monitors with explicit Target & Safe display choices.
pub fn resolve_topology_from_list(
    list: Vec<DisplayInfo>,
    target_hint: &str,
    safe_hint: &str,
) -> Option<DisplayTopology> {
    if list.is_empty() {
        return None;
    }

    let target_idx = list
        .iter()
        .position(|d| d.matches_hint(target_hint))
        .unwrap_or_else(|| {
            list.iter()
                .enumerate()
                .max_by_key(|(_, d)| d.oled_likelihood_score())
                .map(|(i, _)| i)
                .unwrap_or(0)
        });

    let target = list[target_idx].clone();
    let allowed_others: Vec<DisplayInfo> = list
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != target_idx)
        .map(|(_, d)| d.clone())
        .collect();

    // Safe rescue destination: explicit user choice (if distinct from target), else primary, else largest area
    let safe_rescue = if !safe_hint.trim().is_empty() {
        allowed_others
            .iter()
            .find(|d| d.matches_hint(safe_hint))
            .cloned()
    } else {
        None
    }
    .or_else(|| {
        allowed_others
            .iter()
            .max_by_key(|d| {
                (
                    if d.is_primary { 1 } else { 0 },
                    (d.bounds.w as i64) * (d.bounds.h as i64),
                )
            })
            .cloned()
    });

    Some(DisplayTopology {
        all: list,
        target,
        safe_rescue,
        allowed_others,
    })
}

pub fn resolve_topology(target_hint: &str, safe_hint: &str) -> Option<DisplayTopology> {
    resolve_topology_from_list(get_active_displays(), target_hint, safe_hint)
}

pub fn set_refresh_rate(gdi_device: &str, hz: u32) -> bool {
    unsafe {
        let gdi_w = to_wide(gdi_device);
        let mut dm: DEVMODEW = zeroed();
        dm.dmSize = size_of::<DEVMODEW>() as u16;
        if EnumDisplaySettingsW(gdi_w.as_ptr(), ENUM_CURRENT_SETTINGS, &mut dm) == 0 {
            return false;
        }
        if dm.dmDisplayFrequency == hz {
            return true;
        }
        dm.dmDisplayFrequency = hz;
        dm.dmFields = DM_DISPLAYFREQUENCY;
        ChangeDisplaySettingsExW(
            gdi_w.as_ptr(),
            &dm,
            std::ptr::null_mut(),
            CDS_UPDATEREGISTRY,
            std::ptr::null(),
        ) == 0
    }
}

pub fn is_os_display_required() -> bool {
    unsafe {
        let mut exec_state = 0u32;
        let st = CallNtPowerInformation(
            SystemExecutionState,
            std::ptr::null(),
            0,
            &mut exec_state as *mut u32 as *mut _,
            size_of::<u32>() as u32,
        );
        st == 0 && (exec_state & ES_DISPLAY_REQUIRED) != 0
    }
}

pub fn os_idle_seconds() -> f64 {
    unsafe {
        let mut lii = LASTINPUTINFO {
            cbSize: size_of::<LASTINPUTINFO>() as u32,
            dwTime: 0,
        };
        if GetLastInputInfo(&mut lii) == 0 {
            return 0.0;
        }
        let now = GetTickCount();
        now.wrapping_sub(lii.dwTime) as f64 / 1000.0
    }
}

struct FsSearch {
    target: Bounds,
    found: bool,
}

unsafe extern "system" fn enum_fs_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let st = &mut *(lparam as *mut FsSearch);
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
    if GetWindowTextLengthW(hwnd) == 0 {
        return 1;
    }
    let mut cls = [0u16; 64];
    let n = GetClassNameW(hwnd, cls.as_mut_ptr(), cls.len() as i32);
    if n > 0 {
        let cname = String::from_utf16_lossy(&cls[..n as usize]);
        if matches!(
            cname.as_str(),
            "Progman"
                | "WorkerW"
                | "Shell_TrayWnd"
                | "Shell_SecondaryTrayWnd"
                | "OLEDAudioGuard_Identify_v5"
        ) {
            return 1;
        }
    }
    let mut r: RECT = zeroed();
    if GetWindowRect(hwnd, &mut r) == 0 {
        return 1;
    }
    let w = r.right - r.left;
    let h = r.bottom - r.top;
    if w as f64 >= st.target.w as f64 * 0.92
        && h as f64 >= st.target.h as f64 * 0.92
        && st.target.contains(r.left + w / 2, r.top + h / 2)
    {
        st.found = true;
        return 0;
    }
    1
}

pub fn has_fullscreen_window_on(bounds: Bounds) -> bool {
    let mut ctx = FsSearch {
        target: bounds,
        found: false,
    };
    unsafe {
        EnumWindows(Some(enum_fs_proc), &mut ctx as *mut FsSearch as LPARAM);
    }
    ctx.found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_disp(idx: usize, name: &str, path: &str, x: i32, w: i32, h: i32, primary: bool) -> DisplayInfo {
        DisplayInfo {
            index: idx,
            gdi_name: format!("\\\\.\\DISPLAY{}", idx),
            friendly_name: name.to_string(),
            device_path: path.to_string(),
            bounds: Bounds { x, y: 0, w, h },
            refresh_rate: 120,
            is_primary: primary,
        }
    }

    #[test]
    fn test_bounds_contains_and_clamp() {
        let g7 = Bounds { x: 0, y: 0, w: 3840, h: 2160 };
        let g8 = Bounds { x: 3840, y: 0, w: 3840, h: 2160 };
        assert!(g7.contains(0, 0));
        assert!(g7.contains(3839, 2159));
        assert!(!g7.contains(3840, 0));
        assert!(g8.contains(3840, 0));
        assert_eq!(g7.clamp_point(4000, 1000), (3839, 1000));
        assert_eq!(g7.clamp_point(-50, 3000), (0, 2159));
    }

    #[test]
    fn test_triple_monitor_topology_and_explicit_safe_pick() {
        let d1 = mk_disp(1, "Dell IPS", "DEL001", -1920, 1920, 1080, false);
        let d2 = mk_disp(2, "LG C4 OLED", "GSM002", 0, 3840, 2160, true);
        let d3 = mk_disp(3, "ASUS PG32UCDM", "AUS003", 3840, 3840, 2160, false);

        // User picks Primary OLED (d2) as target, and Dell IPS (d1) as safe rescue display
        let topo = resolve_topology_from_list(vec![d1, d2, d3], "GSM002", "DEL001").unwrap();
        assert_eq!(topo.target.device_path, "GSM002");
        assert_eq!(topo.safe_rescue.as_ref().unwrap().device_path, "DEL001");
        assert_eq!(topo.allowed_others.len(), 2);
    }

    #[test]
    fn test_single_monitor_topology() {
        let d1 = mk_disp(1, "MSI MPG 321URX", "MSI001", 0, 3840, 2160, true);
        let topo = resolve_topology_from_list(vec![d1], "", "").unwrap();
        assert_eq!(topo.target.device_path, "MSI001");
        assert!(topo.safe_rescue.is_none());
        assert!(topo.allowed_others.is_empty());
    }
}
