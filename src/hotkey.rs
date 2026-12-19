use std::mem::zeroed;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreateSolidBrush, DeleteObject, EndPaint, FillRect, InvalidateRect,
    SelectObject, SetBkColor, SetBkMode, SetTextColor, TextOutW, CLEARTYPE_QUALITY,
    CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, FW_NORMAL, FW_SEMIBOLD, HBRUSH, HDC,
    HFONT, HGDIOBJ, OUT_DEFAULT_PRECIS, PAINTSTRUCT, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyNameTextW, MapVirtualKeyW, RegisterHotKey, SetFocus, UnregisterHotKey,
    MAPVK_VK_TO_VSC, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, VK_BACK, VK_CONTROL,
    VK_DELETE, VK_END, VK_ESCAPE, VK_F1, VK_F12, VK_F24, VK_F4, VK_G, VK_HOME, VK_INSERT,
    VK_LWIN, VK_MENU, VK_NEXT, VK_PAUSE, VK_PRIOR, VK_RETURN, VK_RWIN, VK_SCROLL, VK_SHIFT,
    VK_SPACE, VK_TAB,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowLongPtrW,
    LoadCursorW, LoadImageW, MoveWindow, PostMessageW, RegisterClassW, SendMessageW,
    SetForegroundWindow, SetWindowLongPtrW, SetWindowTextW, ShowWindow, SystemParametersInfoW,
    BS_DEFPUSHBUTTON, BS_PUSHBUTTON, GWLP_USERDATA, HICON, IDC_ARROW, IMAGE_ICON, LR_DEFAULTSIZE,
    SPI_GETWORKAREA, SW_SHOW, WM_CLOSE, WM_COMMAND, WM_CTLCOLORSTATIC, WM_DESTROY, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_PAINT, WM_SETFONT, WM_SYSKEYDOWN, WNDCLASSW, WS_BORDER, WS_CAPTION,
    WS_CHILD, WS_OVERLAPPED, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
};

use crate::config::to_wide;
use crate::i18n::{tr, Lang};

pub const DEFAULT_HOTKEY_MODS: u32 = MOD_CONTROL | MOD_ALT;
pub const DEFAULT_HOTKEY_VK: u32 = VK_G as u32;
pub const FALLBACK_HOTKEY_VK: u32 = VK_F12 as u32;

const ID_CAPTURE_BOX: usize = 4001;
const ID_BTN_RESET: usize = 4002;
const ID_BTN_CLEAR: usize = 4003;
const ID_BTN_SAVE: usize = 4004;
const ID_BTN_CANCEL: usize = 4005;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HotkeySpec {
    pub mods: u32,
    pub vk: u32,
}

impl Default for HotkeySpec {
    fn default() -> Self {
        Self {
            mods: DEFAULT_HOTKEY_MODS,
            vk: DEFAULT_HOTKEY_VK,
        }
    }
}

impl HotkeySpec {
    pub fn disabled() -> Self {
        Self { mods: 0, vk: 0 }
    }

    pub fn is_enabled(self) -> bool {
        self.vk != 0
    }

    pub fn is_default(self) -> bool {
        self.mods == DEFAULT_HOTKEY_MODS && self.vk == DEFAULT_HOTKEY_VK
    }

    /// Formats a hotkey spec cleanly (e.g. `Ctrl + Alt + G` or `Kapalı` / `Disabled`).
    pub fn format_label(self, lang: Lang) -> String {
        if !self.is_enabled() {
            return tr(lang).hk_none.to_string();
        }
        let mut parts: Vec<String> = Vec::with_capacity(5);
        if (self.mods & MOD_CONTROL) != 0 {
            parts.push("Ctrl".to_string());
        }
        if (self.mods & MOD_ALT) != 0 {
            parts.push("Alt".to_string());
        }
        if (self.mods & MOD_SHIFT) != 0 {
            parts.push("Shift".to_string());
        }
        if (self.mods & MOD_WIN) != 0 {
            parts.push("Win".to_string());
        }
        parts.push(vk_to_name(self.vk));
        parts.join(" + ")
    }

