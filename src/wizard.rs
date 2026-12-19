use std::mem::zeroed;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreateSolidBrush, DeleteObject, EndPaint, FillRect, InvalidateRect,
    SetBkColor, SetBkMode, SetTextColor, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET,
    DEFAULT_PITCH, FW_NORMAL, FW_SEMIBOLD, HBRUSH, HDC, HFONT, HGDIOBJ, OUT_DEFAULT_PRECIS,
    PAINTSTRUCT, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyWindow, DrawIconEx,
    GetWindowLongPtrW, GetWindowTextLengthW, GetWindowTextW, LoadCursorW, LoadImageW, PostMessageW,
    RegisterClassW, SendMessageW, SetForegroundWindow, SetWindowLongPtrW, SetWindowTextW,
    ShowWindow, SystemParametersInfoW, BM_GETCHECK, BM_SETCHECK, BS_AUTOCHECKBOX,
    BS_AUTORADIOBUTTON, BS_DEFPUSHBUTTON, BS_PUSHBUTTON, CBS_DROPDOWNLIST, CB_ADDSTRING,
    CB_GETCURSEL, CB_RESETCONTENT, CB_SETCURSEL, DI_NORMAL, ES_AUTOHSCROLL, GWLP_USERDATA, HICON,
    IDC_ARROW, IMAGE_ICON, LBS_NOTIFY, LB_ADDSTRING, LB_GETCURSEL, LB_RESETCONTENT, LB_SETCURSEL,
    LR_DEFAULTSIZE, SPI_GETWORKAREA, SW_HIDE, SW_SHOW, WM_APP, WM_CLOSE, WM_COMMAND,
    WM_CTLCOLORSTATIC, WM_DESTROY, WM_PAINT, WM_SETFONT, WNDCLASSW, WS_BORDER, WS_CAPTION,
    WS_CHILD, WS_GROUP, WS_OVERLAPPED, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};

use crate::config::{
    is_startup_enabled, set_startup_enabled, to_wide, AppSettings, PanelMethod, TizenConfig,
    WebOsConfig,
};
use crate::discovery::{self, DiscoveredDevice, SmartDeviceKind};
use crate::display::{get_active_displays, DisplayInfo};
use crate::i18n::{tr, Lang};
use crate::icon;
use crate::identify;
use crate::tizen::{self, PairError};
use crate::webos;

const WM_WIZ_SCAN_DONE: u32 = WM_APP + 101;
const WM_WIZ_PAIR_DONE: u32 = WM_APP + 102;
const WM_WIZ_TEST_DONE: u32 = WM_APP + 103;

const ID_BTN_BACK: usize = 2001;
const ID_BTN_NEXT: usize = 2002;
const ID_BTN_CANCEL: usize = 2003;

const ID_RADIO_TR: usize = 2101;
const ID_RADIO_EN: usize = 2102;

const ID_CMB_DISPLAY: usize = 2201;
const ID_BTN_IDENTIFY: usize = 2202;
const ID_CMB_SAFE: usize = 2203;
const ID_BTN_SCAN: usize = 2204;
const ID_LIST_TIZEN: usize = 2205;
const ID_EDIT_IP: usize = 2206;
const ID_CMB_PROTO: usize = 2207;

const ID_BTN_PAIR: usize = 2301;
const ID_BTN_TEST: usize = 2302;
const ID_CHK_SKIP_TIZEN: usize = 2303;

const ID_CMB_METHOD: usize = 2401;
const ID_CMB_IDLE: usize = 2402;
const ID_CHK_INDEP: usize = 2403;
const ID_CHK_AUTOWAKE: usize = 2404;
const ID_CHK_LOCKCURSOR: usize = 2405;
const ID_CHK_RESCUE: usize = 2406;
const ID_CHK_STARTUP: usize = 2407;
const ID_BTN_WIZ_HOTKEY: usize = 2408;

const BST_CHECKED: usize = 1;
const BST_UNCHECKED: usize = 0;
const LBN_SELCHANGE: usize = 1;
const EN_CHANGE: usize = 0x0300;
const CBN_SELCHANGE: usize = 1;

const IDLE_OPTIONS: [u32; 6] = [0, 5, 10, 15, 20, 30];

fn method_to_idx(m: PanelMethod) -> usize {
    match m {
        PanelMethod::Tizen => 0,
        PanelMethod::WebOs => 1,
        PanelMethod::Blackout => 2,
    }
}

fn idx_to_method(i: isize) -> PanelMethod {
    match i {
        0 => PanelMethod::Tizen,
        1 => PanelMethod::WebOs,
        _ => PanelMethod::Blackout,
    }
}

#[inline]
fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

enum PairedCfg {
    Tizen(TizenConfig),
    WebOs(WebOsConfig),
}

#[derive(Default)]
struct AsyncResults {
    discovered: Vec<DiscoveredDevice>,
    pair_result: Option<Result<PairedCfg, PairError>>,
    test_result: Option<Result<(), String>>,
}

struct WizardState {
    hwnd: HWND,
    parent_hwnd: HWND,
    on_applied_msg: u32,
    on_closed_msg: u32,
    dpi: i32,
    step: usize,

    settings: AppSettings,
    tizen_cfg: TizenConfig,
    webos_cfg: WebOsConfig,
    proto: SmartDeviceKind,
    displays: Vec<DisplayInfo>,
    selected_target_idx: usize,
    /// Indices into `self.displays` corresponding to items 1..N of `s2_cmb_safe` (item 0 = Auto).
    safe_combo_indices: Vec<usize>,
    discovered: Vec<DiscoveredDevice>,
    scan_ran_once: bool,
    scanning: bool,
    pairing: bool,
    testing: bool,
    skip_tizen: bool,

    async_res: Arc<Mutex<AsyncResults>>,
    cancel_flag: Arc<AtomicBool>,

    font_title: HFONT,
    font_sub: HFONT,
    font_bold: HFONT,
    font_body: HFONT,
    brush_white: HBRUSH,
    brush_footer: HBRUSH,
    brush_line: HBRUSH,
    brush_accent: HBRUSH,
    brush_track: HBRUSH,
    logo_icon: HICON,

    btn_back: HWND,
    btn_next: HWND,
    btn_cancel: HWND,

    // Step 1
    s1_desc: HWND,
    s1_lang_lbl: HWND,
    s1_radio_tr: HWND,
    s1_radio_en: HWND,

    // Step 2
    s2_disp_lbl: HWND,
    s2_cmb_disp: HWND,
    s2_btn_identify: HWND,
    s2_safe_lbl: HWND,
    s2_cmb_safe: HWND,
    s2_net_lbl: HWND,
    s2_btn_scan: HWND,
    s2_list_tizen: HWND,
    s2_status_lbl: HWND,
    s2_ip_lbl: HWND,
    s2_edit_ip: HWND,
    s2_cmb_proto: HWND,

    // Step 3
    s3_dev_lbl: HWND,
    s3_dev_val: HWND,
    s3_status_val: HWND,
    s3_instr_lbl: HWND,
    s3_btn_pair: HWND,
    s3_btn_test: HWND,
    s3_feedback_lbl: HWND,
    s3_chk_skip: HWND,

    // Step 4
    s4_method_lbl: HWND,
    s4_cmb_method: HWND,
    s4_idle_lbl: HWND,
    s4_cmb_idle: HWND,
    s4_chk_indep: HWND,
    s4_chk_autowake: HWND,
    s4_chk_lockcursor: HWND,
    s4_chk_rescue: HWND,
    s4_chk_startup: HWND,
    s4_btn_hotkey: HWND,
    s4_ready_lbl: HWND,
}

impl WizardState {
    fn sc(&self, v: i32) -> i32 {
        (v * self.dpi + 48) / 96
    }

    fn set_text(h: HWND, text: &str) {
        if !h.is_null() {
            unsafe {
                SetWindowTextW(h, to_wide(text).as_ptr());
            }
        }
    }

    fn get_text(h: HWND) -> String {
        if h.is_null() {
            return String::new();
        }
        unsafe {
            let len = GetWindowTextLengthW(h);
            if len <= 0 {
                return String::new();
            }
            let mut buf = vec![0u16; (len + 1) as usize];
            let got = GetWindowTextW(h, buf.as_mut_ptr(), buf.len() as i32);
            String::from_utf16_lossy(&buf[..got as usize])
        }
    }

    fn set_check(h: HWND, checked: bool) {
        if !h.is_null() {
            unsafe {
                SendMessageW(
                    h,
                    BM_SETCHECK,
                    if checked { BST_CHECKED } else { BST_UNCHECKED },
                    0,
                );
            }
        }
    }

    fn is_checked(h: HWND) -> bool {
        if h.is_null() {
            return false;
        }
        unsafe { SendMessageW(h, BM_GETCHECK, 0, 0) as usize == BST_CHECKED }
    }

    fn set_visible(h: HWND, vis: bool) {
        if !h.is_null() {
            unsafe {
                ShowWindow(h, if vis { SW_SHOW } else { SW_HIDE });
            }
        }
    }

    fn set_enabled(h: HWND, en: bool) {
        if !h.is_null() {
            unsafe {
                EnableWindow(h, if en { 1 } else { 0 });
            }
        }
    }

    fn paired_for_ip(&self, ip: &str) -> bool {
        if ip.is_empty() {
            return false;
        }
        match self.proto {
            SmartDeviceKind::Tizen => self.tizen_cfg.is_configured() && self.tizen_cfg.ip == ip,
            SmartDeviceKind::WebOs => self.webos_cfg.is_configured() && self.webos_cfg.ip == ip,
        }
    }

    fn set_proto(&mut self, k: SmartDeviceKind) {
        self.proto = k;
        unsafe {
            SendMessageW(
                self.s2_cmb_proto,
                CB_SETCURSEL,
                if k == SmartDeviceKind::Tizen { 0 } else { 1 },
                0,
            );
        }
    }

    fn populate_display_combos(&mut self) {
        let lang = self.settings.language;
        let s = tr(lang);
        unsafe {
            SendMessageW(self.s2_cmb_disp, CB_RESETCONTENT, 0, 0);
            for d in &self.displays {
                SendMessageW(
                    self.s2_cmb_disp,
                    CB_ADDSTRING,
                    0,
                    to_wide(&d.formatted_label(lang)).as_ptr() as LPARAM,
                );
            }
            if !self.displays.is_empty() {
                self.selected_target_idx = self.selected_target_idx.min(self.displays.len() - 1);
                SendMessageW(self.s2_cmb_disp, CB_SETCURSEL, self.selected_target_idx, 0);
            }

            // Rebuild Safe Display dropdown (Auto + all displays EXCEPT selected target)
            SendMessageW(self.s2_cmb_safe, CB_RESETCONTENT, 0, 0);
            self.safe_combo_indices.clear();
            if self.displays.len() <= 1 {
                SendMessageW(
                    self.s2_cmb_safe,
                    CB_ADDSTRING,
                    0,
                    to_wide(s.st_single_display).as_ptr() as LPARAM,
                );
                SendMessageW(self.s2_cmb_safe, CB_SETCURSEL, 0, 0);
                Self::set_enabled(self.s2_cmb_safe, false);
            } else {
                Self::set_enabled(self.s2_cmb_safe, true);
                SendMessageW(
                    self.s2_cmb_safe,
                    CB_ADDSTRING,
                    0,
                    to_wide(s.menu_auto_safe).as_ptr() as LPARAM,
                );
                let mut sel_safe_pos = 0usize;
                for (i, d) in self.displays.iter().enumerate() {
                    if i == self.selected_target_idx {
                        continue;
                    }
                    self.safe_combo_indices.push(i);
                    let pos = self.safe_combo_indices.len();
                    SendMessageW(
                        self.s2_cmb_safe,
                        CB_ADDSTRING,
                        0,
                        to_wide(&d.formatted_label(lang)).as_ptr() as LPARAM,
                    );
                    if !self.settings.safe_display_id.is_empty()
                        && d.matches_hint(&self.settings.safe_display_id)
                    {
                        sel_safe_pos = pos;
                    }
                }
                SendMessageW(self.s2_cmb_safe, CB_SETCURSEL, sel_safe_pos, 0);
            }
        }
    }