    /// Packs `(mods: u16, vk: u16)` into `WPARAM` for zero-alloc `PostMessageW` delivery.
    pub fn pack(self) -> usize {
        (((self.mods & 0xFFFF) as usize) << 16) | ((self.vk & 0xFFFF) as usize)
    }

    pub fn unpack(v: usize) -> Self {
        Self {
            mods: ((v >> 16) & 0xFFFF) as u32,
            vk: (v & 0xFFFF) as u32,
        }
    }
}

pub fn vk_to_name(vk: u32) -> String {
    match vk {
        0x30..=0x39 => ((vk as u8) as char).to_string(),
        0x41..=0x5A => ((vk as u8) as char).to_string(),
        x if x >= VK_F1 as u32 && x <= VK_F24 as u32 => format!("F{}", x - VK_F1 as u32 + 1),
        x if x == VK_SPACE as u32 => "Space".to_string(),
        x if x == VK_PAUSE as u32 => "Pause".to_string(),
        x if x == VK_SCROLL as u32 => "ScrollLock".to_string(),
        x if x == VK_INSERT as u32 => "Insert".to_string(),
        x if x == VK_DELETE as u32 => "Delete".to_string(),
        x if x == VK_HOME as u32 => "Home".to_string(),
        x if x == VK_END as u32 => "End".to_string(),
        x if x == VK_PRIOR as u32 => "PgUp".to_string(),
        x if x == VK_NEXT as u32 => "PgDn".to_string(),
        0x60..=0x69 => format!("Num{}", vk - 0x60),
        _ => unsafe {
            let scan = MapVirtualKeyW(vk, MAPVK_VK_TO_VSC);
            if scan != 0 {
                let mut buf = [0u16; 64];
                let n = GetKeyNameTextW((scan << 16) as i32, buf.as_mut_ptr(), buf.len() as i32);
                if n > 0 {
                    return String::from_utf16_lossy(&buf[..n as usize]);
                }
            }
            format!("0x{:02X}", vk)
        },
    }
}

/// Validates whether a user-pressed `(mods, vk)` combination is safe to bind globally.
pub fn is_valid_user_combo(mods: u32, vk: u32) -> bool {
    // Reject bare modifier keys
    if matches!(
        vk,
        0x10 | 0x11 | 0x12 | 0xA0 | 0xA1 | 0xA2 | 0xA3 | 0xA4 | 0xA5 | 0x5B | 0x5C
    ) {
        return false;
    }
    // Reject critical navigation/editing keys without modifiers and OS reserved Alt+F4 / Ctrl+Alt+Del
    if vk == VK_ESCAPE as u32 || vk == VK_TAB as u32 || vk == VK_RETURN as u32 || vk == VK_BACK as u32
    {
        return false;
    }
    if mods == MOD_ALT && vk == VK_F4 as u32 {
        return false;
    }
    if mods == (MOD_CONTROL | MOD_ALT) && vk == VK_DELETE as u32 {
        return false;
    }
    let is_function_or_special = (vk >= VK_F1 as u32 && vk <= VK_F24 as u32)
        || vk == VK_PAUSE as u32
        || vk == VK_SCROLL as u32;
    // Regular keys require at least one modifier (Ctrl, Alt, Shift, or Win)
    mods != 0 || is_function_or_special
}

#[inline]
fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

struct HotkeyDlgState {
    hwnd: HWND,
    parent_hwnd: HWND,
    hotkey_id: i32,
    on_saved_msg: u32,
    on_closed_msg: u32,
    dpi: i32,
    lang: Lang,
    pending: HotkeySpec,
    has_error: bool,