    fn refresh_all_labels(&mut self) {
        let s = tr(self.settings.language);
        Self::set_text(self.hwnd, s.wiz_title);
        Self::set_text(self.btn_back, s.wiz_btn_back);
        Self::set_text(
            self.btn_next,
            if self.step == 3 { s.wiz_btn_finish } else { s.wiz_btn_next },
        );
        Self::set_text(self.btn_cancel, s.wiz_btn_cancel);

        // Step 1
        Self::set_text(self.s1_desc, s.wiz_s1_desc);
        Self::set_text(self.s1_lang_lbl, s.wiz_s1_lang);

        // Step 2
        Self::set_text(self.s2_disp_lbl, s.wiz_s2_display);
        Self::set_text(self.s2_btn_identify, s.wiz_s2_identify);
        Self::set_text(self.s2_safe_lbl, s.wiz_s2_safe_display);
        Self::set_text(self.s2_net_lbl, s.wiz_s2_network);
        Self::set_text(
            self.s2_btn_scan,
            if self.scanning { s.wiz_s2_scanning } else { s.wiz_s2_scan },
        );
        Self::set_text(self.s2_ip_lbl, s.wiz_s2_manual_ip);
        unsafe {
            SendMessageW(self.s2_cmb_proto, CB_RESETCONTENT, 0, 0);
            for name in ["Samsung Tizen", "LG webOS (Beta)"] {
                SendMessageW(
                    self.s2_cmb_proto,
                    CB_ADDSTRING,
                    0,
                    to_wide(name).as_ptr() as LPARAM,
                );
            }
            SendMessageW(
                self.s2_cmb_proto,
                CB_SETCURSEL,
                if self.proto == SmartDeviceKind::Tizen { 0 } else { 1 },
                0,
            );
        }
        if !self.scanning {
            if !self.scan_ran_once {
                Self::set_text(self.s2_status_lbl, s.wiz_s2_hint);
            } else if self.discovered.is_empty() {
                Self::set_text(self.s2_status_lbl, s.wiz_s2_found_none);
            } else {
                Self::set_text(
                    self.s2_status_lbl,
                    &format!("{} {}", self.discovered.len(), s.wiz_s2_found_fmt),
                );
            }
        }
        self.populate_display_combos();

        // Step 3
        Self::set_text(self.s3_dev_lbl, s.wiz_s3_device);
        Self::set_text(self.s3_instr_lbl, s.wiz_s3_instruction);
        Self::set_text(self.s3_btn_pair, s.wiz_s3_pair_btn);
        Self::set_text(self.s3_btn_test, s.wiz_s3_test_btn);
        Self::set_text(self.s3_chk_skip, s.wiz_s3_skip_tizen);
        self.update_step3_status();

        // Step 4
        Self::set_text(self.s4_method_lbl, s.wiz_s4_method);
        Self::set_text(self.s4_idle_lbl, s.wiz_s4_idle);
        Self::set_text(self.s4_chk_indep, s.menu_indep_idle);
        Self::set_text(self.s4_chk_autowake, s.menu_auto_wake);
        Self::set_text(self.s4_chk_lockcursor, s.menu_lock_cursor);
        Self::set_text(self.s4_chk_rescue, s.menu_rescue_windows);
        Self::set_text(self.s4_chk_startup, s.menu_startup);
        let cur_hk = AppSettings::load()
            .hotkey_spec()
            .format_label(self.settings.language);
        Self::set_text(
            self.s4_btn_hotkey,
            &format!("{} ({})", s.menu_hotkey_cfg, cur_hk),
        );
        Self::set_text(self.s4_ready_lbl, s.wiz_s4_ready);

        unsafe {
            SendMessageW(self.s4_cmb_method, CB_RESETCONTENT, 0, 0);
            SendMessageW(
                self.s4_cmb_method,
                CB_ADDSTRING,
                0,
                to_wide(s.menu_method_tizen).as_ptr() as LPARAM,
            );
            SendMessageW(
                self.s4_cmb_method,
                CB_ADDSTRING,
                0,
                to_wide(s.menu_method_webos).as_ptr() as LPARAM,
            );
            SendMessageW(
                self.s4_cmb_method,
                CB_ADDSTRING,
                0,
                to_wide(s.menu_method_blackout).as_ptr() as LPARAM,
            );
            SendMessageW(
                self.s4_cmb_method,
                CB_SETCURSEL,
                method_to_idx(self.settings.panel_method),
                0,
            );

            SendMessageW(self.s4_cmb_idle, CB_RESETCONTENT, 0, 0);
            let mut cur_idle_idx = 3usize;
            for (idx, &m) in IDLE_OPTIONS.iter().enumerate() {
                let lbl = if m == 0 {
                    s.menu_off.to_string()
                } else {
                    format!("{} {}", m, s.menu_minutes_suffix)
                };
                SendMessageW(
                    self.s4_cmb_idle,
                    CB_ADDSTRING,
                    0,
                    to_wide(&lbl).as_ptr() as LPARAM,
                );
                if self.settings.auto_idle_minutes == m {
                    cur_idle_idx = idx;
                }
            }
            SendMessageW(self.s4_cmb_idle, CB_SETCURSEL, cur_idle_idx, 0);
            InvalidateRect(self.hwnd, null(), 1);
        }
    }

    fn update_step3_status(&self) {
        let s = tr(self.settings.language);
        let ip = Self::get_text(self.s2_edit_ip).trim().to_string();
        let dev_desc = if ip.is_empty() {
            "—".to_string()
        } else if self.proto == SmartDeviceKind::Tizen
            && !self.tizen_cfg.model_name.is_empty()
            && self.tizen_cfg.ip == ip
        {
            format!("{}  ({})", self.tizen_cfg.model_name, ip)
        } else if let Some(d) = self.discovered.iter().find(|d| d.ip == ip) {
            format!("{} — {}  ({})", d.name, d.model, d.ip)
        } else {
            ip.clone()
        };
        Self::set_text(self.s3_dev_val, &dev_desc);

        let is_paired_for_ip = self.paired_for_ip(&ip);
        if ip.is_empty() {
            Self::set_text(self.s3_status_val, s.wiz_s3_status_no_ip);
        } else if is_paired_for_ip {
            Self::set_text(self.s3_status_val, &format!("✓  {}", s.wiz_s3_status_paired));
        } else {
            Self::set_text(self.s3_status_val, s.wiz_s3_status_unpaired);
        }

        let busy = self.pairing || self.testing;
        Self::set_enabled(self.s3_btn_pair, !busy && !ip.is_empty() && !self.skip_tizen);
        Self::set_enabled(self.s3_btn_test, !busy && is_paired_for_ip && !self.skip_tizen);
    }

    fn show_step(&mut self, new_step: usize) {
        self.step = new_step.min(3);

        let step1 = [self.s1_desc, self.s1_lang_lbl, self.s1_radio_tr, self.s1_radio_en];
        let step2 = [
            self.s2_disp_lbl,
            self.s2_cmb_disp,
            self.s2_btn_identify,
            self.s2_safe_lbl,
            self.s2_cmb_safe,
            self.s2_net_lbl,
            self.s2_btn_scan,
            self.s2_list_tizen,
            self.s2_status_lbl,
            self.s2_ip_lbl,
            self.s2_edit_ip,
            self.s2_cmb_proto,
        ];
        let step3 = [
            self.s3_dev_lbl,
            self.s3_dev_val,
            self.s3_status_val,
            self.s3_instr_lbl,
            self.s3_btn_pair,
            self.s3_btn_test,
            self.s3_feedback_lbl,
            self.s3_chk_skip,
        ];
        let step4 = [
            self.s4_method_lbl,
            self.s4_cmb_method,
            self.s4_idle_lbl,
            self.s4_cmb_idle,
            self.s4_chk_indep,
            self.s4_chk_autowake,
            self.s4_chk_lockcursor,
            self.s4_chk_rescue,
            self.s4_chk_startup,
            self.s4_btn_hotkey,
            self.s4_ready_lbl,
        ];

        for h in step1 {
            Self::set_visible(h, self.step == 0);
        }
        for h in step2 {
            Self::set_visible(h, self.step == 1);
        }
        for h in step3 {
            Self::set_visible(h, self.step == 2);
        }
        for h in step4 {
            Self::set_visible(h, self.step == 3);
        }

        Self::set_enabled(self.btn_back, self.step > 0 && !self.pairing && !self.testing);
        let s = tr(self.settings.language);
        Self::set_text(
            self.btn_next,
            if self.step == 3 { s.wiz_btn_finish } else { s.wiz_btn_next },
        );

        if self.step == 1 && !self.scan_ran_once && !self.scanning {
            self.start_network_scan(false);
        }
        if self.step == 2 {
            self.update_step3_status();
        }
        if self.step == 3 {
            let ip = Self::get_text(self.s2_edit_ip).trim().to_string();
            let paired = !self.skip_tizen && self.paired_for_ip(&ip);
            self.settings.panel_method = if !paired {
                PanelMethod::Blackout
            } else if self.proto == SmartDeviceKind::WebOs {
                PanelMethod::WebOs
            } else {
                PanelMethod::Tizen
            };
            unsafe {
                SendMessageW(
                    self.s4_cmb_method,
                    CB_SETCURSEL,
                    method_to_idx(self.settings.panel_method),
                    0,
                );
            }
        }

        unsafe {
            InvalidateRect(self.hwnd, null(), 1);
        }
    }

    fn start_network_scan(&mut self, deep_upnp: bool) {
        if self.scanning {
            return;
        }
        self.scanning = true;
        self.scan_ran_once = true;
        let s = tr(self.settings.language);
        Self::set_text(self.s2_btn_scan, s.wiz_s2_scanning);
        Self::set_enabled(self.s2_btn_scan, false);
        Self::set_text(self.s2_status_lbl, s.wiz_s2_scanning);

        let hint_ip = {
            let txt = Self::get_text(self.s2_edit_ip).trim().to_string();
            if !txt.is_empty() {
                Some(txt)
            } else if !self.tizen_cfg.ip.is_empty() {
                Some(self.tizen_cfg.ip.clone())
            } else {
                None
            }
        };
        let async_res = Arc::clone(&self.async_res);
        let hwnd_raw = self.hwnd as isize;

        thread::Builder::new()
            .name("wiz-scan".to_string())
            .spawn(move || {
                let found = discovery::discover_smart_displays(hint_ip.as_deref(), deep_upnp);
                if let Ok(mut lock) = async_res.lock() {
                    lock.discovered = found;
                }
                unsafe {
                    PostMessageW(hwnd_raw as HWND, WM_WIZ_SCAN_DONE, 0, 0);
                }
            })
            .ok();
    }

    fn on_scan_done(&mut self) {
        self.scanning = false;
        let s = tr(self.settings.language);
        Self::set_text(self.s2_btn_scan, s.wiz_s2_scan);
        Self::set_enabled(self.s2_btn_scan, true);

        if let Ok(mut lock) = self.async_res.lock() {
            self.discovered = std::mem::take(&mut lock.discovered);
        }

        unsafe {
            SendMessageW(self.s2_list_tizen, LB_RESETCONTENT, 0, 0);
            for dev in &self.discovered {
                let tag = if dev.kind == SmartDeviceKind::WebOs { "LG" } else { "Samsung" };
                let row = if dev.name.eq_ignore_ascii_case(&dev.model) || dev.model.is_empty() {
                    format!("[{}] {}  —  {}  [{}]", tag, dev.name, dev.ip, dev.power_state)
                } else {
                    format!(
                        "[{}] {} ({})  —  {}  [{}]",
                        tag, dev.name, dev.model, dev.ip, dev.power_state
                    )
                };
                SendMessageW(
                    self.s2_list_tizen,
                    LB_ADDSTRING,
                    0,
                    to_wide(&row).as_ptr() as LPARAM,
                );
            }
        }

        if self.discovered.is_empty() {
            Self::set_text(self.s2_status_lbl, s.wiz_s2_found_none);
        } else {
            Self::set_text(
                self.s2_status_lbl,
                &format!("{} {}", self.discovered.len(), s.wiz_s2_found_fmt),
            );
            let cur_ip = Self::get_text(self.s2_edit_ip).trim().to_string();
            let sel_idx = self
                .discovered
                .iter()
                .position(|d| d.ip == cur_ip)
                .unwrap_or(0);
            unsafe {
                SendMessageW(self.s2_list_tizen, LB_SETCURSEL, sel_idx, 0);
            }
            if cur_ip.is_empty() {
                Self::set_text(self.s2_edit_ip, &self.discovered[sel_idx].ip);
                let k = self.discovered[sel_idx].kind;
                self.set_proto(k);
            } else if let Some(d) = self.discovered.iter().find(|d| d.ip == cur_ip) {
                let k = d.kind;
                self.set_proto(k);
            }
        }
        self.update_step3_status();
    }

    fn start_pairing(&mut self) {
        if self.pairing || self.testing {
            return;
        }
        let ip = Self::get_text(self.s2_edit_ip).trim().to_string();
        if ip.is_empty() {
            return;
        }
        self.pairing = true;
        self.cancel_flag.store(false, Ordering::SeqCst);
        let s = tr(self.settings.language);
        Self::set_text(self.s3_feedback_lbl, s.wiz_s3_pairing);
        Self::set_enabled(self.s3_btn_pair, false);
        Self::set_enabled(self.s3_btn_test, false);
        Self::set_enabled(self.btn_back, false);
        Self::set_enabled(self.btn_next, false);

        let async_res = Arc::clone(&self.async_res);
        let cancel = Arc::clone(&self.cancel_flag);
        let hwnd_raw = self.hwnd as isize;
        let app_name = self.tizen_cfg.app_name.clone();
        let proto = self.proto;

        thread::Builder::new()
            .name("wiz-pair".to_string())
            .spawn(move || {
                let res = match proto {
                    SmartDeviceKind::Tizen => tizen::pair_device(&ip, &app_name, &cancel).and_then(|c| {
                        if c.save() {
                            Ok(PairedCfg::Tizen(c))
                        } else {
                            Err(PairError::ConnectionFailed)
                        }
                    }),
                    SmartDeviceKind::WebOs => webos::pair_device(&ip, &cancel).and_then(|c| {
                        if c.save() {
                            Ok(PairedCfg::WebOs(c))
                        } else {
                            Err(PairError::ConnectionFailed)
                        }
                    }),
                };
                if let Ok(mut lock) = async_res.lock() {
                    lock.pair_result = Some(res);
                }
                unsafe {
                    PostMessageW(hwnd_raw as HWND, WM_WIZ_PAIR_DONE, 0, 0);
                }
            })
            .ok();
    }

    fn on_pair_done(&mut self) {
        self.pairing = false;
        Self::set_enabled(self.btn_back, self.step > 0);
        Self::set_enabled(self.btn_next, true);
        let s = tr(self.settings.language);

        let res = self
            .async_res
            .lock()
            .ok()
            .and_then(|mut l| l.pair_result.take());

        match res {
            Some(Ok(paired)) => {
                match paired {
                    PairedCfg::Tizen(c) => self.tizen_cfg = c,
                    PairedCfg::WebOs(c) => self.webos_cfg = c,
                }
                self.skip_tizen = false;
                Self::set_check(self.s3_chk_skip, false);
                Self::set_text(self.s3_feedback_lbl, s.wiz_s3_pair_ok);
            }
            Some(Err(PairError::Denied)) => {
                Self::set_text(self.s3_feedback_lbl, s.wiz_s3_pair_denied);
            }
            Some(Err(PairError::Timeout)) => {
                Self::set_text(self.s3_feedback_lbl, s.wiz_s3_pair_timeout);
            }
            Some(Err(PairError::Cancelled)) => {
                Self::set_text(self.s3_feedback_lbl, "");
            }
            _ => {
                Self::set_text(self.s3_feedback_lbl, s.wiz_s3_pair_err);
            }
        }
        self.update_step3_status();
    }