    font_title: HFONT,
    font_bold: HFONT,
    font_body: HFONT,
    font_key: HFONT,
    brush_white: HBRUSH,
    brush_footer: HBRUSH,
    brush_line: HBRUSH,
    brush_accent: HBRUSH,
    brush_key_bg: HBRUSH,

    capture_box: HWND,
    status_lbl: HWND,
}

impl HotkeyDlgState {
    fn sc(&self, v: i32) -> i32 {
        (v * self.dpi + 48) / 96
    }

    fn update_display(&self, msg_override: Option<&str>, is_err: bool) {
        let s = tr(self.lang);
        let key_txt = self.pending.format_label(self.lang);
        unsafe {
            SetWindowTextW(self.capture_box, to_wide(&key_txt).as_ptr());
            let info = msg_override.unwrap_or(s.hk_prompt);
            SetWindowTextW(self.status_lbl, to_wide(info).as_ptr());
            InvalidateRect(self.capture_box, null(), 1);
            InvalidateRect(self.status_lbl, null(), 1);
        }
        let _ = is_err;
    }

    fn capture_key(&mut self, vk: u32) {
        unsafe {
            let mut mods = 0u32;
            if (GetAsyncKeyState(VK_CONTROL as i32) as u16 & 0x8000) != 0 {
                mods |= MOD_CONTROL;
            }
            if (GetAsyncKeyState(VK_MENU as i32) as u16 & 0x8000) != 0 {
                mods |= MOD_ALT;
            }
            if (GetAsyncKeyState(VK_SHIFT as i32) as u16 & 0x8000) != 0 {
                mods |= MOD_SHIFT;
            }
            if ((GetAsyncKeyState(VK_LWIN as i32) as u16 & 0x8000) != 0)
                || ((GetAsyncKeyState(VK_RWIN as i32) as u16 & 0x8000) != 0)
            {
                mods |= MOD_WIN;
            }

            if !is_valid_user_combo(mods, vk) {
                if !matches!(
                    vk,
                    0x10 | 0x11 | 0x12 | 0xA0 | 0xA1 | 0xA2 | 0xA3 | 0xA4 | 0xA5 | 0x5B | 0x5C
                ) {
                    self.has_error = true;
                    let s = tr(self.lang);
                    self.update_display(Some(s.hk_need_mod), true);
                }
                return;
            }

            self.pending = HotkeySpec { mods, vk };
            self.has_error = false;
            self.update_display(None, false);
        }
    }

    fn try_save(&mut self) {
        let s = tr(self.lang);
        if self.pending.is_enabled() {
            // Test-register directly on the owner main window to guarantee 0 conflict!
            unsafe {
                UnregisterHotKey(self.parent_hwnd, self.hotkey_id);
                let ok = RegisterHotKey(
                    self.parent_hwnd,
                    self.hotkey_id,
                    self.pending.mods | MOD_NOREPEAT,
                    self.pending.vk,
                ) != 0;
                if !ok {
                    self.has_error = true;
                    self.update_display(Some(s.hk_conflict), true);
                    return;
                }
            }
        } else {
            unsafe {
                UnregisterHotKey(self.parent_hwnd, self.hotkey_id);
            }
        }

        unsafe {
            PostMessageW(
                self.parent_hwnd,
                self.on_saved_msg,
                self.pending.pack(),
                0,
            );
            DestroyWindow(self.hwnd);
        }
    }
}