    fn start_panel_test(&mut self) {
        let ip_now = Self::get_text(self.s2_edit_ip).trim().to_string();
        if self.pairing || self.testing || !self.paired_for_ip(&ip_now) {
            return;
        }
        self.testing = true;
        let s = tr(self.settings.language);
        Self::set_text(self.s3_feedback_lbl, s.wiz_s3_testing);
        Self::set_enabled(self.s3_btn_pair, false);
        Self::set_enabled(self.s3_btn_test, false);
        Self::set_enabled(self.btn_back, false);
        Self::set_enabled(self.btn_next, false);

        let cfg = self.tizen_cfg.clone();
        let wcfg = self.webos_cfg.clone();
        let proto = self.proto;
        let async_res = Arc::clone(&self.async_res);
        let hwnd_raw = self.hwnd as isize;

        thread::Builder::new()
            .name("wiz-test".to_string())
            .spawn(move || {
                let res = if proto == SmartDeviceKind::WebOs {
                    match webos::turn_off_screen(&wcfg) {
                        Ok(_) => {
                            thread::sleep(Duration::from_millis(2000));
                            webos::turn_on_screen(&wcfg).map(|_| ())
                        }
                        Err(e) => Err(e),
                    }
                } else {
                    match tizen::send_key(&cfg, "KEY_PICTURE_OFF") {
                        Ok(_) => {
                            thread::sleep(Duration::from_millis(2000));
                            let _ = tizen::send_key(&cfg, "KEY_EXIT");
                            thread::sleep(Duration::from_millis(350));
                            if tizen::get_power_state(&cfg).as_deref() == Some("pictureoff") {
                                let _ = tizen::send_key(&cfg, "KEY_RETURN");
                            }
                            Ok(())
                        }
                        Err(e) => Err(e),
                    }
                };
                if let Ok(mut lock) = async_res.lock() {
                    lock.test_result = Some(res);
                }
                unsafe {
                    PostMessageW(hwnd_raw as HWND, WM_WIZ_TEST_DONE, 0, 0);
                }
            })
            .ok();
    }

    fn on_test_done(&mut self) {
        self.testing = false;
        Self::set_enabled(self.btn_back, self.step > 0);
        Self::set_enabled(self.btn_next, true);
        let s = tr(self.settings.language);

        let res = self
            .async_res
            .lock()
            .ok()
            .and_then(|mut l| l.test_result.take());

        match res {
            Some(Ok(())) => Self::set_text(self.s3_feedback_lbl, s.wiz_s3_test_ok),
            _ => Self::set_text(self.s3_feedback_lbl, s.wiz_s3_pair_err),
        }
        self.update_step3_status();
    }

    fn commit_and_close(&mut self) {
        unsafe {
            let disp_idx = SendMessageW(self.s2_cmb_disp, CB_GETCURSEL, 0, 0) as isize;
            if disp_idx >= 0 && (disp_idx as usize) < self.displays.len() {
                self.settings.target_display_id = self.displays[disp_idx as usize].stable_id();
            }

            let safe_pos = SendMessageW(self.s2_cmb_safe, CB_GETCURSEL, 0, 0) as isize;
            if safe_pos <= 0 {
                self.settings.safe_display_id.clear();
            } else if let Some(&d_idx) = self.safe_combo_indices.get((safe_pos - 1) as usize) {
                if let Some(d) = self.displays.get(d_idx) {
                    self.settings.safe_display_id = d.stable_id();
                }
            }

            let method_idx = SendMessageW(self.s4_cmb_method, CB_GETCURSEL, 0, 0) as isize;
            self.settings.panel_method = idx_to_method(method_idx);

            let idle_idx = SendMessageW(self.s4_cmb_idle, CB_GETCURSEL, 0, 0) as isize;
            if idle_idx >= 0 && (idle_idx as usize) < IDLE_OPTIONS.len() {
                self.settings.auto_idle_minutes = IDLE_OPTIONS[idle_idx as usize];
            }
        }

        self.settings.independent_oled_idle = Self::is_checked(self.s4_chk_indep);
        self.settings.auto_wake_on_activity = Self::is_checked(self.s4_chk_autowake);
        self.settings.lock_cursor = Self::is_checked(self.s4_chk_lockcursor);
        self.settings.rescue_windows = Self::is_checked(self.s4_chk_rescue);
        // Preserve any custom hotkey saved via Hotkey dialog while Wizard was open
        let latest = AppSettings::load();
        self.settings.hotkey_mods = latest.hotkey_mods;
        self.settings.hotkey_vk = latest.hotkey_vk;
        self.settings.setup_completed = true;
        self.settings.save();

        let want_startup = Self::is_checked(self.s4_chk_startup);
        if want_startup != is_startup_enabled() {
            set_startup_enabled(want_startup);
        }

        unsafe {
            PostMessageW(self.parent_hwnd, self.on_applied_msg, 0, 0);
            DestroyWindow(self.hwnd);
        }
    }

    fn paint(&self) {
        unsafe {
            let mut ps: PAINTSTRUCT = zeroed();
            let hdc: HDC = BeginPaint(self.hwnd, &mut ps);

            let cw = self.sc(580);
            let ch = self.sc(504);
            let hdr_h = self.sc(84);
            let ftr_y = self.sc(446);

            let body_r = RECT { left: 0, top: 0, right: cw, bottom: ftr_y };
            FillRect(hdc, &body_r, self.brush_white);

            let ftr_r = RECT { left: 0, top: ftr_y, right: cw, bottom: ch };
            FillRect(hdc, &ftr_r, self.brush_footer);

            let line_r = RECT { left: 0, top: ftr_y, right: cw, bottom: ftr_y + 1 };
            FillRect(hdc, &line_r, self.brush_line);

            let bar_y = hdr_h - self.sc(3);
            let bar_h = self.sc(3).max(2);
            let seg_w = cw / 4;
            for i in 0..4 {
                let r = RECT {
                    left: i * seg_w,
                    top: bar_y,
                    right: if i == 3 { cw } else { (i + 1) * seg_w - self.sc(2) },
                    bottom: bar_y + bar_h,
                };
                FillRect(
                    hdc,
                    &r,
                    if (i as usize) <= self.step {
                        self.brush_accent
                    } else {
                        self.brush_track
                    },
                );
            }

            if !self.logo_icon.is_null() {
                let ico_sz = self.sc(42);
                DrawIconEx(
                    hdc,
                    self.sc(22),
                    self.sc(19),
                    self.logo_icon,
                    ico_sz,
                    ico_sz,
                    0,
                    null_mut(),
                    DI_NORMAL,
                );
            }

            let s = tr(self.settings.language);
            let (head, sub) = match self.step {
                0 => (s.wiz_s1_head, s.wiz_s1_sub),
                1 => (s.wiz_s2_head, s.wiz_s2_sub),
                2 => (s.wiz_s3_head, s.wiz_s3_sub),
                _ => (s.wiz_s4_head, s.wiz_s4_sub),
            };
            SetBkMode(hdc, TRANSPARENT as i32);

            let old_font = windows_sys::Win32::Graphics::Gdi::SelectObject(
                hdc,
                self.font_title as HGDIOBJ,
            );
            SetTextColor(hdc, rgb(15, 23, 42));
            let head_w = to_wide(head);
            windows_sys::Win32::Graphics::Gdi::TextOutW(
                hdc,
                self.sc(78),
                self.sc(18),
                head_w.as_ptr(),
                (head_w.len() - 1) as i32,
            );

            windows_sys::Win32::Graphics::Gdi::SelectObject(hdc, self.font_sub as HGDIOBJ);
            SetTextColor(hdc, rgb(100, 116, 139));
            let sub_w = to_wide(sub);
            windows_sys::Win32::Graphics::Gdi::TextOutW(
                hdc,
                self.sc(78),
                self.sc(46),
                sub_w.as_ptr(),
                (sub_w.len() - 1) as i32,
            );

            let step_txt = format!("{} {} / 4", s.wiz_step_of, self.step + 1);
            let step_w = to_wide(&step_txt);
            SetTextColor(hdc, rgb(14, 114, 237));
            windows_sys::Win32::Graphics::Gdi::SelectObject(hdc, self.font_bold as HGDIOBJ);
            windows_sys::Win32::Graphics::Gdi::TextOutW(
                hdc,
                cw - self.sc(96),
                self.sc(24),
                step_w.as_ptr(),
                (step_w.len() - 1) as i32,
            );

            windows_sys::Win32::Graphics::Gdi::SelectObject(hdc, old_font);
            EndPaint(self.hwnd, &ps);
        }
    }
}

unsafe fn make_font(dpi: i32, pt: i32, bold: bool) -> HFONT {
    let height = -((pt * dpi) / 72);
    CreateFontW(
        height,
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

unsafe fn create_ctl(
    parent: HWND,
    cls: &str,
    text: &str,
    style: u32,
    ex_style: u32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    id: usize,
    font: HFONT,
) -> HWND {
    let hinst = GetModuleHandleW(null());
    let hwnd = CreateWindowExW(
        ex_style,
        to_wide(cls).as_ptr(),
        to_wide(text).as_ptr(),
        WS_CHILD | style,
        x,
        y,
        w,
        h,
        parent,
        id as _,
        hinst,
        null(),
    );
    if !hwnd.is_null() && !font.is_null() {
        SendMessageW(hwnd, WM_SETFONT, font as WPARAM, 1);
    }
    hwnd
}

unsafe extern "system" fn wizard_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WizardState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let wiz = &mut *ptr;

    match msg {
        WM_PAINT => {
            wiz.paint();
            0
        }
        WM_CTLCOLORSTATIC => {
            let hdc = wparam as HDC;
            SetTextColor(hdc, rgb(30, 41, 59));
            SetBkColor(hdc, rgb(255, 255, 255));
            wiz.brush_white as LRESULT
        }
        WM_COMMAND => {
            let id = wparam & 0xFFFF;
            let code = (wparam >> 16) & 0xFFFF;
            match id {
                ID_BTN_CANCEL => {
                    wiz.cancel_flag.store(true, Ordering::SeqCst);
                    DestroyWindow(hwnd);
                }
                ID_BTN_BACK => {
                    if wiz.step > 0 {
                        wiz.show_step(wiz.step - 1);
                    }
                }
                ID_BTN_NEXT => {
                    if wiz.step < 3 {
                        wiz.show_step(wiz.step + 1);
                    } else {
                        wiz.commit_and_close();
                    }
                }
                ID_RADIO_TR => {
                    wiz.settings.language = Lang::Tr;
                    wiz.refresh_all_labels();
                }
                ID_RADIO_EN => {
                    wiz.settings.language = Lang::En;
                    wiz.refresh_all_labels();
                }
                ID_CMB_DISPLAY if code == CBN_SELCHANGE => {
                    let sel = SendMessageW(wiz.s2_cmb_disp, CB_GETCURSEL, 0, 0) as isize;
                    if sel >= 0 && (sel as usize) < wiz.displays.len() {
                        wiz.selected_target_idx = sel as usize;
                        // Prevent Safe Display colliding with newly selected Target Display
                        let new_target_id = wiz.displays[wiz.selected_target_idx].stable_id();
                        if wiz.settings.safe_display_id.eq_ignore_ascii_case(&new_target_id) {
                            wiz.settings.safe_display_id.clear();
                        }
                        wiz.populate_display_combos();
                    }
                }
                ID_CMB_SAFE if code == CBN_SELCHANGE => {
                    let pos = SendMessageW(wiz.s2_cmb_safe, CB_GETCURSEL, 0, 0) as isize;
                    if pos <= 0 {
                        wiz.settings.safe_display_id.clear();
                    } else if let Some(&d_idx) = wiz.safe_combo_indices.get((pos - 1) as usize) {
                        if let Some(d) = wiz.displays.get(d_idx) {
                            wiz.settings.safe_display_id = d.stable_id();
                        }
                    }
                }
                ID_BTN_IDENTIFY => {
                    wiz.displays = get_active_displays();
                    identify::show_display_badges(&wiz.displays, 2500);
                }
                ID_BTN_SCAN => {
                    wiz.start_network_scan(true);
                }
                ID_LIST_TIZEN if code == LBN_SELCHANGE => {
                    let sel = SendMessageW(wiz.s2_list_tizen, LB_GETCURSEL, 0, 0) as isize;
                    if sel >= 0 && (sel as usize) < wiz.discovered.len() {
                        let ip = wiz.discovered[sel as usize].ip.clone();
                        let kind = wiz.discovered[sel as usize].kind;
                        WizardState::set_text(wiz.s2_edit_ip, &ip);
                        wiz.set_proto(kind);
                        wiz.update_step3_status();
                    }
                }
                ID_EDIT_IP if code == EN_CHANGE => {
                    wiz.update_step3_status();
                }
                ID_CMB_PROTO if code == CBN_SELCHANGE => {
                    let sel = SendMessageW(wiz.s2_cmb_proto, CB_GETCURSEL, 0, 0);
                    wiz.proto = if sel == 1 {
                        SmartDeviceKind::WebOs
                    } else {
                        SmartDeviceKind::Tizen
                    };
                    wiz.update_step3_status();
                }
                ID_BTN_PAIR => {
                    wiz.start_pairing();
                }
                ID_BTN_TEST => {
                    wiz.start_panel_test();
                }
                ID_CHK_SKIP_TIZEN => {
                    wiz.skip_tizen = WizardState::is_checked(wiz.s3_chk_skip);
                    wiz.update_step3_status();
                }
                ID_CMB_METHOD if code == CBN_SELCHANGE => {
                    let sel = SendMessageW(wiz.s4_cmb_method, CB_GETCURSEL, 0, 0) as isize;
                    wiz.settings.panel_method = idx_to_method(sel);
                }
                ID_CMB_IDLE if code == CBN_SELCHANGE => {
                    let sel = SendMessageW(wiz.s4_cmb_idle, CB_GETCURSEL, 0, 0) as usize;
                    if sel < IDLE_OPTIONS.len() {
                        wiz.settings.auto_idle_minutes = IDLE_OPTIONS[sel];
                    }
                }
                ID_BTN_WIZ_HOTKEY => {
                    PostMessageW(
                        wiz.parent_hwnd,
                        WM_COMMAND,
                        crate::tray_ui::CMD_HOTKEY_CFG,
                        0,
                    );
                }
                _ => {}
            }
            0
        }
        WM_WIZ_SCAN_DONE => {
            wiz.on_scan_done();
            0
        }
        WM_WIZ_PAIR_DONE => {
            wiz.on_pair_done();
            0
        }
        WM_WIZ_TEST_DONE => {
            wiz.on_test_done();
            0
        }
        WM_CLOSE => {
            wiz.cancel_flag.store(true, Ordering::SeqCst);
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            wiz.cancel_flag.store(true, Ordering::SeqCst);
            let parent = wiz.parent_hwnd;
            let closed_msg = wiz.on_closed_msg;
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            let boxed = Box::from_raw(ptr);
            DeleteObject(boxed.font_title as HGDIOBJ);
            DeleteObject(boxed.font_sub as HGDIOBJ);
            DeleteObject(boxed.font_bold as HGDIOBJ);
            DeleteObject(boxed.font_body as HGDIOBJ);
            DeleteObject(boxed.brush_white as HGDIOBJ);
            DeleteObject(boxed.brush_footer as HGDIOBJ);
            DeleteObject(boxed.brush_line as HGDIOBJ);
            DeleteObject(boxed.brush_accent as HGDIOBJ);
            DeleteObject(boxed.brush_track as HGDIOBJ);
            if !boxed.logo_icon.is_null() {
                DestroyIcon(boxed.logo_icon);
            }
            PostMessageW(parent, closed_msg, 0, 0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn open_wizard(
    parent_hwnd: HWND,
    settings: AppSettings,
    tizen_cfg: TizenConfig,
    webos_cfg: WebOsConfig,
    on_applied_msg: u32,
    on_closed_msg: u32,
) -> HWND {
    unsafe {
        let hinst = GetModuleHandleW(null());
        let cls_w = to_wide("OLEDAudioGuard_Wizard_v5");
        let mut wc: WNDCLASSW = zeroed();
        wc.lpfnWndProc = Some(wizard_wnd_proc);
        wc.hInstance = hinst;
        wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        wc.lpszClassName = cls_w.as_ptr();
        wc.hIcon = LoadImageW(hinst, 1 as *const u16, IMAGE_ICON, 0, 0, LR_DEFAULTSIZE) as HICON;
        RegisterClassW(&wc);

        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU;
        let hwnd = CreateWindowExW(
            0,
            cls_w.as_ptr(),
            to_wide(tr(settings.language).wiz_title).as_ptr(),
            style,
            0,
            0,
            580,
            504,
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

        let mut wr = RECT {
            left: 0,
            top: 0,
            right: sc(580),
            bottom: sc(504),
        };
        AdjustWindowRectEx(&mut wr, style, 0, 0);
        let win_w = wr.right - wr.left;
        let win_h = wr.bottom - wr.top;

        let mut wa: RECT = zeroed();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut wa as *mut RECT as *mut _, 0);
        let pos_x = wa.left + ((wa.right - wa.left) - win_w) / 2;
        let pos_y = wa.top + ((wa.bottom - wa.top) - win_h) / 2;
        windows_sys::Win32::UI::WindowsAndMessaging::MoveWindow(
            hwnd, pos_x, pos_y, win_w, win_h, 0,
        );

        let font_title = make_font(dpi, 15, true);
        let font_sub = make_font(dpi, 9, false);
        let font_bold = make_font(dpi, 9, true);
        let font_body = make_font(dpi, 9, false);

        let brush_white = CreateSolidBrush(rgb(255, 255, 255));
        let brush_footer = CreateSolidBrush(rgb(241, 245, 249));
        let brush_line = CreateSolidBrush(rgb(226, 232, 240));
        let brush_accent = CreateSolidBrush(rgb(14, 114, 237));
        let brush_track = CreateSolidBrush(rgb(226, 232, 240));
        let logo_icon = icon::create_hicon(sc(42), false);

        // Footer buttons
        let fy = sc(460);
        let bh = sc(30);
        let btn_cancel = create_ctl(
            hwnd, "BUTTON", "", WS_VISIBLE | WS_TABSTOP | BS_PUSHBUTTON as u32, 0,
            sc(24), fy, sc(92), bh, ID_BTN_CANCEL, font_body,
        );
        let btn_back = create_ctl(
            hwnd, "BUTTON", "", WS_VISIBLE | WS_TABSTOP | BS_PUSHBUTTON as u32, 0,
            sc(352), fy, sc(96), bh, ID_BTN_BACK, font_body,
        );
        let btn_next = create_ctl(
            hwnd, "BUTTON", "", WS_VISIBLE | WS_TABSTOP | BS_DEFPUSHBUTTON as u32, 0,
            sc(458), fy, sc(98), bh, ID_BTN_NEXT, font_bold,
        );

        // Step 1
        let s1_desc = create_ctl(
            hwnd, "STATIC", "", 0, 0,
            sc(28), sc(112), sc(524), sc(58), 0, font_body,
        );
        let s1_lang_lbl = create_ctl(
            hwnd, "STATIC", "", 0, 0,
            sc(28), sc(188), sc(300), sc(22), 0, font_bold,
        );
        let s1_radio_tr = create_ctl(
            hwnd, "BUTTON", "Türkçe", WS_GROUP | WS_TABSTOP | BS_AUTORADIOBUTTON as u32, 0,
            sc(36), sc(218), sc(200), sc(24), ID_RADIO_TR, font_body,
        );
        let s1_radio_en = create_ctl(
            hwnd, "BUTTON", "English", WS_TABSTOP | BS_AUTORADIOBUTTON as u32, 0,
            sc(36), sc(250), sc(200), sc(24), ID_RADIO_EN, font_body,
        );

        // Step 2: Multi-monitor Target + Safe Display + Identify + Tizen Network Discovery
        let s2_disp_lbl = create_ctl(
            hwnd, "STATIC", "", 0, 0,
            sc(28), sc(98), sc(390), sc(20), 0, font_bold,
        );
        let s2_cmb_disp = create_ctl(
            hwnd, "COMBOBOX", "", WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32, 0,
            sc(28), sc(120), sc(412), sc(180), ID_CMB_DISPLAY, font_body,
        );
        let s2_btn_identify = create_ctl(
            hwnd, "BUTTON", "", WS_TABSTOP | BS_PUSHBUTTON as u32, 0,
            sc(450), sc(119), sc(102), sc(26), ID_BTN_IDENTIFY, font_body,
        );
        let s2_safe_lbl = create_ctl(
            hwnd, "STATIC", "", 0, 0,
            sc(28), sc(158), sc(450), sc(20), 0, font_bold,
        );
        let s2_cmb_safe = create_ctl(
            hwnd, "COMBOBOX", "", WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32, 0,
            sc(28), sc(180), sc(524), sc(180), ID_CMB_SAFE, font_body,
        );
        let s2_net_lbl = create_ctl(
            hwnd, "STATIC", "", 0, 0,
            sc(28), sc(224), sc(380), sc(20), 0, font_bold,
        );
        let s2_btn_scan = create_ctl(
            hwnd, "BUTTON", "", WS_TABSTOP | BS_PUSHBUTTON as u32, 0,
            sc(426), sc(218), sc(126), sc(28), ID_BTN_SCAN, font_body,
        );
        let s2_list_tizen = create_ctl(
            hwnd, "LISTBOX", "", WS_TABSTOP | WS_BORDER | WS_VSCROLL | LBS_NOTIFY as u32, 0,
            sc(28), sc(252), sc(524), sc(96), ID_LIST_TIZEN, font_body,
        );
        let s2_status_lbl = create_ctl(
            hwnd, "STATIC", "", 0, 0,
            sc(28), sc(354), sc(524), sc(22), 0, font_sub,
        );
        let init_proto = if settings.panel_method == PanelMethod::WebOs && webos_cfg.is_configured()
        {
            SmartDeviceKind::WebOs
        } else {
            SmartDeviceKind::Tizen
        };
        let init_ip = if init_proto == SmartDeviceKind::WebOs {
            webos_cfg.ip.clone()
        } else {
            tizen_cfg.ip.clone()
        };
        let s2_ip_lbl = create_ctl(
            hwnd, "STATIC", "", 0, 0,
            sc(28), sc(388), sc(70), sc(22), 0, font_bold,
        );
        let s2_edit_ip = create_ctl(
            hwnd, "EDIT", &init_ip, WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32, 0,
            sc(100), sc(384), sc(160), sc(26), ID_EDIT_IP, font_body,
        );
        let s2_cmb_proto = create_ctl(
            hwnd, "COMBOBOX", "", WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32, 0,
            sc(272), sc(384), sc(190), sc(120), ID_CMB_PROTO, font_body,
        );

        // Step 3
        let s3_dev_lbl = create_ctl(
            hwnd, "STATIC", "", 0, 0,
            sc(28), sc(108), sc(160), sc(22), 0, font_bold,
        );
        let s3_dev_val = create_ctl(
            hwnd, "STATIC", "", 0, 0,
            sc(28), sc(132), sc(524), sc(22), 0, font_body,
        );
        let s3_status_val = create_ctl(
            hwnd, "STATIC", "", 0, 0,
            sc(28), sc(160), sc(524), sc(22), 0, font_bold,
        );
        let s3_instr_lbl = create_ctl(
            hwnd, "STATIC", "", 0, 0,
            sc(28), sc(196), sc(524), sc(46), 0, font_body,
        );
        let s3_btn_pair = create_ctl(
            hwnd, "BUTTON", "", WS_TABSTOP | BS_PUSHBUTTON as u32, 0,
            sc(28), sc(254), sc(150), sc(32), ID_BTN_PAIR, font_bold,
        );
        let s3_btn_test = create_ctl(
            hwnd, "BUTTON", "", WS_TABSTOP | BS_PUSHBUTTON as u32, 0,
            sc(190), sc(254), sc(156), sc(32), ID_BTN_TEST, font_body,
        );
        let s3_feedback_lbl = create_ctl(
            hwnd, "STATIC", "", 0, 0,
            sc(28), sc(298), sc(524), sc(38), 0, font_sub,
        );
        let s3_chk_skip = create_ctl(
            hwnd, "BUTTON", "", WS_TABSTOP | BS_AUTOCHECKBOX as u32, 0,
            sc(28), sc(364), sc(524), sc(24), ID_CHK_SKIP_TIZEN, font_body,
        );

        // Step 4
        let s4_method_lbl = create_ctl(
            hwnd, "STATIC", "", 0, 0,
            sc(28), sc(104), sc(250), sc(20), 0, font_bold,
        );
        let s4_cmb_method = create_ctl(
            hwnd, "COMBOBOX", "", WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32, 0,
            sc(28), sc(126), sc(254), sc(120), ID_CMB_METHOD, font_body,
        );
        let s4_idle_lbl = create_ctl(
            hwnd, "STATIC", "", 0, 0,
            sc(300), sc(104), sc(250), sc(20), 0, font_bold,
        );
        let s4_cmb_idle = create_ctl(
            hwnd, "COMBOBOX", "", WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32, 0,
            sc(300), sc(126), sc(252), sc(180), ID_CMB_IDLE, font_body,
        );
        let s4_chk_indep = create_ctl(
            hwnd, "BUTTON", "", WS_TABSTOP | BS_AUTOCHECKBOX as u32, 0,
            sc(28), sc(174), sc(510), sc(24), ID_CHK_INDEP, font_body,
        );
        let s4_chk_autowake = create_ctl(
            hwnd, "BUTTON", "", WS_TABSTOP | BS_AUTOCHECKBOX as u32, 0,
            sc(28), sc(206), sc(510), sc(24), ID_CHK_AUTOWAKE, font_body,
        );
        let s4_chk_lockcursor = create_ctl(
            hwnd, "BUTTON", "", WS_TABSTOP | BS_AUTOCHECKBOX as u32, 0,
            sc(28), sc(238), sc(510), sc(24), ID_CHK_LOCKCURSOR, font_body,
        );
        let s4_chk_rescue = create_ctl(
            hwnd, "BUTTON", "", WS_TABSTOP | BS_AUTOCHECKBOX as u32, 0,
            sc(28), sc(270), sc(510), sc(24), ID_CHK_RESCUE, font_body,
        );
        let s4_chk_startup = create_ctl(
            hwnd, "BUTTON", "", WS_TABSTOP | BS_AUTOCHECKBOX as u32, 0,
            sc(28), sc(302), sc(260), sc(24), ID_CHK_STARTUP, font_body,
        );
        let s4_btn_hotkey = create_ctl(
            hwnd, "BUTTON", "", WS_TABSTOP | BS_PUSHBUTTON as u32, 0,
            sc(300), sc(298), sc(252), sc(30), ID_BTN_WIZ_HOTKEY, font_body,
        );
        let s4_ready_lbl = create_ctl(
            hwnd, "STATIC", "", 0, 0,
            sc(28), sc(354), sc(524), sc(38), 0, font_sub,
        );

        let displays = get_active_displays();
        let selected_target_idx = displays
            .iter()
            .position(|d| d.matches_hint(&settings.target_display_id))
            .unwrap_or_else(|| {
                displays
                    .iter()
                    .enumerate()
                    .max_by_key(|(_, d)| d.oled_likelihood_score())
                    .map(|(i, _)| i)
                    .unwrap_or(0)
            });

        WizardState::set_check(s1_radio_tr, settings.language == Lang::Tr);
        WizardState::set_check(s1_radio_en, settings.language == Lang::En);
        WizardState::set_check(s4_chk_indep, settings.independent_oled_idle);
        WizardState::set_check(s4_chk_autowake, settings.auto_wake_on_activity);
        WizardState::set_check(s4_chk_lockcursor, settings.lock_cursor);
        WizardState::set_check(s4_chk_rescue, settings.rescue_windows);
        WizardState::set_check(s4_chk_startup, is_startup_enabled());

        let mut wiz = Box::new(WizardState {
            hwnd,
            parent_hwnd,
            on_applied_msg,
            on_closed_msg,
            dpi,
            step: 0,
            settings,
            tizen_cfg,
            webos_cfg,
            proto: init_proto,
            displays,
            selected_target_idx,
            safe_combo_indices: Vec::new(),
            discovered: Vec::new(),
            scan_ran_once: false,
            scanning: false,
            pairing: false,
            testing: false,
            skip_tizen: false,
            async_res: Arc::new(Mutex::new(AsyncResults::default())),
            cancel_flag: Arc::new(AtomicBool::new(false)),
            font_title,
            font_sub,
            font_bold,
            font_body,
            brush_white,
            brush_footer,
            brush_line,
            brush_accent,
            brush_track,
            logo_icon,
            btn_back,
            btn_next,
            btn_cancel,
            s1_desc,
            s1_lang_lbl,
            s1_radio_tr,
            s1_radio_en,
            s2_disp_lbl,
            s2_cmb_disp,
            s2_btn_identify,
            s2_safe_lbl,
            s2_cmb_safe,
            s2_net_lbl,
            s2_btn_scan,
            s2_list_tizen,
            s2_status_lbl,
            s2_ip_lbl,
            s2_edit_ip,
            s2_cmb_proto,
            s3_dev_lbl,
            s3_dev_val,
            s3_status_val,
            s3_instr_lbl,
            s3_btn_pair,
            s3_btn_test,
            s3_feedback_lbl,
            s3_chk_skip,
            s4_method_lbl,
            s4_cmb_method,
            s4_idle_lbl,
            s4_cmb_idle,
            s4_chk_indep,
            s4_chk_autowake,
            s4_chk_lockcursor,
            s4_chk_rescue,
            s4_chk_startup,
            s4_btn_hotkey,
            s4_ready_lbl,
        });

        wiz.refresh_all_labels();
        wiz.show_step(0);

        let raw = Box::into_raw(wiz);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw as isize);

        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        hwnd
    }
}