unsafe fn make_font(dpi: i32, pt: i32, bold: bool) -> HFONT {
    CreateFontW(
        -((pt * dpi) / 72),
        0,
        0,
        0,
        if bold { FW_SEMIBOLD as i32 } else { FW_NORMAL as i32 },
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

unsafe extern "system" fn capture_box_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let dlg = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as HWND;
    match msg {
        WM_LBUTTONDOWN => {
            SetFocus(hwnd);
            0
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            if !dlg.is_null() {
                let ptr = GetWindowLongPtrW(dlg, GWLP_USERDATA) as *mut HotkeyDlgState;
                if !ptr.is_null() {
                    (*ptr).capture_key((wparam & 0xFF) as u32);
                }
            }
            0
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let hdc: HDC = BeginPaint(hwnd, &mut ps);
            if !dlg.is_null() {
                let ptr = GetWindowLongPtrW(dlg, GWLP_USERDATA) as *const HotkeyDlgState;
                if !ptr.is_null() {
                    let st = &*ptr;
                    let mut r: RECT = zeroed();
                    windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut r);
                    FillRect(hdc, &r, st.brush_key_bg);
                    SetBkMode(hdc, TRANSPARENT as i32);
                    let old = SelectObject(hdc, st.font_key as HGDIOBJ);
                    SetTextColor(hdc, rgb(14, 114, 237));
                    let txt = st.pending.format_label(st.lang);
                    let w = to_wide(&txt);
                    windows_sys::Win32::Graphics::Gdi::DrawTextW(
                        hdc,
                        w.as_ptr(),
                        (w.len() - 1) as i32,
                        &mut r,
                        windows_sys::Win32::Graphics::Gdi::DT_CENTER
                            | windows_sys::Win32::Graphics::Gdi::DT_VCENTER
                            | windows_sys::Win32::Graphics::Gdi::DT_SINGLELINE,
                    );
                    SelectObject(hdc, old);
                }
            }
            EndPaint(hwnd, &ps);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn hotkey_dlg_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut HotkeyDlgState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let st = &mut *ptr;

    match msg {
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            if wparam == VK_ESCAPE as usize {
                DestroyWindow(hwnd);
            } else {
                st.capture_key((wparam & 0xFF) as u32);
            }
            0
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let hdc: HDC = BeginPaint(hwnd, &mut ps);
            let cw = st.sc(430);
            let ch = st.sc(248);
            let hdr_h = st.sc(64);
            let ftr_y = st.sc(194);

            FillRect(hdc, &RECT { left: 0, top: 0, right: cw, bottom: ftr_y }, st.brush_white);
            FillRect(hdc, &RECT { left: 0, top: ftr_y, right: cw, bottom: ch }, st.brush_footer);
            FillRect(hdc, &RECT { left: 0, top: ftr_y, right: cw, bottom: ftr_y + 1 }, st.brush_line);
            FillRect(
                hdc,
                &RECT { left: 0, top: hdr_h - st.sc(3), right: cw, bottom: hdr_h },
                st.brush_accent,
            );

            SetBkMode(hdc, TRANSPARENT as i32);
            let old = SelectObject(hdc, st.font_title as HGDIOBJ);
            SetTextColor(hdc, rgb(15, 23, 42));
            let title = to_wide(tr(st.lang).hk_dlg_head);
            TextOutW(hdc, st.sc(22), st.sc(18), title.as_ptr(), (title.len() - 1) as i32);
            SelectObject(hdc, old);
            EndPaint(hwnd, &ps);
            0
        }
        WM_CTLCOLORSTATIC => {
            let hdc = wparam as HDC;
            let ctl_hwnd = lparam as HWND;
            if ctl_hwnd == st.status_lbl && st.has_error {
                SetTextColor(hdc, rgb(220, 38, 38));
            } else {
                SetTextColor(hdc, rgb(71, 85, 105));
            }
            SetBkColor(hdc, rgb(255, 255, 255));
            st.brush_white as LRESULT
        }
        WM_COMMAND => {
            match wparam & 0xFFFF {
                ID_BTN_RESET => {
                    st.pending = HotkeySpec::default();
                    st.has_error = false;
                    st.update_display(None, false);
                    SetFocus(st.capture_box);
                }
                ID_BTN_CLEAR => {
                    st.pending = HotkeySpec::disabled();
                    st.has_error = false;
                    st.update_display(None, false);
                    SetFocus(st.capture_box);
                }
                ID_BTN_SAVE => st.try_save(),
                ID_BTN_CANCEL => {
                    DestroyWindow(hwnd);
                }
                _ => {}
            }
            0
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            let parent = st.parent_hwnd;
            let closed_msg = st.on_closed_msg;
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            let boxed = Box::from_raw(ptr);
            DeleteObject(boxed.font_title as HGDIOBJ);
            DeleteObject(boxed.font_bold as HGDIOBJ);
            DeleteObject(boxed.font_body as HGDIOBJ);
            DeleteObject(boxed.font_key as HGDIOBJ);
            DeleteObject(boxed.brush_white as HGDIOBJ);
            DeleteObject(boxed.brush_footer as HGDIOBJ);
            DeleteObject(boxed.brush_line as HGDIOBJ);
            DeleteObject(boxed.brush_accent as HGDIOBJ);
            DeleteObject(boxed.brush_key_bg as HGDIOBJ);
            PostMessageW(parent, closed_msg, 0, 0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Opens the native DPI-aware Hotkey Recorder dialog (temporarily suspending the active hotkey).
pub fn open_hotkey_dialog(
    parent_hwnd: HWND,
    hotkey_id: i32,
    current: HotkeySpec,
    lang: Lang,
    on_saved_msg: u32,
    on_closed_msg: u32,
) -> HWND {
    unsafe {
        // Suspend current global hotkey so pressing it inside the recorder captures instead of toggling
        UnregisterHotKey(parent_hwnd, hotkey_id);

        let hinst = GetModuleHandleW(null());
        let cls_w = to_wide("OLEDAudioGuard_HotkeyDlg_v5");
        let mut wc: WNDCLASSW = zeroed();
        wc.lpfnWndProc = Some(hotkey_dlg_proc);
        wc.hInstance = hinst;
        wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        wc.lpszClassName = cls_w.as_ptr();
        wc.hIcon = LoadImageW(hinst, 1 as *const u16, IMAGE_ICON, 0, 0, LR_DEFAULTSIZE) as HICON;
        RegisterClassW(&wc);

        let cap_cls = to_wide("OLEDAudioGuard_KeyCapture_v5");
        let mut cwc: WNDCLASSW = zeroed();
        cwc.lpfnWndProc = Some(capture_box_proc);
        cwc.hInstance = hinst;
        cwc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        cwc.lpszClassName = cap_cls.as_ptr();
        RegisterClassW(&cwc);

        let s = tr(lang);
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU;
        let hwnd = CreateWindowExW(
            0,
            cls_w.as_ptr(),
            to_wide(s.hk_dlg_title).as_ptr(),
            style,
            0,
            0,
            430,
            248,
            null_mut(),
            null_mut(),
            hinst,
            null(),
        );
        if hwnd.is_null() {
            return null_mut();
        }

        let dpi = (GetDpiForWindow(hwnd) as i32).max(96);
        let sc = |v: i32| (v * dpi + 48) / 96;

        let mut wr = RECT { left: 0, top: 0, right: sc(430), bottom: sc(248) };
        AdjustWindowRectEx(&mut wr, style, 0, 0);
        let ww = wr.right - wr.left;
        let wh = wr.bottom - wr.top;
        let mut wa: RECT = zeroed();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut wa as *mut RECT as *mut _, 0);
        MoveWindow(
            hwnd,
            wa.left + ((wa.right - wa.left) - ww) / 2,
            wa.top + ((wa.bottom - wa.top) - wh) / 2,
            ww,
            wh,
            0,
        );

        let font_title = make_font(dpi, 13, true);
        let font_bold = make_font(dpi, 9, true);
        let font_body = make_font(dpi, 9, false);
        let font_key = make_font(dpi, 14, true);

        let capture_box = CreateWindowExW(
            0,
            cap_cls.as_ptr(),
            to_wide(&current.format_label(lang)).as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_BORDER | WS_TABSTOP,
            sc(22),
            sc(82),
            sc(386),
            sc(46),
            hwnd,
            ID_CAPTURE_BOX as _,
            hinst,
            null(),
        );
        SetWindowLongPtrW(capture_box, GWLP_USERDATA, hwnd as isize);

        let status_lbl = CreateWindowExW(
            0,
            to_wide("STATIC").as_ptr(),
            to_wide(s.hk_prompt).as_ptr(),
            WS_CHILD | WS_VISIBLE,
            sc(22),
            sc(138),
            sc(386),
            sc(44),
            hwnd,
            null_mut(),
            hinst,
            null(),
        );
        SendMessageW(status_lbl, WM_SETFONT, font_body as WPARAM, 1);

        let fy = sc(206);
        let bh = sc(28);
        let mk_btn = |txt: &str, x: i32, w: i32, id: usize, def: bool| {
            let b = CreateWindowExW(
                0,
                to_wide("BUTTON").as_ptr(),
                to_wide(txt).as_ptr(),
                WS_CHILD
                    | WS_VISIBLE
                    | WS_TABSTOP
                    | if def { BS_DEFPUSHBUTTON } else { BS_PUSHBUTTON } as u32,
                sc(x),
                fy,
                sc(w),
                bh,
                hwnd,
                id as _,
                hinst,
                null(),
            );
            SendMessageW(b, WM_SETFONT, (if def { font_bold } else { font_body }) as WPARAM, 1);
            b
        };

        mk_btn(s.hk_btn_reset, 20, 86, ID_BTN_RESET, false);
        mk_btn(s.hk_btn_clear, 112, 82, ID_BTN_CLEAR, false);
        mk_btn(s.wiz_btn_cancel, 240, 78, ID_BTN_CANCEL, false);
        mk_btn(s.hk_btn_save, 324, 86, ID_BTN_SAVE, true);

        let st = Box::new(HotkeyDlgState {
            hwnd,
            parent_hwnd,
            hotkey_id,
            on_saved_msg,
            on_closed_msg,
            dpi,
            lang,
            pending: current,
            has_error: false,
            font_title,
            font_bold,
            font_body,
            font_key,
            brush_white: CreateSolidBrush(rgb(255, 255, 255)),
            brush_footer: CreateSolidBrush(rgb(241, 245, 249)),
            brush_line: CreateSolidBrush(rgb(226, 232, 240)),
            brush_accent: CreateSolidBrush(rgb(14, 114, 237)),
            brush_key_bg: CreateSolidBrush(rgb(241, 245, 249)),
            capture_box,
            status_lbl,
        });
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(st) as isize);

        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        SetFocus(capture_box);
        hwnd
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hotkey_format_pack_and_validation() {
        let def = HotkeySpec::default();
        assert_eq!(def.format_label(Lang::En), "Ctrl + Alt + G");
        assert_eq!(HotkeySpec::unpack(def.pack()), def);

        let custom = HotkeySpec {
            mods: MOD_CONTROL | MOD_SHIFT,
            vk: VK_F12 as u32,
        };
        assert_eq!(custom.format_label(Lang::Tr), "Ctrl + Shift + F12");
        assert_eq!(HotkeySpec::unpack(custom.pack()), custom);

        assert!(!is_valid_user_combo(0, 'A' as u32)); // bare letter rejected
        assert!(is_valid_user_combo(MOD_CONTROL | MOD_SHIFT, 'O' as u32));
        assert!(is_valid_user_combo(0, VK_F12 as u32)); // F-key allowed
        assert!(!is_valid_user_combo(MOD_ALT, VK_F4 as u32)); // Alt+F4 blocked
        assert!(!is_valid_user_combo(MOD_CONTROL | MOD_ALT, VK_DELETE as u32)); // Ctrl+Alt+Del blocked
        assert!(!HotkeySpec::disabled().is_enabled());
    }
}
